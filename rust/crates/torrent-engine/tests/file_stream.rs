//! Stream a file of a seeded torrent through the engine adapter and the stream reader (BAB 10.3).
//! The data is already on disk, so the torrent verifies and reads come from the local pieces.

use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::time::{Duration, Instant};

use torrent_engine::adapter::{Engine, EngineConfig, Progress};
use torrent_engine::policy::MseMode;
use torrent_stream::reader::{READ_MIN_BYTES, SeekGate, StreamReader};

const FILE_LEN: usize = 1024 * 1024 + 4321;
const PIECE_LEN: u32 = 64 * 1024;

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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stream_reader_returns_the_exact_bytes_of_a_torrent_file() {
    let dir = std::env::temp_dir().join(format!("alirin-filestream-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let data = payload();
    let file = dir.join("clip.bin");
    std::fs::write(&file, &data).expect("write");

    let created = librqbit::create_torrent(
        &file,
        librqbit::CreateTorrentOptions {
            name: Some("clip.bin"),
            trackers: Vec::new(),
            piece_length: Some(PIECE_LEN),
        },
        &librqbit::spawn_utils::BlockingSpawner::new(1),
    )
    .await
    .expect("create torrent");
    let torrent = created.as_bytes().expect("serialize").to_vec();

    let engine = Engine::start(EngineConfig {
        output_dir: dir.clone(),
        mse: MseMode::Enabled,
        listen: Some(free_loopback()),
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
    .expect("start engine");
    let hash = engine
        .add_existing_torrent_bytes(torrent, Vec::new(), false)
        .await
        .expect("add");
    wait_finished(&engine, &hash).await;

    let source = engine.open_file_source(&hash, 0).await.expect("source");
    assert!(
        engine.is_sequential(&hash).expect("order"),
        "streaming must request pieces in order"
    );
    let gate = Arc::new(SeekGate::default());
    let mut reader = StreamReader::new(Arc::new(source), FILE_LEN as u64, gate);

    let mut out = Vec::with_capacity(FILE_LEN);
    loop {
        let chunk = reader.read_chunk(READ_MIN_BYTES).await.expect("read");
        if chunk.is_empty() {
            break;
        }
        out.extend_from_slice(&chunk);
    }
    assert_eq!(
        out, data,
        "streamed bytes must match the file byte for byte"
    );

    // Seek into the middle of the file and read a few bytes.
    // Reads are clamped to 64 KiB..256 KiB (BAB 10.3), so a 1000-byte request still gets 64 KiB.
    reader.seek(700_000);
    let chunk = reader.read_chunk(1000).await.expect("seek read");
    assert_eq!(chunk.len(), READ_MIN_BYTES.min(FILE_LEN - 700_000));
    assert_eq!(chunk, data[700_000..700_000 + chunk.len()]);

    engine.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
