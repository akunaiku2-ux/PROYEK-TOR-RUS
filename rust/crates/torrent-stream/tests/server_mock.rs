//! Integration tests for the loopback stream server, over real TCP on 127.0.0.1.

use std::path::PathBuf;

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
