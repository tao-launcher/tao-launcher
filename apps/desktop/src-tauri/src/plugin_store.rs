use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use semver::Version;
use serde::{Deserialize, Serialize};
use tao_plugin_host::{InstalledPlugin, PluginRegistry, valid_id};
use tauri::{AppHandle, Emitter, Manager};
use url::{Host, Url};

use crate::db::SETTING_REGISTRY_URL;
use crate::http::Redirects;
use crate::plugin_archive::{
    MAX_ARCHIVE_BYTES, PluginRelease, find_user_plugin_dirs, install_archive_atomically,
    remove_plugin_path,
};
use crate::state::{AppState, reload_plugins};
use crate::tasks::blocking;

pub const DEFAULT_PLUGIN_REGISTRY_URL: &str =
    "https://github.com/tao-launcher/tao-plugins/releases/latest/download/registry.json";

const REGISTRY_CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const REGISTRY_TIMEOUT_SECS: u64 = 15;
const PACKAGE_TIMEOUT_SECS: u64 = 30;
const MAX_REDIRECTS: usize = 6;
const MAX_REGISTRY_BYTES: usize = 5 * 1024 * 1024;

fn default_schema_version() -> u32 {
    1
}

#[derive(Debug, Clone)]
pub struct StoreCache {
    pub url: String,
    pub fetched_at: Instant,
    pub registry: Arc<RemoteRegistry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRegistry {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub plugins: Vec<RemotePluginEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePluginEntry {
    #[serde(flatten)]
    pub release: PluginRelease,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub permission_reasons: HashMap<String, String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    pub download_url: String,
    #[serde(default)]
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorePluginItem {
    #[serde(flatten)]
    pub release: PluginRelease,
    pub name: String,
    pub installed_version: Option<String>,
    pub status: &'static str,
    pub compatible: bool,
    pub incompatible_reason: Option<String>,
    pub is_user_installed: bool,
    pub is_builtin: bool,
    pub description: String,
    pub author: String,
    pub category: String,
    pub keywords: Vec<String>,
    pub permission_reasons: HashMap<String, String>,
    pub icon_url: Option<String>,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreCatalogResponse {
    pub registry_url: String,
    pub default_registry_url: &'static str,
    pub updated_at: Option<String>,
    pub from_cache: bool,
    pub warning: Option<String>,
    pub items: Vec<StorePluginItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreConfig {
    pub registry_url: String,
    pub default_registry_url: &'static str,
}

/// RAII guard preventing overlapping install/uninstall mutations for the same plugin ID.
struct PluginMutationGuard {
    app: AppHandle,
    plugin_id: String,
}

impl PluginMutationGuard {
    fn acquire(app: &AppHandle, plugin_id: &str) -> Result<Self, String> {
        let state = app.state::<AppState>();
        let mut inflight = state
            .store_inflight
            .lock()
            .map_err(|_| "商店状态锁不可用".to_owned())?;
        if !inflight.insert(plugin_id.to_owned()) {
            return Err("该插件正在安装或卸载中，请稍候".to_owned());
        }
        Ok(Self {
            app: app.clone(),
            plugin_id: plugin_id.to_owned(),
        })
    }
}

impl Drop for PluginMutationGuard {
    fn drop(&mut self) {
        let state = self.app.state::<AppState>();
        if let Ok(mut inflight) = state.store_inflight.lock() {
            inflight.remove(&self.plugin_id);
        }
    }
}

#[tauri::command]
pub async fn plugin_store_config(app: AppHandle) -> Result<StoreConfig, String> {
    Ok(StoreConfig {
        registry_url: read_registry_url(&app).await?,
        default_registry_url: DEFAULT_PLUGIN_REGISTRY_URL,
    })
}

async fn read_registry_url(app: &AppHandle) -> Result<String, String> {
    let app = app.clone();
    blocking(move || Ok(resolve_registry_url(&app))).await
}

#[tauri::command]
pub async fn plugin_store_list(
    force_refresh: Option<bool>,
    app: AppHandle,
) -> Result<StoreCatalogResponse, String> {
    let registry_url = read_registry_url(&app).await?;
    let (registry, from_cache, warning) =
        match load_remote_registry(&app, &registry_url, force_refresh.unwrap_or(false)).await {
            Ok((registry, cached)) => (Some(registry), cached, None),
            Err(error) => (None, false, Some(error)),
        };
    let state = app.state::<AppState>();
    let plugins = state.plugins.read().map_err(|_| "插件注册表不可用")?;
    let entries = registry.as_ref().map_or(&[][..], |r| r.plugins.as_slice());
    let items = build_store_items(&plugins, &state.user_plugin_dir, entries);

    Ok(StoreCatalogResponse {
        registry_url,
        default_registry_url: DEFAULT_PLUGIN_REGISTRY_URL,
        updated_at: registry.and_then(|r| r.updated_at.clone()),
        warning,
        from_cache,
        items,
    })
}

#[tauri::command]
pub async fn plugin_store_install(
    expected: PluginRelease,
    registry_url: String,
    app: AppHandle,
) -> Result<(), String> {
    let plugin_id = &expected.id;
    if !valid_id(plugin_id) {
        return Err("无效的插件 ID".to_owned());
    }

    let _guard = PluginMutationGuard::acquire(&app, plugin_id)?;

    if read_registry_url(&app).await? != registry_url {
        return Err("插件仓库已切换，请刷新后重试".to_owned());
    }
    let (registry, _) = load_remote_registry(&app, &registry_url, false).await?;

    let entry = reviewed_entry(&registry, &expected)?;

    if let Some(reason) = check_compatibility(entry, env!("CARGO_PKG_VERSION")) {
        return Err(reason);
    }

    let download_url = Url::parse(entry.download_url.trim()).map_err(|_| "无效的插件下载地址")?;
    validate_store_transition(&validate_store_url(&registry_url)?, &download_url)?;
    let client = app.state::<AppState>().http.clone();
    let archive_bytes = download_bounded(
        &client,
        download_url,
        PACKAGE_TIMEOUT_SECS,
        MAX_ARCHIVE_BYTES,
    )
    .await?;

    let release = entry.release.clone();
    blocking(move || {
        if resolve_registry_url(&app) != registry_url {
            return Err("插件仓库已切换，请刷新后重试".to_owned());
        }
        let state = app.state::<AppState>();
        install_archive_atomically(&archive_bytes, &release, &state.user_plugin_dir)?;
        refresh_after_mutation(&app, &state, &release.id);
        let plugins = state.plugins.read().map_err(|_| "插件注册表不可用")?;
        if !plugins
            .sources(&release.id)
            .contains(&state.user_plugin_dir)
        {
            return Err("安装后无法读取插件状态".to_owned());
        }
        Ok(())
    })
    .await
}

fn reviewed_entry<'a>(
    registry: &'a RemoteRegistry,
    expected: &PluginRelease,
) -> Result<&'a RemotePluginEntry, String> {
    registry
        .plugins
        .iter()
        .find(|item| item.release == *expected && expected.sha256.is_some())
        .ok_or_else(|| "插件版本、校验值或权限已变化，请刷新商店并重新确认".to_owned())
}

#[tauri::command]
pub async fn plugin_store_uninstall(
    plugin_id: String,
    clear_data: Option<bool>,
    app: AppHandle,
) -> Result<(), String> {
    if !valid_id(&plugin_id) {
        return Err("无效的插件 ID".to_owned());
    }

    let _guard = PluginMutationGuard::acquire(&app, &plugin_id)?;

    blocking(move || {
        let state = app.state::<AppState>();
        let matched_dirs = find_user_plugin_dirs(&state.user_plugin_dir, &plugin_id)?;
        if matched_dirs.is_empty() {
            return Err("该插件不是用户已安装的插件（内置插件无法卸载）".to_owned());
        }

        for dir in matched_dirs {
            remove_plugin_path(&dir)?;
        }

        if clear_data.unwrap_or(false) {
            state
                .db
                .plugin_clear_storage(&plugin_id)
                .map_err(str::to_owned)?;
        }

        refresh_after_mutation(&app, &state, &plugin_id);
        Ok(())
    })
    .await
}

fn refresh_after_mutation(app: &AppHandle, state: &AppState, plugin_id: &str) {
    if let Ok(mut active) = state.active_plugin.lock()
        && active.as_deref() == Some(plugin_id)
    {
        *active = None;
    }
    reload_plugins(state);
    let _ = app.emit("plugins:updated", plugin_id);
}

pub(crate) fn resolve_registry_url(app: &AppHandle) -> String {
    let state = app.state::<AppState>();
    let configured = state
        .db
        .setting_get(SETTING_REGISTRY_URL)
        .filter(|value| !value.trim().is_empty())
        .or_else(|| std::env::var("TAO_PLUGIN_REGISTRY_URL").ok());
    let Some(raw) = configured
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    else {
        return DEFAULT_PLUGIN_REGISTRY_URL.to_owned();
    };
    normalize_registry_url(raw)
        .map(String::from)
        .unwrap_or_else(|_| raw.to_owned())
}

/// Normalize user-supplied registry sources so pasting a GitHub repo URL
/// (`https://github.com/owner/repo`, `*.git`, `/actions`, `/releases`, or
/// `git@github.com:owner/repo.git`) automatically resolves to its latest
/// Release `registry.json` endpoint.
pub(crate) fn normalize_registry_url(raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("git@github.com:") {
        let clean = rest.trim_end_matches('/').trim_end_matches(".git");
        let mut parts = clean.split('/');
        if let (Some(owner), Some(repo), None) = (parts.next(), parts.next(), parts.next())
            && !owner.is_empty()
            && !repo.is_empty()
        {
            return validate_store_url(&format!(
                "https://github.com/{owner}/{repo}/releases/latest/download/registry.json"
            ));
        }
    }

    let parsed = validate_store_url(trimmed)?;
    if parsed
        .host_str()
        .is_some_and(|host| host.eq_ignore_ascii_case("github.com"))
    {
        let segments: Vec<&str> = parsed
            .path_segments()
            .map(|iter| iter.filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        if segments.len() >= 2 && !parsed.path().ends_with(".json") {
            let owner = segments[0];
            let repo = segments[1].trim_end_matches(".git");
            let is_repo_page = segments.len() == 2
                || matches!(
                    segments[2],
                    "actions" | "releases" | "tree" | "blob" | "tags"
                );
            if !owner.is_empty() && !repo.is_empty() && is_repo_page {
                return validate_store_url(&format!(
                    "https://github.com/{owner}/{repo}/releases/latest/download/registry.json"
                ));
            }
        }
    }

    Ok(parsed)
}

// A local address is not necessarily a valid development origin. In
// particular, wildcard bind addresses must never be used as destinations.
fn is_loopback_store_url(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback() || ip.is_unspecified(),
        Some(Host::Ipv6(ip)) => {
            let ip = ip.to_canonical();
            ip.is_loopback() || ip.is_unspecified()
        }
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name == "localhost" || name.ends_with(".localhost")
        }
        None => false,
    }
}

fn is_allowed_store_url(url: &Url) -> bool {
    // Detect every local spelling above, but only opt the explicit development
    // hosts into plain HTTP. Unspecified addresses are never destinations.
    let dev_host = match url.host() {
        None => return false,
        Some(Host::Ipv4(ip)) if ip.is_unspecified() => return false,
        Some(Host::Ipv6(ip)) if ip.to_canonical().is_unspecified() => return false,
        Some(Host::Ipv4(ip)) => ip == std::net::Ipv4Addr::LOCALHOST,
        Some(Host::Ipv6(ip)) => ip == std::net::Ipv6Addr::LOCALHOST,
        Some(Host::Domain(name)) => name == "localhost",
    };
    url.scheme() == "https" || (cfg!(debug_assertions) && url.scheme() == "http" && dev_host)
}

fn validate_store_transition(source: &Url, target: &Url) -> Result<(), String> {
    if !is_allowed_store_url(target) {
        return Err("不支持该插件资源地址".to_owned());
    }
    if is_loopback_store_url(target) && !is_loopback_store_url(source) {
        return Err("远端插件资源不能指向本地地址".to_owned());
    }
    Ok(())
}

fn sanitize_remote_icon_url(raw: Option<&str>, local_registry: bool) -> Option<String> {
    let parsed = Url::parse(raw?.trim()).ok()?;
    (is_allowed_store_url(&parsed) && (local_registry || !is_loopback_store_url(&parsed)))
        .then(|| parsed.to_string())
}

fn validate_store_url(raw: &str) -> Result<Url, String> {
    let parsed = Url::parse(raw.trim()).map_err(|_| "无效的仓库或下载地址")?;
    if is_allowed_store_url(&parsed) {
        return Ok(parsed);
    }
    Err(if cfg!(debug_assertions) {
        "仅允许 HTTPS 地址或本地回环 HTTP 调试地址"
    } else {
        "仅允许 HTTPS 地址"
    }
    .to_owned())
}

async fn load_remote_registry(
    app: &AppHandle,
    registry_url: &str,
    force_refresh: bool,
) -> Result<(Arc<RemoteRegistry>, bool), String> {
    if !force_refresh {
        let state = app.state::<AppState>();
        if let Ok(guard) = state.store_cache.lock()
            && let Some(cached) = guard.as_ref()
            && cached.url == registry_url
            && cached.fetched_at.elapsed() < REGISTRY_CACHE_TTL
        {
            return Ok((cached.registry.clone(), true));
        }
    }

    let parsed = validate_store_url(registry_url)?;
    let local_registry = is_loopback_store_url(&parsed);
    let client = app.state::<AppState>().http.clone();
    let bytes = download_bounded(
        &client,
        parsed,
        REGISTRY_TIMEOUT_SECS,
        MAX_REGISTRY_BYTES,
    )
    .await
    .map_err(|error| {
        if error.contains("HTTP 404") {
            "远端未找到 registry.json（HTTP 404）：请确认仓库已推送 v* 标签并成功生成 GitHub Release（仓库源需指向 release 中的 registry.json）".to_owned()
        } else {
            error
        }
    })?;
    let trimmed_bytes = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|idx| &bytes[idx..])
        .unwrap_or(&[]);
    if trimmed_bytes.starts_with(b"<") {
        return Err(
            "仓库源返回的是 HTML 网页而非 JSON，请点击右上角「仓库源 → 恢复默认」并确认已发布 GitHub Release"
                .to_owned(),
        );
    }
    let mut registry: RemoteRegistry = serde_json::from_slice(&bytes)
        .map_err(|error| format!("插件仓库索引 registry.json 解析失败：{error}"))?;

    if registry.schema_version != 1 {
        return Err(format!(
            "不支持的插件仓库索引版本：schemaVersion={}",
            registry.schema_version
        ));
    }

    // Match the first entry used by installation, with one card per plugin ID.
    let mut seen = HashSet::new();
    registry
        .plugins
        .retain(|entry| seen.insert(entry.release.id.clone()));
    // Only a local development registry can supply loopback HTTP icons.
    for entry in &mut registry.plugins {
        entry.icon_url = sanitize_remote_icon_url(entry.icon_url.as_deref(), local_registry);
    }
    let registry = Arc::new(registry);
    {
        let state = app.state::<AppState>();
        if let Ok(mut guard) = state.store_cache.lock() {
            *guard = Some(StoreCache {
                url: registry_url.to_owned(),
                fetched_at: Instant::now(),
                registry: registry.clone(),
            });
        }
    }

    Ok((registry, false))
}

async fn download_bounded(
    client: &reqwest::Client,
    mut url: Url,
    timeout_secs: u64,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut redirects = Redirects::new(timeout_secs, MAX_REDIRECTS);
    loop {
        let mut response = client
            .get(url.clone())
            .timeout(redirects.timeout()?)
            .send()
            .await
            .map_err(|error| format!("拉取远端资源失败：{error}"))?;

        if let Some(next_url) = redirects.next_url(&response)? {
            validate_store_transition(&url, &next_url)?;
            url = next_url;
            continue;
        }

        if !response.status().is_success() {
            return Err(format!(
                "远端服务器返回错误状态：HTTP {}",
                response.status().as_u16()
            ));
        }

        let mut out = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| format!("读取远端响应流失败：{error}"))?
        {
            if out.len().saturating_add(chunk.len()) > max_bytes {
                return Err(format!(
                    "远端文件体积超过限制（上限 {} MB）",
                    max_bytes / (1024 * 1024)
                ));
            }
            out.extend_from_slice(&chunk);
        }
        return Ok(out);
    }
}

