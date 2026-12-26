//! Detects the patched rqbit source (ADR-0002, M2).
//!
//! `scripts/prepare-rqbit.sh` writes `third_party/rqbit-088b5c98/` with `rust/patches/` applied.
//! Both workspaces (`rust/` and `windows/`) point their `[patch]` table at that tree. When the
//! patched source is on disk, the crate compiles verified piece injection and the web seed
//! fallback (`cfg(rqbit_patched)`). Without it, the crate compiles stubs that return an explicit
//! error.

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

    let patched = std::fs::read_to_string(&sentinel)
        .map(|src| src.contains("pub async fn store_verified_piece"))
        .unwrap_or(false);
    if patched {
        println!("cargo::rustc-cfg=rqbit_patched");
    }
}
