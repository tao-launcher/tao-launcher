use std::path::{Path, PathBuf};

use rusqlite::params;
use tao_search::{AppEntry, AppIndex};

use super::StorageDb;

impl StorageDb {
    /// Only the last completed scan is eligible for startup. Local launch
    /// history is authoritative in app_usage and is applied separately.
    pub fn cached_apps(&self) -> Result<AppIndex, String> {
        let connection = self.connection.lock().map_err(|_| "数据库不可用")?;
        let mut statement = connection
            .prepare(
                "SELECT id, name, path, bundle_id, aliases, system_uses, system_last_used,
                        revision, icon FROM app_index_cache ORDER BY name, id",
            )
            .map_err(|e| e.to_string())?;
        let rows = statement
            .query_map([], |row| {
                let aliases: String = row.get(4)?;
                let icon: Option<String> = row.get(8)?;
                let mut entry = AppEntry::new(
                    row.get(0)?,
                    row.get(1)?,
                    PathBuf::from(row.get::<_, String>(2)?),
                    row.get(3)?,
                    serde_json::from_str(&aliases).unwrap_or_default(),
                    icon.filter(|value| value.starts_with("data:image/png;base64,")),
                );
                entry.system_uses = row.get(5)?;
                entry.system_last_used_at = row.get(6)?;
                entry.icon_revision = row.get(7)?;
                Ok(entry)
            })
            .map_err(|e| e.to_string())?;
        let entries = rows
            .flatten()
            .filter(|app| {
                app.path.is_absolute()
                    && app
                        .path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
            })
            .collect();
        Ok(AppIndex::from_entries(entries))
    }

    /// Keep existing PNGs for unchanged bundles. A scan never overwrites a
    /// newly rendered icon with an older snapshot from memory.
    pub fn cache_apps(&self, index: &AppIndex) -> Result<(), String> {
        let ids: Vec<_> = index.entries().iter().map(|app| &app.id).collect();
        let ids = serde_json::to_string(&ids).map_err(|e| e.to_string())?;
        self.transaction(|tx| {
            tx.execute("DELETE FROM app_index_cache WHERE id NOT IN (SELECT value FROM json_each(?1))", [ids])?;
            let mut put = tx.prepare(
                "INSERT INTO app_index_cache
                   (id, path, revision, name, bundle_id, aliases, system_uses, system_last_used)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                   path = excluded.path, revision = excluded.revision, name = excluded.name,
                   bundle_id = excluded.bundle_id, aliases = excluded.aliases,
                   system_uses = excluded.system_uses, system_last_used = excluded.system_last_used,
                   icon = CASE WHEN path = excluded.path AND revision = excluded.revision THEN icon END
                 WHERE (path, revision, name, bundle_id, aliases, system_uses, system_last_used)
                 IS NOT (excluded.path, excluded.revision, excluded.name, excluded.bundle_id,
                         excluded.aliases, excluded.system_uses, excluded.system_last_used)",
            )?;
            for entry in index.entries() {
                let Some(path) = entry.path.to_str() else { continue };
                let aliases = serde_json::to_string(&entry.aliases)
                    .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
                put.execute(params![
                    entry.id, path, entry.icon_revision, entry.name, entry.bundle_id, aliases,
                    entry.system_uses, entry.system_last_used_at,
                ])?;
            }
            Ok(())
        })
    }

    pub fn cache_app_icon(
        &self,
        id: &str,
        path: &Path,
        revision: &str,
        icon: &str,
    ) -> Result<(), String> {
        let connection = self.connection.lock().map_err(|_| "数据库不可用")?;
        connection.execute(
            "UPDATE app_index_cache SET icon = ?4 WHERE id = ?1 AND path = ?2 AND revision = ?3",
            params![id, path.to_str(), revision, icon],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &str = "data:image/png;base64,aWNvbg==";
    const ID: &str = "com.example.reader";

    fn reader() -> AppEntry {
        let mut app = AppEntry::new(
            ID.into(),
            "Reader".into(),
            "/Applications/Reader.app".into(),
            Some(ID.into()),
            vec!["微信读书".into()],
            None,
        );
        app.icon_revision = "1".into();
        app.system_uses = 12;
        app.system_last_used_at = 456;
        app
    }

    #[test]
    fn cache_restores_search_terms_and_icons_across_metadata_updates() {
        let db = StorageDb::open(Path::new(":memory:")).unwrap();
        assert!(db.cached_apps().unwrap().is_empty());
        let mut app = reader();
        db.cache_apps(&AppIndex::from_entries(vec![app.clone()]))
            .unwrap();
        db.cache_app_icon(ID, &app.path, &app.icon_revision, PNG)
            .unwrap();
        app.name = "Library".into();
        app.uses = 99;
        db.cache_apps(&AppIndex::from_entries(vec![app])).unwrap();

        let cached = db.cached_apps().unwrap();
        let entry = cached.get(ID).unwrap();
        assert_eq!(entry.name, "Library");
        assert_eq!(entry.uses, 0, "local history is stored separately");
        assert_eq!((entry.system_uses, entry.system_last_used_at), (12, 456));
        assert_eq!(cached.search("wxds", 1)[0].icon.as_deref(), Some(PNG));
        assert_eq!(cached.search("library", 1)[0].id, format!("app:{ID}"));
    }

    #[test]
    fn a_move_or_upgrade_rejects_stale_icons_and_removal_prunes_the_cache() {
        let db = StorageDb::open(Path::new(":memory:")).unwrap();
        let mut app = reader();
        db.cache_apps(&AppIndex::from_entries(vec![app.clone()]))
            .unwrap();
        for change_path in [true, false] {
            let old = app.clone();
            db.cache_app_icon(ID, &old.path, &old.icon_revision, PNG)
                .unwrap();
            assert_eq!(db.cached_apps().unwrap().icon_count(), 1);
            if change_path {
                app.path = "/Applications/Books/Reader.app".into();
            } else {
                app.icon_revision = "2".into();
            }
            db.cache_apps(&AppIndex::from_entries(vec![app.clone()]))
                .unwrap();
            db.cache_app_icon(ID, &old.path, &old.icon_revision, PNG)
                .unwrap();
            assert_eq!(db.cached_apps().unwrap().icon_count(), 0);
        }
        db.cache_apps(&AppIndex::default()).unwrap();
        assert!(db.cached_apps().unwrap().is_empty());
    }
}
