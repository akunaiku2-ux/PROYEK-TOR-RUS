# Core API spec (M0 contract, v0.1.0)

This file is the contract between `AGENT-CORE` and `AGENT-UI`. Changing a name, type or meaning is a
breaking change: open an Issue labelled `handoff:core-to-ui` + `contract-change` before merging.

## Crates and their public surface

| Crate | Public surface at v0.1.0 | Consumer |
|---|---|---|
| `torrent-core` | `TorrentEngine` facade, `CoreConfig`, `TlsMode`, DTOs, `TorrentCoreError`, `EngineEvent` | `windows/` (in-process), `torrent-ffi` |
| `torrent-ffi` | UniFFI surface mirroring `torrent-core` (see `uniffi-contract.md`) | `app-android/` |
| others | internal to `torrent-core` | none |

## v0.1.0 facade (signatures fixed; bodies implemented in M3, see below)

```rust
pub struct CoreConfig { pub data_dir: std::path::PathBuf, pub tls: TlsMode }
pub enum TlsMode { WebpkiRoots, PlatformVerifier }
pub struct TorrentEngine { /* private */ }
impl TorrentEngine {
    pub fn new(config: CoreConfig) -> Result<Self, TorrentCoreError>;
    pub fn engine_version(&self) -> String;   // "torrent-core <crate ver> / rqbit 9.1.0 @088b5c98"
}
```

At M0 `TorrentEngine::new` only validates the config and returns a typed error for
`TlsMode::PlatformVerifier` (not yet supported). No function panics.

## M3 additions (additive, v0.1.x)

The session and library surface is now live. All calls are additive; no M0 name changed.

- Session: `start`, `shutdown` (async). Torrent calls before `start` return error 1003 `NotStarted`.
- Torrents: `add_magnet`, `add_torrent_bytes`, `list_torrents`, `get_torrent`, `pause_torrent`,
  `resume_torrent`, `remove_torrent`, `pause_all`, `resume_all`, `set_torrent_download_limit`,
  `set_sequential_mode`. Ids are 40 lowercase hex digits (the info hash).
- Settings: `get_setting`, `set_setting`, `list_settings`, `export_settings`, `import_settings`,
  `update_settings(patch)`. A patch is a JSON object with only the keys to change. Every key is checked
  first, and the write is all or nothing. Unknown keys are refused.
- Self check: `self_check` reports the SQLite version (3.54.1 or later), whether the data directory
  accepts a write, whether a loopback socket binds, and whether the engine is running. `ok()` needs all four.
  Every key and value is checked against its type and range. Import is all or nothing.
  Settings that the engine reads at `start` (`enable_dht`, `listen_port`, `mse_mode`) apply at the
  next start. `listen_port` `0` means no incoming listener.
- Limits: the global `global_max_dl_bps` and the per-torrent cap both apply; the smaller wins.
  `max_concurrent_torrents` caps running torrents. A new torrent over the cap is added paused.
- Proxies: `add_proxy`, `list_proxies`, `remove_proxy`, `set_active_proxy`, `probe_proxy`. A
  password is held for the session only and never written to the ledger.
- Playback: `save_playback`, `continue_watching`, `clear_playback`.
- RSS: `add_rss_feed`, `list_rss_feeds`, `set_rss_feed_enabled`, `remove_rss_feed`,
  `list_rss_items`, `poll_rss_feed_now(id) -> u32` (new items stored). A running session also polls due
  feeds every 60 seconds (`poll_due_rss_feeds`). A feed is fetched through the SSRF guard with its ETag and
  Last-Modified, at most 5 MiB and 20 seconds, and at most 200 items per poll. The first poll of a feed only
  records its items and starts nothing. Later matches with `auto_mode = download` and `auto_start` add a
  magnet when the item has an info hash. Items with only a `.torrent` link are recorded, not downloaded.
  Failures are kept on the feed (`last_error`).
- Controls (BAB 13.3): `inspect_magnet`, `inspect_torrent_bytes`, `inspect_torrent_path` (a torrent added
  paused to read its files, then removed; its files on disk are kept; magnet metadata wait is bounded at 30 s),
  `add_torrent(AddTorrentRequest)`, `list_torrents_filtered(TorrentListFilter)`, `get_torrent_detail`,
  `recheck_torrent` and `force_reannounce` (both re-add the torrent with its files kept, since the engine has
  no separate verify or announce call), `set_file_priority(id, file_index, FilePriority)` (a `Skip` file is not
  downloaded), `set_share_limits(id, ratio, seed_time_secs, no_seed)`, `enforce_share_limits()` (run by the
  60-second tick; pauses finished torrents whose rule holds), `set_torrent_speed_limits(id, max_dl, max_ul)`
  (the global download cap still applies, and the smaller cap wins), and `keep_streamed_file(id, target_dir)`
  (for the whole torrent, not one file). Share rules and file priorities last for the session.
  `list_torrents` keeps its signature. The filter is `list_torrents_filtered`.
- Piece map: `get_piece_map_for_file(id, file_index, max_buckets)` groups the file's pieces into at most
  `max_buckets` buckets (4096 at most): `0` none there, `1` some, `2` all. Needs resolved metadata.
- Platform: `on_app_foreground(is_foreground)`. In the background, RSS feeds poll at twice their interval.
  `set_stream_cache_quota_bytes(bytes)` writes `stream_cache_quota_bytes` and applies it to the running session at the next sweep.
