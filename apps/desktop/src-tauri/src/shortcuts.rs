use std::str::FromStr;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

use crate::settings::AppSettings;
use crate::state::AppState;
use crate::tasks::on_main;

#[derive(Debug, Clone, Default)]
pub struct ActiveShortcuts {
    pub launcher: Option<Shortcut>,
    pub clipboard: Option<Shortcut>,
    pub launcher_error: Option<String>,
    pub clipboard_error: Option<String>,
}

/// Startup tolerates a conflict on either shortcut so Settings stays usable.
pub fn apply_initial_shortcuts(app: &AppHandle, settings: &AppSettings) {
    let register = |raw: &str, taken: Option<Shortcut>| {
        let shortcut = parse_hotkey(raw)?;
        if taken == Some(shortcut) {
            return Err("剪贴板热键与唤起热键冲突".to_owned());
        }
        app.global_shortcut()
            .register(shortcut)
            .map_err(|error| format!("热键 {raw} 注册失败：{error}"))?;
        Ok(shortcut)
    };
    let launcher = register(&settings.launcher_hotkey, None);
    let clipboard = register(&settings.clipboard_hotkey, launcher.as_ref().ok().copied());
    let state = app.state::<AppState>();
    *state.shortcuts.lock().unwrap_or_else(|e| e.into_inner()) = ActiveShortcuts {
        launcher: launcher.as_ref().ok().copied(),
        clipboard: clipboard.as_ref().ok().copied(),
        launcher_error: launcher.err(),
        clipboard_error: clipboard.err(),
    };
}

impl ActiveShortcuts {
    // An unrelated shortcut may already be unavailable. Preserve its error and
    // retry only the keys the user edited.
    pub fn updated(
        &self,
        settings: &AppSettings,
        launcher: bool,
        clipboard: bool,
    ) -> Result<Self, String> {
        let requested_launcher = parse_hotkey(&settings.launcher_hotkey)?;
        let requested_clipboard = parse_hotkey(&settings.clipboard_hotkey)?;
        if requested_launcher == requested_clipboard {
            return Err("唤起主面板快捷键不能与剪贴板历史快捷键相同".to_owned());
        }
        let mut next = self.clone();
        if launcher {
            next.launcher = Some(requested_launcher);
            next.launcher_error = None;
        }
        if clipboard {
            next.clipboard = Some(requested_clipboard);
            next.clipboard_error = None;
        }
        Ok(next)
    }

    fn keys(&self) -> impl Iterator<Item = Shortcut> {
        [self.launcher, self.clipboard].into_iter().flatten()
    }
}

/// Settings mutations are serialized. Keep the old bindings for rollback
/// and release the state lock before entering AppKit.
pub fn change_shortcuts(
    app: &AppHandle,
    change: impl FnOnce(&ActiveShortcuts) -> Result<ActiveShortcuts, String>,
) -> Result<ActiveShortcuts, String> {
    let previous = app
        .state::<AppState>()
        .shortcuts
        .lock()
        .map_err(|_| "热键状态不可用")?
        .clone();
    let next = change(&previous)?;
    on_main(app, move |app| {
        let shortcuts = app.global_shortcut();
        replace_bindings(
            &previous,
            &next,
            |key| {
                shortcuts
                    .register(key)
                    .map_err(|e| format!("注册热键 {key} 失败：{e}"))
            },
            |key| {
                shortcuts
                    .unregister(key)
                    .map_err(|e| format!("注销热键 {key} 失败：{e}"))
            },
        )?;
        *app.state::<AppState>()
            .shortcuts
            .lock()
            .map_err(|_| "热键状态不可用")? = next;
        Ok(previous)
    })
}

fn replace_bindings(
    old: &ActiveShortcuts,
    new: &ActiveShortcuts,
    mut register: impl FnMut(Shortcut) -> Result<(), String>,
    mut unregister: impl FnMut(Shortcut) -> Result<(), String>,
) -> Result<(), String> {
    // Acquire replacements first. An unchanged binding (including a swap)
    // never needs to be unregistered.
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let result: Result<(), String> = (|| {
        for key in new.keys().filter(|key| !old.keys().any(|k| k == *key)) {
            register(key)?;
            added.push(key);
        }
        for key in old.keys().filter(|key| !new.keys().any(|k| k == *key)) {
            unregister(key)?;
            removed.push(key);
        }
        Ok(())
    })();
    if let Err(mut error) = result {
        for rollback in added
            .into_iter()
            .map(unregister)
            .chain(removed.into_iter().map(register))
        {
            if let Err(reason) = rollback {
                error.push_str(&format!("，恢复热键失败：{reason}"));
            }
        }
        return Err(error);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::DEFAULT_LAUNCHER_HOTKEY;

    #[test]
    fn a_conflicting_clipboard_hotkey_does_not_block_launcher_edits() {
        let active = ActiveShortcuts {
            launcher: Some(parse_hotkey(DEFAULT_LAUNCHER_HOTKEY).unwrap()),
            clipboard_error: Some("occupied".into()),
            ..Default::default()
        };
        let settings = AppSettings {
            launcher_hotkey: "Alt+KeyT".into(),
            ..Default::default()
        };
        let next = active.updated(&settings, true, false).unwrap();
        assert_eq!(next.clipboard_error, active.clipboard_error);
        let mut added = Vec::new();
        let mut removed = Vec::new();
        replace_bindings(
            &active,
            &next,
            |key| {
                added.push(key);
                Ok(())
            },
            |key| {
                removed.push(key);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(added, [next.launcher.unwrap()]);
        assert_eq!(removed, [active.launcher.unwrap()]);
    }

    #[test]
    fn swapping_shortcuts_keeps_both_native_registrations() {
        let mut settings = AppSettings::default();
        let active = ActiveShortcuts::default()
            .updated(&settings, true, true)
            .unwrap();
        std::mem::swap(
            &mut settings.launcher_hotkey,
            &mut settings.clipboard_hotkey,
        );
        let next = active.updated(&settings, true, true).unwrap();
        assert_eq!(next.launcher, active.clipboard);
        assert_eq!(next.clipboard, active.launcher);
        replace_bindings(
            &active,
            &next,
            |_| panic!("register"),
            |_| panic!("unregister"),
        )
        .unwrap();
    }

    #[test]
    fn a_failed_second_binding_rolls_back_only_the_new_key() {
        let active = ActiveShortcuts::default();
        let next = active.updated(&AppSettings::default(), true, true).unwrap();
        let mut removed = Vec::new();
        assert!(
            replace_bindings(
                &active,
                &next,
                |key| {
                    if Some(key) == next.clipboard {
                        Err("conflict".into())
                    } else {
                        Ok(())
                    }
                },
                |key| {
                    removed.push(key);
                    Ok(())
                }
            )
            .is_err()
        );
        assert_eq!(removed, [next.launcher.unwrap()]);
    }

    #[test]
    fn validates_hotkeys_requiring_modifiers() {
        assert!(parse_hotkey("Alt+Space").is_ok());
        assert!(parse_hotkey("Alt+Shift+KeyV").is_ok());
        assert!(parse_hotkey("Command+Shift+Space").is_ok());
        assert!(parse_hotkey("Space").is_err());
        assert!(parse_hotkey("").is_err());
        assert!(parse_hotkey("InvalidKey+Foo").is_err());
    }
}
