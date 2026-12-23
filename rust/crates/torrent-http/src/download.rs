//! Probe and segmented download (BAB 9.1 and 9.3).

use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use url::Url;

use crate::client::{Response, parse_http_url, request};
use crate::disposition::choose_file_name;
use crate::error::HttpError;
use crate::finalize::finalize;
use crate::retry::{MAX_RETRIES, delay, is_retryable_status, retry_after};
use crate::segment::{MAX_CONNECTIONS, Saved, Table, is_consistent, plan};
use crate::transport::Net;

/// Files at least this large use segmented download when the server allows ranges.
pub const SEGMENT_THRESHOLD: u64 = 2 * 1024 * 1024;
/// Bytes requested per `Range` request inside a segment.
pub const CHUNK_BYTES: u64 = 256 * 1024;

/// What a probe learned about a URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    pub total: Option<u64>,
    pub accept_ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub file_name: String,
}

/// Download options. `connections` of 0 is treated as 1.
#[derive(Debug, Clone, Default)]
pub struct Options {
    pub connections: usize,
    pub expected_sha256: Option<String>,
    pub net: Net,
}

/// Per-download state shared by all requests: network options and the `If-Range` validator.
#[derive(Debug, Clone, Default)]
struct Ctx {
    net: Net,
    validator: Option<String>,
}

/// Find size, range support, validators and the file name. Falls back from `HEAD` to a
/// one-byte `GET` when the server refuses `HEAD`.
pub async fn probe(url: &Url) -> Result<Probe, HttpError> {
    probe_with(url, &Net::default()).await
}

/// [`probe`] with explicit network options.
pub async fn probe_with(url: &Url, net: &Net) -> Result<Probe, HttpError> {
    let head = request(url, "HEAD", &[], net).await?;
    let resp = if matches!(head.status, 403 | 405 | 501) {
        request(url, "GET", &[("Range", "bytes=0-0".to_owned())], net).await?
    } else {
        head
    };
    if !(200..300).contains(&resp.status) {
        return Err(HttpError::Status(resp.status));
    }
    let (total, accept_ranges) = if resp.status == 206 {
        (
            resp.header("Content-Range")
                .and_then(total_from_content_range),
            true,
        )
    } else {
        (
            resp.header("Content-Length").and_then(|v| v.parse().ok()),
            resp.header("Accept-Ranges")
                .is_some_and(|v| v.eq_ignore_ascii_case("bytes")),
        )
    };
    Ok(Probe {
        total,
        accept_ranges,
        etag: resp.header("ETag").map(str::to_owned),
        last_modified: resp.header("Last-Modified").map(str::to_owned),
        file_name: choose_file_name(
            resp.header("Content-Disposition"),
            url.path(),
            &short_id(url),
        ),
    })
}

/// Shared pause flag of one download. Set it to stop the workers at the next chunk boundary.
pub type PauseFlag = Arc<AtomicBool>;

/// What an earlier paused download left behind. Pass it back to continue (BAB 9.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resume {
    /// Size of the file when the download started.
    pub total: u64,
    /// Strong ETag seen at the start. A different ETag now means the file changed on the server.
    pub etag: Option<String>,
    /// Slots from [`Outcome::Paused`].
    pub segments: Vec<Saved>,
}

/// How a call to [`download_resumable`] ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The file is complete and has its final name.
    Finished(PathBuf),
    /// Paused. `part` holds the bytes so far. Keep `probe` and `segments` to resume later.
    Paused {
        probe: Probe,
        part: PathBuf,
        segments: Vec<Saved>,
    },
}

/// Download `raw_url` into `dest_dir` and return the final path. Not resumable: use
/// [`download_resumable`] to pause.
pub async fn download(
    raw_url: &str,
    dest_dir: &Path,
    opts: &Options,
) -> Result<PathBuf, HttpError> {
    let never: PauseFlag = Arc::new(AtomicBool::new(false));
    match download_resumable(raw_url, dest_dir, opts, None, &never).await? {
        Outcome::Finished(path) => Ok(path),
        Outcome::Paused { .. } => Err(HttpError::Incomplete),
    }
}

