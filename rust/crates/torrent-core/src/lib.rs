//! Facade API for the torrent engine (`docs/contracts/core-api-spec.md`).
//!
//! Public signatures here are the contract with AGENT-UI. No `librqbit`, `rusqlite`, `reqwest`,
//! `axum` or `hyper` type may appear in them (BAB 13).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tokio::sync::broadcast;
use torrent_db::Db;
use torrent_diag::{DEFAULT_LOG_CAPACITY, RingLogger, RollingLog};
use torrent_engine::adapter::{Engine, EngineConfig, EngineError};
use torrent_engine::stream_book::StreamCacheConfig;

mod control;
mod events;
mod governor;
mod http_downloads;
mod library;
mod rss_poll;
mod settings;
mod stream;
mod tracker_edit;

pub use control::{
    AddTorrentRequest, FileDetail, FileEntry, FilePieceMap, FilePriority, TorrentDetail,
    TorrentListFilter, TorrentPreview, TorrentSource,
};
pub use events::CoreEvent;
pub use http_downloads::{HttpDownloadInfo, HttpDownloadRequest, HttpProbe};
pub use library::{
    PlaybackEntry, ProxyInfo, ProxyInput, ProxyProbe, RssFeedInfo, RssItemInfo, StorageBreakdown,
    StorageStatus,
};
pub use stream::StreamSession;

/// Ledger file inside the data directory.
const DB_FILE: &str = "alirin.db";
/// Log file inside `data_dir/logs`, its size limit, and how many rotated files are kept.
const LOG_FILE: &str = "alirin.log";
const LOG_FILE_BYTES: u64 = 1024 * 1024;
const LOG_FILES_KEPT: usize = 3;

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

/// Grace period before a stream-only file is deleted after its last close (BAB 10.4). The
/// engine clamps it to 30..=60 seconds.
const STREAM_GRACE_SECS: u64 = 30;

/// Caches the platform can clear on its own (BAB 13.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheCategory {
    /// Stream-only files that no stream uses and no pin keeps. Files of a running stream stay.
    StreamCache,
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
    /// A TCP socket can bind on the loopback address (the stream server needs it).
    pub loopback_ok: bool,
    /// The engine session is running.
    pub engine_ready: bool,
}

impl SelfCheckReport {
    /// True when every check passed.
    pub fn ok(&self) -> bool {
        self.sqlite_ok && self.data_dir_writable && self.loopback_ok && self.engine_ready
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
    file_log: Mutex<RollingLog>,
    session: Mutex<Option<Arc<Engine>>>,
    db: Arc<Db>,
    events: broadcast::Sender<CoreEvent>,
    /// Explicit per-torrent download caps, bytes per second, keyed by info hash.
    download_limits: Mutex<HashMap<String, u64>>,
    /// Explicit per-torrent upload caps, bytes per second, keyed by info hash.
    upload_limits: Mutex<HashMap<String, u64>>,
    /// False while the app is in the background. RSS feeds then poll at twice their interval.
    foreground: std::sync::atomic::AtomicBool,
    /// Share rules per torrent, for this session.
    share_rules: Mutex<HashMap<String, control::ShareRule>>,
    /// When each finished torrent was first seen finished, for the seeding time rule.
    seeding_since: Mutex<HashMap<String, Instant>>,
    /// Proxy passwords for this session. Never written to the ledger.
    proxy_passwords: Mutex<HashMap<String, String>>,
    /// Torrents the wifi-only policy paused, so they can be resumed later.
    policy_paused: Mutex<Vec<String>>,
    /// Loopback server for playback URLs. Running only while the session runs.
    stream_server: Mutex<Option<Arc<torrent_stream::StreamServer>>>,
    /// Running direct HTTP downloads, keyed by download id.
    http_tasks: Mutex<HashMap<String, http_downloads::HttpTask>>,
    /// Tracker lists edited in this session, keyed by info hash. Torrents without an entry use
    /// the trackers of their own source.
    tracker_state: Mutex<HashMap<String, Vec<String>>>,
    /// Token of each external stream URL, keyed by stream session id, for revocation.
    external_streams: Mutex<HashMap<String, String>>,
    /// The snapshot ticker of the running session. Shutdown aborts it.
    ticker: Mutex<Option<tokio::task::JoinHandle<()>>>,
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

/// Maps a ledger error. Messages never leave the facade.
fn db_err(error: torrent_db::DbError) -> TorrentCoreError {
    match error {
        torrent_db::DbError::NotFound => TorrentCoreError::NotFound,
        torrent_db::DbError::InvalidValue(_) | torrent_db::DbError::Poisoned => {
            TorrentCoreError::Internal
        }
        _ => TorrentCoreError::Storage,
    }
}

/// Milliseconds since the Unix epoch. A clock before 1970 reads as 0.
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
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
        std::fs::create_dir_all(&config.data_dir).map_err(|_| TorrentCoreError::Storage)?;
        let db = Db::open(&config.data_dir.join(DB_FILE)).map_err(|_| TorrentCoreError::Storage)?;
        let mask_peers = settings::bool_setting(&db, "privacy_mask_peer_ips_in_logs")?;
        let log_dir = config.data_dir.join("logs");
        std::fs::create_dir_all(&log_dir).map_err(|_| TorrentCoreError::Storage)?;
        let file_log = RollingLog::new(log_dir.join(LOG_FILE), LOG_FILE_BYTES, LOG_FILES_KEPT);
        Ok(Self {
            data_dir: config.data_dir,
            tls: config.tls,
            network: Mutex::new(None),
            logs: Mutex::new(RingLogger::new(DEFAULT_LOG_CAPACITY, mask_peers)),
            file_log: Mutex::new(file_log),
            session: Mutex::new(None),
            db: Arc::new(db),
            events: broadcast::channel(events::EVENT_CAPACITY).0,
            download_limits: Mutex::new(HashMap::new()),
            upload_limits: Mutex::new(HashMap::new()),
            foreground: std::sync::atomic::AtomicBool::new(true),
            share_rules: Mutex::new(HashMap::new()),
            seeding_since: Mutex::new(HashMap::new()),
            proxy_passwords: Mutex::new(HashMap::new()),
            policy_paused: Mutex::new(Vec::new()),
            stream_server: Mutex::new(None),
            http_tasks: Mutex::new(HashMap::new()),
            tracker_state: Mutex::new(HashMap::new()),
            external_streams: Mutex::new(HashMap::new()),
            ticker: Mutex::new(None),
        })
    }

