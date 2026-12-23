//! Integration tests for the loopback stream server, over real TCP on 127.0.0.1.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use torrent_stream::StreamServer;

const LEN: usize = 10_000;

fn write_fixture(name: &str) -> (PathBuf, Vec<u8>) {
    let dir = std::env::temp_dir().join(format!("alirin-stream-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join(name);
    let data: Vec<u8> = (0..LEN).map(|i| (i % 251) as u8).collect();
    std::fs::write(&path, &data).expect("write");
    (path, data)
}

/// Split a grant URL into (token, request target).
fn token_and_target(url: &str) -> (String, String) {
    let after_scheme = url.split_once("//").expect("scheme").1;
    let path = after_scheme.split_once('/').expect("path").1;
    let token = path.split('/').next().expect("token").to_owned();
    (token, format!("/{path}"))
}

async fn raw(addr: std::net::SocketAddr, request: &str) -> (String, Vec<u8>) {
    let mut socket = TcpStream::connect(addr).await.expect("connect");
    socket.write_all(request.as_bytes()).await.expect("write");
    // Half-close: the server finishes the response and then sees EOF, so read_to_end returns.
    socket.shutdown().await.expect("half-close");
    let mut out = Vec::new();
    socket.read_to_end(&mut out).await.expect("read");
    let split = out
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("head end");
    (
        String::from_utf8_lossy(&out[..split]).into_owned(),
        out[split + 4..].to_vec(),
    )
}

fn header(head: &str, name: &str) -> Option<String> {
    head.lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(n, _)| n.trim().eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim().to_owned())
}

fn get(target: &str, range: Option<&str>) -> String {
    let range_line = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
    format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n{range_line}\r\n")
}

/// A piece source over bytes in memory, standing in for a live torrent.
struct MemSource(Vec<u8>);

impl torrent_stream::reader::PieceSource for MemSource {
    fn read_at(
        &self,
        offset: u64,
        len: usize,
    ) -> impl Future<Output = Result<Vec<u8>, torrent_stream::reader::ReadError>> + Send {
        let start = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(self.0.len());
        let end = start.saturating_add(len).min(self.0.len());
        std::future::ready(Ok(self.0[start..end].to_vec()))
    }
}

/// Read one response from a connection that stays open, using Content-Length to find its end.
async fn read_one_response(socket: &mut TcpStream) -> (String, Vec<u8>) {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let byte = socket.read_u8().await.expect("head byte");
        head.push(byte);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let len: usize = header(&head, "Content-Length")
        .expect("length")
        .parse()
        .expect("number");
    let mut body = vec![0u8; len];
    socket.read_exact(&mut body).await.expect("body");
    (head, body)
}

#[tokio::test]
async fn piece_backed_grant_serves_full_and_ranged_bytes() {
    let data: Vec<u8> = (0..300_000u32).map(|i| (i % 253) as u8).collect();
    let server = StreamServer::start().await.expect("start");
    let source = Arc::new(MemSource(data.clone()));
    let url = server
        .grant_internal_pieces("Show.S01E01.mkv", 300_000, source, "p1")
        .expect("grant");
    let (_, target) = token_and_target(&url);

    let (head, body) = raw(server.local_addr(), &get(&target, None)).await;
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert_eq!(
        header(&head, "Content-Type").as_deref(),
        Some("video/x-matroska")
    );
    assert_eq!(body, data);

    let req = get(&target, Some("bytes=1000-1999"));
    let (head, body) = raw(server.local_addr(), &req).await;
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert_eq!(
        header(&head, "Content-Range").as_deref(),
        Some("bytes 1000-1999/300000")
    );
    assert_eq!(body, data[1000..2000]);

    // A small range is cut to its length even though the reader reads at least 64 KiB.
    let req = get(&target, Some("bytes=-500"));
    let (_, body) = raw(server.local_addr(), &req).await;
    assert_eq!(body, data[data.len() - 500..]);

    let (head, _) = raw(server.local_addr(), &get(&target, Some("bytes=300000-"))).await;
    assert!(head.starts_with("HTTP/1.1 416"), "{head}");
}

#[tokio::test]
async fn keep_alive_serves_two_requests_on_one_connection() {
    let (path, data) = write_fixture("keepalive.mp4");
    let server = StreamServer::start().await.expect("start");
    let url = server.grant_internal(&path, "ka").expect("grant");
    let (_, target) = token_and_target(&url);

    let mut socket = TcpStream::connect(server.local_addr())
        .await
        .expect("connect");
    // HTTP/1.1 defaults to keep-alive, so no Connection header is sent.
    let first = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=0-9\r\n\r\n");
    socket.write_all(first.as_bytes()).await.expect("write 1");
    let (head, body) = read_one_response(&mut socket).await;
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert_eq!(header(&head, "Connection").as_deref(), Some("keep-alive"));
    assert_eq!(body, data[..10]);

    let second = format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    socket.write_all(second.as_bytes()).await.expect("write 2");
    let (head, body) = read_one_response(&mut socket).await;
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert_eq!(header(&head, "Connection").as_deref(), Some("close"));
    assert_eq!(body, data);

    // The server closes after a `close` request.
    let mut rest = Vec::new();
    socket.read_to_end(&mut rest).await.expect("eof");
    assert!(rest.is_empty());
}

#[tokio::test]
async fn full_get_returns_whole_file_with_security_headers() {
    let (path, data) = write_fixture("full.mp4");
    let server = StreamServer::start().await.expect("start");
    let url = server.grant_internal(&path, "s1").expect("grant");
    let (_, target) = token_and_target(&url);
    let (head, body) = raw(server.local_addr(), &get(&target, None)).await;
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert_eq!(header(&head, "Content-Length").as_deref(), Some("10000"));
    assert_eq!(header(&head, "Content-Type").as_deref(), Some("video/mp4"));
    assert_eq!(header(&head, "Cache-Control").as_deref(), Some("no-store"));
    assert_eq!(
        header(&head, "X-Content-Type-Options").as_deref(),
        Some("nosniff")
    );
    assert_eq!(body, data);
}

#[tokio::test]
async fn closed_range_returns_206_with_content_range() {
    let (path, data) = write_fixture("closed.mkv");
    let server = StreamServer::start().await.expect("start");
    let url = server.grant_internal(&path, "s2").expect("grant");
    let (_, target) = token_and_target(&url);
    let (head, body) = raw(server.local_addr(), &get(&target, Some("bytes=0-99"))).await;
    assert!(head.starts_with("HTTP/1.1 206 Partial Content"), "{head}");
    assert_eq!(
        header(&head, "Content-Range").as_deref(),
        Some("bytes 0-99/10000")
    );
    assert_eq!(header(&head, "Content-Length").as_deref(), Some("100"));
    assert_eq!(body, data[..100]);
}

#[tokio::test]
async fn suffix_range_reads_the_tail_for_container_indexes() {
    let (path, data) = write_fixture("tail.mkv");
    let server = StreamServer::start().await.expect("start");
    let url = server.grant_internal(&path, "s3").expect("grant");
    let (_, target) = token_and_target(&url);
    let (head, body) = raw(server.local_addr(), &get(&target, Some("bytes=-10"))).await;
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert_eq!(
        header(&head, "Content-Range").as_deref(),
        Some("bytes 9990-9999/10000")
    );
    assert_eq!(body, data[LEN - 10..]);
}

#[tokio::test]
async fn unsatisfiable_range_is_416_with_total() {
    let (path, _) = write_fixture("unsat.mp4");
    let server = StreamServer::start().await.expect("start");
    let url = server.grant_internal(&path, "s4").expect("grant");
    let (_, target) = token_and_target(&url);
    let (head, body) = raw(server.local_addr(), &get(&target, Some("bytes=20000-"))).await;
    assert!(head.starts_with("HTTP/1.1 416"), "{head}");
    assert_eq!(
        header(&head, "Content-Range").as_deref(),
        Some("bytes */10000")
    );
    assert!(body.is_empty());
}

#[tokio::test]
async fn head_returns_headers_and_no_body() {
    let (path, _) = write_fixture("head.webm");
    let server = StreamServer::start().await.expect("start");
    let url = server.grant_internal(&path, "s5").expect("grant");
    let (_, target) = token_and_target(&url);
    let request = format!("HEAD {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    let (head, body) = raw(server.local_addr(), &request).await;
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert_eq!(header(&head, "Content-Length").as_deref(), Some("10000"));
    assert_eq!(header(&head, "Content-Type").as_deref(), Some("video/webm"));
    assert!(body.is_empty());
}

#[tokio::test]
async fn wrong_token_is_404_and_revoked_token_is_404() {
    let (path, _) = write_fixture("revoke.mp3");
    let server = StreamServer::start().await.expect("start");
    let url = server.grant_external(&path, Some(900)).expect("grant");
    let (token, target) = token_and_target(&url);

    let bogus = format!("/{}/x.mp3", "0".repeat(32));
    let (head, _) = raw(server.local_addr(), &get(&bogus, None)).await;
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");

    let (head, _) = raw(server.local_addr(), &get(&target, None)).await;
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");

    assert!(server.revoke(&token));
    let (head, _) = raw(server.local_addr(), &get(&target, None)).await;
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");
}

#[tokio::test]
async fn closing_a_session_revokes_its_internal_grants() {
    let (path, _) = write_fixture("session.flac");
    let server = StreamServer::start().await.expect("start");
    let url = server.grant_internal(&path, "player-1").expect("grant");
    let (_, target) = token_and_target(&url);
    server.close_session("player-1");
    let (head, _) = raw(server.local_addr(), &get(&target, None)).await;
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");
}

#[tokio::test]
async fn post_is_refused_with_405() {
    let (path, _) = write_fixture("post.srt");
    let server = StreamServer::start().await.expect("start");
    let url = server.grant_internal(&path, "s6").expect("grant");
    let (_, target) = token_and_target(&url);
    let request = format!("POST {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n");
    let (head, _) = raw(server.local_addr(), &request).await;
    assert!(head.starts_with("HTTP/1.1 405"), "{head}");
}

#[tokio::test]
async fn server_binds_only_to_loopback() {
    let server = StreamServer::start().await.expect("start");
    assert!(server.local_addr().ip().is_loopback());
    assert!(server.local_addr().ip().is_ipv4());
}

#[tokio::test]
async fn subtitle_endpoint_serves_srt_as_webvtt_and_limits_streams() {
    let dir = std::env::temp_dir().join(format!("alirin-sub-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Subs")).expect("dir");
    let video = dir.join("Movie.2026.mkv");
    std::fs::write(&video, b"not really a video").expect("video");
    std::fs::write(
        dir.join("Movie.2026.id.srt"),
        "1\r\n00:00:01,000 --> 00:00:02,500\r\nHalo\r\n",
    )
    .expect("srt");
    std::fs::write(dir.join("Subs").join("Other.ass"), "[Script Info]\n").expect("ass");

    let server = StreamServer::start().await.expect("server");
    let url = server.grant_internal(&video, "s1").expect("grant");
    let (_, target) = token_and_target(&url);
    let token = target
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap()
        .to_owned();

    // The list order is the endpoint index: the prefix-matching .srt comes first.
    let list = server.subtitles_for(&video);
    assert_eq!(list[0].path, "Movie.2026.id.srt");
    assert_eq!(list[0].language, Some("id"));

    let req = format!("GET /{token}/sub/0/Movie.2026.id.srt HTTP/1.1\r\nHost: x\r\n\r\n");
    let (head, body) = raw(server.local_addr(), &req).await;
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert_eq!(
        header(&head, "Content-Type").as_deref(),
        Some("text/vtt; charset=utf-8")
    );
    let text = String::from_utf8(body).expect("utf8");
    assert!(text.starts_with("WEBVTT\n\n"));
    assert!(text.contains("00:00:01.000 --> 00:00:02.500"));

    let missing = format!("GET /{token}/sub/9/none.srt HTTP/1.1\r\nHost: x\r\n\r\n");
    let (head, _) = raw(server.local_addr(), &missing).await;
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");

    // A subtitle request with a wrong token is refused like any other.
    let forged = "GET /00000000000000000000000000000000/sub/0/a.srt HTTP/1.1\r\nHost: x\r\n\r\n";
    let (head, _) = raw(server.local_addr(), forged).await;
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn piece_backed_subtitles_are_read_through_the_source() {
    let srt = b"1\r\n00:00:01,000 --> 00:00:02,500\r\nHalo\r\n".to_vec();
    let files = vec![torrent_stream::reader::PieceFile {
        path: "Subs/Movie.en.srt".to_owned(),
        total: srt.len() as u64,
        source: Arc::new(MemSource(srt)),
    }];
    let server = StreamServer::start().await.expect("start");
    let url = server
        .grant_pieces_with_files(
            "Movie.mkv",
            1000,
            Arc::new(MemSource(vec![7u8; 1000])),
            files,
            torrent_stream::token::Kind::Internal {
                session_id: "subs".to_owned(),
            },
        )
        .expect("grant");
    let (_, target) = token_and_target(&url);
    let token = target
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or("")
        .to_owned();

    let req = format!("GET /{token}/sub/0/Subs/Movie.en.srt HTTP/1.1\r\nHost: x\r\n\r\n");
    let (head, body) = raw(server.local_addr(), &req).await;
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert_eq!(
        header(&head, "Content-Type").as_deref(),
        Some("text/vtt; charset=utf-8")
    );
    let text = String::from_utf8(body).expect("utf8");
    assert!(text.starts_with("WEBVTT"));
    assert!(text.contains("00:00:01.000 --> 00:00:02.500"));

    let missing = format!("GET /{token}/sub/5/none.srt HTTP/1.1\r\nHost: x\r\n\r\n");
    let (head, _) = raw(server.local_addr(), &missing).await;
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");

    // The video itself still streams from the same grant.
    let video = format!("GET /{token}/Movie.mkv HTTP/1.1\r\nHost: x\r\nRange: bytes=0-9\r\n\r\n");
    let (head, body) = raw(server.local_addr(), &video).await;
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert_eq!(body, vec![7u8; 10]);
}