fn build_store_items(
    plugins: &PluginRegistry,
    user_dir: &Path,
    entries: &[RemotePluginEntry],
) -> Vec<StorePluginItem> {
    let mut local: HashMap<_, _> = plugins
        .iter()
        .map(|plugin| (plugin.manifest.id.as_str(), plugin))
        .collect();
    let mut items: Vec<_> = entries
        .iter()
        .map(|entry| {
            remote_item(
                entry,
                local.remove(entry.release.id.as_str()),
                plugins,
                user_dir,
            )
        })
        .collect();

    // Keep local plugins manageable when offline, delisted or on a different registry.
    for plugin in plugins
        .iter()
        .filter(|p| local.contains_key(p.manifest.id.as_str()))
    {
        let manifest = &plugin.manifest;
        let (is_user_installed, is_builtin) = origins(plugins, &manifest.id, user_dir);
        items.push(StorePluginItem {
            release: PluginRelease::local(manifest),
            name: manifest.name.clone(),
            installed_version: Some(manifest.version.clone()),
            status: "installed",
            compatible: true,
            incompatible_reason: None,
            is_user_installed,
            is_builtin,
            description: manifest.description.clone(),
            author: manifest.author.clone(),
            category: manifest
                .category
                .clone()
                .unwrap_or_else(|| "工具".to_owned()),
            keywords: manifest.keywords.clone(),
            permission_reasons: manifest.permission_reasons.clone(),
            icon_url: plugin.icon_url.clone(),
            size_bytes: 0,
        });
    }
    items
}