- Streams: `open_stream(id, file_index) -> StreamSession` grants a loopback URL for one file, with pieces
  requested in order. `add_stream_only_torrent(bytes)` adds a `.torrent` whose files go to the stream
  cache (`data_dir/stream_cache`), and the cleaner removes them after a 30 s grace period. The cache is
  attached at every start, with the quota from settings. `close_stream(session_id)` revokes it. Shutdown stops the stream server.
- HTTP downloads: `probe_http_url`, `enqueue_http_download`, `list_http_downloads`, `pause_http_download`, `resume_http_download`, `cancel_http_download` (segmented only can pause; resume checks size and strong ETag; custom headers not yet supported).
- Storage: `storage_status` (free bytes and the stream cache quota), `get_storage_breakdown` (adds the stream cache bytes in use; zero while the session is stopped), `evict_stream_cache_now` (runs the cache sweep, returns bytes freed; needs a running session). `clear_cache_category(CacheCategory::StreamCache)` removes the stream-only files that no stream uses and no pin keeps. A torrent with a pinned or open file keeps all its files. Returns the bytes freed; needs a running session. `StreamCache` is the only category: the app has no other cache.
- Network: `notify_network_state`, then `apply_network_policy` (async). With `wifi_only` on, a
  cellular or offline link pauses the torrents the policy paused, and they resume when the link
  returns. Torrents the user paused stay paused.
- Events: `subscribe()` returns a broadcast receiver of `CoreEvent`. Lagging receivers skip old
  events. Change events carry ids and flags only. While a session runs and someone subscribes,
  `TorrentsTick { torrents }` carries a summary of every torrent every 200 ms (`TICK_MS`). The
  ticker stops on shutdown. Other events are sent on change.
- Logs: lines are redacted, kept in memory, and written to `data_dir/logs/alirin.log`, which
  rotates at 1 MiB and keeps three old files.
- Platform (`torrent-ffi`): `add_torrent_from_fd(fd)` reads a detached `.torrent` descriptor (10 MiB cap).
  The event listener is held weakly by the forwarding task and released by `shutdown`; see
  `uniffi-contract.md`.
- Applied at session start (`start`, CI-confirmed on `088b3ab`): `enable_lsd`, `enable_upnp`,
  `enable_utp`, `enable_pex`, `webseed_enabled`. UPnP and uTP take effect only when `listen_port`
  is non-zero. `enable_pex` stops PEX sending and needs the patched rqbit fork
  (`rust/patches/0002`); incoming PEX is still read. `webseed_enabled` stops the torrent's own web
  seeds and the HTTP fallback.
- Applied on change or add (CI-confirmed on `088b3ab`): `global_max_ul_bps` combines with each
  torrent's own upload cap (the smaller wins) and is re-applied to every torrent when it changes;
  `no_seed_default` gives each torrent added afterwards the no-seed rule.
- `default_run_mode`: stored and validated. The core adds no logic for it. The UI reads it and picks
  the add call (`add_torrent` or `add_stream_only_torrent`).

## Rules
- No type from `librqbit`, `rusqlite`, `reqwest`, `axum`, or `hyper` appears in these signatures (BAB 13).
- Paths are passed as UTF-8 strings across FFI; invalid UTF-8 is an error, not a panic.
- All numeric DTO fields that can be large use `u64`; the FFI never receives a 50 000-element JSON array.
- Versioning: semver on `core-contract-v<MAJOR.MINOR.PATCH>`; M0 tag is `core-contract-v0.1.0`.

## Names of BAB 13.3

The methods of BAB 13.3 are implemented under these names. Where the name differs, the BAB name is
listed with the one in this release. Behaviour follows the BAB description, except as noted above.

| BAB 13.3 name | In this release |
|---|---|
| `initialize` | `TorrentEngine::new` and `start()` |
| `get_settings()` | `list_settings()` (and `get_setting(key)`) |
| `update_settings(patch)` | `update_settings(patch)` |
| `export_config_json()` / `import_config_json(json)` | `export_settings()` / `import_settings(json)` |
| `upsert_proxy(input)` / `delete_proxy(id)` | `add_proxy(input)` / `remove_proxy(id)` |
| `set_active_proxy`, `probe_proxy`, `list_proxies` | same names |
| `upsert_rss_feed(input)` / `delete_rss_feed(id)` | `add_rss_feed(input)` / `remove_rss_feed(id)` |
| `list_rss_feeds`, `list_rss_items`, `poll_rss_feed_now` | same names |
| `upsert_playback_progress` / `list_continue_watching` / `clear_playback_history` | `save_playback` / `continue_watching` / `clear_playback` |
| `get_redacted_logs(limit)` / `clear_logs()` | `recent_logs(limit)` (returns `Vec<String>`) / `clear_logs()` |
| `subscribe_events()` | `subscribe()` in Rust; `set_event_listener` in the FFI |
| `add_tracker`, `remove_tracker`, `revoke_stream_token` | same names |
| `get_storage_breakdown`, `evict_stream_cache_now`, `clear_cache_category` | same names |
| `probe_http_url`, `enqueue_http_download`, `list_http_downloads`, `pause_http_download`, `resume_http_download`, `cancel_http_download` | same names |
| `self_check` | same name; reports SQLite, data directory, loopback bind and engine state |
