//! Portable-mode path resolution (UI spec §8.3). Pure + unit-tested with temp dirs.

use std::path::{Path, PathBuf};

/// Centralized application directories for the Windows app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub is_portable: bool,
    pub root_dir: PathBuf,
    pub db_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub default_downloads_dir: PathBuf,
}

/// Pure resolution rule (UI-HC-11 / spec §8.3):
/// Portable mode is active when, beside the executable, there is either a `portable.mode`
/// marker file OR a `data/` directory. Otherwise we use the OS per-user locations.
pub fn resolve_app_paths(
    exe_dir: &Path,
    os_roaming_config_dir: &Path,
    os_local_cache_dir: &Path,
    os_user_downloads_dir: &Path,
    app_folder_name: &str,
) -> AppPaths {
    let marker_file = exe_dir.join("portable.mode");
    let portable_data = exe_dir.join("data");
    let is_portable = marker_file.is_file() || portable_data.is_dir();

    if is_portable {
        let root_dir = portable_data;
        AppPaths {
            is_portable: true,
            db_dir: root_dir.join("db"),
            cache_dir: root_dir.join("cache"),
            logs_dir: root_dir.join("logs"),
            default_downloads_dir: root_dir.join("downloads"),
            root_dir,
        }
    } else {
        let root_dir = os_roaming_config_dir.join(app_folder_name);
        let cache_root = os_local_cache_dir.join(app_folder_name);
        AppPaths {
            is_portable: false,
            db_dir: root_dir.join("db"),
            cache_dir: cache_root.join("cache"),
            logs_dir: cache_root.join("logs"),
            default_downloads_dir: os_user_downloads_dir.join(app_folder_name),
            root_dir,
        }
    }
}

/// Resolve paths for the currently running executable (shared by the shell,
/// the second-instance forwarder in `main`, and `--self-check`).
pub fn resolve_current(app_name: &str) -> AppPaths {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_default();
    let base = directories::BaseDirs::new();
    let roaming = base
        .as_ref()
        .map(|b| b.config_dir().to_path_buf())
        .unwrap_or_else(std::env::temp_dir);
    let cache = base
        .as_ref()
        .map(|b| b.cache_dir().to_path_buf())
        .unwrap_or_else(std::env::temp_dir);
    let downloads = directories::UserDirs::new()
        .and_then(|u| u.download_dir().map(|d| d.to_path_buf()))
        .unwrap_or_else(std::env::temp_dir);
    resolve_app_paths(&exe_dir, &roaming, &cache, &downloads, app_name)
}

/// Create all directories declared in `paths`.
pub fn ensure_dirs(paths: &AppPaths) -> std::io::Result<()> {
    for dir in [
        &paths.root_dir,
        &paths.db_dir,
        &paths.cache_dir,
        &paths.logs_dir,
        &paths.default_downloads_dir,
    ] {
        std::fs::create_dir_all(dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_root() -> PathBuf {
        let mut dir = std::env::temp_dir();
        let unique = format!(
            "alirin-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        dir.push(unique);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn portable_marker_enables_data_dir() {
        let exe = temp_root();
        fs::write(exe.join("portable.mode"), b"").unwrap();
        let p = resolve_app_paths(
            &exe,
            &exe.join("roam"),
            &exe.join("local"),
            &exe.join("dl"),
            "Alirin",
        );
        assert!(p.is_portable);
        assert_eq!(p.root_dir, exe.join("data"));
        assert_eq!(p.db_dir, exe.join("data/db"));
        let _ = fs::remove_dir_all(&exe);
    }

    #[test]
    fn portable_data_dir_enables_portable() {
        let exe = temp_root();
        fs::create_dir_all(exe.join("data")).unwrap();
        let p = resolve_app_paths(
            &exe,
            &exe.join("roam"),
            &exe.join("local"),
            &exe.join("dl"),
            "Alirin",
        );
        assert!(p.is_portable);
        let _ = fs::remove_dir_all(&exe);
    }

    #[test]
    fn no_markers_uses_os_locations() {
        let exe = temp_root();
        let p = resolve_app_paths(
            &exe,
            &exe.join("roam"),
            &exe.join("local"),
            &exe.join("dl"),
            "Alirin",
        );
        assert!(!p.is_portable);
        assert_eq!(p.root_dir, exe.join("roam/Alirin"));
        assert_eq!(p.db_dir, exe.join("roam/Alirin/db"));
        assert_eq!(p.cache_dir, exe.join("local/Alirin/cache"));
        assert_eq!(p.default_downloads_dir, exe.join("dl/Alirin"));
        let _ = fs::remove_dir_all(&exe);
    }

    #[test]
    fn ensure_dirs_creates_tree() {
        let exe = temp_root();
        fs::write(exe.join("portable.mode"), b"").unwrap();
        let p = resolve_app_paths(
            &exe,
            &exe.join("roam"),
            &exe.join("local"),
            &exe.join("dl"),
            "Alirin",
        );
        ensure_dirs(&p).unwrap();
        assert!(p.db_dir.exists());
        assert!(p.cache_dir.exists());
        assert!(p.logs_dir.exists());
        assert!(p.default_downloads_dir.exists());
        let _ = fs::remove_dir_all(&exe);
    }
}
