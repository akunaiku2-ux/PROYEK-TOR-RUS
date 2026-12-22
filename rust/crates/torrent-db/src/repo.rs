//! Repositories over the ledger. Every query uses bound parameters; no SQL is built from input.

use rusqlite::{OptionalExtension, Row, params};

use crate::{Db, DbError, Result};

/// Values accepted by the `torrents.state` CHECK constraint.
pub const TORRENT_STATES: &[&str] = &[
    "initializing",
    "fetching_metadata",
    "checking",
    "downloading",
    "streaming",
    "seeding",
    "paused",
    "completed",
    "error",
];

/// Input for a new torrent row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTorrent {
    pub id: String,
    pub info_hash_hex: String,
    pub name: String,
    /// `magnet` or `torrent_file` (CHECK constraint).
    pub source_kind: String,
    pub save_dir: String,
    /// `download` or `stream_only` (CHECK constraint).
    pub run_mode: String,
    pub state: String,
    pub total_bytes: i64,
    pub selected_bytes: i64,
    pub piece_count: i64,
    pub piece_length_bytes: i64,
    pub added_at_ms: i64,
}

/// A torrent row as read back from the ledger.
#[derive(Debug, Clone, PartialEq)]
pub struct TorrentRow {
    pub id: String,
    pub info_hash_hex: String,
    pub name: String,
    pub state: String,
    pub run_mode: String,
    pub mse_mode: String,
    pub verified_bytes: i64,
    pub selected_bytes: i64,
    pub total_bytes: i64,
    pub uploaded_bytes: i64,
    pub piece_count: i64,
    pub piece_length_bytes: i64,
    pub needs_recheck: bool,
    pub share_ratio_limit: Option<f64>,
    pub seed_time_limit_secs: Option<i64>,
    pub seeding_elapsed_secs: i64,
}

const TORRENT_COLUMNS: &str = "id, info_hash_hex, name, state, run_mode, mse_mode, verified_bytes,
    selected_bytes, total_bytes, uploaded_bytes, piece_count, piece_length_bytes, needs_recheck,
    share_ratio_limit, seed_time_limit_secs, seeding_elapsed_secs";

fn row_to_torrent(r: &Row<'_>) -> rusqlite::Result<TorrentRow> {
    Ok(TorrentRow {
        id: r.get(0)?,
        info_hash_hex: r.get(1)?,
        name: r.get(2)?,
        state: r.get(3)?,
        run_mode: r.get(4)?,
        mse_mode: r.get(5)?,
        verified_bytes: r.get(6)?,
        selected_bytes: r.get(7)?,
        total_bytes: r.get(8)?,
        uploaded_bytes: r.get(9)?,
        piece_count: r.get(10)?,
        piece_length_bytes: r.get(11)?,
        needs_recheck: r.get::<_, i64>(12)? != 0,
        share_ratio_limit: r.get(13)?,
        seed_time_limit_secs: r.get(14)?,
        seeding_elapsed_secs: r.get(15)?,
    })
}

/// Insert a torrent. Duplicate info hashes are rejected by the UNIQUE constraint.
pub fn insert_torrent(db: &Db, t: &NewTorrent) -> Result<()> {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO torrents (id, info_hash_hex, name, source_kind, save_dir, run_mode, state,
                total_bytes, selected_bytes, piece_count, piece_length_bytes, added_at_ms,
                last_active_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
            params![
                t.id,
                t.info_hash_hex,
                t.name,
                t.source_kind,
                t.save_dir,
                t.run_mode,
                t.state,
                t.total_bytes,
                t.selected_bytes,
                t.piece_count,
                t.piece_length_bytes,
                t.added_at_ms,
            ],
        )?;
        Ok(())
    })
}

/// Look up a torrent by its lowercase info hash.
pub fn get_torrent_by_hash(db: &Db, info_hash_hex: &str) -> Result<Option<TorrentRow>> {
    db.with_conn(|conn| {
        let sql = format!("SELECT {TORRENT_COLUMNS} FROM torrents WHERE info_hash_hex = ?1");
        Ok(conn
            .query_row(&sql, params![info_hash_hex], row_to_torrent)
            .optional()?)
    })
}

