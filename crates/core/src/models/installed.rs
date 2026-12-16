//! Persistence for installed models backed by the SQLite `installed_model` table.

use std::path::PathBuf;
use std::sync::Arc;

use rusqlite::{OptionalExtension, Row};

use crate::db::Db;

use super::error::ModelError;

/// Row in the SQLite `installed_model` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledModel {
    /// Stable model identifier (catalog ID or `local-<sha256-prefix>` for imported GGUFs).
    pub model_id: String,
    /// Filesystem path to the GGUF file.
    pub file_path: PathBuf,
    /// Lowercase hex SHA-256 digest of the GGUF file.
    pub sha256: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Unix timestamp (seconds) when the model was installed or imported.
    pub installed_at: i64,
    /// Whether this model is currently selected as active.
    pub is_active: bool,
}

/// SQLite-backed store operating on the `installed_model` table.
#[derive(Debug, Clone)]
pub struct SqliteInstalledModelStore {
    db: Arc<Db>,
}

impl SqliteInstalledModelStore {
    /// Creates a new [`SqliteInstalledModelStore`] sharing `db`.
    pub fn new(db: Arc<Db>) -> Self {
        Self { db }
    }

    /// Inserts or updates an installed model row.
    ///
    /// When `model.is_active` is `true`, clears `is_active` on all other rows atomically.
    pub fn upsert(&self, model: &InstalledModel) -> Result<(), ModelError> {
        let size_bytes = i64::try_from(model.size_bytes).unwrap_or(i64::MAX);
        let file_path = model.file_path.to_string_lossy();
        let is_active = i64::from(model.is_active);

        self.db.with_conn(|conn| {
            let tx = conn.transaction()?;
            if model.is_active {
                tx.execute("UPDATE installed_model SET is_active = 0;", [])?;
            }
            tx.execute(
                "
                INSERT INTO installed_model (
                    model_id, file_path, sha256, size_bytes, installed_at, is_active
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                ON CONFLICT(model_id) DO UPDATE SET
                    file_path = excluded.file_path,
                    sha256 = excluded.sha256,
                    size_bytes = excluded.size_bytes,
                    installed_at = excluded.installed_at,
                    is_active = excluded.is_active;
                ",
                rusqlite::params![
                    model.model_id,
                    file_path.as_ref(),
                    model.sha256,
                    size_bytes,
                    model.installed_at,
                    is_active,
                ],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    /// Lists all installed models, active model first, then newest first.
    pub fn list(&self) -> Result<Vec<InstalledModel>, ModelError> {
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "
                SELECT model_id, file_path, sha256, size_bytes, installed_at, is_active
                FROM installed_model
                ORDER BY is_active DESC, installed_at DESC, model_id ASC;
                ",
            )?;
            let rows = stmt.query_map([], map_row)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    /// Fetches a single installed model by `model_id`, if present.
    pub fn get(&self, model_id: &str) -> Result<Option<InstalledModel>, ModelError> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "
                SELECT model_id, file_path, sha256, size_bytes, installed_at, is_active
                FROM installed_model
                WHERE model_id = ?1;
                ",
                [model_id],
                map_row,
            )
            .optional()
            .map_err(ModelError::from)
        })
    }

    /// Marks `model_id` as the sole active model.
    ///
    /// Returns [`ModelError::NotFound`] if `model_id` is not installed, leaving the
    /// previously active model unchanged.
    pub fn set_active(&self, model_id: &str) -> Result<(), ModelError> {
        self.db.with_conn(|conn| {
            let tx = conn.transaction()?;
            tx.execute("UPDATE installed_model SET is_active = 0;", [])?;
            let changed = tx.execute(
                "UPDATE installed_model SET is_active = 1 WHERE model_id = ?1;",
                [model_id],
            )?;
            if changed == 0 {
                return Err(ModelError::NotFound(model_id.to_string()));
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// Clears `is_active` on all installed models.
    pub fn clear_active(&self) -> Result<(), ModelError> {
        self.db.with_conn(|conn| {
            conn.execute("UPDATE installed_model SET is_active = 0;", [])?;
            Ok(())
        })
    }

    /// Returns the currently active installed model, if any.
    pub fn get_active(&self) -> Result<Option<InstalledModel>, ModelError> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "
                SELECT model_id, file_path, sha256, size_bytes, installed_at, is_active
                FROM installed_model
                WHERE is_active = 1
                LIMIT 1;
                ",
                [],
                map_row,
            )
            .optional()
            .map_err(ModelError::from)
        })
    }

    /// Deletes an installed model row by `model_id`, returning `true` if a row was removed.
    pub fn delete(&self, model_id: &str) -> Result<bool, ModelError> {
        self.db.with_conn(|conn| {
            let changed = conn.execute(
                "DELETE FROM installed_model WHERE model_id = ?1;",
                [model_id],
            )?;
            Ok(changed > 0)
        })
    }
}

fn map_row(row: &Row<'_>) -> Result<InstalledModel, rusqlite::Error> {
    let file_path_str: String = row.get(1)?;
    let size_i64: i64 = row.get(3)?;
    let is_active_i64: i64 = row.get(5)?;
    Ok(InstalledModel {
        model_id: row.get(0)?,
        file_path: PathBuf::from(file_path_str),
        sha256: row.get(2)?,
        size_bytes: u64::try_from(size_i64).unwrap_or(0),
        installed_at: row.get(4)?,
        is_active: is_active_i64 != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_model(id: &str, active: bool) -> InstalledModel {
        InstalledModel {
            model_id: id.to_string(),
            file_path: PathBuf::from(format!("models/{id}.gguf")),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
            size_bytes: 1024,
            installed_at: 1_700_000_000,
            is_active: active,
        }
    }

    #[test]
    fn installed_model_crud_and_active_switching() {
        let db = Arc::new(Db::open_in_memory().expect("open in-memory db"));
        let store = SqliteInstalledModelStore::new(db);

        assert_eq!(store.get_active().expect("get_active empty"), None);
        assert!(store.list().expect("list empty").is_empty());

        let m1 = sample_model("m1", true);
        let m2 = sample_model("m2", false);
        store.upsert(&m1).expect("upsert m1");
        store.upsert(&m2).expect("upsert m2");

        assert_eq!(store.get("m1").expect("get m1"), Some(m1.clone()));
        assert_eq!(store.get_active().expect("active m1"), Some(m1));
        assert_eq!(store.list().expect("list 2").len(), 2);

        store.set_active("m2").expect("activate m2");
        let active = store.get_active().expect("active m2").expect("some");
        assert_eq!(active.model_id, "m2");
        assert!(!store.get("m1").expect("get m1").expect("some").is_active);

        let err = store
            .set_active("missing")
            .expect_err("missing model should error");
        assert!(matches!(err, ModelError::NotFound(_)));
        assert_eq!(
            store
                .get_active()
                .expect("active preserved")
                .expect("some")
                .model_id,
            "m2"
        );

        assert!(store.delete("m1").expect("delete m1"));
        assert!(!store.delete("m1").expect("delete m1 again"));
        assert_eq!(store.list().expect("list 1").len(), 1);
    }
}
