//! Integration tests for the SQLite ledger (BAB 6 and BAB 16 for torrent-db).

use rusqlite::params;
use torrent_db::repo::{self, JournalRow, NewTorrent, TrackerInput};
use torrent_db::{Db, DbError, MIGRATIONS, checksum_sha256};

const V001: &str = include_str!("../src/sql/V001__initial.sql");

fn sample(id: &str, hash: &str) -> NewTorrent {
    NewTorrent {
        id: id.to_owned(),
        info_hash_hex: hash.to_owned(),
        name: "sample".to_owned(),
        source_kind: "torrent_file".to_owned(),
        save_dir: "/data".to_owned(),
        run_mode: "download".to_owned(),
        state: "paused".to_owned(),
        total_bytes: 2 * 1024 * 1024,
        selected_bytes: 2 * 1024 * 1024,
        piece_count: 8,
        piece_length_bytes: 262_144,
        added_at_ms: 1,
    }
}

#[test]
fn fresh_database_applies_v001_and_records_checksum() {
    let db = Db::open_in_memory().unwrap();
    let stored: String = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT checksum_sha256 FROM schema_migrations WHERE version = 1",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(stored, checksum_sha256(V001));
    assert_eq!(MIGRATIONS[0].version, 1);
}

#[test]
fn migrations_are_idempotent() {
    let db = Db::open_in_memory().unwrap();
    let report = db.migrate().unwrap();
    assert!(report.applied.is_empty());
    assert_eq!(report.already_applied, vec![1]);
}

#[test]
fn modified_migration_is_detected() {
    let db = Db::open_in_memory().unwrap();
    db.with_conn(|c| {
        Ok(c.execute(
            "UPDATE schema_migrations SET checksum_sha256 = 'tampered' WHERE version = 1",
            [],
        )?)
    })
    .unwrap();
    let err = db.migrate().unwrap_err();
    assert!(matches!(err, DbError::ChecksumMismatch { version: 1 }));
}

