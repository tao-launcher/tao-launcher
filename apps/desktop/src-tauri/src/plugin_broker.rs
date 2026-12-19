use std::collections::HashMap;

use reqwest::Method;
use reqwest::header::{self, HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tao_platform::{
    decode_http_text, open_external_url, read_public_clipboard_text, write_clipboard,
};
use tao_plugin_host::{MAX_PLUGIN_HEIGHT, MIN_PLUGIN_HEIGHT, is_allowed_network_scheme_and_host};
use tauri::{AppHandle, Manager};
use url::Url;

use crate::http::Redirects;
use crate::state::{AppState, MAX_CLIPBOARD_TEXT_BYTES};
use crate::tasks::blocking;

const HTTP_TIMEOUT_SECS: u64 = 10;
const MAX_HTTP_REDIRECTS: usize = 3;
const MAX_HTTP_RESPONSE_BYTES: usize = 5 * 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSessionInfo {
    pub id: String,
    pub name: String,
    pub entry_url: String,
    pub icon_url: Option<String>,
    pub requested_height: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HttpFetchParams {
    url: String,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    headers: Option<HashMap<String, String>>,
    #[serde(default)]
    body: Option<String>,
}

#[tauri::command]
pub fn plugin_open(
    id: String,
    state: tauri::State<'_, AppState>,
) -> Result<PluginSessionInfo, String> {
    let session = {
        let registry = state
            .plugins
            .read()
            .map_err(|_| "插件注册表不可用".to_owned())?;
        let plugin = registry.get(&id).ok_or_else(|| "插件不存在".to_owned())?;

        PluginSessionInfo {
            id: plugin.manifest.id.clone(),
            name: plugin.manifest.name.clone(),
            entry_url: plugin.entry_url.clone(),
            icon_url: plugin.icon_url.clone(),
            requested_height: plugin.requested_height,
        }
    };

    if let Ok(mut active) = state.active_plugin.lock() {
        *active = Some(session.id.clone());
    }
    Ok(session)
}

#[tauri::command]
pub fn plugin_close(plugin_id: Option<String>, state: tauri::State<'_, AppState>) {
    if let Ok(mut active) = state.active_plugin.lock()
        && (plugin_id.is_none() || active.as_deref() == plugin_id.as_deref())
    {
        *active = None;
    }
}

#[tauri::command]
pub async fn plugin_bridge(
    plugin_id: String,
    method: String,
    params: Value,
    app: AppHandle,
) -> Result<Value, String> {
    match method.as_str() {
        "http.fetch" => {
            require_active(&app.state::<AppState>(), &plugin_id)?;
            execute_http_fetch(&app, &plugin_id, params).await
        }
        "ui.setHeight" => {
            require_active(&app.state::<AppState>(), &plugin_id)?;
            let requested = params
                .get("height")
                .and_then(Value::as_f64)
                .ok_or("缺少 height 参数")?;
            let clamped =
                requested.clamp(f64::from(MIN_PLUGIN_HEIGHT), f64::from(MAX_PLUGIN_HEIGHT));
            Ok(json!({ "height": clamped.round() as u32 }))
        }
        _ => {
            blocking(move || {
                let state = app.state::<AppState>();
                // A queued call may outlive its plugin view.
                require_active(&state, &plugin_id)?;
                bridge_blocking(&state, &plugin_id, &method, &params)
            })
            .await
        }
    }
}

fn require_active(state: &AppState, plugin_id: &str) -> Result<(), String> {
    if state
        .active_plugin
        .lock()
        .is_ok_and(|active| active.as_deref() == Some(plugin_id))
    {
        Ok(())
    } else {
        Err("插件会话未激活或已关闭".to_owned())
    }
}

fn bridge_blocking(
    state: &AppState,
    plugin_id: &str,
    method: &str,
    params: &Value,
) -> Result<Value, String> {
    // Release registry guards before waiting on SQLite or native services.
    let registry = || state.plugins.read().map_err(|_| "插件注册表不可用");
    match method {
        "storage.get" | "storage.remove" => {
            let key = required_str(params, "key")?;
            registry()?.validate_storage_key(plugin_id, key)?;
            if method == "storage.get" {
                return Ok(json!({ "value": state.db.plugin_get(plugin_id, key) }));
            }
            state.db.plugin_remove(plugin_id, key)?;
        }
        "storage.set" => {
            let key = required_str(params, "key")?;
            let value = required_str(params, "value")?;
            registry()?.validate_storage_write(plugin_id, key, value)?;
            state.db.plugin_set(plugin_id, key, value)?;
        }
        "storage.keys" => {
            registry()?.check_permission(plugin_id, "storage")?;
            return Ok(json!({ "keys": state.db.plugin_keys(plugin_id) }));
        }
        "clipboard.readText" => {
            registry()?.check_permission(plugin_id, "clipboard.read")?;
            let text = read_public_clipboard_text(MAX_CLIPBOARD_TEXT_BYTES);
            return Ok(json!({ "text": text }));
        }
        "clipboard.writeText" => {
            registry()?.check_permission(plugin_id, "clipboard.write")?;
            let text = required_str(params, "text")?;
            if text.len() > MAX_CLIPBOARD_TEXT_BYTES {
                return Err("剪贴板文本超过 1MB 上限".to_owned());
            }
            write_clipboard(text)?;
        }
        "system.openExternal" | "openExternal" => {
            registry()?.check_permission(plugin_id, "openExternal")?;
            let parsed = Url::parse(required_str(params, "url")?).map_err(|_| "无效的外链 URL")?;
            if !matches!(parsed.scheme(), "https" | "http") {
                return Err("仅允许打开 http/https 链接".to_owned());
            }
            open_external_url(parsed.as_str()).map_err(|error| error.to_string())?;
        }
        _ => return Err(format!("未知的插件方法：{method}")),
    }
    Ok(json!({}))
}

fn required_str<'a>(params: &'a Value, field: &str) -> Result<&'a str, String> {
    params
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("缺少字符串参数：{field}"))
}

