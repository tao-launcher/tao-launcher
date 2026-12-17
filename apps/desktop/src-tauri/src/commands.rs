use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use serde::Serialize;
use tao_core::{ResultItem, ResultKind, Scope, now_secs, relative_time_zh};
use tao_platform::{
    can_simulate_paste, launch_app, open_in_finder, open_path, paste_into_pid, write_clipboard,
};
use tao_search::{SearchTerms, normalize_query};
use tauri::{AppHandle, Manager};

use crate::panel::{hide_panel_with_focus_policy, resize_panel_height};
use crate::state::{AppState, FocusState, refresh_app_index, reload_plugins};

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
    pub version: &'static str,
    pub theme: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasteOutcome {
    pub pasted: bool,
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
    Bootstrap {
        app_count,
        version: env!("CARGO_PKG_VERSION"),
        theme,
    }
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

    let is_empty_query = query.trim().is_empty();
    if matches!(scope, Scope::All | Scope::Apps) {
        app.state::<AppState>().wait_for_apps().await;
    }

    let (idle_app_limit, smart_plugin_inference) = {
        let state = app.state::<AppState>();
        state
            .settings
            .read()
            .map(|s| (s.idle_app_limit(), s.smart_plugin_inference))
            .unwrap_or((MAX_IDLE_APP_GRID_ITEMS, true))
    };

    // Non-search default view ("All" or "Apps"): show configured rows (16/24/32)
    // of most recently/frequently used applications to fill the idle panel.
    if is_empty_query && matches!(scope, Scope::All | Scope::Apps) {
        let state = app.state::<AppState>();
        let index = state.apps.read().map_err(|_| "索引不可用".to_owned())?;
        return Ok(index.search("", idle_app_limit));
    }

    let (mut items, row_items) = {
        let state = app.state::<AppState>();
        let app_items = if matches!(scope, Scope::All | Scope::Apps) {
            let app_limit = if matches!(scope, Scope::Apps) {
                idle_app_limit
            } else {
                MAX_SEARCH_APP_GRID_ITEMS
            };
            state
                .apps
                .read()
                .map_err(|_| "索引不可用".to_owned())?
                .search(&query, app_limit)
        } else {
            Vec::new()
        };

        let mut row_items = Vec::new();
        let cmd_items = if matches!(scope, Scope::All | Scope::Commands) {
            command_items(&query)
        } else {
            Vec::new()
        };
        let has_cmd_matches = !cmd_items.is_empty();
        row_items.extend(cmd_items);

        if matches!(scope, Scope::All | Scope::Plugins)
            && let Ok(plugins) = state.plugins.read()
        {
            let plugin_scope = matches!(scope, Scope::Plugins);
            let direct_plugins =
                plugins.search(&query, plugin_scope, if plugin_scope { 20 } else { 6 });
            let has_direct_plugins = !direct_plugins.is_empty();

            if smart_plugin_inference && !is_empty_query {
                let excluded_ids: HashSet<String> = direct_plugins
                    .iter()
                    .filter_map(|item| item.id.strip_prefix("plugin:").map(str::to_owned))
                    .collect();
                let allow_weak = if plugin_scope {
                    !has_direct_plugins
                } else {
                    app_items.is_empty() && !has_direct_plugins && !has_cmd_matches
                };
                row_items.extend(plugins.infer(&query, allow_weak, &excluded_ids, 4));
            }

            row_items.extend(direct_plugins);
        }
        if matches!(scope, Scope::All | Scope::Clipboard) {
            let clip_scope = matches!(scope, Scope::Clipboard);
            row_items.extend(clipboard_items(
                state.inner(),
                &query,
                clip_scope,
                if clip_scope { MAX_ROW_ITEMS } else { 8 },
            ));
        }

        (app_items, row_items)
    };

    // The UI merges the asynchronous file batch and performs the final ranking.
    items.extend(row_items);
    Ok(items)
}

#[tauri::command]
pub async fn search_files(query: String) -> Result<Vec<ResultItem>, String> {
    tauri::async_runtime::spawn_blocking(move || tao_search::search_files(&query, 24))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn clipboard_paste(
    item_id: String,
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<PasteOutcome, String> {
    copy_clipboard_item(state.inner(), &item_id)?;

    if !can_simulate_paste() {
        return Ok(PasteOutcome { pasted: false });
    }

    let Some(target_pid) = app.try_state::<FocusState>().and_then(|focus| focus.get()) else {
        return Ok(PasteOutcome { pasted: false });
    };

    hide_panel_with_focus_policy(&app, false);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(80));
        paste_into_pid(target_pid);
    });

    Ok(PasteOutcome { pasted: true })
}

#[tauri::command]
pub async fn execute(item_id: String, app: AppHandle) -> Result<(), String> {
    if item_id.starts_with("clip:") {
        let state = app.state::<AppState>();
        return copy_clipboard_item(state.inner(), &item_id);
    }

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

        let usage = state
            .apps
            .write()
            .ok()
            .and_then(|mut index| index.bump_usage(entry_id));
        if let Some((uses, last_used_at)) = usage {
            state.db.record_app_usage(entry_id, uses, last_used_at);
        }

        return Ok(());
    }

    match item_id.as_str() {
        "cmd:quit" => {
            app.exit(0);
            Ok(())
        }
        "cmd:reindex" => {
            let handle = app.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || refresh_app_index(&handle)).await;
            Ok(())
        }
        "cmd:reload-plugins" => {
            let state = app.state::<AppState>();
            reload_plugins(&state);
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

fn copy_clipboard_item(state: &AppState, item_id: &str) -> Result<(), String> {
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

    write_clipboard(&text);
    Ok(())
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
            Command::new("cmd:quit", "退出 Tao", "命令 · 退出应用", &["quit", "exit"]),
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
    let Ok(history) = state.clipboard.read() else {
        return Vec::new();
    };
    history
        .items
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
}
