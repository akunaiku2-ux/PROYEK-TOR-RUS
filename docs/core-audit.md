# AGENT-CORE M0 audit

Audit date: 2026-12-22. All sources were cloned with `git clone --depth` into `/tmp/refs/` (not committed).
Skills research is in section 4.

## 1. Reference repositories

| Repo | License (GitHub) | Commit audited | Date | Use |
|---|---|---|---|---|
| `ikatson/rqbit` | Apache-2.0 (manifests) | `f23bacdddcc5318caa813418b8eb1b1d7307faaa` | 2026-11-03 | Upstream baseline |
| `anefzaoui/rqbit` (`mdm/mse-spec-prime`) | Apache-2.0 (`LICENSE`) | `088b5c987a2ded11c0141cbe806e570d11e90c4f` | 2026-12-13 | **Chosen engine source (ADR-0002)** |
| `baigcoder/rivulet` | NOASSERTION (TypeScript) | `c40a26ba1004b1c041dabe309d612a30bf68f6dc` | 2026-11-04 | Idea reference only (no code copied) |
| `ventic/ventic` | MIT (TypeScript) | `418fee8a2602312435296a2fdb89fbca2e22a875` | 2026-12-13 | Idea reference only |
| `Kaos599/Maglev` | **GPL-3.0** | `7148be44ba77cec3b0fb4d9a60d6e3652b7a110d` | 2026-12-21 | **Ideas only; no line copied (HC-09)** |
| `djsusmith/hyperstream-android` | **GPL-3.0** | `bdb892002cc54e867c3220bec7bb754ac38c1e72` | 2026-11-23 | **Ideas only; no line copied (HC-09)** |

GPL-3.0 repositories were read for public behaviour and issue descriptions only. Nothing from them is in
our code, and no file was copied.

## 2. rqbit fork and upstream comparison

- Upstream `ikatson/rqbit` has 216 open issues (GitHub API, 2026-12-22).
- `anefzaoui/rqbit` `main` is identical to upstream `main`. All additional work lives on `mdm/*`
  branches, `robustness-fixes`, `bencode-checked-numbers`, and PRs #1 and #2 of the fork.
- `mdm/mse-spec-prime` (tip `088b5c98`, 2026-12-13) is 75 commits ahead of `f23bacdd`, and every
  other `mdm/*` branch is an ancestor of it. Checked with `git merge-base --is-ancestor`.
