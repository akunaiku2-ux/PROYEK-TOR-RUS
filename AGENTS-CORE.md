# AGENTS-CORE.md — AGENT-CORE working agreement

Identity: `AGENT-CORE`. Commit tag `[CORE]`, branch prefix `core/`, PR prefix `[AGENT-CORE]`, label `agent:core`.
The full specification is `docs/prompts/PROMPT-AGENT-CORE.md` (verbatim, never edited).

## Owned paths
- `rust/` (all crates), `docs/adr/0001–0099`, `docs/contracts/`, `docs/core-audit.md`, `docs/security.md`,
  `CHANGELOG-CORE.md`, `AGENTS-CORE.md`, `NOTICE-CORE.md`, `.github/workflows/ci-rust.yml`,
  `.github/workflows/ci-ffi-check.yml`, `docs/prompts/PROMPT-AGENT-CORE.md` (read-only after Step 0).

## Never touch (AGENT-UI)
`app-android/`, `windows/`, `docs/ui-inventory.md`, `docs/design-system.md`, `docs/adr/0100–0199`,
`docs/prompts/PROMPT-AGENT-UI.md`, `AGENTS-UI.md`, `NOTICE-UI.md`, `.github/workflows/ci-android-arm64.yml`,
`.github/workflows/ci-windows.yml`. `release.yml` is review-only.

## Rules
1. Build and test only in GitHub Actions. No local `cargo`, `rustc`, `clippy`, `cargo ndk`, `uniffi-bindgen`.
2. One BitTorrent engine: `librqbit` from the pinned rev in ADR-0002.
3. No `workspace = true` in `rust/crates/`. No OpenSSL. `rust-tls` only.
4. No `unwrap`, `expect`, `panic!` on runtime or untrusted input. Catch panics at the FFI boundary.
5. No GPL-3.0 code copied. No ads, telemetry, hard-coded trackers or indexers, secrets.
6. Stream server: `127.0.0.1:0` only, 32-hex CSPRNG token. Progress only from verified pieces.
7. No `todo!`, `unimplemented!` or `NotImplementedYet` at `core-ready-v1.0.0`.
8. Commit format: `<type>(<scope>): [CORE] <imperative, max 72 chars>`. No AI `Co-Authored-By:` trailer.
9. Breaking contract change: Issue labelled `handoff:core-to-ui` + `contract-change` before merge.
10. Before merge: `git diff --name-only origin/main...HEAD` must show no AGENT-UI path.
11. Read the CI log for the root cause before changing code.
