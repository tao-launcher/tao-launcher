use std::time::{Duration, Instant};

use reqwest::{ClientBuilder, Response, Url};

pub fn client_builder() -> ClientBuilder {
    reqwest::Client::builder()
        .user_agent(concat!("Tao/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
}

/// Both callers validate each destination themselves. The final request's
/// timeout stays active while reqwest streams its response body.
pub struct Redirects {
    deadline: Instant,
    remaining: usize,
}

impl Redirects {
    pub fn new(seconds: u64, limit: usize) -> Self {
        Self {
            deadline: Instant::now() + Duration::from_secs(seconds),
            remaining: limit,
        }
    }

    pub fn timeout(&self) -> Result<Duration, String> {
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|duration| !duration.is_zero())
            .ok_or_else(|| "HTTP 请求超时".to_owned())
    }

    pub fn next_url(&mut self, response: &Response) -> Result<Option<Url>, String> {
        if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok(None);
        }
        self.remaining = self.remaining.checked_sub(1).ok_or("HTTP 重定向次数过多")?;
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .ok_or("HTTP 重定向缺少 Location 响应头")?;
        response
            .url()
            .join(location)
            .map(Some)
            .map_err(|_| "HTTP 重定向地址无效".to_owned())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;

    #[test]
    fn redirects_share_one_deadline() {
        let mut redirects = Redirects::new(10, 3);
        redirects.deadline -= Duration::from_secs(8);
        assert!(redirects.timeout().unwrap() <= Duration::from_secs(2));
        redirects.deadline -= Duration::from_secs(2);
        assert!(redirects.timeout().is_err());
    }

    pub const OK: &str = "200 OK\r\nContent-Length: 4\r\n\r\ndone";

    /// One loopback connection per scripted response. Capture requests so
    /// tests verify the actual HTTP method, headers and body on each hop.
    pub async fn serve(
        responses: &'static [&'static str],
    ) -> (reqwest::Client, Url, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let url = Url::parse(&format!("http://{}/start", listener.local_addr().unwrap())).unwrap();
        let client = client_builder().no_proxy().build().unwrap();
        let task = tokio::spawn(async move {
            let mut requests = Vec::new();
            for response in responses {
                let (socket, _) = listener.accept().await.unwrap();
                let mut stream = BufReader::new(socket);
                let mut request = String::new();
                while !request.ends_with("\r\n\r\n") {
                    assert_ne!(stream.read_line(&mut request).await.unwrap(), 0);
                }
                let size = request
                    .lines()
                    .filter_map(|line| line.split_once(':'))
                    .find(|(key, _)| key.eq_ignore_ascii_case("content-length"))
                    .map_or(0, |(_, value)| value.trim().parse().unwrap());
                let mut body = vec![0; size];
                stream.read_exact(&mut body).await.unwrap();
                request.push_str(std::str::from_utf8(&body).unwrap());
                requests.push(request);
                let reply = format!("HTTP/1.0 {response}");
                stream.get_mut().write_all(reply.as_bytes()).await.unwrap();
            }
            requests
        });
        (client, url, task)
    }
}
