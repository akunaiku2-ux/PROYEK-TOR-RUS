//! Fetch one piece from a BEP 19 web seed (BAB 8.4).
//!
//! The piece is split into file slices with [`piece_spans`]. Each slice is requested from the
//! file's URL after the SSRF guard has validated it. The connection is pinned to the addresses
//! that passed, so DNS cannot change the target. The assembled piece must match its SHA-1 hash,
//! otherwise nothing is returned. Redirects are not followed: a `3xx` is a failure, so a source
//! cannot move the request to another host.

use std::net::SocketAddr;

use sha1::{Digest, Sha1};
use torrent_http::client::Response;
use torrent_http::{HttpError, Net, Proxy};
use url::Url;

use crate::error::WebSeedError;
use crate::sources::{file_url, piece_spans};
use crate::ssrf_guard::{check_redirect, validate_and_pin_url};

/// One file of the torrent: its place in the byte stream and its path components.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentFile {
    pub offset: u64,
    pub len: u64,
    pub components: Vec<String>,
}

/// Everything needed to fetch and verify one piece.
#[derive(Debug, Clone)]
pub struct PieceJob<'a> {
    pub base: &'a Url,
    pub single_file: bool,
    pub files: &'a [TorrentFile],
    pub total: u64,
    pub piece_index: u64,
    pub piece_len: u64,
    pub expected_sha1: [u8; 20],
    /// Outbound proxy for the piece fetch (BAB 9.4). `None` connects directly.
    pub proxy: Option<torrent_http::Proxy>,
}

/// Fetch and verify one piece, validating every URL through the SSRF guard.
pub async fn fetch_piece(job: &PieceJob<'_>) -> Result<Vec<u8>, WebSeedError> {
    run(job, None).await
}

/// Shared body. `pinned_override` skips DNS and the public-address check for the first hop, so
/// the mock-server tests can reach loopback. Redirect hops are checked again with the same rule.
pub(crate) async fn run(
    job: &PieceJob<'_>,
    pinned_override: Option<Vec<SocketAddr>>,
) -> Result<Vec<u8>, WebSeedError> {
    let allow_private = pinned_override.is_some();
    let lens: Vec<(u64, u64)> = job.files.iter().map(|f| (f.offset, f.len)).collect();
    let spans = piece_spans(job.piece_index, job.piece_len, job.total, &lens);
    let mut out = Vec::with_capacity(usize::try_from(job.piece_len).unwrap_or(0));

    for span in spans {
        if span.len == 0 {
            continue;
        }
        let file = &job.files[span.file_index];
        let components: Vec<&str> = file.components.iter().map(String::as_str).collect();
        let raw = file_url(job.base, job.single_file, &components)?;
        let (url, addrs) = match &pinned_override {
            Some(addrs) => (raw, addrs.clone()),
            None => validate_and_pin_url(raw.as_str(), false).await?,
        };
        let start = span.file_offset;
        let end = start + span.len - 1;
        let bytes = get_range(url, addrs, start, end, job.proxy.as_ref(), allow_private).await?;
        out.extend_from_slice(&bytes);
    }

    let digest: [u8; 20] = Sha1::digest(&out).into();
    if digest != job.expected_sha1 {
        return Err(WebSeedError::HashMismatch(job.piece_index));
    }
    Ok(out)
}

/// Fetch bytes `start..=end` of one file. Anything but `206` with exactly that many bytes fails.
async fn get_range(
    url: Url,
    addrs: Vec<SocketAddr>,
    start: u64,
    end: u64,
    proxy: Option<&Proxy>,
    allow_private: bool,
) -> Result<Vec<u8>, WebSeedError> {
    let extra = [("Range", format!("bytes={start}-{end}"))];
    let resp = request_following(url, addrs, proxy, allow_private, &extra, usize::MAX).await?;
    match resp.status {
        206 => {}
        200 => return Err(WebSeedError::Transfer(HttpError::RangeIgnored)),
        other => return Err(WebSeedError::Transfer(HttpError::Status(other))),
    }
    let expected = end - start + 1;
    if resp.body.len() as u64 != expected {
        return Err(WebSeedError::Transfer(HttpError::ShortBody));
    }
    Ok(resp.body)
}

/// GET `first` and follow redirects by hand (BAB 8.3). Each hop is checked by the SSRF guard and
/// its addresses are pinned, and at most [`crate::ssrf_guard::MAX_REDIRECTS`] hops are followed.
/// Returns the last response whatever its status. `max_body` caps each response body.
pub(crate) async fn request_following(
    first: Url,
    first_addrs: Vec<SocketAddr>,
    proxy: Option<&Proxy>,
    allow_private: bool,
    extra: &[(&str, String)],
    max_body: usize,
) -> Result<Response, WebSeedError> {
    let mut url = first;
    let mut addrs = first_addrs;
    let mut hops = 0usize;
    loop {
        let net = Net {
            pinned: Some(addrs.clone()),
            proxy: proxy.cloned(),
            ..Net::default()
        };
        let resp = torrent_http::client::request_capped(&url, "GET", extra, &net, max_body).await?;
        if !matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            return Ok(resp);
        }
        let Some(location) = resp.header("Location") else {
            return Ok(resp);
        };
        let (next, next_addrs) = check_redirect(&url, location, hops, allow_private).await?;
        hops += 1;
        url = next;
        addrs = next_addrs;
    }
}

