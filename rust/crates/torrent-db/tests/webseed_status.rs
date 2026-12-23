//! Web seed health is recorded per torrent and URL, and the byte total accumulates.

use torrent_db::Db;
use torrent_db::repo::{self, NewTorrent, WebSeedStatusRow};

fn db_with_torrent() -> Db {
    let db = Db::open_in_memory().expect("db");
    repo::insert_torrent(
        &db,
        &NewTorrent {
            id: "t1".into(),
            info_hash_hex: "ab".repeat(20),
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
    db
}

fn row(
    url: &str,
    fail_count: i64,
    cooldown: Option<i64>,
    error: Option<&str>,
    bytes: i64,
) -> WebSeedStatusRow {
    WebSeedStatusRow {
        torrent_id: "t1".into(),
        url: url.into(),
        fail_count,
        cooldown_until_ms: cooldown,
        last_error: error.map(str::to_owned),
        bytes_fetched: bytes,
    }
}

#[test]
fn latest_state_replaces_the_old_and_bytes_accumulate() {
    let db = db_with_torrent();
    let url = "https://mirror.example/sample.iso";
    repo::record_webseed_attempt(&db, &row(url, 3, Some(61_000), Some("HTTP status 500"), 0))
        .expect("first attempt");
    repo::record_webseed_attempt(&db, &row(url, 0, None, None, 16_384)).expect("second attempt");

    let got = repo::get_webseed_status(&db, "t1", url)
        .expect("read")
        .expect("row exists");
    assert_eq!(got.fail_count, 0);
    assert_eq!(got.cooldown_until_ms, None);
    assert_eq!(got.last_error, None);
    assert_eq!(got.bytes_fetched, 16_384);
}

#[test]
fn each_url_has_its_own_row() {
    let db = db_with_torrent();
    repo::record_webseed_attempt(&db, &row("https://a.example/x", 1, None, Some("boom"), 0))
        .expect("a");
    assert!(
        repo::get_webseed_status(&db, "t1", "https://b.example/x")
            .expect("read")
            .is_none()
    );
}
