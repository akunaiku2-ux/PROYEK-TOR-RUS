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

M0 scaffold exports only `core_version() -> String` (no UniFFI type yet); the full surface is M3.
