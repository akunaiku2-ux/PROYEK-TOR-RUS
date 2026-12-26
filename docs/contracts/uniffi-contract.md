# UniFFI contract (M3)

- UniFFI version: **0.32.2** (`uniffi = "=0.32.2"`), proc-macro scaffolding (`uniffi::setup_scaffolding!()`
  in M3).
- Bindings generator: local crate `rust/crates/uniffi-bindgen` whose `main` calls
  `uniffi::uniffi_bindgen_main()` (required by 0.32.2; `run_main` was removed).
- Target: `aarch64-linux-android` only (`arm64-v8a`), built with `cargo ndk -t arm64-v8a -P 26`,
  NDK **27.2.12479018** (r27c), 16 KB page alignment via
  `RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"`.
- Kotlin bindings are generated in CI (M3) and published as an artifact; `app-android/` consumes them.

## Rules
- Callback interfaces hold a `Weak` reference to the engine handle (no `Arc` cycle).
- Every exported function is wrapped in `std::panic::catch_unwind`; a panic becomes `TorrentCoreError::Internal`
  with no internal detail (HC-08).
- Errors are a flat `enum` with a stable numeric code and a short message without paths, tokens or IPs.
- Raw file descriptors: accepted only as `i32` on Unix, wrapped in an owning type that closes exactly once.
- Records use `u64` for byte counts and `u32` for indices.

## Surface (M3, maps the facade in `torrent-core`)

- `core_version() -> String`
- `object TorrentEngine`: constructor `new(config: CoreConfig) -> Result<Arc<TorrentEngine>, FfiError>`.
  - Lifecycle: `start()`, `shutdown()`, `self_check() -> SelfCheckReport`, `engine_version()`.
  - Network: `notify_network_state(NetworkState)`, `network_state()`, `is_paused_by_network_policy(wifi_only)`,
    `apply_network_policy() -> bool`, `get_network_diagnostics() -> NetworkDiagnostics`.
  - Torrents: `add_magnet(uri) -> String`, `add_torrent_bytes(bytes) -> String`,
    `add_torrent_from_fd(fd: i32) -> String`, `list_torrents()`, `get_torrent(id)`, `pause_torrent(id)`,
    `resume_torrent(id)`, `remove_torrent(id, delete_files)`, `pause_all()`, `resume_all()`,
    `set_torrent_download_limit(id, ...)`, `set_sequential_mode(id, enabled)`.
  - Controls (BAB 13.3): `inspect_magnet(uri)`, `inspect_torrent_bytes(bytes)`, `inspect_torrent_path(path)`
    return `TorrentPreviewRecord` and remove the torrent again, keeping its files. `add_torrent(AddTorrentRecord)`
    takes exactly one of `magnet`, `torrent_bytes`, `torrent_path`. `list_torrents_filtered(TorrentListFilterRecord)`,
    `get_torrent_detail(id) -> TorrentDetailRecord`, `recheck_torrent(id)`, `force_reannounce(id)`,
    `set_file_priority(id, file_index, FilePriority)`, `set_share_limits(id, ratio?, seed_time_secs?, no_seed)`,
    `set_torrent_speed_limits(id, max_dl_bps?, max_ul_bps?)`, `keep_streamed_file(id, target_dir?)`,
    `get_piece_map_for_file(id, file_index, max_buckets) -> FilePieceMapRecord`.
  - Platform: `on_app_foreground(is_foreground)`, `set_stream_cache_quota_bytes(bytes)`.
    `recheck_torrent` and `force_reannounce` both re-add the torrent with its files kept, because the
    engine has no separate verify or announce call.
  - Streams: `open_stream(id, file_index: u32) -> StreamRecord`, `close_stream(session_id)`.
  - Settings: `get_setting_json(key)`, `set_setting_json(key, value_json)`, `export_settings()`,
    `import_settings(json) -> u32`, `update_settings(patch) -> u32`.
  - Proxies: `add_proxy(ProxyInput) -> String`, `list_proxies()`, `remove_proxy(id)`,
    `set_active_proxy(id?)`, `probe_proxy(id, target_host, target_port)`.
  - Playback: `save_playback(PlaybackRecord)`, `continue_watching(limit)`, `clear_playback(media_key?)`.
  - RSS: `add_rss_feed(...)`, `list_rss_feeds()`, `set_rss_feed_enabled(id, enabled)`,
    `remove_rss_feed(id)`, `list_rss_items(feed_id, limit)`, `poll_rss_feed_now(id) -> u32`.
    A running session also polls due feeds every 60 seconds (see below).
  - Storage: `storage_status() -> StorageRecord`, `get_storage_breakdown() -> StorageBreakdownRecord` (adds the stream cache bytes in use), `evict_stream_cache_now() -> u64` (bytes freed).
  - Logs: `log_line(line)`, `recent_logs(limit)`, `clear_logs()`.
  - Events: `set_event_listener(Arc<dyn EventListener>)`.
