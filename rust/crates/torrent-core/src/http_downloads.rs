//! Direct HTTP downloads (BAB 9): probe, queue, pause, resume and cancel.
//!
//! Each download runs in its own task. State and progress live in the ledger
//! (`http_downloads`, `http_segments`), so a paused download survives a restart. Only segmented
//! downloads can pause; a small file or one without range support runs in one request.
//! Requests use the active proxy. Custom headers are not supported yet.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tokio::task::JoinHandle;
use torrent_db::Db;
use torrent_db::downloads::{self, DownloadRow, ProbeFields, SegmentRow};
use torrent_http::{HttpError, Net, Options, Outcome, PauseFlag, Resume, Saved};

use crate::library::new_id;
use crate::{TorrentCoreError, TorrentEngine, db_err, locked, now_ms};

/// Most connections one download may use (BAB 9.3).
const MAX_CONNECTIONS: u32 = 16;

/// What a probe found. Nothing is downloaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpProbe {
    pub total_bytes: Option<u64>,
    pub accept_ranges: bool,
    pub file_name: String,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

/// A download to queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpDownloadRequest {
    pub url: String,
    /// Absolute folder. `None` uses `<data dir>/http-downloads`.
    pub save_dir: Option<String>,
    /// 1..=16.
    pub connections: u32,
    /// Optional SHA-256 in hex. Checked before the file gets its final name.
    pub expected_sha256: Option<String>,
}

/// One direct download, queued or past.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpDownloadInfo {
    pub id: String,
    pub url: String,
    pub file_name: String,
    /// `queued`, `downloading`, `paused`, `completed`, `error` or `cancelled`.
    pub state: String,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub accept_ranges: bool,
    pub error_message: Option<String>,
    pub added_at_ms: i64,
    pub completed_at_ms: Option<i64>,
}

/// A running download: its pause flag and the task.
#[derive(Debug)]
pub(crate) struct HttpTask {
    pause: PauseFlag,
    handle: JoinHandle<()>,
}

fn invalid(what: &str) -> TorrentCoreError {
    TorrentCoreError::InvalidInput(what.to_owned())
}

fn http_err(error: &HttpError) -> TorrentCoreError {
    match error {
        HttpError::Url(_) | HttpError::UnsupportedScheme(_) => invalid("url"),
        HttpError::InsufficientDiskSpace { .. } => TorrentCoreError::Storage,
        _ => TorrentCoreError::Network,
    }
}

