//! Alirin — Windows entry point (100% Pure Rust portable, ADR-0100/0101).
//!
//! CLI:
//!   Alirin --version     → print `Alirin v<ver> (pure-rust windows-x64)` (§8.5, CI smoke)
//!   Alirin --self-check  → verify paths, engine facade and EN/ID i18n parity; exit 0/1
//!   Alirin               → GUI (single-instance, tray on close)

// No black CMD window on normal launches (master prompt §8.6); CLI output still reaches
// inherited pipes/handles in CI, and `print_line` never panics on a missing std handle.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use alirin::platform;
use alirin::state::bridge::EngineBridge;
use alirin::state::i18n::{Lang, all_keys, t};
use alirin::state::portable;

fn main() -> iced::Result {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--version") {
        alirin::print_line(&format!(
            "Alirin v{} (pure-rust windows-x64)",
            alirin::app_version()
        ));
        return Ok(());
    }

    if args.iter().any(|a| a == "--self-check") {
        std::process::exit(self_check());
    }

    // Single-instance gate (UI spec §8.5): a second launch forwards its
    // magnet/.torrent arguments to the primary instance, then exits cleanly.
    let _single_instance = match platform::single_instance::SingleInstance::acquire() {
        Some(guard) => guard,
        None => {
            let paths = portable::resolve_current(alirin::APP_NAME);
            let args: Vec<String> = std::env::args().skip(1).collect();
            if platform::single_instance::forward_args(&paths.root_dir, &args).is_ok() {
                alirin::print_line(
                    "Alirin is already running — request forwarded to the running instance",
                );
            } else {
                alirin::eprint_line("Alirin is already running — exiting this instance");
            }
            return Ok(());
        }
    };

    // Tray menu -> app messages.
    let (tx, rx) = std::sync::mpsc::channel();
    if let Err(e) = platform::tray::spawn_tray(tx) {
        alirin::eprint_line(&format!("alirin: tray unavailable: {e}"));
    }

    let (ipc_tx, ipc_rx) = std::sync::mpsc::channel();
    alirin::ui::shell::run(Some(rx), Some(ipc_tx), Some(ipc_rx))
}

/// Headless self-check used by CI smoke tests and the Support screen parity check.
fn self_check() -> i32 {
    let mut failures = 0u32;

    // 1. Portable path resolution + directory creation.
    let paths = portable::resolve_current(alirin::APP_NAME);
    match portable::ensure_dirs(&paths) {
        Ok(()) => alirin::print_line(&format!(
            "[ok] app dirs ready (portable={})",
            paths.is_portable
        )),
        Err(e) => {
            alirin::print_line(&format!("[fail] app dirs: {e}"));
            failures += 1;
        }
    }

    // 2. Live engine self-check (real torrent-core probes, never a mock): SQLite linked
    // and writable, data dir writable, loopback bindable, engine ready.
    match EngineBridge::new(&paths.db_dir) {
        Ok(b) => {
            // engine_ready only counts a running session, so start before reporting.
            if let Err(e) = b.start() {
                alirin::print_line(&format!("[fail] engine start: {e}"));
                failures += 1;
            }
            let r = b.report();
            if r.ok() {
                alirin::print_line(&format!(
                    "[ok] engine self-check: {} (sqlite {} ok={} writable={} loopback={} ready={})",
                    r.engine_version,
                    r.sqlite_version,
                    r.sqlite_ok,
                    r.data_dir_writable,
                    r.loopback_ok,
                    r.engine_ready
                ));
            } else {
                alirin::print_line(&format!(
                    "[fail] engine self-check: {} (sqlite ok={} writable={} loopback={} ready={})",
                    r.engine_version,
                    r.sqlite_ok,
                    r.data_dir_writable,
                    r.loopback_ok,
                    r.engine_ready
                ));
                failures += 1;
            }
        }
        Err(e) => {
            alirin::print_line(&format!("[fail] engine facade: {e}"));
            failures += 1;
        }
    }

    // 3. Loopback bind (the streaming server binds 127.0.0.1 only; §8.5 self-check).
    match std::net::TcpListener::bind("127.0.0.1:0") {
        Ok(listener) => {
            let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
            alirin::print_line(&format!("[ok] loopback bind: 127.0.0.1:{port}"));
        }
        Err(e) => {
            alirin::print_line(&format!("[fail] loopback bind: {e}"));
            failures += 1;
        }
    }

    // 4. EN/ID i18n parity: every key must resolve to non-empty text in both languages.
    let mut missing = 0u32;
    for &key in all_keys() {
        if t(Lang::En, key).is_empty() || t(Lang::Id, key).is_empty() {
            missing += 1;
        }
    }
    if missing == 0 {
        alirin::print_line(&format!(
            "[ok] i18n parity: {} keys EN/ID",
            all_keys().len()
        ));
    } else {
        alirin::print_line(&format!(
            "[fail] i18n parity: {missing} keys missing a translation"
        ));
        failures += 1;
    }

    // 5. Brand constants.
    if alirin::APP_NAME == "Alirin" && alirin::APP_ID == "id.alirin.torrent" {
        alirin::print_line(&format!(
            "[ok] brand: {} ({})",
            alirin::APP_NAME,
            alirin::APP_ID
        ));
    } else {
        alirin::print_line("[fail] brand constants");
        failures += 1;
    }

    if failures == 0 {
        alirin::print_line("SELF-CHECK OK");
        0
    } else {
        alirin::print_line(&format!("SELF-CHECK FAILED ({failures} checks)"));
        1
    }
}
