//! Bridge to `torrent-core` (AGENT-CORE) — consumed in-process on Windows (UI-HC-03: no JNI/UniFFI
//! on this platform). At M0/M3 the engine facade only validates config; the live session arrives
//! with `core-ready-v1.0.0`. We use the *real* facade (never a mock) so the app is production-bound.

use std::path::Path;
use torrent_core::{CoreConfig, TlsMode, TorrentEngine};

#[derive(Debug)]
pub struct EngineBridge {
    version: String,
}

impl EngineBridge {
    /// Validate the config and create the facade. Returns a friendly error string on failure.
    pub fn new(data_dir: &Path) -> Result<Self, String> {
        let engine = TorrentEngine::new(CoreConfig {
            data_dir: data_dir.to_path_buf(),
            tls: TlsMode::WebpkiRoots,
        })
        .map_err(|e| format!("engine init failed: {e}"))?;
        Ok(Self {
            version: engine.engine_version(),
        })
    }

    pub fn version(&self) -> &str {
        &self.version
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_reports_engine_version() {
        // Use a real temp dir so config validation passes.
        let dir = std::env::temp_dir().join(format!("alirin-bridge-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let bridge = EngineBridge::new(&dir).expect("engine should init with a valid dir");
        assert!(bridge.version().contains("rqbit"));
        assert!(bridge.version().contains("088b5c98"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bridge_rejects_empty_dir() {
        let err = EngineBridge::new(std::path::Path::new("")).unwrap_err();
        assert!(err.contains("engine init failed"));
    }
}
