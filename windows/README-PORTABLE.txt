Alirin for Windows — Portable Edition (100% Pure Rust)
======================================================

Alirin is a native torrent, magnet and streaming client. The Windows build is written
entirely in Rust (no Electron, no Tauri, no WebView2, no JVM). It talks in-process to the
same `torrent-core` engine used by the Android app.

--------------------------------------------------
PORTABLE MODE
--------------------------------------------------
This package ships a file named `portable.mode` next to `Alirin.exe`. When that file is
present (or a `data/` directory exists beside the executable), Alirin stores ALL of its
data — database, cache, logs and downloads — inside a `data/` folder next to the exe.

  app-windows-x64-portable/
    Alirin.exe
    portable.mode        <- presence enables portable mode
    data/                <- created automatically (db, cache, logs, downloads)
    README-PORTABLE.txt
    NOTICE-UI.md
    NOTICE-CORE.md

Delete `portable.mode` (and/or the `data/` folder) to switch back to the standard
per-user location (%APPDATA%/Alirin, %LOCALAPPDATA%/Alirin).

--------------------------------------------------
EXTERNAL PLAYER (ADR-0101, default for v1.0.0)
--------------------------------------------------
For video playback Alirin launches YOUR installed player over the local loopback stream:

  * mpv  — auto-detected via PATH, %LOCALAPPDATA%\Programs\mpv, C:\mpv, Scoop/Winget
  * VLC  — auto-detected via Program Files\VideoLAN\VLC\vlc.exe
  * or any player you pick in Settings > Player

No codec DLL is bundled. HEVC / AV1 / 10-bit / MKV partial / EAC3 / DTS / ASS subtitles
"just work" through the player you already have.

--------------------------------------------------
KEYBOARD SHORTCUTS
--------------------------------------------------
  Ctrl+N        Add torrent (open Add dialog)
  Ctrl+V        Detect magnet/URL in clipboard -> open Add dialog
  Ctrl+O        Open .torrent file dialog
  Ctrl+F        Focus search
  Space         Pause / Resume selected torrent
  Enter         Stream / Play selected torrent's main media
  Ctrl+I        Toggle detail panel
  Delete        Remove torrent (dialog)
  Ctrl+P        Pause All / Resume All
  Ctrl+,        Settings
  F5            Refresh / re-announce
  Esc           Close modal / clear selection
  Drag & Drop   Drop a .torrent file onto the window -> Add dialog

--------------------------------------------------
HEADLESS FLAGS (CI / scripting)
--------------------------------------------------
  Alirin.exe --version      Prints "Alirin v1.0.0 (pure-rust windows-x64)" and exits 0.
  Alirin.exe --self-check   Resolves paths, validates engine init, prints a short JSON
                            status, and exits 0 on success.

--------------------------------------------------
TROUBLESHOOTING
--------------------------------------------------
* Stream won't start: ensure mpv or VLC is installed, or set a custom player path in Settings.
* "No peers": check Network > DHT/PEX/LSD and that no firewall blocks the listen port.
* Portable data grows: use Storage > Cache Cleaner to evict Stream-Only cache by LRU.
* Closing the window: while a transfer is running it minimizes to the tray instead of
  quitting (toggle in Settings > "Close to tray while transferring"); left-click the
  tray icon to show/hide the window, and use the tray menu's Exit to quit for good.

This is free software under the Apache-2.0 license. See NOTICE-UI.md / NOTICE-CORE.md.
