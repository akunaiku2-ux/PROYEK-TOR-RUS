# Alirin — Pure-Rust torrent, magnet and streaming engine

Alirin is a pure-Rust BitTorrent engine built on the rqbit family (ADR-0002), with streaming, HTTP/web-seed
helpers, RSS rules and diagnostics. It has two consumers: a Windows in-process core and an Android app
(`arm64-v8a`, 16 KB aligned) over UniFFI.

## Status
- Milestone: **M0** (contracts and scaffold). See the Status Board issue for the live state.
- Build and test: GitHub Actions only (`ci-rust.yml`, `ci-ffi-check.yml`).

## Layout
- `rust/` — Cargo workspace (`torrent-*` crates, `uniffi-bindgen`). Rust **1.100.1**.
- `docs/adr/` — architecture decisions (0001–0005 at M0).
- `docs/contracts/` — core API, UniFFI and events/errors contracts.
- `docs/prompts/PROMPT-AGENT-CORE.md` — the verbatim master specification.
- `AGENTS.md`, `AGENTS-CORE.md` — working agreements.

## License
Apache-2.0 for our code. Third-party notices: [`NOTICE-CORE.md`](NOTICE-CORE.md).
