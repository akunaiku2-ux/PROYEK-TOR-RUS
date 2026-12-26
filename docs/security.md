# Security self-audit (BAB 17, STRIDE)

This file maps each threat in BAB 17 to the code that mitigates it. Each row was checked against the
source tree at the commit that adds this file. Where the spec names something that the code does
under another name, the row says so.

## Threat map

| Threat | Mitigation | Where | Status |
| :--- | :--- | :--- | :--- |
| Spoofing / unauthorized stream access | Loopback-only bind, 32-hex CSPRNG token compared with `ConstantTimeEq`, external TTL clamped to 15 min to 24 h (default 6 h), `revoke_stream_token()` | `torrent-stream/src/token.rs`, `torrent-core/src/stream.rs`, `torrent-ffi/src/lib.rs` | Implemented |
| Tampering / file corruption | Per-piece SHA-1/SHA-256 verification (`store_verified_piece` in the rqbit fork), HTTP resume validated by `ETag` / `Last-Modified`, final SHA-256 or BLAKE3 check | `torrent-engine`, `torrent-core/src/http_downloads.rs`, `torrent-db/src/downloads.rs` | Implemented |
| SSRF | `ssrf_guard`: non-public IPv4 and IPv6 blocked, IPv4-mapped IPv6 handled, DNS addresses pinned, at most `MAX_REDIRECTS = 5` hops, each redirect re-validated by `check_redirect` | `torrent-webseed/src/ssrf_guard.rs`, `torrent-webseed/src/fetch.rs` | Implemented |
| Path traversal / arbitrary write | `sanitize_torrent_relative_path()` rejects `..`, absolute paths, and backslash escapes. A symlink check (`symlink_metadata`) refuses any path component that is a symlink, tested by `symlink_escape_is_refused`. HTTP basenames sanitized. | `torrent-engine/src/sanitize.rs` | Implemented |
| DoS (CPU / RAM / disk) | Bencode nesting limit, `.torrent` cap 10 MiB, RSS cap 5 MiB / 200 items, bounded channels for HTTP streaming, LRU stream-cache eviction against the quota | `torrent-core/src/control.rs`, `torrent-rss/src/lib.rs`, `torrent-engine/src/trackers.rs`, `torrent-stream/src/cache_budget.rs` | Implemented |
| Information disclosure | Log redaction runs on every line before it is stored (`RingLogger` calls `redact_sensitive`). It removes URL credentials, sensitive headers, private query parameters, and loopback stream tokens. It masks peer IPs when `privacy_mask_peer_ips_in_logs = true`, which is the default. | `torrent-diag/src/lib.rs`, `torrent-core/src/lib.rs` | Implemented. The spec calls it `RedactedLogger`. The code name is `RingLogger`. |
| Supply chain / memory CVE | `rusqlite 0.43.0` bundles `libsqlite3-sys 0.40.0` (SQLite >= 3.54.1), no OpenSSL in the lockfile, `cargo-deny` for advisories, bans, licenses, and sources, `cargo-audit` added to `ci-rust.yml` | `rust/Cargo.lock`, `rust/deny.toml`, `.github/workflows/ci-rust.yml` | Implemented. One advisory is ignored (see below). |

## Final M5 checklist

| Check | Result |
| :--- | :--- |
| `todo!` / `unimplemented!` / `NotImplementedYet` in `rust/crates/` | 0 matches |
| `workspace = true` in `rust/crates/` | 0 matches |
| `unwrap()` / `expect(` in non-test code | Audited. The only hits are constant regex compilation in `torrent-diag` (cannot fail), comments in `adapter.rs`, and code inside `#[cfg(test)]` modules. |
| Every `unsafe` block has a `// SAFETY:` comment | Yes: `torrent-ffi/src/fd_bridge.rs`, `torrent-http/src/disk.rs` (2 blocks) |
| No `openssl-sys`, `frostwire-rlibtorrent`, or GUI crate in `rust/Cargo.lock` | Confirmed by grep |
| `ci-rust.yml` green (fmt, clippy `-D warnings`, test, cargo-deny, cargo-audit) | Yes on commit `647a33a`: run `51785049623` (all six jobs success) |
| `ci-rust.yml` green on the LSD/UPnP/uTP wiring | Yes on commit `75d12b7`: run `51932422308` (all six jobs success, including `cargo test --workspace`) |
| `ci-ffi-check.yml` green (16 KB alignment, `rqbit` symbols, UniFFI Kotlin, `windows-latest` check) | Yes on commit `647a33a`: run `51785049625` |
| `ci-ffi-check.yml` green on `75d12b7` | Yes: run `51932422305` |

## Known gaps and accepted risks

- **RUSTSEC-2026-0293** (`ringbuf 0.4.8`): ignored in `rust/deny.toml`. It is reached only through
  `librqbit-utp 0.7.0`, which pins `ringbuf ^0.4.7` and stores `u8` values. `u8` has no panicking
  `Drop`, so the double-drop path cannot happen here. The ignore stays until upstream allows
  `ringbuf 0.5.2`. This is an accepted, documented risk, not a fixed one.
- **Stream server token rotation** is per session. Tokens are not persisted.