fn origins(plugins: &PluginRegistry, id: &str, user_dir: &Path) -> (bool, bool) {
    let roots = plugins.sources(id);
    (
        roots.iter().any(|root| root == user_dir),
        roots.iter().any(|root| root != user_dir),
    )
}

fn remote_item(
    entry: &RemotePluginEntry,
    installed: Option<&InstalledPlugin>,
    plugins: &PluginRegistry,
    user_dir: &Path,
) -> StorePluginItem {
    let (user, builtin) = origins(plugins, &entry.release.id, user_dir);
    build_single_store_item(
        entry,
        installed.map(|p| p.manifest.version.clone()),
        installed
            .and_then(|p| p.icon_url.clone())
            .or_else(|| entry.icon_url.clone()),
        user,
        builtin,
        env!("CARGO_PKG_VERSION"),
    )
}

fn build_single_store_item(
    entry: &RemotePluginEntry,
    installed_version: Option<String>,
    icon_url: Option<String>,
    is_user_installed: bool,
    is_builtin: bool,
    host_version: &str,
) -> StorePluginItem {
    let incompatible_reason = check_compatibility(entry, host_version);
    let compatible = incompatible_reason.is_none();

    let status = if let Some(ref local_ver) = installed_version {
        if compatible && is_remote_newer(&entry.release.version, local_ver) {
            "update_available"
        } else {
            "installed"
        }
    } else if compatible {
        "not_installed"
    } else {
        "incompatible"
    };

    StorePluginItem {
        release: entry.release.clone(),
        name: entry.name.clone(),
        installed_version,
        status,
        compatible,
        incompatible_reason,
        is_user_installed,
        is_builtin,
        description: entry.description.clone(),
        author: entry.author.clone(),
        category: entry
            .category
            .clone()
            .filter(|cat| !cat.trim().is_empty())
            .unwrap_or_else(|| "工具".to_owned()),
        keywords: entry.keywords.clone(),
        permission_reasons: entry.permission_reasons.clone(),
        icon_url,
        size_bytes: entry.size_bytes,
    }
}

