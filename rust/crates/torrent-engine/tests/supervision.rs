//! Supervision loops against a real seeding engine: seeding monitor (no-seed stop) and the
//! final ledger flush when supervision ends.

use std::sync::Arc;
use std::time::Duration;

use torrent_db::Db;
use torrent_db::repo::{self, NewTorrent};
use torrent_engine::adapter::{Engine, EngineConfig};
use torrent_engine::events::{EngineEvent, SeedStopReason};
use torrent_engine::policy::{MseMode, ShareLimits};
use torrent_engine::supervisor::supervise;

const HASH_ROW: &str = "t1";

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .expect("bind probe")
        .local_addr()
        .expect("local addr")
        .port()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_seed_stops_seeding_and_supervision_flushes_ledger() {
    let root = std::env::temp_dir().join(format!("alirin-supervision-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("root");
    let file_len: usize = 256 * 1024;
    let piece_len: u32 = 64 * 1024;
    let data: Vec<u8> = (0..file_len).map(|i| (i % 251) as u8).collect();
    let src = root.join("payload.bin");
    std::fs::write(&src, &data).expect("write source");

    let created = librqbit::create_torrent(
        &src,
        librqbit::CreateTorrentOptions {
            name: Some("payload.bin"),
            trackers: Vec::new(),
            piece_length: Some(piece_len),
        },
        &librqbit::spawn_utils::BlockingSpawner::new(1),
    )
    .await
    .expect("create torrent");
    let torrent = created.as_bytes().expect("serialize").to_vec();

    let engine = Arc::new(
        Engine::start(EngineConfig {
            output_dir: root.clone(),
            mse: MseMode::Enabled,
            listen: Some(std::net::SocketAddr::from(([127, 0, 0, 1], free_port()))),
            dht: false,
            lsd: false,
            upnp: false,
            utp: false,
            pex: true,
            webseed_enabled: true,
            proxy: None,
            stream: None,
        })
        .await
        .expect("start engine"),
    );
    let hash = engine
        .add_existing_torrent_bytes(torrent, Vec::new(), false)
        .await
        .expect("add existing");
    let mut events = engine.events();

    // Wait until the existing file verifies and the torrent is finished.
    let start = std::time::Instant::now();
    loop {
        if engine.progress(&hash).expect("progress").finished {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "never finished");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let db = Arc::new(Db::open_in_memory().expect("ledger"));
    db.migrate().expect("migrate");
    repo::insert_torrent(
        &db,
        &NewTorrent {
            id: HASH_ROW.into(),
            info_hash_hex: hash.clone(),
            name: "payload.bin".into(),
            source_kind: "torrent_file".into(),
            save_dir: root.display().to_string(),
            run_mode: "download".into(),
            state: "downloading".into(),
            total_bytes: file_len as i64,
            selected_bytes: file_len as i64,
            piece_count: (file_len / piece_len as usize) as i64,
            piece_length_bytes: i64::from(piece_len),
            added_at_ms: 0,
        },
    )
    .expect("insert row");

    // no_seed: the seeding monitor must stop the torrent and emit the reason.
    let sup = supervise(
        Arc::clone(&engine),
        Arc::clone(&db),
        hash.clone(),
        ShareLimits {
            ratio: None,
            seed_time_secs: None,
        },
        true,
    )
    .expect("supervise");

    let reason = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            match events.recv().await {
                Ok(EngineEvent::SeedingStopped { hash: h, reason }) if h == hash => {
                    break reason;
                }
                Ok(_) | Err(_) => continue,
            }
        }
    })
    .await
    .expect("SeedingStopped within 60 s");
    assert_eq!(reason, SeedStopReason::NoSeed);
    assert!(engine.is_paused(&hash).expect("paused flag"));

    // Stopping supervision writes a final checkpoint: verified bytes match the engine.
    let last = sup.stop().await.expect("stop supervision");
    let row = repo::get_torrent_by_hash(&db, &hash)
        .expect("query")
        .expect("row");
    assert_eq!(row.verified_bytes, last.progress_bytes as i64);
    assert_eq!(row.verified_bytes, file_len as i64);
    let journal = repo::get_journal(&db, HASH_ROW)
        .expect("journal query")
        .expect("journal row");
    assert_eq!(journal.piece_count, (file_len / piece_len as usize) as i64);

    engine.shutdown().await;
    let _ = std::fs::remove_dir_all(&root);
}
