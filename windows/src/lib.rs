//! Alirin — native torrent, magnet & streaming client for Windows.
//!
//! 100% Pure Rust (ADR-0100): no HTML/JS/CSS anywhere in this workspace, no webview, no bundled
//! codec DLL (ADR-0101). The engine (`torrent-core`, AGENT-CORE) is consumed in-process.

pub mod platform;
pub mod state;
pub mod theme;
pub mod ui;

pub const APP_NAME: &str = "Alirin";
pub const APP_ID: &str = "id.alirin.torrent";

/// Application version (windows/Cargo.toml).
pub fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Panic-safe stdout write. Release builds use `windows_subsystem = "windows"` where std handles
/// may be absent — a failed write must never abort the app.
pub fn print_line(line: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{line}");
}

/// Panic-safe stderr write (see [`print_line`]).
pub fn eprint_line(line: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "{line}");
}

#[cfg(test)]
mod tests {
    #[test]
    fn brand_constants_match_issue2() {
        assert_eq!(crate::APP_NAME, "Alirin");
        assert_eq!(crate::APP_ID, "id.alirin.torrent");
        assert_eq!(crate::app_version(), "1.0.0");
    }
}
