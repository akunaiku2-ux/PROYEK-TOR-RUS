//! Loopback HTTP server for stream tokens (BAB 10.1–10.3).
//!
//! Binds only to `127.0.0.1` on an OS-chosen port. Every request must carry a live token in the
//! first path segment; anything else gets `404`. A grant is backed either by a file on disk or by
//! a torrent file read through a [`PieceSource`](crate::reader::PieceSource). Piece-backed bytes
//! come from [`StreamReader`], so they are verified pieces only and a dropped connection cancels
//! the read. Responses follow the range rules in [`crate::range`] and send `Accept-Ranges`,
//! `Content-Range`, `Cache-Control: no-store` and `X-Content-Type-Options: nosniff`.
//! Connections are HTTP/1.1 keep-alive until the client asks for `Connection: close` or goes
//! idle for [`IDLE_TIMEOUT`].

use std::io::{self, SeekFrom};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

use crate::range::{RangeOutcome, parse_range};
use crate::reader::{
    DynPieceSource, PieceFile, READ_MAX_BYTES, SeekGate, SharedSource, StreamLimiter, StreamReader,
};
use crate::subtitles::{SubtitleFile, discover, is_subtitle, srt_to_vtt, subtitle_mime};
use crate::token::{Backing, Kind, TokenError, TokenRegistry, clamp_external_ttl};

/// Largest request head accepted.
const MAX_HEAD_BYTES: usize = 8 * 1024;
/// How long an idle keep-alive connection stays open.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// Largest subtitle file served from a torrent. Bigger files get `404`.
const MAX_PIECE_SUBTITLE_BYTES: u64 = 2 * 1024 * 1024;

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

    /// Grant an embedded player access to a torrent file read through `source` (BAB 10.3).
    /// `total` is the file size. Returns the URL.
    pub fn grant_internal_pieces(
        &self,
        file_name: &str,
        total: u64,
        source: Arc<dyn DynPieceSource>,
        session_id: &str,
    ) -> Result<String, ServerError> {
        self.grant_pieces_with_files(
            file_name,
            total,
            source,
            Vec::new(),
            Kind::Internal {
                session_id: session_id.to_owned(),
            },
        )
    }

    /// Grant an external player access to a torrent file read through `source`. The lifetime
    /// rules match [`StreamServer::grant_external`]. Returns the URL.
    pub fn grant_external_pieces(
        &self,
        file_name: &str,
        total: u64,
        source: Arc<dyn DynPieceSource>,
        ttl_secs: Option<u64>,
    ) -> Result<String, ServerError> {
        let lifetime_ms = clamp_external_ttl(ttl_secs).saturating_mul(1000);
        let expires_at_ms = now_ms().saturating_add(lifetime_ms);
        self.grant_pieces_with_files(
            file_name,
            total,
            source,
            Vec::new(),
            Kind::External { expires_at_ms },
        )
    }

    /// Grant access to a torrent file together with the other torrent files it may need, such
    /// as subtitles served at `/<token>/sub/<index>/<name>`. Returns the URL.
    pub fn grant_pieces_with_files(
        &self,
        file_name: &str,
        total: u64,
        source: Arc<dyn DynPieceSource>,
        files: Vec<PieceFile>,
        kind: Kind,
    ) -> Result<String, ServerError> {
        let backing = Backing::Pieces {
            source: SharedSource::new(source),
            total,
            files: Arc::new(files),
        };
        let token = self
            .lock()
            .grant_with_backing(PathBuf::from(file_name), kind, backing)?;
        Ok(self.url_for(&token, Path::new(file_name)))
    }

    /// Revoke one token now. Returns `true` if it existed.
    pub fn revoke(&self, token: &str) -> bool {
        self.lock().revoke(token)
    }

    /// The token of a grant URL (`http://host:port/<token>/<name>`): the first path segment.
