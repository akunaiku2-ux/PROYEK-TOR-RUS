//! Facade API for the torrent engine (`docs/contracts/core-api-spec.md`).
//!
//! Public signatures here are the contract with AGENT-UI. No `librqbit`, `rusqlite`, `reqwest`,
//! `axum` or `hyper` type may appear in them (BAB 13).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use torrent_diag::{DEFAULT_LOG_CAPACITY, RingLogger};
use torrent_engine::adapter::{Engine, EngineConfig, EngineError};
use torrent_engine::policy::MseMode;

/// Errors crossing the facade. Codes are stable (`docs/contracts/events-and-errors.md`).
/// Messages never contain paths, tokens or IP addresses.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TorrentCoreError {
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    #[error("requested TLS mode is not available in this build")]
    UnsupportedTls,
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("not found")]
    NotFound,
    #[error("storage error")]
    Storage,
    #[error("network error")]
    Network,
    #[error("internal error")]
    Internal,
    #[error("session not started")]
    NotStarted,
}

impl TorrentCoreError {
    /// Stable numeric code for FFI and logs.
    pub const fn code(&self) -> u32 {
        match self {
            Self::InvalidConfig(_) => 1001,
            Self::UnsupportedTls => 1002,
            Self::InvalidInput(_) => 2001,
            Self::NotFound => 2002,
            Self::Storage => 3001,
            Self::Network => 4001,
            Self::NotStarted => 1003,
            Self::Internal => 9001,
        }
    }
}

/// How HTTPS certificates are verified (ADR-0003).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TlsMode {
    /// Mozilla root bundle compiled in via `webpki-roots`. Default on every platform.
    #[default]
    WebpkiRoots,
    /// OS verifier. Reserved: not available until the Android JNI path is tested on device.
    PlatformVerifier,
}

/// Network class reported by the platform (BAB 13.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkState {
    Offline,
    Wifi,
    Cellular,
    Ethernet,
}

/// Whether the wifi-only policy pauses transfers (BAB 13.2).
///
/// True only when `wifi_only` is set and the link is cellular or offline. The caller resumes
/// automatically when Wi-Fi or Ethernet returns.
pub fn paused_by_network_policy(wifi_only: bool, state: NetworkState) -> bool {
    wifi_only && matches!(state, NetworkState::Cellular | NetworkState::Offline)
}

/// Configuration for [`TorrentEngine::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreConfig {
    pub data_dir: PathBuf,
    pub tls: TlsMode,
}

/// Result of [`TorrentEngine::self_check`] (`windows.exe --self-check` uses it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfCheckReport {
    pub engine_version: String,
    pub sqlite_version: String,
    /// SQLite is at least 3.54.1 (RUSTSEC-2026-0459).
    pub sqlite_ok: bool,
    /// The data directory exists (or was created) and accepts a file write.
    pub data_dir_writable: bool,
}

impl SelfCheckReport {
    /// True when every check passed.
    pub fn ok(&self) -> bool {
        self.sqlite_ok && self.data_dir_writable
    }
}

/// Snapshot for the diagnostics screen (BAB 12.1). Fields the session will provide later
/// (DHT, port mapping, peer counts) are added with the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkDiagnostics {
    /// `torrent-core <version> / rqbit <version> @<rev>`.
    pub engine_version: String,
    pub sqlite_version: String,
    /// SQLite is at least 3.54.1 (RUSTSEC-2026-0459).
    pub sqlite_ok: bool,
    /// Free bytes on the file system holding the data directory. `None` where the platform has
    /// no check.
    pub data_dir_free_bytes: Option<u64>,
    /// Last network class reported by the platform. `None` until the first report.
    pub network_state: Option<NetworkState>,
}

/// One torrent as the app lists it. `id` is the info hash, lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentSummary {
    pub id: String,
    pub paused: bool,
    pub finished: bool,
    /// Verified bytes only (HC-13), never file sizes on disk.
    pub progress_bytes: u64,
    pub total_bytes: u64,
    pub live_peers: u32,
}

/// Largest `.torrent` file the facade accepts (16 MiB).
pub const MAX_TORRENT_FILE_BYTES: usize = 16 * 1024 * 1024;

/// The engine facade. It holds the configuration, the platform network state, the redacted log
/// buffer, and the session once [`TorrentEngine::start`] has run.
pub struct TorrentEngine {
    data_dir: PathBuf,
    tls: TlsMode,
    network: Mutex<Option<NetworkState>>,
    logs: Mutex<RingLogger>,
    session: Mutex<Option<Arc<Engine>>>,
}

