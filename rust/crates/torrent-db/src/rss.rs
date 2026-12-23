//! RSS feed and seen-item repositories (BAB 11; tables `rss_feeds` and `rss_seen_items`).
//!
//! Every query uses bound parameters. The poll interval and the auto mode are validated here as
//! well as by the schema, so a bad value never reaches the ledger.

use std::collections::HashSet;

use rusqlite::{OptionalExtension, Row, params};

use crate::{Db, DbError, Result};

/// Minimum poll interval in seconds (BAB 11, anti-hammer).
pub const MIN_POLL_INTERVAL_SECS: i64 = 300;

/// Values accepted by the `rss_feeds.auto_mode` CHECK constraint.
pub const AUTO_MODES: &[&str] = &["notify_only", "download", "stream_only"];

const FEED_COLUMNS: &str = "id, title, url, is_enabled, poll_interval_secs, include_pattern, \
    exclude_pattern, min_size_bytes, max_size_bytes, target_dir, auto_mode, auto_start, \
    last_etag, last_modified, last_poll_at_ms, last_error, created_at_ms";

/// One feed as stored in `rss_feeds`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RssFeedRow {
    pub id: String,
    pub title: String,
    pub url: String,
    pub is_enabled: bool,
    pub poll_interval_secs: i64,
    pub include_pattern: Option<String>,
    pub exclude_pattern: Option<String>,
    pub min_size_bytes: Option<i64>,
    pub max_size_bytes: Option<i64>,
    pub target_dir: Option<String>,
    pub auto_mode: String,
    pub auto_start: bool,
    pub last_etag: Option<String>,
    pub last_modified: Option<String>,
    pub last_poll_at_ms: Option<i64>,
    pub last_error: Option<String>,
    pub created_at_ms: i64,
}

/// One item seen in a feed (`rss_seen_items`). The key is `(feed_id, item_guid)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenItemRow {
    pub feed_id: String,
    pub item_guid: String,
    pub info_hash_hex: Option<String>,
    pub title: String,
    pub link_or_magnet: String,
    pub size_bytes: Option<i64>,
    pub matched_rule: bool,
    pub published_at_ms: Option<i64>,
    pub seen_at_ms: i64,
}

fn feed_from_row(r: &Row<'_>) -> rusqlite::Result<RssFeedRow> {
    Ok(RssFeedRow {
        id: r.get(0)?,
        title: r.get(1)?,
        url: r.get(2)?,
        is_enabled: r.get::<_, i64>(3)? != 0,
        poll_interval_secs: r.get(4)?,
        include_pattern: r.get(5)?,
        exclude_pattern: r.get(6)?,
        min_size_bytes: r.get(7)?,
        max_size_bytes: r.get(8)?,
        target_dir: r.get(9)?,
        auto_mode: r.get(10)?,
        auto_start: r.get::<_, i64>(11)? != 0,
        last_etag: r.get(12)?,
        last_modified: r.get(13)?,
        last_poll_at_ms: r.get(14)?,
        last_error: r.get(15)?,
        created_at_ms: r.get(16)?,
    })
}

fn validate_feed(feed: &RssFeedRow) -> Result<()> {
    if feed.poll_interval_secs < MIN_POLL_INTERVAL_SECS {
        let msg = format!("poll_interval_secs must be at least {MIN_POLL_INTERVAL_SECS}");
        return Err(DbError::InvalidValue(msg));
    }
    if !AUTO_MODES.contains(&feed.auto_mode.as_str()) {
        return Err(DbError::InvalidValue(
            "auto_mode is not a known mode".to_owned(),
        ));
    }
    Ok(())
}

/// Insert a feed, or update its settings when the id already exists. The poll state
/// (`last_*`) is kept on update and is changed only by [`record_poll`].
pub fn upsert_feed(db: &Db, feed: &RssFeedRow) -> Result<()> {
    validate_feed(feed)?;
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO rss_feeds (id, title, url, is_enabled, poll_interval_secs, \
                include_pattern, exclude_pattern, min_size_bytes, max_size_bytes, target_dir, \
                auto_mode, auto_start, last_etag, last_modified, last_poll_at_ms, last_error, \
                created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                url = excluded.url,
                is_enabled = excluded.is_enabled,
                poll_interval_secs = excluded.poll_interval_secs,
                include_pattern = excluded.include_pattern,
                exclude_pattern = excluded.exclude_pattern,
                min_size_bytes = excluded.min_size_bytes,
                max_size_bytes = excluded.max_size_bytes,
                target_dir = excluded.target_dir,
                auto_mode = excluded.auto_mode,
                auto_start = excluded.auto_start",
            params![
                feed.id,
                feed.title,
                feed.url,
                i64::from(feed.is_enabled),
                feed.poll_interval_secs,
                feed.include_pattern,
                feed.exclude_pattern,
                feed.min_size_bytes,
                feed.max_size_bytes,
                feed.target_dir,
                feed.auto_mode,
                i64::from(feed.auto_start),
                feed.last_etag,
                feed.last_modified,
                feed.last_poll_at_ms,
                feed.last_error,
                feed.created_at_ms,
            ],
        )?;
        Ok(())
    })
}

