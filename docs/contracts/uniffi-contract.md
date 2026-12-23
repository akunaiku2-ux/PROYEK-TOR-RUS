# UniFFI contract (M0 draft)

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
- `object TorrentEngine`: constructor `new(config: CoreConfig) -> Result<Arc<TorrentEngine>, FfiError>`; methods
  `engine_version()`, `self_check() -> SelfCheckReport`, `notify_network_state(NetworkState)`,
  `network_state() -> Option<NetworkState>`, `is_paused_by_network_policy(wifi_only)`, `log_line(line)`,
  `recent_logs(limit: u32) -> Vec<String>`, `clear_logs()`, `get_network_diagnostics() -> NetworkDiagnostics`.
  Session: `start()`, `shutdown()`, `add_magnet(uri) -> String`, `add_torrent_bytes(bytes) -> String`,
  `list_torrents()`, `get_torrent(id)`, `pause_torrent(id)`, `resume_torrent(id)`,
  `remove_torrent(id, delete_files)`, `pause_all()`, `resume_all()`,
  `set_torrent_download_limit(id, max_dl_bps: u64?)`, `set_sequential_mode(id, enabled)`.
  A torrent `id` is its info hash (40 lowercase hex). Session calls before `start()` return code 1003.
- Records: `CoreConfig { data_dir: String, tls: TlsMode }`, `SelfCheckReport`, `NetworkDiagnostics`,
  `TorrentSummary { id, paused, finished, progress_bytes, total_bytes, live_peers }`.
- Enums: `TlsMode`, `NetworkState`.
- `FfiError` is a flat error. Its message starts with the stable code, for example `1001 invalid configuration`.

Not yet exported: streams, RSS, HTTP downloads, storage budget, proxies, playback history, settings and
config import/export, the event bus (`Weak` listener), and the raw file descriptor helper.

Deviation from `events-and-errors.md`: `get_redacted_logs` is `recent_logs` and returns `Vec<String>`,
not `Vec<LogEntry>`. Needs a contract change issue before a consumer depends on it.

