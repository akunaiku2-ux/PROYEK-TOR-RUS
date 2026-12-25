# Laporan Akhir — AGENT-UI (M0–M7)

> Status: **draf final** — diisi ulang tautan rilis pada M7 (`v1.0.0`). Disusun dari bukti CI di
> `akunaiku2-ux/PROYEK-TOR-RUS`. Prinsip acuan: `docs/prompts/PROMPT-AGENT-UI.md` (verbatim).

## 1. Ringkasan eksekutif

Aplikasi Torrent (Alirin — `id.alirin.torrent`) dibangun oleh AGENT-UI pada dua jalur platform:

- **Android** — Kotlin + Jetpack Compose, Material 3 Expressive **1.5.0**, hibrida ke engine Rust
  (`torrent-ffi` + UniFFI), **`arm64-v8a` only**, ELF 16 KB, loopback-only network security config.
- **Windows** — **100% Pure Rust portable** (`iced`-class GUI per ADR-0100), tanpa dependensi web
  stack/WebView, konsumsi `torrent-core` via path.

Seluruh build/test dijalankan **100% di GitHub Actions** (UI-HC-01, nol kompilasi lokal), commit
tanpa trailer AI (UI-HC-15), dan batas kepemilikan file dijaga ketat terhadap AGENT-CORE
(`AGENTS-UI.md`).

## 2. Milestone (M0–M7)

| Milestone | Isi | Status | Bukti |
|---|---|---|---|
| M0 | Skill riset, research 5 repo, prompt verbatim, setup repo | ✅ | PR #6 (`aa09bde`) |
| M1–M2 | App Android penuh: 11 grup UI, player/media3, service, i18n 252 key EN/ID, gateway seam | ✅ | PR #9 (`9aac9f1`) |
| M3 | Aplikasi Windows 100% Pure Rust penuh (state/format/i18n/preview + 61 test) | ✅ | PR #8 (`aa09bde`) |
| M6 | Visual polish + anti-slop audit + aksesibilitas + parity i18n | ✅ | PR #11 (`ebb9d9f`) |
| CI-green loop | 9 perbaikan iteratif (UniFFI scaffolding, `-C strip=none`, Gradle 9.6.0, lint config, gate diagnostics) | ✅ | PR #12 (`9ccc64f`) |
| M4 (parsial) | `coreVersion()` live ke FFI di gateway release + smoke `compileReleaseKotlin` | ✅ | PR #13 (`f8ed03f`) |
| M5 | Tag `ui-android-ready-v1.0.0` + `ui-windows-ready-v1.0.0` | ✅ | tag @ `f8ed03f` |
| M7 (prep) | `workflow_call` pada dua CI + jalur `release.yml` teruji komponennya | ✅ | PR #14 (`f081c01`) |
| Handoff #10 | Semua permintaan AGENT-CORE: prepare-rqbit (windows+android CI), tabel patch windows 11-crate, lock oleh `github-actions[bot]` | ✅ | PR #15 (`bec3afc`) |
| M4 (penuh) | Zero mock di jalur produksi, TLS init hook (UI-HC-13), surface gateway penuh, `torrent-core` live Windows | ⏳ menunggu tag `core-ready-v1.0.0` | — |
| M7 (eksekusi) | Tag `v1.0.0`, pantau GitHub Release (APK + ZIP + `SHA256SUMS.txt`), Status Board, laporan ini | ⏳ koordinasi AGENT-CORE | — |

## 3. Bukti CI (Run ID)

| Pipeline | Run | Hasil |
|---|---|---|
| `build-android-arm64` hijau pertama (bindgen OK, gates lengkap) | `51123972739` | ✅ artifact `android-arm64-apk` (26.844.872 B) |
| `build-android-arm64` M4 (smoke `:app:compileReleaseKotlin`) | `51261207866` | ✅ |
| `ci-android-debug` (test 10 file VM, lint, assembleDebug) | `51261207712` / `51123972872` | ✅ |
| `build-windows-portable` + 61 test + gate | `51267231504` | ✅ (patched rqbit ter-kompilasi) |
| `ci-windows-debug` (report coverage) | `51267231492` | ✅ |
| `ci-rust` (fmt/clippy/test/lockfile/cargo-deny) + `ci-ffi-check` | `51270875063` / `51270875035` | ✅ (main pasca-merge) |

Kunci teknis yang ditemukan & diperbaiki:
1. `strip = "symbols"` pada profil release **menghapus SHT_SYMTAB** → metadata UniFFI hilang;
   penanganan: RUSTFLAGS `-C strip=none` di CI (file `.so` tetap untuk APK).
2. AGP 9.5.3 menolak Gradle 9.2.0 → wrapper **9.6.0**.
3. `uniffi-bindgen generate --library` butuh file `.so` bersimbol (lihat 1).
4. Gate diagnostik Gradle (GLW/GFL/GL!/LT!/RC!) + `lint.xml` untuk binding hasil generate.