- **Gap found:** the tip is 5 commits *behind* upstream `main`. `git cherry` shows 2 of them already
  present in the tip as equivalent patches (`374588c8` HAVE fix, `4491b61e` test harness). **3 are
  missing from the tip:**
  - `f23bacdd` fix(lsd): allow for multiple registrations for the same infohash
  - `582a0d9c` Fix torrents silently not added when adding many concurrently (relevant to #711)
  - `7d70feaa` fix(metrics): export peers.seen as rqbit_peers_seen (metrics only)
  These are recorded in ADR-0002 as known gaps. The fork's `robustness-fixes` branch contains them but
  lacks MSE/PE and the 9.1.0 features, so no single fork revision has everything.
- Other fork-only candidates not in the tip: `pr/2` `6eabafbd` "librqbit: make uTP bind failures
  optionally fatal" (1 commit); `robustness-fixes` (16 commits, mostly rebased copies).
- Workspace version: **9.1.0**. Member crates: `librqbit`, `librqbit-core`, `librqbit-buffers`
  (package `buffers`), `librqbit-bencode` (`bencode`), `librqbit-dht` (`dht`), `librqbit-peer-protocol`,
  `librqbit-tracker-comms`, `librqbit-sha1-wrapper`, `librqbit-upnp`, `librqbit-upnp-serve`,
  `librqbit-lsd`, `librqbit-clone-to-owned`, plus the `rqbit` binary and a Tauri `desktop` app
  (not used).
- Feature set of `librqbit` (9.1.0): `default-tls`, `rust-tls` (`reqwest/rustls`, `sha1w/sha1-ring`),
  `http-api`, `http-api-client`, `webui`, `disable-upload`, `prometheus`, `postgres`, `watch`,
  `upnp-serve-adapter`, `tokio-console`, `storage_middleware`. We use `default-features = false,
  features = ["rust-tls"]` only.
- Public API used by `torrent-engine` (verified in `crates/librqbit/src/lib.rs` and `session.rs`):
  `Session::new_with_opts`, `SessionOptions` (`dht`, `bind_ip`, `listen`, `connect`, `persistence`,
  `fastresume`, `encryption`, `web_seed_filter`, `peer_filter`, `udp_tracker_filter`,
  `configure_http_client`, `disable_trackers`, `disable_network_watch`, `ratelimits`, ...),
  `Session::add_torrent(AddTorrent, Option<AddTorrentOptions>)`, `AddTorrentResponse`,
  `ManagedTorrent` (`pause`, `unpause` via session, `update_only_files`, `set_file_priorities`,
  `set_piece_order`, `set_ratelimits`, `stats`, `wait_until_initialized`, `wait_until_completed`,
  `tracker_swarm`), `TorrentStats`, `FileStream`, `PieceOrder`, `EncryptionPolicy`, `WebSeedStats`,
  `ListenerOptions`, `ConnectionOptions`, `CreateTorrentOptions`, `create_torrent`.
- `Session::delete` still contains `.expect("TODO")` on `metadata.load_full()`. Our adapter must not
  call `delete` on a torrent without metadata; we guard it in `torrent-engine`. This is a fork
  defect recorded for M1.
- `TorrentMetaV1` parsing returns errors; piece length 0 is refused by the fork's `e5b0c50b`.

## 3. Issue status (ikatson/rqbit and fork)

| Issue | Topic | Status in `088b5c98` | Our mitigation |
|---|---|---|---|
| #689 | `stream` waits for initial check | Not verified by test; `wait_until_initialized` exists | `torrent-engine` waits for `Initializing` to finish before streaming (M1) |
| #711 | concurrent torrent IDs | Fork ships `persistence.next_id()` and `add_torrent` lock-protected id checks | Engine allocates IDs only through `Session` |
| #717 | (see upstream) | Verify in M1 test | Regression test planned |
| #719 | HAVE broadcast | Upstream PR `a21b06e3`/`374588c8` "announce HAVE also for pieces the peer's bitfield claims" is in the fork | Included |
| #735 | pieces lost between `.bitv` flush on pause/stop | Fork has `f2949d69` "Bitfield: a synchronous flush is on disk when it returns" and `503b99d8` paused torrent closes files; **not proven** | Ledger guard (BAB 7.3): checkpoint table + recheck on startup |
| #765 | UTF-8 `name.utf-8` | Fork `bad901e9`/`411e58b7` | Included |
| #773 | ledger/bitfield mismatch after restart | Not proven fixed | Ledger guard (BAB 7.3) |

Status of #735/#773 is "fork changes exist, not proven by test". The ledger guard in `torrent-engine` is
the mitigation we own, with tests in M1.

## 4. Agent-skills research (public sources, read via shallow clones)

- `addyosmani/agent-skills` (2026-12-19): 27 skills, e.g. `spec-driven-development`,
  `planning-and-task-breakdown`, `incremental-implementation`, `test-driven-development`,
  `security-and-hardening`, `ci-cd-and-automation`, `documentation-and-adrs`, `source-driven-development`.
- `obra/superpowers` (2026-12-11): 14 skills, e.g. `writing-plans`, `executing-plans`,
  `verification-before-completion`, `systematic-debugging`, `subagent-driven-development`.
- `anthropics/skills` (2026-12-04): 17 skills, e.g. `webapp-testing`, `skill-creator`, `mcp-builder`.

Adopted for CORE: spec-driven and incremental delivery (addyosmani), verification before completion and
systematic debugging of CI failures (superpowers), ADRs and security checklist (addyosmani).
Not used: frontend and document-generation skills (out of scope for a Rust engine).

## 5. Findings from Maglev, Rivulet, Ventic, HyperStream (ideas only)

- Maglev / HyperStream (GPL-3.0): confirmed that a loopback stream server with range requests and
  cancel-on-seek is the common approach. No code read beyond file layout; no code copied.
- Rivulet / Ventic (TypeScript): RSS rule matching and a "stream-only" flow exist. Our design is
  independent (ADR-0005).

## 6. Open items carried to later milestones
- Verify the fork's #717 and #689 behaviour with tests in M1.
- Confirm `reqwest` 0.13 `rustls` feature set does not pull `aws-lc-sys` C build on Android; if it does,
  choose `rustls-no-provider` + `ring` (ADR-0003 update).
- Choose and test the Android TLS path on device before M5.