fn check_compatibility(entry: &RemotePluginEntry, host_version: &str) -> Option<String> {
    let release = &entry.release;
    if let Err(reason) = release.digest() {
        return Some(reason);
    }
    if release.api_version != 1 {
        return Some(format!(
            "不兼容的插件 API 版本（v{}，当前宿主仅支持 v1）",
            release.api_version
        ));
    }
    if let Some(min_raw) = release.min_host_version.as_deref() {
        let (Ok(min_ver), Ok(cur_ver)) = (
            Version::parse(min_raw.trim()),
            Version::parse(host_version.trim()),
        ) else {
            return Some("无效的最低宿主版本要求".to_owned());
        };
        if cur_ver < min_ver {
            return Some(format!("需要 Tao Launcher v{min_ver} 或更高版本"));
        }
    }
    None
}

fn is_remote_newer(remote_raw: &str, local_raw: &str) -> bool {
    match (
        Version::parse(remote_raw.trim()),
        Version::parse(local_raw.trim()),
    ) {
        (Ok(remote), Ok(local)) => remote > local,
        _ => remote_raw.trim() != local_raw.trim(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installation_requires_the_release_shown_on_the_card() {
        let registry: RemoteRegistry = serde_json::from_value(serde_json::json!({
            "plugins": [{
                "id":"com.tao.calc", "name":"Calc", "version":"1.0.0",
                "downloadUrl":"https://example.com/calc.tao", "sha256":"a".repeat(64),
                "permissions":["network"], "networkAllow":["example.com"]
            }]
        }))
        .unwrap();
        let card = build_single_store_item(&registry.plugins[0], None, None, false, false, "0.4.2");
        let preview = serde_json::to_value(card).unwrap();
        let expected: PluginRelease = serde_json::from_value(preview.clone()).unwrap();
        assert_eq!(expected.api_version, 1);
        assert!(reviewed_entry(&registry, &expected).is_ok());
        for (field, value) in [
            ("version", serde_json::json!("1.0.1")),
            ("sha256", serde_json::json!("b".repeat(64))),
            ("apiVersion", serde_json::json!(2)),
            ("minHostVersion", serde_json::json!("0.6.0")),
            ("permissions", serde_json::json!([])),
            ("networkAllow", serde_json::json!(["other.example.com"])),
        ] {
            let mut old = preview.clone();
            old[field] = value;
            let old = serde_json::from_value(old).unwrap();
            assert!(reviewed_entry(&registry, &old).is_err(), "{field}");
        }
    }

    #[test]
    fn computes_semver_update_and_compatibility_status() {
        let base = RemotePluginEntry {
            release: PluginRelease {
                id: "com.tao.calc".to_owned(),
                version: "1.2.0".to_owned(),
                api_version: 1,
                min_host_version: Some("0.2.0".to_owned()),
                permissions: vec![],
                network_allow: vec![],
                sha256: Some("a".repeat(64)),
            },
            name: "计算稿纸".to_owned(),
            description: String::new(),
            author: "Tao".to_owned(),
            category: Some("效率".to_owned()),
            keywords: vec![],
            permission_reasons: HashMap::new(),
            icon_url: None,
            download_url: "https://example.com/calc.tao".to_owned(),
            size_bytes: 1024,
        };

        let not_installed = build_single_store_item(&base, None, None, false, false, "0.2.0");
        assert_eq!(not_installed.status, "not_installed");

        let update =
            build_single_store_item(&base, Some("1.1.0".to_owned()), None, true, false, "0.2.0");
        assert_eq!(update.status, "update_available");

        let current =
            build_single_store_item(&base, Some("1.2.0".to_owned()), None, true, false, "0.2.0");
        assert_eq!(current.status, "installed");

        let too_old_host = build_single_store_item(&base, None, None, false, false, "0.1.0");
        assert_eq!(too_old_host.status, "incompatible");
        assert!(!too_old_host.compatible);

        let local =
            build_single_store_item(&base, Some("1.1.0".to_owned()), None, true, false, "0.1.0");
        assert_eq!(local.status, "installed");
        assert!(!local.compatible);
        assert!(local.is_user_installed);
    }

    #[test]
    fn offline_catalog_keeps_local_plugins_and_their_origins() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../plugins/examples");
        let plugins = PluginRegistry::load(&root);
        let items = build_store_items(&plugins, &root, &[]);
        let json = items
            .iter()
            .find(|p| p.release.id == "com.tao.json-format")
            .unwrap();
        assert_eq!(json.status, "installed");
        assert!(json.is_user_installed);
        assert!(!json.is_builtin);
    }

    #[test]
    fn normalizes_github_repo_and_page_urls_to_latest_registry() {
        let expected =
            "https://github.com/tao-launcher/tao-plugins/releases/latest/download/registry.json";
        for input in [
            "https://github.com/tao-launcher/tao-plugins",
            "https://github.com/tao-launcher/tao-plugins.git",
            "https://github.com/tao-launcher/tao-plugins/actions",
            "https://github.com/tao-launcher/tao-plugins/releases",
            "git@github.com:tao-launcher/tao-plugins.git",
        ] {
            assert_eq!(normalize_registry_url(input).unwrap().as_str(), expected);
        }

        let pinned =
            "https://github.com/tao-launcher/tao-plugins/releases/download/v0.2.0/registry.json";
        assert_eq!(normalize_registry_url(pinned).unwrap().as_str(), pinned);
    }

    #[test]
    fn network_store_follows_redirects_and_bounds_the_body() {
        use crate::http::tests::{OK, serve};
        tauri::async_runtime::block_on(async {
            let (client, url, server) = serve(&[
                "307 Temporary Redirect\r\nLocation: /package\r\nContent-Length: 0\r\n\r\n",
                OK,
            ])
            .await;
            let result = download_bounded(&client, url, 3, 4).await;
            if cfg!(debug_assertions) {
                assert_eq!(result.unwrap(), b"done");
                assert!(server.await.unwrap()[1].starts_with("GET /package "));
            } else {
                assert!(result.is_err());
                server.abort();
            }
            let (client, url, server) = serve(&[OK]).await;
            assert!(
                download_bounded(&client, url, 3, 3)
                    .await
                    .unwrap_err()
                    .contains("超过限制")
            );
            server.await.unwrap();
        });
    }

    #[test]
    fn remote_store_resources_cannot_be_local_or_unspecified() {
        let registry = Url::parse("https://example.org/registry.json").unwrap();
        for host in [
            "127.0.0.1",
            "127.0.0.2",
            "[::1]",
            "0.0.0.0",
            "[::]",
            "localhost.",
            "dev.localhost",
            "dev.localhost.",
            "[::ffff:127.0.0.1]",
            "[::ffff:0.0.0.0]",
        ] {
            let url = Url::parse(&format!("https://{host}/plugin")).unwrap();
            assert!(is_loopback_store_url(&url));
            assert!(validate_store_transition(&registry, &url).is_err());
            assert!(sanitize_remote_icon_url(Some(url.as_str()), false).is_none());
        }
        for host in [
            "127.0.0.2",
            "dev.localhost",
            "localhost.",
            "[::]",
            "0.0.0.0",
        ] {
            assert!(validate_store_url(&format!("http://{host}/registry.json")).is_err());
        }
        for host in ["0.0.0.0", "[::]", "[::ffff:0.0.0.0]"] {
            assert!(validate_store_url(&format!("https://{host}/registry.json")).is_err());
        }
        assert_eq!(
            validate_store_url("http://[::1]:8080/index.json").is_ok(),
            cfg!(debug_assertions)
        );
        let error = validate_store_url("http://example.org").unwrap_err();
        assert_eq!(error.contains("调试"), cfg!(debug_assertions));
    }

    #[test]
    fn store_urls_require_https_except_loopback_in_debug() {
        assert!(is_allowed_store_url(
            &Url::parse("https://example.com/registry.json").unwrap()
        ));
        assert!(!is_allowed_store_url(
            &Url::parse("http://example.com/registry.json").unwrap()
        ));
        assert!(!is_allowed_store_url(
            &Url::parse("file:///etc/passwd").unwrap()
        ));
        let loopback = is_allowed_store_url(&Url::parse("http://127.0.0.1:8000/r.json").unwrap());
        assert_eq!(loopback, cfg!(debug_assertions));
        assert!(is_loopback_store_url(
            &Url::parse("http://localhost:8000/r.json").unwrap()
        ));
        assert!(!is_loopback_store_url(
            &Url::parse("https://example.com/r.json").unwrap()
        ));
    }

    #[test]
    fn remote_store_icons_must_use_https() {
        assert_eq!(
            sanitize_remote_icon_url(Some("https://cdn.example.com/icon.png"), false).as_deref(),
            Some("https://cdn.example.com/icon.png")
        );
        assert_eq!(
            sanitize_remote_icon_url(Some("http://127.0.0.1:8080/icon.png"), false),
            None
        );
        assert_eq!(
            sanitize_remote_icon_url(Some("javascript:alert(1)"), true),
            None
        );
        assert_eq!(sanitize_remote_icon_url(None, false), None);
        assert_eq!(
            sanitize_remote_icon_url(Some("http://example.com/icon.png"), true),
            None
        );
        for host in ["localhost", "127.0.0.1", "[::1]"] {
            let url = Url::parse(&format!("http://{host}:8080/registry.json")).unwrap();
            let icon = url.join("icon.png").unwrap();
            assert_eq!(
                sanitize_remote_icon_url(Some(icon.as_str()), is_loopback_store_url(&url))
                    .as_deref(),
                cfg!(debug_assertions).then_some(icon.as_str())
            );
        }
    }
}
