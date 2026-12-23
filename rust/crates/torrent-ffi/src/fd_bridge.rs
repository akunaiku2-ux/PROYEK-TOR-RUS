//! Reads a `.torrent` that Android hands over as a file descriptor (BAB 14.3, item 4).
//!
//! The Kotlin caller detaches the descriptor (`ParcelFileDescriptor.detachFd()`), so this
//! function becomes its only owner and closes it when it returns.

use crate::FfiError;

/// Largest `.torrent` accepted from a descriptor (BAB 14.3).
pub const MAX_TORRENT_FD_BYTES: usize = 10 * 1024 * 1024;

/// Reads at most `max_bytes` from `fd`. Returns `InvalidInput` for a negative descriptor or
/// for a file that is larger than the cap. The read stops one byte past the cap, so an
/// oversized file is never held in memory.
#[cfg(unix)]
#[allow(unsafe_code)]
pub fn read_torrent_bytes_from_fd(fd: i32, max_bytes: usize) -> Result<Vec<u8>, FfiError> {
    use std::io::Read;
    use std::os::fd::FromRawFd;

    if fd < 0 {
        return Err(FfiError::InvalidInput);
    }
    // SAFETY: the caller detached the descriptor, so ownership moves here. Nothing else closes
    // it, and it is closed exactly once, when `file` is dropped.
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    let mut buf = Vec::new();
    let limit = u64::try_from(max_bytes).unwrap_or(u64::MAX).saturating_add(1);
    file.by_ref()
        .take(limit)
        .read_to_end(&mut buf)
        .map_err(|_| FfiError::Storage)?;
    if buf.len() > max_bytes {
        return Err(FfiError::InvalidInput);
    }
    Ok(buf)
}

/// Descriptors are a Unix concept. Other platforms refuse the call.
#[cfg(not(unix))]
pub fn read_torrent_bytes_from_fd(_fd: i32, _max_bytes: usize) -> Result<Vec<u8>, FfiError> {
    Err(FfiError::InvalidInput)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::fd::IntoRawFd;

    /// A descriptor for a file holding `bytes`. The path is removed; the open descriptor stays.
    fn fd_with(bytes: &[u8]) -> i32 {
        let path = std::env::temp_dir().join(format!(
            "alirin-fd-{}-{}",
            std::process::id(),
            bytes.len()
        ));
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(bytes).unwrap();
        drop(file);
        let file = std::fs::File::open(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        file.into_raw_fd()
    }

    #[test]
    fn reads_a_file_within_the_cap() {
        let fd = fd_with(b"d8:announce0:e");
        assert_eq!(
            read_torrent_bytes_from_fd(fd, 64).unwrap(),
            b"d8:announce0:e".to_vec()
        );
    }

    #[test]
    fn refuses_a_file_over_the_cap() {
        let fd = fd_with(&[7u8; 17]);
        assert_eq!(
            read_torrent_bytes_from_fd(fd, 16),
            Err(FfiError::InvalidInput)
        );
    }

    #[test]
    fn refuses_a_negative_descriptor() {
        assert_eq!(
            read_torrent_bytes_from_fd(-1, 16),
            Err(FfiError::InvalidInput)
        );
    }
}
