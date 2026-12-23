//! Mock-server tests for web seed fetches (BAB 8, BAB 16 mock-server suite).
//!
//! Each test starts a small HTTP/1.1 server on 127.0.0.1. Requests reach loopback only through
//! `fetch_piece_loopback` and `fetch_torrent_file_loopback` (feature `loopback-test`). The public
//! `fetch_piece` is checked against loopback too, and it must refuse.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use torrent_http::{HttpError, Proxy};
use torrent_webseed::{
    PieceJob, TorrentFile, WebSeedError, fetch_piece, fetch_piece_loopback,
    fetch_torrent_file_loopback,
};
use url::Url;

#[derive(Clone)]
enum Route {
    /// Serves byte ranges with `206`, or the whole file without a Range header.
    File(Vec<u8>),
    /// Answers `302` to the given location.
    Redirect(String),
    /// Answers the given status with no body.
    Status(u16),
    /// Ignores Range and answers `200` with the whole file.
    IgnoreRange(Vec<u8>),
    /// Answers `200` with this body for any Range or none.
    Body(Vec<u8>),
}

struct Site {
    routes: HashMap<String, Route>,
    requests: Mutex<Vec<String>>,
}

/// Start a server with the given routes. Returns its port and the shared request log, which
/// holds the request line of every request in arrival order.
async fn start(routes: Vec<(&str, Route)>) -> (u16, Arc<Site>) {
    let site = Arc::new(Site {
        routes: routes
            .into_iter()
            .map(|(path, route)| (path.to_owned(), route))
            .collect(),
        requests: Mutex::new(Vec::new()),
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let shared = Arc::clone(&site);
    tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                break;
            };
            let site = Arc::clone(&shared);
            tokio::spawn(async move {
                let _ = handle(socket, site).await;
            });
        }
    });
    (port, site)
}

async fn read_head(socket: &mut TcpStream) -> std::io::Result<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 512];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = socket.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn parse_range(value: &str) -> Option<(usize, usize)> {
    let (start, end) = value.trim().split_once('-')?;
    Some((start.parse().ok()?, end.parse().ok()?))
}

async fn handle(mut socket: TcpStream, site: Arc<Site>) -> std::io::Result<()> {
    let head = read_head(&mut socket).await?;
    let request_line = head.lines().next().unwrap_or_default().to_owned();
    site.requests
        .lock()
        .expect("request log")
        .push(request_line.clone());

    // Through a proxy the target is absolute-form: take the path from it.
    let target = request_line.split(' ').nth(1).unwrap_or("/").to_owned();
    let path = if target.starts_with("http://") {
        Url::parse(&target)
            .map(|u| u.path().to_owned())
            .unwrap_or_else(|_| "/".to_owned())
    } else {
        target.split('?').next().unwrap_or("/").to_owned()
    };
    let range = head
        .lines()
        .find_map(|l| l.strip_prefix("Range: bytes="))
        .and_then(parse_range);

    let response = match site.routes.get(&path) {
        None => respond(404, &[], &[]),
        Some(Route::Status(code)) => respond(*code, &[], &[]),
        Some(Route::Redirect(to)) => respond(302, &[("Location", to.as_str())], &[]),
        Some(Route::IgnoreRange(data)) | Some(Route::Body(data)) => respond(200, &[], data),
        Some(Route::File(data)) => match range {
            Some((start, end)) if start <= end && end < data.len() => {
                let content_range = format!("bytes {start}-{end}/{}", data.len());
                respond(
                    206,
                    &[("Content-Range", content_range.as_str())],
                    &data[start..=end],
                )
            }
            Some(_) => respond(416, &[], &[]),
            None => respond(200, &[], data),
        },
    };
    socket.write_all(&response).await?;
    socket.shutdown().await
}

fn respond(status: u16, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        reason(status),
        body.len()
    );
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let mut out = head.into_bytes();
    out.extend_from_slice(body);
    out
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        302 => "Found",
        404 => "Not Found",
        416 => "Range Not Satisfiable",
        500 => "Internal Server Error",
        _ => "Status",
    }
}

fn loopback(port: u16) -> Vec<SocketAddr> {
    vec![SocketAddr::from(([127, 0, 0, 1], port))]
}

fn sha1(bytes: &[u8]) -> [u8; 20] {
    Sha1::digest(bytes).into()
}