## 4. Pemenuhan syarat penerimaan

- ✅ appId `id.alirin.torrent`, brand Alirin, M3E 1.5.0, arm64-v8a-only, ELF 16 KB,
  `useLegacyPackaging=false`, cleartext loopback-only (UI-HC-07).
- ✅ 11 grup UI + M3E Quickstart pattern; 100% parity EN↔ID (252 key) di Android & Windows.
- ✅ Windows 100% Pure Rust (tanpa `.kt/.js/.html`, Electron/Tauri/WebView2 — dicegah CI lint).
- ✅ Test §12.1 (10 file, VM + fake gateway) & §12.2 (61 test Windows, 0 unwrap panik).
- ✅ Gate **BAB 13** — Security & Clean-room self-audit, 11/11 poin (dokumentasi + bukti: `docs/design-checklist.md`).
- ⏳ §13.3 — konsumsi engine sesungguhnya (M4 penuh) — menunggu `core-ready-v1.0.0`.
- ✅ UI-HC-01…15 (ringkasan di `AGENTS-UI.md`; UI-HC-13 = TLS init hook pada M4 penuh).

## 5. Arsitektur integrasi (ringkas)

```
Android  UI (Compose, src/main)  →  TorrentGateway (interface)
        ├─ src/debug  PreviewTorrentGateway (simulasi; flag system-property; TIDAK ada di release)
        └─ src/release UniFFITorrentGateway → uniffi.torrent_ffi (Kotlin binding hasil uniffi-bindgen)
                                                 └─ libtorrent_ffi.so (arm64-v8a, 16 KB) → rust/crates/torrent-ffi → torrent-core
Windows  UI (100% Pure Rust)  →  kontrak engine `torrent-core` (path) — live wiring pada M4 penuh
```

Signing rilis Android: **AKTIF & terverifikasi** — secrets `ANDROID_KEYSTORE_BASE64`,
`KEYSTORE_PASSWORD`, `KEY_ALIAS`, `KEY_PASSWORD` terpasang (keystore PKCS12 RSA-2048, alias
`alirin`, 10.000 hari). Run `51287823037` membuktikan jalur `signed-release` via marker artifact
`signing-status-signed-release` (APK `app-release.apk`, 3.869.759 B). Cadangan pemulihan ada pada
pemilik repo (`alirin-backup.txt`). Setiap build kini menerbitkan marker artifact
`signing-status-<status>` sebagai bukti signing yang dapat diverifikasi; pipeline tetap punya
fallback `app-debug.apk` bila secrets dihapus.

## 5a. Peta eksekusi M4 (siap — bersumber `docs/contracts/uniffi-contract.md` core M3)

Saat tag `core-ready-v1.0.0` terbit, AGENT-UI menjalankan langkah berikut (semua di jalur produksi):

| # | Langkah | Pemetaan ke surface FFI (kontrak core) |
|---|---|---|
| 1 | Init engine di gateway release | `TorrentEngine.new(CoreConfig(dataDir, tls))` + `start()`; `tls` dari `TlsMode` = **kait TLS init (UI-HC-13)**, dipanggil tepat sebelum request HTTPS pertama |
| 2 | Lifecycle & health | `shutdown()`, `self_check()`, `engine_version()`, `core_version()` (sudah live) |
| 3 | Network policy | `notify_network_state`, `network_state`, `is_paused_by_network_policy`, `apply_network_policy`, `get_network_diagnostics` |
| 4 | Torrents | `add_magnet`, `add_torrent_bytes`, `add_torrent_from_fd` (detachFd), `add_torrent(AddTorrentRecord)` (unified), `inspect_magnet/inspect_torrent_bytes/inspect_torrent_path` → `TorrentPreviewRecord`, `list_torrents`, `list_torrents_filtered`, `get_torrent`, `get_torrent_detail` → `TorrentDetailRecord`, `pause/resume/remove_torrent`, `pause_all/resume_all`, `set_torrent_download_limit`, `set_sequential_mode`, `recheck_torrent`, `force_reannounce`, `set_file_priority(FilePriority)`, `set_share_limits`, `set_torrent_speed_limits`, `keep_streamed_file` |
| 5 | Player/streams | `open_stream(id, file_index)` → `StreamRecord`, `close_stream`, `open_external_stream(id, file_index, ttl_secs)`, `revoke_stream_token` |
| 6a | HTTP downloads | `probe_http_url`, `enqueue_http_download`, `list_http_downloads`, `pause/resume/cancel_http_download` (pause/resume hanya untuk unduhan segmented ≥2 MiB + server range; resume cek ETag) |
| 6b | Trackers | `list_trackers`, `add_tracker`, `remove_tracker` (torrent private menolak edit; edit = re-add dengan full list) |
| 6 | Settings | `get/set_setting_json`, `export_settings`, `import_settings` (parsial all-or-nothing = semantik `update_settings`) |
| 7 | Proxy (BAB 13) | `add_proxy`, `list_proxies`, `remove_proxy`, `set_active_proxy`, `probe_proxy` |
| 8 | Playback | `save_playback`, `continue_watching`, `clear_playback` |
| 9 | RSS | `add/list/enable/remove_rss_feed`, `list_rss_items`, `poll_rss_feed_now` (poll otomatis 60 dtk oleh engine) |
| 10 | Storage & logs | `storage_status`, `get_storage_breakdown`, `evict_stream_cache_now`, `log_line`, `recent_logs`, `clear_logs` (UI tidak bergantung `recent_logs` sampai contract-change issue core) |
| 10a | Platform | `on_app_foreground(is_foreground)`, `set_stream_cache_quota_bytes(bytes)` |
| 11 | Events | `set_event_listener(EventListener)` → stream ke UI; setelah `shutdown()` pasang ulang listener |
| 12 | Matikan preview | hapus pemakaian `PreviewTorrentGateway` dari jalur debug twin production-adjacent; main/release = `UniFFITorrentGateway` saja |
| 13 | Windows live | `EngineBridge` (windows/src/state/bridge.rs) sudah produksi-bound (facade asli, `TlsMode::WebpkiRoots`, never a mock) — M4: pegang handle engine + `start()` + perluas panggilan surface; jalankan 61 test + e2e tambahan |
| 14 | Verifikasi | kedua CI hijau di `main`, marker `signing-status-signed-release`, lalu koordinasi M7 |

