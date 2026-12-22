//! Win32 single-instance gate via a named mutex (UI spec §8.5).
//! The mutex is held for the lifetime of the primary process; a second launch detects the existing
//! owner and is expected to forward its args + exit (arg forwarding is handled in `main`).

pub const MUTEX_NAME: &str = "Alirin.SingleInstance.v1";

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
    use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex};

    use super::MUTEX_NAME;

    /// RAII holder for the single-instance mutex.
    pub struct SingleInstance {
        handle: HANDLE,
    }

    impl SingleInstance {
        /// Returns `Some` if this process became the primary instance, `None` if another instance
        /// already owns the mutex (or creation failed).
        pub fn acquire() -> Option<SingleInstance> {
            let wide: Vec<u16> = std::ffi::OsStr::new(MUTEX_NAME)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            // SAFETY: `wide` is a valid null-terminated UTF-16 string; both out params are valid.
            let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
            // HANDLE is an opaque pointer/isize depending on windows-sys version — compare
            // against the zeroed value so this compiles either way.
            // SAFETY: all-zero is a valid (null) bit pattern for HANDLE.
            let null_handle: HANDLE = unsafe { std::mem::zeroed() };
            if handle == null_handle {
                return None;
            }
            // SAFETY: GetLastError is thread-local and has no preconditions.
            let last = unsafe { GetLastError() };
            if last == ERROR_ALREADY_EXISTS {
                unsafe {
                    let _ = ReleaseMutex(handle);
                }
                None
            } else {
                Some(SingleInstance { handle })
            }
        }
    }

    impl Drop for SingleInstance {
        fn drop(&mut self) {
            // SAFETY: handle is owned by this instance and still open.
            unsafe {
                let _ = ReleaseMutex(self.handle);
            }
        }
    }
}

#[cfg(windows)]
pub use imp::SingleInstance;

#[cfg(not(windows))]
pub struct SingleInstance;

#[cfg(not(windows))]
impl SingleInstance {
    pub fn acquire() -> Option<SingleInstance> {
        Some(SingleInstance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_acquires_mutex() {
        // In a fresh process the mutex is free, so we become primary.
        assert!(SingleInstance::acquire().is_some());
    }
}
