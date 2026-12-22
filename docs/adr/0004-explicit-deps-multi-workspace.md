# ADR-0004: Explicit dependencies and multi-workspace layout

- Status: Accepted (M0)
- Owner: AGENT-CORE

## Decision
- `rust/` is a Cargo workspace (resolver 3). Each crate declares its own dependency versions.
- **No `workspace = true` inheritance anywhere in `rust/crates/`** (CORE-HC-04). The root
  `[workspace]` only lists members and profiles. This lets `windows/` (AGENT-UI) depend on
  `torrent-core` by path without inheriting our workspace keys.
- Profiles that matter to the Master Prompt: `profile.release` keeps `panic = "unwind"` so that
  `catch_unwind` at the FFI boundary works (HC-08).
- `rust-toolchain.toml` pins **Rust 1.100.1** (latest stable on 2026-12-22, released 2026-11-27).
  `windows/rust-toolchain.toml` must use the same value (posted on the Status Board).
- Edition 2024 for every crate.

## Consequences
- Version bumps are made per crate. CI's `cargo tree -d` is informational only.
- AGENT-UI's `windows/` may use `torrent-core = { path = "../rust/crates/torrent-core" }`.