    /// Starts the download session under `data_dir/downloads`. Calling it again while a session
    /// runs does nothing. The settings `enable_dht`, `enable_lsd`, `enable_upnp`, `enable_utp`,
    /// `listen_port` and `mse_mode` are read here, so a change applies at the next start.
    /// `listen_port` `0` means no incoming listener.
    pub async fn start(&self) -> Result<(), TorrentCoreError> {
        if locked(&self.session)?.is_some() {
            return Ok(());
        }
        let downloads = self.data_dir.join("downloads");
        std::fs::create_dir_all(&downloads).map_err(|_| TorrentCoreError::Storage)?;
        let mse = settings::mse_mode(&self.db)?;
        let proxy = self.active_proxy()?;
        let dht = settings::bool_setting(&self.db, "enable_dht")?;
        let lsd = settings::bool_setting(&self.db, "enable_lsd")?;
        let upnp = settings::bool_setting(&self.db, "enable_upnp")?;
        let utp = settings::bool_setting(&self.db, "enable_utp")?;
        let pex = settings::bool_setting(&self.db, "enable_pex")?;
        let webseed_enabled = settings::bool_setting(&self.db, "webseed_enabled")?;
        let listen = self.listen_addr()?;
        let quota = settings::int_setting(&self.db, "stream_cache_quota_bytes")?;
        let stream = StreamCacheConfig {
            cache_dir: self.data_dir.join("stream_cache"),
            quota_bytes: u64::try_from(quota).unwrap_or(0),
            grace_secs: STREAM_GRACE_SECS,
        };
        let engine = Engine::start(EngineConfig {
            output_dir: downloads,
            mse,
            listen,
            dht,
            lsd,
            upnp,
            utp,
            pex,
            webseed_enabled,
            proxy,
            stream: Some(stream),
        })
        .await
        .map_err(|e| engine_err(&e))?;
        engine
            .attach_stream_ledger(Arc::clone(&self.db))
            .map_err(|e| engine_err(&e))?;
        let server = torrent_stream::StreamServer::start()
            .await
            .map_err(|_| TorrentCoreError::Network)?;
        let session = Arc::new(engine);
        self.spawn_ticker(Arc::clone(&session))?;
        *locked(&self.session)? = Some(session);
        *locked(&self.stream_server)? = Some(Arc::new(server));
        self.emit(CoreEvent::SessionStarted);
        Ok(())
    }

    /// Stops the session and drops it. Safe to call when nothing runs.
    pub async fn shutdown(&self) -> Result<(), TorrentCoreError> {
        self.stop_http_tasks()?;
        if let Some(task) = locked(&self.ticker)?.take() {
            task.abort();
        }
        let session = locked(&self.session)?.take();
        if let Some(engine) = session {
            engine.shutdown().await;
            *locked(&self.stream_server)? = None;
            locked(&self.external_streams)?.clear();
            locked(&self.policy_paused)?.clear();
            self.emit(CoreEvent::SessionStopped);
        }
        Ok(())
    }

