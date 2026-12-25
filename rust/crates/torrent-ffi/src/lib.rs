//! UniFFI boundary for `torrent-core` (`docs/contracts/uniffi-contract.md`).
//!
//! Every exported function and method runs inside `catch_unwind` (HC-08). A panic becomes
//! `FfiError::Internal` (9001) with no internal detail. Records use `u64` for byte counts and
//! `u32` for indices. Paths cross as UTF-8 `String`s.
//!
//! The facade's session calls are async. `TorrentEngine` owns a Tokio runtime and blocks on them,
//! so the Kotlin side calls plain functions from a background dispatcher.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod fd_bridge;

/// How often a running session checks for due RSS feeds (BAB 11). Each feed still waits for its
/// own interval.
const RSS_CHECK_INTERVAL: Duration = Duration::from_secs(60);

use tokio::sync::broadcast::error::RecvError;

/// Error across the boundary. Flat, with a stable numeric code in the message
/// (`docs/contracts/events-and-errors.md`). The message never carries paths, tokens or IPs.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum FfiError {
    InvalidConfig,
    UnsupportedTls,
    InvalidInput,
    NotFound,
    Storage,
    Network,
    NotStarted,
    Internal,
}

impl FfiError {
    /// Stable numeric code.
    pub const fn code(&self) -> u32 {
        match self {
            Self::InvalidConfig => 1001,
            Self::UnsupportedTls => 1002,
            Self::NotStarted => 1003,
            Self::InvalidInput => 2001,
            Self::NotFound => 2002,
            Self::Storage => 3001,
            Self::Network => 4001,
            Self::Internal => 9001,
        }
    }
}

impl std::fmt::Display for FfiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::InvalidConfig => "invalid configuration",
            Self::UnsupportedTls => "requested TLS mode is not available in this build",
            Self::NotStarted => "session not started",
            Self::InvalidInput => "invalid input",
            Self::NotFound => "not found",
            Self::Storage => "storage error",
            Self::Network => "network error",
            Self::Internal => "internal error",
        };
        write!(f, "{} {text}", self.code())
    }
}

impl std::error::Error for FfiError {}

impl From<torrent_core::TorrentCoreError> for FfiError {
    fn from(error: torrent_core::TorrentCoreError) -> Self {
        match error {
            torrent_core::TorrentCoreError::InvalidConfig(_) => Self::InvalidConfig,
            torrent_core::TorrentCoreError::UnsupportedTls => Self::UnsupportedTls,
            torrent_core::TorrentCoreError::InvalidInput(_) => Self::InvalidInput,
            torrent_core::TorrentCoreError::NotFound => Self::NotFound,
            torrent_core::TorrentCoreError::Storage => Self::Storage,
            torrent_core::TorrentCoreError::Network => Self::Network,
            torrent_core::TorrentCoreError::NotStarted => Self::NotStarted,
            torrent_core::TorrentCoreError::Internal => Self::Internal,
        }
    }
}

/// Takes the value out of a lock-protected slot.
fn take_slot<T>(slot: &Mutex<Option<T>>) -> Result<Option<T>, FfiError> {
    Ok(slot.lock().map_err(|_| FfiError::Internal)?.take())
}

/// Runs `f` and turns a panic into `FfiError::Internal`.
fn guard<T>(f: impl FnOnce() -> Result<T, FfiError>) -> Result<T, FfiError> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(Err(FfiError::Internal))
}

/// How HTTPS certificates are verified (ADR-0003).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TlsMode {
    WebpkiRoots,
    /// Reserved: rejected until the Android JNI path is tested on device.
    PlatformVerifier,
}

/// Network class reported by the platform (BAB 13.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NetworkState {
    Offline,
    Wifi,
    Cellular,
    Ethernet,
}

/// Configuration for `TorrentEngine::new`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CoreConfig {
    pub data_dir: String,
    pub tls: TlsMode,
}

/// Result of `TorrentEngine::self_check`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SelfCheckReport {
    pub engine_version: String,
    pub sqlite_version: String,
    pub sqlite_ok: bool,
    pub data_dir_writable: bool,
    pub loopback_ok: bool,
    pub engine_ready: bool,
    /// True when every check passed.
    pub ok: bool,
}

/// Snapshot for the diagnostics screen (BAB 12.1).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NetworkDiagnostics {
    pub engine_version: String,
    pub sqlite_version: String,
    pub sqlite_ok: bool,
    /// `None` where the platform has no disk check.
    pub data_dir_free_bytes: Option<u64>,
    /// `None` until the platform first reports a network class.
    pub network_state: Option<NetworkState>,
}

/// One torrent as the app lists it. `id` is the info hash, lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TorrentSummary {
    pub id: String,
    pub paused: bool,
    pub finished: bool,
    pub progress_bytes: u64,
    pub total_bytes: u64,
    pub live_peers: u32,
}

/// The engine handle held by the app. Methods take `&self`, so the handle is shared with `Arc`.
#[derive(uniffi::Object)]
pub struct TorrentEngine {
    inner: Arc<torrent_core::TorrentEngine>,
    runtime: tokio::runtime::Runtime,
    /// The platform listener, held strongly only here. The forwarding task holds a `Weak`, so
    /// the task never keeps the platform object alive. `shutdown` takes and drops it (BAB 14.3).
    listener: Mutex<Option<Arc<dyn EventListener>>>,
    /// Forwards events to `listener`. Replaced by each new listener and aborted on shutdown.
    listener_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// Polls due RSS feeds while the session runs. Aborted on shutdown.
    rss_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

/// Facade event for the platform. Ids and flags only.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AppEvent {
    SessionStarted,
    SessionStopped,
    TorrentAdded { id: String },
    TorrentRemoved { id: String },
    TorrentPaused { id: String },
    TorrentResumed { id: String },
    NetworkStateChanged { state: NetworkState },
    NetworkPolicyChanged { paused: bool },
    SettingChanged { key: String },
    ProxyChanged,
    RssChanged,
    TorrentsTick {
        torrents: Vec<TorrentSummary>,
    },
}