fn apply_redirect(
    status: u16,
    cross_origin: bool,
    method: &mut Method,
    headers: &mut HeaderMap,
    body: &mut Option<String>,
) {
    if status == 303 || (matches!(status, 301 | 302) && *method == Method::POST) {
        if *method != Method::HEAD {
            *method = Method::GET;
        }
        *body = None;
        for name in [
            header::CONTENT_LENGTH,
            header::CONTENT_TYPE,
            header::CONTENT_ENCODING,
            header::TRANSFER_ENCODING,
        ] {
            headers.remove(name);
        }
    }
    if cross_origin {
        headers.remove(header::AUTHORIZATION);
        headers.remove(header::PROXY_AUTHORIZATION);
    }
}

async fn send_with_allowlisted_redirects(
    client: &reqwest::Client,
    mut method: Method,
    mut url: Url,
    mut headers: HeaderMap,
    mut body: Option<String>,
    allowlist: &[String],
) -> Result<reqwest::Response, String> {
    let mut redirects = Redirects::new(HTTP_TIMEOUT_SECS, MAX_HTTP_REDIRECTS);
    loop {
        let mut builder = client
            .request(method.clone(), url.clone())
            .headers(headers.clone())
            .timeout(redirects.timeout()?);
        if let Some(body) = &body {
            builder = builder.body(body.clone());
        }
        let response = builder
            .send()
            .await
            .map_err(|error| format!("请求失败：{error}"))?;
        let Some(next_url) = redirects.next_url(&response)? else {
            return Ok(response);
        };
        if !is_allowed_network_scheme_and_host(&next_url, allowlist) {
            return Err("HTTP 重定向目标域名不在 networkAllow 白名单内".to_owned());
        }
        apply_redirect(
            response.status().as_u16(),
            next_url.origin() != url.origin(),
            &mut method,
            &mut headers,
            &mut body,
        );
        url = next_url;
    }
}

