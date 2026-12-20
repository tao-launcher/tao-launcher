mod app_icons;
mod commands;
mod db;
mod http;
mod panel;
mod plugin_archive;
mod plugin_broker;
mod plugin_protocol;
mod plugin_store;
mod settings;
mod shortcuts;
mod state;
mod tasks;
mod tray;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, RwLock};

use tao_plugin_host::{PLUGIN_PROTOCOL_SCHEME, PluginRegistry};
use tao_search::AppIndex;
use tauri::{Manager, WindowEvent};
use tauri_plugin_global_shortcut::ShortcutState;

use crate::db::StorageDb;
use crate::panel::{
    PanelTarget, configure_panel, hide_panel_with_focus_policy, remember_panel_position,
    should_hide_on_blur, show_panel, toggle_panel,
};
use crate::settings::{AppSettings, sync_app_icon};
use crate::shortcuts::{ActiveShortcuts, apply_initial_shortcuts};
use crate::state::{AppState, ClipboardHistory, FocusState, PanelState};
use crate::tray::{build_tray, start_background_workers};

pub fn run() {
    let dev_show = std::env::var_os("TAO_DEV_SHOW").is_some();

    tauri::Builder::default()
        // Must be registered first: a second launch surfaces the existing panel.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_panel(app, PanelTarget::Current);
        }))
        .plugin(tauri_nspanel::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let (launcher, clipboard) = app
                        .try_state::<AppState>()
                        .and_then(|state| {
                            state
                                .shortcuts
                                .lock()
                                .ok()
                                .map(|s| (s.launcher, s.clipboard))
                        })
                        .unwrap_or((None, None));
                    if launcher == Some(*shortcut) {
                        toggle_panel(app);
                    } else if clipboard == Some(*shortcut) {
                        show_panel(app, PanelTarget::Clipboard);
                    }
                })
                .build(),
        )
        .register_uri_scheme_protocol(PLUGIN_PROTOCOL_SCHEME, plugin_protocol::handle_request)
        .invoke_handler(tauri::generate_handler![
            commands::hide_panel,
            commands::set_panel_height,
            commands::bootstrap,
            commands::app_catalog,
            app_icons::app_icons,
            commands::search,
            commands::search_files,
            commands::execute,
            commands::clipboard_paste,
            plugin_broker::plugin_open,
            plugin_broker::plugin_close,
            plugin_broker::plugin_bridge,
            plugin_store::plugin_store_config,
            plugin_store::plugin_store_list,
            plugin_store::plugin_store_install,
            plugin_store::plugin_store_uninstall,
            settings::settings_get,
            settings::settings_update,
            settings::settings_sync_app_icon,
            settings::settings_open_accessibility,
            settings::settings_clear_clipboard,
            settings::settings_reset_usage,
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            app.manage(FocusState::default());
            app.manage(PanelState::default());

            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db = StorageDb::open(&data_dir.join("tao.sqlite3"))?;
            let app_settings = AppSettings::load(&db);
            tao_platform::reconcile_autostart_path();

            let (index_ready, index_status) = tokio::sync::watch::channel(false);
            let clipboard = db.load_clipboard(app_settings.clip_limits(tao_core::now_secs()))?;

            let user_plugin_dir = data_dir.join("plugins");
            std::fs::create_dir_all(&user_plugin_dir)?;

            let mut plugin_roots = Vec::new();
            if let Some(custom_dir) = std::env::var_os("TAO_PLUGIN_DIR") {
                plugin_roots.push(PathBuf::from(custom_dir));
            } else {
                if let Ok(resource_dir) = app.path().resource_dir() {
                    let bundled_plugins = resource_dir.join("plugins");
                    if bundled_plugins.exists() {
                        plugin_roots.push(bundled_plugins);
                    }
                }
                #[cfg(debug_assertions)]
                {
                    let workspace_examples =
                        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../plugins/examples");
                    if workspace_examples.exists() {
                        plugin_roots.push(workspace_examples);
                    }
                }
            }
            plugin_roots.push(user_plugin_dir.clone());

            let plugins = PluginRegistry::load_from_roots(&plugin_roots);
            let http = http::client_builder().build().map_err(|error| {
                std::io::Error::other(format!("HTTP 客户端初始化失败：{error}"))
            })?;

            app.manage(AppState {
                http,
                apps: RwLock::new(AppIndex::default()),
                index_status,
                app_refresh: Mutex::new(()),
                app_usage: state::AppUsage::default(),
                db,
                clipboard: RwLock::new(ClipboardHistory {
                    items: clipboard,
                    last_change: tao_platform::clipboard_change_count(),
                }),
                plugins: RwLock::new(plugins),
                plugin_roots,
                plugin_reload: Mutex::new(()),
                user_plugin_dir,
                active_plugin: Mutex::new(None),
                store_cache: Mutex::new(None),
                store_inflight: Mutex::new(HashSet::new()),
                settings: RwLock::new(app_settings.clone()),
                settings_update: Mutex::new(()),
                shortcuts: Mutex::new(ActiveShortcuts::default()),
            });

            build_tray(app)?;

            let window = app
                .get_webview_window("main")
                .expect("main window should exist");
            configure_panel(&window)?;

            apply_initial_shortcuts(app.handle(), &app_settings);
            start_background_workers(app.handle(), index_ready);
            sync_app_icon(app.handle(), &app_settings, None, false);

            if dev_show {
                show_panel(app.handle(), PanelTarget::Current);
            }

            Ok(())
        })
        .on_window_event(move |window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::Moved(position) => {
                    remember_panel_position(window.app_handle(), window, *position);
                }
                WindowEvent::Focused(false) if should_hide_on_blur(window.app_handle()) => {
                    hide_panel_with_focus_policy(window.app_handle(), false);
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Tao Launcher");
}
