//! Finalisation: optional SHA-256 check, `sync_all`, then rename without overwriting (BAB 9.3).

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

use crate::error::HttpError;

/// First free path `dir/name`, or `dir/stem (n).ext` for the first `n` that is free.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, Some(ext)),
        _ => (name, None),
    };
    for n in 1..10_000u32 {
        let candidate = match ext {
            Some(ext) => format!("{stem} ({n}).{ext}"),
            None => format!("{stem} ({n})"),
        };
        let path = dir.join(candidate);
        if !path.exists() {
            return path;
        }
    }
    first
}

/// SHA-256 of a file as lowercase hex, read in 1 MiB steps.
pub async fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Verify (when `expected_sha256` is given), flush to disk, and rename `part` to its final name.
/// On a mismatch the partial file is deleted and an error is returned.
pub async fn finalize(
    part: &Path,
    dir: &Path,
    name: &str,
    expected_sha256: Option<&str>,
) -> Result<PathBuf, HttpError> {
    if let Some(expected) = expected_sha256 {
        let actual = sha256_file(part).await?;
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = tokio::fs::remove_file(part).await;
            return Err(HttpError::ShaMismatch {
                expected: expected.to_ascii_lowercase(),
                actual,
            });
        }
    }
    tokio::fs::File::open(part).await?.sync_all().await?;
    let target = unique_path(dir, name);
    tokio::fs::rename(part, &target).await?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_path_adds_a_counter_before_the_extension() {
        let dir = std::env::temp_dir().join(format!("alirin-unique-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = unique_path(&dir, "movie.mkv");
        assert_eq!(first, dir.join("movie.mkv"));
        std::fs::write(&first, b"x").unwrap();
        assert_eq!(unique_path(&dir, "movie.mkv"), dir.join("movie (1).mkv"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
