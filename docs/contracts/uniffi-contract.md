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
  - Streams: `open_stream(id, file_index: u32) -> StreamRecord`, `close_stream(session_id)`.
  - Settings: `get_setting_json(key)`, `set_setting_json(key, value_json)`, `export_settings()`,
    `import_settings(json) -> u32`.
  - Proxies: `add_proxy(ProxyInput) -> String`, `list_proxies()`, `remove_proxy(id)`,
    `set_active_proxy(id?)`, `probe_proxy(id, target_host, target_port)`.
  - Playback: `save_playback(PlaybackRecord)`, `continue_watching(limit)`, `clear_playback(media_key?)`.
  - RSS: `add_rss_feed(...)`, `list_rss_feeds()`, `set_rss_feed_enabled(id, enabled)`,
    `remove_rss_feed(id)`, `list_rss_items(feed_id, limit)`, `poll_rss_feed_now(id) -> u32`.
    A running session also polls due feeds every 60 seconds (see below).
  - Storage: `storage_status() -> StorageRecord`.
  - Logs: `log_line(line)`, `recent_logs(limit)`, `clear_logs()`.
  - Events: `set_event_listener(Arc<dyn EventListener>)`.
- `callback interface EventListener { on_event(AppEvent) }`, with `AppEvent` mirroring `CoreEvent`.
- Records: `CoreConfig { data_dir: String, tls: TlsMode }`, `SelfCheckReport`, `NetworkDiagnostics`,
  `TorrentSummary { id, paused, finished, progress_bytes, total_bytes, live_peers }`, `StreamRecord`, and the
  proxy, playback, RSS and storage records.
- Enums: `TlsMode`, `NetworkState`.
- `FfiError` is a flat error. Its message starts with the stable code, for example `1001 invalid configuration`.

### Boundary rules in force (BAB 14.3)

- Listener: the engine handle keeps the platform listener as a strong `Arc`, and the forwarding task holds only a
  `Weak`. `shutdown()` aborts the forwarding task and drops the `Arc`. After a shutdown the app calls
  `set_event_listener` again. Replacing the listener aborts the old task.
- Background tasks: `start()` starts an RSS poll loop (every 60 seconds, each feed on its own interval).
  `shutdown()` aborts it.
- File descriptors: `add_torrent_from_fd(fd)` takes a descriptor that the Kotlin caller has detached
  (`ParcelFileDescriptor.detachFd()`). The function owns it and closes it once. A negative descriptor is refused.
  Files over 10 MiB are refused. The unsafe read is the only `unsafe` in the crate (`fd_bridge.rs`).
- Every exported call runs inside `catch_unwind`. A panic becomes `Internal` (9001).

Not yet exported (M4 or later): HTTP downloads, cache cleaner, file priority, share limits, tracker edits,
and piece maps for a player's seek bar.

Deviation from `events-and-errors.md`: `get_redacted_logs` is `recent_logs` and returns `Vec<String>`,
not `Vec<LogEntry>`. Needs a contract change issue before a consumer depends on it.

