mod app_cache;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, params};

pub const SETTING_APP_JSON: &str = "app_settings_json";
pub const SETTING_REGISTRY_URL: &str = "plugin_registry_url";
pub const MAX_CLIPBOARD_ITEMS: usize = 500;
pub const MAX_PLUGIN_STORAGE_QUOTA_BYTES: usize = 5 * 1024 * 1024;
const SECS_PER_DAY: i64 = 24 * 60 * 60;

#[derive(Debug, Clone)]
pub struct ClipItem {
    pub id: i64,
    pub text: Arc<str>,
    pub created_at: i64,
}

/// One cutoff for SQLite and the search cache, including the boundary second.
#[derive(Clone, Copy)]
pub struct ClipLimits {
    cutoff: i64,
    max_items: usize,
}

impl ClipLimits {
    pub fn at(now: i64, days: u32, max_items: usize) -> Self {
        let cutoff = if days == 0 {
            i64::MIN
        } else {
            now - i64::from(days) * SECS_PER_DAY
        };
        Self {
            cutoff,
            max_items: max_items.max(1),
        }
    }

    pub fn keeps(self, item: &ClipItem) -> bool {
        item.created_at >= self.cutoff
    }

    pub fn apply(self, items: &mut Vec<ClipItem>) {
        items.retain(|item| self.keeps(item));
        items.truncate(self.max_items);
    }

    fn prune(self, db: &Connection) -> rusqlite::Result<()> {
        if self.cutoff != i64::MIN {
            db.execute(
                "DELETE FROM clipboard_items WHERE created_at < ?1",
                [self.cutoff],
            )?;
        }
        db.execute(
            "DELETE FROM clipboard_items WHERE id NOT IN (
               SELECT id FROM clipboard_items ORDER BY copy_seq DESC, id DESC LIMIT ?1
             )",
            [self.max_items as i64],
        )?;
        Ok(())
    }
}

pub struct StorageDb {
    connection: Mutex<Connection>,
}

