use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use semver::Version;
use serde::{Deserialize, Serialize};
use tao_plugin_host::{InstalledPlugin, PluginRegistry, valid_id};
use tauri::{AppHandle, Emitter, Manager};
use url::Url;

use crate::db::SETTING_REGISTRY_URL;
use crate::plugin_archive::{
    MAX_ARCHIVE_BYTES, PluginRelease, find_user_plugin_dirs, install_archive_atomically,
    remove_plugin_path,
};
use crate::state::{AppState, reload_plugins};

pub const DEFAULT_PLUGIN_REGISTRY_URL: &str =
    "https://github.com/DongXiaojian/tao-plugins/releases/latest/download/registry.json";

const REGISTRY_CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const REGISTRY_TIMEOUT_SECS: u64 = 15;
const PACKAGE_TIMEOUT_SECS: u64 = 30;
const MAX_REDIRECTS: usize = 6;
const MAX_REGISTRY_BYTES: usize = 5 * 1024 * 1024;

fn default_one() -> u32 {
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
    #[serde(default = "default_one")]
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
    pub homepage: Option<String>,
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
    pub homepage: Option<String>,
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
pub fn plugin_store_config(app: AppHandle) -> StoreConfig {
    StoreConfig {
        registry_url: resolve_registry_url(&app),
        default_registry_url: DEFAULT_PLUGIN_REGISTRY_URL,
    }
}

#[tauri::command]
pub async fn plugin_store_list(
    force_refresh: Option<bool>,
    app: AppHandle,
) -> Result<StoreCatalogResponse, String> {
    let registry_url = resolve_registry_url(&app);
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

    if resolve_registry_url(&app) != registry_url {
        return Err("插件仓库已切换，请刷新后重试".to_owned());
    }
    let (registry, _) = load_remote_registry(&app, &registry_url, false).await?;

    let entry = reviewed_entry(&registry, &expected)?;

    if let Some(reason) = check_compatibility(entry, env!("CARGO_PKG_VERSION")) {
        return Err(reason);
    }

    let download_url = validate_store_url(&entry.download_url)?;
    let archive_bytes =
        download_bounded(download_url, PACKAGE_TIMEOUT_SECS, MAX_ARCHIVE_BYTES).await?;

    let state = app.state::<AppState>();
    let user_plugin_dir = state.user_plugin_dir.clone();
    let release = entry.release.clone();
    let install_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if resolve_registry_url(&install_app) != registry_url {
            return Err("插件仓库已切换，请刷新后重试".to_owned());
        }
        install_archive_atomically(&archive_bytes, &release, &user_plugin_dir)
    })
    .await
    .map_err(|error| format!("安装任务异常终止：{error}"))??;

    refresh_after_mutation(&app, &state, plugin_id);
    let plugins = state.plugins.read().map_err(|_| "插件注册表不可用")?;
    if !plugins.sources(plugin_id).contains(&state.user_plugin_dir) {
        return Err("安装后无法读取插件状态".to_owned());
    }
    Ok(())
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
pub fn plugin_store_uninstall(
    plugin_id: String,
    clear_data: Option<bool>,
    app: AppHandle,
) -> Result<(), String> {
    if !valid_id(&plugin_id) {
        return Err("无效的插件 ID".to_owned());
    }

    let _guard = PluginMutationGuard::acquire(&app, &plugin_id)?;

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
    if let Some(saved) = state.db.setting_get(SETTING_REGISTRY_URL) {
        let trimmed = saved.trim();
        if !trimmed.is_empty() {
            return normalize_registry_url(trimmed)
                .map(String::from)
                .unwrap_or_else(|_| trimmed.to_owned());
        }
    }
    if let Ok(env_url) = std::env::var("TAO_PLUGIN_REGISTRY_URL") {
        let trimmed = env_url.trim();
        if !trimmed.is_empty() {
            return normalize_registry_url(trimmed)
                .map(String::from)
                .unwrap_or_else(|_| trimmed.to_owned());
        }
    }
    DEFAULT_PLUGIN_REGISTRY_URL.to_owned()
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

fn is_allowed_store_url(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    match url.scheme() {
        "https" => true,
        "http" => matches!(
            host.to_ascii_lowercase().as_str(),
            "localhost" | "127.0.0.1"
        ),
        _ => false,
    }
}

fn validate_store_url(raw: &str) -> Result<Url, String> {
    let parsed = Url::parse(raw.trim()).map_err(|_| format!("无效的仓库或下载地址：{raw}"))?;
    if !is_allowed_store_url(&parsed) {
        return Err(format!(
            "仅允许 HTTPS 地址（或本地调试地址 http://127.0.0.1 / localhost）：{raw}"
        ));
    }
    Ok(parsed)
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
    let bytes = download_bounded(parsed, REGISTRY_TIMEOUT_SECS, MAX_REGISTRY_BYTES)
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
    url: Url,
    timeout_secs: u64,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            attempt.error("重定向次数过多")
        } else if !is_allowed_store_url(attempt.url()) {
            attempt.error("重定向目标协议不受支持（禁止降级为非安全 HTTP）")
        } else {
            attempt.follow()
        }
    });

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(concat!("Tao/", env!("CARGO_PKG_VERSION")))
        .redirect(redirect_policy)
        .build()
        .map_err(|error| format!("网络客户端初始化失败：{error}"))?;

    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|error| format!("拉取远端资源失败：{error}"))?;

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

    Ok(out)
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
            homepage: manifest.homepage.clone(),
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
        homepage: entry.homepage.clone(),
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
            return Some(format!("需要 Tao v{min_ver} 或更高版本"));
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
            homepage: None,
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
            "https://github.com/DongXiaojian/tao-plugins/releases/latest/download/registry.json";
        for input in [
            "https://github.com/DongXiaojian/tao-plugins",
            "https://github.com/DongXiaojian/tao-plugins.git",
            "https://github.com/DongXiaojian/tao-plugins/actions",
            "https://github.com/DongXiaojian/tao-plugins/releases",
            "git@github.com:DongXiaojian/tao-plugins.git",
        ] {
            assert_eq!(normalize_registry_url(input).unwrap().as_str(), expected);
        }

        let pinned =
            "https://github.com/DongXiaojian/tao-plugins/releases/download/v0.2.0/registry.json";
        assert_eq!(normalize_registry_url(pinned).unwrap().as_str(), pinned);
    }
}