Audit interface↔kontrak (2026-12-25): interface `TorrentGateway` SUDAH mencakup hampir seluruh
surface kontrak; nol impor `uniffi` di luar paket `core` (arch separation bersih); 24 method
gateway aktif dipakai layar. Keputusan pemetaan untuk M4-full: (a) `FilePriority.LOW` → `Normal`
pada enum FFI (Skip/Normal/High); (b) `playbackProgress` baca → via `continue_watching`;
(c) `setGlobalLimits` → via settings JSON/governor core; (d) `saveRssFeed` upsert → `add_rss_feed`
+ `set_rss_feed_enabled`; (e) `sessionDetail.peers` kosong sampai core mengekspor field peers
(live_peers dari `TorrentSummary` tetap tampil). `clearCategory` → `clear_cache_category`
(sedang di-wire core).

Pembaruan 2026-12-25 (kontrak core di PR #16): **HTTP downloads, tracker edits, external stream URLs,
piece map (`get_piece_map_for_file`), file priority, share limits, speed limits, inspect/preview,
storage breakdown + evict stream cache, dan `on_app_foreground` SUDAH diekspor.** Belum diekspor:
cache cleaner `clear_cache_category`, serta field peers/web seeds/speed history pada
`TorrentDetailRecord` — fitur UI terkait tetap memakai state lokal (buka `handoff:ui-to-core`
bila perlu). Catatan kontrak: share limits & file priority bersifat per-sesi (belum tersimpan di
ledger); `subscribe_events` = `set_event_listener` (callback).

## 6. Hal yang tersisa (koordinasi)

1. **M4 penuh** — eksekusi otomatis saat AGENT-CORE menerbitkan tag `core-ready-v1.0.0`:
   TLS init hook (UI-HC-13) tepat sebelum request HTTPS pertama, surface gateway penuh,
   nonaktifkan preview, `torrent-core` live di Windows (buka `handoff:ui-to-core` bila ada
   selisih API — jangan sentuh `rust/**`).
2. **M7** — tag `v1.0.0` (koordinasi via Status Board issue #2): rantai rilis **SUDAH
   diverifikasi ujung-ke-ujung via dry-run** — run `51754117095` (workflow_dispatch): kedua CI
   sukses, `android-arm64-apk` (3.869.756 B, `signing-status-signed-release`),
   `windows-x64-portable` (5.084.778 B), dan `SHA256SUMS.txt` dirakit ke artifact
   `release-dryrun-assets` (8.954.542 B); langkah `Create GitHub Release` ter-skip dengan benar
   (hanya aktif pada tag `v*.*.*`). Tinggal eksekusi: push tag `v1.0.0` + verifikasi rilis terbit.
3. Perbarui Status Board setelah rilis; laporan ini disahkan final.

## 7. Etika & kepatuhan

- Clean-room (UI-HC-06): 5 repo referensi GPL-3.0 hanya untuk ritme UX; nol kode disalin
  (`NOTICE-UI.md`).
- Nol mock di jalur produksi (UI-HC-09), nol `todo!()` panik di release (UI-HC-14), nol
  iklan/telemetri (UI-HC-08), lisensi GUI permisif (UI-HC-11).
- Commit `<type>(<scope>): [UI]` tanpa trailer AI (UI-HC-15); auto-commit bot =
  `github-actions[bot]`.
