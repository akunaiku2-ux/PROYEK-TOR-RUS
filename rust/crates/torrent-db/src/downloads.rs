//! Repositories for direct HTTP downloads (`http_downloads`, `http_segments`, BAB 9).
//!
//! Custom headers are stored as JSON in `custom_headers_json`. Never log that column: it can
//! hold credentials. The facade keeps the secret parts in memory, not here.

use rusqlite::{OptionalExtension, Row, params};

use crate::{Db, Result};

/// One direct download. `state` is one of the schema's values (`queued` .. `cancelled`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRow {
    pub id: String,
    pub url: String,
    pub final_url: Option<String>,
    pub file_name: String,
    pub save_dir: String,
    pub temp_part_path: String,
    pub total_bytes: Option<i64>,
    pub downloaded_bytes: i64,
    pub accept_ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub expected_sha256: Option<String>,
    pub connections: i64,
    pub custom_headers_json: Option<String>,
    pub state: String,
    pub error_message: Option<String>,
    pub added_at_ms: i64,
    pub completed_at_ms: Option<i64>,
    pub updated_at_ms: i64,
}

/// One segment of a download, as stored. Range ends are inclusive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentRow {
    pub download_id: String,
    pub segment_index: i64,
    pub range_start: i64,
    pub range_end: i64,
    pub current_offset: i64,
    /// `pending`, `running`, `done` or `error`.
    pub state: String,
}

const DOWNLOAD_COLUMNS: &str = "id, url, final_url, file_name, save_dir, temp_part_path, \
    total_bytes, downloaded_bytes, accept_ranges, etag, last_modified, expected_sha256, \
    connections, custom_headers_json, state, error_message, added_at_ms, completed_at_ms, \
    updated_at_ms";

fn download_from_row(r: &Row<'_>) -> rusqlite::Result<DownloadRow> {
    let accept: i64 = r.get("accept_ranges")?;
    Ok(DownloadRow {
        id: r.get("id")?,
        url: r.get("url")?,
        final_url: r.get("final_url")?,
        file_name: r.get("file_name")?,
        save_dir: r.get("save_dir")?,
        temp_part_path: r.get("temp_part_path")?,
        total_bytes: r.get("total_bytes")?,
        downloaded_bytes: r.get("downloaded_bytes")?,
        accept_ranges: accept != 0,
        etag: r.get("etag")?,
        last_modified: r.get("last_modified")?,
        expected_sha256: r.get("expected_sha256")?,
        connections: r.get("connections")?,
        custom_headers_json: r.get("custom_headers_json")?,
        state: r.get("state")?,
        error_message: r.get("error_message")?,
        added_at_ms: r.get("added_at_ms")?,
        completed_at_ms: r.get("completed_at_ms")?,
        updated_at_ms: r.get("updated_at_ms")?,
    })
}

/// Inserts a new download. Fails if the id exists.
pub fn insert_download(db: &Db, row: &DownloadRow) -> Result<()> {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO http_downloads (id, url, final_url, file_name, save_dir, temp_part_path,
                total_bytes, downloaded_bytes, accept_ranges, etag, last_modified,
                expected_sha256, connections, custom_headers_json, state, error_message,
                added_at_ms, completed_at_ms, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                ?17, ?18, ?19)",
            params![
                row.id,
                row.url,
                row.final_url,
                row.file_name,
                row.save_dir,
                row.temp_part_path,
                row.total_bytes,
                row.downloaded_bytes,
                i64::from(row.accept_ranges),
                row.etag,
                row.last_modified,
                row.expected_sha256,
                row.connections,
                row.custom_headers_json,
                row.state,
                row.error_message,
                row.added_at_ms,
                row.completed_at_ms,
                row.updated_at_ms,
            ],
        )?;
        Ok(())
    })
}

pub fn get_download(db: &Db, id: &str) -> Result<Option<DownloadRow>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(&format!(
            "SELECT {DOWNLOAD_COLUMNS} FROM http_downloads WHERE id = ?1"
        ))?;
        Ok(stmt.query_row(params![id], download_from_row).optional()?)
    })
}

