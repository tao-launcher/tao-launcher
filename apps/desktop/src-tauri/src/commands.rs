use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

use serde::Serialize;
use tao_core::{ResultItem, ResultKind, Scope, now_secs, relative_time_zh};
use tao_platform::{launch_app, open_in_finder, open_path, paste_into_pid, write_clipboard};
use tao_search::{SearchTerms, normalize_query};
use tauri::{AppHandle, Manager};

use crate::panel::{hide_panel_with_focus_policy, is_panel_visible, resize_panel_height};
use crate::state::{AppState, FocusState, refresh_app_index, reload_plugins};
use crate::tasks::{blocking, on_main};

/// Maximum apps shown in the 8×4 idle (or Apps-scope) icon grid.
const MAX_IDLE_APP_GRID_ITEMS: usize = 32;
/// Maximum apps shown in the 8×2 top icon grid during mixed search.
const MAX_SEARCH_APP_GRID_ITEMS: usize = 16;
/// Maximum lower-section row items (files, plugins, commands, clipboard).
const MAX_ROW_ITEMS: usize = 30;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub app_count: usize,
    pub theme: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppCatalogItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub bundle_id: Option<String>,
    pub icon: Option<String>,
}

#[tauri::command]
pub async fn app_catalog(app: AppHandle) -> Result<Vec<AppCatalogItem>, String> {
    blocking(move || catalog_items(&app.state::<AppState>())).await
}

fn catalog_items(state: &AppState) -> Result<Vec<AppCatalogItem>, String> {
    let apps = state.apps.read().map_err(|_| "索引不可用")?;
    let mut items: Vec<_> = apps
        .entries()
        .iter()
        .map(|entry| AppCatalogItem {
            id: entry.id.clone(),
            name: entry.name.clone(),
            path: entry.path.to_string_lossy().into_owned(),
            bundle_id: entry.bundle_id.clone(),
            icon: entry.icon.clone(),
        })
        .collect();
    items.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(items)
}

#[tauri::command]
pub fn hide_panel(app: AppHandle) {
    hide_panel_with_focus_policy(&app, true);
}

#[tauri::command]
pub fn set_panel_height(height: f64, app: AppHandle) {
    resize_panel_height(&app, height);
}

#[tauri::command]
pub async fn bootstrap(app: AppHandle) -> Bootstrap {
    let state = app.state::<AppState>();
    state.wait_for_apps().await;
    let app_count = state.apps.read().map(|index| index.len()).unwrap_or(0);
    let theme = state
        .settings
        .read()
        .map(|s| s.theme.clone())
        .unwrap_or_else(|_| "system".to_owned());
    Bootstrap { app_count, theme }
}

#[tauri::command]
pub async fn search(
    mut query: String,
    scope: String,
    app: AppHandle,
) -> Result<Vec<ResultItem>, String> {
    let mut scope = Scope::parse(Some(scope.as_str()));

    if let Some(rest) = strip_command_prefix(&query) {
        scope = Scope::Commands;
        query = rest.to_owned();
    }

    if matches!(scope, Scope::All | Scope::Apps) {
        app.state::<AppState>().wait_for_apps().await;
    }

    blocking(move || search_local(&app.state::<AppState>(), &query, scope)).await
}

fn search_local(state: &AppState, query: &str, scope: Scope) -> Result<Vec<ResultItem>, String> {
    let (idle_limit, smart, blacklist) = state
        .settings
        .read()
        .map(|s| {
            (
                s.idle_app_limit(),
                s.smart_plugin_inference,
                s.app_blacklist.clone(),
            )
        })
        .unwrap_or((MAX_IDLE_APP_GRID_ITEMS, true, Vec::new()));

    let mut items = Vec::new();
    if matches!(scope, Scope::All | Scope::Apps) {
        let excluded: HashSet<&str> = blacklist.iter().map(String::as_str).collect();
        let apps = state.apps.read().map_err(|_| "索引不可用")?;
        if query.trim().is_empty() {
            return Ok(apps.search_excluding("", idle_limit, &excluded));
        }
        let limit = if scope == Scope::Apps {
            idle_limit
        } else {
            MAX_SEARCH_APP_GRID_ITEMS
        };
        items = apps.search_excluding(query, limit, &excluded);
    }
    if matches!(scope, Scope::All | Scope::Commands) {
        items.extend(command_items(query));
    }
    if matches!(scope, Scope::All | Scope::Plugins)
        && let Ok(plugins) = state.plugins.read()
    {
        items.extend(plugins.search(query, scope, smart, items.is_empty()));
    }
    if matches!(scope, Scope::All | Scope::Clipboard) {
        let only_clips = scope == Scope::Clipboard;
        items.extend(clipboard_items(
            state,
            query,
            only_clips,
            if only_clips { MAX_ROW_ITEMS } else { 8 },
        ));
    }
    Ok(items)
}