pub fn token_from_url(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("http://")?;
    let path = rest.split_once('/')?.1;
    let token = path.split('/').next()?;
    (!token.is_empty()).then_some(token)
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

/// Serve requests on one socket until the client closes, asks for `close`, or idles out.
async fn serve_connection(mut socket: TcpStream, shared: Arc<Shared>) -> io::Result<()> {
    let mut buf: Vec<u8> = Vec::with_capacity(512);
    loop {
        let read = read_head(&mut socket, &mut buf);
        let head = match tokio::time::timeout(IDLE_TIMEOUT, read).await {
            Err(_idle) => break,
            Ok(result) => result?,
        };
        let head = match head {
            HeadRead::Head(head) => head,
            HeadRead::Closed => break,
            HeadRead::Malformed => {
                respond(&mut socket, 400, "Bad Request", &[], false).await?;
                break;
            }
        };
        let keep_alive = wants_keep_alive(&head);
        handle_request(&mut socket, &shared, &head, keep_alive).await?;
        if !keep_alive {
            break;
        }
    }
    socket.shutdown().await
}

/// Answer one request. Every branch writes a complete response, so the connection can be reused
/// when `keep_alive` is set.
async fn handle_request(
    socket: &mut TcpStream,
    shared: &Shared,
    head: &str,
    keep_alive: bool,
) -> io::Result<()> {
    let request_line = head.split("\r\n").next().unwrap_or("");
    let mut parts = request_line.split(' ');
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let range_header = header_value(head, "range");

    let head_only = method == "HEAD";
    if method != "GET" && !head_only {
        return respond(
            socket,
            405,
            "Method Not Allowed",
            &[("Allow", "GET, HEAD".to_owned())],
            keep_alive,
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
        reg.validate(token, now_ms())
            .map(|g| (g.path.clone(), g.backing.clone()))
    };
    let Some((path, backing)) = granted else {
        return respond(socket, 404, "Not Found", &[], keep_alive).await;
    };
    let (total, pieces) = match backing {
        Backing::Disk => {
            let Ok(meta) = tokio::fs::metadata(&path).await else {
                return respond(socket, 404, "Not Found", &[], keep_alive).await;
            };
            (meta.len(), None)
        }
        Backing::Pieces {
            source,
            total,
            files,
        } => (total, Some((source, files))),
    };
    let segments: Vec<&str> = target.trim_start_matches('/').split('/').collect();
    if segments.get(1) == Some(&"sub") {
        let index = segments.get(2).copied();
        return match pieces {
            Some((_, files)) => {
                serve_piece_subtitle(socket, &path, &files, index, head_only, keep_alive).await
            }
            None => serve_subtitle(socket, &path, index, head_only, keep_alive).await,
        };
    }
    // BAB 10.3: at most MAX_CONCURRENT_STREAMS media responses at a time.
    let Some(_permit) = shared.streams.try_acquire() else {
        return respond(
            socket,
            429,
            "Too Many Requests",
            &[("Retry-After", "5".to_owned())],
            keep_alive,
        )
        .await;
    };

    let outcome = parse_range(range_header.as_deref(), total);
    let (start, len, content_range, is_partial) = match outcome {
        RangeOutcome::Full => (0, total, None, false),
        RangeOutcome::Partial { start, end } => (
            start,
            end - start + 1,
            Some(format!("bytes {start}-{end}/{total}")),
            true,
        ),
        RangeOutcome::Unsatisfiable => {
            return respond(
                socket,
                416,
                "Range Not Satisfiable",
                &[("Content-Range", format!("bytes */{total}"))],
                keep_alive,
            )
            .await;
        }
    };
    let (code, reason) = if is_partial {
        (206, "Partial Content")
    } else {
        (200, "OK")
    };
    let mime = mime_for(&path);
    write_head(socket, code, reason, mime, content_range, len, keep_alive).await?;
    if head_only || len == 0 {
        return Ok(());
    }
    match pieces {
        Some((source, _)) => send_pieces(socket, source, total, start, len).await,
        None => send_disk(socket, &path, start, len).await,
    }
}

enum HeadRead {
    Head(String),
    /// The peer closed before sending another request.
    Closed,
    /// The head is too large or the peer closed mid-head.
    Malformed,
}

/// Read one request head. Bytes after the blank line stay in `buf` for the next request.
async fn read_head(socket: &mut TcpStream, buf: &mut Vec<u8>) -> io::Result<HeadRead> {
    let mut chunk = [0u8; 512];
    loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..pos]).into_owned();
            buf.drain(..pos + 4);
            return Ok(HeadRead::Head(head));
        }
        if buf.len() >= MAX_HEAD_BYTES {
            return Ok(HeadRead::Malformed);
        }
        let n = socket.read(&mut chunk).await?;
        if n == 0 {
            return Ok(if buf.is_empty() {
                HeadRead::Closed
            } else {
                HeadRead::Malformed
            });
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// HTTP/1.1 keep-alive unless the client says `Connection: close`, sends a body, or uses
/// chunked encoding. A body would otherwise be read as the next request.
fn wants_keep_alive(head: &str) -> bool {
    let mut lines = head.split("\r\n");
    if !lines.next().is_some_and(|line| line.ends_with(" HTTP/1.1")) {
        return false;
    }
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let (name, value) = (name.trim(), value.trim());
        if name.eq_ignore_ascii_case("connection")
            && value
                .split(',')
                .any(|token| token.trim().eq_ignore_ascii_case("close"))
        {
            return false;
        }
        if name.eq_ignore_ascii_case("transfer-encoding")
            || (name.eq_ignore_ascii_case("content-length") && value != "0")
        {
            return false;
        }
    }
    true
}