    /// The incoming listener address from `listen_port`. `None` when the port is `0`.
    fn listen_addr(&self) -> Result<Option<SocketAddr>, TorrentCoreError> {
        let port = settings::int_setting(&self.db, "listen_port")?;
        Ok(u16::try_from(port)
            .ok()
            .filter(|p| *p > 0)
            .map(|p| SocketAddr::from(([0, 0, 0, 0], p))))
    }

    /// Disk and cache use for the storage screen (BAB 13.3). The cache figure is zero while the
    /// session is stopped.
    pub fn get_storage_breakdown(&self) -> Result<StorageBreakdown, TorrentCoreError> {
        let status = self.storage_status()?;
        let used = match locked(&self.session)?.clone() {
            Some(session) => session.stream_cache_used_bytes(),
            None => 0,
        };
        Ok(StorageBreakdown {
            data_dir_free_bytes: status.data_dir_free_bytes,
            stream_cache_quota_bytes: status.stream_cache_quota_bytes,
            stream_cache_used_bytes: used,
        })
    }

    /// Runs the stream cache sweep now (BAB 13.3). Only stream-only files past their grace
    /// period or over the quota are removed. Returns the bytes freed. Needs a running session.
    pub async fn evict_stream_cache_now(&self) -> Result<u64, TorrentCoreError> {
        let session = self.session()?;
        let before = session.stream_cache_used_bytes();
        session
            .sweep_stream_cache()
            .await
            .map_err(|e| engine_err(&e))?;
        Ok(before.saturating_sub(session.stream_cache_used_bytes()))
    }

    /// Clears one cache category now (BAB 13.3). Returns the bytes freed. Needs a running
    /// session.
    pub async fn clear_cache_category(
        &self,
        category: CacheCategory,
    ) -> Result<u64, TorrentCoreError> {
        match category {
            CacheCategory::StreamCache => {
                let session = self.session()?;
                let before = session.stream_cache_used_bytes();
                session
                    .clear_stream_cache()
                    .await
                    .map_err(|e| engine_err(&e))?;
                Ok(before.saturating_sub(session.stream_cache_used_bytes()))
            }
        }
    }

    /// Adds a torrent whose files are streamed and then removed (BAB 10.4). Its files go to the
    /// stream cache, which the cleaner removes after the grace period. Only `.torrent` bytes are
    /// accepted. Returns the info hash. Needs a running session.
    pub async fn add_stream_only_torrent(
        &self,
        bytes: Vec<u8>,
    ) -> Result<String, TorrentCoreError> {
        let session = self.session()?;
        session
            .add_stream_only_bytes(bytes, false)
            .await
            .map_err(|e| engine_err(&e))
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

    /// Number of torrents that are running: not paused and not finished.
    fn active_count(&self, session: &Engine) -> Result<usize, TorrentCoreError> {
        let mut active = 0;
        for hash in session.info_hashes() {
            let paused = session.is_paused(&hash).map_err(|e| engine_err(&e))?;
            let finished = session
                .progress(&hash)
                .map_err(|e| engine_err(&e))?
                .finished;
            if !paused && !finished {
                active += 1;
            }
        }
        Ok(active)
    }

    /// The `max_concurrent_torrents` setting.
    fn max_concurrent(&self) -> Result<u32, TorrentCoreError> {
        let max = settings::int_setting(&self.db, "max_concurrent_torrents")?;
        Ok(u32::try_from(max).unwrap_or(1))
    }

    /// Whether one more torrent would go over the cap.
    fn at_capacity(&self, session: &Engine) -> Result<bool, TorrentCoreError> {
        Ok(!governor::can_activate(
            self.active_count(session)?,
            self.max_concurrent()?,
        ))
    }

    /// Settings applied to a torrent right after it is added.
    fn after_add(&self, session: &Engine, hash: &str) -> Result<(), TorrentCoreError> {
        if settings::bool_setting(&self.db, "sequential_default")? {
            session
                .set_sequential(hash, true)
                .map_err(|e| engine_err(&e))?;
        }
        self.apply_download_limit(session, hash)?;
        if settings::bool_setting(&self.db, "no_seed_default")? {
            self.set_share_limits(hash, None, None, true)?;
        }
        self.emit(CoreEvent::TorrentAdded {
            id: hash.to_owned(),
        });
        Ok(())
    }

    /// Adds a magnet link and returns the torrent id (its info hash). When the active cap is
    /// full, the torrent is added paused and waits for a slot.
    pub async fn add_magnet(&self, uri: &str) -> Result<String, TorrentCoreError> {
        if uri.is_empty() || uri.len() > 8192 {
            return Err(TorrentCoreError::InvalidInput(
                "magnet link length".to_owned(),
            ));
        }
        let session = self.session()?;
        let paused = self.at_capacity(&session)?;
        let id = session
            .add_magnet(uri, paused)
            .await
            .map_err(|e| add_err(&e))?;
        self.after_add(&session, &id)?;
        Ok(id)
    }

    /// Adds a `.torrent` file given as bytes and returns the torrent id.
    pub async fn add_torrent_bytes(&self, bytes: Vec<u8>) -> Result<String, TorrentCoreError> {
        if bytes.is_empty() || bytes.len() > MAX_TORRENT_FILE_BYTES {
            return Err(TorrentCoreError::InvalidInput(
                "torrent file size".to_owned(),
            ));
        }
        let session = self.session()?;
        let paused = self.at_capacity(&session)?;
        let id = session
            .add_torrent_bytes(bytes, paused)
            .await
            .map_err(|e| add_err(&e))?;
        self.after_add(&session, &id)?;
        Ok(id)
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
        session.pause(&hash).await.map_err(|e| engine_err(&e))?;
        self.emit(CoreEvent::TorrentPaused { id: hash });
        Ok(())
    }

    /// Resumes one torrent. Refused when the active cap is full and it is paused.
    pub async fn resume_torrent(&self, id: &str) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        let paused = session.is_paused(&hash).map_err(|e| engine_err(&e))?;
        if paused && self.at_capacity(&session)? {
            return Err(TorrentCoreError::InvalidInput(
                "active torrent limit reached; pause another torrent first".to_owned(),
            ));
        }
        session.unpause(&hash).await.map_err(|e| engine_err(&e))?;
        self.emit(CoreEvent::TorrentResumed { id: hash });
        Ok(())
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
            .map_err(|e| engine_err(&e))?;
        locked(&self.download_limits)?.remove(&hash);
        self.emit(CoreEvent::TorrentRemoved { id: hash });
        Ok(())
    }