/// Every download, oldest first.
pub fn list_downloads(db: &Db) -> Result<Vec<DownloadRow>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(&format!(
            "SELECT {DOWNLOAD_COLUMNS} FROM http_downloads ORDER BY added_at_ms ASC, id ASC"
        ))?;
        let rows = stmt.query_map([], download_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

/// Sets the state, the error text and the progress in one write. `completed_at_ms` is set only
/// for `completed`. Returns whether a row matched.
pub fn set_state(
    db: &Db,
    id: &str,
    state: &str,
    error_message: Option<&str>,
    downloaded_bytes: i64,
    now_ms: i64,
) -> Result<bool> {
    db.with_conn(|conn| {
        let completed = (state == "completed").then_some(now_ms);
        let n = conn.execute(
            "UPDATE http_downloads SET state = ?2, error_message = ?3, downloaded_bytes = ?4,
                completed_at_ms = ?5, updated_at_ms = ?6
             WHERE id = ?1",
            params![
                id,
                state,
                error_message,
                downloaded_bytes,
                completed,
                now_ms
            ],
        )?;
        Ok(n > 0)
    })
}

/// What a probe learned about the URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeFields<'a> {
    pub total_bytes: Option<i64>,
    pub accept_ranges: bool,
    pub etag: Option<&'a str>,
    pub last_modified: Option<&'a str>,
    pub file_name: &'a str,
}

/// Sets the file name once it is final (the name can change to avoid an existing file).
pub fn set_file_name(db: &Db, id: &str, file_name: &str, now_ms: i64) -> Result<bool> {
    db.with_conn(|conn| {
        let n = conn.execute(
            "UPDATE http_downloads SET file_name = ?2, updated_at_ms = ?3 WHERE id = ?1",
            params![id, file_name, now_ms],
        )?;
        Ok(n > 0)
    })
}

/// Sets the path of the partial file, which is known after the probe.
pub fn set_part_path(db: &Db, id: &str, temp_part_path: &str, now_ms: i64) -> Result<bool> {
    db.with_conn(|conn| {
        let n = conn.execute(
            "UPDATE http_downloads SET temp_part_path = ?2, updated_at_ms = ?3 WHERE id = ?1",
            params![id, temp_part_path, now_ms],
        )?;
        Ok(n > 0)
    })
}

/// Stores what the probe learned. Used before a download starts and on resume.
pub fn set_probe(db: &Db, id: &str, probe: &ProbeFields<'_>, now_ms: i64) -> Result<bool> {
    db.with_conn(|conn| {
        let n = conn.execute(
            "UPDATE http_downloads SET total_bytes = ?2, accept_ranges = ?3, etag = ?4,
                last_modified = ?5, file_name = ?6, updated_at_ms = ?7
             WHERE id = ?1",
            params![
                id,
                probe.total_bytes,
                i64::from(probe.accept_ranges),
                probe.etag,
                probe.last_modified,
                probe.file_name,
                now_ms
            ],
        )?;
        Ok(n > 0)
    })
}

/// Replaces every segment of a download in one transaction.
pub fn replace_segments(db: &Db, id: &str, segments: &[SegmentRow]) -> Result<()> {
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM http_segments WHERE download_id = ?1",
            params![id],
        )?;
        for s in segments {
            tx.execute(
                "INSERT INTO http_segments (download_id, segment_index, range_start, range_end,
                    current_offset, state)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    s.segment_index,
                    s.range_start,
                    s.range_end,
                    s.current_offset,
                    s.state
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    })
}

/// Segments of one download, in index order.
pub fn list_segments(db: &Db, id: &str) -> Result<Vec<SegmentRow>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT download_id, segment_index, range_start, range_end, current_offset, state
             FROM http_segments WHERE download_id = ?1 ORDER BY segment_index ASC",
        )?;
        let rows = stmt.query_map(params![id], |r| {
            Ok(SegmentRow {
                download_id: r.get(0)?,
                segment_index: r.get(1)?,
                range_start: r.get(2)?,
                range_end: r.get(3)?,
                current_offset: r.get(4)?,
                state: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

/// Removes a download and its segments. Returns whether a row was removed.
pub fn delete_download(db: &Db, id: &str) -> Result<bool> {
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM http_segments WHERE download_id = ?1",
            params![id],
        )?;
        let n = tx.execute("DELETE FROM http_downloads WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(n > 0)
    })
}
