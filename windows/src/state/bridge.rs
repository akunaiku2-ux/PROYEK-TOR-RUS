//! Live bridge to `torrent-core` — consumed in-process on Windows (UI-HC-03: no JNI/UniFFI on
//! this platform). Since `core-ready-v1.0.0` (M4) the bridge owns the real engine session: it
//! runs the core self-check, starts/shuts down the session on its own Tokio runtime, and exposes
//! torrent/stream/HTTP operations as blocking calls meant for `spawn_blocking` workers. No demo
//! data: rows shown in the UI come from `list_torrents` / `list_http_downloads` verbatim.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use torrent_core::{
    CoreConfig, HttpDownloadRequest, SelfCheckReport, TlsMode, TorrentEngine, TorrentSummary,
};

use crate::state::app_state::{FilePriority, TorrentRow, TorrentState};

#[derive(Clone)]
pub struct EngineBridge {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for EngineBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineBridge")
            .field("version", &self.version())
            .field("self_check_ok", &self.self_check_ok())
            .finish_non_exhaustive()
    }
}

struct Inner {
    engine: TorrentEngine,
    runtime: tokio::runtime::Runtime,
    report: Arc<SelfCheckReport>,
    #[allow(dead_code)]
    data_dir: PathBuf,
}

impl EngineBridge {
    /// Create the engine and run the core self-check (SQLite, writable data dir, loopback
    /// bind, engine readiness). Returns a friendly error string on failure.
    pub fn new(data_dir: &Path) -> Result<Self, String> {
        let engine = TorrentEngine::new(CoreConfig {
            data_dir: data_dir.to_path_buf(),
            tls: TlsMode::WebpkiRoots,
        })
        .map_err(|e| format!("engine init failed: {e}"))?;
        let report = engine
            .self_check()
            .map_err(|e| format!("engine self-check failed: {e}"))?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("engine runtime failed: {e}"))?;
        Ok(Self {
            inner: Arc::new(Inner {
                engine,
                runtime,
                report: Arc::new(report),
                data_dir: data_dir.to_path_buf(),
            }),
        })
    }

    pub fn version(&self) -> &str {
        &self.inner.report.engine_version
    }

    /// Live self-check: `engine_ready` only turns true once the session runs, so the
    /// report is recomputed instead of serving the snapshot taken in `new()`.
    pub fn report(&self) -> SelfCheckReport {
        self.inner
            .engine
            .self_check()
            .unwrap_or_else(|_| self.inner.report.as_ref().clone())
    }

    /// True only when every core self-check probe passes right now.
    pub fn self_check_ok(&self) -> bool {
        self.report().ok()
    }

    /// Start the download/stream session (idempotent in the core).
    pub fn start(&self) -> Result<(), String> {
        self.inner
            .runtime
            .block_on(self.inner.engine.start())
            .map_err(|e| format!("engine start failed: {e}"))
    }

    /// Stop the session and release the stream server / background tasks.
    #[allow(dead_code)]
    pub fn shutdown(&self) -> Result<(), String> {
        self.inner
            .runtime
            .block_on(self.inner.engine.shutdown())
            .map_err(|e| format!("engine shutdown failed: {e}"))
    }

    pub fn add_magnet(&self, uri: &str) -> Result<String, String> {
        self.inner
            .runtime
            .block_on(self.inner.engine.add_magnet(uri))
            .map_err(|e| e.to_string())
    }

    pub fn add_torrent_bytes(&self, bytes: Vec<u8>) -> Result<String, String> {
        self.inner
            .runtime
            .block_on(self.inner.engine.add_torrent_bytes(bytes))
            .map_err(|e| e.to_string())
    }

    pub fn add_http(&self, url: &str) -> Result<String, String> {
        let request = HttpDownloadRequest {
            url: url.to_owned(),
            save_dir: None,
            connections: 4,
            expected_sha256: None,
        };
        self.inner
            .runtime
            .block_on(self.inner.engine.enqueue_http_download(request))
            .map_err(|e| e.to_string())
    }

    pub fn pause(&self, info_hash: &str) -> Result<(), String> {
        self.inner
            .runtime
            .block_on(self.inner.engine.pause_torrent(info_hash))
            .map_err(|e| e.to_string())
    }

    pub fn resume(&self, info_hash: &str) -> Result<(), String> {
        self.inner
            .runtime
            .block_on(self.inner.engine.resume_torrent(info_hash))
            .map_err(|e| e.to_string())
    }

    pub fn pause_all(&self) -> Result<(), String> {
        self.inner
            .runtime
            .block_on(self.inner.engine.pause_all())
            .map_err(|e| e.to_string())
    }

    pub fn resume_all(&self) -> Result<(), String> {
        self.inner
            .runtime
            .block_on(self.inner.engine.resume_all())
            .map_err(|e| e.to_string())
    }

    pub fn remove(&self, info_hash: &str, delete_files: bool) -> Result<(), String> {
        self.inner
            .runtime
            .block_on(self.inner.engine.remove_torrent(info_hash, delete_files))
            .map_err(|e| e.to_string())
    }

    pub fn keep_file(&self, info_hash: &str) -> Result<(), String> {
        self.inner
            .runtime
            .block_on(self.inner.engine.keep_streamed_file(info_hash, None))
            .map_err(|e| e.to_string())
    }

    /// Current torrent + HTTP rows, straight from the engine ledger/session.
    pub fn rows(&self) -> Result<Vec<TorrentRow>, String> {
        let mut rows = Vec::new();
        let summaries = self
            .inner
            .engine
            .list_torrents()
            .map_err(|e| e.to_string())?;
        for summary in &summaries {
            rows.push(self.row_for(summary));
        }
        let http = self
            .inner
            .engine
            .list_http_downloads()
            .map_err(|e| e.to_string())?;
        for item in &http {
            rows.push(TorrentRow {
                id: row_id_for_key(&item.id),
                info_hash: item.id.clone(),
                name: item.file_name.clone(),
                state: match item.state.as_str() {
                    "paused" => TorrentState::Paused,
                    "completed" => TorrentState::Seeding,
                    "error" | "cancelled" => TorrentState::Error,
                    _ => TorrentState::Downloading,
                },
                verified_bytes: item.downloaded_bytes,
                total_bytes: item.total_bytes.unwrap_or(0),
                down_speed: 0.0,
                up_speed: 0.0,
                peers: 0,
                ratio: 0.0,
                is_stream_only: false,
                is_http: true,
            });
        }
        Ok(rows)
    }

    fn row_for(&self, summary: &TorrentSummary) -> TorrentRow {
        let detail = self.inner.engine.get_torrent_detail(&summary.id).ok();
        let (name, uploaded) = match &detail {
            Some(d) => {
                let name = d
                    .files
                    .first()
                    .map(|f| f.path.split('/').next().unwrap_or(&f.path).to_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| summary.id.clone());
                (name, d.uploaded_bytes)
            }
            None => (summary.id.clone(), 0),
        };
        let ratio = if summary.total_bytes > 0 {
            uploaded as f64 / summary.total_bytes as f64
        } else {
            0.0
        };
        TorrentRow {
            id: row_id_for_key(&summary.id),
            info_hash: summary.id.clone(),
            name,
            state: if summary.paused {
                TorrentState::Paused
            } else if summary.finished {
                TorrentState::Seeding
            } else {
                TorrentState::Downloading
            },
            verified_bytes: summary.progress_bytes,
            total_bytes: summary.total_bytes,
            down_speed: 0.0,
            up_speed: 0.0,
            peers: summary.live_peers,
            ratio,
            is_stream_only: false,
            is_http: false,
        }
    }

    /// Set one file's download priority in the engine session. The UI-only `Low`
    /// degrades to `Normal` (the core has three priorities; per-session state).
    pub fn set_file_priority(
        &self,
        info_hash: &str,
        file_index: u32,
        priority: FilePriority,
    ) -> Result<(), String> {
        let core_priority = match priority {
            FilePriority::Skip => torrent_core::FilePriority::Skip,
            FilePriority::High => torrent_core::FilePriority::High,
            FilePriority::Normal | FilePriority::Low => torrent_core::FilePriority::Normal,
        };
        self.inner
            .runtime
            .block_on(
                self.inner
                    .engine
                    .set_file_priority(info_hash, file_index, core_priority),
            )
            .map_err(|e| e.to_string())
    }

    /// Re-announce one torrent's trackers now (the core re-adds it with files kept).
    pub fn force_reannounce(&self, info_hash: &str) -> Result<(), String> {
        self.inner
            .runtime
            .block_on(self.inner.engine.force_reannounce(info_hash))
            .map_err(|e| e.to_string())
    }

    /// Live piece buckets for the torrent's largest file (the detail panel's piece grid).
    /// Bucket values: 0 = no pieces in the group, 1 = some, 2 = all.
    pub fn piece_buckets(&self, info_hash: &str, max_buckets: u32) -> Result<Vec<u8>, String> {
        let detail = self
            .inner
            .engine
            .get_torrent_detail(info_hash)
            .map_err(|e| e.to_string())?;
        let file_index = detail
            .files
            .iter()
            .max_by_key(|f| f.length)
            .map(|f| f.index)
            .unwrap_or(0);
        let map = self
            .inner
            .engine
            .get_piece_map_for_file(info_hash, file_index, max_buckets)
            .map_err(|e| e.to_string())?;
        Ok(map.buckets)
    }

    /// Apply global download/upload caps (bytes/sec; 0 = unlimited) via core settings.
    pub fn set_global_limits(&self, down_bps: u64, up_bps: u64) -> Result<(), String> {
        self.inner
            .engine
            .set_setting_json("global_max_dl_bps", &down_bps.to_string())
            .map_err(|e| e.to_string())?;
        self.inner
            .engine
            .set_setting_json("global_max_ul_bps", &up_bps.to_string())
            .map_err(|e| e.to_string())
    }

    /// Grant an external-player loopback URL for the torrent's first playable file
    /// (or its first file). Returns `(url, file_name)`.
    pub fn external_stream_url(&self, info_hash: &str) -> Result<(String, String), String> {
        let detail = self
            .inner
            .engine
            .get_torrent_detail(info_hash)
            .map_err(|e| e.to_string())?;
        let file = detail
            .files
            .iter()
            .find(|f| is_playable_path(&f.path))
            .or_else(|| detail.files.first())
            .ok_or_else(|| "torrent has no files".to_string())?;
        let session = self
            .inner
            .runtime
            .block_on(
                self.inner
                    .engine
                    .open_external_stream(info_hash, file.index, None),
            )
            .map_err(|e| e.to_string())?;
        Ok((session.stream_url, session.file_name))
    }
}

