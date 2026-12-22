//! Color palette (UI spec §5 / `docs/design-system.md`). Mirrors the Android Material 3 Expressive
//! tokens for cross-platform parity. All colors pass WCAG AA `>= 4.5:1` in their intended pairings.

use crate::state::app_state::ThemeMode;
use iced::Color;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub background: Color,
    pub surface_low: Color,
    pub surface: Color,
    pub surface_high: Color,
    pub surface_highest: Color,
    pub primary: Color,
    pub on_primary: Color,
    pub primary_container: Color,
    pub on_primary_container: Color,
    pub secondary: Color,
    pub on_surface: Color,
    pub on_surface_variant: Color,
    pub outline_variant: Color,
    pub complete: Color,
    pub downloading: Color,
    pub streaming: Color,
    pub warning: Color,
    pub error: Color,
    pub piece_missing: Color,
    pub piece_priority: Color,
    pub piece_downloading: Color,
    pub piece_complete: Color,
}

fn hex(s: &str) -> Color {
    let s = s.trim_start_matches('#');
    let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(0);
    let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(0);
    let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(0);
    Color::from_rgb8(r, g, b)
}

pub fn palette(mode: ThemeMode) -> Palette {
    match mode {
        ThemeMode::Light => light(),
        ThemeMode::Dark | ThemeMode::System => dark(),
        ThemeMode::Amoled => amoled(),
    }
}

fn light() -> Palette {
    Palette {
        background: hex("#F6F8F9"),
        surface_low: hex("#EEF2F4"),
        surface: hex("#E7ECEF"),
        surface_high: hex("#DFE6EA"),
        surface_highest: hex("#D7E0E5"),
        primary: hex("#006572"),
        on_primary: hex("#FFFFFF"),
        primary_container: hex("#B2ECF7"),
        on_primary_container: hex("#001F24"),
        secondary: hex("#4A6267"),
        on_surface: hex("#171C1E"),
        on_surface_variant: hex("#424C51"),
        outline_variant: hex("#C3CDD2"),
        complete: hex("#1B6E3A"),
        downloading: hex("#006572"),
        streaming: hex("#0A5FA8"),
        warning: hex("#945800"),
        error: hex("#BA1A1A"),
        piece_missing: hex("#D9E1E5"),
        piece_priority: hex("#F59E0B"),
        piece_downloading: hex("#0284C7"),
        piece_complete: hex("#006572"),
    }
}

fn dark() -> Palette {
    Palette {
        background: hex("#0E1214"),
        surface_low: hex("#14191C"),
        surface: hex("#191F23"),
        surface_high: hex("#22292E"),
        surface_highest: hex("#2C353B"),
        primary: hex("#6CD2E2"),
        on_primary: hex("#00363E"),
        primary_container: hex("#004E58"),
        on_primary_container: hex("#B2ECF7"),
        secondary: hex("#B1CBD0"),
        on_surface: hex("#E1E6E9"),
        on_surface_variant: hex("#B3C0C6"),
        outline_variant: hex("#39444A"),
        complete: hex("#74DB94"),
        downloading: hex("#6CD2E2"),
        streaming: hex("#80BEFF"),
        warning: hex("#FFC166"),
        error: hex("#FFB4AB"),
        piece_missing: hex("#1F272C"),
        piece_priority: hex("#FBBF24"),
        piece_downloading: hex("#38BDF8"),
        piece_complete: hex("#4AD2C0"),
    }
}

fn amoled() -> Palette {
    Palette {
        background: hex("#000000"),
        surface_low: hex("#0A0D0F"),
        surface: hex("#111518"),
        surface_high: hex("#181D21"),
        surface_highest: hex("#22282D"),
        primary: hex("#6CD2E2"),
        on_primary: hex("#00363E"),
        primary_container: hex("#00434C"),
        on_primary_container: hex("#B2ECF7"),
        secondary: hex("#B1CBD0"),
        on_surface: hex("#E8EDF0"),
        on_surface_variant: hex("#A9B6BC"),
        outline_variant: hex("#2B3338"),
        complete: hex("#74DB94"),
        downloading: hex("#6CD2E2"),
        streaming: hex("#80BEFF"),
        warning: hex("#FFC166"),
        error: hex("#FFB4AB"),
        piece_missing: hex("#1F272C"),
        piece_priority: hex("#FBBF24"),
        piece_downloading: hex("#38BDF8"),
        piece_complete: hex("#4AD2C0"),
    }
}
