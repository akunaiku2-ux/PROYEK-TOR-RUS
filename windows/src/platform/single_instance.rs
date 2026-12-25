//! Win32 single-instance gate via a named mutex (UI spec §8.5).
//! The mutex is held for the lifetime of the primary process; a second launch detects the existing
//! owner and is expected to forward its args + exit (arg forwarding is handled in `main`).
//!
//! The three kernel32 entry points are declared directly (not via `windows-sys`) so this module is
//! immune to windows-sys type-layout changes across versions (HANDLE moved between `isize` and
//! pointer types over time).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::state::app_state::Message;

/// Endpoint file (inside the user-owned data dir) holding `port` + `token` lines.
pub const ENDPOINT_FILE: &str = "ipc-endpoint.txt";

/// Path of the IPC endpoint file for a given data directory.
pub fn endpoint_path(data_dir: &Path) -> PathBuf {
    data_dir.join(ENDPOINT_FILE)
}

fn random_token() -> String {
    use std::hash::{Hash, Hasher};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    nanos.hash(&mut hasher);
    std::process::id().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Primary instance: bind a loopback listener and publish `{port, token}` into
/// `<data_dir>/ipc-endpoint.txt`. Connections must prove the token before their
/// arguments are forwarded as app messages (§8.5 private loopback IPC).
pub fn spawn_listener(data_dir: &Path, tx: Sender<Message>) {
    let listener = match TcpListener::bind("127.0.0.1:0") {
        Ok(listener) => listener,
        Err(_) => return,
    };
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    if port == 0 {
        return;
    }
    let token = random_token();
    if std::fs::write(endpoint_path(data_dir), format!("{port}\n{token}\n")).is_err() {
        return;
    }
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                continue;
            };
            handle_connection(stream, &token, &tx);
        }
    });
}

fn handle_connection(mut stream: TcpStream, expected_token: &str, tx: &Sender<Message>) {
    let mut text = String::new();
    let _ = stream.read_to_string(&mut text);
    let mut lines = text.lines();
    if lines.next() != Some(expected_token) {
        return;
    }
    let _ = tx.send(Message::TrayOpen);
    for arg in lines {
        let arg = arg.trim();
        if arg.is_empty() {
            continue;
        }
        if arg.starts_with("magnet:?") {
            let _ = tx.send(Message::ClipboardText(arg.to_string()));
        } else {
            let _ = tx.send(Message::TorrentFileDropped(PathBuf::from(arg)));
        }
    }
}

/// Second instance: forward argv (magnet links / .torrent paths) to the primary
/// via the published loopback endpoint, then exit cleanly (§8.5).
pub fn forward_args(data_dir: &Path, args: &[String]) -> Result<(), String> {
    let text = std::fs::read_to_string(endpoint_path(data_dir)).map_err(|e| e.to_string())?;
    let mut lines = text.lines();
    let port_line = lines.next().ok_or("missing port")?;
    let port: u16 = port_line
        .trim()
        .parse()
        .map_err(|_| "bad port".to_string())?;
    let token = lines.next().ok_or("missing token")?;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    writeln!(stream, "{token}").map_err(|e| e.to_string())?;
    for arg in args {
        writeln!(stream, "{arg}").map_err(|e| e.to_string())?;
    }
    Ok(())
}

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
    use std::time::Duration;

    #[test]
    fn primary_acquires_mutex() {
        // In a fresh process the mutex is free, so we become primary.
        assert!(SingleInstance::acquire().is_some());
    }

    #[test]
    fn ipc_roundtrip_forwards_args_to_primary() {
        let dir = std::env::temp_dir().join(format!("alirin-ipc-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_listener(&dir, tx);
        let args = vec![
            "magnet:?xt=urn:btih:abc123".to_string(),
            "C:/x/movie.torrent".to_string(),
        ];
        forward_args(&dir, &args).expect("forward to loopback listener");
        let first = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("primary should raise its window");
        assert!(matches!(first, Message::TrayOpen));
        let magnet = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("magnet arg forwarded");
        assert!(
            matches!(&magnet, Message::ClipboardText(text) if text.starts_with("magnet:?")),
            "unexpected magnet message: {magnet:?}"
        );
        let dropped = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("torrent path forwarded");
        assert!(
            matches!(
                &dropped,
                Message::TorrentFileDropped(path)
                    if path.ends_with("movie.torrent")
            ),
            "unexpected drop message: {dropped:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ipc_rejects_wrong_token() {
        let dir = std::env::temp_dir().join(format!("alirin-ipc-bad-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_listener(&dir, tx);
        let endpoint = std::fs::read_to_string(endpoint_path(&dir)).expect("endpoint written");
        let port: u16 = endpoint
            .lines()
            .next()
            .expect("port line")
            .trim()
            .parse()
            .expect("port parses");
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        writeln!(stream, "deadbeefdeadbeef").expect("write bad token");
        drop(stream);
        assert!(
            rx.recv_timeout(Duration::from_millis(400)).is_err(),
            "wrong token must not reach the primary"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