impl std::fmt::Debug for TorrentEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TorrentEngine")
            .field("data_dir", &self.data_dir)
            .field("tls", &self.tls)
            .finish_non_exhaustive()
    }
}

/// Maps an engine error to the facade. Engine messages are not forwarded (they may hold paths).
fn engine_err(error: &EngineError) -> TorrentCoreError {
    match error {
        EngineError::Unknown(_) => TorrentCoreError::NotFound,
        EngineError::NotResolved(_) | EngineError::PrivateTorrent(_) => {
            TorrentCoreError::InvalidInput("torrent refuses this operation now".to_owned())
        }
        EngineError::Engine(_) | EngineError::Registry(_) => TorrentCoreError::Internal,
    }
}

/// A source the engine rejected is bad input. Other failures keep their meaning.
fn add_err(error: &EngineError) -> TorrentCoreError {
    match error {
        EngineError::Engine(_) => {
            TorrentCoreError::InvalidInput("torrent source rejected".to_owned())
        }
        other => engine_err(other),
    }
}

/// Accepts exactly 40 hex digits and returns them in lowercase.
fn parse_info_hash(id: &str) -> Result<String, TorrentCoreError> {
    if id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(id.to_ascii_lowercase())
    } else {
        Err(TorrentCoreError::InvalidInput(
            "torrent id must be 40 hex digits".to_owned(),
        ))
    }
}

/// Maps a poisoned lock to an internal error instead of panicking (HC-08).
fn locked<T>(lock: &Mutex<T>) -> Result<MutexGuard<'_, T>, TorrentCoreError> {
    lock.lock().map_err(|_| TorrentCoreError::Internal)
}

impl TorrentEngine {
    /// Validate the configuration and create the facade.
    pub fn new(config: CoreConfig) -> Result<Self, TorrentCoreError> {
        if config.data_dir.as_os_str().is_empty() {
            return Err(TorrentCoreError::InvalidConfig(
                "data_dir must not be empty".to_owned(),
            ));
        }
        if config.tls == TlsMode::PlatformVerifier {
            return Err(TorrentCoreError::UnsupportedTls);
        }
        Ok(Self {
            data_dir: config.data_dir,
            tls: config.tls,
            network: Mutex::new(None),
            logs: Mutex::new(RingLogger::new(DEFAULT_LOG_CAPACITY, true)),
            session: Mutex::new(None),
        })
    }

    /// Starts the download session under `data_dir/downloads`. Calling it again while a session
    /// runs does nothing. Incoming connections and DHT are off for now (see the facade notes).
    pub async fn start(&self) -> Result<(), TorrentCoreError> {
        if locked(&self.session)?.is_some() {
            return Ok(());
        }
        let downloads = self.data_dir.join("downloads");
        std::fs::create_dir_all(&downloads).map_err(|_| TorrentCoreError::Storage)?;
        let engine = Engine::start(EngineConfig {
            output_dir: downloads,
            mse: MseMode::Enabled,
            listen: None,
            dht: false,
            proxy: None,
            stream: None,
        })
        .await
        .map_err(|e| engine_err(&e))?;
        *locked(&self.session)? = Some(Arc::new(engine));
        Ok(())
    }

    /// Stops the session and drops it. Safe to call when nothing runs.
    pub async fn shutdown(&self) -> Result<(), TorrentCoreError> {
        let session = locked(&self.session)?.take();
        if let Some(engine) = session {
            engine.shutdown().await;
        }
        Ok(())
    }

    fn session(&self) -> Result<Arc<Engine>, TorrentCoreError> {
        locked(&self.session)?
            .clone()
            .ok_or(TorrentCoreError::NotStarted)
    }

    /// Checks the id and that the session holds the torrent. Returns the lowercase hash.
    fn known_id(&self, id: &str) -> Result<(Arc<Engine>, String), TorrentCoreError> {
        let hash = parse_info_hash(id)?;
        let session = self.session()?;
        if session.info_hashes().contains(&hash) {
            Ok((session, hash))
        } else {
            Err(TorrentCoreError::NotFound)
        }
    }

