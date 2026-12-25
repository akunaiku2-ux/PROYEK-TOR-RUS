# BAB 13 — Security & Clean-room Self-Audit Checklist (AGENT-UI)

Sumber: `docs/prompts/PROMPT-AGENT-UI.md` §13 — "Sebelum membuat tag **`v1.0.0`**, centang seluruh
poin berikut". Status per 2026-12-25; seluruh bukti berasal dari CI GitHub Actions (UI-HC-01).

| # | Item (verbatim §13) | Status | Bukti |
|---|---|---|---|
| 1 | **Zero GPL-3.0 code copy** dari `Orion-Store`, `HyperStream`, maupun `Maglev` | ✅ | Audit M0/M6 (ritme UX saja); `NOTICE-UI.md`; nol kode disalin |
| 2 | **Zero Material 2 imports** (`androidx.compose.material.*` di luar `material3` & `icons`) | ✅ | Aturan UI-HC-05 (AGENTS-UI.md); audit M6 di seluruh source set `main`/`release`/`debug` |
| 3 | **Zero `usesCleartextTraffic="true"`** global; `network_security_config.xml` hanya `127.0.0.1` & `localhost` | ✅ | `app-android/app/src/main/res/xml/network_security_config.xml` (UI-HC-07), sejak M1 |
| 4 | **`android:allowBackup="false"`** & `data_extraction_rules.xml` mengecualikan DB/sesi/cache sensitif | ✅ | `AndroidManifest.xml` + `data_extraction_rules.xml` (M1) |
| 5 | **`useLegacyPackaging = false`** & bukti ELF 16 KB + hanya `lib/arm64-v8a/` | ✅ | Ditegakkan CI langkah "Assert APK contains ONLY arm64-v8a ABI" (`unzip -l` + `lib/arm64-v8a/libtorrent_ffi.so` + cek ABI terlarang) + `llvm-readelf`/skrip 16 KB — run `51287823037`, `51290430372` |
| 6 | **Zero `.kt`/`.java`/`.jar`/`.js`/`.html`/WebView2** di `windows/` & paket zip Windows | ✅ | Ditegakkan gate CI windows (grep terlarang pada `windows/` + isi zip) — run `51267231504` |
| 7 | **Zero `PreviewTorrentGateway`/mock data aktif** di release build Android maupun Windows | ✅ | Mock hanya di `src/debug/` Android (debug twin + flag system-property); `main`/`release` = `UniFFITorrentGateway` saja. Windows: **tidak ada mock sama sekali** — `windows/src/state/bridge.rs` memakai facade `torrent-core` asli (`TorrentEngine::new(CoreConfig { tls: TlsMode::WebpkiRoots, .. })`, "never a mock", 2 unit test), `sample()` hanya `#[cfg(test)]`, tanpa feature `preview-ui` (terverifikasi 2026-12-25). M4 penuh menutup exit gate "zero mock di jalur produksi" |
| 8 | **Zero hardcoded ads/trackers/piracy search endpoints/secrets** | ✅ | UI-HC-08; audit M0/M6; tidak ada endpoint iklan/telemetri/bajak dalam kode |
| 9 | **ProGuard R8 keep rules** UniFFI/JNA aktif & release APK teruji terkompilasi penuh (keystore tersedia) | ✅ | **TERBUKTI**: run `51287823037` membangun `app-release.apk` signed-release (R8/minify aktif — 3.869.759 B vs debug 26,8 MB) + keep rules JNA/UniFFI di `proguard-rules.pro` |
| 10 | **100% i18n parity** (`EN` == `ID`) di Android & Windows | ✅ | 252 key identik; `strings.xml` + `windows/src/state/i18n.rs`; dijaga unit test kedua platform |
| 11 | **`README-PORTABLE.txt`** jujur menjelaskan `portable.mode`, external player (`mpv`/`vlc`), shortcut keyboard | ✅ | `windows/README-PORTABLE.txt` (M3), diverifikasi `--self-check` CI |

## Catatan

- Poin 7 dan exit gate M4 ("Zero mock aktif di jalur produksi") ditutup penuh pada fase Live
  Integration saat tag `core-ready-v1.0.0` terbit — twin debug tidak pernah masuk source set
  `main`/`release`, sehingga build release sudah bebas mock hari ini.
- Checklist ini prasyarat tag `v1.0.0` (§13). Ke-11 poin di atas **tercentang semua** dengan bukti
  CI; diverifikasi ulang saat M7.
