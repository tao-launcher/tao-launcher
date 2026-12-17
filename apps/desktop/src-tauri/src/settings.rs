use std::str::FromStr;
use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};
use tao_platform::{
    apply_macos_app_icon, is_accessibility_trusted, is_autostart_enabled, is_system_dark_mode,
    open_accessibility_settings, set_autostart_enabled,
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

use crate::db::{ClipLimits, MAX_CLIPBOARD_ITEMS, SETTING_APP_JSON, StorageDb};
use crate::plugin_store::{
    DEFAULT_PLUGIN_REGISTRY_URL, normalize_registry_url, resolve_registry_url,
};
use crate::state::AppState;

pub const DEFAULT_LAUNCHER_HOTKEY: &str = "Alt+Space";
pub const DEFAULT_CLIPBOARD_HOTKEY: &str = "Alt+Shift+KeyV";
pub const DEFAULT_APP_ICON: &str = "dark";
const DEFAULT_CLIPBOARD_RETENTION_DAYS: u32 = 30;
const DEFAULT_IDLE_APP_ROWS: u8 = 4;

const ICON_DARK_ICNS: &[u8] = include_bytes!("../icons/icon.icns");
const ICON_LIGHT_ICNS: &[u8] = include_bytes!("../icons/icon-light.icns");

const APPLIED_ICON_NONE: u8 = 0;
const APPLIED_ICON_DARK: u8 = 1;
const APPLIED_ICON_LIGHT: u8 = 2;
static LAST_APPLIED_ICON: AtomicU8 = AtomicU8::new(APPLIED_ICON_NONE);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct AppSettings {
    pub launcher_hotkey: String,
    pub clipboard_hotkey: String,
    pub theme: String,
    pub app_icon: String,
    pub idle_app_rows: u8,
    pub hide_on_blur: bool,
    pub smart_plugin_inference: bool,
    pub clipboard_enabled: bool,
    pub clipboard_retention_days: u32,
    pub clipboard_max_items: usize,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            launcher_hotkey: DEFAULT_LAUNCHER_HOTKEY.to_owned(),
            clipboard_hotkey: DEFAULT_CLIPBOARD_HOTKEY.to_owned(),
            theme: "system".to_owned(),
            app_icon: DEFAULT_APP_ICON.to_owned(),
            idle_app_rows: DEFAULT_IDLE_APP_ROWS,
            hide_on_blur: true,
            smart_plugin_inference: true,
            clipboard_enabled: true,
            clipboard_retention_days: DEFAULT_CLIPBOARD_RETENTION_DAYS,
            clipboard_max_items: MAX_CLIPBOARD_ITEMS,
        }
    }
}

impl AppSettings {
    pub fn load(db: &StorageDb) -> Self {
        let mut settings = db
            .setting_get(SETTING_APP_JSON)
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default();
        settings.sanitize();
        settings
    }

    pub fn sanitize(&mut self) {
        if parse_hotkey(&self.launcher_hotkey).is_err() {
            self.launcher_hotkey = DEFAULT_LAUNCHER_HOTKEY.to_owned();
        }
        if parse_hotkey(&self.clipboard_hotkey).is_err() {
            self.clipboard_hotkey = DEFAULT_CLIPBOARD_HOTKEY.to_owned();
        }
        if !matches!(self.theme.as_str(), "system" | "dark" | "light") {
            self.theme = "system".to_owned();
        }
        if !matches!(self.app_icon.as_str(), "theme" | "dark" | "light") {
            self.app_icon = DEFAULT_APP_ICON.to_owned();
        }
        self.idle_app_rows = self.idle_app_rows.clamp(2, 4);
        if !matches!(self.clipboard_retention_days, 0 | 7 | 30 | 90) {
            self.clipboard_retention_days = DEFAULT_CLIPBOARD_RETENTION_DAYS;
        }
        self.clipboard_max_items = match self.clipboard_max_items {
            0..=250 => 200,
            251..=750 => 500,
            _ => 1000,
        };
    }

    pub fn clip_limits(&self, now: i64) -> ClipLimits {
        ClipLimits::at(now, self.clipboard_retention_days, self.clipboard_max_items)
    }

    pub fn idle_app_limit(&self) -> usize {
        usize::from(self.idle_app_rows.clamp(2, 4)) * 8
    }

