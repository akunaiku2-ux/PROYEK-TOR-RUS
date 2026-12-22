# Design System — Alirin (Material 3 Expressive 1.5.0 + Windows Pure Rust parity)

Owner: AGENT-UI. Anti-"AI Slop" discipline (UI-HC-10): no neon purple/blue/pink gradients, no
heavy glassmorphism on scrolling lists, no heavy drop shadows (tonal elevation instead), no emoji
as icons, no raw jargon on primary screens.

## 1. Color tokens
4 configurations, all passing WCAG AA `>= 4.5:1` (UI-HC-13 contrast).

### Light / Dark / Pure AMOLED
| Token | Light | Dark | AMOLED |
| ----- | ----- | ---- | ------ |
| `background` / `surface` | `#F6F8F9` | `#0E1214` | `#000000` |
| `surfaceContainerLowest` | `#FFFFFF` | `#090C0E` | `#000000` |
| `surfaceContainerLow` | `#EEF2F4` | `#14191C` | `#0A0D0F` |
| `surfaceContainer` | `#E7ECEF` | `#191F23` | `#111518` |
| `surfaceContainerHigh` | `#DFE6EA` | `#22292E` | `#181D21` |
| `surfaceContainerHighest` | `#D7E0E5` | `#2C353B` | `#22282D` |
| `primary` | `#006572` | `#6CD2E2` | `#6CD2E2` |
| `onPrimary` | `#FFFFFF` | `#00363E` | `#00363E` |
| `primaryContainer` | `#B2ECF7` | `#004E58` | `#00434C` |
| `onPrimaryContainer` | `#001F24` | `#B2ECF7` | `#B2ECF7` |
| `secondary` | `#4A6267` | `#B1CBD0` | `#B1CBD0` |
| `onSurface` | `#171C1E` | `#E1E6E9` | `#E8EDF0` |
| `onSurfaceVariant` | `#424C51` | `#B3C0C6` | `#A9B6BC` |
| `outlineVariant` | `#C3CDD2` | `#39444A` | `#2B3338` |

### Semantic (Light / Dark+AMOLED)
| Semantic | Light | Dark / AMOLED |
| -------- | ----- | ------------- |
| Complete / Seeding | `#1B6E3A` | `#74DB94` |
| Downloading / Active | `#006572` | `#6CD2E2` |
| Streaming Live | `#0A5FA8` | `#80BEFF` |
| Warning / No Peers | `#945800` | `#FFC166` |
| Error | `#BA1A1A` | `#FFB4AB` |

### Piece-map 2-bit palette (consistent Android ↔ Windows)
| 2-bit | Status | Light | Dark / AMOLED |
| ----- | ------ | ----- | ------------- |
| `0b00` (0) | Missing / Skip | `#D9E1E5` | `#1F272C` |
| `0b01` (1) | Priority / Seek Window | `#F59E0B` | `#FBBF24` |
| `0b10` (2) | Downloading (Partial) | `#0284C7` | `#38BDF8` |
| `0b11` (3) | Complete (Verified) | `#006572` | `#4AD2C0` |

## 2. Typography
- Android: Material 3 Expressive type scale; `fontFeatureSettings = "tnum"` on all numeric readouts
  (speed, percent, size, peers, ratio, ETA, player time).
- Windows: bundled OFL `Inter`/`Plus Jakarta Sans` UI; `JetBrains Mono` for hash/log; same `tnum`.

## 3. Shape (M3 Expressive corner radii)
- Chip / small badge: `8dp` (`full` for pill filters)
- Nested surface / thumbnail: `12dp`
- Standard card / list container: `20dp` (active/selected morph → `12dp`/`28dp`)
- Bottom sheet / dialog: `28dp`
- Grouped expressive segmented list: top `20/20/6/6`, middle `6`, bottom `6/6/20/20`

## 4. Spacing (4dp grid)
`4, 8, 12, 16, 20, 24, 32`. Android screen horizontal padding `16dp`; list card gap `10–12dp`.

## 5. Motion (Android)
- Root wrapped in `MaterialExpressiveTheme(motionScheme = MotionScheme.expressive(), …)`.
- Wavy progress indicator while `Downloading`/`Streaming`; calm linear when `Paused`/`Complete`.
- Honor OS `Animator Duration Scale = 0` (disable morph/wave on Reduce Motion).
- Windows: spring/tween transitions; idle redraw only on event/progress tick (no busy loop).

## 6. Elevation
Tonal elevation (color-based) replaces black drop shadows. Surfaces differentiate by
`surfaceContainer*` roles, not shadow blur.

## 7. Accessibility
- Min `48dp × 48dp` touch targets (Android); semantic `contentDescription` on icon buttons;
  `stateDescription` on progress/piece-map.
- Windows: keyboard shortcuts (UI spec §8.5) mapped as pure functions; focus rings; high-contrast
  AMOLED mode.
- All strings externalized (EN + ID), 100% key parity (`UI-HC-12`).
