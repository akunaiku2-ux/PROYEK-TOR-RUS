# ADR-0102: Android Media3 & codec strategy

- **Status:** Accepted (M0)
- **Date:** 2026-12-22
- **Owner:** AGENT-UI

## Context
`PlayerScreen` uses `androidx.media3` `1.11` (`media3-ui-compose` + `media3-ui-compose-material3`)
to play from the local `torrent-stream` loopback server (ADR-0005). Some audio codecs (DTS, EAC3)
and exotic containers are not decodable by every device's MediaCodec.

## Options considered
1. **Media3 ExoPlayer built-in decoders** (`media3-exoplayer`, device `MediaCodec`). Covers
   H.264/HEVC/AAC/Opus on virtually all devices; AV1 when the device has an AV1 MediaCodec
   (or via `media3-decoder-av1` software fallback where licensed). First-class Compose
   `PlayerSurface`/`ContentFrame`/`ProgressSlider` integration.
2. **FFmpeg extension** (`media3-decoder-ffmpeg`) for broader codec coverage. Increases APK size
   and adds build complexity; only adopt if field reports show widespread device gaps.
3. **External Player fallback** (`ExternalPlayerLauncher`): when a format can't decode in-app
   (e.g. DTS/EAC3 passthrough missing), hand off to VLC/MPV/MX via the loopback TTL URL. Matches
   Windows ADR-0101 strategy for parity.

## Decision
Default to **Media3 ExoPlayer built-in decoders** (option 1). Keep `media3-decoder-av1` available
behind a flag. Use the **External Player fallback** (option 3) for formats the device can't decode,
exposed via the `Ext▶` button and automatic detection. Defer `media3-decoder-ffmpeg` (option 2) to
a later milestone unless CI/device data justifies it.

## Trade-offs & consequences
- In-app playback covers the overwhelming majority of users with no extra binary weight.
- DTS/EAC3 edge cases gracefully fall back to the user's player (parity with Windows).
- `PieceMapSeekBar` overlays the `media3-ui-compose` `PlayerSurface` so users see verified pieces.

## Verification (CI / Build / Audit)
- `ci-android-arm64.yml` pins `media3 = "1.11.0"` explicitly (no BOM override) to avoid API drift.
- Grep audit confirms zero `androidx.compose.material.*` imports outside `material3`/`icons`
  (UI-HC-05) and no global `usesCleartextTraffic="true"` (UI-HC-07).
- 16 KB ELF gate + `arm64-v8a`-only APK gate enforced in CI.
- Real AV1/DTS/EAC3 playback verified on physical devices (out of CI scope).
