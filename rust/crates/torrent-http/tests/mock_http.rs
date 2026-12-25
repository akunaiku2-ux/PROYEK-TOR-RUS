//! Integration tests against a mock HTTP/1.1 server on 127.0.0.1 (BAB 16 mock-server suite).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use torrent_http::download::{Outcome, PauseFlag, Resume, download_resumable};
use torrent_http::{HttpError, Options, download, probe};
use url::Url;

#[derive(Clone)]
struct Mock {
    body: Arc<Vec<u8>>,
    disposition: Option<String>,
    /// Number of GET requests to answer with 503 before serving normally.
    fail_gets: Arc<AtomicUsize>,
}

async fn start(mock: Mock) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                break;
            };
            let mock = mock.clone();
            tokio::spawn(async move {
                let _ = handle(socket, mock).await;
            });
        }
    });
    port
}

async fn read_head(socket: &mut TcpStream) -> std::io::Result<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 512];
    loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            return Ok(String::from_utf8_lossy(&buf[..pos]).into_owned());
        }
        let n = socket.read(&mut chunk).await?;
        if n == 0 {
            return Ok(String::from_utf8_lossy(&buf).into_owned());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

async fn respond(
    socket: &mut TcpStream,
    status: &str,
    headers: &[(String, String)],
    body: &[u8],
    send_body: bool,
) -> std::io::Result<()> {
    let mut head = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
    if send_body {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    socket.write_all(head.as_bytes()).await?;
    if send_body {
        socket.write_all(body).await?;
    }
    socket.shutdown().await
}

async fn handle(mut socket: TcpStream, mock: Mock) -> std::io::Result<()> {
    let head = read_head(&mut socket).await?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let method = request_line.split(' ').next().unwrap_or("").to_owned();
    let range = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(n, _)| n.trim().eq_ignore_ascii_case("range"))
        .map(|(_, v)| v.trim().to_owned());

    let total = mock.body.len();
    let mut headers = vec![
        ("Accept-Ranges".to_owned(), "bytes".to_owned()),
        ("ETag".to_owned(), "\"v1\"".to_owned()),
    ];
    if let Some(cd) = &mock.disposition {
        headers.push(("Content-Disposition".to_owned(), cd.clone()));
    }

    if method == "GET" && mock.fail_gets.load(Ordering::SeqCst) > 0 {
        mock.fail_gets.fetch_sub(1, Ordering::SeqCst);
        return respond(
            &mut socket,
            "503 Service Unavailable",
            &[("Retry-After".into(), "0".into())],
            b"",
            true,
        )
        .await;
    }

    if method == "HEAD" {
        headers.push(("Content-Length".to_owned(), total.to_string()));
        return respond(&mut socket, "200 OK", &headers, b"", false).await;
    }

    let parsed = range.as_deref().and_then(|r| {
        let spec = r.strip_prefix("bytes=")?;
        let (s, e) = spec.split_once('-')?;
        let start: usize = s.parse().ok()?;
        let end: usize = if e.is_empty() {
            total - 1
        } else {
            e.parse().ok()?
        };
        Some((start, end.min(total - 1)))
    });
    match parsed {
        Some((start, end)) => {
            headers.push((
                "Content-Range".to_owned(),
                format!("bytes {start}-{end}/{total}"),
            ));
            respond(
                &mut socket,
                "206 Partial Content",
                &headers,
                &mock.body[start..=end],
                true,
            )
            .await
        }
        None => respond(&mut socket, "200 OK", &headers, &mock.body, true).await,
    }
}

fn payload(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i.wrapping_mul(31) % 251) as u8).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alirin-http-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

fn mock(body: Vec<u8>, disposition: Option<&str>, fail_gets: usize) -> Mock {
    Mock {
        body: Arc::new(body),
        disposition: disposition.map(str::to_owned),
        fail_gets: Arc::new(AtomicUsize::new(fail_gets)),
    }
}

#[tokio::test]
async fn probe_reports_size_ranges_validators_and_rfc5987_name() {
    let body = payload(3 * 1024 * 1024 + 17);
    let port = start(mock(
        body.clone(),
        Some("attachment; filename*=UTF-8''movie%20%231.mkv"),
        0,
    ))
    .await;
    let url = Url::parse(&format!("http://127.0.0.1:{port}/files/x")).unwrap();
    let info = probe(&url).await.expect("probe");
    assert_eq!(info.total, Some(body.len() as u64));
    assert!(info.accept_ranges);
    assert_eq!(info.etag.as_deref(), Some("\"v1\""));
    assert_eq!(info.file_name, "movie #1.mkv");
}

