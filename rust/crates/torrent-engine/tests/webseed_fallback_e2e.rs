//! Engine-level web seed fallback (BAB 8, M2 item 5).
//!
//! A single-file torrent carries a `url-list` that points at a loopback HTTP server, and no peer
//! is connected. The engine must complete the file through the fallback, and the result must
//! match the source byte for byte. Runs only with the `loopback-test` feature and the patched
//! rqbit (`cfg(rqbit_patched)`), because the fallback stores pieces through the fork.
#![cfg(all(feature = "loopback-test", rqbit_patched))]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use torrent_engine::adapter::{Engine, EngineConfig};
use torrent_engine::policy::MseMode;

const NAME: &str = "payload.bin";
const PIECE_LEN: usize = 64 * 1024;
const FILE_LEN: usize = 4 * PIECE_LEN;

fn payload() -> Vec<u8> {
    (0..FILE_LEN)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8)
        .collect()
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .expect("bind probe")
        .local_addr()
        .expect("local addr")
        .port()
}

fn bencode_str(out: &mut Vec<u8>, s: &[u8]) {
    out.extend_from_slice(format!("{}:", s.len()).as_bytes());
    out.extend_from_slice(s);
}

/// A v1 single-file `.torrent` with `url-list` set to `url`. Keys are in sorted order.
fn torrent(data: &[u8], url: &str) -> Vec<u8> {
    let mut pieces = Vec::new();
    for chunk in data.chunks(PIECE_LEN) {
        pieces.extend_from_slice(&Sha1::digest(chunk));
    }
    let mut info = vec![b'd'];
    bencode_str(&mut info, b"length");
    info.extend_from_slice(format!("i{}e", data.len()).as_bytes());
    bencode_str(&mut info, b"name");
    bencode_str(&mut info, NAME.as_bytes());
    bencode_str(&mut info, b"piece length");
    info.extend_from_slice(format!("i{PIECE_LEN}e").as_bytes());
    bencode_str(&mut info, b"pieces");
    bencode_str(&mut info, &pieces);
    info.push(b'e');

    let mut out = vec![b'd'];
    bencode_str(&mut out, b"info");
    out.extend_from_slice(&info);
    bencode_str(&mut out, b"url-list");
    out.push(b'l');
    bencode_str(&mut out, url.as_bytes());
    out.push(b'e');
    out.push(b'e');
    out
}

/// Requests the mock server has answered. Zero means the fallback never reached it.
static HITS: AtomicUsize = AtomicUsize::new(0);

/// The `bytes=s-e` range of a request, when it has one.
fn requested_range(head: &str) -> Option<(usize, usize)> {
    let value = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("range")
            .then(|| value.trim().to_owned())
    })?;
    let (start, end) = value.strip_prefix("bytes=")?.split_once('-')?;
    Some((start.parse().ok()?, end.parse().ok()?))
}

/// Answer one request: `206` for a valid range, `200` with the whole file otherwise.
async fn answer(mut sock: tokio::net::TcpStream, data: Vec<u8>) {
    let mut head = Vec::new();
    let mut chunk = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        match sock.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => head.extend_from_slice(&chunk[..n]),
        }
        if head.len() > 16 * 1024 {
            return;
        }
    }
    HITS.fetch_add(1, Ordering::SeqCst);
    let head = String::from_utf8_lossy(&head).into_owned();
    let last = data.len() - 1;
    let (status, start, end) = match requested_range(&head) {
        Some((s, e)) if s <= e && e <= last => ("206 Partial Content", s, e),
        Some(_) => ("416 Range Not Satisfiable", 0, 0),
        None => ("200 OK", 0, last),
    };
    let body: &[u8] = if status.starts_with("416") {
        &[]
    } else {
        &data[start..=end]
    };
    let mut response = format!("HTTP/1.1 {status}\r\n");
    if status.starts_with("206") {
        response.push_str(&format!(
            "Content-Range: bytes {start}-{end}/{}\r\n",
            data.len()
        ));
    }
    response.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    let _ = sock.write_all(response.as_bytes()).await;
    let _ = sock.write_all(body).await;
    let _ = sock.shutdown().await;
}

/// Serve `data` over HTTP/1.1 on an ephemeral loopback port.
async fn serve(data: Vec<u8>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let port = listener.local_addr().expect("mock addr").port();
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            tokio::spawn(answer(sock, data.clone()));
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn engine_completes_a_torrent_from_its_url_list_web_seed() {
    let root = std::env::temp_dir().join(format!("alirin-webseed-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("output dir");

    let data = payload();
    let port = serve(data.clone()).await;
    let url = format!("http://127.0.0.1:{port}/{NAME}");
    let bytes = torrent(&data, &url);

    let listen = SocketAddr::from(([127, 0, 0, 1], free_port()));
    let engine = Engine::start(EngineConfig {
        output_dir: root.clone(),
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
    })
    .await
    .expect("start engine");

    let hash = engine
        .add_torrent_bytes(bytes, false)
        .await
        .expect("add torrent");

    // No peers exist, so every piece must come from the web seed after the stall window.
    let start = Instant::now();
    loop {
        let progress = engine.progress(&hash).expect("progress");
        if progress.finished {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "timed out waiting for the web seed fallback, last: {progress:?}, mock hits: {}",
            HITS.load(Ordering::SeqCst)
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let written = std::fs::read(root.join(NAME)).expect("read output file");
    assert_eq!(written.len(), data.len());
    assert!(written == data, "output differs from the source");
}