/// Caches the app can clear (BAB 13.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CacheCategory {
    StreamCache,
}

/// Implemented by the platform. Called from a background task, never from the UI thread.
#[uniffi::export(with_foreign)]
pub trait EventListener: Send + Sync {
    fn on_event(&self, event: AppEvent);
}

/// A playback URL granted by the stream server. Revoke it with `close_stream`.
/// Priority of one file. `Skip` files are not downloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FilePriority {
    Skip,
    Normal,
    High,
}

/// Input for `TorrentEngine::add_torrent`. Set exactly one of `magnet`, `torrent_bytes` and
/// `torrent_path`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AddTorrentRecord {
    pub magnet: Option<String>,
    pub torrent_bytes: Option<Vec<u8>>,
    pub torrent_path: Option<String>,
    pub start_paused: bool,
}

/// Filters for `TorrentEngine::list_torrents_filtered`. `None` matches both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct TorrentListFilterRecord {
    pub paused: Option<bool>,
    pub finished: Option<bool>,
}

/// One file of a torrent.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FileEntryRecord {
    pub index: u32,
    pub path: String,
    pub length: u64,
}

/// What a torrent contains, read before it is added.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TorrentPreviewRecord {
    pub total_bytes: u64,
    /// Private torrents refuse new trackers.
    pub is_private: bool,
    pub files: Vec<FileEntryRecord>,
}

/// One file of a torrent in the session.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FileDetailRecord {
    pub index: u32,
    pub path: String,
    pub length: u64,
    pub priority: FilePriority,
}

/// Piece states of one file. Each bucket is `0` none there, `1` some there, `2` all there.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FilePieceMapRecord {
    pub file_index: u32,
    pub piece_count: u32,
    pub buckets: Vec<u8>,
}

