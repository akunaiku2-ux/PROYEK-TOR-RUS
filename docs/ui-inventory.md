# UI Inventory — Alirin Android (11 groups) & Windows parity

Owner: AGENT-UI. Companion to `docs/design-system.md`. Every screen below is implemented in
`app-android/` (Compose M3 Expressive, `arm64-v8a`) and has a Windows parity surface in
`windows/` (100% Pure Rust). String keys are 100% parity EN↔ID (`UI-HC-12`).

## 8 mandatory UX states (apply to every list/detail surface)
1. `Loading` — skeleton shimmer, no spinner abuse.
2. `Empty` — friendly zero-state with a single primary action (Paste Magnet / Open `.torrent`).
3. `Populated` — settled content.
4. `Downloading` — WavyProgressIndicator active, `tnum` speed/ETA.
5. `Streaming` — live "Stream-Only" badge + cache budget.
6. `Seeding` — emerald complete indicator + ratio.
7. `Paused/Error` — `Retry`/`Recheck` affordances, friendly localized error.
8. `NoPeers/Offline` — Wi-Fi-only banner / 0-peer friendly notice, no panic.

## Android screen groups (11)
| # | Group | Route | Key components | 8-state coverage |
| - | ----- | ----- | -------------- | ---------------- |
| 1 | `OnboardingScreen` | `onboarding` | 3-step pager: value → default mode/cache → permissions | Empty/Populated |
| 2 | `HomeScreen` | `home` | Search, filter chips, `TorrentCard`, status strip, clipboard magnet pill | All 8 |
| 3 | `AddSheet` | `add` | Magnet / `.torrent` / HTTP tabs, file-priority tree, disk budget, Stream-Only toggle | Loading/Empty |
| 4 | `PlayerScreen` | `player/{id}` | Media3 `PlayerSurface` + `PieceMapSeekBar`, gestures, PiP, Ext▶, subtitles | Streaming/Downloading |
| 5 | `TorrentDetailScreen` | `detail/{id}` | 4 tabs: Overview/Pieces+Sparkline, Files, Peers, Trackers | All 8 |
| 6 | `LibraryScreen` | `library` | Continue-Watching row + completed media grid, filters | Populated/Empty |
| 7 | `RssScreen` | `rss` | feed list, add/edit sheet, regex rules, item preview | Empty/Populated |
| 8 | `StorageCleanerScreen` | `storage` | proportional segment bar, LRU cache slider, per-category Clear | Populated |
| 9 | `NetworkDiagScreen` | `network` | dynamic speed caps, proxy manager + probe, protocol toggles, redacted logs | Populated |
| 10 | `PermissionsScreen` | `permissions` | status cards + OEM battery guides | Populated/Empty |
| 11 | `SettingsScreen` | `settings` | behavior/appearance/privacy/about | Populated |

## Windows parity surfaces (10)
| # | Surface | Notes |
| - | ------- | ----- |
| 1 | Onboarding (first-run) | default mode, cache quota, folder |
| 2 | Torrents (Active) | table/cards, filter chips, sort, toolbar |
| 3 | Add Dialog | magnet/.torrent/HTTP + file priority tree + Stream-Only |
| 4 | Detail Panel | split right panel: Piece Map, Files, Peers, Trackers, 60s graph |
| 5 | Player View | only when embedded libmpv2 chosen (ADR-0101); default uses external player |
| 6 | Library & Continue Watching | |
| 7 | RSS Auto-Download | feed list + regex editor + item preview |
| 8 | Storage & Cache Cleaner | LRU slider + per-category clear |
| 9 | Network/Proxy/Diagnostics/Redacted Logs | |
| 10 | Settings + `PORTABLE MODE` badge + Light/Dark/AMOLED + EN/ID | |

## Component ledger (`app-android/app/src/main/kotlin/.../ui/components/`)
- `TorrentCard.kt`, `PieceMapCanvas.kt`, `SpeedSparkline.kt`, `SegmentedSettings.kt`,
  `StateViews.kt`, `DiskBudgetBar.kt`.

## Windows component ledger (`windows/src/ui/`)
- `shell.rs`, `onboarding.rs`, `torrents.rs`, `add_dialog.rs`, `detail_panel.rs`, `player_view.rs`,
  `library.rs`, `rss.rs`, `cleaner.rs`, `network.rs`, `settings.rs`.