/// One feed by id.
pub fn get_feed(db: &Db, id: &str) -> Result<Option<RssFeedRow>> {
    db.with_conn(|conn| {
        let sql = format!("SELECT {FEED_COLUMNS} FROM rss_feeds WHERE id = ?1");
        Ok(conn
            .query_row(&sql, params![id], feed_from_row)
            .optional()?)
    })
}

/// All feeds, oldest first.
pub fn list_feeds(db: &Db) -> Result<Vec<RssFeedRow>> {
    db.with_conn(|conn| {
        let sql = format!("SELECT {FEED_COLUMNS} FROM rss_feeds ORDER BY created_at_ms, id");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], feed_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

/// Delete a feed. Its seen items go with it (ON DELETE CASCADE). Zero matches is `NotFound`.
pub fn delete_feed(db: &Db, id: &str) -> Result<()> {
    db.with_conn(|conn| {
        if conn.execute("DELETE FROM rss_feeds WHERE id = ?1", params![id])? == 0 {
            return Err(DbError::NotFound);
        }
        Ok(())
    })
}

/// Record the outcome of one poll. A `None` validator keeps the stored one, because a `304 Not
/// Modified` response carries no new `ETag` or `Last-Modified`.
pub fn record_poll(
    db: &Db,
    id: &str,
    now_ms: i64,
    etag: Option<&str>,
    last_modified: Option<&str>,
    error: Option<&str>,
) -> Result<()> {
    db.with_conn(|conn| {
        let n = conn.execute(
            "UPDATE rss_feeds SET
                last_poll_at_ms = ?2,
                last_etag = COALESCE(?3, last_etag),
                last_modified = COALESCE(?4, last_modified),
                last_error = ?5
             WHERE id = ?1",
            params![id, now_ms, etag, last_modified, error],
        )?;
        if n == 0 {
            return Err(DbError::NotFound);
        }
        Ok(())
    })
}

/// Store an item. Returns `true` when the item was new, `false` when `(feed_id, item_guid)`
/// was already seen (the first record wins).
pub fn insert_seen_item(db: &Db, item: &SeenItemRow) -> Result<bool> {
    db.with_conn(|conn| {
        let n = conn.execute(
            "INSERT OR IGNORE INTO rss_seen_items (feed_id, item_guid, info_hash_hex, title, \
                link_or_magnet, size_bytes, matched_rule, published_at_ms, seen_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                item.feed_id,
                item.item_guid,
                item.info_hash_hex,
                item.title,
                item.link_or_magnet,
                item.size_bytes,
                i64::from(item.matched_rule),
                item.published_at_ms,
                item.seen_at_ms,
            ],
        )?;
        Ok(n == 1)
    })
}

/// Every guid already seen in one feed. Input to the dedupe check in `torrent-rss`.
pub fn seen_guids(db: &Db, feed_id: &str) -> Result<HashSet<String>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare("SELECT item_guid FROM rss_seen_items WHERE feed_id = ?1")?;
        let rows = stmt.query_map(params![feed_id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<HashSet<_>>>()?)
    })
}

/// Info hashes of torrents already in the ledger. An RSS item with one of these is not
/// downloaded again (BAB 11).
pub fn known_info_hashes(db: &Db) -> Result<HashSet<String>> {
    db.with_conn(|conn| {
        let mut stmt =
            conn.prepare("SELECT info_hash_hex FROM torrents WHERE info_hash_hex IS NOT NULL")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<HashSet<_>>>()?)
    })
}

/// Items seen in one feed, newest first. Used by the facade to show what a feed has produced.
pub fn list_seen_items(db: &Db, feed_id: &str, limit: i64) -> Result<Vec<SeenItemRow>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            "SELECT feed_id, item_guid, info_hash_hex, title, link_or_magnet, size_bytes,
                matched_rule, published_at_ms, seen_at_ms
             FROM rss_seen_items WHERE feed_id = ?1 ORDER BY seen_at_ms DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![feed_id, limit], |r| {
            Ok(SeenItemRow {
                feed_id: r.get(0)?,
                item_guid: r.get(1)?,
                info_hash_hex: r.get(2)?,
                title: r.get(3)?,
                link_or_magnet: r.get(4)?,
                size_bytes: r.get(5)?,
                matched_rule: r.get::<_, i64>(6)? == 1,
                published_at_ms: r.get(7)?,
                seen_at_ms: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}