#[tauri::command]
pub async fn search_files(query: String) -> Result<Vec<ResultItem>, String> {
    blocking(move || Ok(tao_search::search_files(&query, 24))).await
}

#[tauri::command]
pub async fn clipboard_paste(item_id: String, app: AppHandle) -> Result<(), String> {
    let target = app.state::<FocusState>().get();
    blocking(move || {
        let change = copy_clipboard_item(&app.state::<AppState>(), &item_id)?;
        let destination = on_main(&app, move |app| {
            if !is_panel_visible(app) || app.state::<FocusState>().get() != target {
                return Ok(None);
            }
            hide_panel_with_focus_policy(app, true);
            Ok(target)
        })?;
        if let Some(pid) = destination {
            paste_into_pid(pid, change);
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn execute(item_id: String, app: AppHandle) -> Result<(), String> {
    blocking(move || execute_item(&app, &item_id)).await
}

fn execute_item(app: &AppHandle, item_id: &str) -> Result<(), String> {
    if let Some(path) = item_id.strip_prefix("file:") {
        return app
            .state::<FocusState>()
            .handoff(open_in_finder(Path::new(path)))
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => "文件或文件夹已不存在".to_owned(),
                _ => format!("无法在访达中打开目录：{error}"),
            });
    }

    if let Some(entry_id) = item_id.strip_prefix("app:") {
        let state = app.state::<AppState>();
        let path = state
            .apps
            .read()
            .map_err(|_| "索引不可用".to_owned())?
            .get(entry_id)
            .map(|entry| entry.path.clone())
            .ok_or_else(|| "应用不存在".to_owned())?;

        if !path.exists() {
            return Err("应用已移动或移除，请稍后重新搜索".to_owned());
        }
        app.state::<FocusState>()
            .handoff(launch_app(&path))
            .map_err(|error| error.to_string())?;

        // The launch succeeded even if the optional usage write fails.
        if let Err(error) = state.app_usage.record(&state.apps, &state.db, entry_id) {
            eprintln!("Tao: failed to record application usage: {error}");
        }
        return Ok(());
    }

    match item_id {
        "cmd:quit" => {
            app.exit(0);
            Ok(())
        }
        "cmd:reindex" => {
            refresh_app_index(app);
            Ok(())
        }
        "cmd:reload-plugins" => {
            reload_plugins(&app.state::<AppState>());
            Ok(())
        }
        "cmd:open-plugins-dir" => {
            let state = app.state::<AppState>();
            std::fs::create_dir_all(&state.user_plugin_dir).map_err(|error| error.to_string())?;
            app.state::<FocusState>()
                .handoff(open_path(&state.user_plugin_dir))
                .map_err(|error| error.to_string())
        }
        _ => Err("未知条目".to_owned()),
    }
}

fn copy_clipboard_item(state: &AppState, item_id: &str) -> Result<isize, String> {
    let id = item_id
        .strip_prefix("clip:")
        .and_then(|raw| raw.parse::<i64>().ok())
        .ok_or_else(|| "无效剪贴板条目".to_owned())?;

    let limits = state
        .settings
        .read()
        .map_err(|_| "设置不可用")?
        .clip_limits(now_secs());
    let text = state
        .clipboard
        .read()
        .map_err(|_| "剪贴板不可用".to_owned())?
        .items
        .iter()
        .find(|item| item.id == id && limits.keeps(item))
        .map(|item| item.text.clone())
        .ok_or_else(|| "剪贴板条目不存在".to_owned())?;

    write_clipboard(&text)
}

fn strip_command_prefix(query: &str) -> Option<&str> {
    let trimmed = query.trim_start();
    trimmed
        .strip_prefix('>')
        .or_else(|| trimmed.strip_prefix('＞'))
        .map(str::trim_start)
}

struct Command {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    terms: SearchTerms,
}

impl Command {
    fn new(
        id: &'static str,
        title: &'static str,
        subtitle: &'static str,
        aliases: &[&str],
    ) -> Self {
        Self {
            id,
            title,
            subtitle,
            terms: SearchTerms::new(title, aliases),
        }
    }

    fn score(&self, query: &str) -> Option<f64> {
        if query.is_empty() {
            return Some(90.0);
        }
        self.terms.score(query, |score| (score - 30.0).max(200.0))
    }
}

fn command_items(query: &str) -> Vec<ResultItem> {
    static COMMANDS: LazyLock<[Command; 6]> = LazyLock::new(|| {
        [
            Command::new(
                "cmd:settings",
                "设置",
                "命令 · 配置快捷键、外观、剪贴板、插件源与系统权限",
                &["settings", "preferences", "config", "偏好设置", "快捷键"],
            ),
            Command::new(
                "cmd:plugin-store",
                "插件商店",
                "命令 · 浏览、安装、更新与卸载远端插件",
                &["store", "market", "plugins", "插件市场", "万物"],
            ),
            Command::new(
                "cmd:reindex",
                "重新索引应用",
                "命令 · 刷新应用与插件索引",
                &["reindex", "refresh"],
            ),
            Command::new(
                "cmd:reload-plugins",
                "重载插件",
                "命令 · 重新扫描内置与用户插件目录",
                &["reload"],
            ),
            Command::new(
                "cmd:open-plugins-dir",
                "打开插件目录",
                "命令 · 在访达中打开本地插件文件夹",
                &["plugins dir", "plugin folder"],
            ),
            Command::new(
                "cmd:quit",
                "退出 Tao Launcher",
                "命令 · 退出应用",
                &["quit", "exit"],
            ),
        ]
    });

    let query = normalize_query(query);
    COMMANDS
        .iter()
        .filter_map(|command| {
            let score = command.score(&query)?;
            Some(ResultItem {
                id: command.id.to_owned(),
                kind: ResultKind::Command,
                title: command.title.to_owned(),
                subtitle: command.subtitle.to_owned(),
                hint: if matches!(command.id, "cmd:plugin-store" | "cmd:settings") {
                    "进入 ↩".to_owned()
                } else {
                    "执行 ↩".to_owned()
                },
                icon: None,
                score,
                match_type: None,
            })
        })
        .collect()
}

/// Compile once per search so we do not lowercase every clipboard entry (up to 1 MB each).
fn clipboard_matcher(query: &str) -> impl Fn(&str) -> bool {
    let pattern = (!query.is_empty()).then(|| {
        regex::RegexBuilder::new(&regex::escape(query))
            .case_insensitive(true)
            .build()
            .map_err(|_| query.to_lowercase())
    });
    move |text| match &pattern {
        None => true,
        Some(Ok(re)) => re.is_match(text),
        Some(Err(literal)) => text.to_lowercase().contains(literal),
    }
}

fn clipboard_items(
    state: &AppState,
    query: &str,
    allow_empty: bool,
    limit: usize,
) -> Vec<ResultItem> {
    let query = query.trim();
    if query.is_empty() && !allow_empty {
        return Vec::new();
    }
    let matches = clipboard_matcher(query);
    let now = now_secs();
    let Ok(settings) = state.settings.read() else {
        return Vec::new();
    };
    let limits = settings.clip_limits(now);
    drop(settings);
    // Snapshot Arc-backed text so a broad search never holds up the writer.
    let Ok(items) = state.clipboard.read().map(|history| history.items.clone()) else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|item| limits.keeps(item) && matches(&item.text))
        .take(limit)
        .enumerate()
        .map(|(index, item)| {
            let first_line: String = item
                .text
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(120)
                .collect();
            let title = if first_line.is_empty() {
                "（空白内容）".to_owned()
            } else {
                first_line
            };

            ResultItem {
                id: format!("clip:{}", item.id),
                kind: ResultKind::Clipboard,
                title,
                subtitle: format!("剪贴板 · {}", relative_time_zh(item.created_at, now)),
                hint: "粘贴 ↩".to_owned(),
                icon: None,
                score: 460.0 - index as f64,
                match_type: None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tao_plugin_host::PluginRegistry;

    #[test]
    fn stock_input_survives_keyword_matching_and_deduplication() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../plugins/examples");
        let plugins = PluginRegistry::load_from_roots(&[root]);
        let cases: Vec<(String, String, Option<String>, bool)> =
            serde_json::from_str(include_str!("../../tests/stockQueries.json")).unwrap();
        for (query, _, market, pass_input) in cases {
            for scope in [Scope::All, Scope::Plugins] {
                let matches = plugins.search(&query, scope, true, true);
                let mut stock = matches
                    .iter()
                    .filter(|item| item.id == "plugin:com.tao.stock-monitor");
                let serialized = serde_json::to_value(stock.next()).unwrap();
                assert_eq!(
                    serialized.get("matchType").and_then(|value| value.as_str()),
                    pass_input.then_some("regex"),
                    "{query}"
                );
                if pass_input {
                    let label = if market.as_deref() == Some("US") {
                        "查询美股实时行情"
                    } else {
                        "查询加密货币实时行情"
                    };
                    assert_eq!(
                        serialized["subtitle"],
                        format!("智能推荐 · {label}"),
                        "{query}"
                    );
                }
                assert!(stock.next().is_none(), "duplicate {query}");
            }
        }
        let direct = plugins.search("btc", Scope::All, false, true);
        assert!(
            direct
                .iter()
                .any(|item| item.id == "plugin:com.tao.stock-monitor" && item.match_type.is_none())
        );
    }

    #[test]
    fn clipboard_search_is_literal_and_case_insensitive() {
        let matches = clipboard_matcher("测试.A+[B]");
        assert!(matches("示例\n测试.a+[b]"));
        assert!(!matches("测试xAAB"));
        assert!(clipboard_matcher("")("any text"));
    }

    #[test]
    fn command_index_matches_pinyin_and_aliases() {
        assert_eq!(command_items("").len(), 6);
        for query in ["sheZhi", " 设置 ", "Preferences"] {
            assert!(
                command_items(query)
                    .iter()
                    .any(|item| item.id == "cmd:settings")
            );
        }
    }

    #[test]
    fn blacklisted_apps_are_hidden_from_search_but_remain_in_catalog() {
        use std::sync::{Mutex, RwLock};
        use tao_search::{AppEntry, AppIndex};

        let (_, index_status) = tokio::sync::watch::channel(true);
        let http = crate::http::client_builder().build().unwrap();
        let state = AppState {
            apps: RwLock::new(AppIndex::from_entries(vec![
                AppEntry::new(
                    "com.apple.Safari".into(),
                    "Safari".into(),
                    "/Applications/Safari.app".into(),
                    Some("com.apple.Safari".into()),
                    vec![],
                    None,
                ),
                AppEntry::new(
                    "com.apple.Notes".into(),
                    "Notes".into(),
                    "/System/Applications/Notes.app".into(),
                    Some("com.apple.Notes".into()),
                    vec![],
                    None,
                ),
            ])),
            index_status,
            app_refresh: Mutex::new(()),
            app_usage: crate::state::AppUsage::default(),
            db: crate::db::StorageDb::open(Path::new(":memory:")).unwrap(),
            clipboard: RwLock::new(crate::state::ClipboardHistory {
                items: Vec::new(),
                last_change: 0,
            }),
            plugins: RwLock::new(PluginRegistry::default()),
            plugin_roots: Vec::new(),
            plugin_reload: Mutex::new(()),
            user_plugin_dir: std::path::PathBuf::new(),
            active_plugin: Mutex::new(None),
            store_cache: Mutex::new(None),
            store_inflight: Mutex::new(HashSet::new()),
            settings: RwLock::new(crate::settings::AppSettings {
                app_blacklist: vec!["com.apple.Safari".into()],
                ..Default::default()
            }),
            settings_update: Mutex::new(()),
            shortcuts: Mutex::new(crate::shortcuts::ActiveShortcuts::default()),
            http,
        };

        for scope in [Scope::All, Scope::Apps] {
            for query in ["", "safari"] {
                let results = search_local(&state, query, scope).unwrap();
                assert!(
                    !results.iter().any(|item| item.id == "app:com.apple.Safari"),
                    "{scope:?} {query}"
                );
            }
            let idle = search_local(&state, "", scope).unwrap();
            assert_eq!(idle.len(), 1);
            assert_eq!(idle[0].id, "app:com.apple.Notes");
        }
        assert_eq!(catalog_items(&state).unwrap().len(), 2);
    }
}