    /// Adds a magnet link and returns the torrent id (its info hash).
    pub async fn add_magnet(&self, uri: &str) -> Result<String, TorrentCoreError> {
        if uri.is_empty() || uri.len() > 8192 {
            return Err(TorrentCoreError::InvalidInput(
                "magnet link length".to_owned(),
            ));
        }
        let session = self.session()?;
        session
            .add_magnet(uri, false)
            .await
            .map_err(|e| add_err(&e))
    }

    /// Adds a `.torrent` file given as bytes and returns the torrent id.
    pub async fn add_torrent_bytes(&self, bytes: Vec<u8>) -> Result<String, TorrentCoreError> {
        if bytes.is_empty() || bytes.len() > MAX_TORRENT_FILE_BYTES {
            return Err(TorrentCoreError::InvalidInput(
                "torrent file size".to_owned(),
            ));
        }
        let session = self.session()?;
        session
            .add_torrent_bytes(bytes, false)
            .await
            .map_err(|e| add_err(&e))
    }

    /// Every torrent in the session, with verified progress.
    pub fn list_torrents(&self) -> Result<Vec<TorrentSummary>, TorrentCoreError> {
        let session = self.session()?;
        let mut out = Vec::new();
        for hash in session.info_hashes() {
            out.push(summary(&session, hash)?);
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    /// One torrent's summary.
    pub fn get_torrent(&self, id: &str) -> Result<TorrentSummary, TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        summary(&session, hash)
    }

    pub async fn pause_torrent(&self, id: &str) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        session.pause(&hash).await.map_err(|e| engine_err(&e))
    }

    pub async fn resume_torrent(&self, id: &str) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        session.unpause(&hash).await.map_err(|e| engine_err(&e))
    }

    /// Removes a torrent. With `delete_files`, its downloaded data goes too.
    pub async fn remove_torrent(
        &self,
        id: &str,
        delete_files: bool,
    ) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        session
            .remove(&hash, delete_files)
            .await
            .map_err(|e| engine_err(&e))
    }

    /// Pauses every torrent. Stops at the first failure.
    pub async fn pause_all(&self) -> Result<(), TorrentCoreError> {
        let session = self.session()?;
        for hash in session.info_hashes() {
            session.pause(&hash).await.map_err(|e| engine_err(&e))?;
        }
        Ok(())
    }

    /// Resumes every torrent. Stops at the first failure.
    pub async fn resume_all(&self) -> Result<(), TorrentCoreError> {
        let session = self.session()?;
        for hash in session.info_hashes() {
            session.unpause(&hash).await.map_err(|e| engine_err(&e))?;
        }
        Ok(())
    }

    /// Download limit for one torrent, in bytes per second. `None` means unlimited.
    pub fn set_torrent_download_limit(
        &self,
        id: &str,
        max_dl_bps: Option<u64>,
    ) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        let limit = match max_dl_bps {
            None => None,
            Some(bps) => Some(u32::try_from(bps).map_err(|_| {
                TorrentCoreError::InvalidInput("download limit above 4 GiB/s".to_owned())
            })?),
        };
        session
            .set_download_limit(&hash, limit)
            .map_err(|e| engine_err(&e))
    }

    /// Sequential download for one torrent: pieces in order, for playback or previews.
    pub fn set_sequential_mode(&self, id: &str, enabled: bool) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        session
            .set_sequential(&hash, enabled)
            .map_err(|e| engine_err(&e))
    }

    /// Records the network class the platform reports (BAB 13.2). The wifi-only policy reads it.
    pub fn notify_network_state(&self, state: NetworkState) -> Result<(), TorrentCoreError> {
        *locked(&self.network)? = Some(state);
        Ok(())
    }

    /// The last reported network class, or `None` before the first report.
    pub fn network_state(&self) -> Result<Option<NetworkState>, TorrentCoreError> {
        Ok(*locked(&self.network)?)
    }

    /// Whether transfers should be paused now under the wifi-only policy. Before the first
    /// report nothing is paused, because the link is unknown.
    pub fn is_paused_by_network_policy(&self, wifi_only: bool) -> Result<bool, TorrentCoreError> {
        Ok(self
            .network_state()?
            .is_some_and(|state| paused_by_network_policy(wifi_only, state)))
    }

    /// Stores one log line. Secrets are removed before it is kept (BAB 12.2).
    pub fn log_line(&self, line: &str) -> Result<(), TorrentCoreError> {
        locked(&self.logs)?.push(line);
        Ok(())
    }

    /// The newest `limit` redacted log lines, oldest first.
    pub fn recent_logs(&self, limit: u32) -> Result<Vec<String>, TorrentCoreError> {
        Ok(locked(&self.logs)?.recent(usize::try_from(limit).unwrap_or(usize::MAX)))
    }

    /// Empties the log buffer.
    pub fn clear_logs(&self) -> Result<(), TorrentCoreError> {
        locked(&self.logs)?.clear();
        Ok(())
    }

    /// Diagnostics snapshot (BAB 12.1). A disk that cannot be checked gives `None` free bytes,
    /// not an error.
    pub fn get_network_diagnostics(&self) -> Result<NetworkDiagnostics, TorrentCoreError> {
        std::fs::create_dir_all(&self.data_dir).map_err(|_| TorrentCoreError::Storage)?;
        let data_dir_free_bytes = torrent_http::disk::available_bytes(&self.data_dir)
            .map_err(|_| TorrentCoreError::Storage)?;
        Ok(NetworkDiagnostics {
            engine_version: self.engine_version(),
            sqlite_version: torrent_db::linked_sqlite_version().to_owned(),
            sqlite_ok: torrent_db::linked_sqlite_ok(),
            data_dir_free_bytes,
            network_state: self.network_state()?,
        })
    }

    /// Engine identity, e.g. `torrent-core 0.1.0 / rqbit 9.1.0 @088b5c98`.
    pub fn engine_version(&self) -> String {
        format!(
            "torrent-core {} / {}",
            env!("CARGO_PKG_VERSION"),
            torrent_engine::pinned_engine_label()
        )
    }

    /// Data directory the engine was created with.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// TLS mode in effect.
    pub fn tls_mode(&self) -> TlsMode {
        self.tls
    }

    /// Checks the SQLite library and that the data directory accepts writes.
    /// Returns a report even when a check fails, so the caller can show which one.
    pub fn self_check(&self) -> Result<SelfCheckReport, TorrentCoreError> {
        std::fs::create_dir_all(&self.data_dir).map_err(|_| TorrentCoreError::Storage)?;
        Ok(SelfCheckReport {
            engine_version: self.engine_version(),
            sqlite_version: torrent_db::linked_sqlite_version().to_owned(),
            sqlite_ok: torrent_db::linked_sqlite_ok(),
            data_dir_writable: dir_accepts_writes(&self.data_dir),
        })
    }
}

