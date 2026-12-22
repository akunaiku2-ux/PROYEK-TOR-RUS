# ADR-0101: Windows video player strategy

- **Status:** Accepted (M0)
- **Date:** 2026-12-22
- **Owner:** AGENT-UI

## Context
For `PlayerScreen`/`player_view`, we must play potentially exotic formats (HEVC, AV1, 10-bit,
MKV partial, EAC3, DTS, ASS/SSA styled subtitles) streamed from the local `torrent-stream`
loopback server (ADR-0005). Two strategies exist.

## Options considered
1. **Option A — Zero-bloat External Player launcher (DEFAULT for v1.0.0).** Auto-detect
   `mpv.exe` (`PATH`, `%LOCALAPPDATA%\Programs\mpv`, `C:\mpv`, Scoop/Winget) and `vlc.exe`
   (`Program Files\VideoLAN\VLC`). On Play/Stream-Now call
   `open_stream(..., external = true, ttl_secs = Some(21600))` and launch
   `mpv.exe --sub-file=… <loopback url>` / `vlc.exe --input-slave=… <url>`. Subtitle files are
   passed automatically. No bundled codec DLLs, no LGPL exposure, tiny portable zip.
2. **Option B — Embedded `libmpv2` `5.0.x`.** Full in-app playback, but requires bundling
   `libmpv-2.dll` (+ LGPL/GPL notice + SHA-256 verification) and a deterministic link step in CI.
   `mpv-rs` is deprecated; only `libmpv2` is acceptable if chosen.

## Decision
Adopt **Option A (external player launcher)** for `v1.0.0`. It keeps the portable zip small and
avoids LGPL codec-binary liability; HEVC/AV1/10-bit/DTS/EAC3 just work via the user's own player.

## Trade-offs & consequences
- We don't render video inside the Rust window in v1.0.0 (no `player_view` canvas); the app shows
  stream metadata + controls that hand off to the external player (ADR-0102 parity: Android does
  the same via Ext▶).
- Users without mpv/VLC get a clear "install a player" guidance in Settings/Player view.
- Revisit Option B only if CI proves a deterministic, notice-complete embedded build; would be a
  new ADR superseding 0101 (and adds `libmpv2` optional dep + DLL + `NOTICE` entries).

## Verification (CI / Build / Audit)
- `windows/src/platform/player.rs` implements detection + launcher with pure (testable) path logic.
- CI asserts the portable zip contains **no** `libmpv-2.dll` at v1.0.0 (Option A).
- End-to-end playback itself is verified on a physical Windows PC (out of CI scope).