/// Download with pause and resume (BAB 9.3). Only a segmented download can pause. A small file,
/// or one whose server has no range support, runs in one request and ignores `pause`.
/// `resume` continues a paused download. It is refused with `SourceChanged` when the size or the
/// ETag no longer match. Without a strong ETag the server can change the file unnoticed.
pub async fn download_resumable(
    raw_url: &str,
    dest_dir: &Path,
    opts: &Options,
    resume: Option<&Resume>,
    pause: &PauseFlag,
) -> Result<Outcome, HttpError> {
    let url = parse_http_url(raw_url)?;
    let info = probe_with(&url, &opts.net).await?;
    tokio::fs::create_dir_all(dest_dir).await?;
    let part = dest_dir.join(format!("{}.part", info.file_name));
    let ctx = Arc::new(Ctx {
        net: opts.net.clone(),
        validator: strong_etag(info.etag.as_deref()),
    });
    let total = match info.total {
        Some(total) if info.accept_ranges && total >= SEGMENT_THRESHOLD => total,
        _ => {
            if resume.is_some() {
                return Err(HttpError::SourceChanged);
            }
            if let Some(total) = info.total {
                crate::disk::ensure_space(dest_dir, total)?;
            }
            single(&url, &part, &ctx).await?;
            let path = finalize(
                &part,
                dest_dir,
                &info.file_name,
                opts.expected_sha256.as_deref(),
            )
            .await?;
            return Ok(Outcome::Finished(path));
        }
    };
    let table = match resume {
        Some(r) => {
            if r.total != total || (r.etag.is_some() && r.etag != info.etag) {
                return Err(HttpError::SourceChanged);
            }
            if !is_consistent(&r.segments, total) {
                return Err(HttpError::Incomplete);
            }
            Table::restore(&r.segments)
        }
        None => {
            crate::disk::ensure_space(dest_dir, total)?;
            let file = tokio::fs::File::create(&part).await?;
            file.set_len(total).await?;
            drop(file);
            Table::new(&plan(total, opts.connections))
        }
    };
    let table = Arc::new(Mutex::new(table));
    segmented(
        &url,
        Arc::clone(&table),
        opts.connections,
        ctx,
        pause,
        &part,
    )
    .await?;
    if !lock(&table).all_done() {
        if pause.load(Ordering::Relaxed) {
            let segments = lock(&table).snapshot();
            return Ok(Outcome::Paused {
                probe: info,
                part,
                segments,
            });
        }
        return Err(HttpError::Incomplete);
    }
    let path = finalize(
        &part,
        dest_dir,
        &info.file_name,
        opts.expected_sha256.as_deref(),
    )
    .await?;
    Ok(Outcome::Finished(path))
}

/// Fetch the inclusive byte range `start..=end` with retries. Used by web seeds (BAB 8.4).
pub async fn fetch_range(url: &Url, start: u64, end: u64, net: &Net) -> Result<Vec<u8>, HttpError> {
    if end < start {
        return Err(HttpError::ShortBody);
    }
    let ctx = Ctx {
        net: net.clone(),
        validator: None,
    };
    let resp = get_with_retry(url, Some((start, end)), &ctx).await?;
    if resp.body.len() as u64 != end - start + 1 {
        return Err(HttpError::ShortBody);
    }
    Ok(resp.body)
}

/// A strong ETag can be used in `If-Range`. Weak validators (`W/`) cannot.
fn strong_etag(etag: Option<&str>) -> Option<String> {
    etag.filter(|e| !e.starts_with("W/")).map(str::to_owned)
}

async fn single(url: &Url, part: &Path, ctx: &Ctx) -> Result<(), HttpError> {
    let resp = get_with_retry(url, None, ctx).await?;
    tokio::fs::write(part, &resp.body).await?;
    Ok(())
}

/// Runs the workers over `table`. Returns when they all stop, which happens when the table is
/// done or when `pause` is set. The caller checks `all_done`.
async fn segmented(
    url: &Url,
    table: Arc<Mutex<Table>>,
    connections: usize,
    ctx: Arc<Ctx>,
    pause: &PauseFlag,
    part: &Path,
) -> Result<(), HttpError> {
    let url = Arc::new(url.clone());
    let workers = connections.clamp(1, MAX_CONNECTIONS);
    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        handles.push(tokio::spawn(worker(
            Arc::clone(&table),
            Arc::clone(&url),
            part.to_path_buf(),
            Arc::clone(&ctx),
            Arc::clone(pause),
        )));
    }
    let mut first_error = None;
    for handle in handles {
        let outcome = match handle.await {
            Ok(result) => result,
            Err(_) => Err(HttpError::Incomplete),
        };
        if let Err(e) = outcome {
            first_error.get_or_insert(e);
        }
    }
    match first_error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

async fn worker(
    table: Arc<Mutex<Table>>,
    url: Arc<Url>,
    part: PathBuf,
    ctx: Arc<Ctx>,
    pause: PauseFlag,
) -> Result<(), HttpError> {
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .open(&part)
        .await?;
    loop {
        if pause.load(Ordering::Relaxed) {
            file.sync_data().await?;
            return Ok(());
        }
        let Some(slot) = lock(&table).claim() else {
            return Ok(());
        };
        let mut paused = false;
        loop {
            // Checked before each chunk, so a pause waits for at most one chunk request.
            if pause.load(Ordering::Relaxed) {
                paused = true;
                break;
            }
            let (next, end) = lock(&table).span(slot);
            if next > end {
                break;
            }
            let chunk_end = end.min(next.saturating_add(CHUNK_BYTES - 1));
            let resp = get_with_retry(&url, Some((next, chunk_end)), &ctx).await?;
            if resp.body.len() as u64 != chunk_end - next + 1 {
                return Err(HttpError::ShortBody);
            }
            file.seek(SeekFrom::Start(next)).await?;
            file.write_all(&resp.body).await?;
            lock(&table).advance(slot, chunk_end + 1);
        }
        if paused {
            // The bytes must be on disk before the saved offsets claim them.
            file.sync_data().await?;
            return Ok(());
        }
        lock(&table).finish(slot);
    }
}