async fn execute_http_fetch(
    app: &AppHandle,
    plugin_id: &str,
    params: Value,
) -> Result<Value, String> {
    let req: HttpFetchParams =
        serde_json::from_value(params).map_err(|_| "无效的 http.fetch 参数".to_owned())?;

    let (target_url, allowlist) = {
        let state = app.state::<AppState>();
        let registry = state
            .plugins
            .read()
            .map_err(|_| "插件注册表不可用".to_owned())?;
        registry.validate_network_request(plugin_id, &req.url)?
    };

    let http_method = match req
        .method
        .as_deref()
        .unwrap_or("GET")
        .trim()
        .to_ascii_uppercase()
        .as_str()
    {
        "GET" => Method::GET,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "DELETE" => Method::DELETE,
        "HEAD" => Method::HEAD,
        other => return Err(format!("不支持的 HTTP 方法：{other}")),
    };

    let client = app.state::<AppState>().http.clone();

    let mut request_headers = HeaderMap::new();
    if let Some(headers) = req.headers {
        for (raw_name, raw_val) in headers {
            let lower = raw_name.trim().to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "cookie" | "host" | "origin" | "referer" | "user-agent" | "content-length"
            ) {
                continue;
            }
            let name = HeaderName::from_bytes(raw_name.trim().as_bytes())
                .map_err(|_| format!("无效的请求头名称：{raw_name}"))?;
            let value = HeaderValue::from_str(&raw_val)
                .map_err(|_| format!("无效的请求头值：{raw_name}"))?;
            request_headers.append(name, value);
        }
    }

    if let Some(body) = &req.body
        && body.len() > MAX_HTTP_RESPONSE_BYTES
    {
        return Err("请求体超过 5MB 上限".to_owned());
    }

    let mut response = send_with_allowlisted_redirects(
        &client,
        http_method,
        target_url,
        request_headers,
        req.body,
        &allowlist,
    )
    .await?;

    let status = response.status().as_u16();
    let ok = response.status().is_success();
    let mut response_headers = HashMap::new();
    for (name, value) in response.headers() {
        if let Ok(text) = value.to_str() {
            response_headers.insert(name.as_str().to_owned(), text.to_owned());
        }
    }

    let mut buffer = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("读取响应失败：{error}"))?
    {
        let remaining = MAX_HTTP_RESPONSE_BYTES.saturating_sub(buffer.len());
        if chunk.len() > remaining {
            buffer.extend_from_slice(&chunk[..remaining]);
            truncated = true;
            break;
        }
        buffer.extend_from_slice(&chunk);
    }

    let content_type = response_headers.get("content-type").map(String::as_str);
    let body_text = decode_http_text(&buffer, content_type);

    Ok(json!({
        "status": status,
        "ok": ok,
        "headers": response_headers,
        "body": body_text,
        "truncated": truncated,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_plugin_follows_relative_redirects_with_the_right_body() {
        use crate::http::tests::{OK, serve};
        tauri::async_runtime::block_on(async {
            let (client, url, server) = serve(&[
                "302 Found\r\nLocation: /write\r\nContent-Length: 0\r\n\r\n",
                "303 See Other\r\nLocation: result\r\nContent-Length: 0\r\n\r\n",
                OK,
            ])
            .await;
            let mut headers = HeaderMap::new();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
            let result = send_with_allowlisted_redirects(
                &client,
                Method::PATCH,
                url,
                headers,
                Some("payload".into()),
                &["127.0.0.1".into()],
            )
            .await;
            if !cfg!(debug_assertions) {
                assert!(result.unwrap_err().contains("networkAllow"));
                server.abort();
                return;
            }
            assert_eq!(result.unwrap().text().await.unwrap(), "done");
            let requests = server.await.unwrap();
            assert!(requests[1].starts_with("PATCH /write "));
            assert!(requests[1].ends_with("payload"));
            assert!(requests[2].starts_with("GET /result "));
            assert!(!requests[2].to_ascii_lowercase().contains("content-type:"));
            assert!(requests[2].ends_with("\r\n\r\n"));
        });
    }

    #[test]
    fn redirect_method_and_entity_headers_follow_the_body() {
        for (original, status, expected, keeps_body) in [
            (Method::POST, 301, Method::GET, false),
            (Method::POST, 302, Method::GET, false),
            (Method::PUT, 301, Method::PUT, true),
            (Method::PATCH, 302, Method::PATCH, true),
            (Method::DELETE, 302, Method::DELETE, true),
            (Method::HEAD, 303, Method::HEAD, false),
            (Method::PUT, 303, Method::GET, false),
            (Method::POST, 307, Method::POST, true),
            (Method::PUT, 308, Method::PUT, true),
        ] {
            let mut method = original;
            let mut body = Some("test".into());
            let mut headers = HeaderMap::new();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
            headers.insert(
                header::CONTENT_ENCODING,
                HeaderValue::from_static("identity"),
            );
            headers.insert(header::AUTHORIZATION, HeaderValue::from_static("example"));
            apply_redirect(status, false, &mut method, &mut headers, &mut body);
            assert_eq!(method, expected);
            assert_eq!(body.is_some(), keeps_body);
            assert_eq!(headers.contains_key(header::CONTENT_TYPE), keeps_body);
            assert_eq!(headers.contains_key(header::CONTENT_ENCODING), keeps_body);
            assert!(headers.contains_key(header::AUTHORIZATION));
            apply_redirect(307, true, &mut method, &mut headers, &mut body);
            assert!(!headers.contains_key(header::AUTHORIZATION));
        }
    }
}