    /// Resolve which concrete icon variant (`"dark"` = Pitch Black, `"light"` = Clean Ivory)
    /// should be displayed given the current OS appearance.
    pub fn resolved_app_icon(&self, system_dark: bool) -> &'static str {
        match self.app_icon.as_str() {
            "light" => "light",
            "theme" => match self.theme.as_str() {
                "light" => "light",
                "dark" => "dark",
                _ => {
                    if system_dark {
                        "dark"
                    } else {
                        "light"
                    }
                }
            },
            _ => "dark",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ActiveShortcuts {
    pub launcher: Option<Shortcut>,
    pub clipboard: Option<Shortcut>,
    pub launcher_error: Option<String>,
    pub clipboard_error: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub launcher_hotkey: Option<String>,
    pub clipboard_hotkey: Option<String>,
    pub theme: Option<String>,
    pub app_icon: Option<String>,
    pub idle_app_rows: Option<u8>,
    pub hide_on_blur: Option<bool>,
    pub smart_plugin_inference: Option<bool>,
    pub clipboard_enabled: Option<bool>,
    pub clipboard_retention_days: Option<u32>,
    pub clipboard_max_items: Option<usize>,
    pub launch_at_login: Option<bool>,
    pub registry_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSnapshot {
    pub settings: AppSettings,
    pub launch_at_login: bool,
    pub registry_url: String,
    pub default_registry_url: &'static str,
    pub accessibility_granted: bool,
    pub launcher_hotkey_error: Option<String>,
    pub clipboard_hotkey_error: Option<String>,
    pub app_count: usize,
    pub plugin_count: usize,
    pub clipboard_count: usize,
    pub version: &'static str,
}

#[tauri::command]
pub fn settings_get(app: AppHandle) -> SettingsSnapshot {
    build_snapshot(&app)
}

#[tauri::command]
pub fn settings_update(patch: SettingsPatch, app: AppHandle) -> Result<SettingsSnapshot, String> {
    let state = app.state::<AppState>();
    let mut current = state.settings.write().map_err(|_| "设置状态不可用")?;
    let mut next = current.clone();
    let shortcuts_changed = patch.launcher_hotkey.is_some() || patch.clipboard_hotkey.is_some();
    if let Some(hotkey) = patch.launcher_hotkey {
        next.launcher_hotkey = hotkey.trim().to_owned();
    }
    if let Some(hotkey) = patch.clipboard_hotkey {
        next.clipboard_hotkey = hotkey.trim().to_owned();
    }

    if let Some(theme) = patch.theme {
        let trimmed = theme.trim();
        if !matches!(trimmed, "system" | "dark" | "light") {
            return Err(format!("不支持的主题模式：{trimmed}"));
        }
        next.theme = trimmed.to_owned();
    }

    if let Some(app_icon) = patch.app_icon {
        let trimmed = app_icon.trim();
        if !matches!(trimmed, "theme" | "dark" | "light") {
            return Err(format!("不支持的应用图标模式：{trimmed}"));
        }
        next.app_icon = trimmed.to_owned();
    }

    if let Some(rows) = patch.idle_app_rows {
        if !(2..=4).contains(&rows) {
            return Err("默认展示行数仅支持 2、3 或 4 行".to_owned());
        }
        next.idle_app_rows = rows;
    }

    next.hide_on_blur = patch.hide_on_blur.unwrap_or(next.hide_on_blur);
    next.smart_plugin_inference = patch
        .smart_plugin_inference
        .unwrap_or(next.smart_plugin_inference);
    next.clipboard_enabled = patch.clipboard_enabled.unwrap_or(next.clipboard_enabled);

    if let Some(days) = patch.clipboard_retention_days {
        if !matches!(days, 0 | 7 | 30 | 90) {
            return Err("保留天数仅支持 7、30、90 天或永久（0）".to_owned());
        }
        next.clipboard_retention_days = days;
    }

    if let Some(max_items) = patch.clipboard_max_items {
        if !matches!(max_items, 200 | 500 | 1000) {
            return Err("剪贴板上限仅支持 200、500 或 1000 条".to_owned());
        }
        next.clipboard_max_items = max_items;
    }

    let registry = match patch.registry_url.as_deref().map(str::trim) {
        Some("") => Some(String::new()),
        Some(url) => Some(normalize_registry_url(url)?.to_string()),
        None => None,
    };
    let json = serde_json::to_string(&next).map_err(|e| format!("序列化设置失败：{e}"))?;
    let hide_on_blur_changed = next.hide_on_blur != current.hide_on_blur;
    let app_icon_sync_needed = next.app_icon != current.app_icon
        || (next.app_icon == "theme" && next.theme != current.theme);
    let limits_changed = next.clipboard_retention_days != current.clipboard_retention_days
        || next.clipboard_max_items != current.clipboard_max_items;
    let limits = limits_changed.then(|| next.clip_limits(tao_core::now_secs()));
    let resuming = !current.clipboard_enabled && next.clipboard_enabled;
    let mut clips = if limits_changed || resuming {
        Some(state.clipboard.write().map_err(|_| "剪贴板不可用")?)
    } else {
        None
    };

    // Validate and acquire state locks before changing anything outside SQLite.
    if shortcuts_changed {
        register_shortcuts_strict(&app, &next, &current)?;
    }
    let autostart_change = patch
        .launch_at_login
        .filter(|&enabled| enabled != is_autostart_enabled());
    if let Some(enabled) = autostart_change
        && let Err(error) = set_autostart_enabled(enabled)
    {
        if shortcuts_changed {
            apply_initial_shortcuts(&app, &current);
        }
        return Err(error);
    }
    if let Err(mut error) = state.db.save_settings(&json, registry.as_deref(), limits) {
        if shortcuts_changed {
            apply_initial_shortcuts(&app, &current);
        }
        if let Some(enabled) = autostart_change
            && let Err(rollback) = set_autostart_enabled(!enabled)
        {
            error.push_str(&format!("，恢复开机自启失败：{rollback}"));
        }
        return Err(error);
    }

    if let Some(history) = clips.as_mut() {
        if let Some(limits) = limits {
            limits.apply(&mut history.items);
        }
        if resuming {
            history.last_change = tao_platform::clipboard_change_count();
        }
    }
    *current = next;
    drop(clips);
    drop(current);

    if registry.is_some()
        && let Ok(mut cache) = state.store_cache.lock()
    {
        *cache = None;
    }
    if hide_on_blur_changed {
        crate::panel::sync_outside_click_monitor(&app);
    }

    let snapshot = build_snapshot(&app);
    if app_icon_sync_needed {
        sync_app_icon(&app, &snapshot.settings, None, true);
    }
    let _ = app.emit("settings:updated", &snapshot.settings);
    Ok(snapshot)
}

#[tauri::command]
pub fn settings_sync_app_icon(system_dark: Option<bool>, app: AppHandle) {
    let state = app.state::<AppState>();
    let Ok(settings) = state.settings.read() else {
        return;
    };
    if settings.app_icon != "theme" {
        return;
    }
    let settings = settings.clone();
    sync_app_icon(&app, &settings, system_dark, false);
}

pub fn sync_app_icon(
    app: &AppHandle,
    settings: &AppSettings,
    system_dark_override: Option<bool>,
    force_bundle_sync: bool,
) {
    let system_dark = system_dark_override.unwrap_or_else(is_system_dark_mode);
    let resolved = settings.resolved_app_icon(system_dark);
    let target_tag = if resolved == "light" {
        APPLIED_ICON_LIGHT
    } else {
        APPLIED_ICON_DARK
    };

    if !force_bundle_sync && LAST_APPLIED_ICON.load(Ordering::Relaxed) == target_tag {
        return;
    }

    let (icon_bytes, use_default_bundle_icon) = if resolved == "light" {
        (ICON_LIGHT_ICNS, false)
    } else {
        (ICON_DARK_ICNS, true)
    };

    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        match apply_macos_app_icon(icon_bytes, use_default_bundle_icon, force_bundle_sync) {
            Ok(updated_bundle) => {
                LAST_APPLIED_ICON.store(target_tag, Ordering::Relaxed);
                if let Some(bundle_path) = updated_bundle
                    && let Some(state) = app_handle.try_state::<AppState>()
                    && let Ok(mut index) = state.apps.write()
                    && index.invalidate_icon_for_path(&bundle_path)
                {
                    let count = index.len();
                    drop(index);
                    let _ = app_handle.emit("app-index:updated", count);
                }
            }
            Err(error) => {
                eprintln!("Tao: failed to apply macOS app icon ({resolved}): {error}");
            }
        }
    });
}

#[tauri::command]
pub fn settings_open_accessibility() -> Result<(), String> {
    open_accessibility_settings().map_err(|error| format!("无法打开系统辅助功能设置：{error}"))
}

#[tauri::command]
pub fn settings_clear_clipboard(app: AppHandle) -> Result<SettingsSnapshot, String> {
    let state = app.state::<AppState>();
    let mut guard = state.clipboard.write().map_err(|_| "剪贴板不可用")?;
    state.db.clear_clipboard().map_err(str::to_owned)?;
    guard.items.clear();
    guard.last_change = tao_platform::clipboard_change_count();
    drop(guard);
    let _ = app.emit("clipboard:cleared", ());
    Ok(build_snapshot(&app))
}

#[tauri::command]
pub fn settings_reset_usage(app: AppHandle) -> Result<SettingsSnapshot, String> {
    let state = app.state::<AppState>();
    state.db.clear_app_usage().map_err(str::to_owned)?;
    if let Ok(mut index) = state.apps.write() {
        index.reset_usage();
    }
    Ok(build_snapshot(&app))
}

/// Register initial shortcuts at startup. Failures are recorded in
/// `AppState.shortcuts` rather than crashing app startup so the user can
/// resolve conflicts inside Settings.
pub fn apply_initial_shortcuts(app: &AppHandle, settings: &AppSettings) {
    let _ = app.global_shortcut().unregister_all();
    let mut active = ActiveShortcuts::default();

    match parse_hotkey(&settings.launcher_hotkey) {
        Ok(shortcut) => match app.global_shortcut().register(shortcut) {
            Ok(()) => active.launcher = Some(shortcut),
            Err(error) => {
                eprintln!(
                    "Tao: failed to register launcher hotkey {}: {error}",
                    settings.launcher_hotkey
                );
                active.launcher_error = Some(format!(
                    "热键 {} 注册失败（可能已被系统或其他应用占用）",
                    settings.launcher_hotkey
                ));
            }
        },
        Err(reason) => active.launcher_error = Some(reason),
    }

    match parse_hotkey(&settings.clipboard_hotkey) {
        Ok(shortcut) => {
            if active.launcher == Some(shortcut) {
                active.clipboard_error = Some("剪贴板热键与唤起热键冲突".to_owned());
            } else {
                match app.global_shortcut().register(shortcut) {
                    Ok(()) => active.clipboard = Some(shortcut),
                    Err(error) => {
                        eprintln!(
                            "Tao: failed to register clipboard hotkey {}: {error}",
                            settings.clipboard_hotkey
                        );
                        active.clipboard_error = Some(format!(
                            "热键 {} 注册失败（可能已被系统或其他应用占用）",
                            settings.clipboard_hotkey
                        ));
                    }
                }
            }
        }
        Err(reason) => active.clipboard_error = Some(reason),
    }

    let state = app.state::<AppState>();
    if let Ok(mut guard) = state.shortcuts.lock() {
        *guard = active;
    }
}

fn register_shortcuts_strict(
    app: &AppHandle,
    next: &AppSettings,
    previous: &AppSettings,
) -> Result<(), String> {
    let next_launcher = parse_hotkey(&next.launcher_hotkey)?;
    let next_clipboard = parse_hotkey(&next.clipboard_hotkey)?;
    if next_launcher == next_clipboard {
        return Err("唤起主面板快捷键不能与剪贴板历史快捷键相同".to_owned());
    }

    let _ = app.global_shortcut().unregister_all();

    if let Err(error) = app.global_shortcut().register(next_launcher) {
        apply_initial_shortcuts(app, previous);
        return Err(format!(
            "唤起热键 {} 注册失败（可能已被系统或其他应用占用）：{error}",
            next.launcher_hotkey
        ));
    }

    if let Err(error) = app.global_shortcut().register(next_clipboard) {
        apply_initial_shortcuts(app, previous);
        return Err(format!(
            "剪贴板热键 {} 注册失败（可能已被系统或其他应用占用）：{error}",
            next.clipboard_hotkey
        ));
    }

    let state = app.state::<AppState>();
    if let Ok(mut guard) = state.shortcuts.lock() {
        *guard = ActiveShortcuts {
            launcher: Some(next_launcher),
            clipboard: Some(next_clipboard),
            launcher_error: None,
            clipboard_error: None,
        };
    }

    Ok(())
}

pub fn parse_hotkey(raw: &str) -> Result<Shortcut, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("快捷键不能为空".to_owned());
    }
    let shortcut =
        Shortcut::from_str(trimmed).map_err(|_| format!("无法识别的快捷键格式：{trimmed}"))?;
    if shortcut.mods.is_empty() {
        return Err("全局快捷键必须包含至少一个修饰键（⌘ / ⌥ / ⌃ / ⇧）".to_owned());
    }
    Ok(shortcut)
}

