//! UniFFI boundary for `torrent-core` (`docs/contracts/uniffi-contract.md`).
//!
//! M0 surface: only a version string, guarded by `catch_unwind` (HC-08). The full UniFFI surface
//! arrives in M3; the proc-macro scaffolding below (uniffi 0.32.2, ADR-0003) is what embeds the
//! component metadata into `libtorrent_ffi.so` so `uniffi-bindgen --library` can generate the
//! Kotlin bindings (`uniffi.torrent_ffi`) and the `nm uniffi_torrent_ffi` gate can pass.

use std::panic::{AssertUnwindSafe, catch_unwind};

/// Version of the core and the pinned engine. Never panics across the boundary: a caught panic
/// becomes a fixed marker string without internal detail.
#[uniffi::export]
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

uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    #[test]
    fn version_names_the_core() {
        assert!(super::core_version().starts_with("torrent-core "));
    }
}
