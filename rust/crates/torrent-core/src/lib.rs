//! Facade API for the torrent engine (`docs/contracts/core-api-spec.md`).
//!
//! Public signatures here are the contract with AGENT-UI. No `librqbit`, `rusqlite`, `reqwest`,
//! `axum` or `hyper` type may appear in them (BAB 13).

use std::path::PathBuf;

/// Errors crossing the facade. Codes are stable (`docs/contracts/events-and-errors.md`).
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TorrentCoreError {
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    #[error("requested TLS mode is not available in this build")]
    UnsupportedTls,
}

impl TorrentCoreError {
    /// Stable numeric code for FFI and logs.
    pub const fn code(&self) -> u32 {
        match self {
            Self::InvalidConfig(_) => 1001,
            Self::UnsupportedTls => 1002,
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

/// Configuration for [`TorrentEngine::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreConfig {
    pub data_dir: PathBuf,
    pub tls: TlsMode,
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
    pub fn data_dir(&self) -> &std::path::Path {
        &self.data_dir
    }

    /// TLS mode in effect.
    pub fn tls_mode(&self) -> TlsMode {
        self.tls
    }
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
}