/// Details of one torrent: summary, files, uploaded bytes and limits.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct TorrentDetailRecord {
    pub summary: TorrentSummary,
    pub uploaded_bytes: u64,
    pub files: Vec<FileDetailRecord>,
    pub share_ratio_limit: Option<f64>,
    pub seed_time_limit_secs: Option<u64>,
    pub no_seed: bool,
    pub download_limit_bps: Option<u64>,
    pub upload_limit_bps: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StreamRecord {
    pub session_id: String,
    pub stream_url: String,
    pub file_name: String,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProxyInput {
    pub label: String,
    /// `socks5`, `socks5h` or `http`.
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    /// Kept in memory for this session only.
    pub password: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProxyRecord {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub has_password: bool,
    pub is_active: bool,
    pub last_latency_ms: Option<u64>,
    pub last_error: Option<String>,
    pub last_checked_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ProxyProbeRecord {
    pub ok: bool,
    pub latency_ms: Option<u64>,
    /// Stable name such as `timeout` or `auth_failed`.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlaybackRecord {
    pub media_key: String,
    pub torrent_id: Option<String>,
    pub file_index: Option<i64>,
    pub title: String,
    pub duration_ms: u64,
    pub position_ms: u64,
    pub completed: bool,
    pub selected_subtitle: Option<String>,
    pub selected_audio: Option<String>,
    pub playback_speed: f64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RssFeedRecord {
    pub id: String,
    pub title: String,
    pub url: String,
    pub is_enabled: bool,
    pub poll_interval_secs: u64,
    pub auto_mode: String,
    pub last_poll_at_ms: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RssItemRecord {
    pub item_guid: String,
    pub title: String,
    pub link_or_magnet: String,
    pub info_hash_hex: Option<String>,
    pub size_bytes: Option<i64>,
    pub matched_rule: bool,
    pub seen_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct StorageRecord {
    pub data_dir_free_bytes: Option<u64>,
    pub stream_cache_quota_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct StorageBreakdownRecord {
    pub data_dir_free_bytes: Option<u64>,
    pub stream_cache_quota_bytes: u64,
    pub stream_cache_used_bytes: u64,
}

fn ffi_event(event: torrent_core::CoreEvent) -> AppEvent {
    use torrent_core::CoreEvent as Core;
    match event {
        Core::SessionStarted => AppEvent::SessionStarted,
        Core::SessionStopped => AppEvent::SessionStopped,
        Core::TorrentAdded { id } => AppEvent::TorrentAdded { id },
        Core::TorrentRemoved { id } => AppEvent::TorrentRemoved { id },
        Core::TorrentPaused { id } => AppEvent::TorrentPaused { id },
        Core::TorrentResumed { id } => AppEvent::TorrentResumed { id },
        Core::NetworkStateChanged(state) => AppEvent::NetworkStateChanged {
            state: ffi_network(state),
        },
        Core::NetworkPolicyChanged { paused } => AppEvent::NetworkPolicyChanged { paused },
        Core::SettingChanged { key } => AppEvent::SettingChanged { key },
        Core::ProxyChanged => AppEvent::ProxyChanged,
        Core::RssChanged => AppEvent::RssChanged,
        Core::TorrentsTick { torrents } => AppEvent::TorrentsTick {
            torrents: torrents.into_iter().map(ffi_summary).collect(),
        },
    }
}

fn to_core_playback(r: PlaybackRecord) -> torrent_core::PlaybackEntry {
    torrent_core::PlaybackEntry {
        media_key: r.media_key,
        torrent_id: r.torrent_id,
        file_index: r.file_index,
        title: r.title,
        duration_ms: r.duration_ms,
        position_ms: r.position_ms,
        completed: r.completed,
        selected_subtitle: r.selected_subtitle,
        selected_audio: r.selected_audio,
        playback_speed: r.playback_speed,
        updated_at_ms: r.updated_at_ms,
    }
}

fn ffi_playback(e: torrent_core::PlaybackEntry) -> PlaybackRecord {
    PlaybackRecord {
        media_key: e.media_key,
        torrent_id: e.torrent_id,
        file_index: e.file_index,
        title: e.title,
        duration_ms: e.duration_ms,
        position_ms: e.position_ms,
        completed: e.completed,
        selected_subtitle: e.selected_subtitle,
        selected_audio: e.selected_audio,
        playback_speed: e.playback_speed,
        updated_at_ms: e.updated_at_ms,
    }
}

fn ffi_proxy(p: torrent_core::ProxyInfo) -> ProxyRecord {
    ProxyRecord {
        id: p.id,
        label: p.label,
        kind: p.kind,
        host: p.host,
        port: p.port,
        username: p.username,
        has_password: p.has_password,
        is_active: p.is_active,
        last_latency_ms: p.last_latency_ms,
        last_error: p.last_error,
        last_checked_ms: p.last_checked_ms,
    }
}

fn ffi_feed(f: torrent_core::RssFeedInfo) -> RssFeedRecord {
    RssFeedRecord {
        id: f.id,
        title: f.title,
        url: f.url,
        is_enabled: f.is_enabled,
        poll_interval_secs: f.poll_interval_secs,
        auto_mode: f.auto_mode,
        last_poll_at_ms: f.last_poll_at_ms,
        last_error: f.last_error,
    }
}

fn ffi_item(i: torrent_core::RssItemInfo) -> RssItemRecord {
    RssItemRecord {
        item_guid: i.item_guid,
        title: i.title,
        link_or_magnet: i.link_or_magnet,
        info_hash_hex: i.info_hash_hex,
        size_bytes: i.size_bytes,
        matched_rule: i.matched_rule,
        seen_at_ms: i.seen_at_ms,
    }
}

fn core_tls(tls: TlsMode) -> torrent_core::TlsMode {
    match tls {
        TlsMode::WebpkiRoots => torrent_core::TlsMode::WebpkiRoots,
        TlsMode::PlatformVerifier => torrent_core::TlsMode::PlatformVerifier,
    }
}

fn core_network(state: NetworkState) -> torrent_core::NetworkState {
    match state {
        NetworkState::Offline => torrent_core::NetworkState::Offline,
        NetworkState::Wifi => torrent_core::NetworkState::Wifi,
        NetworkState::Cellular => torrent_core::NetworkState::Cellular,
        NetworkState::Ethernet => torrent_core::NetworkState::Ethernet,
    }
}

fn ffi_network(state: torrent_core::NetworkState) -> NetworkState {
    match state {
        torrent_core::NetworkState::Offline => NetworkState::Offline,
        torrent_core::NetworkState::Wifi => NetworkState::Wifi,
        torrent_core::NetworkState::Cellular => NetworkState::Cellular,
        torrent_core::NetworkState::Ethernet => NetworkState::Ethernet,
    }
}

fn core_priority(p: FilePriority) -> torrent_core::FilePriority {
    match p {
        FilePriority::Skip => torrent_core::FilePriority::Skip,
        FilePriority::Normal => torrent_core::FilePriority::Normal,
        FilePriority::High => torrent_core::FilePriority::High,
    }
}

fn ffi_priority(p: torrent_core::FilePriority) -> FilePriority {
    match p {
        torrent_core::FilePriority::Skip => FilePriority::Skip,
        torrent_core::FilePriority::Normal => FilePriority::Normal,
        torrent_core::FilePriority::High => FilePriority::High,
    }
}

fn ffi_preview(p: torrent_core::TorrentPreview) -> TorrentPreviewRecord {
    TorrentPreviewRecord {
        total_bytes: p.total_bytes,
        is_private: p.is_private,
        files: p.files.into_iter().map(ffi_file_entry).collect(),
    }
}

fn ffi_file_entry(f: torrent_core::FileEntry) -> FileEntryRecord {
    FileEntryRecord {
        index: f.index,
        path: f.path,
        length: f.length,
    }
}

fn ffi_detail(d: torrent_core::TorrentDetail) -> TorrentDetailRecord {
    TorrentDetailRecord {
        summary: ffi_summary(d.summary),
        uploaded_bytes: d.uploaded_bytes,
        files: d
            .files
            .into_iter()
            .map(|f| FileDetailRecord {
                index: f.index,
                path: f.path,
                length: f.length,
                priority: ffi_priority(f.priority),
            })
            .collect(),
        share_ratio_limit: d.share_ratio_limit,
        seed_time_limit_secs: d.seed_time_limit_secs,
        no_seed: d.no_seed,
        download_limit_bps: d.download_limit_bps,
        upload_limit_bps: d.upload_limit_bps,
    }
}

/// Turns the one-of-three input into a core request. Anything else is invalid input.
fn core_add_request(r: AddTorrentRecord) -> Result<torrent_core::AddTorrentRequest, FfiError> {
    let sources = [
        r.magnet.is_some(),
        r.torrent_bytes.is_some(),
        r.torrent_path.is_some(),
    ];
    if sources.iter().filter(|set| **set).count() != 1 {
        return Err(FfiError::InvalidInput);
    }
    let source = if let Some(uri) = r.magnet {
        torrent_core::TorrentSource::Magnet(uri)
    } else if let Some(bytes) = r.torrent_bytes {
        torrent_core::TorrentSource::TorrentBytes(bytes)
    } else {
        torrent_core::TorrentSource::TorrentPath(r.torrent_path.unwrap_or_default())
    };
    Ok(torrent_core::AddTorrentRequest {
        source,
        start_paused: r.start_paused,
    })
}

fn ffi_summary(summary: torrent_core::TorrentSummary) -> TorrentSummary {
    TorrentSummary {
        id: summary.id,
        paused: summary.paused,
        finished: summary.finished,
        progress_bytes: summary.progress_bytes,
        total_bytes: summary.total_bytes,
        live_peers: summary.live_peers,
    }
}

#[uniffi::export]
impl TorrentEngine {
    /// Aborts the background tasks and drops the strong listener reference (BAB 14.3).
    fn stop_background(&self) -> Result<(), FfiError> {
        if let Some(task) = take_slot(&self.rss_task)? {
            task.abort();
        }
        if let Some(task) = take_slot(&self.listener_task)? {
            task.abort();
        }
        *self.listener.lock().map_err(|_| FfiError::Internal)? = None;
        Ok(())
    }

    /// Validates the configuration and creates the engine. The session is not started yet.
    #[uniffi::constructor]
    pub fn new(config: CoreConfig) -> Result<Arc<Self>, FfiError> {
        guard(|| {
            let inner = torrent_core::TorrentEngine::new(torrent_core::CoreConfig {
                data_dir: PathBuf::from(config.data_dir),
                tls: core_tls(config.tls),
            })?;
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(|_| FfiError::Internal)?;
            Ok(Arc::new(Self {
                inner: Arc::new(inner),
                runtime,
                listener: Mutex::new(None),
                listener_task: Mutex::new(None),
                rss_task: Mutex::new(None),
            }))
        })
    }

    /// Engine identity, e.g. `torrent-core 0.1.0 / rqbit 9.1.0 @088b5c98`.
    pub fn engine_version(&self) -> String {
        catch_unwind(AssertUnwindSafe(|| self.inner.engine_version()))
            .unwrap_or_else(|_| FfiError::Internal.to_string())
    }

    pub fn self_check(&self) -> Result<SelfCheckReport, FfiError> {
        guard(|| {
            let report = self.inner.self_check()?;
            Ok(SelfCheckReport {
                ok: report.ok(),
                engine_version: report.engine_version,
                sqlite_version: report.sqlite_version,
                sqlite_ok: report.sqlite_ok,
                data_dir_writable: report.data_dir_writable,
                loopback_ok: report.loopback_ok,
                engine_ready: report.engine_ready,
            })
        })
    }

    /// Starts the download session. A second call does nothing. The RSS poll loop starts with
    /// the session.
    pub fn start(&self) -> Result<(), FfiError> {
        guard(|| {
            self.runtime.block_on(self.inner.start())?;
            let mut slot = self.rss_task.lock().map_err(|_| FfiError::Internal)?;
            if slot.is_none() {
                let core = Arc::clone(&self.inner);
                *slot = Some(self.runtime.spawn(async move {
                    loop {
                        // An error means no session or no feed is due. The loop keeps going.
                        let _ = core.poll_due_rss_feeds().await;
                        // Share rules run on the same tick. No session means nothing to check.
                        let _ = core.enforce_share_limits().await;
                        tokio::time::sleep(RSS_CHECK_INTERVAL).await;
                    }
                }));
            }
            Ok(())
        })
    }

    /// Stops the session. Cancels the background tasks and releases the platform listener, so
    /// the app sets it again after the next start. Safe to call when nothing runs.
    pub fn shutdown(&self) -> Result<(), FfiError> {
        guard(|| {
            self.stop_background()?;
            Ok(self.runtime.block_on(self.inner.shutdown())?)
        })
    }

    pub fn notify_network_state(&self, state: NetworkState) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.notify_network_state(core_network(state))?))
    }

    pub fn network_state(&self) -> Result<Option<NetworkState>, FfiError> {
        guard(|| Ok(self.inner.network_state()?.map(ffi_network)))
    }

    pub fn is_paused_by_network_policy(&self, wifi_only: bool) -> Result<bool, FfiError> {
        guard(|| Ok(self.inner.is_paused_by_network_policy(wifi_only)?))
    }

    pub fn log_line(&self, line: String) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.log_line(&line)?))
    }

    pub fn recent_logs(&self, limit: u32) -> Result<Vec<String>, FfiError> {
        guard(|| Ok(self.inner.recent_logs(limit)?))
    }

    pub fn clear_logs(&self) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.clear_logs()?))
    }

    pub fn get_network_diagnostics(&self) -> Result<NetworkDiagnostics, FfiError> {
        guard(|| {
            let diag = self.inner.get_network_diagnostics()?;
            Ok(NetworkDiagnostics {
                engine_version: diag.engine_version,
                sqlite_version: diag.sqlite_version,
                sqlite_ok: diag.sqlite_ok,
                data_dir_free_bytes: diag.data_dir_free_bytes,
                network_state: diag.network_state.map(ffi_network),
            })
        })
    }

    /// Adds a magnet link and returns the torrent id.
    pub fn add_magnet(&self, uri: String) -> Result<String, FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.add_magnet(&uri))?))
    }

    /// Adds a `.torrent` file given as bytes and returns the torrent id.
    pub fn add_torrent_bytes(&self, bytes: Vec<u8>) -> Result<String, FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.add_torrent_bytes(bytes))?))
    }

    /// Adds a `.torrent` from a detached file descriptor (Android). The descriptor is closed
    /// here, whatever the result. Files over 10 MiB are refused.
    pub fn add_torrent_from_fd(&self, fd: i32) -> Result<String, FfiError> {
        guard(|| {
            let bytes = fd_bridge::read_torrent_bytes_from_fd(fd, fd_bridge::MAX_TORRENT_FD_BYTES)?;
            Ok(self.runtime.block_on(self.inner.add_torrent_bytes(bytes))?)
        })
    }

    /// Polls one RSS feed now and returns how many new items were stored.
    pub fn poll_rss_feed_now(&self, id: String) -> Result<u32, FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.poll_rss_feed_now(&id))?))
    }

    /// Grants a loopback playback URL for one file of a torrent. Pieces are requested in order.
    pub fn open_stream(&self, id: String, file_index: u32) -> Result<StreamRecord, FfiError> {
        guard(|| {
            let session = self
                .runtime
                .block_on(self.inner.open_stream(&id, file_index))?;
            Ok(StreamRecord {
                session_id: session.session_id,
                stream_url: session.stream_url,
                file_name: session.file_name,
                total_bytes: session.total_bytes,
            })
        })
    }

    /// Revokes every URL of one stream session.
    pub fn close_stream(&self, session_id: String) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.close_stream(&session_id)?))
    }

    /// Grants an external-player URL for one file. `ttl_secs` is clamped to 15 minutes..24 hours.
    pub fn open_external_stream(
        &self,
        id: String,
        file_index: u32,
        ttl_secs: Option<u64>,
    ) -> Result<StreamRecord, FfiError> {
        guard(|| {
            let session = self
                .runtime
                .block_on(self.inner.open_external_stream(&id, file_index, ttl_secs))?;
            Ok(StreamRecord {
                session_id: session.session_id,
                stream_url: session.stream_url,
                file_name: session.file_name,
                total_bytes: session.total_bytes,
            })
        })
    }

    /// Revokes the external URL of one stream session now.
    pub fn revoke_stream_token(&self, session_id: String) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.revoke_stream_token(&session_id)?))
    }

    pub fn list_torrents(&self) -> Result<Vec<TorrentSummary>, FfiError> {
        guard(|| {
            Ok(self
                .inner
                .list_torrents()?
                .into_iter()
                .map(ffi_summary)
                .collect())
        })
    }

    pub fn get_torrent(&self, id: String) -> Result<TorrentSummary, FfiError> {
        guard(|| Ok(ffi_summary(self.inner.get_torrent(&id)?)))
    }

    pub fn pause_torrent(&self, id: String) -> Result<(), FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.pause_torrent(&id))?))
    }

    pub fn resume_torrent(&self, id: String) -> Result<(), FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.resume_torrent(&id))?))
    }

    /// Removes a torrent. With `delete_files`, its downloaded data goes too.
    pub fn remove_torrent(&self, id: String, delete_files: bool) -> Result<(), FfiError> {
        guard(|| {
            Ok(self
                .runtime
                .block_on(self.inner.remove_torrent(&id, delete_files))?)
        })
    }

    pub fn pause_all(&self) -> Result<(), FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.pause_all())?))
    }

    pub fn resume_all(&self) -> Result<(), FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.resume_all())?))
    }

    /// Download limit for one torrent, in bytes per second. `None` means unlimited.
    pub fn set_torrent_download_limit(
        &self,
        id: String,
        max_dl_bps: Option<u64>,
    ) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.set_torrent_download_limit(&id, max_dl_bps)?))
    }

    pub fn set_sequential_mode(&self, id: String, enabled: bool) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.set_sequential_mode(&id, enabled)?))
    }

    /// Reads a magnet's files. The torrent is removed again afterwards, and its files on disk are
    /// kept. Blocks for up to 30 s while the metadata arrives.
    pub fn inspect_magnet(&self, uri: String) -> Result<TorrentPreviewRecord, FfiError> {
        guard(|| {
            let preview = self.runtime.block_on(self.inner.inspect_magnet(&uri))?;
            Ok(ffi_preview(preview))
        })
    }

    pub fn inspect_torrent_bytes(&self, bytes: Vec<u8>) -> Result<TorrentPreviewRecord, FfiError> {
        guard(|| {
            let preview = self
                .runtime
                .block_on(self.inner.inspect_torrent_bytes(bytes))?;
            Ok(ffi_preview(preview))
        })
    }

    pub fn inspect_torrent_path(&self, path: String) -> Result<TorrentPreviewRecord, FfiError> {
        guard(|| {
            let preview = self
                .runtime
                .block_on(self.inner.inspect_torrent_path(&path))?;
            Ok(ffi_preview(preview))
        })
    }

    /// Adds a torrent from one source and returns its id.
    pub fn add_torrent(&self, request: AddTorrentRecord) -> Result<String, FfiError> {
        guard(|| {
            let request = core_add_request(request)?;
            Ok(self.runtime.block_on(self.inner.add_torrent(request))?)
        })
    }

    pub fn list_torrents_filtered(
        &self,
        filter: TorrentListFilterRecord,
    ) -> Result<Vec<TorrentSummary>, FfiError> {
        guard(|| {
            let core_filter = torrent_core::TorrentListFilter {
                paused: filter.paused,
                finished: filter.finished,
            };
            Ok(self
                .inner
                .list_torrents_filtered(core_filter)?
                .into_iter()
                .map(ffi_summary)
                .collect())
        })
    }

    pub fn get_torrent_detail(&self, id: String) -> Result<TorrentDetailRecord, FfiError> {
        guard(|| Ok(ffi_detail(self.inner.get_torrent_detail(&id)?)))
    }

    /// Checks the files on disk again. The torrent is re-added with its files kept.
    pub fn recheck_torrent(&self, id: String) -> Result<(), FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.recheck_torrent(&id))?))
    }

    /// Announces to the trackers again, by the same re-add as `recheck_torrent`.
    pub fn force_reannounce(&self, id: String) -> Result<(), FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.force_reannounce(&id))?))
    }

    /// Sets one file's priority. A `Skip` file is not downloaded.
    pub fn set_file_priority(
        &self,
        id: String,
        file_index: u32,
        priority: FilePriority,
    ) -> Result<(), FfiError> {
        guard(|| {
            let core = core_priority(priority);
            Ok(self
                .runtime
                .block_on(self.inner.set_file_priority(&id, file_index, core))?)
        })
    }

    /// Share rules for one torrent. `None` means unlimited. `no_seed` pauses the torrent once it
    /// finishes. Rules last for this session.
    pub fn set_share_limits(
        &self,
        id: String,
        ratio: Option<f64>,
        seed_time_secs: Option<u64>,
        no_seed: bool,
    ) -> Result<(), FfiError> {
        guard(|| {
            Ok(self
                .inner
                .set_share_limits(&id, ratio, seed_time_secs, no_seed)?)
        })
    }

    /// Download and upload caps for one torrent, bytes per second. `None` or `0` means no own cap.
    pub fn set_torrent_speed_limits(
        &self,
        id: String,
        max_dl_bps: Option<u64>,
        max_ul_bps: Option<u64>,
    ) -> Result<(), FfiError> {
        guard(|| {
            Ok(self
                .inner
                .set_torrent_speed_limits(&id, max_dl_bps, max_ul_bps)?)
        })
    }

    /// Platform hint. `false` in the background, where RSS polls at twice its interval.
    pub fn on_app_foreground(&self, is_foreground: bool) -> Result<(), FfiError> {
        guard(|| {
            self.inner.on_app_foreground(is_foreground);
            Ok(())
        })
    }

    /// Caps the stream cache, in bytes.
    pub fn set_stream_cache_quota_bytes(&self, bytes: u64) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.set_stream_cache_quota_bytes(bytes)?))
    }

    /// Piece states of one file, grouped into at most `max_buckets` buckets for a seek bar.
    pub fn get_piece_map_for_file(
        &self,
        id: String,
        file_index: u32,
        max_buckets: u32,
    ) -> Result<FilePieceMapRecord, FfiError> {
        guard(|| {
            let map = self
                .inner
                .get_piece_map_for_file(&id, file_index, max_buckets)?;
            Ok(FilePieceMapRecord {
                file_index: map.file_index,
                piece_count: map.piece_count,
                buckets: map.buckets,
            })
        })
    }

    /// Copies a stream-only torrent into `target_dir`, or into the default downloads folder.
    pub fn keep_streamed_file(
        &self,
        id: String,
        target_dir: Option<String>,
    ) -> Result<(), FfiError> {
        guard(|| {
            Ok(self
                .runtime
                .block_on(self.inner.keep_streamed_file(&id, target_dir.as_deref()))?)
        })
    }

    /// Replaces the event listener. Events are forwarded from a background task that holds only
    /// a `Weak` reference. Setting a new listener stops the old one.
    pub fn set_event_listener(&self, listener: Arc<dyn EventListener>) -> Result<(), FfiError> {
        guard(|| {
            let weak = Arc::downgrade(&listener);
            let mut rx = self.inner.subscribe();
            let task = self.runtime.spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(event) => {
                            // The platform object is gone once shutdown or a replacement drops it.
                            let Some(listener) = weak.upgrade() else {
                                break;
                            };
                            listener.on_event(ffi_event(event));
                        }
                        // A slow listener misses old events. It keeps receiving new ones.
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });
            *self.listener.lock().map_err(|_| FfiError::Internal)? = Some(listener);
            let mut task_slot = self.listener_task.lock().map_err(|_| FfiError::Internal)?;
            if let Some(old) = task_slot.replace(task) {
                old.abort();
            }
            Ok(())
        })
    }

    /// Runs the wifi-only policy against the session. Returns whether transfers are held.
    pub fn apply_network_policy(&self) -> Result<bool, FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.apply_network_policy())?))
    }

    /// One setting as JSON text, e.g. `true` or `"download"`.
    pub fn get_setting_json(&self, key: String) -> Result<String, FfiError> {
        guard(|| Ok(self.inner.get_setting_json(&key)?))
    }

    /// Stores one setting from JSON text. Unknown keys and bad values are `InvalidInput`.
    pub fn set_setting_json(&self, key: String, value_json: String) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.set_setting_json(&key, &value_json)?))
    }

    /// Every setting as one JSON object, for backup.
    pub fn export_settings(&self) -> Result<String, FfiError> {
        guard(|| Ok(self.inner.export_settings()?))
    }

    /// Restores settings from JSON made by `export_settings`. All or nothing. Returns the count.
    pub fn import_settings(&self, json: String) -> Result<u32, FfiError> {
        guard(|| {
            let count = self.inner.import_settings(&json)?;
            Ok(u32::try_from(count).unwrap_or(u32::MAX))
        })
    }

    /// Applies a partial settings patch (a JSON object with only the keys to change). All or
    /// nothing. Returns how many keys were stored.
    pub fn update_settings(&self, patch: String) -> Result<u32, FfiError> {
        guard(|| {
            let count = self.inner.update_settings(&patch)?;
            Ok(u32::try_from(count).unwrap_or(u32::MAX))
        })
    }

    pub fn add_proxy(&self, input: ProxyInput) -> Result<String, FfiError> {
        guard(|| {
            Ok(self.inner.add_proxy(torrent_core::ProxyInput {
                label: input.label,
                kind: input.kind,
                host: input.host,
                port: input.port,
                username: input.username,
                password: input.password,
            })?)
        })
    }

    pub fn list_proxies(&self) -> Result<Vec<ProxyRecord>, FfiError> {
        guard(|| {
            Ok(self
                .inner
                .list_proxies()?
                .into_iter()
                .map(ffi_proxy)
                .collect())
        })
    }

    pub fn remove_proxy(&self, id: String) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.remove_proxy(&id)?))
    }

    /// Makes one proxy active, or none with `None`. Takes effect at the next session start.
    pub fn set_active_proxy(&self, id: Option<String>) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.set_active_proxy(id.as_deref())?))
    }

    /// Tests a stored proxy against a target the caller picks. The result is stored.
    pub fn probe_proxy(
        &self,
        id: String,
        target_host: String,
        target_port: u16,
    ) -> Result<ProxyProbeRecord, FfiError> {
        guard(|| {
            let probe =
                self.runtime
                    .block_on(self.inner.probe_proxy(&id, &target_host, target_port))?;
            Ok(ProxyProbeRecord {
                ok: probe.ok,
                latency_ms: probe.latency_ms,
                error: probe.error,
            })
        })
    }

    pub fn save_playback(&self, entry: PlaybackRecord) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.save_playback(to_core_playback(entry))?))
    }

    pub fn continue_watching(&self, limit: u32) -> Result<Vec<PlaybackRecord>, FfiError> {
        guard(|| {
            Ok(self
                .inner
                .continue_watching(limit)?
                .into_iter()
                .map(ffi_playback)
                .collect())
        })
    }

    /// Removes one playback entry, or all with `None`. Returns how many were removed.
    pub fn clear_playback(&self, media_key: Option<String>) -> Result<u64, FfiError> {
        guard(|| Ok(self.inner.clear_playback(media_key.as_deref())?))
    }

    pub fn add_rss_feed(
        &self,
        url: String,
        title: String,
        poll_interval_secs: u64,
    ) -> Result<String, FfiError> {
        guard(|| Ok(self.inner.add_rss_feed(&url, &title, poll_interval_secs)?))
    }

    pub fn list_rss_feeds(&self) -> Result<Vec<RssFeedRecord>, FfiError> {
        guard(|| {
            Ok(self
                .inner
                .list_rss_feeds()?
                .into_iter()
                .map(ffi_feed)
                .collect())
        })
    }

    pub fn set_rss_feed_enabled(&self, id: String, enabled: bool) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.set_rss_feed_enabled(&id, enabled)?))
    }

    pub fn remove_rss_feed(&self, id: String) -> Result<(), FfiError> {
        guard(|| Ok(self.inner.remove_rss_feed(&id)?))
    }

    pub fn list_rss_items(
        &self,
        feed_id: String,
        limit: u32,
    ) -> Result<Vec<RssItemRecord>, FfiError> {
        guard(|| {
            Ok(self
                .inner
                .list_rss_items(&feed_id, limit)?
                .into_iter()
                .map(ffi_item)
                .collect())
        })
    }

    pub fn get_storage_breakdown(&self) -> Result<StorageBreakdownRecord, FfiError> {
        guard(|| {
            let b = self.inner.get_storage_breakdown()?;
            Ok(StorageBreakdownRecord {
                data_dir_free_bytes: b.data_dir_free_bytes,
                stream_cache_quota_bytes: b.stream_cache_quota_bytes,
                stream_cache_used_bytes: b.stream_cache_used_bytes,
            })
        })
    }

    /// Runs the stream cache sweep now. Returns the bytes freed.
    pub fn evict_stream_cache_now(&self) -> Result<u64, FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.evict_stream_cache_now())?))
    }

    /// Adds a torrent whose files are streamed and then removed. Only `.torrent` bytes are
    /// accepted. Returns the info hash.
    pub fn add_stream_only_torrent(&self, bytes: Vec<u8>) -> Result<String, FfiError> {
        guard(|| {
            let adding = self.inner.add_stream_only_torrent(bytes);
            Ok(self.runtime.block_on(adding)?)
        })
    }

    /// Clears one cache category now. Returns the bytes freed. Needs a running session.
    pub fn clear_cache_category(&self, category: CacheCategory) -> Result<u64, FfiError> {
        guard(|| {
            let core = match category {
                CacheCategory::StreamCache => torrent_core::CacheCategory::StreamCache,
            };
            let inner = &self.inner;
            Ok(self.runtime.block_on(inner.clear_cache_category(core))?)
        })
    }

    /// Trackers a torrent announces to now: its source list, or the last edited list.
    pub fn list_trackers(&self, id: String) -> Result<Vec<String>, FfiError> {
        guard(|| Ok(self.inner.list_trackers(&id)?))
    }

    pub fn add_tracker(&self, id: String, url: String) -> Result<(), FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.add_tracker(&id, &url))?))
    }

    pub fn remove_tracker(&self, id: String, url: String) -> Result<(), FfiError> {
        guard(|| {
            Ok(self
                .runtime
                .block_on(self.inner.remove_tracker(&id, &url))?)
        })
    }

    pub fn storage_status(&self) -> Result<StorageRecord, FfiError> {
        guard(|| {
            let status = self.inner.storage_status()?;
            Ok(StorageRecord {
                data_dir_free_bytes: status.data_dir_free_bytes,
                stream_cache_quota_bytes: status.stream_cache_quota_bytes,
            })
        })
    }
}

