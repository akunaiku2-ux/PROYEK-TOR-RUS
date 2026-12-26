//! Proxy and playback repositories over an in-memory ledger.

use torrent_db::Db;
use torrent_db::DbError;
use torrent_db::catalog::{
    PlaybackRow, ProxyRow, clear_playback, delete_proxy, get_proxy, list_continue_watching,
    list_proxies, record_proxy_probe, set_active_proxy, upsert_playback, upsert_proxy,
};

fn proxy(id: &str, created: i64) -> ProxyRow {
    ProxyRow {
        id: id.to_owned(),
        label: format!("proxy {id}"),
        kind: "socks5h".to_owned(),
        host: "127.0.0.1".to_owned(),
        port: 1080,
        username: None,
        is_active: false,
        last_latency_ms: None,
        last_error: None,
        last_checked_ms: None,
        created_at_ms: created,
    }
}

fn playback(key: &str, updated: i64, completed: bool) -> PlaybackRow {
    PlaybackRow {
        media_key: key.to_owned(),
        torrent_id: Some("ab".repeat(20)),
        file_index: Some(0),
        title: "movie.mkv".to_owned(),
        duration_ms: 600_000,
        position_ms: 120_000,
        completed,
        selected_subtitle: None,
        selected_audio: None,
        playback_speed: 1.0,
        updated_at_ms: updated,
    }
}

#[test]
fn proxy_upsert_keeps_probe_results_and_active_flag() {
    let db = Db::open_in_memory().unwrap();
    upsert_proxy(&db, &proxy("p1", 10)).unwrap();
    record_proxy_probe(&db, "p1", Some(42), None, 99).unwrap();
    set_active_proxy(&db, Some("p1")).unwrap();
    let mut changed = proxy("p1", 10);
    changed.label = "renamed".to_owned();
    upsert_proxy(&db, &changed).unwrap();
    let row = get_proxy(&db, "p1").unwrap().unwrap();
    assert_eq!(row.label, "renamed");
    assert_eq!(row.last_latency_ms, Some(42));
    assert!(row.is_active);
}

#[test]
fn only_one_proxy_is_active_and_unknown_ids_change_nothing() {
    let db = Db::open_in_memory().unwrap();
    upsert_proxy(&db, &proxy("a", 1)).unwrap();
    upsert_proxy(&db, &proxy("b", 2)).unwrap();
    set_active_proxy(&db, Some("a")).unwrap();
    set_active_proxy(&db, Some("b")).unwrap();
    let active: Vec<_> = list_proxies(&db)
        .unwrap()
        .into_iter()
        .filter(|p| p.is_active)
        .map(|p| p.id)
        .collect();
    assert_eq!(active, vec!["b".to_owned()]);
    assert!(matches!(
        set_active_proxy(&db, Some("missing")),
        Err(DbError::NotFound)
    ));
    assert!(get_proxy(&db, "b").unwrap().unwrap().is_active);
    set_active_proxy(&db, None).unwrap();
    assert!(list_proxies(&db).unwrap().iter().all(|p| !p.is_active));
}

#[test]
fn proxy_delete_reports_missing_rows() {
    let db = Db::open_in_memory().unwrap();
    upsert_proxy(&db, &proxy("gone", 1)).unwrap();
    delete_proxy(&db, "gone").unwrap();
    assert!(matches!(delete_proxy(&db, "gone"), Err(DbError::NotFound)));
    assert!(get_proxy(&db, "gone").unwrap().is_none());
}

#[test]
fn continue_watching_lists_unfinished_newest_first() {
    let db = Db::open_in_memory().unwrap();
    upsert_playback(&db, &playback("old", 1, false)).unwrap();
    upsert_playback(&db, &playback("new", 5, false)).unwrap();
    upsert_playback(&db, &playback("done", 9, true)).unwrap();
    let keys: Vec<_> = list_continue_watching(&db, 10)
        .unwrap()
        .into_iter()
        .map(|r| r.media_key)
        .collect();
    assert_eq!(keys, vec!["new".to_owned(), "old".to_owned()]);
    assert_eq!(list_continue_watching(&db, 1).unwrap().len(), 1);
}

#[test]
fn clear_playback_removes_one_or_all() {
    let db = Db::open_in_memory().unwrap();
    upsert_playback(&db, &playback("a", 1, false)).unwrap();
    upsert_playback(&db, &playback("b", 2, true)).unwrap();
    assert_eq!(clear_playback(&db, Some("a")).unwrap(), 1);
    assert_eq!(clear_playback(&db, None).unwrap(), 1);
    assert!(list_continue_watching(&db, 10).unwrap().is_empty());
}

#[test]
fn settings_write_atomically_and_read_back() {
    use torrent_db::settings::{get_setting_json, list_settings_json, set_settings_json};
    let db = Db::open_in_memory().unwrap();
    assert_eq!(
        get_setting_json(&db, "wifi_only").unwrap().as_deref(),
        Some("false")
    );
    set_settings_json(
        &db,
        &[
            ("wifi_only".to_owned(), "true".to_owned()),
            ("listen_port".to_owned(), "6881".to_owned()),
        ],
        7,
    )
    .unwrap();
    assert_eq!(
        get_setting_json(&db, "wifi_only").unwrap().as_deref(),
        Some("true")
    );
    let all = list_settings_json(&db).unwrap();
    assert!(all.iter().any(|(k, v)| k == "listen_port" && v == "6881"));
    assert!(get_setting_json(&db, "no_such_key").unwrap().is_none());
}
