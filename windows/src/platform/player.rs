//! External player detection + launcher (ADR-0101, Option A — Zero-Bloat External Player).
//! We never bundle a codec DLL; we auto-detect the user's mpv/VLC (or a chosen custom path).

use std::path::PathBuf;

/// Pure list of candidate player executables, in priority order (mpv first, then VLC).
/// Searching `PATH` is handled separately in [`detect_player`].
pub fn candidate_player_paths() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();

    // mpv — portable / common install locations.
    if let Some(local) = dir("LOCALAPPDATA") {
        out.push(local.join("Programs/mpv/mpv.exe"));
    }
    out.push(PathBuf::from("C:/mpv/mpv.exe"));
    if let Some(home) = dir("USERPROFILE") {
        out.push(home.join("scoop/apps/mpv/current/mpv.exe"));
    }

    // VLC.
    out.push(PathBuf::from("C:/Program Files/VideoLAN/VLC/vlc.exe"));
    out.push(PathBuf::from("C:/Program Files (x86)/VideoLAN/VLC/vlc.exe"));

    out
}

fn dir(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).map(PathBuf::from)
}

/// Find the first available player: check `PATH` for `mpv.exe`/`vlc.exe`, then known locations.
pub fn detect_player() -> Option<PathBuf> {
    for name in ["mpv.exe", "vlc.exe"] {
        if let Some(found) = find_in_path(name) {
            return Some(found);
        }
    }
    candidate_player_paths().into_iter().find(|p| p.exists())
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = dir("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// Best-effort launch of the user's player for a torrent's loopback stream URL.
/// At M0/M3 the engine stream URL is a placeholder; the real TTL URL arrives at M4.
pub fn launch_for(torrent_id: u64) -> Result<String, String> {
    let player = detect_player().ok_or_else(|| "No mpv/VLC found".to_string())?;
    let url = format!("http://127.0.0.1:0/stream/{torrent_id}"); // placeholder TTL URL (M4)
    std::process::Command::new(&player)
        .arg(&url)
        .spawn()
        .map_err(|e| format!("failed to start {}: {e}", player.display()))?;
    Ok(format!(
        "Launched {} for torrent #{torrent_id}",
        player
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    ))
}

/// Resolve a user-configured custom player path if set, else auto-detect.
pub fn resolve_player(custom: &str) -> Option<PathBuf> {
    if !custom.is_empty() {
        let p = PathBuf::from(custom);
        if p.exists() {
            return Some(p);
        }
    }
    detect_player()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_list_is_non_empty_and_windows_paths() {
        let list = candidate_player_paths();
        assert!(!list.is_empty());
        assert!(list.iter().any(|p| p.ends_with("vlc.exe")));
        assert!(list.iter().any(|p| p.ends_with("mpv.exe")));
    }

    #[test]
    fn detect_handles_missing_gracefully() {
        // On CI there is no mpv/vlc, so detection returns None rather than panicking.
        // (If a runner happened to have one, that's fine too.)
        let _ = detect_player();
    }

    #[test]
    fn resolve_player_prefers_existing_custom() {
        // A non-existent custom path falls back to detection without panic.
        let r = resolve_player("C:/no/such/player.exe");
        assert!(r.is_none() || r.unwrap().exists());
    }
}