/// Version of the core and the pinned engine. Never panics across the boundary.
#[uniffi::export]
pub fn core_version() -> String {
    catch_unwind(AssertUnwindSafe(|| {
        torrent_core::TorrentEngine::new(torrent_core::CoreConfig {
            data_dir: std::env::temp_dir(),
            tls: torrent_core::TlsMode::WebpkiRoots,
        })
        .map(|engine| engine.engine_version())
        .unwrap_or_else(|e| format!("error {}", e.code()))
    }))
    .unwrap_or_else(|_| FfiError::Internal.to_string())
}

uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;

    fn config(dir: &str) -> CoreConfig {
        CoreConfig {
            data_dir: dir.to_owned(),
            tls: TlsMode::WebpkiRoots,
        }
    }

    #[test]
    fn version_names_the_core() {
        assert!(core_version().starts_with("torrent-core "));
    }

    #[test]
    fn empty_data_dir_is_an_invalid_config_with_code_1001() {
        let err = TorrentEngine::new(config("")).err().expect("error");
        assert_eq!(err, FfiError::InvalidConfig);
        assert_eq!(err.code(), 1001);
        assert!(err.to_string().starts_with("1001 "));
    }

    #[test]
    fn platform_verifier_is_refused_with_code_1002() {
        let err = TorrentEngine::new(CoreConfig {
            data_dir: "/tmp/alirin-ffi".to_owned(),
            tls: TlsMode::PlatformVerifier,
        })
        .err()
        .expect("error");
        assert_eq!(err.code(), 1002);
    }

    #[test]
    fn network_policy_and_logs_pass_through_the_facade() {
        let dir = std::env::temp_dir().join(format!("alirin-ffi-{}", std::process::id()));
        let engine = TorrentEngine::new(config(&dir.to_string_lossy())).expect("engine");
        assert_eq!(engine.network_state(), Ok(None));
        engine
            .notify_network_state(NetworkState::Cellular)
            .expect("notify");
        assert_eq!(engine.is_paused_by_network_policy(true), Ok(true));
        engine.log_line("Cookie: sid=abc".to_owned()).expect("log");
        assert_eq!(
            engine.recent_logs(5),
            Ok(vec!["Cookie: [REDACTED]".to_owned()])
        );
        engine.clear_logs().expect("clear");
        assert_eq!(engine.recent_logs(5), Ok(Vec::new()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn torrent_calls_before_start_report_code_1003() {
        let dir = std::env::temp_dir().join(format!("alirin-ffi-start-{}", std::process::id()));
        let engine = TorrentEngine::new(config(&dir.to_string_lossy())).expect("engine");
        engine
            .set_setting_json("enable_dht".to_owned(), "false".to_owned())
            .expect("dht off for the test");
        let Err(err) = engine.list_torrents() else {
            panic!("expected an error before start");
        };
        assert_eq!(err.code(), 1003);
        engine.start().expect("start");
        assert_eq!(engine.list_torrents(), Ok(Vec::new()));
        assert_eq!(
            engine
                .add_torrent_bytes(b"not a torrent".to_vec())
                .err()
                .map(|e| e.code()),
            Some(2001)
        );
        engine.shutdown().expect("shutdown");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn torrent_controls_refuse_bad_input_and_need_a_session() {
        let dir = std::env::temp_dir().join(format!("alirin-ffi-ctl-{}", std::process::id()));
        let engine = TorrentEngine::new(config(&dir.to_string_lossy())).expect("engine");
        let hash = "0123456789abcdef0123456789abcdef01234567".to_owned();
        let two_sources = AddTorrentRecord {
            magnet: Some("magnet:?xt=urn:btih:00".to_owned()),
            torrent_bytes: Some(vec![1]),
            torrent_path: None,
            start_paused: false,
        };
        let rejected = engine.add_torrent(two_sources).err();
        assert_eq!(rejected.map(|e| e.code()), Some(2001));
        let limits = engine.set_share_limits(hash.clone(), None, None, true);
        assert_eq!(limits.err().map(|e| e.code()), Some(1003));
        let missing = engine.get_torrent_detail(hash).err();
        assert_eq!(missing.map(|e| e.code()), Some(1003));
        let one_source = AddTorrentRecord {
            magnet: None,
            torrent_bytes: None,
            torrent_path: Some("/tmp/x.torrent".to_owned()),
            start_paused: true,
        };
        assert!(core_add_request(one_source).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn self_check_reports_sqlite_and_the_directory() {
        let dir = std::env::temp_dir().join(format!("alirin-ffi-check-{}", std::process::id()));
        let engine = TorrentEngine::new(config(&dir.to_string_lossy())).expect("engine");
        engine.start().expect("start");
        let report = engine.self_check().expect("self check");
        assert!(report.ok);
        assert!(report.sqlite_ok);
        assert!(report.engine_ready);
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct Probe;

    impl EventListener for Probe {
        fn on_event(&self, _event: AppEvent) {}
    }

    #[test]
    fn shutdown_releases_the_platform_listener() {
        let dir = std::env::temp_dir().join(format!("alirin-ffi-listener-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let engine = TorrentEngine::new(config(dir.to_str().unwrap())).unwrap();
        let listener: Arc<dyn EventListener> = Arc::new(Probe);
        let weak = Arc::downgrade(&listener);
        engine.set_event_listener(listener).unwrap();
        assert!(weak.upgrade().is_some());
        engine.shutdown().unwrap();
        assert!(weak.upgrade().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_negative_descriptor_is_refused_before_the_session() {
        let dir = std::env::temp_dir().join(format!("alirin-ffi-fd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let engine = TorrentEngine::new(config(dir.to_str().unwrap())).unwrap();
        assert_eq!(engine.add_torrent_from_fd(-1), Err(FfiError::InvalidInput));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