/// The value of the first header named `name` (case-insensitive), trimmed.
fn header_value(head: &str, name: &str) -> Option<String> {
    head.split("\r\n")
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .find(|(n, _)| n.trim().eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim().to_owned())
}

fn connection_value(keep_alive: bool) -> &'static str {
    if keep_alive { "keep-alive" } else { "close" }
}

async fn write_head(
    socket: &mut TcpStream,
    code: u16,
    reason: &str,
    mime: &str,
    content_range: Option<String>,
    len: u64,
    keep_alive: bool,
) -> io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {code} {reason}\r\nAccept-Ranges: bytes\r\nContent-Type: {mime}\r\nContent-Length: {len}\r\n"
    );
    if let Some(range) = content_range {
        head.push_str(&format!("Content-Range: {range}\r\n"));
    }
    head.push_str(&format!(
        "Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: {}\r\n\r\n",
        connection_value(keep_alive)
    ));
    socket.write_all(head.as_bytes()).await
}

/// Stream `len` bytes of a file on disk from `start`.
async fn send_disk(socket: &mut TcpStream, path: &Path, start: u64, len: u64) -> io::Result<()> {
    let mut file = tokio::fs::File::open(path).await?;
    file.seek(SeekFrom::Start(start)).await?;
    let mut limited = AsyncReadExt::take(file, len);
    tokio::io::copy(&mut limited, socket).await?;
    Ok(())
}

/// Stream `len` bytes of a torrent file from `start`, one verified read at a time. Dropping the
/// connection drops the reader, which cancels the read in flight (BAB 10.3).
async fn send_pieces(
    socket: &mut TcpStream,
    source: SharedSource,
    total: u64,
    start: u64,
    len: u64,
) -> io::Result<()> {
    let mut reader = StreamReader::new(Arc::new(source), total, Arc::new(SeekGate::default()));
    reader.seek(start);
    let mut remaining = len;
    while remaining > 0 {
        let want = usize::try_from(remaining)
            .unwrap_or(READ_MAX_BYTES)
            .min(READ_MAX_BYTES);
        let chunk = reader
            .read_chunk(want)
            .await
            .map_err(|e| io::Error::other(e.to_string()))?;
        if chunk.is_empty() {
            break;
        }
        // A read may return more than the response still needs (the 64 KiB floor), so cut it.
        let take = chunk
            .len()
            .min(usize::try_from(remaining).unwrap_or(usize::MAX));
        socket.write_all(&chunk[..take]).await?;
        remaining -= take as u64;
    }
    Ok(())
}

