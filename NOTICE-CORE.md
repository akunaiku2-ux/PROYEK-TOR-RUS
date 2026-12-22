# NOTICE — AGENT-CORE

The code under `rust/` is licensed under **Apache-2.0** (clean-room implementation by this project).

## Third-party code used as dependencies

| Component | Version / rev | License | Source |
|---|---|---|---|
| rqbit (`librqbit` and workspace crates) | rev `088b5c987a2ded11c0141cbe806e570d11e90c4f` (workspace 9.1.0) | Apache-2.0 (`LICENSE` at the rev) | https://github.com/anefzaoui/rqbit (ADR-0002) |
| UniFFI | 0.32.2 | MPL-2.0 | crates.io |
| rusqlite / SQLite (bundled) | >= 0.43.0 / >= 3.54.1 | MIT / public domain | crates.io |
| rustls, reqwest, webpki-roots | per Cargo.lock | Apache-2.0 / MIT / ISC / CDLA-Permissive-2.0 | crates.io |

Dependency licenses are enforced by `rust/deny.toml` in CI (`ci-rust.yml`, job `deny`).

## Excluded sources
The following GPL-3.0 projects were read for public behaviour only. **No code was copied** (CORE-HC-09):
`anefzaoui/misterdownloadmanager`, `Kaos599/Maglev`, `djsusmith/hyperstream-android`, `RookieEnough/Orion-Store`.
