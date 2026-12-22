//! Loopback HTTP server for stream tokens (BAB 10.1–10.2).
//!
//! Binds only to `127.0.0.1` on an OS-chosen port. Every request must carry a live token in the
//! first path segment; anything else gets `404`. Responses follow the range rules in
//! [`crate::range`] and send `Accept-Ranges`, `Content-Range`, `Cache-Control: no-store` and
//! `X-Content-Type-Options: nosniff`. Each connection carries one request (`Connection: close`).

use std::io::{self, SeekFrom};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use crate::range::{RangeOutcome, parse_range};
use crate::reader::StreamLimiter;
use crate::subtitles::{SubtitleFile, discover, is_subtitle, srt_to_vtt, subtitle_mime};
use crate::token::{Kind, TokenError, TokenRegistry, clamp_external_ttl};

/// Largest request head accepted.
const MAX_HEAD_BYTES: usize = 8 * 1024;

#[derive(Debug, Error)]
pub enum ServerError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Token(#[from] TokenError),
}

struct Shared {
    tokens: Mutex<TokenRegistry>,
    streams: Arc<StreamLimiter>,
}

/// A running loopback stream server. Dropping it stops accepting connections.
pub struct StreamServer {
    addr: SocketAddr,
    shared: Arc<Shared>,
    accept: JoinHandle<()>,
}

impl StreamServer {
    /// Bind to `127.0.0.1:0` and start accepting connections.
    pub async fn start() -> Result<Self, ServerError> {
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await?;
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared {
            tokens: Mutex::new(TokenRegistry::default()),
            streams: Arc::new(StreamLimiter::default()),
        });
        let accept_shared = Arc::clone(&shared);
        let accept = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((socket, _)) => {
                        let shared = Arc::clone(&accept_shared);
                        tokio::spawn(async move {
                            let _ = serve_connection(socket, shared).await;
                        });
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
                }
            }
        });
        Ok(Self {
            addr,
            shared,
            accept,
        })
    }

    /// The bound loopback address.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Grant an embedded player access to `path` until its session closes. Returns the URL.
    pub fn grant_internal(&self, path: &Path, session_id: &str) -> Result<String, ServerError> {
        let token = self.lock().grant(
            path.to_path_buf(),
            Kind::Internal {
                session_id: session_id.to_owned(),
            },
        )?;
        Ok(self.url_for(&token, path))
    }

    /// Grant an external player access to `path` for `ttl_secs` (clamped to 15 min ..= 24 h,
    /// default 6 h). Returns the URL.
    pub fn grant_external(
        &self,
        path: &Path,
        ttl_secs: Option<u64>,
    ) -> Result<String, ServerError> {
        let lifetime_ms = clamp_external_ttl(ttl_secs).saturating_mul(1000);
        let expires_at_ms = now_ms().saturating_add(lifetime_ms);
        let token = self
            .lock()
            .grant(path.to_path_buf(), Kind::External { expires_at_ms })?;
        Ok(self.url_for(&token, path))
    }

    /// Revoke one token now. Returns `true` if it existed.
    pub fn revoke(&self, token: &str) -> bool {
        self.lock().revoke(token)
    }

    /// Subtitle files next to the video at `video_path`, in the order their endpoint indexes use
    /// (`/<token>/sub/<index>/<name>`). Subtitles in subfolders are included.
    pub fn subtitles_for(&self, video_path: &Path) -> Vec<SubtitleFile> {
        subtitle_list(video_path)
    }

    /// Revoke every internal grant of a stream session.
    pub fn close_session(&self, session_id: &str) {
        self.lock().close_session(session_id);
    }

    fn url_for(&self, token: &str, path: &Path) -> String {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let encoded = utf8_percent_encode(&name, NON_ALPHANUMERIC).to_string();
        format!(
            "http://127.0.0.1:{}/{}/{}",
            self.addr.port(),
            token,
            encoded
        )
    }

    fn lock(&self) -> MutexGuard<'_, TokenRegistry> {
        self.shared.tokens.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Drop for StreamServer {
    fn drop(&mut self) {
        self.accept.abort();
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

async fn serve_connection(mut socket: TcpStream, shared: Arc<Shared>) -> io::Result<()> {
    let Some(head) = read_head(&mut socket).await? else {
        return respond(&mut socket, 400, "Bad Request", &[]).await;
    };
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split(' ');
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let range_header = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("range"))
        .map(|(_, value)| value.trim().to_owned());

    let head_only = method == "HEAD";
    if method != "GET" && !head_only {
        return respond(
            &mut socket,
            405,
            "Method Not Allowed",
            &[("Allow", "GET, HEAD".to_owned())],
        )
        .await;
    }

    let token = target
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or("");
    let granted = {
        let reg = shared.tokens.lock().unwrap_or_else(|p| p.into_inner());
        reg.validate(token, now_ms()).map(|g| g.path.clone())
    };
    let Some(path) = granted else {
        return respond(&mut socket, 404, "Not Found", &[]).await;
    };
    let Ok(meta) = tokio::fs::metadata(&path).await else {
        return respond(&mut socket, 404, "Not Found", &[]).await;
    };
    let segments: Vec<&str> = target.trim_start_matches('/').split('/').collect();
    if segments.get(1) == Some(&"sub") {
        return serve_subtitle(&mut socket, &path, segments.get(2).copied(), head_only).await;
    }
    // BAB 10.3: at most MAX_CONCURRENT_STREAMS media responses at a time.
    let Some(_permit) = shared.streams.try_acquire() else {
        return respond(
            &mut socket,
            429,
            "Too Many Requests",
            &[("Retry-After", "5".to_owned())],
        )
        .await;
    };
    let total = meta.len();
    let mime = mime_for(&path);

    match parse_range(range_header.as_deref(), total) {
        RangeOutcome::Full => {
            send_file(
                &mut socket,
                &path,
                mime,
                Status::Ok,
                None,
                0,
                total,
                head_only,
            )
            .await
        }
        RangeOutcome::Partial { start, end } => {
            let len = end - start + 1;
            let content_range = format!("bytes {start}-{end}/{total}");
            send_file(
                &mut socket,
                &path,
                mime,
                Status::Partial,
                Some(content_range),
                start,
                len,
                head_only,
            )
            .await
        }
        RangeOutcome::Unsatisfiable => {
            respond(
                &mut socket,
                416,
                "Range Not Satisfiable",
                &[("Content-Range", format!("bytes */{total}"))],
            )
            .await
        }
    }
}

#[derive(Clone, Copy)]
enum Status {
    Ok,
    Partial,
}

/// Read until the blank line that ends the request head. `None` if the head is too large or the
/// peer closed before finishing.
async fn read_head(socket: &mut TcpStream) -> io::Result<Option<String>> {
    let mut buf: Vec<u8> = Vec::with_capacity(512);
    let mut chunk = [0u8; 512];
    loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            return Ok(Some(String::from_utf8_lossy(&buf[..pos]).into_owned()));
        }
        if buf.len() >= MAX_HEAD_BYTES {
            return Ok(None);
        }
        let n = socket.read(&mut chunk).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

#[allow(clippy::too_many_arguments)]
async fn send_file(
    socket: &mut TcpStream,
    path: &Path,
    mime: &str,
    status: Status,
    content_range: Option<String>,
    start: u64,
    len: u64,
    head_only: bool,
) -> io::Result<()> {
    let (code, reason) = match status {
        Status::Ok => (200, "OK"),
        Status::Partial => (206, "Partial Content"),
    };
    let mut head = format!(
        "HTTP/1.1 {code} {reason}\r\nAccept-Ranges: bytes\r\nContent-Type: {mime}\r\nContent-Length: {len}\r\n"
    );
    if let Some(range) = content_range {
        head.push_str(&format!("Content-Range: {range}\r\n"));
    }
    head.push_str(
        "Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
    );
    socket.write_all(head.as_bytes()).await?;
    if head_only || len == 0 {
        return socket.shutdown().await;
    }
    let mut file = tokio::fs::File::open(path).await?;
    file.seek(SeekFrom::Start(start)).await?;
    let mut limited = AsyncReadExt::take(file, len);
    tokio::io::copy(&mut limited, socket).await?;
    socket.shutdown().await
}

async fn respond(
    socket: &mut TcpStream,
    code: u16,
    reason: &str,
    extra: &[(&str, String)],
) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {code} {reason}\r\n");
    for (name, value) in extra {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("Content-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n");
    socket.write_all(head.as_bytes()).await?;
    socket.shutdown().await
}

/// MIME type from the file extension. Unknown types are `application/octet-stream`.
pub fn mime_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "vtt" => "text/vtt",
        "srt" => "application/x-subrip",
        "ass" | "ssa" => "text/x-ssa",
        _ => "application/octet-stream",
    }
}

