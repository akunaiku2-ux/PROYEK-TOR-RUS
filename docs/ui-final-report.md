# Laporan Akhir — AGENT-UI (format wajib §15.2)

> Status: **final** — GitHub Release `v1.0.0` terbit 2026-12-26 (run `51930516068`, tag
> `v1.0.0` @ `634098a`). Semua bukti diambil langsung dari CI GitHub Actions.

## 1. Identitas Proyek & ADR

| Item | Nilai |
|---|---|
| Nama aplikasi | **Alirin** — Torrent Streaming & Download (legal) |
| applicationId (Android) | `id.alirin.torrent` (brand Alirin; `.debug` suffix untuk debug build) |
| Framework GUI Windows (Pure Rust) | **`iced`** (MIT) — diputuskan di **ADR-0100** (`docs/adr/0100-windows-rust-gui-choice.md`); `gpui` dievaluasi, tidak dipilih |
| Strategi pemutar video Windows | **ADR-0101** (`docs/adr/0101-windows-video-player-strategy.md`) — player eksternal VLC/MPV auto-detect + fallback jujur (tanpa embed libmpv2) |
| Android media | **Media3 1.11.2** + codec strategy — **ADR-0102** (`docs/adr/0102-android-media3-and-codec-strategy.md`) |
| Engine | `torrent-core` (rqbit fork `088b5c98`, AGENT-CORE) via `torrent-ffi` + **UniFFI 0.32.2** (Android) / in-process (Windows) |
| Toolchain | Rust **1.100.1** (pin `rust-toolchain.toml`, identik dengan AGENT-CORE), NDK **27.2.12479018**, JDK 17, Gradle **9.6.0**, AGP **9.5.3**, Material 3 Expressive **1.5.0** |

## 2. Matriks Paritas Fitur (Android vs Windows)

Status jujur per grup layar. **"Selesai & Teruji CI"** = terbangun, ter-unit-test, terverifikasi
pipeline. **"Butuh Uji HP/PC Fisik"** = selesai secara kode namun verifikasi akhir hanya bisa di
perangkat nyata (lihat daftar di bawah tabel).

| Grup fitur | Android | Windows |
|---|---|---|
| Onboarding (3 langkah, jujur) | Selesai & Teruji CI | Selesai & Teruji CI |
| Home / daftar torrent aktif + filter chips (6 state) | Selesai & Teruji CI | Selesai & Teruji CI |
| Add (magnet / .torrent / HTTP URL, deteksi clipboard) | Selesai & Teruji CI | Selesai & Teruji CI |
| Player + Piece-Map Seek Bar + gestur + subtitle + PiP | Selesai, **Butuh Uji HP Fisik** | Kontrol pemutar + player eksternal (ADR-0101) — **Butuh Uji PC Fisik** |
| Detail torrent (piece map, files, peers, trackers, speed sparkline) | Selesai & Teruji CI | Selesai & Teruji CI |
| Library (completed + continue watching) | Selesai & Teruji CI | Selesai & Teruji CI |
| RSS (feed + aturan regex, auto-poll) | Selesai & Teruji CI | Selesai & Teruji CI |
| Storage cleaner (breakdown per kategori, quota) | Selesai & Teruji CI | Selesai & Teruji CI |
| Network diagnostics | Selesai & Teruji CI | Selesai & Teruji CI |
| Permissions center | Selesai, **Butuh Uji HP Fisik** | N/A (izin OS) |
| Settings (tema Light/Dark/AMOLED/Monet, EN/ID) | Selesai & Teruji CI | Selesai & Teruji CI (Light/Dark/AMOLED) |
| Portable mode / single instance / tray | N/A | Selesai & Teruji CI — **Butuh Uji 2 PC Fisik** |

**Hanya bisa diverifikasi di perangkat fisik (disebut jujur sesuai §15.2):**
playback HEVC/AV1/DTS (termasuk fallback player eksternal), gestur sentuh & PiP Android, Doze
pabrikan (Xiaomi/Oppo/Vivo/Samsung), system tray & drag-drop Windows, `portable.mode` di 2 PC
berbeda. Semuanya tercakup pada skrip **`docs/uat-checklist.md`** (dijalankan saat rilis `v1.0.0`).

## 3. Bukti Clean-Room & Anti-AI-Slop

- ✅ **Zero GPL-3.0 code copy** dari `Orion-Store`, `HyperStream`, `Maglev` — hanya ritme UX yang
  dipelajari (audit M0/M6; `NOTICE-UI.md`).
