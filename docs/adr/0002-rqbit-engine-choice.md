# ADR-0002: rqbit engine source and exact revision

- Status: Accepted (M0)
- Owner: AGENT-CORE

## Context
CORE-HC-02/03 require exactly one pure-Rust BitTorrent engine from the rqbit family, pinned to an
exact SHA, licensed Apache-2.0. Two sources were audited (see `docs/core-audit.md`):

1. `ikatson/rqbit` `main` = `f23bacdddcc5318caa813418b8eb1b1d7307faaa` (2026-11-03), version 9.0.x line.
2. `anefzaoui/rqbit` branch `mdm/mse-spec-prime` = `088b5c987a2ded11c0141cbe806e570d11e90c4f`
   (2026-12-13), workspace version **9.1.0**. It is 75 commits ahead of upstream `main` and contains
   every fix branch of the fork (`mdm/*`), upstream PRs and the MSE/PE, BEP 19 web seeds, file
   priorities, per-torrent limits and bind/interface options.

## Decision
Use **`anefzaoui/rqbit` at `088b5c987a2ded11c0141cbe806e570d11e90c4f`**, through a git dependency:

```toml
librqbit = { git = "https://github.com/anefzaoui/rqbit.git",
             rev = "088b5c987a2ded11c0141cbe806e570d11e90c4f",
             default-features = false, features = ["rust-tls"] }
```

Rationale:
- It is a strict superset of upstream `main` (`git rev-list` shows upstream `main` has 0 commits
  that the tip lacks, and the tip includes all `mdm/*` fix branches). Option A of the Master Prompt.
- The Apache-2.0 `LICENSE` at the tip is the upstream Igor Katson text; the workspace manifests say
  `license = "Apache-2.0"`. The GPL-3.0 projects (`misterdownloadmanager`, `Maglev`,
  `hyperstream-android`, `Orion-Store`) are not used as source; we only read their public issues.
- Pinning by SHA means the dependency is immutable even if the branch moves.

Rejected: `ikatson/rqbit` `main` (missing the 9.1.0 features listed above; fallback option B).

