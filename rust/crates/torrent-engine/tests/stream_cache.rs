//! Stream-only playback and the stream cache (BAB 10.3 warm-up, BAB 10.4 modes).

use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::time::{Duration, Instant};

use std::sync::Arc;

use torrent_db::Db;
use torrent_db::repo::{self, NewTorrent};
use torrent_engine::adapter::{Engine, EngineConfig, Progress};
use torrent_engine::policy::MseMode;
use torrent_engine::stream_book::StreamCacheConfig;

const FILE_LEN: usize = 1024 * 1024 + 4321;
const PIECE_LEN: u32 = 64 * 1024;
const NAME: &str = "clip.bin";

fn free_loopback() -> SocketAddr {
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind probe")
        .local_addr()
        .expect("addr")
        .port();
    SocketAddr::from(([127, 0, 0, 1], port))
}

fn payload() -> Vec<u8> {
    (0..FILE_LEN)
        .map(|i| (i.wrapping_mul(40_503) >> 5) as u8)
        .collect()
}

async fn wait_finished(engine: &Engine, hash: &str) -> Progress {
    let start = Instant::now();
    loop {
        let p = engine.progress(hash).expect("progress");
        if p.finished {
            return p;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "timed out: {p:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Create a torrent for `data` under `dir`, and return (torrent bytes, info hash).
async fn make_torrent(dir: &Path, data: &[u8]) -> (Vec<u8>, String) {
    let src = dir.join("source").join(NAME);
    std::fs::create_dir_all(src.parent().expect("parent")).expect("dir");
    std::fs::write(&src, data).expect("write");
    let created = librqbit::create_torrent(
        &src,
        librqbit::CreateTorrentOptions {
            name: Some(NAME),
            trackers: Vec::new(),
            piece_length: Some(PIECE_LEN),
        },
        &librqbit::spawn_utils::BlockingSpawner::new(1),
    )
    .await
    .expect("create torrent");
    let bytes = created.as_bytes().expect("serialize").to_vec();
    let hash = librqbit::torrent_from_bytes(&bytes)
        .expect("parse")
        .info_hash
        .as_string();
    (bytes, hash)
}

async fn engine_with_cache(dir: &Path, quota_bytes: u64) -> Engine {
    Engine::start(EngineConfig {
        output_dir: dir.join("downloads"),
        mse: MseMode::Enabled,
        listen: Some(free_loopback()),
        dht: false,
        lsd: false,
        upnp: false,
        utp: false,
        pex: true,
        webseed_enabled: true,
        proxy: None,
        stream: Some(StreamCacheConfig {
            cache_dir: dir.join("cache"),
            quota_bytes,
            grace_secs: 30,
        }),
    })
    .await
    .expect("start engine")
}

/// Attach a ledger and record the torrent in it, as the core facade does before streaming.
fn attach_ledger(engine: &Engine, dir: &Path, hash: &str) -> Arc<Db> {
    let db = Arc::new(Db::open_in_memory().expect("db"));
    engine
        .attach_stream_ledger(Arc::clone(&db))
        .expect("attach ledger");
    repo::insert_torrent(
        &db,
        &NewTorrent {
            id: "torrent-1".into(),
            info_hash_hex: hash.into(),
            name: NAME.into(),
            source_kind: "torrent_file".into(),
            save_dir: dir.join("cache").display().to_string(),
            run_mode: "stream_only".into(),
            state: "downloading".into(),
            total_bytes: FILE_LEN as i64,
            selected_bytes: FILE_LEN as i64,
            piece_count: FILE_LEN.div_ceil(PIECE_LEN as usize) as i64,
            piece_length_bytes: i64::from(PIECE_LEN),
            added_at_ms: 0,
        },
    )
    .expect("insert torrent");
    db
}

/// Put the verified data where a replay would find it, as a previous stream would have left it.
fn seed_cache(dir: &Path, hash: &str, data: &[u8]) {
    let folder = dir.join("cache").join("stream_tmp").join(hash);
    std::fs::create_dir_all(&folder).expect("cache dir");
    std::fs::write(folder.join(NAME), data).expect("seed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn warm_up_restores_priorities_and_quota_evicts_the_idle_file() {
    let dir = std::env::temp_dir().join(format!("alirin-streamonly-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let data = payload();
    let (torrent, hash) = make_torrent(&dir, &data).await;

    // A quota of one byte: once the stream closes, the file is over quota and gets evicted.
    // The engine clears stale stream-only files when it starts, so the cache is seeded after.
    let engine = engine_with_cache(&dir, 1).await;
    let db = attach_ledger(&engine, &dir, &hash);
    seed_cache(&dir, &hash, &data);
    let added = engine
        .add_stream_only_bytes(torrent, false)
        .await
        .expect("add stream-only");
    assert_eq!(added, hash);
    wait_finished(&engine, &hash).await;

    let before = engine.file_priorities(&hash).expect("priorities");
    let order_before = engine.is_sequential(&hash).expect("order");
    {
        let source = engine.open_file_source(&hash, 0).await.expect("source");
        let during = engine.file_priorities(&hash).expect("priorities");
        assert!(
            during[0] > 1,
            "warm-up raises the streamed file above the default"
        );
        assert!(engine.is_sequential(&hash).expect("order"));
        drop(source);
    }
    assert_eq!(
        engine.file_priorities(&hash).expect("priorities"),
        before,
        "the last close restores the priorities"
    );
    assert_eq!(engine.is_sequential(&hash).expect("order"), order_before);

    let removed = engine.sweep_stream_cache().await.expect("sweep");
    assert_eq!(removed, vec![hash.clone()]);
    assert!(engine.progress(&hash).is_err(), "torrent is gone");
    assert!(
        repo::list_stream_entries(&db).expect("entries").is_empty(),
        "the ledger forgets the cache rows"
    );
    assert!(
        repo::get_torrent_by_hash(&db, &hash)
            .expect("row")
            .is_none(),
        "the ledger forgets the torrent"
    );
    assert!(
        !dir.join("cache").join("stream_tmp").join(&hash).exists(),
        "stream-only files are deleted"
    );

    engine.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn open_stream_protects_files_and_keep_moves_them_into_downloads() {
    let dir = std::env::temp_dir().join(format!("alirin-keep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let data = payload();
    let (torrent, hash) = make_torrent(&dir, &data).await;

    let engine = engine_with_cache(&dir, 1).await;
    let db = attach_ledger(&engine, &dir, &hash);
    seed_cache(&dir, &hash, &data);
    engine
        .add_stream_only_bytes(torrent, false)
        .await
        .expect("add stream-only");
    wait_finished(&engine, &hash).await;

    let source = engine.open_file_source(&hash, 0).await.expect("source");
    let removed = engine.sweep_stream_cache().await.expect("sweep");
    assert!(removed.is_empty(), "an open stream is never removed");
    assert!(
        engine
            .keep_streamed_file(&hash, &dir.join("kept"))
            .await
            .is_err(),
        "keep is refused while a stream is open"
    );
    drop(source);

    let target = dir.join("kept");
    engine
        .keep_streamed_file(&hash, &target)
        .await
        .expect("keep");
    assert_eq!(
        std::fs::read(target.join(NAME)).expect("kept file"),
        data,
        "the kept file is byte for byte the streamed one"
    );
    let p = wait_finished(&engine, &hash).await;
    assert_eq!(p.progress_bytes, FILE_LEN as u64);
    let row = repo::get_torrent_by_hash(&db, &hash)
        .expect("row")
        .expect("torrent still in the ledger");
    assert_eq!(
        row.run_mode, "download",
        "keep turns the torrent into a download"
    );
    assert!(repo::list_stream_entries(&db).expect("entries").is_empty());
    let removed = engine.sweep_stream_cache().await.expect("sweep again");
    assert!(removed.is_empty(), "a kept torrent is never evicted");

    engine.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restart_restores_the_index_from_the_ledger_and_removes_orphans() {
    let dir = std::env::temp_dir().join(format!("alirin-restart-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let data = payload();
    let (torrent, hash) = make_torrent(&dir, &data).await;
    let db = Arc::new(Db::open_in_memory().expect("db"));

    // First run: stream once, so the cache index and the verified byte count are written.
    {
        let engine = engine_with_cache(&dir, 1 << 40).await;
        engine
            .attach_stream_ledger(Arc::clone(&db))
            .expect("attach");
        repo::insert_torrent(
            &db,
            &NewTorrent {
                id: "torrent-1".into(),
                info_hash_hex: hash.clone(),
                name: NAME.into(),
                source_kind: "torrent_file".into(),
                save_dir: dir.join("cache").display().to_string(),
                run_mode: "stream_only".into(),
                state: "downloading".into(),
                total_bytes: FILE_LEN as i64,
                selected_bytes: FILE_LEN as i64,
                piece_count: FILE_LEN.div_ceil(PIECE_LEN as usize) as i64,
                piece_length_bytes: i64::from(PIECE_LEN),
                added_at_ms: 0,
            },
        )
        .expect("insert");
        seed_cache(&dir, &hash, &data);
        engine
            .add_stream_only_bytes(torrent, false)
            .await
            .expect("add");
        wait_finished(&engine, &hash).await;
        drop(engine.open_file_source(&hash, 0).await.expect("source"));
        engine.shutdown().await;
    }
    let entries = repo::list_stream_entries(&db).expect("entries");
    assert_eq!(entries.len(), 1, "the stream is in the ledger");
    assert_eq!(entries[0].allocated_bytes, FILE_LEN as i64);

    // Stale folder from an earlier run that the ledger does not know.
    let orphan = dir.join("cache").join("stream_tmp").join("0000orphan");
    std::fs::create_dir_all(&orphan).expect("orphan");
    std::fs::write(orphan.join("x.bin"), b"stale").expect("orphan file");

    // Second run: the entry comes back, the orphan goes, and the file is still there.
    let engine = engine_with_cache(&dir, 1 << 40).await;
    let restored = engine
        .attach_stream_ledger(Arc::clone(&db))
        .expect("attach");
    assert_eq!(restored, 1);
    assert!(!orphan.exists(), "orphan folders are removed");
    assert!(
        dir.join("cache")
            .join("stream_tmp")
            .join(&hash)
            .join(NAME)
            .is_file(),
        "restored files stay on disk"
    );
    engine.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
