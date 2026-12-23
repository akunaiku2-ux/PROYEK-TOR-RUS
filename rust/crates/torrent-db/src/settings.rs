//! Repository for `app_settings`. Values are stored as JSON text. Validation of keys and
//! value types lives in `torrent-core`, which knows the meaning of each key.

use rusqlite::{OptionalExtension, params};

use crate::{Db, Result};

/// Stored JSON text for one key, or `None` when the key is not seeded.
pub fn get_setting_json(db: &Db, key: &str) -> Result<Option<String>> {
    db.with_conn(|conn| {
        Ok(conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = ?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()?)
    })
}

/// Every key with its stored JSON text, sorted by key.
pub fn list_settings_json(db: &Db) -> Result<Vec<(String, String)>> {
    db.with_conn(|conn| {
        let mut stmt =
            conn.prepare("SELECT key, value_json FROM app_settings ORDER BY key")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

/// Writes several keys in one transaction. Either all land or none do.
pub fn set_settings_json(db: &Db, entries: &[(String, String)], now_ms: i64) -> Result<()> {
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        for (key, value_json) in entries {
            tx.execute(
                "INSERT INTO app_settings (key, value_json, updated_at_ms) VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json,
                    updated_at_ms = excluded.updated_at_ms",
                params![key, value_json, now_ms],
            )?;
        }
        tx.commit()?;
        Ok(())
    })
}
