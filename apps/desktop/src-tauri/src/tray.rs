use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use tao_platform::{clipboard_change_count, read_clipboard_change};
use tauri::{
    AppHandle, Manager,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};

use crate::db::StorageDb;
use crate::panel::{PanelTarget, show_panel};
use crate::settings::AppSettings;
use crate::state::{
    AppState, ClipboardHistory, MAX_CLIPBOARD_TEXT_BYTES, initialize_app_index, refresh_app_index,
};

pub fn build_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开 Tao Launcher", true, None::<&str>)?;
    let clipboard = MenuItem::with_id(app, "clipboard", "剪贴板历史", true, None::<&str>)?;
    let store = MenuItem::with_id(app, "store", "插件商店", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "设置…", true, None::<&str>)?;
    let reindex = MenuItem::with_id(app, "reindex", "重新索引应用", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出 Tao Launcher", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[&open, &clipboard, &store, &settings, &reindex, &quit],
    )?;

    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/tray-template.png"))?;

    let _tray = TrayIconBuilder::new()
        .icon(icon)
        .icon_as_template(true)
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_panel(app, PanelTarget::Current),
            "clipboard" => show_panel(app, PanelTarget::Clipboard),
            "store" => show_panel(app, PanelTarget::Store),
            "settings" => show_panel(app, PanelTarget::Settings),
            "reindex" => {
                let handle = app.clone();
                std::thread::spawn(move || refresh_app_index(&handle));
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;

    Ok(())
}

pub fn start_background_workers(app: &AppHandle, index_ready: tokio::sync::watch::Sender<bool>) {
    let refresh_app = app.clone();
    let interval = app_index_refresh_interval();
    std::thread::spawn(move || {
        initialize_app_index(&refresh_app, index_ready);
        loop {
            std::thread::sleep(interval);
            refresh_app_index(&refresh_app);
        }
    });

    let clipboard_app = app.clone();
    std::thread::spawn(move || clipboard_watcher(clipboard_app));
}

fn app_index_refresh_interval() -> Duration {
    std::env::var("TAO_INDEX_REFRESH_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
        .map(Duration::from_secs)
        .unwrap_or_else(|| Duration::from_secs(20 * 60))
}

fn clipboard_watcher(app: AppHandle) {
    let state = app.state::<AppState>();
    let mut last_prune = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(350));
        let pruning = last_prune.elapsed() >= Duration::from_secs(60);
        if let Err(error) = poll_clipboard(
            &state.clipboard,
            &state.settings,
            &state.settings_update,
            &state.db,
            pruning,
            clipboard_change_count,
            |change| read_clipboard_change(change, MAX_CLIPBOARD_TEXT_BYTES),
        ) {
            eprintln!("Tao: failed to update clipboard history: {error}");
        } else if pruning {
            last_prune = Instant::now();
        }
    }
}

