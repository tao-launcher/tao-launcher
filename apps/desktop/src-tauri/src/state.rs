use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, RwLock};

use tao_platform::frontmost_pid;
use tao_plugin_host::PluginRegistry;
use tao_search::AppIndex;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};

use crate::db::{ClipItem, StorageDb};

pub const MAX_CLIPBOARD_TEXT_BYTES: usize = 1_000_000;

/// The app that was frontmost before the panel was shown. Stores only a PID so
/// it can safely cross threads without holding AppKit objects.
#[derive(Default)]
pub struct FocusState {
    previous_pid: AtomicI32,
}

impl FocusState {
    pub fn remember_current(&self) {
        if let Some(pid) = frontmost_pid() {
            self.previous_pid.store(pid, Ordering::Relaxed);
        }
    }

    pub fn take(&self) -> Option<i32> {
        let pid = self.previous_pid.swap(-1, Ordering::Relaxed);
        (pid > 0).then_some(pid)
    }

    pub fn get(&self) -> Option<i32> {
        let pid = self.previous_pid.load(Ordering::Relaxed);
        (pid > 0).then_some(pid)
    }

    pub fn clear(&self) {
        self.previous_pid.store(-1, Ordering::Relaxed);
    }

    /// Leave the target application in front on success. On an error the
    /// launcher stays open and Escape should still restore the original app.
    pub fn handoff(&self, opened: std::io::Result<()>) -> std::io::Result<()> {
        opened.inspect(|_| self.clear())
    }
}

/// Session-scoped per-display panel positions.
#[derive(Default)]
pub struct PanelState {
    pub positions: Mutex<HashMap<String, PhysicalPosition<i32>>>,
}

pub struct ClipboardHistory {
    pub items: Vec<ClipItem>,
    pub last_change: isize,
}

pub struct AppState {
    pub apps: RwLock<AppIndex>,
    pub index_status: tokio::sync::watch::Receiver<bool>,
    pub app_refresh: Mutex<()>,
    pub app_usage: AppUsage,
    pub db: StorageDb,
    pub clipboard: RwLock<ClipboardHistory>,
    pub plugins: RwLock<PluginRegistry>,
    pub plugin_roots: Vec<PathBuf>,
    pub plugin_reload: Mutex<()>,
    pub user_plugin_dir: PathBuf,
    pub active_plugin: Mutex<Option<String>>,
    pub store_cache: Mutex<Option<crate::plugin_store::StoreCache>>,
    pub store_inflight: Mutex<HashSet<String>>,
    pub settings: RwLock<crate::settings::AppSettings>,
    pub settings_update: Mutex<()>,
    pub shortcuts: Mutex<crate::shortcuts::ActiveShortcuts>,
    pub http: reqwest::Client,
}

impl AppState {
    /// Only app searches wait for the very first snapshot. The window and
    /// hotkeys remain responsive, and an early Enter waits for real results.
    pub async fn wait_for_apps(&self) {
        if !*self.index_status.borrow() {
            let _ = self.index_status.clone().wait_for(|ready| *ready).await;
        }
    }
}

pub fn reload_plugins(state: &AppState) {
    replace_plugins(&state.plugin_reload, &state.plugins, || {
        PluginRegistry::load_from_roots(&state.plugin_roots)
    });
}

fn replace_plugins(
    reload: &Mutex<()>,
    plugins: &RwLock<PluginRegistry>,
    scan: impl FnOnce() -> PluginRegistry,
) {
    // Serialize scan + publication, while searches keep reading the old registry.
    let _reload = reload.lock().unwrap_or_else(|error| error.into_inner());
    let next = scan();
    *plugins.write().unwrap_or_else(|error| error.into_inner()) = next;
}

pub fn initialize_app_index(app: &AppHandle, ready: tokio::sync::watch::Sender<bool>) {
    let state = app.state::<AppState>();
    let _refresh = state.app_refresh.lock().unwrap_or_else(|e| e.into_inner());
    let mut cached = state.db.cached_apps().unwrap_or_else(|error| {
        eprintln!("Tao: rebuilding unreadable application cache: {error}");
        AppIndex::default()
    });
    let restored = !cached.is_empty();
    if restored {
        // Tao's own appearance can change independently of its bundle version.
        if let Some(own_app) = cached.get_mut(&app.config().identifier) {
            own_app.icon = None;
        }
        state.app_usage.publish(&state.apps, &state.db, cached);
        ready.send_replace(true);
    }
    let count = rebuild_apps(&state);
    if restored {
        let _ = app.emit("app-index:updated", count);
    } else {
        ready.send_replace(true);
    }
}

