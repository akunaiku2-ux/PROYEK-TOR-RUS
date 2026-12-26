//! Repositories for proxies (`proxies`) and playback history (`playback_history`).
//!
//! Proxy passwords are never stored here. The schema column `password_sealed` stays empty; the
//! facade keeps passwords in memory for the session (see `torrent-core`).

use rusqlite::{OptionalExtension, Row, params};

use crate::{Db, DbError, Result};

/// One configured proxy. `kind` is `socks5`, `socks5h` or `http`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyRow {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub host: String,
    pub port: i64,
    pub username: Option<String>,
    pub is_active: bool,
    pub last_latency_ms: Option<i64>,
    pub last_error: Option<String>,
    pub last_checked_ms: Option<i64>,
    pub created_at_ms: i64,
}

fn proxy_from_row(r: &Row<'_>) -> rusqlite::Result<ProxyRow> {
    Ok(ProxyRow {
        id: r.get(0)?,
        label: r.get(1)?,
        kind: r.get(2)?,
        host: r.get(3)?,
        port: r.get(4)?,
        username: r.get(5)?,
        is_active: r.get::<_, i64>(6)? == 1,
        last_latency_ms: r.get(7)?,
        last_error: r.get(8)?,
        last_checked_ms: r.get(9)?,
        created_at_ms: r.get(10)?,
    })
}

const PROXY_COLUMNS: &str = "id, label, kind, host, port, username, is_active, last_latency_ms, \
    last_error, last_checked_ms, created_at_ms";

/// Inserts a proxy, or updates its settings when the id exists. Probe results and the active
/// flag are kept on update.
pub fn upsert_proxy(db: &Db, row: &ProxyRow) -> Result<()> {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO proxies (id, label, kind, host, port, username, is_active, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET label = excluded.label, kind = excluded.kind,
                host = excluded.host, port = excluded.port, username = excluded.username",
            params![
                row.id,
                row.label,
                row.kind,
                row.host,
                row.port,
                row.username,
                i64::from(row.is_active),
                row.created_at_ms,
            ],
        )?;
        Ok(())
    })
}

pub fn get_proxy(db: &Db, id: &str) -> Result<Option<ProxyRow>> {
    db.with_conn(|conn| {
        Ok(conn
            .query_row(
                &format!("SELECT {PROXY_COLUMNS} FROM proxies WHERE id = ?1"),
                params![id],
                proxy_from_row,
            )
            .optional()?)
    })
}

pub fn list_proxies(db: &Db) -> Result<Vec<ProxyRow>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(&format!(
            "SELECT {PROXY_COLUMNS} FROM proxies ORDER BY created_at_ms, id"
        ))?;
        let rows = stmt.query_map([], proxy_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

pub fn delete_proxy(db: &Db, id: &str) -> Result<()> {
    db.with_conn(|conn| {
        let n = conn.execute("DELETE FROM proxies WHERE id = ?1", params![id])?;
        if n == 1 {
            Ok(())
        } else {
            Err(DbError::NotFound)
        }
    })
}

/// Makes `id` the only active proxy, or none when `id` is `None`. An unknown id is `NotFound`
/// and changes nothing.
pub fn set_active_proxy(db: &Db, id: Option<&str>) -> Result<()> {
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        if let Some(id) = id {
            let exists: i64 = tx.query_row(
                "SELECT COUNT(*) FROM proxies WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )?;
            if exists != 1 {
                return Err(DbError::NotFound);
            }
        }
        tx.execute("UPDATE proxies SET is_active = 0 WHERE is_active = 1", [])?;
        if let Some(id) = id {
            tx.execute(
                "UPDATE proxies SET is_active = 1 WHERE id = ?1",
                params![id],
            )?;
        }
        tx.commit()?;
        Ok(())
    })
}

/// Stores the outcome of a probe: latency on success, or the error name on failure.
pub fn record_proxy_probe(
    db: &Db,
    id: &str,
    latency_ms: Option<i64>,
    error: Option<&str>,
    now_ms: i64,
) -> Result<()> {
    db.with_conn(|conn| {
        let n = conn.execute(
            "UPDATE proxies SET last_latency_ms = ?2, last_error = ?3, last_checked_ms = ?4
             WHERE id = ?1",
            params![id, latency_ms, error, now_ms],
        )?;
        if n == 1 {
            Ok(())
        } else {
            Err(DbError::NotFound)
        }
    })
}

/// One playback position (`playback_history`). `media_key` is `<info_hash>:<file_index>` or
/// `http:<id>`.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackRow {
    pub media_key: String,
    pub torrent_id: Option<String>,
    pub file_index: Option<i64>,
    pub title: String,
    pub duration_ms: i64,
    pub position_ms: i64,
    pub completed: bool,
    pub selected_subtitle: Option<String>,
    pub selected_audio: Option<String>,
    pub playback_speed: f64,
    pub updated_at_ms: i64,
}

fn playback_from_row(r: &Row<'_>) -> rusqlite::Result<PlaybackRow> {
    Ok(PlaybackRow {
        media_key: r.get(0)?,
        torrent_id: r.get(1)?,
        file_index: r.get(2)?,
        title: r.get(3)?,
        duration_ms: r.get(4)?,
        position_ms: r.get(5)?,
        completed: r.get::<_, i64>(6)? == 1,
        selected_subtitle: r.get(7)?,
        selected_audio: r.get(8)?,
        playback_speed: r.get(9)?,
        updated_at_ms: r.get(10)?,
    })
}

const PLAYBACK_COLUMNS: &str = "media_key, torrent_id, file_index, title, duration_ms, \
    position_ms, completed, selected_subtitle, selected_audio, playback_speed, updated_at_ms";

pub fn upsert_playback(db: &Db, row: &PlaybackRow) -> Result<()> {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO playback_history (media_key, torrent_id, file_index, title, duration_ms,
                position_ms, completed, selected_subtitle, selected_audio, playback_speed,
                updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(media_key) DO UPDATE SET torrent_id = excluded.torrent_id,
                file_index = excluded.file_index, title = excluded.title,
                duration_ms = excluded.duration_ms, position_ms = excluded.position_ms,
                completed = excluded.completed, selected_subtitle = excluded.selected_subtitle,
                selected_audio = excluded.selected_audio,
                playback_speed = excluded.playback_speed,
                updated_at_ms = excluded.updated_at_ms",
            params![
                row.media_key,
                row.torrent_id,
                row.file_index,
                row.title,
                row.duration_ms,
                row.position_ms,
                i64::from(row.completed),
                row.selected_subtitle,
                row.selected_audio,
                row.playback_speed,
                row.updated_at_ms,
            ],
        )?;
        Ok(())
    })
}

/// Unfinished items, most recently watched first.
pub fn list_continue_watching(db: &Db, limit: i64) -> Result<Vec<PlaybackRow>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(&format!(
            "SELECT {PLAYBACK_COLUMNS} FROM playback_history WHERE completed = 0
             ORDER BY updated_at_ms DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![limit], playback_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

/// Removes one entry, or every entry when `media_key` is `None`. Returns how many were removed.
pub fn clear_playback(db: &Db, media_key: Option<&str>) -> Result<u64> {
    db.with_conn(|conn| {
        let n = match media_key {
            Some(key) => conn.execute(
                "DELETE FROM playback_history WHERE media_key = ?1",
                params![key],
            )?,
            None => conn.execute("DELETE FROM playback_history", [])?,
        };
        Ok(n as u64)
    })
}
