//! Theme helpers for the Windows UI.

pub mod palette;

use crate::state::app_state::ThemeMode;
use iced::Theme;
use palette::Palette;

/// Map our [`ThemeMode`] to an `iced::Theme` base, then layer our semantic palette on top in views.
pub fn base_theme(mode: ThemeMode) -> Theme {
    match mode {
        ThemeMode::Light => Theme::Light,
        ThemeMode::Dark | ThemeMode::System | ThemeMode::Amoled => Theme::Dark,
    }
}

pub fn palette(mode: ThemeMode) -> Palette {
    palette::palette(mode)
}
