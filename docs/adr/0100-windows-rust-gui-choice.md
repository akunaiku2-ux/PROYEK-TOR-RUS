# ADR-0100: Windows GUI framework choice

- **Status:** Accepted (M0)
- **Date:** 2026-12-22
- **Owner:** AGENT-UI

## Context
`windows/` must be 100% Pure Rust (UI-HC-03/11): no Electron, Tauri, WebView2 (`wry`/`tao`/
`WebView2Loader.dll`), no JVM. We must pick a stable, permissively licensed immediate/retained-mode
GUI crate that (a) builds deterministically on `windows-latest` MSVC, (b) lets us keep idle CPU at
~0 (redraw only on events/progress ticks), and (c) supports system tray, single-instance mutex,
drag-and-drop and native dialogs.

## Options considered
1. **`iced` `0.14.x` (MIT).** Elm-architecture, `tokio` integration, `canvas`/`svg`/`image` features,
   software + wgpu renderers, active maintenance. Risk: wgpu build weight; mitigated by parsing CLI
   args before any window/GPU init so headless `--version`/`--self-check` exit 0 on CI.
2. **`gpui` `0.3.x` (Apache-2.0).** Excellent on Zed; but its Windows packaging story and CI
   determinism for a standalone portable binary are less battle-tested for our use, and it pulls a
   larger native surface.
3. **`egui`/`eframe` (MIT/Apache-2.0).** Immediate mode, tiny, great for tools; weaker for the
   rich expressive motion/state we want and more manual layout work.

## Decision
Use **`iced 0.14.x` (MIT)** as the default Windows GUI. It satisfies UI-HC-03/11, gives a clean
unidirectional `AppState`/`Message` reducer (easy pure unit tests), and integrates with the
`tokio` runtime that bridges to `torrent-core`'s event stream.

## Trade-offs & consequences
- Larger release binary than egui, but still a single self-contained `.exe` (no external runtime).
- wgpu compile weight is accepted; we keep the headless smoke path free of GPU init.
- `gpui`/`egui` remain viable future options; switching requires a new ADR (0100 superseded).

## Verification (CI / Build / Audit)
- `ci-windows.yml` builds `windows/` with `cargo build --release --target x86_64-pc-windows-msvc`.
- `cargo test --manifest-path windows/Cargo.toml` runs reducer/i18n/portable/format unit tests.
- `--version` and `--self-check` exit 0 on headless `windows-latest` (no GPU init before arg parse).
- `assert` step in CI confirms zero `.kt`/`.java`/`.js`/WebView2 artifacts in `windows/`.
