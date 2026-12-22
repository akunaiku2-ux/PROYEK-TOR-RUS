//! Probe and segmented download (BAB 9.1 and 9.3).

use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use url::Url;

use crate::client::{Response, parse_http_url, request};
use crate::disposition::choose_file_name;
use crate::error::HttpError;
use crate::finalize::finalize;
use crate::retry::{MAX_RETRIES, delay, is_retryable_status, retry_after};
use crate::segment::{MAX_CONNECTIONS, Table, plan};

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
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    pub connections: usize,
    pub expected_sha256: Option<String>,
}

/// Find size, range support, validators and the file name. Falls back from `HEAD` to a
/// one-byte `GET` when the server refuses `HEAD`.
pub async fn probe(url: &Url) -> Result<Probe, HttpError> {
    let head = request(url, "HEAD", &[]).await?;
    let resp = if matches!(head.status, 403 | 405 | 501) {
        request(url, "GET", &[("Range", "bytes=0-0".to_owned())]).await?
    } else {
        head
    };
    if !(200..300).contains(&resp.status) {
        return Err(HttpError::Status(resp.status));
    }
    let (total, accept_ranges) = if resp.status == 206 {
        (
            resp.header("Content-Range").and_then(total_from_content_range),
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

/// Download `raw_url` into `dest_dir` and return the final path.
pub async fn download(
    raw_url: &str,
    dest_dir: &Path,
    opts: &Options,
) -> Result<PathBuf, HttpError> {
    let url = parse_http_url(raw_url)?;
    let info = probe(&url).await?;
    tokio::fs::create_dir_all(dest_dir).await?;
    let part = dest_dir.join(format!("{}.part", info.file_name));
    match info.total {
        Some(total) if info.accept_ranges && total >= SEGMENT_THRESHOLD => {
            segmented(&url, &part, total, opts.connections).await?;
        }
        _ => single(&url, &part).await?,
    }
    finalize(
        &part,
        dest_dir,
        &info.file_name,
        opts.expected_sha256.as_deref(),
    )
    .await
}

async fn single(url: &Url, part: &Path) -> Result<(), HttpError> {
    let resp = get_with_retry(url, None).await?;
    tokio::fs::write(part, &resp.body).await?;
    Ok(())
}

async fn segmented(
    url: &Url,
    part: &Path,
    total: u64,
    connections: usize,
) -> Result<(), HttpError> {
    let file = tokio::fs::File::create(part).await?;
    file.set_len(total).await?;
    drop(file);

    let table = Arc::new(Mutex::new(Table::new(&plan(total, connections))));
    let url = Arc::new(url.clone());
    let workers = connections.clamp(1, MAX_CONNECTIONS);
    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        handles.push(tokio::spawn(worker(
            Arc::clone(&table),
            Arc::clone(&url),
            part.to_path_buf(),
        )));
    }
    let mut first_error = None;
    for handle in handles {
        let outcome = match handle.await {
            Ok(result) => result,
            Err(_) => Err(HttpError::Incomplete),
        };
        if let Err(e) = outcome {
            if first_error.is_none() {
                first_error = Some(e);
            }
        }
    }
    if let Some(e) = first_error {
        return Err(e);
    }
    if !lock(&table).all_done() {
        return Err(HttpError::Incomplete);
    }
    Ok(())
}

async fn worker(
    table: Arc<Mutex<Table>>,
    url: Arc<Url>,
    part: PathBuf,
) -> Result<(), HttpError> {
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .open(&part)
        .await?;
    loop {
        let Some(slot) = lock(&table).claim() else {
            return Ok(());
        };
        loop {
            let (next, end) = lock(&table).span(slot);
            if next > end {
                break;
            }
            let chunk_end = end.min(next.saturating_add(CHUNK_BYTES - 1));
            let resp = get_with_retry(&url, Some((next, chunk_end))).await?;
            if resp.body.len() as u64 != chunk_end - next + 1 {
                return Err(HttpError::ShortBody);
            }
            file.seek(SeekFrom::Start(next)).await?;
            file.write_all(&resp.body).await?;
            lock(&table).advance(slot, chunk_end + 1);
        }
        lock(&table).finish(slot);
    }
}

/// GET with retries for transient failures. A ranged request must get `206`; a `200` would mean
/// the server ignored the range and the bytes would be wrong.
async fn get_with_retry(url: &Url, range: Option<(u64, u64)>) -> Result<Response, HttpError> {
    let mut attempt = 0u32;
    loop {
        let extra: Vec<(&str, String)> = match range {
            Some((start, end)) => vec![("Range", format!("bytes={start}-{end}"))],
            None => Vec::new(),
        };
        let outcome = request(url, "GET", &extra).await;
        let retryable = match &outcome {
            Ok(r) => is_retryable_status(r.status),
            Err(HttpError::Io(_)) => true,
            Err(_) => false,
        };
        if !retryable || attempt >= MAX_RETRIES {
            return outcome.and_then(|r| check_status(r, range.is_some()));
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

fn check_status(resp: Response, ranged: bool) -> Result<Response, HttpError> {
    if ranged {
        return match resp.status {
            206 => Ok(resp),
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
}
