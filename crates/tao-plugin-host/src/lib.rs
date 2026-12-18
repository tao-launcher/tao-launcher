//! Tao v1 native plugin host: manifest loading, multi-root discovery, asset
//! resolution, fuzzy search, declared-permission checks and network allowlists.

mod matcher;

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tao_core::{ResultItem, ResultKind};
use tao_search::{SearchTerms, normalize_query};
use url::Url;

pub use matcher::PluginMatchRule;

pub const PLUGIN_PROTOCOL_SCHEME: &str = "taoplugin";
pub const MAX_STORAGE_KEY_BYTES: usize = 256;
pub const MAX_STORAGE_VALUE_BYTES: usize = 64 * 1024;
pub const DEFAULT_PLUGIN_HEIGHT: u32 = 500;
pub const MIN_PLUGIN_HEIGHT: u32 = 320;
pub const MAX_PLUGIN_HEIGHT: u32 = 640;

fn default_version_one() -> u32 {
    1
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiConfig {
    #[serde(default)]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    #[serde(default = "default_version_one")]
    pub manifest_version: u32,
    #[serde(default = "default_version_one")]
    pub api_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub min_host_version: Option<String>,
    pub entry: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub matches: Vec<PluginMatchRule>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub permission_reasons: HashMap<String, String>,
    #[serde(default)]
    pub network_allow: Vec<String>,
    #[serde(default)]
    pub ui: PluginUiConfig,
    /// Optional localhost dev server URL (honored only in debug builds).
    #[serde(default)]
    pub dev_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct InstalledPlugin {
    pub manifest: PluginManifest,
    pub dir: PathBuf,
    pub entry_url: String,
    pub icon_url: Option<String>,
    pub requested_height: u32,
    terms: SearchTerms,
    matcher: matcher::PluginMatcher,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetResolveError {
    PluginNotFound,
    InvalidPath,
    DisallowedExtension,
}

#[derive(Debug, Default, Clone)]
pub struct PluginRegistry {
    plugins: Vec<InstalledPlugin>,
    // Keep all source roots even when a user plugin overrides a bundled copy.
    sources: HashMap<String, Vec<PathBuf>>,
}

impl PluginRegistry {
    pub fn load(root: &Path) -> Self {
        Self::load_from_roots(&[root.to_path_buf()])
    }

    /// Scan multiple plugin root directories in order. If the same `manifest.id`
    /// appears in a later root (for example user-installed plugins overriding
    /// built-in examples), the later definition wins.
    pub fn load_from_roots(roots: &[PathBuf]) -> Self {
        let mut by_id: HashMap<String, InstalledPlugin> = HashMap::new();

        let mut sources = HashMap::<String, Vec<PathBuf>>::new();
        for root in roots {
            for plugin in load_plugins_in_dir(root) {
                sources
                    .entry(plugin.manifest.id.clone())
                    .or_default()
                    .push(root.clone());
                by_id.insert(plugin.manifest.id.clone(), plugin);
            }
        }

        let mut plugins: Vec<InstalledPlugin> = by_id.into_values().collect();
        plugins.sort_by(|left, right| left.manifest.name.cmp(&right.manifest.name));

        Self { plugins, sources }
    }

    pub fn iter(&self) -> impl Iterator<Item = &InstalledPlugin> {
        self.plugins.iter()
    }

    pub fn sources(&self, id: &str) -> &[PathBuf] {
        self.sources.get(id).map(Vec::as_slice).unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.plugins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&InstalledPlugin> {
        self.plugins.iter().find(|plugin| plugin.manifest.id == id)
    }

    pub fn search(&self, query: &str, allow_empty: bool, limit: usize) -> Vec<ResultItem> {
        let query = normalize_query(query);
        if query.is_empty() && !allow_empty {
            return Vec::new();
        }

        let mut matches: Vec<ResultItem> = self
            .plugins
            .iter()
            .filter_map(|plugin| {
                let score = if query.is_empty() {
                    300.0
                } else {
                    plugin
                        .terms
                        .score(&query, |score| (score - 40.0).max(260.0))?
                };

                let subtitle = if plugin.manifest.description.is_empty() {
                    format!("插件 · v{}", plugin.manifest.version)
                } else {
                    plugin.manifest.description.clone()
                };

                Some(ResultItem {
                    id: format!("plugin:{}", plugin.manifest.id),
                    kind: ResultKind::Plugin,
                    title: plugin.manifest.name.clone(),
                    subtitle,
                    hint: "进入 ↩".to_owned(),
                    icon: plugin.icon_url.clone(),
                    score,
                    match_type: None,
                })
            })
            .collect();

        matches.sort_by(|left, right| {
            right
                .score
                .partial_cmp(&left.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.title.cmp(&right.title))
        });
        matches.truncate(limit);
        matches
    }

    /// Infer the most relevant installed plugins for a content query (such as a
    /// math expression, JSON payload, IP/CIDR block, URL, color, or English text
    /// when `allow_weak` is true). Plugins already listed in `excluded_ids` are
    /// skipped to avoid duplicate rows.
    pub fn infer(
        &self,
        query: &str,
        allow_weak: bool,
        excluded_ids: &HashSet<String>,
        limit: usize,
    ) -> Vec<ResultItem> {
        let trimmed = query.trim();
        if trimmed.is_empty() || limit == 0 {
            return Vec::new();
        }

        let detected = matcher::DetectedIntents::detect(trimmed, allow_weak);

        let mut inferred: Vec<ResultItem> = self
            .plugins
            .iter()
            .filter(|plugin| !excluded_ids.contains(&plugin.manifest.id))
            .filter_map(|plugin| {
                let outcome = plugin.matcher.evaluate(&detected)?;
                Some(ResultItem {
                    id: format!("plugin:{}", plugin.manifest.id),
                    kind: ResultKind::Plugin,
                    title: plugin.manifest.name.clone(),
                    subtitle: format!("智能推荐 · {}", outcome.label),
                    hint: "带入输入 ↩".to_owned(),
                    icon: plugin.icon_url.clone(),
                    score: outcome.score,
                    match_type: Some(outcome.match_type),
                })
            })
            .collect();

        inferred.sort_by(|left, right| {
            right
                .score
                .partial_cmp(&left.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.title.cmp(&right.title))
        });
        inferred.truncate(limit);
        inferred
    }

    /// Resolve a relative asset path inside an installed plugin directory,
    /// enforcing canonical prefix containment and MIME extension allowlisting.
    pub fn resolve_asset(
        &self,
        plugin_id: &str,
        relative_path: &str,
    ) -> Result<(PathBuf, &'static str), AssetResolveError> {
        let plugin = self
            .get(plugin_id)
            .ok_or(AssetResolveError::PluginNotFound)?;
        let clean = relative_path.trim_start_matches('/');
        if clean.is_empty() {
            return Err(AssetResolveError::InvalidPath);
        }

        let canonical = std::fs::canonicalize(plugin.dir.join(clean))
            .map_err(|_| AssetResolveError::InvalidPath)?;
        if !canonical.starts_with(&plugin.dir) || !canonical.is_file() {
            return Err(AssetResolveError::InvalidPath);
        }

        let mime = allowed_asset_mime(&canonical).ok_or(AssetResolveError::DisallowedExtension)?;
        Ok((canonical, mime))
    }

    /// Verify that a plugin exists and declared the requested capability in its
    /// `plugin.json` (`storage` is granted by default).
    pub fn check_permission(&self, plugin_id: &str, capability: &str) -> Result<(), String> {
        let plugin = self.get(plugin_id).ok_or_else(|| "插件不存在".to_owned())?;

        if capability == "storage" {
            return Ok(());
        }

        let granted = plugin.manifest.permissions.iter().any(|declared| {
            declared == capability
                || (declared == "clipboard"
                    && matches!(capability, "clipboard.read" | "clipboard.write"))
        });

        if granted {
            Ok(())
        } else {
            Err(format!("插件未在 plugin.json 中声明权限：{capability}"))
        }
    }

    /// Validate `http.fetch` permission, HTTPS scheme (with localhost HTTP
    /// allowed in debug builds), and `networkAllow` domain allowlist. Also
    /// returns the plugin's `network_allow` list for redirect verification.
    pub fn validate_network_request(
        &self,
        plugin_id: &str,
        raw_url: &str,
    ) -> Result<(Url, Vec<String>), String> {
        self.check_permission(plugin_id, "network")?;
        let plugin = self.get(plugin_id).ok_or_else(|| "插件不存在".to_owned())?;

        let parsed = Url::parse(raw_url).map_err(|_| "无效的请求 URL".to_owned())?;
        if !is_allowed_network_scheme_and_host(&parsed, &plugin.manifest.network_allow) {
            return Err(format!(
                "请求域名未列入 plugin.json 的 networkAllow 白名单或非 HTTPS：{raw_url}"
            ));
        }

        Ok((parsed, plugin.manifest.network_allow.clone()))
    }

    pub fn validate_storage_key(&self, plugin_id: &str, key: &str) -> Result<(), &'static str> {
        if self.get(plugin_id).is_none() {
            return Err("插件不存在");
        }
        if key.is_empty() || key.len() > MAX_STORAGE_KEY_BYTES {
            return Err("无效的 storage key");
        }
        Ok(())
    }

    pub fn validate_storage_write(
        &self,
        plugin_id: &str,
        key: &str,
        value: &str,
    ) -> Result<(), &'static str> {
        self.validate_storage_key(plugin_id, key)?;
        if value.len() > MAX_STORAGE_VALUE_BYTES {
            return Err("storage value 超过 64KB");
        }
        Ok(())
    }
}

pub fn is_allowed_network_scheme_and_host(url: &Url, allowlist: &[String]) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host_lower = host.to_ascii_lowercase();

    match url.scheme() {
        "https" => {}
        "http"
            if cfg!(debug_assertions)
                && matches!(host_lower.as_str(), "localhost" | "127.0.0.1") => {}
        _ => return false,
    }

    allowlist
        .iter()
        .any(|pattern| domain_matches_pattern(&host_lower, pattern))
}

fn domain_matches_pattern(host_lower: &str, raw_pattern: &str) -> bool {
    let pattern = raw_pattern.trim().to_ascii_lowercase();
    if pattern.is_empty() {
        return false;
    }
    if let Some(suffix) = pattern.strip_prefix("*.") {
        // `*.example.com` matches `api.example.com` and `a.b.example.com`,
        // but neither `example.com` nor `evilexample.com`.
        !suffix.is_empty()
            && host_lower.len() > suffix.len() + 1
            && host_lower.ends_with(suffix)
            && host_lower.as_bytes()[host_lower.len() - suffix.len() - 1] == b'.'
    } else {
        host_lower == pattern
    }
}

pub fn allowed_asset_mime(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(OsStr::to_str)?
        .to_ascii_lowercase();
    match ext.as_str() {
        "html" => Some("text/html; charset=utf-8"),
        "js" | "mjs" => Some("text/javascript; charset=utf-8"),
        "css" => Some("text/css; charset=utf-8"),
        "json" => Some("application/json; charset=utf-8"),
        "svg" => Some("image/svg+xml"),
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "ico" => Some("image/x-icon"),
        "woff2" => Some("font/woff2"),
        _ => None,
    }
}

fn is_allowed_icon_mime(mime: &str) -> bool {
    mime.starts_with("image/")
}

/// Validate and load a single plugin directory containing `plugin.json` and its
/// entry HTML asset.
pub fn validate_plugin_dir(dir: &Path) -> Result<InstalledPlugin, String> {
    if !dir.is_dir() {
        return Err("插件路径不是目录".to_owned());
    }

    let manifest_text = std::fs::read_to_string(dir.join("plugin.json"))
        .map_err(|_| "缺少或无法读取 plugin.json".to_owned())?;
    let manifest = serde_json::from_str::<PluginManifest>(&manifest_text)
        .map_err(|error| format!("plugin.json 解析失败：{error}"))?;

    if manifest.manifest_version != 1 {
        return Err(format!(
            "不支持的 manifestVersion：{}",
            manifest.manifest_version
        ));
    }
    if manifest.api_version != 1 {
        return Err(format!("不支持的 apiVersion：{}", manifest.api_version));
    }
    if !valid_id(&manifest.id) {
        return Err(format!("无效的插件 ID：{}", manifest.id));
    }
    if manifest.name.trim().is_empty() {
        return Err("插件名称不能为空".to_owned());
    }

    let root_canonical = std::fs::canonicalize(dir).map_err(|_| "无法解析插件根目录".to_owned())?;
    let entry_canonical = std::fs::canonicalize(dir.join(&manifest.entry))
        .map_err(|_| format!("入口文件不存在：{}", manifest.entry))?;
    if !entry_canonical.starts_with(&root_canonical) || !entry_canonical.is_file() {
        return Err("入口文件路径越界或不是普通文件".to_owned());
    }
    if allowed_asset_mime(&entry_canonical) != Some("text/html; charset=utf-8") {
        return Err("插件入口必须为 .html 文件".to_owned());
    }

    let entry_rel = entry_canonical
        .strip_prefix(&root_canonical)
        .map_err(|_| "无法计算入口相对路径".to_owned())?;
    let entry_rel_url =
        relative_url_path(entry_rel).ok_or_else(|| "入口路径包含无效字符".to_owned())?;

    let entry_url = resolve_dev_url(manifest.dev_url.as_deref()).unwrap_or_else(|| {
        format!(
            "{PLUGIN_PROTOCOL_SCHEME}://localhost/{}/{}",
            manifest.id, entry_rel_url
        )
    });

    let icon_url = manifest.icon.as_deref().and_then(|icon_rel| {
        let icon_canonical = std::fs::canonicalize(dir.join(icon_rel)).ok()?;
        if !icon_canonical.starts_with(&root_canonical) || !icon_canonical.is_file() {
            return None;
        }
        let mime = allowed_asset_mime(&icon_canonical)?;
        if !is_allowed_icon_mime(mime) {
            return None;
        }
        let rel = icon_canonical.strip_prefix(&root_canonical).ok()?;
        let url_path = relative_url_path(rel)?;
        Some(format!(
            "{PLUGIN_PROTOCOL_SCHEME}://localhost/{}/{}",
            manifest.id, url_path
        ))
    });

    let requested_height = manifest
        .ui
        .height
        .unwrap_or(DEFAULT_PLUGIN_HEIGHT)
        .clamp(MIN_PLUGIN_HEIGHT, MAX_PLUGIN_HEIGHT);

    Ok(InstalledPlugin {
        terms: SearchTerms::new(&manifest.name, &manifest.keywords),
        matcher: matcher::PluginMatcher::new(&manifest),
        manifest,
        dir: root_canonical,
        entry_url,
        icon_url,
        requested_height,
    })
}

fn load_plugins_in_dir(root: &Path) -> Vec<InstalledPlugin> {
    let Ok(read_dir) = std::fs::read_dir(root) else {
        return Vec::new();
    };

    let mut plugins = Vec::new();
    for entry in read_dir.flatten() {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let dir = entry.path();
        if let Ok(plugin) = validate_plugin_dir(&dir) {
            plugins.push(plugin);
        }
    }
    plugins
}

fn relative_url_path(rel: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for component in rel.components() {
        let std::path::Component::Normal(segment) = component else {
            return None;
        };
        parts.push(segment.to_str()?);
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn resolve_dev_url(raw: Option<&str>) -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let candidate = raw?.trim();
    let parsed = Url::parse(candidate).ok()?;
    if parsed.scheme() != "http" {
        return None;
    }
    match parsed.host_str()? {
        "localhost" | "127.0.0.1" => Some(parsed.to_string()),
        _ => None,
    }
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || ".-_".contains(character))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tao_core::now_secs;

    fn temp_plugin_root(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "tao-plugin-{tag}-{}-{}",
            std::process::id(),
            now_secs()
        ))
    }

    #[test]
    fn validates_plugin_ids() {
        assert!(valid_id("com.tao.json-format_1"));
        assert!(!valid_id(""));
        assert!(!valid_id("../escape"));
        assert!(!valid_id("invalid space"));
    }

    #[test]
    fn rejects_traversal_resolves_assets_and_supports_fuzzy_pinyin() {
        let root = temp_plugin_root("traversal");
        let valid_dir = root.join("json");
        let bad_dir = root.join("evil");
        std::fs::create_dir_all(&valid_dir).unwrap();
        std::fs::create_dir_all(&bad_dir).unwrap();
        std::fs::write(root.join("outside.html"), "<p>secret</p>").unwrap();

        std::fs::write(
            valid_dir.join("plugin.json"),
            r#"{
              "id": "com.tao.json",
              "name": "JSON 格式化",
              "version": "1.0.0",
              "entry": "index.html",
              "icon": "icon.svg",
              "keywords": ["美化"],
              "permissions": ["clipboard.read", "network"],
              "networkAllow": ["api.example.com", "*.deepl.com"]
            }"#,
        )
        .unwrap();
        std::fs::write(valid_dir.join("index.html"), "<main>ok</main>").unwrap();
        std::fs::write(valid_dir.join("app.js"), "console.log(1);").unwrap();
        std::fs::write(valid_dir.join("icon.svg"), "<svg></svg>").unwrap();
        std::fs::write(valid_dir.join("secret.sh"), "echo nope").unwrap();

        std::fs::write(
            bad_dir.join("plugin.json"),
            r#"{"id":"com.tao.evil","name":"Evil","version":"1.0.0","entry":"../outside.html"}"#,
        )
        .unwrap();

        let registry = PluginRegistry::load(&root);
        assert_eq!(registry.len(), 1);
        assert!(registry.get("com.tao.evil").is_none());

        // Fuzzy pinyin & keyword search
        let found = registry.search("gsh", false, 5);
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].icon.as_deref(),
            Some("taoplugin://localhost/com.tao.json/icon.svg")
        );
        assert_eq!(registry.search("meihua", false, 5).len(), 1);

        // Safe asset resolution
        assert!(registry.resolve_asset("com.tao.json", "app.js").is_ok());
        assert_eq!(
            registry.resolve_asset("com.tao.json", "../outside.html"),
            Err(AssetResolveError::InvalidPath)
        );
        assert_eq!(
            registry.resolve_asset("com.tao.json", "secret.sh"),
            Err(AssetResolveError::DisallowedExtension)
        );

        // Declared permissions & network domain allowlist
        assert!(registry.check_permission("com.tao.json", "storage").is_ok());
        assert!(
            registry
                .check_permission("com.tao.json", "clipboard.read")
                .is_ok()
        );
        assert!(
            registry
                .check_permission("com.tao.json", "clipboard.write")
                .is_err()
        );
        assert!(
            registry
                .validate_network_request("com.tao.json", "https://api.example.com/v1")
                .is_ok()
        );
        assert!(
            registry
                .validate_network_request("com.tao.json", "https://api-free.deepl.com/v2/translate")
                .is_ok()
        );
        assert!(
            registry
                .validate_network_request("com.tao.json", "https://deepl.com/v2")
                .is_err()
        );
        assert!(
            registry
                .validate_network_request("com.tao.json", "http://api.example.com/v1")
                .is_err()
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn later_plugin_root_overrides_earlier_root_with_same_id() {
        let builtin = temp_plugin_root("builtin");
        let user = temp_plugin_root("user");
        let p1 = builtin.join("json");
        let p2 = user.join("json-custom");
        std::fs::create_dir_all(&p1).unwrap();
        std::fs::create_dir_all(&p2).unwrap();

        std::fs::write(
            p1.join("plugin.json"),
            r#"{"id":"com.tao.json","name":"BuiltIn JSON","version":"1.0.0","entry":"index.html"}"#,
        )
        .unwrap();
        std::fs::write(p1.join("index.html"), "builtin").unwrap();

        std::fs::write(
            p2.join("plugin.json"),
            r#"{"id":"com.tao.json","name":"User JSON","version":"2.0.0","entry":"index.html"}"#,
        )
        .unwrap();
        std::fs::write(p2.join("index.html"), "user").unwrap();

        let registry = PluginRegistry::load_from_roots(&[builtin.clone(), user.clone()]);
        assert_eq!(registry.len(), 1);
        assert_eq!(
            registry.sources("com.tao.json"),
            &[builtin.clone(), user.clone()]
        );
        assert_eq!(
            registry.get("com.tao.json").unwrap().manifest.version,
            "2.0.0"
        );

        let _ = std::fs::remove_dir_all(builtin);
        let _ = std::fs::remove_dir_all(user);
    }

    #[test]
    fn loads_workspace_json_format_example_plugin() {
        let examples_root =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples");
        let registry = PluginRegistry::load(&examples_root);
        let plugin = registry
            .get("com.tao.json-format")
            .expect("json-format example plugin must load");

        assert_eq!(plugin.requested_height, 520);
        assert_eq!(
            plugin.icon_url.as_deref(),
            Some("taoplugin://localhost/com.tao.json-format/icon.svg")
        );
        assert!(
            registry
                .resolve_asset("com.tao.json-format", "app.js")
                .is_ok()
        );
        assert!(
            registry
                .resolve_asset("com.tao.json-format", "sdk.js")
                .is_ok()
        );
        assert!(
            registry
                .resolve_asset("com.tao.json-format", "style.css")
                .is_ok()
        );
        assert!(
            registry
                .check_permission("com.tao.json-format", "clipboard.read")
                .is_ok()
        );
        assert!(
            registry
                .check_permission("com.tao.json-format", "clipboard.write")
                .is_ok()
        );
        assert!(
            registry
                .check_permission("com.tao.json-format", "network")
                .is_err()
        );

        let inferred = registry.infer(r#"{"hello":"tao","count":2}"#, false, &HashSet::new(), 4);
        assert_eq!(inferred.len(), 1);
        assert_eq!(inferred[0].id, "plugin:com.tao.json-format");
        assert_eq!(inferred[0].match_type.as_deref(), Some("json"));
    }

    #[test]
    fn loads_workspace_stock_monitor_plugin_and_infers_tickers() {
        let examples_root =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples");
        let registry = PluginRegistry::load(&examples_root);
        let plugin = registry
            .get("com.tao.stock-monitor")
            .expect("stock-monitor example plugin must load");

        assert_eq!(plugin.requested_height, 620);
        assert_eq!(
            plugin.icon_url.as_deref(),
            Some("taoplugin://localhost/com.tao.stock-monitor/icon.svg")
        );
        for asset in [
            "index.html",
            "app.js",
            "api.mjs",
            "sdk.js",
            "style.css",
            "theme.css",
            "icon.svg",
        ] {
            assert!(
                registry
                    .resolve_asset("com.tao.stock-monitor", asset)
                    .is_ok(),
                "asset {asset} must resolve"
            );
        }

        assert!(
            registry
                .check_permission("com.tao.stock-monitor", "storage")
                .is_ok()
        );
        assert!(
            registry
                .check_permission("com.tao.stock-monitor", "clipboard.write")
                .is_ok()
        );
        assert!(
            registry
                .check_permission("com.tao.stock-monitor", "network")
                .is_ok()
        );
        assert!(
            registry
                .validate_network_request(
                    "com.tao.stock-monitor",
                    "https://searchapi.eastmoney.com/api/suggest/get?input=600519"
                )
                .is_ok()
        );
        assert!(
            registry
                .validate_network_request(
                    "com.tao.stock-monitor",
                    "https://push2.eastmoney.com/api/qt/ulist.np/get?secids=1.600519"
                )
                .is_ok()
        );
        assert!(
            registry
                .validate_network_request(
                    "com.tao.stock-monitor",
                    "https://qt.gtimg.cn/q=sh600519,hk00700,usNVDA"
                )
                .is_ok()
        );
        assert!(
            registry
                .validate_network_request(
                    "com.tao.stock-monitor",
                    "https://data-api.binance.vision/api/v3/ticker/24hr?symbol=BTCUSDT"
                )
                .is_ok()
        );
        assert!(
            registry
                .validate_network_request(
                    "com.tao.stock-monitor",
                    "https://api.coingecko.com/api/v3/search?query=bitcoin"
                )
                .is_ok()
        );
        assert!(
            registry
                .validate_network_request("com.tao.stock-monitor", "https://example.com/quote")
                .is_err()
        );

        for kw in ["自选股", "加密货币", "比特币"] {
            let keyword_hits = registry.search(kw, false, 8);
            assert!(
                keyword_hits
                    .iter()
                    .any(|item| item.id == "plugin:com.tao.stock-monitor"),
                "keyword {kw} should match stock-monitor plugin"
            );
        }

        for ticker in [
            "sh600519",
            "600519.SH",
            "hk00700",
            "00700.HK",
            "$NVDA",
            "AAPL.US",
            "btc",
            "ETH/USDT",
            "sol-usdt",
            "sui.crypto",
        ] {
            let inferred = registry.infer(ticker, false, &HashSet::new(), 4);
            assert!(
                inferred
                    .iter()
                    .any(|item| item.id == "plugin:com.tao.stock-monitor"),
                "ticker {ticker} should infer stock-monitor plugin"
            );
        }
    }
}
