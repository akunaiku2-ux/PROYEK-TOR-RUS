# UAT Checklist — Alirin (Android arm64 + Windows Portable)

Skrip uji penerimaan pengguna (UAT) untuk verifikasi rilis `v1.0.0` — syarat penerimaan master
("UAT penuh"). Jalankan berurutan; centang tiap poin. Waktu ±15 menit.

> Status: **di-skip atas keputusan pemilik proyek (2026-12-26)** — tidak dijalankan.
> Verifikasi penerimaan bertumpu pada CI hijau (unit test kedua platform, smoke `--self-check`,
> assert isi ZIP §9.2, 16 KB ELF, APK arm64-only, signing marker) sebagai gantinya.

## A. Android (APK arm64-v8a)

| # | Langkah | Hasil yang diharapkan | ✓ |
|---|---|---|---|
| A1 | Install `app-release.apk` (izinkan "install dari sumber ini") | Terpasang, ikon Alirin muncul, tidak crash saat dibuka | ☐ |
| A2 | Buka pertama kali → Onboarding | Onboarding tampil (EN/ID sesuai bahasa HP); bisa diselesaikan | ☐ |
| A3 | Layar Home | Kosong rapi (empty state, bukan layar error) | ☐ |
| A4 | Tambah torrent via magnet (sumber legal, mis. distro Linux) | Progress unduhan tampil; pause/resume berfungsi | ☐ |
| A5 | Buka detail torrent | Piece map, kecepatan, tracker tampil; mode sekuensial bisa diaktifkan | ☐ |
| A6 | Putar file video yang selesai/di-stream | Player terbuka, seek bar piece-map berfungsi, subtitle bisa dimuat | ☐ |
| A7 | PiP / external player (bila didukung perangkat) | Berpindah mulus tanpa crash | ☐ |
| A8 | Ubah tema Light/Dark/AMOLED/Monet + ganti bahasa EN↔ID | Tema & bahasa berubah seketika; semua teks terjemah penuh | ☐ |
| A9 | Matikan Wi-Fi + hidupkan policy Wi-Fi-only | Unduhan terjeda sesuai kebijakan jaringan | ☐ |
| A10 | Ekspor/impor pengaturan | File pengaturan tersalin & terbaca kembali | ☐ |
| A11 | Putar audio di latar + notifikasi layanan | Layanan depan stabil; tidak force-close | ☐ |

## B. Windows (`app-windows-x64-portable.zip`)

| # | Langkah | Hasil yang diharapkan | ✓ |
|---|---|---|---|
| B1 | Ekstrak zip (jangan di Program Files), jalankan `Alirin.exe` | Jalan tanpa instalasi; `portable.mode` membuat data di folder sendiri | ☐ |
| B2 | Tray icon + single instance | Ikon tray ada; menjalankan lagi memfokuskan jendela pertama | ☐ |
| B3 | Tambah torrent (sumber legal) | Sama seperti A4–A5 dalam bahasa Inggris/Indonesia (paritas) | ☐ |
| B4 | Buka file dengan player eksternal (`mpv`/`vlc` bila terpasang) | Terbuka di player pilihan; fallback jelas bila tidak ada | ☐ |
| B5 | Shortcut keyboard (lihat `README-PORTABLE.txt`) | Semua shortcut berfungsi | ☐ |
| B6 | Tutup aplikasi | Data tersimpan; jalankan ulang → keadaan pulih | ☐ |

## C. Rilis & integritas

| # | Langkah | Hasil yang diharapkan | ✓ |
|---|---|---|---|
| C1 | Cocokkan `SHA256SUMS.txt` dengan file unduhan (`sha256sum -c` / `Get-FileHash`) | Semua hash COCOK | ☐ |
| C2 | Verifikasi APK hanya `lib/arm64-v8a/` | Tidak ada ABI lain (CI juga sudah menegakkan) | ☐ |
| C3 | GitHub Release memuat APK + ZIP + `SHA256SUMS.txt` + catatan rilis | Lengkap dan dapat diunduh publik | ☐ |

**Keputusan UAT:** seluruh poin A–C tercentang → rilis `v1.0.0` diterima. Bila ada yang gagal,
catat nomor poin + tangkapan layar → buka Issue berlabel `bug`.
