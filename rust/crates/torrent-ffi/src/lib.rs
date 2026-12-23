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
use std::sync::Arc;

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
    inner: torrent_core::TorrentEngine,
    runtime: tokio::runtime::Runtime,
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
            Ok(Arc::new(Self { inner, runtime }))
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
            })
        })
    }

    /// Starts the download session. A second call does nothing.
    pub fn start(&self) -> Result<(), FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.start())?))
    }

    /// Stops the session. Safe to call when nothing runs.
    pub fn shutdown(&self) -> Result<(), FfiError> {
        guard(|| Ok(self.runtime.block_on(self.inner.shutdown())?))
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
    fn self_check_reports_sqlite_and_the_directory() {
        let dir = std::env::temp_dir().join(format!("alirin-ffi-check-{}", std::process::id()));
        let engine = TorrentEngine::new(config(&dir.to_string_lossy())).expect("engine");
        let report = engine.self_check().expect("self check");
        assert!(report.ok);
        assert!(report.sqlite_ok);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
