//! Facade API for the torrent engine (`docs/contracts/core-api-spec.md`).
//!
//! Public signatures here are the contract with AGENT-UI. No `librqbit`, `rusqlite`, `reqwest`,
//! `axum` or `hyper` type may appear in them (BAB 13).

use std::path::{Path, PathBuf};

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

/// The engine facade. M0 validates configuration; the session starts in M3.
#[derive(Debug)]
pub struct TorrentEngine {
    data_dir: PathBuf,
    tls: TlsMode,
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
