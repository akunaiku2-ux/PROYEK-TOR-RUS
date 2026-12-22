//! Free-disk-space helper (Windows `GetDiskFreeSpaceExW`). cfg(windows) only.

#[cfg(windows)]
pub fn free_space(path: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::FALSE;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free_bytes: u64 = 0;
    // SAFETY: `wide` is a valid null-terminated UTF-16 string; out params are valid pointers.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            &mut free_bytes as *mut u64,
            std::ptr::null_mut(),
        )
    };
    if ok == FALSE { None } else { Some(free_bytes) }
}

#[cfg(not(windows))]
pub fn free_space(_path: &std::path::Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_space_does_not_panic() {
        let _ = free_space(std::path::Path::new("C:\\"));
        let _ = free_space(std::path::Path::new("/"));
    }
}