async fn respond(
    socket: &mut TcpStream,
    code: u16,
    reason: &str,
    extra: &[(&str, String)],
    keep_alive: bool,
) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {code} {reason}\r\n");
    for (name, value) in extra {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: 0\r\nCache-Control: no-store\r\nConnection: {}\r\n\r\n",
        connection_value(keep_alive)
    ));
    socket.write_all(head.as_bytes()).await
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
    keep_alive: bool,
) -> io::Result<()> {
    let Some(index) = index.and_then(|s| s.parse::<usize>().ok()) else {
        return respond(socket, 404, "Not Found", &[], keep_alive).await;
    };
    let list = subtitle_list(video);
    let Some(entry) = list.get(index) else {
        return respond(socket, 404, "Not Found", &[], keep_alive).await;
    };
    let dir = video.parent().unwrap_or_else(|| Path::new("."));
    let Ok(raw) = tokio::fs::read(dir.join(&entry.path)).await else {
        return respond(socket, 404, "Not Found", &[], keep_alive).await;
    };
    let body = if entry.path.to_ascii_lowercase().ends_with(".srt") {
        srt_to_vtt(&String::from_utf8_lossy(&raw)).into_bytes()
    } else {
        raw
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: {}\r\n\r\n",
        subtitle_mime(&entry.path),
        body.len(),
        connection_value(keep_alive)
    );
    socket.write_all(head.as_bytes()).await?;
    if !head_only {
        socket.write_all(&body).await?;
    }
    Ok(())
}

/// `GET /<token>/sub/<index>/<name>` for a piece-backed grant: a subtitle read through its source.
async fn serve_piece_subtitle(
    socket: &mut TcpStream,
    video: &Path,
    files: &[PieceFile],
    index: Option<&str>,
    head_only: bool,
    keep_alive: bool,
) -> io::Result<()> {
    let Some(index) = index.and_then(|s| s.parse::<usize>().ok()) else {
        return respond(socket, 404, "Not Found", &[], keep_alive).await;
    };
    let video_name = video
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let candidates: Vec<(String, bool)> = files.iter().map(|f| (f.path.clone(), true)).collect();
    let list = discover(&video_name, &candidates);
    let Some(entry) = list.get(index) else {
        return respond(socket, 404, "Not Found", &[], keep_alive).await;
    };
    let Some(file) = files.iter().find(|f| f.path == entry.path) else {
        return respond(socket, 404, "Not Found", &[], keep_alive).await;
    };
    if file.total > MAX_PIECE_SUBTITLE_BYTES {
        return respond(socket, 404, "Not Found", &[], keep_alive).await;
    }
    let raw = read_piece_file(file).await?;
    let body = if entry.path.to_ascii_lowercase().ends_with(".srt") {
        srt_to_vtt(&String::from_utf8_lossy(&raw)).into_bytes()
    } else {
        raw
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: {}\r\n\r\n",
        subtitle_mime(&entry.path),
        body.len(),
        connection_value(keep_alive)
    );
    socket.write_all(head.as_bytes()).await?;
    if !head_only {
        socket.write_all(&body).await?;
    }
    Ok(())
}

/// Read a whole (small) torrent file through its piece source.
async fn read_piece_file(file: &PieceFile) -> io::Result<Vec<u8>> {
    let source = SharedSource::new(Arc::clone(&file.source));
    let mut reader = StreamReader::new(Arc::new(source), file.total, Arc::new(SeekGate::default()));
    let mut out = Vec::with_capacity(usize::try_from(file.total).unwrap_or(0));
    while u64::try_from(out.len()).unwrap_or(u64::MAX) < file.total {
        let chunk = reader
            .read_chunk(READ_MAX_BYTES)
            .await
            .map_err(|e| io::Error::other(e.to_string()))?;
        if chunk.is_empty() {
            break;
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

#[cfg(test)]
mod token_tests {
    use super::token_from_url;

    #[test]
    fn token_is_the_first_path_segment() {
        assert_eq!(
            token_from_url("http://127.0.0.1:8080/abc123/movie.mkv"),
            Some("abc123")
        );
        assert_eq!(token_from_url("http://127.0.0.1:8080/"), None);
        assert_eq!(token_from_url("https://127.0.0.1:8080/abc"), None);
        assert_eq!(token_from_url("not a url"), None);
    }
}
