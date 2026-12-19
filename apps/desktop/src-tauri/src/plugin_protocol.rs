use tao_plugin_host::{AssetResolveError, PluginRegistry};
use tauri::{
    Manager, Runtime, UriSchemeContext,
    http::{Request, Response, StatusCode, header},
};
use url::Url;

use crate::state::AppState;

const MAX_PLUGIN_ASSET_BYTES: u64 = 20 * 1024 * 1024;

const HTML_CSP: &str = concat!(
    "default-src 'none'; ",
    "script-src 'self' taoplugin:; ",
    "style-src 'self' taoplugin: 'unsafe-inline'; ",
    "img-src 'self' taoplugin: data: blob:; ",
    "font-src 'self' taoplugin: data:; ",
    "connect-src 'none'; ",
    "media-src 'self' taoplugin: data:; ",
    "object-src 'none'; ",
    "base-uri 'self' taoplugin:; ",
    "form-action 'none'",
);
const SVG_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";

pub fn handle_request<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let method = request.method().as_str();
    if method != "GET" && method != "HEAD" {
        return empty_response(StatusCode::METHOD_NOT_ALLOWED);
    }

    let Some(state) = ctx.app_handle().try_state::<AppState>() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let Ok(registry) = state.plugins.read() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };

    serve_from_registry(&registry, &request.uri().to_string(), method == "HEAD")
}

fn serve_from_registry(
    registry: &PluginRegistry,
    raw_uri: &str,
    head_only: bool,
) -> Response<Vec<u8>> {
    let Some((plugin_id, asset_path)) = parse_plugin_uri(raw_uri) else {
        return empty_response(StatusCode::BAD_REQUEST);
    };

    let (canonical, mime) = match registry.resolve_asset(&plugin_id, &asset_path) {
        Ok(resolved) => resolved,
        Err(AssetResolveError::PluginNotFound | AssetResolveError::InvalidPath) => {
            return empty_response(StatusCode::NOT_FOUND);
        }
        Err(AssetResolveError::DisallowedExtension) => {
            return empty_response(StatusCode::FORBIDDEN);
        }
    };

    let Ok(meta) = std::fs::metadata(&canonical) else {
        return empty_response(StatusCode::NOT_FOUND);
    };
    if meta.len() > MAX_PLUGIN_ASSET_BYTES {
        return empty_response(StatusCode::PAYLOAD_TOO_LARGE);
    }

    let body = if head_only {
        Vec::new()
    } else {
        match std::fs::read(&canonical) {
            Ok(bytes) => bytes,
            Err(_) => return empty_response(StatusCode::NOT_FOUND),
        }
    };

    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header("X-Content-Type-Options", "nosniff")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::CACHE_CONTROL, "no-store");

    if mime.starts_with("text/html") {
        builder = builder.header("Content-Security-Policy", HTML_CSP);
    } else if mime.starts_with("image/svg+xml") {
        builder = builder.header("Content-Security-Policy", SVG_CSP);
    }

    builder.body(body).unwrap_or_else(|_| {
        Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .body(Vec::new())
            .unwrap()
    })
}

/// Extract `(plugin_id, relative_asset_path)` from `taoplugin://localhost/<id>/<path...>`.
fn parse_plugin_uri(raw_uri: &str) -> Option<(String, String)> {
    let parsed = Url::parse(raw_uri).ok()?;
    if parsed.host_str() != Some("localhost") {
        return None;
    }

    let mut segments = parsed.path_segments()?;
    let plugin_id = percent_decode(segments.next()?)?;
    if plugin_id.is_empty() {
        return None;
    }

    let mut rel_parts = Vec::new();
    for segment in segments {
        if segment.is_empty() {
            continue;
        }
        let decoded = percent_decode(segment)?;
        if decoded == "." || decoded == ".." || decoded.contains('/') || decoded.contains('\\') {
            return None;
        }
        rel_parts.push(decoded);
    }

    if rel_parts.is_empty() {
        return None;
    }

    Some((plugin_id, rel_parts.join("/")))
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;

    while idx < bytes.len() {
        if bytes[idx] == b'%' {
            if idx + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_nibble(bytes[idx + 1])?;
            let lo = hex_nibble(bytes[idx + 2])?;
            out.push((hi << 4) | lo);
            idx += 3;
        } else {
            out.push(bytes[idx]);
            idx += 1;
        }
    }

    String::from_utf8(out).ok()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn empty_response(status: StatusCode) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(Vec::new())
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_allowed_assets_with_csp_and_blocks_disallowed_paths() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("demo");
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(
            dir.join("plugin.json"),
            r#"{"id":"com.tao.demo","name":"Demo","version":"1.0.0","entry":"index.html"}"#,
        )
        .unwrap();
        std::fs::write(dir.join("index.html"), "<h1>Hello</h1>").unwrap();
        std::fs::write(dir.join("assets/app.js"), "export default 1;").unwrap();
        std::fs::write(dir.join("icon.svg"), "<svg></svg>").unwrap();
        std::fs::write(dir.join("private.db"), "secret").unwrap();

        let registry = PluginRegistry::load(root.path());

        let html_res = serve_from_registry(
            &registry,
            "taoplugin://localhost/com.tao.demo/index.html",
            false,
        );
        assert_eq!(html_res.status(), StatusCode::OK);
        let html_csp = html_res
            .headers()
            .get("Content-Security-Policy")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert!(html_csp.contains("script-src 'self' taoplugin:;"));
        assert!(!html_csp.contains("script-src 'self' taoplugin: 'unsafe-inline'"));
        assert_eq!(html_res.body(), b"<h1>Hello</h1>");

        let svg_res = serve_from_registry(
            &registry,
            "taoplugin://localhost/com.tao.demo/icon.svg",
            false,
        );
        assert_eq!(svg_res.status(), StatusCode::OK);
        assert!(svg_res.headers().contains_key("Content-Security-Policy"));

        let js_res = serve_from_registry(
            &registry,
            "taoplugin://localhost/com.tao.demo/assets/app.js",
            false,
        );
        assert_eq!(js_res.status(), StatusCode::OK);

        let forbidden_res = serve_from_registry(
            &registry,
            "taoplugin://localhost/com.tao.demo/private.db",
            false,
        );
        assert_eq!(forbidden_res.status(), StatusCode::FORBIDDEN);

        let traversal_res = serve_from_registry(
            &registry,
            "taoplugin://localhost/com.tao.demo/%2e%2e/index.html",
            false,
        );
        assert_eq!(traversal_res.status(), StatusCode::BAD_REQUEST);
    }
}