/// Fetch one piece through loopback mock servers. Only for the mock-server tests (feature
/// `loopback-test`). `addrs` are pinned for the first hop, and redirect hops may reach loopback.
#[cfg(feature = "loopback-test")]
pub async fn fetch_piece_loopback(
    job: &PieceJob<'_>,
    addrs: Vec<SocketAddr>,
) -> Result<Vec<u8>, WebSeedError> {
    run(job, Some(addrs)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Serve `files` by name, honouring a single `Range: bytes=s-e` header.
    async fn mock(files: Vec<(&'static str, Vec<u8>)>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let files = files.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 512];
                    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        match socket.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let head = String::from_utf8_lossy(&buf).into_owned();
                    let path = head
                        .split(' ')
                        .nth(1)
                        .unwrap_or("/")
                        .trim_start_matches('/')
                        .to_owned();
                    let range = head
                        .lines()
                        .find_map(|l| l.strip_prefix("Range: bytes="))
                        .and_then(|r| r.trim().split_once('-'))
                        .and_then(|(s, e)| s.parse::<usize>().ok().zip(e.parse::<usize>().ok()));
                    let Some((_, data)) = files.iter().find(|(name, _)| *name == path) else {
                        let _ = socket.write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await;
                        return;
                    };
                    let (status, body) = match range {
                        Some((s, e)) => ("206 Partial Content", data[s..=e].to_vec()),
                        None => ("200 OK", data.clone()),
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        port
    }

    /// Pin the test requests to the loopback mock server.
    fn pin(port: u16) -> Option<Vec<SocketAddr>> {
        Some(vec![SocketAddr::from(([127, 0, 0, 1], port))])
    }

    fn sha1_of(bytes: &[u8]) -> [u8; 20] {
        Sha1::digest(bytes).into()
    }

    fn two_files() -> (Vec<u8>, Vec<u8>, Vec<TorrentFile>) {
        let a: Vec<u8> = (0..10u8).collect();
        let b: Vec<u8> = (100..110u8).collect();
        let files = vec![
            TorrentFile {
                offset: 0,
                len: 10,
                components: vec!["a.bin".into()],
            },
            TorrentFile {
                offset: 10,
                len: 10,
                components: vec!["dir".into(), "b.bin".into()],
            },
        ];
        (a, b, files)
    }

    #[tokio::test]
    async fn piece_spanning_two_files_is_assembled_and_verified() {
        let (a, b, files) = two_files();
        let port = mock(vec![("a.bin", a.clone()), ("dir/b.bin", b.clone())]).await;
        let base = Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        // Piece 1 of size 8 covers bytes 8..16: a[8..10] then b[0..6].
        let mut expected = a[8..10].to_vec();
        expected.extend_from_slice(&b[0..6]);
        let job = PieceJob {
            base: &base,
            single_file: false,
            files: &files,
            total: 20,
            piece_index: 1,
            piece_len: 8,
            expected_sha1: sha1_of(&expected),
            proxy: None,
        };
        let got = run(&job, pin(port)).await.expect("piece");
        assert_eq!(got, expected);
    }

    #[tokio::test]
    async fn wrong_hash_returns_nothing() {
        let (a, b, files) = two_files();
        let port = mock(vec![("a.bin", a), ("dir/b.bin", b)]).await;
        let base = Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        let job = PieceJob {
            base: &base,
            single_file: false,
            files: &files,
            total: 20,
            piece_index: 0,
            piece_len: 8,
            expected_sha1: [0u8; 20],
            proxy: None,
        };
        let err = run(&job, pin(port)).await.expect_err("hash must fail");
        assert!(matches!(err, WebSeedError::HashMismatch(0)));
    }

    #[tokio::test]
    async fn missing_file_is_a_hard_failure() {
        let (_a, _b, files) = two_files();
        let port = mock(vec![]).await;
        let base = Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        let job = PieceJob {
            base: &base,
            single_file: false,
            files: &files,
            total: 20,
            piece_index: 0,
            piece_len: 8,
            expected_sha1: [0u8; 20],
            proxy: None,
        };
        let err = run(&job, pin(port)).await.expect_err("404");
        assert!(err.is_hard_failure(), "{err}");
    }

    #[tokio::test]
    async fn guard_refuses_loopback_without_override() {
        let (_a, _b, files) = two_files();
        let base = Url::parse("http://127.0.0.1:9/").unwrap();
        let job = PieceJob {
            base: &base,
            single_file: false,
            files: &files,
            total: 20,
            piece_index: 0,
            piece_len: 8,
            expected_sha1: [0u8; 20],
            proxy: None,
        };
        let err = fetch_piece(&job)
            .await
            .expect_err("loopback must be refused");
        assert!(matches!(err, WebSeedError::SsrfBlockedIp(_)), "{err}");
    }
}
