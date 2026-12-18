use std::collections::HashMap;
use std::time::Duration;

use reqwest::Method;
use reqwest::header::{HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tao_platform::{
    decode_http_text, open_external_url, read_public_clipboard_text, write_clipboard,
};
use tao_plugin_host::{MAX_PLUGIN_HEIGHT, MIN_PLUGIN_HEIGHT, is_allowed_network_scheme_and_host};
use tauri::{AppHandle, Manager};
use url::Url;

use crate::state::{AppState, MAX_CLIPBOARD_TEXT_BYTES};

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
    {
        let state = app.state::<AppState>();
        let is_active = state
            .active_plugin
            .lock()
            .ok()
            .is_some_and(|active| active.as_deref() == Some(plugin_id.as_str()));
        if !is_active {
            return Err("插件会话未激活或已关闭".to_owned());
        }
    }

    match method.as_str() {
        "storage.get" => {
            let key = required_str(&params, "key")?;
            let state = app.state::<AppState>();
            state
                .plugins
                .read()
                .map_err(|_| "插件注册表不可用".to_owned())?
                .validate_storage_key(&plugin_id, key)
                .map_err(str::to_owned)?;

            Ok(json!({ "value": state.db.plugin_get(&plugin_id, key) }))
        }
        "storage.set" => {
            let key = required_str(&params, "key")?;
            let value = required_str(&params, "value")?;
            let state = app.state::<AppState>();
            state
                .plugins
                .read()
                .map_err(|_| "插件注册表不可用".to_owned())?
                .validate_storage_write(&plugin_id, key, value)
                .map_err(str::to_owned)?;

            state
                .db
                .plugin_set(&plugin_id, key, value)
                .map_err(str::to_owned)?;
            Ok(json!({}))
        }
        "storage.remove" => {
            let key = required_str(&params, "key")?;
            let state = app.state::<AppState>();
            state
                .plugins
                .read()
                .map_err(|_| "插件注册表不可用".to_owned())?
                .validate_storage_key(&plugin_id, key)
                .map_err(str::to_owned)?;

            state
                .db
                .plugin_remove(&plugin_id, key)
                .map_err(str::to_owned)?;
            Ok(json!({}))
        }
        "storage.keys" => {
            let state = app.state::<AppState>();
            let exists = state
                .plugins
                .read()
                .map_err(|_| "插件注册表不可用".to_owned())?
                .get(&plugin_id)
                .is_some();
            if !exists {
                return Err("插件不存在".to_owned());
            }
            Ok(json!({ "keys": state.db.plugin_keys(&plugin_id) }))
        }
        "clipboard.readText" => {
            require_capability(&app, &plugin_id, "clipboard.read")?;
            let text = read_public_clipboard_text(MAX_CLIPBOARD_TEXT_BYTES);
            Ok(json!({ "text": text }))
        }
        "clipboard.writeText" => {
            require_capability(&app, &plugin_id, "clipboard.write")?;
            let text = required_str(&params, "text")?;
            if text.len() > MAX_CLIPBOARD_TEXT_BYTES {
                return Err("剪贴板文本超过 1MB 上限".to_owned());
            }
            write_clipboard(text);
            Ok(json!({}))
        }
        "system.openExternal" | "openExternal" => {
            require_capability(&app, &plugin_id, "openExternal")?;
            let raw_url = required_str(&params, "url")?;
            let parsed = Url::parse(raw_url).map_err(|_| "无效的外链 URL".to_owned())?;
            if !matches!(parsed.scheme(), "https" | "http") {
                return Err("仅允许打开 http/https 链接".to_owned());
            }
            open_external_url(parsed.as_str()).map_err(|error| error.to_string())?;
            Ok(json!({}))
        }
        "ui.setHeight" => {
            let requested = params
                .get("height")
                .and_then(Value::as_f64)
                .ok_or_else(|| "缺少 height 参数".to_owned())?;
            let clamped =
                requested.clamp(f64::from(MIN_PLUGIN_HEIGHT), f64::from(MAX_PLUGIN_HEIGHT));
            // The active view applies the validated height through set_panel_height.
            Ok(json!({ "height": clamped.round() as u32 }))
        }
        "http.fetch" => execute_http_fetch(&app, &plugin_id, params).await,
        _ => Err(format!("未知的插件方法：{method}")),
    }
}

fn require_capability(app: &AppHandle, plugin_id: &str, capability: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let registry = state
        .plugins
        .read()
        .map_err(|_| "插件注册表不可用".to_owned())?;
    registry.check_permission(plugin_id, capability)
}

fn required_str<'a>(params: &'a Value, field: &str) -> Result<&'a str, String> {
    params
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("缺少字符串参数：{field}"))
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

    let redirect_allowlist = allowlist;
    let redirect_policy = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_HTTP_REDIRECTS {
            attempt.error("HTTP 重定向超过 3 次")
        } else if !is_allowed_network_scheme_and_host(attempt.url(), &redirect_allowlist) {
            attempt.error("HTTP 重定向目标域名不在 networkAllow 白名单内")
        } else {
            attempt.follow()
        }
    });

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .user_agent(concat!("Tao/", env!("CARGO_PKG_VERSION")))
        .redirect(redirect_policy)
        .build()
        .map_err(|error| format!("HTTP 客户端初始化失败：{error}"))?;

    let mut builder = client.request(http_method, target_url);

    if let Some(headers) = req.headers {
        for (raw_name, raw_val) in headers {
            let lower = raw_name.trim().to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "cookie" | "host" | "origin" | "referer" | "user-agent"
            ) {
                continue;
            }
            let name = HeaderName::from_bytes(raw_name.trim().as_bytes())
                .map_err(|_| format!("无效的请求头名称：{raw_name}"))?;
            let value = HeaderValue::from_str(&raw_val)
                .map_err(|_| format!("无效的请求头值：{raw_name}"))?;
            builder = builder.header(name, value);
        }
    }

    if let Some(body) = req.body {
        if body.len() > MAX_HTTP_RESPONSE_BYTES {
            return Err("请求体超过 5MB 上限".to_owned());
        }
        builder = builder.body(body);
    }

    let mut response = builder
        .send()
        .await
        .map_err(|error| format!("请求失败：{error}"))?;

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