fn summary(session: &Engine, hash: String) -> Result<TorrentSummary, TorrentCoreError> {
    let progress = session.progress(&hash).map_err(|e| engine_err(&e))?;
    let paused = session.is_paused(&hash).map_err(|e| engine_err(&e))?;
    Ok(TorrentSummary {
        id: hash,
        paused,
        finished: progress.finished,
        progress_bytes: progress.progress_bytes,
        total_bytes: progress.total_bytes,
        live_peers: progress.live_peers,
    })
}

/// Writes and removes a small probe file. The name carries the process id, so concurrent
/// checks do not collide.
fn dir_accepts_writes(dir: &Path) -> bool {
    let probe = dir.join(format!(".alirin-self-check-{}", std::process::id()));
    let written = std::fs::write(&probe, b"ok").is_ok();
    let _ = std::fs::remove_file(&probe);
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(tls: TlsMode) -> CoreConfig {
        CoreConfig {
            data_dir: PathBuf::from("/tmp/alirin-test"),
            tls,
        }
    }

    #[test]
    fn default_tls_is_webpki_roots() {
        assert_eq!(TlsMode::default(), TlsMode::WebpkiRoots);
    }

    #[test]
    fn empty_data_dir_is_rejected() {
        let err = TorrentEngine::new(CoreConfig {
            data_dir: PathBuf::new(),
            tls: TlsMode::WebpkiRoots,
        })
        .unwrap_err();
        assert_eq!(err.code(), 1001);
    }

    #[test]
    fn platform_verifier_is_reserved() {
        let err = TorrentEngine::new(cfg(TlsMode::PlatformVerifier)).unwrap_err();
        assert_eq!(err, TorrentCoreError::UnsupportedTls);
        assert_eq!(err.code(), 1002);
    }

    #[test]
    fn engine_version_names_the_pinned_engine() {
        let engine = TorrentEngine::new(cfg(TlsMode::WebpkiRoots)).unwrap();
        assert!(engine.engine_version().contains("rqbit 9.1.0 @088b5c98"));
    }

    #[test]
    fn error_codes_match_the_contract() {
        assert_eq!(TorrentCoreError::InvalidInput(String::new()).code(), 2001);
        assert_eq!(TorrentCoreError::NotFound.code(), 2002);
        assert_eq!(TorrentCoreError::Storage.code(), 3001);
        assert_eq!(TorrentCoreError::Network.code(), 4001);
        assert_eq!(TorrentCoreError::Internal.code(), 9001);
    }

    #[test]
    fn wifi_only_pauses_on_cellular_and_offline_only() {
        assert!(paused_by_network_policy(true, NetworkState::Cellular));
        assert!(paused_by_network_policy(true, NetworkState::Offline));
        assert!(!paused_by_network_policy(true, NetworkState::Wifi));
        assert!(!paused_by_network_policy(true, NetworkState::Ethernet));
        assert!(!paused_by_network_policy(false, NetworkState::Cellular));
    }

    fn engine_in_temp(name: &str) -> (TorrentEngine, PathBuf) {
        let dir = std::env::temp_dir().join(format!("alirin-core-{name}-{}", std::process::id()));
        let engine = TorrentEngine::new(CoreConfig {
            data_dir: dir.clone(),
            tls: TlsMode::WebpkiRoots,
        })
        .unwrap();
        (engine, dir)
    }

    #[test]
    fn nothing_is_paused_before_the_first_network_report() {
        let (engine, dir) = engine_in_temp("net-unknown");
        assert_eq!(engine.network_state(), Ok(None));
        assert_eq!(engine.is_paused_by_network_policy(true), Ok(false));
        engine.notify_network_state(NetworkState::Cellular).unwrap();
        assert_eq!(engine.is_paused_by_network_policy(true), Ok(true));
        engine.notify_network_state(NetworkState::Wifi).unwrap();
        assert_eq!(engine.is_paused_by_network_policy(true), Ok(false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn logs_are_redacted_and_clearable() {
        let (engine, dir) = engine_in_temp("logs");
        engine.log_line("Cookie: sid=abc").unwrap();
        engine
            .log_line("fetch http://user:hunter2@t.example/a")
            .unwrap();
        assert_eq!(
            engine.recent_logs(10).unwrap(),
            vec![
                "Cookie: [REDACTED]".to_owned(),
                "fetch http://[REDACTED]:[REDACTED]@t.example/a".to_owned(),
            ]
        );
        engine.clear_logs().unwrap();
        assert!(engine.recent_logs(10).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn diagnostics_report_sqlite_and_engine() {
        let (engine, dir) = engine_in_temp("diag");
        let diag = engine.get_network_diagnostics().unwrap();
        assert!(diag.sqlite_ok);
        assert!(diag.engine_version.contains("rqbit 9.1.0 @088b5c98"));
        assert_eq!(diag.network_state, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn torrent_calls_need_a_started_session() {
        let (engine, dir) = engine_in_temp("needs-start");
        let known = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(engine.list_torrents(), Err(TorrentCoreError::NotStarted));
        assert_eq!(engine.get_torrent(known), Err(TorrentCoreError::NotStarted));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn started_session_lists_nothing_and_rejects_bad_input() {
        let (engine, dir) = engine_in_temp("session");
        engine.start().await.unwrap();
        engine.start().await.unwrap();
        assert_eq!(engine.list_torrents(), Ok(Vec::new()));
        let bad_bytes = engine.add_torrent_bytes(b"not a torrent".to_vec()).await;
        assert_eq!(bad_bytes.unwrap_err().code(), 2001);
        assert_eq!(engine.get_torrent("zz").unwrap_err().code(), 2001);
        let unknown = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(engine.get_torrent(unknown), Err(TorrentCoreError::NotFound));
        assert_eq!(
            engine.pause_torrent(unknown).await,
            Err(TorrentCoreError::NotFound)
        );
        engine.shutdown().await.unwrap();
        assert_eq!(engine.list_torrents(), Err(TorrentCoreError::NotStarted));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn self_check_passes_in_a_writable_directory() {
        let name = format!("alirin-core-selfcheck-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let engine = TorrentEngine::new(CoreConfig {
            data_dir: dir.clone(),
            tls: TlsMode::WebpkiRoots,
        })
        .unwrap();
        let report = engine.self_check().unwrap();
        assert!(report.ok());
        assert!(report.sqlite_ok);
        assert!(report.engine_version.contains("rqbit 9.1.0 @088b5c98"));
        // The probe file is removed again.
        let leftovers = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(leftovers, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
