//! Win32 single-instance gate via a named mutex (UI spec §8.5).
//! The mutex is held for the lifetime of the primary process; a second launch detects the existing
//! owner and is expected to forward its args + exit (arg forwarding is handled in `main`).
//!
//! The three kernel32 entry points are declared directly (not via `windows-sys`) so this module is
//! immune to windows-sys type-layout changes across versions (HANDLE moved between `isize` and
//! pointer types over time).

pub const MUTEX_NAME: &str = "Alirin.SingleInstance.v1";

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;

    use super::MUTEX_NAME;

    /// (HANDLE, BOOL, LPCWSTR) — declared with concrete FFI types on purpose.
    #[allow(non_snake_case)]
    mod ffi {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            pub fn CreateMutexW(
                lp_mutex_attributes: *const core::ffi::c_void,
                b_initial_owner: i32,
                lp_name: *const u16,
            ) -> *mut core::ffi::c_void;
            pub fn GetLastError() -> u32;
            pub fn ReleaseMutex(h_mutex: *mut core::ffi::c_void) -> i32;
        }
    }

    const ERROR_ALREADY_EXISTS: u32 = 183;

    /// RAII holder for the single-instance mutex.
    pub struct SingleInstance {
        handle: *mut core::ffi::c_void,
    }

    // SAFETY: the raw handle is only passed back to the owning process's kernel32 calls.
    unsafe impl Send for SingleInstance {}

    impl SingleInstance {
        /// Returns `Some` if this process became the primary instance, `None` if another instance
        /// already owns the mutex (or creation failed).
        pub fn acquire() -> Option<SingleInstance> {
            let wide: Vec<u16> = std::ffi::OsStr::new(MUTEX_NAME)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            // SAFETY: `wide` is a valid null-terminated UTF-16 string.
            let handle = unsafe { ffi::CreateMutexW(core::ptr::null(), 0, wide.as_ptr()) };
            if handle.is_null() {
                return None;
            }
            // SAFETY: GetLastError is thread-local and has no preconditions.
            let last = unsafe { ffi::GetLastError() };
            if last == ERROR_ALREADY_EXISTS {
                // SAFETY: handle is a valid mutex handle we just obtained.
                unsafe {
                    let _ = ffi::ReleaseMutex(handle);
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
                let _ = ffi::ReleaseMutex(self.handle);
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
