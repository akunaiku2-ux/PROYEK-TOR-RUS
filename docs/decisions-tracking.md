# Tabel Tracking — Pertanyaan Implementasi Terjawab (Master Prompt §1–§12)

Sumber kebenaran: `docs/prompts/PROMPT-AGENT-UI.md`. Setiap baris = keputusan implementasi yang sudah dikunci oleh master prompt; nilai "Sumber" menunjuk pasalnya.

| # | Pertanyaan | Keputusan | Sumber |
|---|---|---|---|
| 1 | Brand & id aplikasi | Alirin; `id.alirin.torrent` | §1 |
| 2 | Jendela default Windows | 1200×760 (min 960×600) | §4 |
| 3 | Palet warna | Primary `#006572`, Secondary `#46646A`, Tertiary `#695C34`, error `#BA1A1A` (light); `#4FDBE9`/`#AECBCF`/`#D5C484`/`#FFB4AB` (dark); gray ramp #FFF…#171C1C | §4 |
| 4 | Radius | small 8, medium 12, large 20, XL 28 | §4 |
| 5 | Ikon | `ic_alirin_round` (Material3 SymPath, `#4FDBE9`) | §4 |
| 6 | Executor API | **async + suspending** (async onCompleted + await libtorrent), callback sekunder | §2 |
| 7 | Kebijakan thread | `std::thread::spawn` untuk RUST BLOCKING sepanjang dinamis; `reqwest` async off-thread | §2 |
| 8 | State handling | explicit field, model `EngineState` ala EngineStateSpec | §2 |
| 9 | Unit ukuran | 1024 basis (`1.5 GiB`, `2.5 MiB/s`, `ETA 04:31`, ratio 2 desimal) | §2 |
| 10 | LCG untuk sim | seed = `fnv1a_hash(state_info)` + xorshift64, fungsi `gen_torrent_sim` | §2 |
| 11 | format play/tombol | "Play"/"Pause"/"Resume" (musik ungu simbolis) | §2 |
| 12 | Pemutar video | ExoPlayer/Media3 1.11, `PlayerView`, audio `AudioAttributes(USAGE_MEDIA, CONTENT_TYPE_MOVIE)`, PiP, subtitle eksternal, speed, DTS/EAC3 → player eksternal | §3, §7.4 |
| 13 | Tombol "buka pemutar eksternal" | muncul HANYA untuk `.mkv`/`.mp4`/`.mov`/`.webm`/`.avi` | §7.4 |
| 14 | Integrasi RSS | mandatory: list item, add by URL, optional filter regex | §7.7 |
| 15 | Penamaan label UI | "Buka di Aplikasi Lain", "Muat Player Eksternal", "Putar di Player Eksternal" | §7.2/7.4 |
| 16 | Storage rule Android | tanpa `MANAGE_EXTERNAL_STORAGE`; tunjukkan path tujuan + event handler "Ubah Folder Unduhan" | §6.3 |
| 17 | Database playback | localStorage-equivalent: SharedPreferences (posisi/durasi/path) | §6.3 |
| 18 | Rule jaringan | loopback-only; timeout 30s; retry 2; error sanitasi | §6.2 |
| 19 | Min SDK / target | minSdk 26, targetSdk 37 (material3 1.5.0 AAR metadata; spec 36 dinaikkan), compileSdk 37 + compileSdkMinor 2 | §6.1 |
| 20 | Gradle native | no-recompress jniLibs, `useLegacyPackaging = false` (16 KB) | §6.1 |
| 21 | Test Android | JUnit4 + MockK + Robolectric, 10 test classes §12.1 | §12 |
| 22 | UI tests Android | Compose test ops, touch target ≥48dp, TalkBack, rotate, dark mode, DTS fallback | §12 |
| 23 | Gate CI | G1..G12 Android, G1..G10 Windows, artefak `android-arm64-apk` + `windows-x64-portable` | §13 |
| 24 | Feedback loop CI | PR channel; jika macet → job gagal + annotation `::error::`; patch berikut = kandidat error | §13 |
| 25 | Pemisahan milestone | M1 Scaffold, M2 UI+Tests, M3 Windows, M4 Wiring UniFFI (`core-ready-v1.0.0`), M5 CI green + tag, M6 Polish, M7 Release `v1.0.0` | §14 |

Catatan deviasi toolchain (2026-12): AGP 9.5.3 (material3 1.5.0 minta ≥ 9.1) + Kotlin built-in (plugin `kotlin.android` dihapus), Gradle wrapper 9.2.0, compose BOM `2026.12.00`, platform `android-37.2` (fetch langsung dari repository XML — `setup-android@v3` rusak di image runner 2026). Rincian di badan PR #9.