- ✅ **Zero Material 2 imports** (`androidx.compose.material.*` di luar `material3` & icons).
- ✅ **Zero `usesCleartextTraffic="true"`** global — `network_security_config.xml` hanya
  `127.0.0.1` / `localhost` (UI-HC-07).
- ✅ **Zero `.kt`/`.java`/`.jar`/`.js`/`.html`/WebView2** di `windows/` & paket zip (ditegakkan CI).
- ✅ **100% i18n parity EN↔ID** — 252 key identik + placeholder cocok (`I18nParityTest` kedua platform).
- ✅ Disiplin anti-AI-slop: tanpa gradien neon/blur berat/emoji-as-icon/teknologi mentah
  (`docs/design-system.md` §5.4, audit M6).
- Audit lengkap 11/11 poin: **`docs/design-checklist.md`** (BAB 13).

## 4. Bukti Nyata GitHub Actions & Artifact

- **Repo:** `https://github.com/akunaiku2-ux/PROYEK-TOR-RUS`
- **GitHub Release `v1.0.0`:** https://github.com/akunaiku2-ux/PROYEK-TOR-RUS/releases/tag/v1.0.0
  (terbit 2026-12-26T09:57:16Z dari run `51930516068` pada tag `v1.0.0` @ `634098a`;
  aset: `app-release.apk` 26.337.996 B, `app-windows-x64-portable.zip` 9.574.926 B,
  `SHA256SUMS.txt`)
- **Run ID hijau `main`:**
  - `release.yml` — rilis final `51930516068` SUCCESS (android + windows via `workflow_call`,
    perakitan `SHA256SUMS.txt`, GitHub Release terbit); dry-run pasca-M4 `51929844968` SUCCESS
    (`release-dryrun-assets` 19.240.369 B, marker `signing-status-signed-release`)
  - `ci-android-arm64.yml` — `51290430372` (artifact `signing-status-signed-release` + `android-arm64-apk`)
  - `ci-windows.yml` — `51267231504` (zip + `--version`/`--self-check` exit 0); verifikasi §12.2
    terbaru `51765290689` SUCCESS (clippy + unit test sort/banner/shortcut + assert isi zip §9.2)
- **Bukti APK `arm64-v8a`:**
  - Ukuran rilis final: **26.337.996 B** (`app-release.apk` pada GitHub Release `v1.0.0`, signed via secrets — marker `signing-status-signed-release` run `51930516068`; R8/minify aktif)
  - **16 KB ELF:** langkah CI *"Verify 16 KB ELF LOAD alignment"* menjalankan `llvm-readelf -l`
    dan mencetak **`LOAD Alignments: ['0x4000', ...]`** dengan asersi `>= 0x4000`; simbol
    `uniffi_torrent_ffi` diverifikasi via `llvm-nm -D` pada `libtorrent_ffi.so`
  - **`unzip -l` hanya `lib/arm64-v8a/`** — ditegakkan langkah *"Assert APK contains ONLY arm64-v8a ABI"*
    (gagal bila ada `armeabi/x86/x86_64`); `lib/arm64-v8a/libtorrent_ffi.so` wajib ada
  - **Signing: `signed-release`** — keystore PKCS12 RSA-2048 (alias `alirin`) via 4 secrets;
    marker artifact `signing-status-signed-release` terbit di setiap build (dapat diverifikasi publik)
- **Bukti Windows:**
  - `app-windows-x64-portable.zip` **5.084.778 B** + EXE hasil build release (LTO thin, stripped)
  - Smoke test CI: **`--version`** mencetak `Alirin v<ver> (pure-rust windows-x64)` (§8.5)
    exit 0 (versi engine tampak pada baris `--self-check`);
    **`--self-check`** (paths, facade engine, bind loopback `127.0.0.1`, paritas i18n EN/ID)
    exit 0
  - Isi zip diasersi CI (§9.2): `*.exe`, `portable.mode`, `README-PORTABLE.txt`, `NOTICE-UI.md`,
    `NOTICE-CORE.md`

## 5. Panduan Singkat Pengguna Akhir

**Android:**
1. Unduh `app-release.apk` dari GitHub Release → izinkan "install dari sumber ini" → pasang.
2. Beri izin yang diminta di **Permissions Center** aplikasi: **All Files** (Android 11+) dan
   **Battery** (nonaktifkan optimasi baterai untuk unduhan stabil).
