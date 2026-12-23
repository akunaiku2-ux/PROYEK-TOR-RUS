# AGENTS-UI.md — AGENT-UI working agreement

Identity: `AGENT-UI`. Commit tag `[UI]`, PR title prefix `[AGENT-UI]`, label `agent:ui`.
Arena session branches are named `arena/<session>-proyek-tor-rus` (session-specific). The
full specification is `docs/prompts/PROMPT-AGENT-UI.md` (verbatim, never edited by CORE).

## Owned paths (exclusive write)
- `docs/prompts/PROMPT-AGENT-UI.md` (verbatim master prompt)
- `AGENTS-UI.md`, `NOTICE-UI.md`
- `app-android/**` (entire Android Kotlin Compose app, `arm64-v8a` only)
- `windows/**` (entire Windows 100% Pure-Rust portable app, standalone Cargo workspace)
- `docs/ui-inventory.md`, `docs/design-system.md`
- `docs/adr/0100-*.md` … `docs/adr/0199-*.md` (UI decision records)
- `.github/workflows/ci-android-arm64.yml`, `.github/workflows/ci-android-debug.yml`,
  `.github/workflows/ci-windows.yml`, `.github/workflows/ci-windows-debug.yml`,
  `.github/workflows/ci-windows-polish.yml`, `.github/workflows/release.yml`,
  `.github/scripts/fetch_android_platform.py`

## Never touch (AGENT-CORE territory)
- `rust/**` (engine, `torrent-core`, `torrent-ffi`, `Cargo.lock` of the `rust/` workspace)
- `docs/contracts/**`, `docs/adr/0001-*.md` … `docs/adr/0099-*.md`
- `AGENTS.md`, `AGENTS-CORE.md`, `NOTICE-CORE.md`, `docs/core-audit.md`, `docs/security.md`
- `.github/workflows/ci-rust.yml`, `.github/workflows/ci-ffi-check.yml`
- `.gitignore`

If I need a new engine API, field, or a bug fixed in `rust/`, I open an Issue labelled
`handoff:ui-to-core` + (if breaking) `contract-change`. I never edit `rust/` myself.

## Rules
1. **Zero local/sandbox compilation** (UI-HC-01): no `./gradlew`, `cargo`, `cargo ndk`,
   `uniffi-bindgen`, `rustc`, `kotlinc`, `adb`. Every build/test runs in GitHub Actions.
2. Exact Rust toolchain mirror: `windows/rust-toolchain.toml` pins the same channel as
   `rust/rust-toolchain.toml` (`1.100.1` per ADR-0004 / Status Board).
3. **Windows 100% Pure Rust** (UI-HC-03): no `.kt`/`.java`/`.jar`/`.js`/`.ts`/`.html`, no
   Electron/Tauri/WebView2 (`wry`/`tao`/`WebView2Loader.dll`) inside `windows/`.
4. **Android `arm64-v8a` ONLY** (UI-HC-04): ABI filter `arm64-v8a`; verify ELF 16 KB and APK
   contains only `lib/arm64-v8a/`.
5. **Material 3 Expressive `1.5.0`** (UI-HC-05): zero `androidx.compose.material.*` outside
   `material3` and `material-icons-extended`.
6. **Clean-room / GPL-3.0 firewall** (UI-HC-06): ideas only from reference repos; 100% rewrite.
7. **No global cleartext HTTP** (UI-HC-07): `network_security_config.xml` allows cleartext only
   to `127.0.0.1`/`localhost`.
8. **No ads / telemetry / pre-loaded piracy** (UI-HC-08).
9. **No mock in the final `v1.0.0` release** (UI-HC-09): `PreviewTorrentGateway` lives ONLY in the
   debug source set (debug twin under `src/debug/`, behind a system-property flag; main/release
   wire `UniFFITorrentGateway` exclusively) and is fully removed from the production path at M4.
10. **No AI slop** (UI-HC-10): no neon gradients, no heavy blur, no emoji-as-icons, no raw jargon.
11. **Permissive GUI license for Windows** (UI-HC-11): `iced` (MIT) / `gpui` (Apache-2.0) / `egui`.
12. **100% i18n parity EN↔ID** (UI-HC-12): `strings.xml` parity + `windows/src/state/i18n.rs`.
13. **Android rustls init hook** (UI-HC-13): call the CORE TLS-init hook in `TorrentApp.onCreate()`.
14. **Zero `todo!()`/`TODO()` crashes in release** (UI-HC-14).
15. **No AI commit noise** (UI-HC-15): no `Co-Authored-By:` AI trailer; never commit keystores/APKs.

## Commit / PR discipline
- Message: `<type>(<scope>): [UI] <imperative <= 72 chars>`.
  Types: `feat fix perf refactor test docs ci chore style a11y`.
  Scopes: `prompt design android android-player android-service windows windows-player i18n ci-android ci-windows release`.
- PR title `[AGENT-UI] <summary>` with label `agent:ui`.
- Before merge: `git diff --name-only origin/main...HEAD` must not touch any CORE-owned path above.

## Skills & references distilled (M0 research)
- `anthropics/skills` (frontend-design): expressive typography, adult characterful palettes,
  generous composition, anti-slop.
- `dinoy-raj/material-3-expressive-skill`: `MaterialExpressiveTheme`, `MotionScheme.expressive()`,
  tonal roles, AMOLED dark, variable font scale.
- `obra/superpowers`: systematic debugging, plan, verify-before-completion.
- `addyosmani/agent-skills`: accessibility, UI performance, quality gates.
- `zed-industries/gpui`: evaluated for Windows (ADR-0100) — not chosen as default.
- Reference repos audited for UX rhythm ONLY (`RookieEnough/Orion-Store`, `baigcoder/rivulet`,
  `ventic/ventic`, `djsusmith/hyperstream-android`, `Kaos599/Maglev`) — all GPL-3.0, code never copied.