fn file(offset: u64, len: u64, components: &[&str]) -> TorrentFile {
    TorrentFile {
        offset,
        len,
        components: components.iter().map(|c| (*c).to_owned()).collect(),
    }
}

/// A job for piece `piece` of a torrent of `total` bytes in pieces of `piece_len`.
fn job<'a>(
    base: &'a Url,
    files: &'a [TorrentFile],
    single_file: bool,
    total: u64,
    piece: u64,
    piece_len: u64,
    expected: [u8; 20],
) -> PieceJob<'a> {
    PieceJob {
        base,
        single_file,
        files,
        total,
        piece_index: piece,
        piece_len,
        expected_sha1: expected,
        proxy: None,
    }
}

fn payload(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 7 % 251) as u8).collect()
}

#[tokio::test]
async fn single_file_last_piece_is_fetched_and_verified() {
    let data = payload(100);
    let (port, _site) = start(vec![("/movie.bin", Route::File(data.clone()))]).await;
    let base = Url::parse(&format!("http://127.0.0.1:{port}/movie.bin")).expect("url");
    let files = [file(0, 100, &["movie.bin"])];
    // Pieces of 40: the last one holds bytes 80..100.
    let job = job(&base, &files, true, 100, 2, 40, sha1(&data[80..100]));
    let got = fetch_piece_loopback(&job, loopback(port))
        .await
        .expect("piece");
    assert_eq!(got, data[80..100]);
}

#[tokio::test]
async fn piece_spanning_two_files_is_assembled_in_order() {
    let a = payload(30);
    let b: Vec<u8> = payload(70).into_iter().map(|x| x.wrapping_add(1)).collect();
    let (port, _site) = start(vec![
        ("/dir/a.bin", Route::File(a.clone())),
        ("/dir/b.bin", Route::File(b.clone())),
    ])
    .await;
    let base = Url::parse(&format!("http://127.0.0.1:{port}/dir/")).expect("url");
    let files = [file(0, 30, &["a.bin"]), file(30, 70, &["b.bin"])];
    let mut expected = a.clone();
    expected.extend_from_slice(&b[..10]);
    let job = job(&base, &files, false, 100, 0, 40, sha1(&expected));
    let got = fetch_piece_loopback(&job, loopback(port))
        .await
        .expect("piece");
    assert_eq!(got, expected);
}

#[tokio::test]
async fn wrong_hash_returns_nothing() {
    let data = payload(100);
    let (port, _site) = start(vec![("/movie.bin", Route::File(data))]).await;
    let base = Url::parse(&format!("http://127.0.0.1:{port}/movie.bin")).expect("url");
    let files = [file(0, 100, &["movie.bin"])];
    let job = job(&base, &files, true, 100, 0, 40, [0u8; 20]);
    let err = fetch_piece_loopback(&job, loopback(port))
        .await
        .expect_err("hash must fail");
    assert!(matches!(err, WebSeedError::HashMismatch(0)), "{err}");
}

#[tokio::test]
async fn not_found_is_a_hard_failure() {
    let (port, _site) = start(vec![]).await;
    let base = Url::parse(&format!("http://127.0.0.1:{port}/missing.bin")).expect("url");
    let files = [file(0, 100, &["missing.bin"])];
    let job = job(&base, &files, true, 100, 0, 40, [0u8; 20]);
    let err = fetch_piece_loopback(&job, loopback(port))
        .await
        .expect_err("404");
    assert!(
        err.is_hard_failure(),
        "404 starts a cooldown at once: {err}"
    );
}

#[tokio::test]
async fn server_error_is_a_soft_failure() {
    let (port, _site) = start(vec![("/movie.bin", Route::Status(500))]).await;
    let base = Url::parse(&format!("http://127.0.0.1:{port}/movie.bin")).expect("url");
    let files = [file(0, 100, &["movie.bin"])];
    let job = job(&base, &files, true, 100, 0, 40, [0u8; 20]);
    let err = fetch_piece_loopback(&job, loopback(port))
        .await
        .expect_err("500");
    assert!(
        !err.is_hard_failure(),
        "500 counts toward three failures: {err}"
    );
}