/// GET with retries for transient failures. A ranged request must get `206`; a `200` means the
/// range was ignored or, with `If-Range`, that the file changed. Either way the bytes would be
/// wrong, so it is an error.
async fn get_with_retry(
    url: &Url,
    range: Option<(u64, u64)>,
    ctx: &Ctx,
) -> Result<Response, HttpError> {
    let mut attempt = 0u32;
    loop {
        let mut extra: Vec<(&str, String)> = Vec::new();
        if let Some((start, end)) = range {
            extra.push(("Range", format!("bytes={start}-{end}")));
            if let Some(validator) = &ctx.validator {
                extra.push(("If-Range", validator.clone()));
            }
        }
        let outcome = request(url, "GET", &extra, &ctx.net).await;
        let retryable = match &outcome {
            Ok(r) => is_retryable_status(r.status),
            Err(HttpError::Io(_)) => true,
            Err(_) => false,
        };
        if !retryable || attempt >= MAX_RETRIES {
            return outcome
                .and_then(|r| check_status(r, range.is_some(), ctx.validator.as_deref()));
        }
        let hint = outcome
            .as_ref()
            .ok()
            .and_then(|r| r.header("Retry-After"))
            .and_then(retry_after);
        tokio::time::sleep(delay(attempt, hint)).await;
        attempt += 1;
    }
}

fn check_status(
    resp: Response,
    ranged: bool,
    validator: Option<&str>,
) -> Result<Response, HttpError> {
    if ranged {
        return match resp.status {
            206 => {
                if let (Some(sent), Some(got)) = (validator, resp.header("ETag"))
                    && sent != got
                {
                    return Err(HttpError::SourceChanged);
                }
                Ok(resp)
            }
            200 if validator.is_some() => Err(HttpError::SourceChanged),
            200 => Err(HttpError::RangeIgnored),
            other => Err(HttpError::Status(other)),
        };
    }
    if (200..300).contains(&resp.status) {
        Ok(resp)
    } else {
        Err(HttpError::Status(resp.status))
    }
}

fn lock(table: &Mutex<Table>) -> MutexGuard<'_, Table> {
    table.lock().unwrap_or_else(|p| p.into_inner())
}

fn total_from_content_range(value: &str) -> Option<u64> {
    value.rsplit('/').next()?.trim().parse().ok()
}

/// Short, stable id for the fallback file name, from a hash of the URL.
fn short_id(url: &Url) -> String {
    let digest = Sha256::digest(url.as_str().as_bytes());
    digest.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resp(status: u16, etag: Option<&str>) -> Response {
        let mut headers = Vec::new();
        if let Some(e) = etag {
            headers.push(("ETag".to_owned(), e.to_owned()));
        }
        Response {
            status,
            headers,
            body: Vec::new(),
        }
    }

    #[test]
    fn content_range_total_is_read_after_the_slash() {
        assert_eq!(total_from_content_range("bytes 0-0/12345"), Some(12345));
        assert_eq!(total_from_content_range("bytes */*"), None);
    }

    #[test]
    fn short_id_is_eight_hex_characters() {
        let url = Url::parse("http://example.com/a").unwrap();
        let id = short_id(&url);
        assert_eq!(id.len(), 8);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn only_strong_etags_become_validators() {
        assert_eq!(strong_etag(Some("\"abc\"")), Some("\"abc\"".to_owned()));
        assert_eq!(strong_etag(Some("W/\"abc\"")), None);
        assert_eq!(strong_etag(None), None);
    }

    #[test]
    fn ranged_status_rules() {
        assert!(check_status(resp(206, None), true, None).is_ok());
        assert!(matches!(
            check_status(resp(200, None), true, None),
            Err(HttpError::RangeIgnored)
        ));
        assert!(matches!(
            check_status(resp(200, None), true, Some("\"v1\"")),
            Err(HttpError::SourceChanged)
        ));
        assert!(matches!(
            check_status(resp(206, Some("\"v2\"")), true, Some("\"v1\"")),
            Err(HttpError::SourceChanged)
        ));
        assert!(check_status(resp(206, Some("\"v1\"")), true, Some("\"v1\"")).is_ok());
        assert!(check_status(resp(200, None), false, None).is_ok());
    }
}