#[tokio::test]
async fn segmented_download_is_byte_exact_and_verified() {
    let body = payload(3 * 1024 * 1024 + 17);
    let expected = hex(&Sha256::digest(&body));
    let port = start(mock(body.clone(), None, 0)).await;
    let dir = scratch("segmented");
    let url = format!("http://127.0.0.1:{port}/data/image.bin");
    let opts = Options {
        connections: 4,
        expected_sha256: Some(expected),
        ..Default::default()
    };
    let path = download(&url, &dir, &opts).await.expect("download");
    assert_eq!(path.file_name().unwrap(), "image.bin");
    let got = std::fs::read(&path).expect("read result");
    assert_eq!(got.len(), body.len());
    assert_eq!(got, body, "bytes differ");
    assert!(
        !dir.join("image.bin.part").exists(),
        "part file must be renamed"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn paused_download_resumes_to_the_same_bytes() {
    let body = payload(3 * 1024 * 1024 + 17);
    let expected = hex(&Sha256::digest(&body));
    let port = start(mock(body.clone(), None, 0)).await;
    let dir = scratch("pause-resume");
    let url = format!("http://127.0.0.1:{port}/data/resume.bin");
    let opts = Options {
        connections: 4,
        expected_sha256: Some(expected),
        ..Default::default()
    };

    // Pause before the first chunk: the workers stop at once and nothing is fetched yet.
    let pause: PauseFlag = Arc::new(AtomicBool::new(true));
    let first = download_resumable(&url, &dir, &opts, None, &pause)
        .await
        .expect("first call");
    let (probe, segments) = match first {
        Outcome::Paused {
            probe, segments, ..
        } => (probe, segments),
        Outcome::Finished(_) => panic!("a paused download must not finish"),
    };
    assert!(!segments.is_empty(), "the paused table keeps its slots");
    assert!(dir.join("resume.bin.part").exists(), "partial file is kept");

    // A changed ETag refuses the resume, so the partial file is never mixed with another version.
    let stale = Resume {
        total: body.len() as u64,
        etag: Some("\"v0\"".to_owned()),
        segments: segments.clone(),
    };
    let run = Arc::new(AtomicBool::new(false));
    let refused = download_resumable(&url, &dir, &opts, Some(&stale), &run).await;
    assert!(matches!(refused, Err(HttpError::SourceChanged)));

    // The matching state continues and finishes with the exact bytes.
    let resume = Resume {
        total: probe.total.expect("size known"),
        etag: probe.etag.clone(),
        segments,
    };
    let done = download_resumable(&url, &dir, &opts, Some(&resume), &run)
        .await
        .expect("resume");
    let path = match done {
        Outcome::Finished(path) => path,
        Outcome::Paused { .. } => panic!("nothing paused the resumed download"),
    };
    assert_eq!(
        std::fs::read(&path).expect("read result"),
        body,
        "bytes differ"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn sha256_mismatch_removes_the_partial_file() {
    let body = payload(64 * 1024);
    let port = start(mock(body, None, 0)).await;
    let dir = scratch("mismatch");
    let url = format!("http://127.0.0.1:{port}/a/small.bin");
    let opts = Options {
        connections: 1,
        expected_sha256: Some("00".repeat(32)),
        ..Default::default()
    };
    let err = download(&url, &dir, &opts).await.expect_err("must fail");
    assert!(matches!(err, HttpError::ShaMismatch { .. }), "{err}");
    assert!(!dir.join("small.bin").exists());
    assert!(!dir.join("small.bin.part").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn transient_503_is_retried_then_succeeds() {
    let body = payload(10_000);
    let port = start(mock(body.clone(), None, 1)).await;
    let dir = scratch("retry");
    let url = format!("http://127.0.0.1:{port}/r/small.bin");
    let path = download(&url, &dir, &Options::default())
        .await
        .expect("retry succeeds");
    assert_eq!(std::fs::read(&path).unwrap(), body);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn second_download_of_same_name_gets_a_counter() {
    let body = payload(5_000);
    let port = start(mock(body, None, 0)).await;
    let dir = scratch("unique");
    let url = format!("http://127.0.0.1:{port}/u/doc.txt");
    let first = download(&url, &dir, &Options::default()).await.unwrap();
    let second = download(&url, &dir, &Options::default()).await.unwrap();
    assert_eq!(first.file_name().unwrap(), "doc.txt");
    assert_eq!(second.file_name().unwrap(), "doc (1).txt");
    let _ = std::fs::remove_dir_all(&dir);
}
