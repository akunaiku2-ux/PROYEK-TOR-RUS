//! Anti-path-traversal and Windows reserved-name sanitizer (BAB 7.5).
//!
//! Applied to every file path taken from `.torrent` metadata or a magnet `dn=` before it can touch
//! the filesystem.

use std::path::{Component, Path, PathBuf};

use thiserror::Error;

/// Device names Windows refuses even with an extension (`CON.txt` is still reserved).
const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Maximum UTF-8 bytes per path component. BAB 16 requires segments over 240 bytes to be rejected.
const MAX_COMPONENT_BYTES: usize = 240;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SanitizeError {
    #[error("empty path")]
    Empty,
    #[error("path contains NUL")]
    Nul,
    #[error("absolute or rooted path is not allowed")]
    Absolute,
    #[error("parent-directory component '..' is not allowed")]
    ParentDir,
    #[error("windows drive or prefix is not allowed")]
    Prefix,
    #[error("component is reserved on Windows: {0}")]
    WindowsReserved(String),
    #[error("component too long: {0} bytes")]
    TooLong(usize),
    #[error("path has no usable components")]
    NoComponents,
    #[error("path crosses a symbolic link at {0}")]
    SymlinkEscape(String),
}

/// Validate a torrent-supplied relative path and return a clean relative `PathBuf`.
///
/// Both `/` and `\` are treated as separators, so a Windows-style `..\..\x` is rejected the same
/// way as `../../x` on every platform.
pub fn sanitize_torrent_relative_path(raw: &str) -> Result<PathBuf, SanitizeError> {
    if raw.is_empty() {
        return Err(SanitizeError::Empty);
    }
    if raw.contains('\0') {
        return Err(SanitizeError::Nul);
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err(SanitizeError::Absolute);
    }
    let mut out = PathBuf::new();
    for part in raw.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(SanitizeError::ParentDir);
        }
        if part.contains(':') {
            return Err(SanitizeError::Prefix);
        }
        let cleaned = clean_component(part);
        if cleaned.len() > MAX_COMPONENT_BYTES {
            return Err(SanitizeError::TooLong(cleaned.len()));
        }
        check_windows_reserved(&cleaned)?;
        out.push(cleaned);
    }
    if out.as_os_str().is_empty() {
        return Err(SanitizeError::NoComponents);
    }
    // Belt and braces: the result must be made only of normal components.
    debug_assert!(out.components().all(|c| matches!(c, Component::Normal(_))));
    Ok(out)
}