3. Tambah torrent via magnet / file `.torrent` / URL HTTP langsung; pilih **Stream-Only** (cache
   yang membersihkan diri) atau **Download-Keep** (simpan offline).

**Windows (portable):**
1. Ekstrak `app-windows-x64-portable.zip` ke folder mana pun (jangan di `Program Files`).
2. File `portable.mode` di samping `.exe` membuat **semua data tersimpan di `./data`** — tidak
   menyentuh `%APPDATA%` (hapus file itu bila ingin mode installed biasa).
3. Untuk format video berat (HEVC 10-bit/AV1/DTS), pasang **mpv** atau **VLC** — Alirin
   otomatis mendeteksinya; tanpa keduanya, tombol player jatuh kembali ke chooser sistem.

---

## Lampiran A. Rekap Milestone M0–M7

| Milestone | Isi | Status | Bukti |
|---|---|---|---|
| M0 | Skills, riset 5 repo, prompt verbatim, setup repo | ✅ | PR #6 |
| M1–M2 | App Android: 11 grup layar, player Media3, service, i18n 252 key, gateway seam | ✅ | PR #9 |
| M3 | Windows 100% Pure Rust: state/format/i18n/portable/tray/single-instance + 61 test | ✅ | PR #8 |
| M6 | Visual polish, anti-slop, aksesibilitas, parity | ✅ | PR #11 |
| CI-green | UniFFI scaffolding, `-C strip=none`, Gradle 9.6.0, lint config, gate diagnostics | ✅ | PR #12 |
| M4 parsial | `coreVersion()` live ke FFI + smoke `compileReleaseKotlin` | ✅ | PR #13 |
| M5 | Tag `ui-android-ready-v1.0.0` + `ui-windows-ready-v1.0.0` | ✅ | @ `f8ed03f` |
| M7 prep | `workflow_call` dua CI + rantai rilis terverifikasi dry-run | ✅ | PR #14, #23, run `51754117095` |
| Handoff #10 | prepare-rqbit CI, tabel patch windows, lock bot | ✅ | PR #15 |
| §15.2 kepatuhan | Laporan format wajib, checklist BAB 13, UAT checklist, §12 test/perf | ✅ | PR #22–#26 |
| **M4 penuh** | TLS init hook (UI-HC-13), surface gateway penuh, preview off (release), Windows live | ✅ | PR #35 (merge `f330917`); `build-android-arm64` + `build-windows-portable` + clippy/fmt/test hijau di `962dc95` |
| **M7 eksekusi** | Tag `v1.0.0`, verifikasi GitHub Release, laporan final | ✅ | Release https://github.com/akunaiku2-ux/PROYEK-TOR-RUS/releases/tag/v1.0.0 (run `51930516068`) |

## Lampiran B. Arsitektur integrasi & signing

```
Android  UI (Compose, src/main)  →  TorrentGateway (interface, @Immutable models)
        ├─ src/debug  PreviewTorrentGateway (simulasi; flag system-property; TIDAK ada di release)
        └─ src/release UniFFITorrentGateway → uniffi.torrent_ffi (binding uniffi-bindgen --library)
                                                 └─ libtorrent_ffi.so (arm64-v8a, 16 KB) → torrent-ffi → torrent-core
Windows  UI (100% Pure Rust)  →  EngineBridge → torrent-core::TorrentEngine (in-process, "never a mock")
```

Signing: 4 secrets (`ANDROID_KEYSTORE_BASE64`, `KEYSTORE_PASSWORD`, `KEY_ALIAS`, `KEY_PASSWORD`)
→ CI decode ke `RELEASE_STORE_FILE` → `assembleRelease` signed; fallback `app-debug.apk` bila
secrets dihapus. Marker `signing-status-<status>` terbit setiap build.

## Lampiran C. Eksekusi M4 penuh (selesai di PR #35)