/// Subtitle files next to `video`, with their endpoint indexes.
fn subtitle_list(video: &Path) -> Vec<SubtitleFile> {
    let dir = video.parent().unwrap_or_else(|| Path::new("."));
    let video_name = video
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut candidates = Vec::new();
    collect_files(dir, "", 3, &mut candidates);
    discover(&video_name, &candidates)
}

/// Walk `root/rel` for regular files up to `depth` folders deep. Symbolic links are skipped, so
/// the listing cannot leave the torrent folder.
fn collect_files(root: &Path, rel: &str, depth: u8, out: &mut Vec<(String, bool)>) {
    let Ok(entries) = std::fs::read_dir(root.join(rel)) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let child = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        if kind.is_dir() && depth > 0 {
            collect_files(root, &child, depth - 1, out);
        } else if kind.is_file() && is_subtitle(&child) {
            // Files on disk are all candidates. The engine's Skip flags apply in the core layer.
            out.push((child, true));
        }
    }
}

/// `GET /<token>/sub/<index>/<name>`: one subtitle file. `.srt` is converted to WebVTT.
async fn serve_subtitle(
    socket: &mut TcpStream,
    video: &Path,
    index: Option<&str>,
    head_only: bool,
) -> io::Result<()> {
    let Some(index) = index.and_then(|s| s.parse::<usize>().ok()) else {
        return respond(socket, 404, "Not Found", &[]).await;
    };
    let list = subtitle_list(video);
    let Some(entry) = list.get(index) else {
        return respond(socket, 404, "Not Found", &[]).await;
    };
    let dir = video.parent().unwrap_or_else(|| Path::new("."));
    let Ok(raw) = tokio::fs::read(dir.join(&entry.path)).await else {
        return respond(socket, 404, "Not Found", &[]).await;
    };
    let body = if entry.path.to_ascii_lowercase().ends_with(".srt") {
        srt_to_vtt(&String::from_utf8_lossy(&raw)).into_bytes()
    } else {
        raw
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        subtitle_mime(&entry.path),
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    if !head_only {
        socket.write_all(&body).await?;
    }
    socket.shutdown().await
}
