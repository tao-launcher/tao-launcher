mod app_cache;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, params};
#[cfg(test)]
use tao_core::now_secs;

pub const SETTING_APP_JSON: &str = "app_settings_json";
pub const SETTING_REGISTRY_URL: &str = "plugin_registry_url";
pub const MAX_CLIPBOARD_ITEMS: usize = 500;
pub const MAX_PLUGIN_STORAGE_QUOTA_BYTES: usize = 5 * 1024 * 1024;
const SECS_PER_DAY: i64 = 24 * 60 * 60;

#[derive(Debug, Clone)]
pub struct ClipItem {
    pub id: i64,
    pub text: String,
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
               SELECT id FROM clipboard_items ORDER BY id DESC LIMIT ?1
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

        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub fn load_app_usage(&self) -> HashMap<String, (u32, i64)> {
        let Ok(connection) = self.connection.lock() else {
            return HashMap::new();
        };
        let Ok(mut statement) =
            connection.prepare("SELECT entry_id, uses, last_used_at FROM app_usage")
        else {
            return HashMap::new();
        };
        let Ok(rows) = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                (row.get::<_, i64>(1)?.max(0) as u32, row.get::<_, i64>(2)?),
            ))
        }) else {
            return HashMap::new();
        };

        rows.flatten().collect()
    }

    pub fn record_app_usage(&self, entry_id: &str, uses: u32, last_used_at: i64) {
        let Ok(connection) = self.connection.lock() else {
            return;
        };
        let _ = connection.execute(
            "INSERT INTO app_usage(entry_id, uses, last_used_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(entry_id) DO UPDATE SET
               uses = excluded.uses,
               last_used_at = excluded.last_used_at",
            params![entry_id, i64::from(uses), last_used_at],
        );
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
            let mut statement =
                tx.prepare("SELECT id, text, created_at FROM clipboard_items ORDER BY id DESC")?;
            statement
                .query_map([], |row| {
                    Ok(ClipItem {
                        id: row.get(0)?,
                        text: row.get(1)?,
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
        let incoming = incoming.filter(|text| {
            !items
                .first()
                .is_some_and(|item| limits.keeps(item) && item.text == *text)
        });
        if incoming.is_none()
            && items.len() <= limits.max_items
            && !items.iter().any(|item| !limits.keeps(item))
        {
            return Ok(());
        }
        let added = self.transaction(|tx| {
            let added = if let Some(text) = incoming {
                tx.execute(
                    "INSERT INTO clipboard_items(text, created_at) VALUES (?1, ?2)",
                    params![text, now],
                )?;
                Some(ClipItem {
                    id: tx.last_insert_rowid(),
                    text,
                    created_at: now,
                })
            } else {
                None
            };
            limits.prune(tx)?;
            Ok(added)
        })?;

        if let Some(item) = added {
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
                assert_eq!(items.last().unwrap().text, "boundary");
            }
        }
        assert!(items.is_empty());
    }

    #[test]
    fn persists_usage_clipboard_dedup_and_plugin_storage() {
        let db_path = std::env::temp_dir().join(format!(
            "tao-db-test-{}-{}.sqlite3",
            std::process::id(),
            now_secs()
        ));
        let db = StorageDb::open(&db_path).expect("db should open");

        db.record_app_usage("com.apple.Safari", 3, 1_700_000_000);
        assert_eq!(
            db.load_app_usage().get("com.apple.Safari"),
            Some(&(3, 1_700_000_000))
        );

        let limits = ClipLimits::at(100, 30, 500);
        let mut clips = db.load_clipboard(limits).unwrap();
        for text in ["hello", "hello", "world"] {
            db.update_clipboard(&mut clips, Some(text.into()), 100, limits)
                .unwrap();
        }
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].text, "world");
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
        assert!(db.load_app_usage().is_empty());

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

        drop(db);
        let _ = std::fs::remove_file(db_path);
    }
}
