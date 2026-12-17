use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use tao_search::AppIndex;
use tauri::{AppHandle, Manager};

use crate::state::AppState;

const ICON_BATCH: usize = 4;

struct RenderedIcon {
    id: String,
    path: PathBuf,
    revision: String,
    url: String,
    newly_rendered: bool,
}

/// AppKit runs on the main thread for at most one small visible batch. No
/// index lock is held while drawing, and disk writes run off the main thread.
#[tauri::command]
pub async fn app_icons(
    ids: Vec<String>,
    app: AppHandle,
) -> Result<HashMap<String, String>, String> {
    if ids.len() > ICON_BATCH {
        return Err("图标请求超出批次上限".to_owned());
    }
    let (send, receive) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let state = handle.state::<AppState>();
        let icons = ids
            .iter()
            .filter_map(|id| {
                load_icon(
                    &state.apps,
                    id.strip_prefix("app:")?,
                    tao_platform::app_icon_data_url,
                )
            })
            .collect::<Vec<_>>();
        let _ = send.send(icons);
    })
    .map_err(|e| e.to_string())?;
    let icons = receive.await.map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut result = HashMap::new();
        for icon in icons {
            if icon.newly_rendered
                && icon.id != app.config().identifier
                && let Err(error) =
                    state
                        .db
                        .cache_app_icon(&icon.id, &icon.path, &icon.revision, &icon.url)
            {
                eprintln!("Tao: failed to cache application icon: {error}");
            }
            result.insert(format!("app:{}", icon.id), icon.url);
        }
        result
    })
    .await
    .map_err(|e| e.to_string())
}

fn load_icon(
    apps: &RwLock<AppIndex>,
    id: &str,
    draw: impl FnOnce(&Path) -> Option<String>,
) -> Option<RenderedIcon> {
    let (path, revision, cached) = {
        let index = apps.read().ok()?;
        let entry = index.get(id)?;
        (
            entry.path.clone(),
            entry.icon_revision.clone(),
            entry.icon.clone(),
        )
    };
    let newly_rendered = cached.is_none();
    let url = match cached {
        Some(url) => url,
        None => {
            let url = draw(&path)?;
            let mut index = apps.write().ok()?;
            let entry = index.get_mut(id)?;
            if entry.path != path || entry.icon_revision != revision {
                return None;
            }
            entry.icon = Some(url.clone());
            url
        }
    };
    Some(RenderedIcon {
        id: id.to_owned(),
        path,
        revision,
        url,
        newly_rendered,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tao_search::AppEntry;

    fn index() -> RwLock<AppIndex> {
        RwLock::new(AppIndex::from_entries(vec![AppEntry::new(
            "editor".into(),
            "Editor".into(),
            "/Applications/Editor.app".into(),
            None,
            vec![],
            None,
        )]))
    }

    #[test]
    fn only_draws_known_missing_icons_outside_the_index_lock() {
        let apps = index();
        assert!(load_icon(&apps, "absent", |_| panic!("unknown app")).is_none());
        let first = load_icon(&apps, "editor", |path| {
            assert!(apps.try_write().is_ok());
            assert_eq!(path, Path::new("/Applications/Editor.app"));
            Some("png".into())
        })
        .unwrap();
        assert!(first.newly_rendered);
        let second = load_icon(&apps, "editor", |_| panic!("already drawn")).unwrap();
        assert!(!second.newly_rendered);
        assert_eq!(second.url, first.url);
    }

    #[test]
    fn discards_an_icon_when_the_bundle_changed_during_rendering() {
        let apps = index();
        let result = load_icon(&apps, "editor", |_| {
            let mut index = apps.try_write().unwrap();
            index.get_mut("editor").unwrap().icon_revision = "2".into();
            Some("old".into())
        });
        assert!(result.is_none());
        assert_eq!(apps.read().unwrap().icon_count(), 0);
    }
}