/// All torrents, most recently active first.
pub fn list_torrents(db: &Db) -> Result<Vec<TorrentRow>> {
    db.with_conn(|conn| {
        let sql = format!(
            "SELECT {TORRENT_COLUMNS} FROM torrents ORDER BY last_active_at_ms DESC, id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], row_to_torrent)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

/// Set the state (validated against [`TORRENT_STATES`] before the CHECK constraint).
pub fn set_state(db: &Db, id: &str, state: &str, now_ms: i64) -> Result<()> {
    if !TORRENT_STATES.contains(&state) {
        return Err(DbError::InvalidValue(format!("state {state}")));
    }
    update_one(
        db,
        "UPDATE torrents SET state = ?2, last_active_at_ms = ?3 WHERE id = ?1",
        params![id, state, now_ms],
    )
}

/// Store verified byte totals. Callers must derive these from verified pieces only (CORE-HC-13).
pub fn set_verified_bytes(
    db: &Db,
    id: &str,
    verified_bytes: i64,
    uploaded_bytes: i64,
) -> Result<()> {
    update_one(
        db,
        "UPDATE torrents SET verified_bytes = ?2, uploaded_bytes = ?3 WHERE id = ?1",
        params![id, verified_bytes, uploaded_bytes],
    )
}

/// Store only the verified byte total. Used by checkpoints, which do not track upload totals.
pub fn set_verified_progress(db: &Db, id: &str, verified_bytes: i64) -> Result<()> {
    update_one(
        db,
        "UPDATE torrents SET verified_bytes = ?2 WHERE id = ?1",
        params![id, verified_bytes],
    )
}

/// Set or clear the `needs_recheck` flag (ledger guard, bug #735).
pub fn set_needs_recheck(db: &Db, id: &str, needs: bool) -> Result<()> {
    update_one(
        db,
        "UPDATE torrents SET needs_recheck = ?2 WHERE id = ?1",
        params![id, i64::from(needs)],
    )
}

/// Set the share limits. `None` means unlimited.
pub fn set_share_limits(
    db: &Db,
    id: &str,
    ratio: Option<f64>,
    seed_time_secs: Option<i64>,
) -> Result<()> {
    update_one(
        db,
        "UPDATE torrents SET share_ratio_limit = ?2, seed_time_limit_secs = ?3 WHERE id = ?1",
        params![id, ratio, seed_time_secs],
    )
}

/// Set the MSE/PE mode (`disabled`, `enabled`, `forced`).
pub fn set_mse_mode(db: &Db, id: &str, mode: &str) -> Result<()> {
    update_one(
        db,
        "UPDATE torrents SET mse_mode = ?2 WHERE id = ?1",
        params![id, mode],
    )
}

/// Delete a torrent. Journal, files, trackers and cache rows go with it (ON DELETE CASCADE).
pub fn delete_torrent(db: &Db, id: &str) -> Result<()> {
    update_one(db, "DELETE FROM torrents WHERE id = ?1", params![id])
}

/// Run a statement that must match exactly one row; zero matches is [`DbError::NotFound`].
fn update_one(db: &Db, sql: &str, p: impl rusqlite::Params) -> Result<()> {
    db.with_conn(|conn| {
        let n = conn.execute(sql, p)?;
        if n == 0 {
            return Err(DbError::NotFound);
        }
        Ok(())
    })
}

/// A piece journal checkpoint (ledger for bugs #735 and #773).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalRow {
    pub piece_count: i64,
    pub piece_length_bytes: i64,
    /// One bit per piece, MSB first, `ceil(piece_count / 8)` bytes.
    pub verified_bitmask: Vec<u8>,
    pub last_completed_idx: Option<i64>,
    pub in_flight_hint: Option<Vec<u8>>,
    pub dirty_since_flush: bool,
    pub last_flushed_at_ms: i64,
}

/// Write a checkpoint. `dirty_since_flush` is cleared because the write is the flush.
pub fn upsert_journal(db: &Db, torrent_id: &str, row: &JournalRow) -> Result<()> {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO piece_journal (torrent_id, piece_count, piece_length_bytes, verified_bitmask,
                last_completed_idx, in_flight_hint_blob, dirty_since_flush, last_flushed_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(torrent_id) DO UPDATE SET
                piece_count = excluded.piece_count,
                piece_length_bytes = excluded.piece_length_bytes,
                verified_bitmask = excluded.verified_bitmask,
                last_completed_idx = excluded.last_completed_idx,
                in_flight_hint_blob = excluded.in_flight_hint_blob,
                dirty_since_flush = excluded.dirty_since_flush,
                last_flushed_at_ms = excluded.last_flushed_at_ms",
            params![
                torrent_id,
                row.piece_count,
                row.piece_length_bytes,
                row.verified_bitmask,
                row.last_completed_idx,
                row.in_flight_hint,
                i64::from(row.dirty_since_flush),
                row.last_flushed_at_ms,
            ],
        )?;
        Ok(())
    })
}

/// Read a checkpoint, if one exists.
pub fn get_journal(db: &Db, torrent_id: &str) -> Result<Option<JournalRow>> {
    db.with_conn(|conn| {
        Ok(conn
            .query_row(
                "SELECT piece_count, piece_length_bytes, verified_bitmask, last_completed_idx,
                    in_flight_hint_blob, dirty_since_flush, last_flushed_at_ms
                 FROM piece_journal WHERE torrent_id = ?1",
                params![torrent_id],
                |r| {
                    Ok(JournalRow {
                        piece_count: r.get(0)?,
                        piece_length_bytes: r.get(1)?,
                        verified_bitmask: r.get(2)?,
                        last_completed_idx: r.get(3)?,
                        in_flight_hint: r.get(4)?,
                        dirty_since_flush: r.get::<_, i64>(5)? != 0,
                        last_flushed_at_ms: r.get(6)?,
                    })
                },
            )
            .optional()?)
    })
}

/// Input for one tracker of a torrent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackerInput {
    pub url: String,
    pub tier: i64,
    pub is_custom: bool,
}