#[test]
fn ddl_creates_all_thirteen_tables() {
    let db = Db::open_in_memory().unwrap();
    let count: i64 = db
        .with_conn(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    // 13 domain tables + schema_migrations
    assert_eq!(count, 14);
}

#[test]
fn default_settings_are_seeded_and_conservative() {
    let db = Db::open_in_memory().unwrap();
    assert_eq!(
        repo::get_setting_json(&db, "enable_utp")
            .unwrap()
            .as_deref(),
        Some("false")
    );
    assert_eq!(
        repo::get_setting_json(&db, "global_max_dl_bps")
            .unwrap()
            .as_deref(),
        Some("0")
    );
    assert_eq!(
        repo::get_setting_json(&db, "mse_mode").unwrap().as_deref(),
        Some("\"enabled\"")
    );
    assert_eq!(repo::get_setting_json(&db, "missing").unwrap(), None);
}

#[test]
fn torrent_round_trip_and_duplicate_hash_rejected() {
    let db = Db::open_in_memory().unwrap();
    let hash = "aa".repeat(20);
    repo::insert_torrent(&db, &sample("t1", &hash)).unwrap();
    let row = repo::get_torrent_by_hash(&db, &hash).unwrap().unwrap();
    assert_eq!(row.id, "t1");
    assert_eq!(row.state, "paused");
    assert!(!row.needs_recheck);
    assert!(repo::insert_torrent(&db, &sample("t2", &hash)).is_err());
}

#[test]
fn check_constraint_rejects_unknown_state_and_run_mode() {
    let db = Db::open_in_memory().unwrap();
    let mut bad_state = sample("t1", &"bb".repeat(20));
    bad_state.state = "bogus".to_owned();
    // set_state validates in Rust first...
    assert!(matches!(
        repo::set_state(&db, "t1", "bogus", 0),
        Err(DbError::InvalidValue(_))
    ));
    // ...and the schema CHECK rejects it independently at insert time.
    assert!(repo::insert_torrent(&db, &bad_state).is_err());
    let mut bad_mode = sample("t3", &"cc".repeat(20));
    bad_mode.run_mode = "turbo".to_owned();
    assert!(repo::insert_torrent(&db, &bad_mode).is_err());
}

#[test]
fn set_state_on_missing_row_is_not_found() {
    let db = Db::open_in_memory().unwrap();
    assert!(matches!(
        repo::set_state(&db, "nope", "paused", 0),
        Err(DbError::NotFound)
    ));
}

#[test]
fn verified_bytes_and_recheck_flag_persist() {
    let db = Db::open_in_memory().unwrap();
    let hash = "dd".repeat(20);
    repo::insert_torrent(&db, &sample("t1", &hash)).unwrap();
    repo::set_verified_bytes(&db, "t1", 524_288, 1024).unwrap();
    repo::set_needs_recheck(&db, "t1", true).unwrap();
    repo::set_share_limits(&db, "t1", Some(1.5), Some(3600)).unwrap();
    let row = repo::get_torrent_by_hash(&db, &hash).unwrap().unwrap();
    assert_eq!(row.verified_bytes, 524_288);
    assert_eq!(row.uploaded_bytes, 1024);
    assert!(row.needs_recheck);
    assert_eq!(row.share_ratio_limit, Some(1.5));
    assert_eq!(row.seed_time_limit_secs, Some(3600));
}

#[test]
fn journal_checkpoint_round_trip() {
    let db = Db::open_in_memory().unwrap();
    repo::insert_torrent(&db, &sample("t1", &"ee".repeat(20))).unwrap();
    let mask = vec![0b1111_0000u8];
    let row = JournalRow {
        piece_count: 8,
        piece_length_bytes: 262_144,
        verified_bitmask: mask.clone(),
        last_completed_idx: Some(3),
        in_flight_hint: Some(vec![0b0000_0100]),
        dirty_since_flush: false,
        last_flushed_at_ms: 42,
    };
    repo::upsert_journal(&db, "t1", &row).unwrap();
    assert_eq!(repo::get_journal(&db, "t1").unwrap(), Some(row));
    // A second write replaces the first (ON CONFLICT upsert).
    let mut again = repo::get_journal(&db, "t1").unwrap().unwrap();
    again.verified_bitmask = vec![0xFF];
    repo::upsert_journal(&db, "t1", &again).unwrap();
    assert_eq!(
        repo::get_journal(&db, "t1")
            .unwrap()
            .unwrap()
            .verified_bitmask,
        vec![0xFF]
    );
}

#[test]
fn deleting_a_torrent_cascades_to_journal_and_trackers() {
    let db = Db::open_in_memory().unwrap();
    repo::insert_torrent(&db, &sample("t1", &"ff".repeat(20))).unwrap();
    repo::upsert_journal(
        &db,
        "t1",
        &JournalRow {
            piece_count: 8,
            piece_length_bytes: 1,
            verified_bitmask: vec![0],
            last_completed_idx: None,
            in_flight_hint: None,
            dirty_since_flush: true,
            last_flushed_at_ms: 0,
        },
    )
    .unwrap();
    repo::replace_trackers(
        &db,
        "t1",
        &[TrackerInput {
            url: "https://tracker.example/announce".into(),
            tier: 0,
            is_custom: true,
        }],
    )
    .unwrap();
    repo::delete_torrent(&db, "t1").unwrap();
    assert_eq!(repo::get_journal(&db, "t1").unwrap(), None);
    assert!(repo::list_trackers(&db, "t1").unwrap().is_empty());
}

#[test]
fn foreign_keys_are_enforced() {
    let db = Db::open_in_memory().unwrap();
    let res = db.with_conn(|c| {
        Ok(c.execute(
            "INSERT INTO torrent_files (torrent_id, file_index, relative_path, display_name)
             VALUES (?1, 0, 'a.bin', 'a.bin')",
            params!["no-such-torrent"],
        )?)
    });
    assert!(res.is_err());
}

#[test]
fn trackers_replace_atomically_and_keep_order() {
    let db = Db::open_in_memory().unwrap();
    repo::insert_torrent(&db, &sample("t1", &"ab".repeat(20))).unwrap();
    repo::replace_trackers(
        &db,
        "t1",
        &[
            TrackerInput {
                url: "https://b.example/a".into(),
                tier: 1,
                is_custom: false,
            },
            TrackerInput {
                url: "https://a.example/a".into(),
                tier: 0,
                is_custom: true,
            },
        ],
    )
    .unwrap();
    let list = repo::list_trackers(&db, "t1").unwrap();
    assert_eq!(list[0].url, "https://a.example/a");
    assert_eq!(list[1].tier, 1);
    repo::replace_trackers(&db, "t1", &[]).unwrap();
    assert!(repo::list_trackers(&db, "t1").unwrap().is_empty());
}

#[test]
fn settings_upsert() {
    let db = Db::open_in_memory().unwrap();
    repo::set_setting_json(&db, "wifi_only", "true", 5).unwrap();
    assert_eq!(
        repo::get_setting_json(&db, "wifi_only").unwrap().as_deref(),
        Some("true")
    );
    repo::set_setting_json(&db, "wifi_only", "false", 6).unwrap();
    assert_eq!(
        repo::get_setting_json(&db, "wifi_only").unwrap().as_deref(),
        Some("false")
    );
}

#[test]
fn file_database_survives_reopen() {
    let dir = std::env::temp_dir().join(format!("alirin-db-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ledger.sqlite");
    let _ = std::fs::remove_file(&path);
    {
        let db = Db::open(&path).unwrap();
        repo::insert_torrent(&db, &sample("t1", &"12".repeat(20))).unwrap();
    }
    let db = Db::open(&path).unwrap();
    assert!(
        repo::get_torrent_by_hash(&db, &"12".repeat(20))
            .unwrap()
            .is_some()
    );
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}