    /// Pauses every torrent. Stops at the first failure.
    pub async fn pause_all(&self) -> Result<(), TorrentCoreError> {
        let session = self.session()?;
        for hash in session.info_hashes() {
            session.pause(&hash).await.map_err(|e| engine_err(&e))?;
        }
        Ok(())
    }

    /// Resumes paused torrents until the active cap is full. The rest stay paused. Stops at the
    /// first failure.
    pub async fn resume_all(&self) -> Result<(), TorrentCoreError> {
        let session = self.session()?;
        let max = self.max_concurrent()?;
        let mut active = self.active_count(&session)?;
        for hash in session.info_hashes() {
            if !session.is_paused(&hash).map_err(|e| engine_err(&e))? {
                continue;
            }
            if !governor::can_activate(active, max) {
                break;
            }
            session.unpause(&hash).await.map_err(|e| engine_err(&e))?;
            active += 1;
            self.emit(CoreEvent::TorrentResumed { id: hash });
        }
        Ok(())
    }

    /// Download limit for one torrent, in bytes per second. `None` or `0` means no own limit.
    /// The global cap (`global_max_dl_bps`) still applies, and the smaller cap wins.
    pub fn set_torrent_download_limit(
        &self,
        id: &str,
        max_dl_bps: Option<u64>,
    ) -> Result<(), TorrentCoreError> {
        let (session, hash) = self.known_id(id)?;
        {
            let mut limits = locked(&self.download_limits)?;
            match max_dl_bps.filter(|bps| *bps > 0) {
                Some(bps) => limits.insert(hash.clone(), bps),
                None => limits.remove(&hash),
            };
        }
        self.apply_download_limit(&session, &hash)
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
        self.emit(CoreEvent::NetworkStateChanged(state));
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

    /// Stores one log line in the buffer and in the rolling file under `data_dir/logs`. Secrets
    /// are removed before either copy is kept (BAB 12.2). A failed file write does not fail the
    /// call, because the buffer still has the line.
    pub fn log_line(&self, line: &str) -> Result<(), TorrentCoreError> {
        let mask = {
            let mut logs = locked(&self.logs)?;
            logs.push(line);
            logs.mask_peer_ips()
        };
        let _ = locked(&self.file_log)?.write_line(line, mask);
        Ok(())
    }

    /// The newest `limit` redacted log lines, oldest first.
    pub fn recent_logs(&self, limit: u32) -> Result<Vec<String>, TorrentCoreError> {
        Ok(locked(&self.logs)?.recent(usize::try_from(limit).unwrap_or(usize::MAX)))
    }

    /// Empties the in-memory buffer. The log file is kept.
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

    /// Checks SQLite, the data directory, the loopback bind, and that the engine is running.
    /// Returns a report even when a check fails, so the caller can show which one.
    pub fn self_check(&self) -> Result<SelfCheckReport, TorrentCoreError> {
        std::fs::create_dir_all(&self.data_dir).map_err(|_| TorrentCoreError::Storage)?;
        Ok(SelfCheckReport {
            engine_version: self.engine_version(),
            sqlite_version: torrent_db::linked_sqlite_version().to_owned(),
            sqlite_ok: torrent_db::linked_sqlite_ok(),
            data_dir_writable: dir_accepts_writes(&self.data_dir),
            loopback_ok: std::net::TcpListener::bind("127.0.0.1:0").is_ok(),
            engine_ready: locked(&self.session)?.is_some(),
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
    fn logs_are_written_to_the_rolling_file_redacted() {
        let (engine, dir) = engine_in_temp("log-file");
        engine.log_line("Cookie: sid=abc").unwrap();
        engine.log_line("peer 10.1.2.3").unwrap();
        let text = std::fs::read_to_string(dir.join("logs").join(LOG_FILE)).unwrap();
        assert!(text.contains("Cookie: [REDACTED]"));
        assert!(text.contains("10.1.*.*"));
        assert!(!text.contains("sid=abc"));
        assert!(!text.contains("10.1.2.3"));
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
        // Keep the test off the public DHT network.
        engine
            .set_setting("enable_dht", serde_json::json!(false))
            .unwrap();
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

    #[tokio::test(flavor = "multi_thread")]
    async fn self_check_passes_in_a_writable_directory() {
        let name = format!("alirin-core-selfcheck-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let engine = TorrentEngine::new(CoreConfig {
            data_dir: dir.clone(),
            tls: TlsMode::WebpkiRoots,
        })
        .unwrap();
        engine.start().await.unwrap();
        let report = engine.self_check().unwrap();
        assert!(report.ok());
        assert!(report.sqlite_ok);
        assert!(report.loopback_ok);
        assert!(report.engine_ready);
        assert!(report.engine_version.contains("rqbit 9.1.0 @088b5c98"));
        // The probe file is removed again. The ledger files are not probes.
        let leftovers = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(".alirin-self-check")
            })
            .count();
        assert_eq!(leftovers, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_are_checked_before_they_are_stored() {
        use serde_json::json;
        let (engine, dir) = engine_in_temp("settings");
        assert_eq!(engine.get_setting("wifi_only"), Ok(json!(false)));
        assert_eq!(
            engine.get_setting("no_such_key").unwrap_err(),
            TorrentCoreError::NotFound
        );
        assert_eq!(
            engine
                .set_setting("max_concurrent_torrents", json!(0))
                .unwrap_err()
                .code(),
            2001
        );
        assert_eq!(
            engine
                .set_setting("mse_mode", json!("maybe"))
                .unwrap_err()
                .code(),
            2001
        );
        assert_eq!(
            engine
                .set_setting("no_such_key", json!(1))
                .unwrap_err()
                .code(),
            2001
        );
        engine.set_setting("wifi_only", json!(true)).unwrap();
        assert_eq!(engine.get_setting("wifi_only"), Ok(json!(true)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_import_is_all_or_nothing() {
        use serde_json::json;
        let (engine, dir) = engine_in_temp("settings-import");
        let bad = r#"{"listen_port": 6881, "listen_port_typo": 1}"#;
        assert_eq!(engine.import_settings(bad).unwrap_err().code(), 2001);
        assert_eq!(engine.get_setting("listen_port"), Ok(json!(0)));
        let exported = engine.export_settings().unwrap();
        assert!(exported.contains("\"listen_port\": 0"));
        let good = r#"{"listen_port": 6881, "wifi_only": true}"#;
        assert_eq!(engine.import_settings(good), Ok(2));
        assert_eq!(engine.get_setting("listen_port"), Ok(json!(6881)));
        assert_eq!(engine.import_settings("[]").unwrap_err().code(), 2001);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_changes_are_announced() {
        use serde_json::json;
        let (engine, dir) = engine_in_temp("settings-events");
        let mut rx = engine.subscribe();
        engine.set_setting("enable_pex", json!(false)).unwrap();
        assert_eq!(
            rx.try_recv(),
            Ok(CoreEvent::SettingChanged {
                key: "enable_pex".to_owned()
            })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn proxy_password_is_never_written_to_disk() {
        let (engine, dir) = engine_in_temp("proxy-secret");
        let id = engine
            .add_proxy(ProxyInput {
                label: "office".to_owned(),
                kind: "socks5h".to_owned(),
                host: "10.0.0.2".to_owned(),
                port: 1080,
                username: Some("ana".to_owned()),
                password: Some("hunter2-secret".to_owned()),
            })
            .unwrap();
        let listed = engine.list_proxies().unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].has_password);
        assert!(!listed[0].is_active);
        engine.set_active_proxy(Some(&id)).unwrap();
        assert!(engine.list_proxies().unwrap()[0].is_active);
        assert_eq!(
            engine.set_active_proxy(Some("proxy-missing")).unwrap_err(),
            TorrentCoreError::NotFound
        );
        // Every file under the data directory, including the log folder, is checked.
        let mut pending = vec![dir.clone()];
        while let Some(folder) = pending.pop() {
            for entry in std::fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                let bytes = std::fs::read(&path).unwrap();
                let text = String::from_utf8_lossy(&bytes);
                assert!(!text.contains("hunter2-secret"), "{}", path.display());
            }
        }
        engine.remove_proxy(&id).unwrap();
        assert!(engine.list_proxies().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn proxy_input_is_checked() {
        let (engine, dir) = engine_in_temp("proxy-bad");
        let base = ProxyInput {
            label: "p".to_owned(),
            kind: "socks5".to_owned(),
            host: "10.0.0.2".to_owned(),
            port: 1080,
            username: None,
            password: None,
        };
        let bad_kind = ProxyInput {
            kind: "ftp".to_owned(),
            ..base.clone()
        };
        assert_eq!(engine.add_proxy(bad_kind).unwrap_err().code(), 2001);
        let zero_port = ProxyInput { port: 0, ..base };
        assert_eq!(engine.add_proxy(zero_port).unwrap_err().code(), 2001);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_breakdown_has_no_cache_use_without_a_session() {
        let (engine, dir) = engine_in_temp("storage-breakdown");
        let status = engine.storage_status().unwrap();
        let breakdown = engine.get_storage_breakdown().unwrap();
        assert_eq!(breakdown.stream_cache_used_bytes, 0);
        assert_eq!(
            breakdown.stream_cache_quota_bytes,
            status.stream_cache_quota_bytes
        );
        // Free space moves while other tests write to disk, so only check that both calls
        // report it the same way (it is `None` where the platform cannot tell).
        assert_eq!(
            breakdown.data_dir_free_bytes.is_some(),
            status.data_dir_free_bytes.is_some()
        );
        drop(dir);
    }

    #[test]
    fn update_settings_applies_only_the_patch_keys() {
        let (engine, dir) = engine_in_temp("update-settings");
        let patch = r#"{"privacy_mask_peer_ips_in_logs": false}"#;
        let stored = engine.update_settings(patch);
        assert_eq!(stored.unwrap(), 1);
        let value = engine.get_setting("privacy_mask_peer_ips_in_logs");
        assert_eq!(value.unwrap(), serde_json::json!(false));
        let unknown = engine.update_settings(r#"{"no_such_key": 1}"#);
        assert!(unknown.is_err());
        assert!(engine.update_settings("[1]").is_err());
        drop(dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn clear_cache_needs_a_running_session() {
        let (engine, dir) = engine_in_temp("clear-cache-stopped");
        let result = engine
            .clear_cache_category(CacheCategory::StreamCache)
            .await;
        assert!(matches!(result, Err(TorrentCoreError::NotStarted)));
        drop(dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stream_only_add_refuses_bytes_that_are_not_a_torrent() {
        let (engine, dir) = engine_in_temp("stream-only-bad");
        engine.start().await.unwrap();
        let result = engine
            .add_stream_only_torrent(b"not a torrent".to_vec())
            .await;
        assert!(result.is_err());
        engine.shutdown().await.unwrap();
        drop(dir);
    }

    /// A minimal single-file `.torrent` with one zeroed piece. The parser checks the structure
    /// only, so the piece hash does not need to match any data.
    fn sample_torrent(name: &str) -> Vec<u8> {
        let mut info = format!("d6:lengthi16384e4:name{}:{}", name.len(), name).into_bytes();
        info.extend_from_slice(b"12:piece lengthi16384e6:pieces20:");
        info.extend_from_slice(&[0u8; 20]);
        info.push(b'e');
        let mut out = b"d4:info".to_vec();
        out.extend_from_slice(&info);
        out.push(b'e');
        out
    }

    fn row_count(db: &Db) -> usize {
        torrent_db::repo::list_torrents(db).unwrap().len()
    }

    /// Stream-only ledger persistence across a restart (BAB 10.4): the torrent row and the cache
    /// entry survive, the cache bytes are recounted from the ledger, a folder that an entry refers
    /// to is kept, and an unreferenced folder is removed.
    #[tokio::test(flavor = "multi_thread")]
    async fn stream_only_ledger_survives_a_restart() {
        // Clean up before the engine opens its database. Removing the folder after that would
        // unlink the open database file, and the second session would start from an empty file.
        let dir =
            std::env::temp_dir().join(format!("alirin-core-stream-ledger-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let engine = TorrentEngine::new(CoreConfig {
            data_dir: dir.clone(),
            tls: TlsMode::WebpkiRoots,
        })
        .unwrap();
        engine.start().await.unwrap();
        let hash = engine
            .add_stream_only_torrent(sample_torrent("ledger-restart"))
            .await
            .unwrap();
        let row = torrent_db::repo::get_torrent_by_hash(&engine.db, &hash)
            .unwrap()
            .expect("the add writes a ledger row");
        assert_eq!(row.run_mode, "stream_only");

        // A cache entry with a real file, as a finished stream would leave it.
        let cache = dir.join("stream_cache");
        let folder = cache.join("stream_tmp").join(&hash);
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("episode.mkv");
        std::fs::write(&file, vec![0u8; 16384]).unwrap();
        torrent_db::repo::upsert_stream_entry(
            &engine.db,
            &torrent_db::repo::StreamEntryRow {
                id: "se-restart".to_owned(),
                torrent_id: row.id.clone(),
                file_index: 0,
                local_path: file.to_string_lossy().into_owned(),
                allocated_bytes: 16384,
                keep_pinned: false,
                active_handles: 0,
                last_accessed_at_ms: 0,
                created_at_ms: 0,
            },
        )
        .unwrap();
        let orphan = cache
            .join("stream_tmp")
            .join("0000000000000000000000000000000000000000");
        std::fs::create_dir_all(&orphan).unwrap();
        let rows_before_shutdown = row_count(&engine.db);
        engine.shutdown().await.unwrap();
        let rows_after_shutdown = row_count(&engine.db);
        drop(engine);

        // Second session on the same data directory.
        let engine = TorrentEngine::new(CoreConfig {
            data_dir: dir.clone(),
            tls: TlsMode::WebpkiRoots,
        })
        .unwrap();
        let rows_before_start = row_count(&engine.db);
        engine.start().await.unwrap();
        let rows_after_start = row_count(&engine.db);
        let again = torrent_db::repo::get_torrent_by_hash(&engine.db, &hash)
            .unwrap()
            .unwrap_or_else(|| {
                panic!(
                    "ledger row lost: rows before_shutdown={rows_before_shutdown} \
                     after_shutdown={rows_after_shutdown} before_start={rows_before_start} \
                     after_start={rows_after_start} hash={hash}"
                )
            });
        assert_eq!(again.run_mode, "stream_only");
        let entries = torrent_db::repo::list_stream_entries(&engine.db).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].allocated_bytes, 16384);
        let storage = engine.get_storage_breakdown().unwrap();
        assert_eq!(storage.stream_cache_used_bytes, 16384);
        assert!(folder.is_dir(), "a folder that an entry refers to is kept");
        assert!(!orphan.exists(), "an unreferenced folder is removed");
        engine.shutdown().await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Tracker add and remove on a live torrent (BAB 7, 13.3). The list is kept in the session.
    /// A duplicate add is not an error, and a second remove reports `NotFound`.
    #[tokio::test(flavor = "multi_thread")]
    async fn tracker_edits_add_and_remove_on_a_live_torrent() {
        let dir = std::env::temp_dir().join(format!("alirin-tracker-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let engine = TorrentEngine::new(CoreConfig {
            data_dir: dir.clone(),
            tls: TlsMode::WebpkiRoots,
        })
        .unwrap();
        engine.start().await.unwrap();
        let id = engine
            .add_torrent_bytes(sample_torrent("tracker-edit"))
            .await
            .unwrap();
        assert!(engine.list_trackers(&id).unwrap().is_empty());

        let url = "udp://tracker.example.test:6969/announce";
        engine.add_tracker(&id, url).await.unwrap();
        assert_eq!(engine.list_trackers(&id).unwrap(), vec![url.to_owned()]);
        // A tracker already in the list is not an error and is not listed twice.
        engine.add_tracker(&id, url).await.unwrap();
        assert_eq!(engine.list_trackers(&id).unwrap(), vec![url.to_owned()]);

        engine.remove_tracker(&id, url).await.unwrap();
        assert!(engine.list_trackers(&id).unwrap().is_empty());
        assert_eq!(
            engine.remove_tracker(&id, url).await,
            Err(TorrentCoreError::NotFound)
        );
        engine.shutdown().await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `no_seed_default` gives every torrent added afterwards the no-seed rule (BAB 13.3).
    #[tokio::test(flavor = "multi_thread")]
    async fn no_seed_default_applies_to_new_torrents() {
        let (engine, dir) = engine_in_temp("no-seed-default");
        let _ = std::fs::remove_dir_all(&dir);
        engine.start().await.unwrap();
        engine
            .set_setting("no_seed_default", serde_json::json!(true))
            .unwrap();
        let id = engine
            .add_torrent_bytes(sample_torrent("no-seed-default"))
            .await
            .unwrap();
        assert!(engine.get_torrent_detail(&id).unwrap().no_seed);
        engine.shutdown().await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn ticker_sends_snapshots_to_a_subscriber() {
        let (engine, dir) = engine_in_temp("ticker");
        engine.start().await.unwrap();
        let mut events = engine.subscribe();
        let wait = async {
            loop {
                if let Ok(CoreEvent::TorrentsTick { .. }) = events.recv().await {
                    break;
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(5), wait)
            .await
            .expect("a snapshot within 5 seconds");
        engine.shutdown().await.unwrap();
        drop(dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn evict_needs_a_running_session() {
        let (engine, dir) = engine_in_temp("evict-stopped");
        let result = engine.evict_stream_cache_now().await;
        assert!(matches!(result, Err(TorrentCoreError::NotStarted)));
        drop(dir);
    }

    #[test]
    fn playback_position_is_saved_and_listed() {
        let (engine, dir) = engine_in_temp("playback");
        let entry = PlaybackEntry {
            media_key: format!("{}:0", "ab".repeat(20)),
            torrent_id: Some("ab".repeat(20)),
            file_index: Some(0),
            title: "episode.mkv".to_owned(),
            duration_ms: 1_200_000,
            position_ms: 300_000,
            completed: false,
            selected_subtitle: None,
            selected_audio: None,
            playback_speed: 1.25,
            updated_at_ms: 0,
        };
        engine.save_playback(entry.clone()).unwrap();
        let listed = engine.continue_watching(10).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].position_ms, 300_000);
        assert!(listed[0].updated_at_ms > 0);
        let past_end = PlaybackEntry {
            position_ms: 2_000_000,
            ..entry.clone()
        };
        assert_eq!(engine.save_playback(past_end).unwrap_err().code(), 2001);
        assert_eq!(engine.clear_playback(None), Ok(1));
        assert!(engine.continue_watching(10).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rss_feeds_are_checked_and_listed() {
        let (engine, dir) = engine_in_temp("rss");
        let url = "https://feeds.example.com/rss.xml";
        let id = engine.add_rss_feed(url, "Example", 10).unwrap();
        let feeds = engine.list_rss_feeds().unwrap();
        assert_eq!(feeds.len(), 1);
        assert_eq!(feeds[0].poll_interval_secs, 300);
        assert_eq!(
            engine.add_rss_feed(url, "Again", 600).unwrap_err().code(),
            2001
        );
        assert_eq!(
            engine
                .add_rss_feed("not a url", "Bad", 600)
                .unwrap_err()
                .code(),
            2001
        );
        engine.set_rss_feed_enabled(&id, false).unwrap();
        assert!(!engine.list_rss_feeds().unwrap()[0].is_enabled);
        assert_eq!(engine.list_rss_items(&id, 10).unwrap(), Vec::new());
        engine.remove_rss_feed(&id).unwrap();
        assert!(engine.list_rss_feeds().unwrap().is_empty());
        assert_eq!(
            engine.remove_rss_feed(&id).unwrap_err(),
            TorrentCoreError::NotFound
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_reports_the_default_stream_quota() {
        let (engine, dir) = engine_in_temp("storage");
        let status = engine.storage_status().unwrap();
        assert_eq!(status.stream_cache_quota_bytes, 4 * 1024 * 1024 * 1024);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn network_policy_without_a_session_only_reports() {
        let (engine, dir) = engine_in_temp("policy");
        engine
            .set_setting("wifi_only", serde_json::json!(true))
            .unwrap();
        engine.notify_network_state(NetworkState::Cellular).unwrap();
        assert_eq!(engine.apply_network_policy().await, Ok(true));
        engine.notify_network_state(NetworkState::Wifi).unwrap();
        assert_eq!(engine.apply_network_policy().await, Ok(false));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