## Known risks
- **Missing upstream commits:** the chosen tip lacks upstream `f23bacdd` (lsd multi-registration),
  `582a0d9c` (torrents silently not added under concurrent add; related to #711) and `7d70feaa`
  (metrics). Accepted for M0 as a documented gap. M1 must test concurrent `add_torrent` (#711 test) and
  either prove the behaviour is correct without `582a0d9c` or record a new decision (for example a
  cherry-picked fork revision, which would need a new SHA and a new ADR). Pinning the fork's
  `robustness-fixes` instead is rejected: it lacks MSE/PE, web seeds and file priorities.
- The source is a fork branch, not a crates.io release. If the fork owner deletes the branch, the
  commit remains reachable only while GitHub keeps it. Mitigation: a vendored copy under
  `third_party/` is **not** done in M0; re-evaluate in M5 if the commit becomes unreachable.
- `librqbit` manifests still list `openssl` in `[workspace.dependencies]`. It is not enabled with
  `rust-tls`; CI asserts that `openssl-sys` is absent from `Cargo.lock` (see `ci-rust.yml`).
- Upstream issues `#735` and `#773` are still open upstream. The fork's commits do not claim to fix
  them; mitigation is in `torrent-engine` (ledger guard, BAB 7.3), not in the fork.

## Consequences
- `torrent-engine` is the only crate allowed to depend on `librqbit`. No `librqbit` type may appear in
  any public API of `torrent-core` or `torrent-ffi` (adapter isolation, BAB 5/7).
- Upgrading the rev requires a new ADR (or amendment) and a green `ci-rust.yml` run.

## Revision (M2): DNS pinning and proxy in the fork's HTTP client

- Status: Revised (M2). The fork patch below is **pending**; it is not yet in the pinned SHA.
- Superseded in part by "Final state (M2 completion)" below: the DNS decision (items 1 and 3)
  no longer applies. The fork's HTTP client is not patched for DNS. Hostnames are served by the
  engine fallback, which pins addresses. Items 2 (proxy) and the wiring below still apply.
- Owner: AGENT-CORE

### Why
ADR-0006 recorded a known gap: the fork resolves DNS for native web seeds itself, so a public
hostname that later resolves to a private address (DNS rebinding) is not caught by the sync
`web_seed_filter`. The user chose to fix this in the fork's HTTP client instead of disabling
native web seeds. Proxy support (SOCKS5 and HTTP) for web seeds was also chosen for M2.

### Decision
1. The fork's web seed HTTP client gets the same connection policy as `torrent-http::transport`:
   connect to pre-validated addresses (`pinned`), so DNS is not used after the SSRF check.
2. The same client gets an optional outbound proxy (SOCKS5 with optional username/password, and
   HTTP `CONNECT` for `https`, absolute-form for `http`).
3. The fork change is a new commit on the fork's branch. ADR-0002's pinned SHA is updated only
   after that commit exists and CI on the fork passes. Until then the gap in ADR-0006 stays open.

### Implemented in this repository (AGENT-CORE)
- `torrent-http::transport`: `Net::pinned`, `Net::proxy` (`Proxy::Socks5`, `Proxy::Http`),
  `Proxy::parse`, and `Auth`. The `Net` type is the reference behaviour for the fork patch.
- Tests: `torrent-http/tests/proxy.rs` (SOCKS5 with a domain name against a mock proxy) and
  unit tests for the base64 credentials and URL parsing.
- `torrent-webseed::PieceJob::proxy` passes the proxy to the piece fetch. The engine's proxy
  (`EngineConfig::proxy`) reaches every `PieceJob` through `webseed_fallback::run` (done in M2).

### Consequences
- (Superseded by "Final state (M2 completion)".) The rebinding gap is closed by the engine fallback
  for hostnames. Native web seeds accept public IP literals only.
- With an HTTP proxy, the proxy resolves names itself, so pinning cannot be enforced on that path.
  SOCKS5 with pinned addresses sends the checked IP to the proxy.

### Implementation (M2, supersedes "pending" above)
- The fork patch is kept as a file: `rust/patches/0001-store-verified-piece.patch`. It is made
  against `088b5c98` and adds `TorrentStateLive::store_verified_piece` and
  `PieceTracker::reserve_specific`, so bytes verified by `torrent-webseed` can be written into
  the engine. Pieces that are complete or in flight are refused.
- `scripts/prepare-rqbit.sh` downloads `https://codeload.github.com/anefzaoui/rqbit/tar.gz/088b5c98…`,
  checks the SHA-256 `3365dcde68308a13403849ccd154a3726bb357a87d50aa5db874232a1b78699b`, extracts
  it to `third_party/rqbit-088b5c98/` (git-ignored), and applies the patches. Every job that runs
  cargo runs it first.
- `rust/Cargo.toml` has a `[patch."https://github.com/anefzaoui/rqbit.git"]` section that maps the
  11 rqbit crates used by the lock to that folder. `torrent-engine` keeps the git dependency.
- Known limits: `windows/` (AGENT-UI) is a separate workspace, so the `[patch]` does not reach it.
  Its build needs the same prepare step. `windows-core-check` no longer uses `--locked`, because the
  lock changes with the patch; the `lockfile` job resolves it.
- (Superseded by "Final state (M2 completion)".) The DNS rebinding gap in ADR-0006 is closed for
  hostnames by the engine fallback, which pins the addresses it checked. The fork's client is not
  patched for DNS.

### Final state (M2 completion)
- The fork's native web seed path is limited to public IP literals (`native_web_seed_allowed`).
  Hostnames are served only by the torrent-engine fallback, which pins the addresses it checked.
  This closes the DNS rebinding gap in ADR-0006 without changing the fork's HTTP client, so the
  "patch the fork's HTTP client" option is not needed for DNS.
- The fork patch still provides `store_verified_piece` and `reserve_specific` (rust/patches/0001).
- The proxy for web seeds is passed to `start_webseed_fallback` per torrent.
- Build gating: `torrent-engine/build.rs` sets `cfg(rqbit_patched)` only when the patched source is
  present (`third_party/rqbit-088b5c98` contains `store_verified_piece`). Without it, verified
  injection and the fallback return an explicit error. This applies to the independent `windows/`
  workspace, whose CI does not yet run `scripts/prepare-rqbit.sh`. Until AGENT-UI adds that step
  (handoff:ui-to-core), the Windows build has no web seed fallback. This is a known gap, not a
  silent one.

## M2 completion (final)

Supersedes the "pending" statements above where they differ.

- **Wiring.** Every add path arms the web seed fallback: `add_magnet` (`ws=`), the `.torrent`
  paths (`url-list`), and resumes. The fallback task reads the layout after the metadata is
  known, so magnets without metadata are covered. Torrents with padding files are refused inside
  that task.
- **Exact sources (`xs=`, BAB 8.2).** `Engine::add_magnet` fetches each `xs=` `.torrent` through
  the guard, capped at 10 MiB and 60 s. The info hash must match the magnet's `xt`, otherwise the
  source is skipped. Only then is the magnet added as bytes.
- **Redirects (BAB 8.3).** Followed by hand, at most 5 hops, and each hop goes through
  `check_redirect` with its addresses pinned. Redirects are no longer refused outright.
- **Range responses.** A `200` to a ranged request is `RangeIgnored`, and any other status or a
  short body is a failure. The piece is verified with SHA-1 before it is stored.
- **Layout.** `torrent_webseed::Layout::new` checks the piece count, contiguous files, and the
  single-file rule before any request. The engine builds it from the resolved metadata.
- **Health (BAB 8.4).** Per web seed: three soft failures or one hard failure (`404`, `410`,
  `403`) start a 60 s / 300 s / 1800 s cooldown. Each attempt is written to `torrent_webseeds`
  when a ledger is attached before the torrent is added. The stored URL has no credentials or
  query. Without a ledger, health stays in memory.
- **Proxy.** SOCKS5 and HTTP proxy apply to every web seed fetch and to `xs=` fetches.
  Limit: with an HTTP proxy, the proxy resolves names and pinning does not apply (ADR-0006).
- **Tests.** `torrent-webseed/tests/server_mock.rs` (feature `loopback-test`, enabled only for the
  tests through a self dev-dependency): single-file and two-file pieces, hash mismatch, `404` hard
  failure, `500` soft failure, manual redirect, five-hop limit, `200` to a range request, proxy
  absolute-form request, the public entry point refusing loopback, and the 10 MiB cap.
  Unit tests cover `Layout`, `web_sources` (`ws=`/`xs=`/`url-list`), and cooldowns.
  `torrent-db/tests/webseed_status.rs` covers the status rows.
- **Not covered by a test.** The engine-level path (add, then fallback fetch) needs a real
  torrent with `url-list` and a loopback web seed. The SSRF guard blocks that in production
  builds, so it is checked only by the parts above and the CI build.
- **Build gate.** `build.rs` enables `cfg(rqbit_patched)` when the patched tree exists (its sentinel
  file contains `store_verified_piece`). No environment flag is needed. Both `rust/` and `windows/`
  point their `[patch]` table at the same tree, so both build the patched path after
  `scripts/prepare-rqbit.sh` runs. The earlier `ALIRIN_RQBIT_PATCHED` flag was removed (handoff #10).
  Reason: `windows/` has the patched tree on disk after `ci-windows.yml` runs `prepare-rqbit.sh`
  (AGENT-UI, main commit `2d8a941`). But `windows/Cargo.lock` links the unpatched git librqbit.
  With the flag alone the Windows build failed to compile the patched path.
- **Windows status.** The Windows build uses the stub path, with no web seed fallback and an
  explicit error if it is called. That is the same state as before handoff #10. It is a known gap.
  To close it, AGENT-UI must add the same `[patch]` to `windows/Cargo.toml` and update
  `windows/Cargo.lock`. Core then drops the flag. The request is posted on handoff issue #10.