fn build_snapshot(app: &AppHandle) -> SettingsSnapshot {
    let state = app.state::<AppState>();
    let settings = state
        .settings
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    let (launcher_hotkey_error, clipboard_hotkey_error) = state
        .shortcuts
        .lock()
        .map(|s| (s.launcher_error.clone(), s.clipboard_error.clone()))
        .unwrap_or((None, None));
    let app_count = state.apps.read().map(|index| index.len()).unwrap_or(0);
    let plugin_count = state.plugins.read().map(|reg| reg.len()).unwrap_or(0);
    let clipboard_count = state
        .clipboard
        .read()
        .map(|history| history.items.len())
        .unwrap_or(0);

    SettingsSnapshot {
        settings,
        launch_at_login: is_autostart_enabled(),
        registry_url: resolve_registry_url(app),
        default_registry_url: DEFAULT_PLUGIN_REGISTRY_URL,
        accessibility_granted: is_accessibility_trusted(),
        launcher_hotkey_error,
        clipboard_hotkey_error,
        app_count,
        plugin_count,
        clipboard_count,
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_hotkeys_requiring_modifiers() {
        assert!(parse_hotkey("Alt+Space").is_ok());
        assert!(parse_hotkey("Alt+Shift+KeyV").is_ok());
        assert!(parse_hotkey("Command+Shift+Space").is_ok());
        assert!(parse_hotkey("Space").is_err());
        assert!(parse_hotkey("").is_err());
        assert!(parse_hotkey("InvalidKey+Foo").is_err());
    }

    #[test]
    fn sanitizes_out_of_range_settings() {
        let mut settings = AppSettings {
            launcher_hotkey: "Space".to_owned(),
            clipboard_hotkey: "Alt+Shift+KeyV".to_owned(),
            theme: "neon".to_owned(),
            app_icon: "gold".to_owned(),
            idle_app_rows: 9,
            hide_on_blur: false,
            smart_plugin_inference: false,
            clipboard_enabled: false,
            clipboard_retention_days: 15,
            clipboard_max_items: 9999,
        };
        settings.sanitize();

        assert_eq!(settings.launcher_hotkey, DEFAULT_LAUNCHER_HOTKEY);
        assert_eq!(settings.theme, "system");
        assert_eq!(settings.app_icon, "dark");
        assert_eq!(settings.idle_app_rows, 4);
        assert_eq!(settings.idle_app_limit(), 32);
        assert!(!settings.hide_on_blur);
        assert!(!settings.smart_plugin_inference);
        assert_eq!(settings.clipboard_retention_days, 30);
        assert_eq!(settings.clipboard_max_items, 1000);
        assert!(!settings.clipboard_enabled);
    }

    #[test]
    fn defaults_new_boolean_flags_true_for_legacy_json() {
        let parsed: AppSettings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert!(parsed.hide_on_blur);
        assert!(parsed.smart_plugin_inference);
        assert_eq!(parsed.theme, "dark");
        assert_eq!(parsed.app_icon, "dark");
    }

    #[test]
    fn resolves_app_icon_across_default_fixed_and_follow_theme_modes() {
        let mut settings = AppSettings::default();
        assert_eq!(settings.app_icon, "dark");
        assert_eq!(settings.resolved_app_icon(true), "dark");
        assert_eq!(settings.resolved_app_icon(false), "dark");

        settings.app_icon = "light".to_owned();
        assert_eq!(settings.resolved_app_icon(true), "light");
        assert_eq!(settings.resolved_app_icon(false), "light");

        settings.app_icon = "theme".to_owned();
        settings.theme = "system".to_owned();
        assert_eq!(settings.resolved_app_icon(true), "dark");
        assert_eq!(settings.resolved_app_icon(false), "light");

        settings.theme = "light".to_owned();
        assert_eq!(settings.resolved_app_icon(true), "light");

        settings.theme = "dark".to_owned();
        assert_eq!(settings.resolved_app_icon(false), "dark");
    }
}
