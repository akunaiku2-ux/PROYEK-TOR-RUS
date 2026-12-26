//! Loopback swarm (BAB 16): a seeder and a leecher on 127.0.0.1.
//!
//! The leecher runs the production checkpoint loop, is paused mid-download with a flush, and its
//! ledger is reopened. A new session resumes from disk; the startup check must trust the restored
//! data. The final file must match the source byte for byte (SHA-256).

use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use torrent_db::Db;
use torrent_db::repo::{self, NewTorrent};
use torrent_engine::adapter::{Engine, EngineConfig, Progress};
use torrent_engine::journal;
use torrent_engine::journal::reconcile_startup;
use torrent_engine::ledger_guard::StartupAction;
use torrent_engine::policy::MseMode;
use torrent_engine::supervisor;

const FILE_LEN: usize = 2 * 1024 * 1024;
const PIECE_LEN: u32 = 64 * 1024;
const PIECE_COUNT: i64 = (FILE_LEN / PIECE_LEN as usize) as i64;
/// 512 KiB/s on a 2 MiB file: roughly four seconds, long enough to pause mid-download.
const THROTTLE_BPS: u32 = 512 * 1024;
const TORRENT_ID: &str = "t1";

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("bind probe")
        .local_addr()
        .expect("local addr")
        .port()
}

fn loopback(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

fn payload() -> Vec<u8> {
    (0..FILE_LEN)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8)
        .collect()
}

fn engine_config(dir: &Path, listen: SocketAddr) -> EngineConfig {
    EngineConfig {
        output_dir: dir.to_path_buf(),
        mse: MseMode::Enabled,
        listen: Some(listen),
        dht: false,
        lsd: false,
        upnp: false,
        utp: false,
        pex: true,
        webseed_enabled: true,
        proxy: None,
        stream: None,
    }
}

