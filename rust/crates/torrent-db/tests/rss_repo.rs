//! RSS feeds and seen items: validation, poll bookkeeping, dedupe inputs, cascade delete.

use torrent_db::repo::{self, NewTorrent};
use torrent_db::rss::{self, RssFeedRow, SeenItemRow};
use torrent_db::{Db, DbError};

fn feed(id: &str) -> RssFeedRow {
    RssFeedRow {
        id: id.into(),
        title: "Feed".into(),
        url: format!("https://feeds.example/{id}.xml"),
        is_enabled: true,
        poll_interval_secs: 1800,
        include_pattern: None,
        exclude_pattern: None,
        min_size_bytes: None,
        max_size_bytes: None,
        target_dir: None,
        auto_mode: "download".into(),
        auto_start: true,
        last_etag: None,
        last_modified: None,
        last_poll_at_ms: None,
        last_error: None,
        created_at_ms: 1,
    }
}

fn item(feed_id: &str, guid: &str, hash: Option<&str>) -> SeenItemRow {
    SeenItemRow {
        feed_id: feed_id.into(),
        item_guid: guid.into(),
        info_hash_hex: hash.map(str::to_owned),
        title: format!("Title {guid}"),
        link_or_magnet: format!("magnet:?xt=urn:btih:{guid}"),
        size_bytes: Some(10),
        matched_rule: true,
        published_at_ms: None,
        seen_at_ms: 2,
    }
}

#[test]
fn feed_round_trips() {
    let db = Db::open_in_memory().expect("db");
    let f = feed("f1");
    rss::upsert_feed(&db, &f).expect("upsert");
    assert_eq!(rss::get_feed(&db, "f1").expect("get"), Some(f));
    assert_eq!(rss::list_feeds(&db).expect("list").len(), 1);
    assert_eq!(rss::get_feed(&db, "missing").expect("get"), None);
}

#[test]
fn poll_bookkeeping_keeps_validators_when_absent() {
    let db = Db::open_in_memory().expect("db");
    rss::upsert_feed(&db, &feed("f1")).expect("upsert");

    rss::record_poll(&db, "f1", 100, Some("\"v1\""), Some("Mon"), None).expect("poll");
    let after_first = rss::get_feed(&db, "f1").expect("get").expect("row");
    assert_eq!(after_first.last_etag.as_deref(), Some("\"v1\""));
    assert_eq!(after_first.last_poll_at_ms, Some(100));

    // A 304 response has no new validators; the stored ones stay and the error is recorded.
    rss::record_poll(&db, "f1", 200, None, None, Some("timeout")).expect("poll");
    let after_304 = rss::get_feed(&db, "f1").expect("get").expect("row");
    assert_eq!(after_304.last_etag.as_deref(), Some("\"v1\""));
    assert_eq!(after_304.last_error.as_deref(), Some("timeout"));
    assert_eq!(after_304.last_poll_at_ms, Some(200));
}

#[test]
fn upsert_changes_settings_but_not_poll_state() {
    let db = Db::open_in_memory().expect("db");
    rss::upsert_feed(&db, &feed("f1")).expect("upsert");
    rss::record_poll(&db, "f1", 100, Some("\"v1\""), None, None).expect("poll");

    let mut edited = feed("f1");
    edited.title = "Renamed".into();
    edited.auto_mode = "notify_only".into();
    rss::upsert_feed(&db, &edited).expect("upsert");

    let row = rss::get_feed(&db, "f1").expect("get").expect("row");
    assert_eq!(row.title, "Renamed");
    assert_eq!(row.auto_mode, "notify_only");
    assert_eq!(row.last_etag.as_deref(), Some("\"v1\""));
}

#[test]
fn poll_interval_below_five_minutes_is_refused() {
    let db = Db::open_in_memory().expect("db");
    let mut f = feed("f1");
    f.poll_interval_secs = 60;
    let refused = rss::upsert_feed(&db, &f);
    assert!(matches!(refused, Err(DbError::InvalidValue(_))));
    f.poll_interval_secs = 300;
    assert!(rss::upsert_feed(&db, &f).is_ok());
}

#[test]
fn unknown_auto_mode_is_refused() {
    let db = Db::open_in_memory().expect("db");
    let mut f = feed("f1");
    f.auto_mode = "drop_table".into();
    let refused = rss::upsert_feed(&db, &f);
    assert!(matches!(refused, Err(DbError::InvalidValue(_))));
}

#[test]
fn seen_item_is_stored_once_per_feed_and_guid() {
    let db = Db::open_in_memory().expect("db");
    rss::upsert_feed(&db, &feed("f1")).expect("upsert");
    assert!(rss::insert_seen_item(&db, &item("f1", "g1", None)).expect("insert"));
    assert!(!rss::insert_seen_item(&db, &item("f1", "g1", None)).expect("insert"));
    let guids = rss::seen_guids(&db, "f1").expect("guids");
    assert!(guids.contains("g1"));
    assert_eq!(guids.len(), 1);
}

#[test]
fn known_info_hashes_come_from_the_torrents_table() {
    let db = Db::open_in_memory().expect("db");
    let hash = "ab".repeat(20);
    repo::insert_torrent(
        &db,
        &NewTorrent {
            id: "t1".into(),
            info_hash_hex: hash.clone(),
            name: "sample".into(),
            source_kind: "torrent_file".into(),
            save_dir: "/tmp".into(),
            run_mode: "download".into(),
            state: "downloading".into(),
            total_bytes: 16_384,
            selected_bytes: 16_384,
            piece_count: 1,
            piece_length_bytes: 16_384,
            added_at_ms: 0,
        },
    )
    .expect("insert torrent");
    let known = rss::known_info_hashes(&db).expect("known");
    assert!(known.contains(&hash));
    assert!(!known.contains(&"cd".repeat(20)));
}

#[test]
fn deleting_a_feed_removes_its_seen_items() {
    let db = Db::open_in_memory().expect("db");
    rss::upsert_feed(&db, &feed("f1")).expect("upsert");
    rss::insert_seen_item(&db, &item("f1", "g1", None)).expect("insert");
    rss::delete_feed(&db, "f1").expect("delete");
    assert!(rss::seen_guids(&db, "f1").expect("guids").is_empty());
    let deleted_again = rss::delete_feed(&db, "f1");
    assert!(matches!(deleted_again, Err(DbError::NotFound)));
    let polled = rss::record_poll(&db, "f1", 1, None, None, None);
    assert!(matches!(polled, Err(DbError::NotFound)));
}
