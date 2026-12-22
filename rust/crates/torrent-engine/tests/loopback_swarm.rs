//! Loopback swarm (BAB 16): a seeder and a leecher on 127.0.0.1.
//!
//! The leecher is throttled, paused mid-download, its progress is checkpointed to the SQLite
//! ledger, the session is dropped, and a new session resumes the same torrent. The final file must
//! match the source byte for byte (SHA-256).

use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use torrent_db::Db;
use torrent_db::repo::{self, NewTorrent};
use torrent_engine::adapter::{Engine, EngineConfig, Progress};
use torrent_engine::policy::MseMode;

const FILE_LEN: usize = 2 * 1024 * 1024;
const PIECE_LEN: u32 = 64 * 1024;
const PIECE_COUNT: i64 = (FILE_LEN / PIECE_LEN as usize) as i64;
/// 512 KiB/s on a 2 MiB file: roughly four seconds, long enough to pause mid-download.
const THROTTLE_BPS: u32 = 512 * 1024;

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

    // Leecher, phase 1: download until partway, then pause.
    let peer = loopback(seed_port);
    let leech1 = Engine::start(engine_config(&leech_dir, loopback(free_port())))
        .await
        .expect("start leecher");
    let lhash = leech1
        .add_torrent_bytes_with_peers(torrent.clone(), vec![peer], false)
        .await
        .expect("leecher add");
    assert_eq!(lhash, hash);
    leech1
        .set_download_limit(&hash, Some(THROTTLE_BPS))
        .expect("throttle");
    let mid = wait_for(&leech1, &hash, Duration::from_secs(60), |p| {
        p.progress_bytes > 0 || p.finished
    })
    .await;
    assert!(
        !mid.finished,
        "throttle too weak for a mid-download pause: {mid:?}"
    );
    leech1.pause(&hash).await.expect("pause");
    let at_pause = leech1.progress(&hash).expect("progress at pause");
    assert!(
        !at_pause.finished,
        "pause came after completion: {at_pause:?}"
    );
    leech1.shutdown().await;

    // Checkpoint the verified bytes to the ledger, then close it.
    let db_path = root.join("ledger.sqlite");
    {
        let db = Db::open(&db_path).expect("open ledger");
        repo::insert_torrent(
            &db,
            &NewTorrent {
                id: "t1".to_owned(),
                info_hash_hex: hash.clone(),
                name: "payload.bin".to_owned(),
                source_kind: "torrent_file".to_owned(),
                save_dir: leech_dir.display().to_string(),
                run_mode: "download".to_owned(),
                state: "paused".to_owned(),
                total_bytes: FILE_LEN as i64,
                selected_bytes: FILE_LEN as i64,
                piece_count: PIECE_COUNT,
                piece_length_bytes: i64::from(PIECE_LEN),
                added_at_ms: 0,
            },
        )
        .expect("insert torrent");
        repo::set_verified_bytes(&db, "t1", at_pause.progress_bytes as i64, 0).expect("checkpoint");
    }

    // Leecher, phase 2: a new session on a new port resumes from the files on disk.
    let leech2 = Engine::start(engine_config(&leech_dir, loopback(free_port())))
        .await
        .expect("restart leecher");
    let rhash = leech2
        .add_existing_torrent_bytes(torrent.clone(), vec![peer], true)
        .await
        .expect("re-add paused");
    assert_eq!(rhash, hash);
    leech2.unpause(&hash).await.expect("resume");
    wait_for(&leech2, &hash, Duration::from_secs(120), |p| p.finished).await;

    // The ledger survived the reopen and still holds the checkpoint.
    let db = Db::open(&db_path).expect("reopen ledger");
    let row = repo::get_torrent_by_hash(&db, &hash)
        .expect("query")
        .expect("row");
    assert_eq!(row.verified_bytes, at_pause.progress_bytes as i64);

    leech2.shutdown().await;
    seeder.shutdown().await;

    let got = std::fs::read(leech_dir.join("payload.bin")).expect("downloaded file");
    assert_eq!(Sha256::digest(&got).to_vec(), expected, "bytes differ");
    let _ = std::fs::remove_dir_all(&root);
}
