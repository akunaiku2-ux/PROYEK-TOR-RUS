# NOTICE-UI.md — Alirin Android & Windows UI attributions

Alirin UI code (the `app-android/` and `windows/` trees) is licensed **Apache-2.0**, a
clean-room independent implementation. We studied the *visual rhythm and UX patterns* of public
reference apps (Orion-Store, Rivulet, Ventic, HyperStream-Android, Maglev) but wrote 100% of
the code ourselves. **No source, layout XML, Compose snippet, drawable, or asset from those
GPL-3.0 projects is copied** (UI-HC-06).

## Fonts (all OFL / permissive)
- **Android**: system Roboto Flex / platform variable sans (no bundled font required).
- **Windows**: `Inter` (OFL-1.1) and `Plus Jakarta Sans` (OFL-1.1) for UI; `JetBrains Mono`
  (OFL-1.1) for monospaced hash/log rendering. Font files (if bundled) ship under
  `windows/assets/fonts/` with their OFL license texts. No font is modified.

## Icons
- Android: original vector drawables in `app-android/app/src/main/res/drawable/` and
  `Material Symbols Rounded` paths exported as monoline vector XML. No emoji are used as UI icons
  (UI-HC-10).
- Windows: original SVG/embedded `app.ico` (multi-resolution) authored for Alirin.

## GUI framework (Windows)
- **`iced` `0.14.x` — MIT** (see `docs/adr/0100-windows-rust-gui-choice.md`). All Rust GUI code
  is our own; we rely only on the framework's public API.

## Rust crates (UI tree)
The `windows/` workspace depends on a permissively licensed crate set; see `windows/Cargo.lock`
and the upstream `NOTICE-CORE.md` for the engine (`torrent-core` → `librqbit`, Apache-2.0).
No GPL-3.0 crate is used.

## External players (Windows, optional)
When the user selects the external-player path (ADR-0101, default for `v1.0.0`), Alirin launches
the user's own installed **mpv** or **VLC** (or the OS default). Alirin bundles no player binary
and no codec DLL. Licensing of those third-party players is the user's responsibility.

## Upstream projects studied (ideas only, not code)
Orion-Store, Rivulet, Ventic, HyperStream-Android, Maglev — all GPL-3.0. Referenced solely for
UX inspiration under the clean-room firewall.