fn valid_sha256(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

fn to_i64(value: u64) -> Result<i64, TorrentCoreError> {
    i64::try_from(value).map_err(|_| TorrentCoreError::Internal)
}

fn to_u64(value: i64) -> Result<u64, TorrentCoreError> {
    u64::try_from(value).map_err(|_| TorrentCoreError::Internal)
}

/// Bytes saved so far across all slots. A slot's progress is `next - start`, capped at its end.
fn progress_bytes(segments: &[Saved]) -> u64 {
    segments
        .iter()
        .map(|s| s.next.min(s.end.saturating_add(1)).saturating_sub(s.start))
        .sum()
}

/// Writes a state change. A failed ledger write must not stop the download task. The next
/// state change rewrites the row.
fn record(db: &Db, id: &str, state: &str, error: Option<&str>, downloaded: i64) {
    let _ = downloads::set_state(db, id, state, error, downloaded, now_ms());
}

fn info_from_row(row: DownloadRow) -> Result<HttpDownloadInfo, TorrentCoreError> {
    Ok(HttpDownloadInfo {
        id: row.id,
        url: row.url,
        file_name: row.file_name,
        state: row.state,
        total_bytes: row.total_bytes.map(to_u64).transpose()?,
        downloaded_bytes: to_u64(row.downloaded_bytes)?,
        accept_ranges: row.accept_ranges,
        error_message: row.error_message,
        added_at_ms: row.added_at_ms,
        completed_at_ms: row.completed_at_ms,
    })
}

/// One task of a download, from the first request to the end or the pause.
async fn run_http(
    db: Arc<Db>,
    id: String,
    raw_url: String,
    dir: PathBuf,
    opts: Options,
    resume: Option<Resume>,
    pause: PauseFlag,
) {
    let start = resume
        .as_ref()
        .map_or(0, |r| progress_bytes(&r.segments));
    let start = i64::try_from(start).unwrap_or(i64::MAX);
    record(&db, &id, "downloading", None, start);
    let result =
        torrent_http::download_resumable(&raw_url, &dir, &opts, resume.as_ref(), &pause).await;
    match result {
        Ok(Outcome::Finished(path)) => {
            let total = downloads::get_download(&db, &id)
                .ok()
                .flatten()
                .and_then(|r| r.total_bytes)
                .unwrap_or(0);
            if let Some(name) = path.file_name() {
                let _ = downloads::set_file_name(
                    &db,
                    &id,
                    &name.to_string_lossy(),
                    now_ms(),
                );
            }
            record(&db, &id, "completed", None, total);
        }
        Ok(Outcome::Paused {
            probe,
            part,
            segments,
        }) => {
            let fields = ProbeFields {
                total_bytes: probe.total.and_then(|t| i64::try_from(t).ok()),
                accept_ranges: probe.accept_ranges,
                etag: probe.etag.as_deref(),
                last_modified: probe.last_modified.as_deref(),
                file_name: &probe.file_name,
            };
            let _ = downloads::set_probe(&db, &id, &fields, now_ms());
            let _ = downloads::set_part_path(
                &db,
                &id,
                &part.to_string_lossy(),
                now_ms(),
            );
            let rows: Vec<SegmentRow> = segments
                .iter()
                .enumerate()
                .map(|(index, s)| SegmentRow {
                    download_id: id.clone(),
                    segment_index: i64::try_from(index).unwrap_or(i64::MAX),
                    range_start: i64::try_from(s.start).unwrap_or(i64::MAX),
                    range_end: i64::try_from(s.end).unwrap_or(i64::MAX),
                    current_offset: i64::try_from(s.next).unwrap_or(i64::MAX),
                    state: if s.next > s.end { "done" } else { "pending" }.to_owned(),
                })
                .collect();
            let _ = downloads::replace_segments(&db, &id, &rows);
            let saved = i64::try_from(progress_bytes(&segments)).unwrap_or(i64::MAX);
            record(&db, &id, "paused", None, saved);
        }
        Err(error) => {
            record(&db, &id, "error", Some(&error.to_string()), start);
        }
    }
}

impl TorrentEngine {
    /// The network options for a request: the active proxy, when one is set.
    fn http_net(&self) -> Result<Net, TorrentCoreError> {
        Ok(Net {
            proxy: self.active_proxy()?,
            ..Net::default()
        })
    }

    fn http_row(&self, id: &str) -> Result<DownloadRow, TorrentCoreError> {
        downloads::get_download(&self.db, id)
            .map_err(db_err)?
            .ok_or(TorrentCoreError::NotFound)
    }

    /// Whether a task for `id` is still running.
    fn http_running(&self, id: &str) -> Result<bool, TorrentCoreError> {
        Ok(locked(&self.http_tasks)?
            .get(id)
            .is_some_and(|task| !task.handle.is_finished()))
    }

    /// Looks up a download over HTTP(S). Nothing is written and no session is needed.
    pub async fn probe_http_url(&self, raw_url: &str) -> Result<HttpProbe, TorrentCoreError> {
        let url = torrent_http::client::parse_http_url(raw_url).map_err(|e| http_err(&e))?;
        let net = self.http_net()?;
        let info = torrent_http::probe_with(&url, &net)
            .await
            .map_err(|e| http_err(&e))?;
        Ok(HttpProbe {
            total_bytes: info.total,
            accept_ranges: info.accept_ranges,
            file_name: info.file_name,
            etag: info.etag,
            last_modified: info.last_modified,
        })
    }

    /// Queues a download and starts it. Returns the download id.
    pub async fn enqueue_http_download(
        &self,
        req: HttpDownloadRequest,
    ) -> Result<String, TorrentCoreError> {
        let url = torrent_http::client::parse_http_url(&req.url).map_err(|e| http_err(&e))?;
        if req.connections == 0 || req.connections > MAX_CONNECTIONS {
            return Err(invalid("connections"));
        }
        let expected = match req.expected_sha256 {
            Some(raw) if !valid_sha256(&raw) => return Err(invalid("expected_sha256")),
            Some(raw) => Some(raw.to_ascii_lowercase()),
            None => None,
        };
        let dir = match req.save_dir {
            Some(raw) => PathBuf::from(raw),
            None => self.data_dir.join("http-downloads"),
        };
        if !dir.is_absolute() {
            return Err(invalid("save_dir"));
        }
        let id = new_id("http");
        let file_name = torrent_http::disposition::choose_file_name(None, url.path(), &id);
        let now = now_ms();
        let part = dir.join(format!("{file_name}.part"));
        let row = DownloadRow {
            id: id.clone(),
            url: req.url.clone(),
            final_url: None,
            file_name,
            save_dir: dir.to_string_lossy().into_owned(),
            temp_part_path: part.to_string_lossy().into_owned(),
            total_bytes: None,
            downloaded_bytes: 0,
            accept_ranges: false,
            etag: None,
            last_modified: None,
            expected_sha256: expected.clone(),
            connections: i64::from(req.connections),
            custom_headers_json: None,
            state: "queued".to_owned(),
            error_message: None,
            added_at_ms: now,
            completed_at_ms: None,
            updated_at_ms: now,
        };
        downloads::insert_download(&self.db, &row).map_err(db_err)?;
        self.spawn_http(
            id.clone(),
            req.url,
            dir,
            req.connections as usize,
            expected,
            None,
        )?;
        Ok(id)
    }

    fn spawn_http(
        &self,
        id: String,
        raw_url: String,
        dir: PathBuf,
        connections: usize,
        expected: Option<String>,
        resume: Option<Resume>,
    ) -> Result<(), TorrentCoreError> {
        let pause: PauseFlag = Arc::new(AtomicBool::new(false));
        let opts = Options {
            connections,
            expected_sha256: expected,
            net: self.http_net()?,
        };
        let db = Arc::clone(&self.db);
        let task_id = id.clone();
        let flag = Arc::clone(&pause);
        let handle = tokio::spawn(async move {
            run_http(db, task_id, raw_url, dir, opts, resume, flag).await;
        });
        locked(&self.http_tasks)?.insert(id, HttpTask { pause, handle });
        Ok(())
    }

    /// Asks a running download to pause. It stops after the chunk in flight, which can take a
    /// moment. Watch the state in [`Self::list_http_downloads`] for `paused`.
    pub fn pause_http_download(&self, id: &str) -> Result<(), TorrentCoreError> {
        self.http_row(id)?;
        let tasks = locked(&self.http_tasks)?;
        match tasks.get(id) {
            Some(task) if !task.handle.is_finished() => {
                task.pause.store(true, Ordering::Relaxed);
                Ok(())
            }
            _ => Err(invalid("download is not running")),
        }
    }

    /// Continues a paused or failed download from its saved segments. A changed size or ETag
    /// refuses the resume with `InvalidInput`. Without saved segments the download starts again.
    pub async fn resume_http_download(&self, id: &str) -> Result<(), TorrentCoreError> {
        let row = self.http_row(id)?;
        if self.http_running(id)? {
            return Err(invalid("download is running"));
        }
        if row.state != "paused" && row.state != "error" {
            return Err(invalid("download is not paused or failed"));
        }
        let saved_rows = downloads::list_segments(&self.db, id).map_err(db_err)?;
        let resume = if saved_rows.is_empty() {
            None
        } else {
            let total = row.total_bytes.ok_or(TorrentCoreError::Internal)?;
            let segments = saved_rows
                .iter()
                .map(|s| {
                    Ok(Saved {
                        start: to_u64(s.range_start)?,
                        end: to_u64(s.range_end)?,
                        next: to_u64(s.current_offset)?,
                    })
                })
                .collect::<Result<Vec<_>, TorrentCoreError>>()?;
            Some(Resume {
                total: to_u64(total)?,
                etag: row.etag.clone(),
                segments,
            })
        };
        let connections = usize::try_from(row.connections).map_err(|_| TorrentCoreError::Internal)?;
        self.spawn_http(
            id.to_owned(),
            row.url,
            PathBuf::from(&row.save_dir),
            connections,
            row.expected_sha256,
            resume,
        )
    }

    /// Stops a download for good. With `delete_partial`, the partial file is removed too.
    /// A completed download cannot be cancelled. Its file stays.
    pub fn cancel_http_download(
        &self,
        id: &str,
        delete_partial: bool,
    ) -> Result<(), TorrentCoreError> {
        let row = self.http_row(id)?;
        if row.state == "completed" {
            return Err(invalid("download is already completed"));
        }
        if let Some(task) = locked(&self.http_tasks)?.remove(id) {
            // The flag stops the segment workers. The abort stops the coordinator task.
            task.pause.store(true, Ordering::Relaxed);
            task.handle.abort();
        }
        record(&self.db, id, "cancelled", None, row.downloaded_bytes);
        if delete_partial {
            remove_partial(Path::new(&row.temp_part_path));
        }
        Ok(())
    }

    /// Every direct download, oldest first.
    pub fn list_http_downloads(&self) -> Result<Vec<HttpDownloadInfo>, TorrentCoreError> {
        downloads::list_downloads(&self.db)
            .map_err(db_err)?
            .into_iter()
            .map(info_from_row)
            .collect()
    }

    /// Stops every running download when the session shuts down. Each one is saved as `error`
    /// with its progress, so it can be resumed in the next session.
    pub(crate) fn stop_http_tasks(&self) -> Result<(), TorrentCoreError> {
        let stopped: Vec<(String, HttpTask)> = locked(&self.http_tasks)?.drain().collect();
        for (id, task) in stopped {
            task.pause.store(true, Ordering::Relaxed);
            task.handle.abort();
            let progress = downloads::get_download(&self.db, &id)
                .ok()
                .flatten()
                .map_or(0, |r| r.downloaded_bytes);
            record(
                &self.db,
                &id,
                "error",
                Some("stopped before the download finished"),
                progress,
            );
        }
        Ok(())
    }
}

/// Removes a partial file. A missing file is not an error.
fn remove_partial(path: &Path) {
    let _ = std::fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CoreConfig, TlsMode};

    fn engine(name: &str) -> TorrentEngine {
        let dir = std::env::temp_dir().join(format!(
            "alirin-http-{name}-{}",
            std::process::id()
        ));
        TorrentEngine::new(CoreConfig {
            data_dir: dir,
            tls: TlsMode::WebpkiRoots,
        })
        .unwrap()
    }

    fn request(url: &str) -> HttpDownloadRequest {
        HttpDownloadRequest {
            url: url.to_owned(),
            save_dir: None,
            connections: 4,
            expected_sha256: None,
        }
    }

    #[test]
    fn progress_counts_each_slot_from_its_start() {
        let segments = [
            Saved {
                start: 0,
                end: 9,
                next: 4,
            },
            Saved {
                start: 10,
                end: 19,
                next: 20,
            },
            Saved {
                start: 20,
                end: 29,
                next: 25,
            },
        ];
        assert_eq!(progress_bytes(&segments), 4 + 10 + 5);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn enqueue_refuses_bad_input_before_it_starts() {
        let engine = engine("validate");
        let bad_scheme = engine.enqueue_http_download(request("ftp://a.test/f")).await;
        assert!(matches!(bad_scheme, Err(TorrentCoreError::InvalidInput(_))));
        let mut zero = request("https://a.test/f");
        zero.connections = 0;
        assert!(matches!(
            engine.enqueue_http_download(zero).await,
            Err(TorrentCoreError::InvalidInput(_))
        ));
        let mut bad_hash = request("https://a.test/f");
        bad_hash.expected_sha256 = Some("xyz".to_owned());
        assert!(matches!(
            engine.enqueue_http_download(bad_hash).await,
            Err(TorrentCoreError::InvalidInput(_))
        ));
        let mut relative = request("https://a.test/f");
        relative.save_dir = Some("downloads".to_owned());
        assert!(matches!(
            engine.enqueue_http_download(relative).await,
            Err(TorrentCoreError::InvalidInput(_))
        ));
        assert!(engine.list_http_downloads().unwrap().is_empty());
    }

    #[test]
    fn unknown_ids_are_not_found() {
        let engine = engine("unknown");
        assert_eq!(
            engine.pause_http_download("http-missing"),
            Err(TorrentCoreError::NotFound)
        );
        assert_eq!(
            engine.cancel_http_download("http-missing", false),
            Err(TorrentCoreError::NotFound)
        );
    }
}