impl StorageDb {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let connection = Connection::open(path)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if path != Path::new(":memory:") {
                let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
            }
        }

        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             CREATE TABLE IF NOT EXISTS app_usage (
               entry_id TEXT PRIMARY KEY,
               uses INTEGER NOT NULL DEFAULT 0,
               last_used_at INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS app_index_cache (
               id TEXT PRIMARY KEY,
               path TEXT NOT NULL,
               revision TEXT NOT NULL,
               name TEXT NOT NULL,
               bundle_id TEXT,
               aliases TEXT NOT NULL,
               system_uses INTEGER NOT NULL,
               system_last_used INTEGER NOT NULL,
               icon TEXT
             );
             CREATE TABLE IF NOT EXISTS clipboard_items (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               text TEXT NOT NULL,
               created_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_clipboard_created
               ON clipboard_items(created_at DESC);
             CREATE TABLE IF NOT EXISTS plugin_storage (
               plugin_id TEXT NOT NULL,
               key TEXT NOT NULL,
               value TEXT NOT NULL,
               PRIMARY KEY (plugin_id, key)
             );
             CREATE TABLE IF NOT EXISTS app_settings (
               key TEXT PRIMARY KEY,
               value TEXT NOT NULL
             );",
        )?;

        Self::migrate_clipboard(&connection)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn migrate_clipboard(connection: &Connection) -> rusqlite::Result<()> {
        // Older databases use descending IDs for recency. A shared initial
        // sequence preserves that order until each row is copied again.
        if !connection.column_exists(None, "clipboard_items", "copy_seq")? {
            connection.execute_batch(
                "ALTER TABLE clipboard_items ADD COLUMN copy_seq INTEGER NOT NULL DEFAULT 0;",
            )?;
        }
        connection.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_clipboard_recency ON clipboard_items(copy_seq DESC, id DESC);",
        )
    }

    pub fn load_app_usage(&self) -> Result<HashMap<String, (u32, i64)>, String> {
        let connection = self.connection.lock().map_err(|_| "数据库不可用")?;
        let mut statement = connection
            .prepare("SELECT entry_id, uses, last_used_at FROM app_usage")
            .map_err(|e| e.to_string())?;
        statement
            .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))
            .and_then(|rows| rows.collect())
            .map_err(|e| e.to_string())
    }

    /// Publish only a count confirmed by SQLite. A failed write leaves the
    /// displayed count unchanged, including across the next index rebuild.
    pub fn record_app_usage(&self, entry_id: &str, last_used_at: i64) -> Result<u32, String> {
        self.connection
            .lock()
            .map_err(|_| "数据库不可用")?
            .query_row(
                "INSERT INTO app_usage(entry_id, uses, last_used_at) VALUES (?1, 1, ?2)
                 ON CONFLICT(entry_id) DO UPDATE SET
                   uses = MIN(app_usage.uses + 1, ?3),
                   last_used_at = excluded.last_used_at
                 RETURNING uses",
                params![entry_id, last_used_at, u32::MAX],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())
    }

    fn transaction<T>(
        &self,
        apply: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, String> {
        let mut connection = self.connection.lock().map_err(|_| "数据库不可用")?;
        let tx = connection.transaction().map_err(|e| e.to_string())?;
        let value = apply(&tx).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(value)
    }

    pub fn load_clipboard(&self, limits: ClipLimits) -> Result<Vec<ClipItem>, String> {
        self.transaction(|tx| {
            limits.prune(tx)?;
            let mut statement = tx.prepare(
                "SELECT id, text, created_at FROM clipboard_items ORDER BY copy_seq DESC, id DESC",
            )?;
            statement
                .query_map([], |row| {
                    Ok(ClipItem {
                        id: row.get(0)?,
                        text: row.get::<_, String>(1)?.into(),
                        created_at: row.get(2)?,
                    })
                })?
                .collect()
        })
    }

    /// The caller holds the clipboard write lock across the transaction and
    /// cache update. Deduplication follows the actual history, including clears.
    pub fn update_clipboard(
        &self,
        items: &mut Vec<ClipItem>,
        incoming: Option<String>,
        now: i64,
        limits: ClipLimits,
    ) -> Result<(), String> {
        let mut incoming = incoming.filter(|text| !text.is_empty());
        let mut matches = Vec::new();
        if let Some(text) = incoming.as_deref() {
            for (index, item) in items.iter().enumerate() {
                if item.text.as_ref() == text {
                    matches.push(index);
                }
            }
            // A same-second repeat is idle unless legacy duplicates need removal.
            if matches == [0] && items[0].created_at == now {
                incoming = None;
            }
        }
        if incoming.is_none()
            && items.len() <= limits.max_items
            && items.iter().all(|item| limits.keeps(item))
        {
            return Ok(());
        }
        let added = self.transaction(|tx| {
            let added = if let Some(text) = incoming {
                // The panel may still reference the original ID. Update only
                // recency, including when two copies occur in the same second.
                let seq: i64 = tx.query_row(
                    "SELECT COALESCE(MAX(copy_seq), 0) + 1 FROM clipboard_items", [], |row| row.get(0)
                )?;
                let (id, text) = if let Some((&first, duplicates)) = matches.split_first() {
                    let existing = &items[first];
                    tx.execute(
                        "UPDATE clipboard_items SET created_at = ?1, copy_seq = ?2 WHERE id = ?3",
                        params![now, seq, existing.id],
                    )?;
                    for &index in duplicates {
                        tx.execute("DELETE FROM clipboard_items WHERE id = ?1", [items[index].id])?;
                    }
                    (existing.id, existing.text.clone())
                } else {
                    tx.execute(
                        "INSERT INTO clipboard_items(text, created_at, copy_seq) VALUES (?1, ?2, ?3)",
                        params![text, now, seq],
                    )?;
                    (tx.last_insert_rowid(), text.into())
                };
                Some(ClipItem { id, text, created_at: now })
            } else {
                None
            };
            limits.prune(tx)?;
            Ok(added)
        })?;

        if let Some(item) = added {
            for index in matches.into_iter().rev() {
                items.remove(index);
            }
            items.insert(0, item);
        }
        limits.apply(items);
        Ok(())
    }

    pub fn clear_clipboard(&self) -> Result<(), &'static str> {
        let Ok(connection) = self.connection.lock() else {
            return Err("数据库不可用");
        };
        connection
            .execute("DELETE FROM clipboard_items", [])
            .map(|_| ())
            .map_err(|_| "清空剪贴板历史失败")
    }

    pub fn clear_app_usage(&self) -> Result<(), &'static str> {
        let Ok(connection) = self.connection.lock() else {
            return Err("数据库不可用");
        };
        connection
            .execute("DELETE FROM app_usage", [])
            .map(|_| ())
            .map_err(|_| "清除应用热度统计失败")
    }

    pub fn plugin_get(&self, plugin_id: &str, key: &str) -> Option<String> {
        let Ok(connection) = self.connection.lock() else {
            return None;
        };
        connection
            .query_row(
                "SELECT value FROM plugin_storage WHERE plugin_id = ?1 AND key = ?2",
                params![plugin_id, key],
                |row| row.get(0),
            )
            .ok()
    }

    pub fn plugin_set(&self, plugin_id: &str, key: &str, value: &str) -> Result<(), &'static str> {
        let Ok(connection) = self.connection.lock() else {
            return Err("数据库不可用");
        };

        let other_bytes: i64 = connection
            .query_row(
                "SELECT COALESCE(SUM(LENGTH(CAST(key AS BLOB)) + LENGTH(CAST(value AS BLOB))), 0)
                 FROM plugin_storage
                 WHERE plugin_id = ?1 AND key != ?2",
                params![plugin_id, key],
                |row| row.get(0),
            )
            .unwrap_or(0);

        let next_total =
            (other_bytes.max(0) as usize).saturating_add(key.len().saturating_add(value.len()));
        if next_total > MAX_PLUGIN_STORAGE_QUOTA_BYTES {
            return Err("插件 storage 总配额超过 5MB");
        }

        connection
            .execute(
                "INSERT INTO plugin_storage(plugin_id, key, value)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(plugin_id, key) DO UPDATE SET value = excluded.value",
                params![plugin_id, key, value],
            )
            .map(|_| ())
            .map_err(|_| "storage 写入失败")
    }

    pub fn plugin_remove(&self, plugin_id: &str, key: &str) -> Result<(), &'static str> {
        let Ok(connection) = self.connection.lock() else {
            return Err("数据库不可用");
        };
        connection
            .execute(
                "DELETE FROM plugin_storage WHERE plugin_id = ?1 AND key = ?2",
                params![plugin_id, key],
            )
            .map(|_| ())
            .map_err(|_| "storage 删除失败")
    }

    pub fn plugin_keys(&self, plugin_id: &str) -> Vec<String> {
        let Ok(connection) = self.connection.lock() else {
            return Vec::new();
        };
        let Ok(mut statement) = connection
            .prepare("SELECT key FROM plugin_storage WHERE plugin_id = ?1 ORDER BY key ASC")
        else {
            return Vec::new();
        };
        let Ok(rows) = statement.query_map(params![plugin_id], |row| row.get::<_, String>(0))
        else {
            return Vec::new();
        };
        rows.flatten().collect()
    }

    pub fn plugin_clear_storage(&self, plugin_id: &str) -> Result<(), &'static str> {
        let Ok(connection) = self.connection.lock() else {
            return Err("数据库不可用");
        };
        connection
            .execute(
                "DELETE FROM plugin_storage WHERE plugin_id = ?1",
                params![plugin_id],
            )
            .map(|_| ())
            .map_err(|_| "清理插件 storage 失败")
    }

    pub fn setting_get(&self, key: &str) -> Option<String> {
        let Ok(connection) = self.connection.lock() else {
            return None;
        };
        connection
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .ok()
    }

    /// Saving a retention change and applying it must succeed or fail together.
    /// A missing registry patch preserves the source, an empty one restores the default.
    pub fn save_settings(
        &self,
        json: &str,
        registry: Option<&str>,
        limits: Option<ClipLimits>,
    ) -> Result<(), String> {
        const UPSERT: &str = "INSERT INTO app_settings(key, value) VALUES (?1, ?2)
                             ON CONFLICT(key) DO UPDATE SET value = excluded.value";
        self.transaction(|tx| {
            tx.execute(UPSERT, [SETTING_APP_JSON, json])?;
            match registry {
                Some("") => {
                    tx.execute(
                        "DELETE FROM app_settings WHERE key = ?1",
                        [SETTING_REGISTRY_URL],
                    )?;
                }
                Some(url) => {
                    tx.execute(UPSERT, [SETTING_REGISTRY_URL, url])?;
                }
                None => {}
            }
            if let Some(limits) = limits {
                limits.prune(tx)?;
            }
            Ok(())
        })
        .map_err(|error| format!("保存设置失败：{error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recopy_keeps_legacy_ids_through_reordering_and_pruning() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(
            "CREATE TABLE clipboard_items (
                id INTEGER PRIMARY KEY AUTOINCREMENT, text TEXT NOT NULL, created_at INTEGER NOT NULL);
             INSERT INTO clipboard_items(text, created_at) VALUES ('A', 1), ('B', 1);"
        ).unwrap();
        StorageDb::migrate_clipboard(&connection).unwrap();
        StorageDb::migrate_clipboard(&connection).unwrap();
        let db = StorageDb {
            connection: Mutex::new(connection),
        };
        let limits = ClipLimits::at(1, 0, 500);
        let mut items = db.load_clipboard(limits).unwrap();
        assert_eq!(items[0].text.as_ref(), "B");
        let visible_id = items[1].id;
        for _ in 0..2 {
            db.update_clipboard(&mut items, Some("A".into()), 1, limits)
                .unwrap();
            assert_eq!(items[0].id, visible_id);
            assert_eq!(db.load_clipboard(limits).unwrap()[0].id, visible_id);
        }
        db.update_clipboard(&mut items, None, 1, ClipLimits::at(1, 0, 1))
            .unwrap();
        let persisted = db.load_clipboard(limits).unwrap();
        assert_eq!(persisted.len(), 1);
        assert_eq!(persisted[0].id, visible_id);
    }

    #[test]
    fn recopy_removes_legacy_duplicates_only_after_commit() {
        let db = StorageDb::open(Path::new(":memory:")).unwrap();
        let limits = ClipLimits::at(100, 0, 500);
        db.connection.lock().unwrap().execute_batch(
            "INSERT INTO clipboard_items(text, created_at) VALUES ('A', 1), ('B', 2), ('A', 100);
             CREATE TRIGGER fail_delete BEFORE DELETE ON clipboard_items
             BEGIN SELECT RAISE(ABORT, 'simulated write failure'); END;",
        ).unwrap();
        let mut items = db.load_clipboard(limits).unwrap();
        let first = items[0].clone();
        assert!(
            db.update_clipboard(&mut items, Some("A".into()), 100, limits)
                .is_err()
        );
        assert_eq!(items.len(), 3);
        db.connection
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_delete")
            .unwrap();
        db.update_clipboard(&mut items, Some("A".into()), 100, limits)
            .unwrap();
        assert!(Arc::ptr_eq(&items[0].text, &first.text));
        for history in [items, db.load_clipboard(limits).unwrap()] {
            assert_eq!(history.len(), 2);
            assert_eq!(history[0].id, first.id);
            assert_eq!(history[1].text.as_ref(), "B");
        }
    }

    #[test]
    fn immediate_recopies_skip_writes_but_a_new_timestamp_is_persisted() {
        let db = StorageDb::open(Path::new(":memory:")).unwrap();
        let limits = ClipLimits::at(100, 0, 500);
        let mut items = vec![];
        let changes = || db.connection.lock().unwrap().total_changes();
        db.update_clipboard(&mut items, Some("A".into()), 100, limits)
            .unwrap();
        let first = changes();
        db.update_clipboard(&mut items, Some("A".into()), 100, limits)
            .unwrap();
        assert_eq!(changes(), first);
        db.update_clipboard(&mut items, Some("A".into()), 101, limits)
            .unwrap();
        assert_eq!(db.load_clipboard(limits).unwrap()[0].created_at, 101);
    }

    #[test]
    fn failed_usage_write_does_not_publish_a_phantom_launch() {
        let db = StorageDb::open(Path::new(":memory:")).unwrap();
        let usage = crate::state::AppUsage::default();
        let apps = std::sync::RwLock::new(tao_search::AppIndex::from_entries(vec![
            tao_search::AppEntry::new(
                "id".into(),
                "App".into(),
                "App.app".into(),
                None,
                vec![],
                None,
            ),
        ]));
        usage.record(&apps, &db, "id").unwrap();
        db.connection
            .lock()
            .unwrap()
            .execute_batch("PRAGMA query_only = ON")
            .unwrap();
        assert!(usage.record(&apps, &db, "id").is_err());
        assert_eq!(apps.read().unwrap().get("id").unwrap().uses, 1);
        assert_eq!(db.load_app_usage().unwrap()["id"].0, 1);
    }

    #[test]
    fn failing_prune_rolls_back_settings_and_registry_together() {
        let db = StorageDb::open(Path::new(":memory:")).unwrap();
        db.save_settings("before", Some("old"), None).unwrap();
        db.connection
            .lock()
            .unwrap()
            .execute_batch(
                "INSERT INTO clipboard_items(text, created_at) VALUES ('old', 0);
             CREATE TRIGGER fail_prune BEFORE DELETE ON clipboard_items
             BEGIN SELECT RAISE(ABORT, 'simulated write failure'); END;",
            )
            .unwrap();
        let limits = ClipLimits::at(10 * SECS_PER_DAY, 7, 200);
        assert!(
            db.save_settings("after", Some("new"), Some(limits))
                .is_err()
        );
        assert_eq!(db.setting_get(SETTING_APP_JSON).as_deref(), Some("before"));
        assert_eq!(db.setting_get(SETTING_REGISTRY_URL).as_deref(), Some("old"));
    }

    #[test]
    fn clipboard_expires_on_insert_and_while_idle() {
        let db = StorageDb::open(Path::new(":memory:")).unwrap();
        let mut items = vec![];
        let day = SECS_PER_DAY;
        let all = ClipLimits::at(0, 0, 500);
        for (time, text) in [
            (0, Some("first")),
            (7 * day, Some("boundary")),
            (8 * day, Some("next")),
            (16 * day, None),
        ] {
            db.update_clipboard(
                &mut items,
                text.map(str::to_owned),
                time,
                ClipLimits::at(time, 7, 500),
            )
            .unwrap();
            let persisted = db.load_clipboard(all).unwrap();
            assert_eq!(
                items.iter().map(|i| i.id).collect::<Vec<_>>(),
                persisted.iter().map(|i| i.id).collect::<Vec<_>>()
            );
            if time == 7 * day {
                assert_eq!(items.len(), 2);
            }
            if time == 8 * day {
                assert_eq!(items.last().unwrap().text.as_ref(), "boundary");
            }
        }
        assert!(items.is_empty());
    }

    #[test]
    fn persists_usage_clipboard_dedup_and_plugin_storage() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("tao.sqlite3");
        let db = StorageDb::open(&db_path).expect("db should open");

        for count in 1..=3 {
            assert_eq!(
                db.record_app_usage("com.apple.Safari", 1_700_000_000)
                    .unwrap(),
                count
            );
        }
        drop(db);
        let db = StorageDb::open(&db_path).unwrap();
        assert_eq!(
            db.load_app_usage().unwrap().get("com.apple.Safari"),
            Some(&(3, 1_700_000_000))
        );

        let limits = ClipLimits::at(100, 30, 500);
        let mut clips = db.load_clipboard(limits).unwrap();
        for text in ["hello", "hello", "world"] {
            db.update_clipboard(&mut clips, Some(text.into()), 100, limits)
                .unwrap();
        }
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].text.as_ref(), "world");
        let one = ClipLimits::at(100, 30, 1);
        db.update_clipboard(&mut clips, None, 100, one).unwrap();
        assert_eq!(clips.len(), 1);
        assert_eq!(db.load_clipboard(limits).unwrap().len(), 1);
        db.clear_clipboard().unwrap();
        clips.clear();
        assert!(db.load_clipboard(limits).unwrap().is_empty());
        db.update_clipboard(&mut clips, Some("world".into()), 101, limits)
            .unwrap();
        assert_eq!(clips.len(), 1);

        assert!(db.clear_app_usage().is_ok());
        assert!(db.load_app_usage().unwrap().is_empty());

        // Re-copying an older entry moves it to the top without duplicates.
        db.clear_clipboard().unwrap();
        let mut recopy = vec![];
        db.update_clipboard(&mut recopy, Some("alpha".into()), 100, limits)
            .unwrap();
        db.update_clipboard(&mut recopy, Some("beta".into()), 101, limits)
            .unwrap();
        db.update_clipboard(&mut recopy, Some("alpha".into()), 102, limits)
            .unwrap();
        assert_eq!(recopy.len(), 2);
        assert_eq!(recopy[0].text.as_ref(), "alpha");
        assert_eq!(recopy[0].created_at, 102);
        assert_eq!(recopy[1].text.as_ref(), "beta");
        let persisted_texts: Vec<_> = db
            .load_clipboard(limits)
            .unwrap()
            .into_iter()
            .map(|item| item.text.to_string())
            .collect();
        assert_eq!(persisted_texts, vec!["alpha", "beta"]);
        db.clear_clipboard().unwrap();

        assert!(db.plugin_set("com.tao.json", "draft", "{}").is_ok());
        assert!(db.plugin_set("com.tao.json", "indent", "2").is_ok());
        assert_eq!(
            db.plugin_get("com.tao.json", "draft").as_deref(),
            Some("{}")
        );
        assert_eq!(db.plugin_keys("com.tao.json"), vec!["draft", "indent"]);
        assert!(db.plugin_remove("com.tao.json", "indent").is_ok());
        assert_eq!(db.plugin_keys("com.tao.json"), vec!["draft"]);
        assert!(db.plugin_clear_storage("com.tao.json").is_ok());
        assert!(db.plugin_keys("com.tao.json").is_empty());

        assert!(
            db.save_settings("{}", Some("https://example.com/registry.json"), None)
                .is_ok()
        );
        assert_eq!(
            db.setting_get("plugin_registry_url").as_deref(),
            Some("https://example.com/registry.json")
        );
        assert!(db.save_settings("{}", Some(""), None).is_ok());
        assert!(db.setting_get("plugin_registry_url").is_none());
    }
}
