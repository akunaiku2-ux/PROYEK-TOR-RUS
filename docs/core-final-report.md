# AGENT-CORE final report: `core-ready-v1.0.0`

Format from BAB 19.2 of `docs/prompts/PROMPT-AGENT-CORE.md`. Every claim below points to code, a
test, or a CI run. Items that need a real device or a live network are marked as such.

## 1. Engine identity and ADRs

- **Engine:** `rqbit` fork, pinned at revision `088b5c987a2ded11c0141cbe806e570d11e90c4f`
  (`scripts/prepare-rqbit.sh`), with the patches in `rust/patches/`. The reason for this fork is in
  ADR-0002.
- **Engine crate:** `librqbit 9.1.0` (patched tree). Its `build.rs` enables `cfg(rqbit_patched)` when
  the patched source is present. The `ALIRIN_RQBIT_PATCHED` flag was removed (handoff #10).
- **TLS:** `webpki-roots` only, with no `rustls-platform-verifier` in the core (ADR-0003).
  `TlsMode::PlatformVerifier` is refused with `UnsupportedTls` (not implemented).
- **SQLite:** `rusqlite 0.43.0` with `libsqlite3-sys 0.40.0` (bundled SQLite >= 3.54.1, RUSTSEC-2026-0459 fixed).
- **UniFFI:** `0.32.2`, with the local `uniffi-bindgen` crate (`uniffi::uniffi_bindgen_main()`).
- **ADRs (core):** `docs/adr/0001` through `0006`. The `0100`–`0102` ADRs belong to AGENT-UI.

## 2. Status matrix

Each row lists its status as **Selesai & teruji CI** (the code is in CI and the tests pass there) or
**Perlu uji jaringan / perangkat fisik** (needs a real network or device).

| Crate / feature | Status | Evidence |
| :--- | :--- | :--- |
| `torrent-db` (schema V001, repos, migrations with checksums) | Selesai & teruji CI | `rust/crates/torrent-db/tests/ledger.rs`, `ci-rust` test job |
| `torrent-engine` (sanitize, piece map, ledger guard, registry, policy, trackers, web seeds) | Selesai & teruji CI | unit tests in `src/`, `tests/registry_concurrency.rs` |
| `torrent-engine` production tracker over HTTPS / real swarm | Perlu uji jaringan | not testable in CI |
| `torrent-stream` (Range RFC 9110, 32-hex token with `ConstantTimeEq`, TTL, LRU quota, warm-up) | Selesai & teruji CI | `token.rs`, `cache_budget.rs`, `server.rs` tests |
| `torrent-webseed` (BEP 19, SSRF guard, redirect re-check) | Selesai & teruji CI | `ssrf_guard.rs`, `tests/server_mock.rs` |
| `torrent-http` (segmented, pause/resume, ETag check, RFC 5987 names) | Selesai & teruji CI | `tests/mock_http.rs` (including `paused_download_resumes_to_the_same_bytes`) |
| `torrent-rss` (BAB 11 limits, dedup, baseline first poll) | Selesai & teruji CI | `torrent-rss` unit tests, `rss_poll` tests in `torrent-core` |
| `torrent-diag` (redactor, ring log) | Selesai & teruji CI | `torrent-diag` tests |
| `torrent-core` facade (BAB 13.3 methods, events, self_check, storage, tracker edits) | Selesai & teruji CI | `torrent-core` tests, including `stream_only_ledger_survives_a_restart`, `tracker_edits_add_and_remove_on_a_live_torrent`, `ticker_sends_snapshots_to_a_subscriber` |
| `torrent-ffi` (UniFFI surface, FD helper, `Weak` listener) | Selesai & teruji CI | `ci-ffi-check`: 16 KB alignment, `rqbit` symbols, Kotlin bindings generated, `windows-latest` check |
| Stream-only playback in a real player (ExoPlayer, VLC) | Perlu uji perangkat fisik | depends on AGENT-UI and a device |
| Android Doze and OEM battery behaviour | Perlu uji perangkat fisik | not testable in CI |
| NAT / UPnP on a real router | Perlu uji jaringan | UPnP port mapping is wired through `enable_upnp` (CI-confirmed on `75d12b7`, default off, needs `listen_port` set). Real router behaviour is untested. DHT is on. |
| Public 4K torrents | Perlu uji jaringan | not testable in CI |

**Not implemented, by decision or by gap:**
- `default_run_mode`: stored and validated. The core applies no logic: the UI chooses between
  `add_torrent` and `add_stream_only_torrent` and reads this value for its default.
- Applied, not listed as gaps: `enable_lsd`, `enable_upnp`, `enable_utp` (`75d12b7`), and
  `enable_pex` through patch `rust/patches/0002` to the pinned rqbit fork, `webseed_enabled`,
  `global_max_ul_bps`, `no_seed_default` (`088b3ab`, CI-confirmed). See
  `docs/contracts/core-api-spec.md`.
- `TlsMode::PlatformVerifier`: refused.
- The FFI does not export the peers, web seeds, or speed history fields of `TorrentDetailRecord`
  (listed in `docs/contracts/uniffi-contract.md`).
- No `governor` crate. Per-torrent download limits are used instead, and the cap rules live in
  `torrent-core/src/governor.rs`.
- Proxy passwords are kept in memory for the session only. They are not stored in the database.

## 3. Evidence for the reference bugs

| Reference | Where it is handled | Test |
| :--- | :--- | :--- |
| `#735` (ledger ahead of the engine after a crash) | `torrent-engine/src/ledger_guard.rs` (`startup_decision`, checkpoint loop), `journal.rs` | `startup_flags_ledger_ahead_of_engine` |
| `#773` (stuck near-done piece) | `ledger_guard.rs` (`watchdog_should_recover`, `watchdog_step`) | `watchdog_triggers_on_stuck_near_done_piece` |
| `#711` (registry races) | `torrent-engine/src/registry.rs` | `tests/registry_concurrency.rs` |
| Sparse-file lie (file size inflating progress) | `ledger_guard.rs`: `progress_ratio` uses verified pieces only, never file sizes | `progress_never_uses_file_size_and_is_clamped` |
| SSRF | `torrent-webseed/src/ssrf_guard.rs`: non-public IPs blocked, DNS pinned, at most 5 redirects, each re-checked | `ssrf_guard` tests, `server_mock.rs` |
| Path traversal | `torrent-engine/src/sanitize.rs`: `sanitize_torrent_relative_path()` and a symlink check | `symlink_escape_is_refused` and the sanitizer tests |
| `RUSTSEC-2026-0459` (SQLite) | `rusqlite 0.43.0`, `libsqlite3-sys 0.40.0`; `cargo-audit` in `ci-rust.yml` | the `audit` job in `ci-rust` |

**Accepted risk:** `RUSTSEC-2026-0293` (`ringbuf 0.4.8`) is ignored in `rust/deny.toml` and in the
`cargo-audit` step. It is reached only through `librqbit-utp`, and its element type has no panicking
`Drop`. It stays ignored until upstream allows `ringbuf 0.5.2`. See `docs/security.md`.

## 4. Green CI evidence

- **Tag `core-ready-v1.0.0`** (annotated, object `b80f577`) peels to merge commit `e1a49c2`
  (PR #36, merged into `main`). An earlier version of this report named `b69e666` (PR #16); that
  was wrong and is corrected here. The CI runs for this tag were started with `workflow_dispatch`,
  because `ci-rust.yml` and `ci-ffi-check.yml` trigger on branch pushes only:
  - `ci-rust`: `51921989179` (success)
  - `ci-ffi-check`: `51921991350` (success)
- **Final core tag `core-ready-v1.0.1`** points to `4c464b6` (`main` after PR #48, which contains all core
  work). Green on the tag by `workflow_dispatch`: `ci-rust` `51981563857`, `ci-ffi-check` `51981566556`.
  It was created because `core-ready-v1.0.0` is published (and the joint `v1.0.0` release uses it) and
  was not moved. The `v1.0.0` tag keeps its evidence below.
- **Current `main` head `c3a698f`** (PR #39, which adds the `enable_lsd`, `enable_upnp`, and
  `enable_utp` wiring, the CI-confirmed docs, and the rustfmt fixes): all checks green. Runs:
  `ci-rust` push `51935098099`, `ci-rust` dispatch `51935134650`, `ci-ffi-check` push
  `51935098079`, `ci-ffi-check` dispatch `51935137205`. PR #39 checks at `8466ff6`: 20 of 20 success.
- **Run IDs on `b69e666` (verified green before tagging):**
  - `ci-rust`: `51916819563`
  - `ci-ffi-check`: `51916821926`
  - `Windows Portable App`: `51916805156`
  - `Android Hybrid APK`: `51916805178`
- **Earlier run IDs on the M3–M5 head `7ba8e5f`:** `ci-rust` `51787021058`, `ci-ffi-check`
  `51787021096`, all 21 checks success.
- **Known workflow fix:** `ci-windows-polish.yml` ran on tag pushes, and its commit step failed
  there. It is now limited to branch pushes. This is the only change after `b69e666` in the
  core-related tree.

## 5. Handoff summary

- **`handoff:ui-to-core`:** issue #10 was closed. It asked to remove `ALIRIN_RQBIT_PATCHED` and to
  build the patched path on the Windows side. Both are done. No `handoff:ui-to-core` issue is open.
- **`handoff:core-to-ui`:** none were open.
- **Still open:** issue #2 (Status Board), kept open for AGENT-UI's joint `v1.0.0` release.