/// Stable row id for an info hash (hex) or any engine key: first 16 hex chars when
/// available, otherwise FNV-1a. Pure and unit-tested.
pub fn row_id_for_key(key: &str) -> u64 {
    if key.len() >= 16 && key[..16].chars().all(|c| c.is_ascii_hexdigit()) {
        return u64::from_str_radix(&key[..16], 16).unwrap_or(0);
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn is_playable_path(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "mkv"
            | "mp4"
            | "avi"
            | "mov"
            | "webm"
            | "m4v"
            | "ts"
            | "m2ts"
            | "mp3"
            | "m4a"
            | "flac"
            | "opus"
            | "ogg"
            | "wav"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("alirin-bridge-{tag}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn bridge_reports_engine_version() {
        let dir = temp_dir("version");
        let bridge = EngineBridge::new(&dir).expect("engine should init with a valid dir");
        assert!(bridge.version().contains("rqbit"));
        assert!(bridge.version().contains("088b5c98"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bridge_rejects_empty_dir() {
        let err = EngineBridge::new(Path::new("")).unwrap_err();
        assert!(err.contains("engine init failed"));
    }

    #[test]
    fn bridge_self_check_loopback_ok() {
        let dir = temp_dir("selfcheck");
        let bridge = EngineBridge::new(&dir).expect("engine should init");
        let report = bridge.report();
        assert!(report.loopback_ok);
        assert!(report.sqlite_ok);
        assert!(report.data_dir_writable);
        // engine_ready tracks the session: false before start, true after.
        assert!(!report.engine_ready);
        bridge.start().expect("session should start");
        assert!(bridge.report().engine_ready);
        assert!(bridge.self_check_ok());
        bridge.shutdown().expect("session should stop");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bridge_starts_session_and_lists_empty() {
        let dir = temp_dir("start");
        let bridge = EngineBridge::new(&dir).expect("engine should init");
        bridge.start().expect("session should start");
        let rows = bridge.rows().expect("rows should list");
        assert!(rows.is_empty());
        bridge.shutdown().expect("session should stop");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bridge_file_priority_unknown_id_errors() {
        let dir = temp_dir("prio");
        let bridge = EngineBridge::new(&dir).expect("engine should init");
        bridge.start().expect("session should start");
        let err = bridge
            .set_file_priority(&"00".repeat(20), 0, FilePriority::High)
            .expect_err("unknown torrent must error");
        assert!(!err.is_empty());
        bridge.shutdown().expect("session should stop");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn row_id_is_stable_for_infohash() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(row_id_for_key(hash), 0x0123_4567_89ab_cdef);
        assert_eq!(row_id_for_key(hash), row_id_for_key(hash));
        assert_ne!(
            row_id_for_key(hash),
            row_id_for_key("fedcba9876543210fedcba9876543210fedcba98")
        );
        assert_ne!(row_id_for_key("http-1"), 0);
    }
}