async fn wait_for(
    engine: &Engine,
    hash: &str,
    timeout: Duration,
    mut done: impl FnMut(Progress) -> bool,
) -> Progress {
    let start = Instant::now();
    loop {
        let p = engine.progress(hash).expect("progress");
        if done(p) {
            return p;
        }
        assert!(start.elapsed() < timeout, "timed out waiting, last: {p:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn ledger_row(id: &str, hash: &str, save_dir: &Path) -> NewTorrent {
    NewTorrent {
        id: id.to_owned(),
        info_hash_hex: hash.to_owned(),
        name: "payload.bin".to_owned(),
        source_kind: "torrent_file".to_owned(),
        save_dir: save_dir.display().to_string(),
        run_mode: "download".to_owned(),
        state: "downloading".to_owned(),
        total_bytes: FILE_LEN as i64,
        selected_bytes: FILE_LEN as i64,
        piece_count: PIECE_COUNT,
        piece_length_bytes: i64::from(PIECE_LEN),
        added_at_ms: 0,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_pause_reopen_resume_is_byte_exact() {
    let root = std::env::temp_dir().join(format!("alirin-swarm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let seed_dir = root.join("seed");
    let leech_dir = root.join("leech");
    std::fs::create_dir_all(&seed_dir).expect("seed dir");
    std::fs::create_dir_all(&leech_dir).expect("leech dir");

    let data = payload();
    let src = seed_dir.join("payload.bin");
    std::fs::write(&src, &data).expect("write source");
    let expected = Sha256::digest(&data).to_vec();

    let created = librqbit::create_torrent(
        &src,
        librqbit::CreateTorrentOptions {
            name: Some("payload.bin"),
            trackers: Vec::new(),
            piece_length: Some(PIECE_LEN),
        },
        &librqbit::spawn_utils::BlockingSpawner::new(1),
    )
    .await
    .expect("create torrent");
    let torrent = created.as_bytes().expect("serialize torrent").to_vec();

    // Seeder: the file is already present, so it verifies and seeds.
    let seed_port = free_port();
    let seeder = Engine::start(engine_config(&seed_dir, loopback(seed_port)))
        .await
        .expect("start seeder");
    let hash = seeder
        .add_existing_torrent_bytes(torrent.clone(), Vec::new(), false)
        .await
        .expect("seeder add");
    wait_for(&seeder, &hash, Duration::from_secs(60), |p| p.finished).await;

    // Leecher, phase 1: production checkpoint loop, pause mid-download with a flush.
    let db_path = root.join("ledger.sqlite");
    let db = Arc::new(Db::open(&db_path).expect("open ledger"));
    let peer = loopback(seed_port);
    let leech1 = Arc::new(
        Engine::start(engine_config(&leech_dir, loopback(free_port())))
            .await
            .expect("start leecher"),
    );
    let lhash = leech1
        .add_torrent_bytes_with_peers(torrent.clone(), vec![peer], false)
        .await
        .expect("leecher add");
    assert_eq!(lhash, hash);
    repo::insert_torrent(&db, &ledger_row(TORRENT_ID, &hash, &leech_dir)).expect("insert row");
    leech1
        .set_download_limit(&hash, Some(THROTTLE_BPS))
        .expect("throttle");

    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let checkpointer = tokio::spawn(supervisor::checkpoint_loop(
        Arc::clone(&leech1),
        Arc::clone(&db),
        hash.clone(),
        stop_rx,
    ));

    let mid = wait_for(&leech1, &hash, Duration::from_secs(60), |p| {
        p.progress_bytes > 0 || p.finished
    })
    .await;
    assert!(
        !mid.finished,
        "throttle too weak for a mid-download pause: {mid:?}"
    );
    let at_pause = journal::pause_with_flush(&leech1, &db, &hash)
        .await
        .expect("pause with flush");
    assert!(
        !at_pause.finished,
        "pause came after completion: {at_pause:?}"
    );

    stop_tx.send(true).expect("stop checkpointer");
    let failures = checkpointer.await.expect("checkpointer task");
    assert_eq!(failures, 0, "checkpoint writes failed");
    leech1.shutdown().await;

    // The ledger holds exactly what the engine had verified at pause.
    let row = repo::get_torrent_by_hash(&db, &hash)
        .expect("query")
        .expect("row");
    assert_eq!(row.verified_bytes, at_pause.progress_bytes as i64);
    assert_eq!(row.state, "paused");
    drop(leech1);
    drop(db);

    // Leecher, phase 2: reopen the ledger, resume from the files on disk.
    let db = Db::open(&db_path).expect("reopen ledger");
    let leech2 = Engine::start(engine_config(&leech_dir, loopback(free_port())))
        .await
        .expect("restart leecher");
    leech2
        .add_existing_torrent_bytes(torrent.clone(), vec![peer], true)
        .await
        .expect("re-add paused");

    // Startup check: the engine must have restored at least what the ledger recorded.
    let restored = wait_for(&leech2, &hash, Duration::from_secs(60), |p| {
        p.progress_bytes >= at_pause.progress_bytes
    })
    .await;
    let restored_have = leech2.have_pieces(&hash).expect("restored bitmask");
    assert!(restored.progress_bytes >= at_pause.progress_bytes);
    let action = reconcile_startup(&db, &hash, &restored_have).expect("startup check");
    assert_eq!(action, StartupAction::Trust);

    leech2.unpause(&hash).await.expect("resume");
    wait_for(&leech2, &hash, Duration::from_secs(120), |p| p.finished).await;
    journal::checkpoint(&leech2, &db, &hash).expect("final checkpoint");
    let row = repo::get_torrent_by_hash(&db, &hash)
        .expect("query")
        .expect("row");
    assert_eq!(row.verified_bytes, FILE_LEN as i64);

    leech2.shutdown().await;
    seeder.shutdown().await;

    let got = std::fs::read(leech_dir.join("payload.bin")).expect("downloaded file");
    assert_eq!(Sha256::digest(&got).to_vec(), expected, "bytes differ");
    let _ = std::fs::remove_dir_all(&root);
}
