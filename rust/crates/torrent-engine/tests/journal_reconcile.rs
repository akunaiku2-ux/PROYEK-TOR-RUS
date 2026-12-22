//! Ledger reconciliation at startup (bug #735) against a real in-memory ledger.

use torrent_db::Db;
use torrent_db::repo::{self, JournalRow, NewTorrent};
use torrent_engine::journal::{pack_bits, reconcile_startup};
use torrent_engine::ledger_guard::StartupAction;

const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

fn setup(ledger_have: &[bool], needs_recheck: bool) -> Db {
    let db = Db::open_in_memory().expect("open");
    db.migrate().expect("migrate");
    repo::insert_torrent(
        &db,
        &NewTorrent {
            id: "t1".into(),
            info_hash_hex: HASH.into(),
            name: "sample".into(),
            source_kind: "torrent_file".into(),
            save_dir: "/data".into(),
            run_mode: "download".into(),
            state: "paused".into(),
            total_bytes: 100,
            selected_bytes: 100,
            piece_count: ledger_have.len() as i64,
            piece_length_bytes: 1,
            added_at_ms: 1,
        },
    )
    .expect("insert");
    repo::upsert_journal(
        &db,
        "t1",
        &JournalRow {
            piece_count: ledger_have.len() as i64,
            piece_length_bytes: 1,
            verified_bitmask: pack_bits(ledger_have),
            last_completed_idx: None,
            in_flight_hint: None,
            dirty_since_flush: false,
            last_flushed_at_ms: 1,
        },
    )
    .expect("journal");
    if needs_recheck {
        repo::set_needs_recheck(&db, "t1", true).expect("flag");
    }
    db
}

/// Bug #735: ledger 80/100, engine restored 72/100 -> verify cached pieces, then the journal is
/// rewritten from the engine's bitmask and the recheck flag is cleared.
#[test]
fn bug_735_ledger_ahead_triggers_verification_and_rewrites_journal() {
    let ledger: Vec<bool> = (0..100).map(|i| i < 80).collect();
    let engine: Vec<bool> = (0..100).map(|i| i < 72).collect();
    let db = setup(&ledger, false);
    let action = reconcile_startup(&db, HASH, &engine).expect("reconcile");
    assert_eq!(action, StartupAction::VerifyCachedPieces);
    let j = repo::get_journal(&db, "t1").expect("get").expect("row");
    assert_eq!(j.verified_bitmask, pack_bits(&engine));
    assert_eq!(j.last_completed_idx, Some(71));
}

#[test]
fn matching_state_is_trusted() {
    let have: Vec<bool> = (0..16).map(|i| i < 8).collect();
    let db = setup(&have, false);
    assert_eq!(
        reconcile_startup(&db, HASH, &have).unwrap(),
        StartupAction::Trust
    );
}

#[test]
fn flagged_recheck_forces_verification_then_clears_flag() {
    let have: Vec<bool> = vec![true; 8];
    let db = setup(&have, true);
    assert_eq!(
        reconcile_startup(&db, HASH, &have).unwrap(),
        StartupAction::VerifyCachedPieces
    );
    let row = repo::get_torrent_by_hash(&db, HASH).unwrap().unwrap();
    assert!(!row.needs_recheck);
}