/// Replace characters that are invalid on Windows and trim trailing dots and spaces.
fn clean_component(part: &str) -> String {
    let replaced: String = part
        .chars()
        .map(|c| match c {
            '<' | '>' | '"' | '|' | '?' | '*' | ':' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    replaced.trim_end_matches(['.', ' ']).to_owned()
}

fn check_windows_reserved(name: &str) -> Result<(), SanitizeError> {
    let stem = name.split('.').next().unwrap_or(name);
    let upper = stem.to_ascii_uppercase();
    if WINDOWS_RESERVED.contains(&upper.as_str()) {
        return Err(SanitizeError::WindowsReserved(name.to_owned()));
    }
    Ok(())
}

/// Join a sanitized relative path under `base`, and verify the result stays under `base`.
pub fn join_under(base: &Path, relative: &Path) -> Result<PathBuf, SanitizeError> {
    let joined = base.join(relative);
    if !joined.starts_with(base) {
        return Err(SanitizeError::ParentDir);
    }
    Ok(joined)
}

/// Walk `relative` under `base` and refuse any existing component that is a symbolic link.
/// A link inside the save directory can point anywhere, so a lexical check alone is not enough.
/// Components that do not exist yet are accepted; they cannot be links.
pub fn resolve_under(base: &Path, relative: &Path) -> Result<PathBuf, SanitizeError> {
    let mut cur = base.to_path_buf();
    for part in relative.components() {
        let Component::Normal(name) = part else {
            return Err(SanitizeError::ParentDir);
        };
        cur.push(name);
        if let Ok(meta) = std::fs::symlink_metadata(&cur)
            && meta.file_type().is_symlink()
        {
            return Err(SanitizeError::SymlinkEscape(cur.display().to_string()));
        }
    }
    Ok(cur)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_plain_nested_paths() {
        let p = sanitize_torrent_relative_path("Season 1/episode 01.mkv").unwrap();
        assert_eq!(p, PathBuf::from("Season 1").join("episode 01.mkv"));
    }

    #[test]
    fn rejects_parent_traversal_in_both_separators() {
        assert_eq!(
            sanitize_torrent_relative_path("../../etc/passwd"),
            Err(SanitizeError::ParentDir)
        );
        assert_eq!(
            sanitize_torrent_relative_path("..\\..\\x"),
            Err(SanitizeError::ParentDir)
        );
        assert_eq!(
            sanitize_torrent_relative_path("a/../../b"),
            Err(SanitizeError::ParentDir)
        );
    }

    #[test]
    fn rejects_absolute_and_drive_paths() {
        assert_eq!(
            sanitize_torrent_relative_path("/etc/passwd"),
            Err(SanitizeError::Absolute)
        );
        assert_eq!(
            sanitize_torrent_relative_path("\\\\server\\share"),
            Err(SanitizeError::Absolute)
        );
        assert_eq!(
            sanitize_torrent_relative_path("C:/Windows/x"),
            Err(SanitizeError::Prefix)
        );
    }

    #[test]
    fn rejects_nul_and_empty() {
        assert_eq!(
            sanitize_torrent_relative_path(""),
            Err(SanitizeError::Empty)
        );
        assert_eq!(
            sanitize_torrent_relative_path("a\0b"),
            Err(SanitizeError::Nul)
        );
        assert_eq!(
            sanitize_torrent_relative_path("./."),
            Err(SanitizeError::NoComponents)
        );
    }

    #[test]
    fn rejects_windows_reserved_names_even_with_extension() {
        assert!(matches!(
            sanitize_torrent_relative_path("docs/CON.txt"),
            Err(SanitizeError::WindowsReserved(_))
        ));
        assert!(matches!(
            sanitize_torrent_relative_path("lpt1"),
            Err(SanitizeError::WindowsReserved(_))
        ));
        // "CONSOLE" is not reserved.
        assert!(sanitize_torrent_relative_path("CONSOLE.txt").is_ok());
    }

    #[test]
    fn replaces_invalid_characters_and_trailing_dots() {
        let p = sanitize_torrent_relative_path("a?b*c.txt.").unwrap();
        assert_eq!(p, PathBuf::from("a_b_c.txt"));
    }

    #[test]
    fn rejects_overlong_component() {
        let long = "x".repeat(300);
        assert!(matches!(
            sanitize_torrent_relative_path(&long),
            Err(SanitizeError::TooLong(300))
        ));
    }

    #[test]
    fn join_under_keeps_result_inside_base() {
        let base = Path::new("/data/torrents");
        let rel = sanitize_torrent_relative_path("movie/part1.mkv").unwrap();
        let full = join_under(base, &rel).unwrap();
        assert!(full.starts_with(base));
    }

    #[test]
    fn segment_of_240_bytes_is_accepted_and_241_is_rejected() {
        let ok = "a".repeat(240);
        assert!(sanitize_torrent_relative_path(&ok).is_ok());
        let too_long = "a".repeat(241);
        assert!(matches!(
            sanitize_torrent_relative_path(&too_long),
            Err(SanitizeError::TooLong(241))
        ));
        // Multi-byte characters count bytes, not characters: 121 x 'é' (2 bytes each) = 242 bytes.
        let multibyte = "é".repeat(121);
        assert!(matches!(
            sanitize_torrent_relative_path(&multibyte),
            Err(SanitizeError::TooLong(242))
        ));
    }

    #[test]
    fn trailing_dot_and_space_are_stripped() {
        assert_eq!(
            sanitize_torrent_relative_path("file. ").unwrap(),
            PathBuf::from("file")
        );
    }

    #[test]
    fn windows_reserved_with_extension_is_rejected() {
        assert!(matches!(
            sanitize_torrent_relative_path("nul.mp4"),
            Err(SanitizeError::WindowsReserved(_))
        ));
        assert!(matches!(
            sanitize_torrent_relative_path("COM1.mkv"),
            Err(SanitizeError::WindowsReserved(_))
        ));
    }

    #[test]
    fn resolve_under_accepts_plain_paths() {
        let base = std::env::temp_dir().join(format!("alirin-resolve-{}", std::process::id()));
        std::fs::create_dir_all(base.join("dir")).unwrap();
        let got = resolve_under(&base, Path::new("dir/file.bin")).unwrap();
        assert_eq!(got, base.join("dir").join("file.bin"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escape_is_refused() {
        let root = std::env::temp_dir().join(format!("alirin-symlink-{}", std::process::id()));
        let base = root.join("save");
        let outside = root.join("outside");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, base.join("link")).unwrap();
        let err = resolve_under(&base, Path::new("link/loot.bin")).unwrap_err();
        assert!(matches!(err, SanitizeError::SymlinkEscape(_)));
        let _ = std::fs::remove_dir_all(&root);
    }
}
