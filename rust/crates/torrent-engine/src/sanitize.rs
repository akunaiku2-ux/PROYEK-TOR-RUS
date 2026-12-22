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

/// Maximum bytes per path component (common filesystem limit).
const MAX_COMPONENT_BYTES: usize = 255;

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
}
