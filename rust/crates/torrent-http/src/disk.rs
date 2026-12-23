//! Free-space check before a download is pre-allocated (BAB 9.3).
//!
//! This is the only module in the crate that calls into the operating system, and the only one
//! that allows `unsafe`. On Unix it asks `statvfs`. Other platforms report `None` (unknown) and the
//! check is skipped; a Windows implementation (`GetDiskFreeSpaceExW`) is still to do.

#![allow(unsafe_code)]

use std::io;
use std::path::Path;

use crate::error::HttpError;

/// Bytes available to an unprivileged writer on the file system that holds `dir`, or `None` when
/// this platform has no check.
#[cfg(unix)]
pub fn available_bytes(dir: &Path) -> io::Result<Option<u64>> {
    use std::ffi::CString;
    use std::mem::MaybeUninit;
    use std::os::unix::ffi::OsStrExt;

    let c_path = CString::new(dir.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL byte"))?;
    let mut stat = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `c_path` is a valid NUL-terminated string that outlives the call, and `stat` is a
    // writable `statvfs` that the call fills in when it returns 0.
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `statvfs` returned 0, so every field of `stat` has been initialised.
    let stat = unsafe { stat.assume_init() };
    Ok(Some(
        widen(stat.f_bavail).saturating_mul(widen(stat.f_frsize)),
    ))
}

/// Widen a platform integer (`fsblkcnt_t`, `c_ulong`) to `u64`. The helper keeps clippy quiet on
/// targets where the type is already `u64`.
#[cfg(unix)]
fn widen<T: Into<u64>>(value: T) -> u64 {
    value.into()
}

/// Platforms without a check report unknown free space.
#[cfg(not(unix))]
pub fn available_bytes(_dir: &Path) -> io::Result<Option<u64>> {
    Ok(None)
}

/// Fail early when `dir` clearly cannot hold `needed` bytes. Unknown free space passes.
pub fn ensure_space(dir: &Path, needed: u64) -> Result<(), HttpError> {
    match available_bytes(dir)? {
        Some(free) if free < needed => Err(HttpError::InsufficientDiskSpace { needed, free }),
        _ => Ok(()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn temp_dir_reports_some_space() {
        let free = available_bytes(&std::env::temp_dir())
            .expect("statvfs")
            .expect("unix has a check");
        assert!(free > 0);
    }

    #[test]
    fn impossible_request_is_refused_before_download() {
        let err = ensure_space(&std::env::temp_dir(), u64::MAX).expect_err("must refuse");
        assert!(matches!(err, HttpError::InsufficientDiskSpace { .. }));
    }

    #[test]
    fn missing_directory_is_an_io_error() {
        let missing = std::env::temp_dir().join("alirin-no-such-dir-for-statvfs");
        assert!(ensure_space(&missing, 1).is_err());
    }
}
