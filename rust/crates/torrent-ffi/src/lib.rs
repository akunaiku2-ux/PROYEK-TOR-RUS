//! UniFFI boundary for `torrent-core` (`docs/contracts/uniffi-contract.md`).
//!
//! M0 exports only a version string, guarded by `catch_unwind` (HC-08). The full UniFFI surface
//! arrives in M3.

use std::panic::{AssertUnwindSafe, catch_unwind};

/// Version of the core and the pinned engine. Never panics across the boundary: a caught panic
/// becomes a fixed marker string without internal detail.
pub fn core_version() -> String {
    match catch_unwind(AssertUnwindSafe(|| {
        torrent_core::TorrentEngine::new(torrent_core::CoreConfig {
            data_dir: std::env::temp_dir(),
            tls: torrent_core::TlsMode::WebpkiRoots,
        })
        .map(|engine| engine.engine_version())
        .unwrap_or_else(|e| format!("error {}", e.code()))
    })) {
        Ok(v) => v,
        Err(_) => "internal error 9001".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_names_the_core() {
        assert!(super::core_version().starts_with("torrent-core "));
    }
}
