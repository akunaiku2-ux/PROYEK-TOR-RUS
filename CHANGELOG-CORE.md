# Changelog: core (`rust/`)

## Unreleased (M5 — security self-audit)

### Added
- `cargo-audit` job in `ci-rust.yml`, which runs `cargo audit --deny warnings` (BAB 17).
- `docs/security.md`: STRIDE map from BAB 17 to the code, with the final M5 checklist and known risks.

### Changed
- `torrent-engine/build.rs` enables `cfg(rqbit_patched)` from the patched rqbit sentinel alone.
  The `ALIRIN_RQBIT_PATCHED` environment flag is gone (handoff #10). Both `rust/` and `windows/`
  point their `[patch]` table at the same patched tree.
- `docs/adr/0002-rqbit-engine-choice.md` updated to match the build gate.

### Removed
- `rust/.cargo/config.toml` (it only set `ALIRIN_RQBIT_PATCHED`).

### Known risks
- RUSTSEC-2026-0293 (`ringbuf 0.4.8`) is ignored in `rust/deny.toml`. It is reached only through
  `librqbit-utp`, and its element type has no panicking `Drop`. The ignore stays until upstream
  allows `ringbuf 0.5.2`.

## M0–M4 (earlier milestones)

See `docs/prompts/PROMPT-AGENT-CORE.md` (BAB 18) for the milestone scope. The `rust/` crates
cover the database, the engine, the stream server, RSS, HTTP downloads, and the FFI surface.