- `callback interface EventListener { on_event(AppEvent) }`, with `AppEvent` mirroring `CoreEvent`.
- Records: `CoreConfig { data_dir: String, tls: TlsMode }`, `SelfCheckReport`, `NetworkDiagnostics`,
  `TorrentSummary { id, paused, finished, progress_bytes, total_bytes, live_peers }`, `StreamRecord`,
  `AddTorrentRecord`, `TorrentListFilterRecord`, `TorrentPreviewRecord`, `FileEntryRecord`,
  `TorrentDetailRecord`, `FileDetailRecord`, and the proxy, playback, RSS and storage records.
- Enums: `TlsMode`, `NetworkState`, `FilePriority` (`Skip`, `Normal`, `High`).
- `FfiError` is a flat error. Its message starts with the stable code, for example `1001 invalid configuration`.

### Boundary rules in force (BAB 14.3)

- Listener: the engine handle keeps the platform listener as a strong `Arc`, and the forwarding task holds only a
  `Weak`. `shutdown()` aborts the forwarding task and drops the `Arc`. After a shutdown the app calls
  `set_event_listener` again. Replacing the listener aborts the old task.
- Background tasks: `start()` starts a loop every 60 seconds that polls due RSS feeds and then enforces
  share limits (`enforce_share_limits`). `shutdown()` aborts it.
- File descriptors: `add_torrent_from_fd(fd)` takes a descriptor that the Kotlin caller has detached
  (`ParcelFileDescriptor.detachFd()`). The function owns it and closes it once. A negative descriptor is refused.
  Files over 10 MiB are refused. The unsafe read is the only `unsafe` in the crate (`fd_bridge.rs`).
- Every exported call runs inside `catch_unwind`. A panic becomes `Internal` (9001).

HTTP downloads are exported: `probe_http_url`, `enqueue_http_download`, `list_http_downloads`,
`pause_http_download`, `resume_http_download`, `cancel_http_download`. Pause and resume work only for
segmented downloads (a file of at least 2 MiB on a server that accepts ranges). Pause stops after the
chunk in flight, so watch the state for `paused`. Other downloads run in one request and cannot pause.
Resume checks the size and the strong ETag, and refuses a changed file. Custom headers are not
supported yet. Downloads still running at shutdown are saved as `error` with their progress and can
be resumed in the next session.

Tracker edits are exported: `list_trackers`, `add_tracker`, `remove_tracker`. An edit re-adds the
torrent with the full list, so its peers reconnect. Private torrents accept only the trackers of their
metainfo, and removal is refused for them. The list lives for the session.

External stream URLs are exported: `open_external_stream(id, file_index, ttl_secs)` and
`revoke_stream_token(session_id)`. `close_stream` also revokes them.

`clear_cache_category(CacheCategory)` is exported (`StreamCache` is the only category). `add_stream_only_torrent(bytes)` is exported. The events
list includes `TorrentsTick { torrents }`, sent every 200 ms while a listener is set.

Not yet exported: the peers, web seeds and speed history fields of `TorrentDetailRecord`.
`update_settings(patch)` is exported. `import_settings(json)` shares its check and write path.
`subscribe_events` is `set_event_listener`, a callback, because the FFI cannot hand out a broadcast
receiver. Share limits and file priority are per session. They are not stored in the ledger yet.

Deviation from `events-and-errors.md`: `get_redacted_logs` is `recent_logs` and returns `Vec<String>`,
not `Vec<LogEntry>`. Needs a contract change issue before a consumer depends on it.