pub fn refresh_app_index(app: &AppHandle) {
    let state = app.state::<AppState>();
    let _refresh = state.app_refresh.lock().unwrap_or_else(|e| e.into_inner());
    reload_plugins(&state);
    let count = rebuild_apps(&state);
    let _ = app.emit("app-index:updated", count);
}

fn rebuild_apps(state: &AppState) -> usize {
    let next_index = AppIndex::scan();
    if let Err(error) = state.db.cache_apps(&next_index) {
        eprintln!("Tao: failed to cache application index: {error}");
    }
    state.app_usage.publish(&state.apps, &state.db, next_index)
}

// Serialize the read-modify-publish step with launches and resets. Scans and
// cache writes stay outside this lock and searches only take the index lock.
#[derive(Default)]
pub struct AppUsage(Mutex<()>);

impl AppUsage {
    fn publish(&self, apps: &RwLock<AppIndex>, db: &StorageDb, mut next: AppIndex) -> usize {
        let _usage = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let usage = db.load_app_usage().unwrap_or_else(|error| {
            eprintln!("Tao: failed to load application usage: {error}");
            apps.read()
                .unwrap_or_else(|e| e.into_inner())
                .entries()
                .iter()
                .map(|entry| (entry.id.clone(), (entry.uses, entry.last_used_at)))
                .collect()
        });
        next.apply_usage(&usage);
        let mut current = apps.write().unwrap_or_else(|e| e.into_inner());
        next.carry_over_icons(&current);
        *current = next;
        current.len()
    }

    pub fn record(
        &self,
        apps: &RwLock<AppIndex>,
        db: &StorageDb,
        entry_id: &str,
    ) -> Result<(), String> {
        let _usage = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let now = tao_core::now_secs();
        let uses = db.record_app_usage(entry_id, now)?;
        if let Some(entry) = apps
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(entry_id)
        {
            entry.uses = uses;
            entry.last_used_at = now;
        }
        Ok(())
    }

    pub fn reset(&self, apps: &RwLock<AppIndex>, db: &StorageDb) -> Result<(), String> {
        let _usage = self.0.lock().unwrap_or_else(|e| e.into_inner());
        db.clear_app_usage()?;
        apps.write()
            .unwrap_or_else(|e| e.into_inner())
            .reset_usage();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuild_uses_the_latest_reset_and_launch_counts() {
        let usage = AppUsage::default();
        let db = StorageDb::open(std::path::Path::new(":memory:")).unwrap();
        let scan = || {
            AppIndex::from_entries(vec![tao_search::AppEntry::new(
                "id".into(),
                "App".into(),
                "App.app".into(),
                None,
                vec![],
                None,
            )])
        };
        let apps = RwLock::new(scan());
        usage.record(&apps, &db, "id").unwrap();
        let mut stale = scan();
        stale.apply_usage(&db.load_app_usage().unwrap());
        usage.reset(&apps, &db).unwrap();
        usage.publish(&apps, &db, stale);
        assert_eq!(apps.read().unwrap().get("id").unwrap().uses, 0);
        let in_flight = scan();
        usage.record(&apps, &db, "id").unwrap();
        usage.publish(&apps, &db, in_flight);
        assert_eq!(apps.read().unwrap().get("id").unwrap().uses, 1);
        assert_eq!(db.load_app_usage().unwrap()["id"].0, 1);
    }

    #[test]
    fn only_a_successful_external_open_cancels_focus_restoration() {
        let focus = FocusState {
            previous_pid: AtomicI32::new(42),
        };
        assert!(focus.handoff(Err(std::io::Error::other("failed"))).is_err());
        assert_eq!(focus.get(), Some(42));
        focus.handoff(Ok(())).unwrap();
        assert_eq!(focus.take(), None);
    }

    #[test]
    fn a_reload_serializes_scans_without_blocking_readers() {
        let reload = Mutex::new(());
        let plugins = RwLock::new(PluginRegistry::default());
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../plugins/examples");
        let (scanning, started) = std::sync::mpsc::channel();
        let (resume, wait) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                replace_plugins(&reload, &plugins, move || {
                    scanning.send(()).unwrap();
                    wait.recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                    PluginRegistry::default()
                })
            });
            started.recv().unwrap();
            assert!(reload.try_lock().is_err());
            assert!(plugins.try_read().unwrap().is_empty());
            scope.spawn(|| replace_plugins(&reload, &plugins, || PluginRegistry::load(&root)));
            resume.send(()).unwrap();
        });
        assert!(plugins.read().unwrap().get("com.tao.json-format").is_some());
    }
}
