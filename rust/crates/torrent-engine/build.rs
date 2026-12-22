//! Detects the patched rqbit source (ADR-0002, M2).
//!
//! `scripts/prepare-rqbit.sh` writes `third_party/rqbit-088b5c98/` with `rust/patches/` applied.
//! When the patch is present and `rust/` declares it (`ALIRIN_RQBIT_PATCHED=1`), the crate compiles
//! verified piece injection and the web seed fallback (`cfg(rqbit_patched)`). Other builds, such as
//! the independent `windows/` workspace, compile stubs that return an explicit error.

use std::path::PathBuf;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(rqbit_patched)");
    println!("cargo::rerun-if-changed=build.rs");

    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    // torrent-engine -> crates -> rust -> repository root
    let sentinel = manifest.join(
        "../../../third_party/rqbit-088b5c98/crates/librqbit/src/torrent_state/live/web_seed.rs",
    );
    println!("cargo::rerun-if-changed={}", sentinel.display());

    // The flag is set by rust/.cargo/config.toml. It says that this workspace's [patch] points
    // librqbit at the patched source. The source check alone is not enough: windows/ shares the
    // same crate directory and has the patched tree on disk, but links the unpatched git librqbit.
    println!("cargo::rerun-if-env-changed=ALIRIN_RQBIT_PATCHED");
    let declared = std::env::var("ALIRIN_RQBIT_PATCHED").is_ok_and(|v| v == "1");

    let patched = std::fs::read_to_string(&sentinel)
        .map(|src| src.contains("pub async fn store_verified_piece"))
        .unwrap_or(false);
    if declared && patched {
        println!("cargo::rustc-cfg=rqbit_patched");
    }
}