/// Replace all trackers of a torrent in one transaction.
pub fn replace_trackers(db: &Db, torrent_id: &str, trackers: &[TrackerInput]) -> Result<()> {
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM torrent_trackers WHERE torrent_id = ?1",
            params![torrent_id],
        )?;
        for t in trackers {
            tx.execute(
                "INSERT INTO torrent_trackers (torrent_id, url, tier, is_custom, is_enabled)
                 VALUES (?1, ?2, ?3, ?4, 1)",
                params![torrent_id, t.url, t.tier, i64::from(t.is_custom)],
            )?;
        }
        tx.commit()?;
        Ok(())
    })
}

/// The trackers of a torrent, ordered by tier then URL.
pub fn list_trackers(db: &Db, torrent_id: &str) -> Result<Vec<TrackerInput>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT url, tier, is_custom FROM torrent_trackers
             WHERE torrent_id = ?1 ORDER BY tier ASC, url ASC",
        )?;
        let rows = stmt.query_map(params![torrent_id], |r| {
            Ok(TrackerInput {
                url: r.get(0)?,
                tier: r.get(1)?,
                is_custom: r.get::<_, i64>(2)? != 0,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

/// A setting as its JSON text, e.g. `"true"` or `"\"download\""`.
pub fn get_setting_json(db: &Db, key: &str) -> Result<Option<String>> {
    db.with_conn(|conn| {
        Ok(conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    })
}

/// Store a setting as JSON text. The caller validates the type (BAB 6, `repo/settings.rs`).
pub fn set_setting_json(db: &Db, key: &str, value_json: &str, now_ms: i64) -> Result<()> {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO app_settings (key, value_json, updated_at_ms) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json,
                updated_at_ms = excluded.updated_at_ms",
            params![key, value_json, now_ms],
        )?;
        Ok(())
    })
}

/// One streamed file of the stream-only cache (BAB 10.4, `stream_cache_entries`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamEntryRow {
    pub id: String,
    /// The ledger id of the torrent (`torrents.id`), not the info hash.
    pub torrent_id: String,
    pub file_index: i64,
    pub local_path: String,
    /// Verified bytes on disk. Never a file size (CORE-HC-13).
    pub allocated_bytes: i64,
    pub keep_pinned: bool,
    pub active_handles: i64,
    pub last_accessed_at_ms: i64,
    pub created_at_ms: i64,
}

/// Insert or update one stream cache entry. `created_at_ms` is kept from the first insert.
pub fn upsert_stream_entry(db: &Db, row: &StreamEntryRow) -> Result<()> {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO stream_cache_entries (
                 id, torrent_id, file_index, local_path, allocated_bytes,
                 keep_pinned, active_handles, last_accessed_at_ms, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                 local_path = excluded.local_path,
                 allocated_bytes = excluded.allocated_bytes,
                 keep_pinned = excluded.keep_pinned,
                 active_handles = excluded.active_handles,
                 last_accessed_at_ms = excluded.last_accessed_at_ms",
            params![
                row.id,
                row.torrent_id,
                row.file_index,
                row.local_path,
                row.allocated_bytes,
                i64::from(row.keep_pinned),
                row.active_handles,
                row.last_accessed_at_ms,
                row.created_at_ms,
            ],
        )?;
        Ok(())
    })
}