fn poll_clipboard(
    clipboard: &RwLock<ClipboardHistory>,
    settings: &RwLock<AppSettings>,
    settings_update: &Mutex<()>,
    db: &StorageDb,
    pruning: bool,
    change_count: impl FnOnce() -> isize,
    read_text: impl FnOnce(isize) -> Option<String>,
) -> Result<(), String> {
    let (enabled, previous) = {
        let settings = settings.read().map_err(|_| "设置状态不可用")?;
        let history = clipboard.read().map_err(|_| "剪贴板不可用")?;
        (settings.clipboard_enabled, history.last_change)
    };
    let change = change_count();
    if !pruning && (!enabled || change == previous) {
        return Ok(());
    }
    // Pasteboard providers may be slow. Do not hold a lock across the read.
    let incoming = if enabled && change != previous {
        read_text(change).filter(|text| !text.is_empty())
    } else {
        None
    };
    // A limits change commits SQLite, the history and the new settings in
    // sequence. Never insert with the old cap between those steps.
    let _mutation = settings_update.lock().map_err(|_| "设置状态锁不可用")?;
    let settings = settings.read().map_err(|_| "设置状态不可用")?;
    let mut history = clipboard.write().map_err(|_| "剪贴板不可用")?;
    // A clear or resume may have advanced the cursor while this poll was in flight.
    if history.last_change != previous || enabled != settings.clipboard_enabled {
        return Ok(());
    }
    if pruning || incoming.is_some() {
        let now = tao_core::now_secs();
        db.update_clipboard(&mut history.items, incoming, now, settings.clip_limits(now))?;
    }
    history.last_change = change;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn in_flight_copy_observes_the_committed_cap_in_memory_and_on_disk() {
        let db = StorageDb::open(Path::new(":memory:")).unwrap();
        let settings = RwLock::new(AppSettings::default());
        let mutation = Mutex::new(());
        let now = tao_core::now_secs();
        let old = settings.read().unwrap().clip_limits(now);
        let mut items = Vec::new();
        for i in 0..210 {
            db.update_clipboard(&mut items, Some(i.to_string()), now, old)
                .unwrap();
        }
        let history = RwLock::new(ClipboardHistory {
            items,
            last_change: 1,
        });
        let (sampled, ready) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let guard = mutation.lock().unwrap();
            scope.spawn(|| {
                poll_clipboard(
                    &history,
                    &settings,
                    &mutation,
                    &db,
                    false,
                    || 2,
                    |_| {
                        sampled.send(()).unwrap();
                        Some("new".into())
                    },
                )
                .unwrap();
            });
            ready.recv().unwrap();
            let mut next = settings.read().unwrap().clone();
            next.clipboard_max_items = 200;
            let limits = next.clip_limits(now);
            db.save_settings("{}", None, Some(limits)).unwrap();
            limits.apply(&mut history.write().unwrap().items);
            *settings.write().unwrap() = next;
            drop(guard);
        });
        let persisted = db.load_clipboard(old).unwrap();
        assert_eq!(persisted.len(), 200);
        let history = history.read().unwrap();
        assert_eq!(history.items[0].text.as_ref(), "new");
        assert!(
            history
                .items
                .iter()
                .map(|item| item.id)
                .eq(persisted.iter().map(|item| item.id))
        );
    }

    #[test]
    fn resume_and_clear_exclude_unsampled_and_in_flight_copies() {
        let db = StorageDb::open(Path::new(":memory:")).unwrap();
        let settings = RwLock::new(AppSettings {
            clipboard_enabled: false,
            ..AppSettings::default()
        });
        let history = RwLock::new(ClipboardHistory {
            items: vec![],
            last_change: 1,
        });
        let mutation = Mutex::new(());
        let poll = |change, read: &dyn Fn(isize) -> Option<String>| {
            poll_clipboard(&history, &settings, &mutation, &db, false, || change, read).unwrap()
        };
        let no_read = |_: isize| panic!("should not read pasteboard text");
        poll(2, &no_read);
        // A second copy occurs during the pause, immediately before resuming.
        history.write().unwrap().last_change = 3;
        settings.write().unwrap().clipboard_enabled = true;
        poll(3, &no_read);
        poll(4, &|_| Some("before clear".into()));
        assert_eq!(history.read().unwrap().items.len(), 1);
        poll(5, &|_| {
            let mut guard = history.write().unwrap();
            db.clear_clipboard().unwrap();
            guard.items.clear();
            guard.last_change = 5;
            Some("in flight".into())
        });
        poll(5, &no_read);
        let limits = settings.read().unwrap().clip_limits(tao_core::now_secs());
        assert!(history.read().unwrap().items.is_empty());
        assert!(db.load_clipboard(limits).unwrap().is_empty());
        poll(6, &|_| Some("after clear".into()));
        assert_eq!(
            db.load_clipboard(limits).unwrap()[0].text.as_ref(),
            "after clear"
        );
    }
}
