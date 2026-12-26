//! Playback URL for a torrent file (BAB 10.3 through the facade's `open_stream`): the bytes an
//! HTTP GET on the granted URL returns must equal the file on disk.

use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use torrent_engine::adapter::{Engine, EngineConfig, Progress};
use torrent_engine::policy::MseMode;
use torrent_stream::StreamServer;

const FILE_LEN: usize = 512 * 1024 + 777;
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

/// Plain HTTP/1.1 GET on a loopback URL. Returns the body.
async fn get_body(url: &str) -> (u16, Vec<u8>) {
    let rest = url.strip_prefix("http://").expect("http url");
    let (authority, path) = rest.split_once('/').expect("path");
    let mut socket = TcpStream::connect(authority).await.expect("connect");
    let request = format!("GET /{path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n\r\n");
    socket.write_all(request.as_bytes()).await.expect("write");
    let mut raw = Vec::new();
    tokio::time::timeout(Duration::from_secs(60), socket.read_to_end(&mut raw))
        .await
        .expect("response in time")
        .expect("read");
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("header end");
    let status_line = String::from_utf8_lossy(&raw[..split]).into_owned();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .expect("status");
    (status, raw[split + 4..].to_vec())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn granted_url_returns_the_exact_bytes_of_a_torrent_file() {
    let dir = std::env::temp_dir().join(format!("alirin-streamgrant-{}", std::process::id()));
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

    let (name, total) = engine.file_info(&hash, 0).expect("file info");
    assert_eq!(name, "clip.bin");
    assert_eq!(total, FILE_LEN as u64);
    assert!(engine.file_info(&hash, 9).is_err());

    let server = StreamServer::start().await.expect("stream server");
    let source = engine.open_file_source(&hash, 0).await.expect("source");
    let url = server
        .grant_internal_pieces(&name, total, Arc::new(source), "test-session")
        .expect("grant");

    let (status, body) = get_body(&url).await;
    assert_eq!(status, 200);
    assert_eq!(body, data, "granted URL must serve the file byte for byte");

    server.close_session("test-session");
    engine.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