/// Every stream cache entry, sorted by id.
pub fn list_stream_entries(db: &Db) -> Result<Vec<StreamEntryRow>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, torrent_id, file_index, local_path, allocated_bytes, keep_pinned,
                    active_handles, last_accessed_at_ms, created_at_ms
             FROM stream_cache_entries ORDER BY id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(StreamEntryRow {
                id: r.get(0)?,
                torrent_id: r.get(1)?,
                file_index: r.get(2)?,
                local_path: r.get(3)?,
                allocated_bytes: r.get(4)?,
                keep_pinned: r.get::<_, i64>(5)? != 0,
                active_handles: r.get(6)?,
                last_accessed_at_ms: r.get(7)?,
                created_at_ms: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    })
}

/// Delete one stream cache entry. Deleting a missing entry is not an error.
pub fn delete_stream_entry(db: &Db, id: &str) -> Result<()> {
    db.with_conn(|conn| {
        conn.execute(
            "DELETE FROM stream_cache_entries WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    })
}

/// Change a torrent's run mode (`download` or `stream_only`, BAB 10.4 `keep_streamed_file`).
pub fn set_run_mode(db: &Db, id: &str, mode: &str) -> Result<()> {
    if mode != "download" && mode != "stream_only" {
        return Err(DbError::InvalidValue(format!("run_mode {mode}")));
    }
    update_one(
        db,
        "UPDATE torrents SET run_mode = ?2 WHERE id = ?1",
        params![id, mode],
    )
}

/// Health of one web seed of one torrent (`torrent_webseeds`, BAB 8.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSeedStatusRow {
    pub torrent_id: String,
    pub url: String,
    pub fail_count: i64,
    pub cooldown_until_ms: Option<i64>,
    pub last_error: Option<String>,
    pub bytes_fetched: i64,
}

/// Record the outcome of the latest attempt on one web seed. `fail_count` and the cooldown are
/// the in-memory values after the attempt. `bytes_fetched` is added to the running total.
pub fn record_webseed_attempt(db: &Db, row: &WebSeedStatusRow) -> Result<()> {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO torrent_webseeds (
                 torrent_id, url, is_enabled, fail_count, cooldown_until_ms, bytes_fetched, last_error)
             VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6)
             ON CONFLICT(torrent_id, url) DO UPDATE SET
                 fail_count = excluded.fail_count,
                 cooldown_until_ms = excluded.cooldown_until_ms,
                 last_error = excluded.last_error,
                 bytes_fetched = torrent_webseeds.bytes_fetched + excluded.bytes_fetched",
            params![
                row.torrent_id,
                row.url,
                row.fail_count,
                row.cooldown_until_ms,
                row.bytes_fetched,
                row.last_error,
            ],
        )?;
        Ok(())
    })
}

/// The stored health of one web seed, if any attempt was recorded.
pub fn get_webseed_status(
    db: &Db,
    torrent_id: &str,
    url: &str,
) -> Result<Option<WebSeedStatusRow>> {
    db.with_conn(|conn| {
        Ok(conn
            .query_row(
                "SELECT torrent_id, url, fail_count, cooldown_until_ms, last_error, bytes_fetched
                 FROM torrent_webseeds WHERE torrent_id = ?1 AND url = ?2",
                params![torrent_id, url],
                |r| {
                    Ok(WebSeedStatusRow {
                        torrent_id: r.get(0)?,
                        url: r.get(1)?,
                        fail_count: r.get(2)?,
                        cooldown_until_ms: r.get(3)?,
                        last_error: r.get(4)?,
                        bytes_fetched: r.get(5)?,
                    })
                },
            )
            .optional()?)
    })
}
