//! System tray (UI spec §8.5). cfg(windows) — `tray-icon` 0.20 + `muda` menus.
//! Menu clicks are forwarded into the app via a std `mpsc::Sender<Message>`; the iced update loop
//! drains that channel on every `Message::Tick` (see `ui::shell`).

use crate::state::app_state::Message;

#[cfg(windows)]
pub fn spawn_tray(tx: std::sync::mpsc::Sender<Message>) -> Result<(), String> {
    use tray_icon::menu::{IsMenuItem, Menu, MenuEvent, MenuItem};
    use tray_icon::{Icon, TrayIconBuilder};

    let menu = Menu::new();
    let open = MenuItem::with_id("open", "Open", true, None);
    let add = MenuItem::with_id("add", "Add from clipboard", true, None);
    let pause = MenuItem::with_id("pause", "Pause All", true, None);
    let resume = MenuItem::with_id("resume", "Resume All", true, None);
    let quit = MenuItem::with_id("quit", "Quit", true, None);
    for item in [
        &open as &dyn IsMenuItem,
        &add,
        &pause,
        &resume,
        &quit,
    ] {
        menu.append(item).map_err(|e| e.to_string())?;
    }

    let (rgba, w, h) = tray_icon_rgba();
    let icon = Icon::from_rgba(rgba, w, h).map_err(|e| e.to_string())?;

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Alirin")
        .with_icon(icon)
        .build()
        .map_err(|e| e.to_string())?;

    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let msg = match event.id().as_ref() {
            "open" => Message::TrayOpen,
            "add" => Message::ClipboardPaste,
            "pause" => Message::PauseAll,
            "resume" => Message::ResumeAll,
            "quit" => Message::TrayQuit,
            _ => Message::NoOp,
        };
        let _ = tx.send(msg);
    }));

    // Keep the tray icon alive for the process lifetime.
    std::mem::forget(tray);
    Ok(())
}

/// 32x32 RGBA disc icon matching the app icon (teal disc, transparent corners).
#[cfg(windows)]
fn tray_icon_rgba() -> (Vec<u8>, u32, u32) {
    let w = 32u32;
    let h = 32u32;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - 15.5;
            let dy = y as f32 - 15.5;
            let d = (dx * dx + dy * dy).sqrt();
            let (r, g, b, a) = if d < 14.0 {
                (0x00u8, 0x65, 0x72, 0xFF)
            } else {
                (0, 0, 0, 0)
            };
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    (rgba, w, h)
}

#[cfg(not(windows))]
pub fn spawn_tray(_tx: std::sync::mpsc::Sender<Message>) -> Result<(), String> {
    Ok(())
}