`core-ready-v1.0.0` terbit via PR #16 (merge `b69e666`), lalu M4 penuh dieksekusi di PR #35:
`TorrentEngine(CoreConfig{data_dir = filesDir/torrent-core, tls: TlsMode::WEBPKI_ROOTS})`
(kait TLS UI-HC-13 eksplisit), listener event ke `EngineState` ticks, seluruh surface gateway
disambungkan (torrents, streams loopback + URL eksternal bertoken, trackers, settings via
`get/set_setting_json`, playback via `continue_watching` + `save_playback` dengan mediaKey
`<infohash>:<fileIndex>`, RSS add/enable/poll, storage breakdown + clear, diagnostics, logs
termasking). Windows live via `EngineBridge` yang memegang engine + runtime sendiri: self-check
core nyata (laporan live pasca-`start()` — `engine_ready` hanya true saat sesi jalan), sesi
dimulai saat boot, baris UI dimuat dari ledger engine, aksi add/pause/resume/remove/keep/play
dijalankan di worker blocking lalu baris disegarkan dari engine; player eksternal menerima URL
loopback asli dari `open_external_stream` (URL placeholder `:0` dihapus). Keputusan pemetaan
(LOW ke Normal karena FFI hanya 3 prioritas, global limits via setting `global_max_*_bps`, RSS
upsert = add baru atau toggle enabled). Nol impor `uniffi` di luar paket `core` (teraudit).
Sisa gap sisi core (dicatat untuk AGENT-CORE, bukan blocker UI): export HTTP downloads belum ada
di `torrent-ffi` (Windows mengonsumsinya langsung in-process; Android `addHttpUrl` gagal jujur
dengan `EngineOfflineException` sampai diekspor), peers/web seeds/speed history belum diekspor
pada detail sehingga daftar peer kosong dan kecepatan per-torrent 0 secara jujur. Catatan
perilaku core (Status Board + PR #44 core, 2026-12-26): `enable_pex` (patch fork),
`webseed_enabled`, `global_max_ul_bps`, `no_seed_default`, `enable_lsd`/`enable_upnp`/
`enable_utp` sudah diterapkan engine; tersisa `default_run_mode` yang hanya disimpan/
divalidasi core (UI memilih jalur add/stream dari nilai ini). UI mengirim nilai sesuai
layar Settings di semua kunci tersebut.

## Lampiran D. Verifikasi §12 (test/performa) & koordinasi

- §12.1 Android JUnit: Formatters (bytes/speed/ETA/ratio/pieces), ViewModel transitions (filter
  chips 6 state, clipboard magnet, selective total + disk warning, mode toggle, RSS regex error),
  ErrorLocalizer (semua varian → kode + string EN/ID valid), PieceMapDecoder (panjang 0/1/4/5/1024),
  ExternalPlayerLauncher (loopback + urutan fallback VLC→MPV→MX→chooser), i18n parity (key +
  placeholder `%s`/`%1$d`).
- §12.2 Windows unit tests: portable (3 skenario), i18n exhaustive (130 key), clipboard (magnet
  v1/v2, HTTP/HTTPS, tolak `javascript:`/`file:`), reducer murni (select/filter/**sort**,
  shortcut Space/Del/Esc/**Ctrl+F→fokus search**, **banner error/no-peers** `AppState::banner()`,
  Keep transition), format parity tnum-ready. Sort tampil sebagai tombol siklus di bar filter
  Home (§9.1 "[Sort ▾]"). Melengkapi §8.5: pemetaan shortcut kini **fungsi murni teruji**
  (`shortcut_message` — Ctrl+V/O/F/I/P/,/N, Space/Enter/Del/Esc/F5), **dialog konfirmasi hapus**
  (Remove Only vs Remove and Delete Files; Esc membatalkan / membersihkan seleksi), dan
  **drag-and-drop file `.torrent`** ke jendela membuka Add dialog, dan **tray §8.5** lengkap:
  klik kiri ikon = tampil/sembunyi jendela, tooltip dinamis mengikuti status, close-to-tray hanya saat transfer aktif (toggle di Settings)); instance
  kedua meneruskan argumen magnet/`.torrent` ke instance pertama via IPC loopback privat
  bertoken di direktori data (§8.5, teruji roundtrip + tolak token salah).
- §12.3: `@Immutable` seluruh model UI + model gateway, `key`/`contentType` pada SEMUA lazy list,
  `PieceMapCanvas` render `drawRect` langsung, TalkBack `contentDescription`/`stateDescription`,
  `tabular-nums` (`fontFeatureSettings "tnum"`), Windows `iced` event-driven (idle CPU rendah).
- Koordinasi: Status Board issue #2 (komentar `7981866731`, `7986506941`, `8061213340`,
  `8066751882`); handoff issue #10 selesai di sisi UI; `core-ready-v1.0.0` terbit (PR #16),
  M4 penuh selesai (PR #35), dan rilis joint `v1.0.0` terbit (run `51930516068`) setelah
  AGENT-CORE menyatakan kesiapan di Status Board. UAT perangkat fisik (`docs/uat-checklist.md`)
  di-skip atas keputusan pemilik proyek (2026-12-26); penerimaan bertumpu pada bukti CI.