#[tokio::test]
async fn redirect_is_followed_by_hand_and_the_piece_is_verified() {
    let data = payload(100);
    let (port, site) = start(vec![
        ("/moved.bin", Route::Redirect("/movie.bin".to_owned())),
        ("/movie.bin", Route::File(data.clone())),
    ])
    .await;
    let base = Url::parse(&format!("http://127.0.0.1:{port}/moved.bin")).expect("url");
    let files = [file(0, 100, &["moved.bin"])];
    let job = job(&base, &files, true, 100, 1, 40, sha1(&data[40..80]));
    let got = fetch_piece_loopback(&job, loopback(port))
        .await
        .expect("piece");
    assert_eq!(got, data[40..80]);
    let requests = site.requests.lock().expect("log");
    assert_eq!(requests.len(), 2, "one request per hop: {requests:?}");
    assert!(requests[1].starts_with("GET /movie.bin "), "{requests:?}");
}

#[tokio::test]
async fn redirect_chain_stops_after_five_hops() {
    let (port, site) = start(vec![("/loop", Route::Redirect("/loop".to_owned()))]).await;
    let base = Url::parse(&format!("http://127.0.0.1:{port}/loop")).expect("url");
    let files = [file(0, 100, &["loop"])];
    let job = job(&base, &files, true, 100, 0, 40, [0u8; 20]);
    let err = fetch_piece_loopback(&job, loopback(port))
        .await
        .expect_err("loop");
    assert!(matches!(err, WebSeedError::TooManyRedirects), "{err}");
    // The first request plus five followed hops.
    assert_eq!(site.requests.lock().expect("log").len(), 6);
}

#[tokio::test]
async fn server_that_ignores_range_is_refused() {
    let data = payload(100);
    let (port, _site) = start(vec![("/movie.bin", Route::IgnoreRange(data))]).await;
    let base = Url::parse(&format!("http://127.0.0.1:{port}/movie.bin")).expect("url");
    let files = [file(0, 100, &["movie.bin"])];
    let job = job(&base, &files, true, 100, 0, 40, [0u8; 20]);
    let err = fetch_piece_loopback(&job, loopback(port))
        .await
        .expect_err("200 to a ranged request");
    assert!(
        matches!(err, WebSeedError::Transfer(HttpError::RangeIgnored)),
        "{err}"
    );
}

#[tokio::test]
async fn http_proxy_receives_the_absolute_form_request() {
    let data = payload(100);
    // The mock plays the proxy. Its log shows the absolute-form target it received.
    let (port, site) = start(vec![("/file.bin", Route::File(data.clone()))]).await;
    let base = Url::parse("http://origin.example/file.bin").expect("url");
    let files = [file(0, 100, &["file.bin"])];
    let mut job = job(&base, &files, true, 100, 0, 40, sha1(&data[..40]));
    job.proxy = Some(Proxy::parse(&format!("http://127.0.0.1:{port}")).expect("proxy"));
    let got = fetch_piece_loopback(&job, loopback(port))
        .await
        .expect("piece through proxy");
    assert_eq!(got, data[..40]);
    let requests = site.requests.lock().expect("log");
    assert!(
        requests[0].starts_with("GET http://origin.example/file.bin "),
        "{requests:?}"
    );
}

#[tokio::test]
async fn public_entry_point_refuses_loopback() {
    let base = Url::parse("http://127.0.0.1:9/movie.bin").expect("url");
    let files = [file(0, 100, &["movie.bin"])];
    let job = job(&base, &files, true, 100, 0, 40, [0u8; 20]);
    let err = fetch_piece(&job)
        .await
        .expect_err("loopback must be refused");
    assert!(matches!(err, WebSeedError::SsrfBlockedIp(_)), "{err}");
}

#[tokio::test]
async fn small_torrent_file_is_accepted_and_large_one_is_capped() {
    let (port, _site) = start(vec![
        ("/small.torrent", Route::Body(vec![1u8; 100])),
        ("/big.torrent", Route::Body(vec![2u8; 200 * 1024])),
    ])
    .await;
    let small = fetch_torrent_file_loopback(
        &format!("http://127.0.0.1:{port}/small.torrent"),
        None,
        1024,
    )
    .await
    .expect("small");
    assert_eq!(small.len(), 100);

    let err =
        fetch_torrent_file_loopback(&format!("http://127.0.0.1:{port}/big.torrent"), None, 1024)
            .await
            .expect_err("over the cap");
    assert!(
        matches!(err, WebSeedError::Transfer(HttpError::TooLarge(_))),
        "{err}"
    );
}
