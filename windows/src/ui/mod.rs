//! Windows UI (iced 0.14). Pure Rust, no HTML/JS/CSS (UI-HC-08).
//!
//! Every screen is a pure `view(&AppState) -> Element<Message>` function styled from the shared
//! design-system palette (`docs/design-system.md`), so Windows matches the Android app.

pub mod add_dialog;
pub mod cleaner;
pub mod detail_panel;
pub mod home;
pub mod library;
pub mod network;
pub mod onboarding;
pub mod rss;
pub mod settings;
pub mod shell;

use crate::state::app_state::{AppState, Message, TorrentState};
use crate::theme::palette::Palette;
use iced::widget::{Element, container, text};
use iced::{Background, Border, Color, Length, Padding, Shadow, Vector};

// ---------------------------------------------------------------------------
// Design-system primitives (mirrors docs/design-system.md)
// ---------------------------------------------------------------------------

pub const RADIUS_SM: f32 = 8.0;
pub const RADIUS_MD: f32 = 12.0;
pub const RADIUS_LG: f32 = 20.0;

pub fn pad8() -> Padding {
    Padding {
        top: 8.0,
        right: 8.0,
        bottom: 8.0,
        left: 8.0,
    }
}

pub fn pad(v: f32) -> Padding {
    Padding {
        top: v,
        right: v,
        bottom: v,
        left: v,
    }
}

pub fn pad_inset(v: f32, h: f32) -> Padding {
    Padding {
        top: v,
        right: h,
        bottom: v,
        left: h,
    }
}

fn no_shadow() -> Shadow {
    Shadow {
        color: Color::TRANSPARENT,
        offset: Vector::new(0.0, 0.0),
        blur_radius: 0.0,
    }
}

/// Container style: plain surface card with a subtle outline.
pub fn surface(pal: Palette, radius: f32) -> container::Style {
    container::Style {
        text_color: Some(pal.on_surface),
        background: Some(Background::Color(pal.surface)),
        border: Border {
            color: pal.outline_variant,
            width: 1.0,
            radius: radius.into(),
        },
        shadow: no_shadow(),
        snap: false,
    }
}

/// Container style: raised card on `surface_low`.
pub fn card(pal: Palette, radius: f32) -> container::Style {
    container::Style {
        text_color: Some(pal.on_surface),
        background: Some(Background::Color(pal.surface_low)),
        border: Border {
            color: pal.outline_variant,
            width: 1.0,
            radius: radius.into(),
        },
        shadow: no_shadow(),
        snap: false,
    }
}

/// Container style: flat, transparent.
pub fn flat() -> container::Style {
    container::Style {
        text_color: None,
        background: None,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        shadow: no_shadow(),
        snap: false,
    }
}

/// Section heading.
pub fn h2<'a>(content: impl ToString, pal: Palette) -> Element<'a, Message> {
    text(content.to_string())
        .size(18)
        .color(pal.on_surface)
        .into()
}

/// Body text.
pub fn body<'a>(content: impl ToString, pal: Palette) -> Element<'a, Message> {
    text(content.to_string())
        .size(14)
        .color(pal.on_surface)
        .into()
}

/// Secondary/label text.
pub fn label<'a>(content: impl ToString, pal: Palette) -> Element<'a, Message> {
    text(content.to_string())
        .size(12)
        .color(pal.on_surface_variant)
        .into()
}

/// Small colored pill badge (state chips, permission badges, priority).
pub fn badge<'a>(content: impl ToString, fg: Color, bg: Color) -> Element<'a, Message> {
    container(text(content.to_string()).size(11).color(fg))
        .padding(pad_inset(3.0, 8.0))
        .style(move |_t: &iced::Theme| container::Style {
            text_color: Some(fg),
            background: Some(Background::Color(bg)),
            border: Border {
                color: bg,
                width: 0.0,
                radius: RADIUS_SM.into(),
            },
            shadow: no_shadow(),
            snap: false,
        })
        .into()
}

/// State badge for a torrent row.
pub fn state_badge(
    state: TorrentState,
    lang: crate::state::i18n::Lang,
    pal: Palette,
) -> Element<'static, Message> {
    use crate::state::i18n::{TextKey, t};
    match state {
        TorrentState::Downloading => badge(
            t(lang, TextKey::FilterDownloading),
            pal.on_primary,
            pal.primary,
        ),
        TorrentState::Streaming => badge(
            t(lang, TextKey::FilterStreaming),
            Color::WHITE,
            pal.streaming,
        ),
        TorrentState::Seeding => badge(t(lang, TextKey::FilterSeeding), Color::WHITE, pal.complete),
        TorrentState::Paused => badge(
            t(lang, TextKey::FilterPaused),
            pal.on_surface_variant,
            pal.surface_highest,
        ),
        TorrentState::Error => badge(t(lang, TextKey::StateError), Color::WHITE, pal.error),
        TorrentState::Checking => badge(t(lang, TextKey::StateChecking), Color::WHITE, pal.warning),
    }
}

/// Horizontal divider rule.
pub fn divider<'a>() -> Element<'a, Message> {
    iced::widget::rule::horizontal(1).into()
}

/// Tiny horizontal spacer.
pub fn hspace<'a>(w: f32) -> Element<'a, Message> {
    iced::widget::space().width(Length::Fixed(w)).into()
}

/// Tiny vertical spacer.
pub fn vspace<'a>(h: f32) -> Element<'a, Message> {
    iced::widget::space().height(Length::Fixed(h)).into()
}

/// Color for a piece-map state (0 missing, 1 priority, 2 downloading, 3 complete).
pub fn piece_color(state: u8, pal: Palette) -> Color {
    match state {
        1 => pal.piece_priority,
        2 => pal.piece_downloading,
        3 => pal.piece_complete,
        _ => pal.piece_missing,
    }
}

/// The palette in effect for the current app state.
pub fn palette_of(state: &AppState) -> Palette {
    crate::theme::palette(state.theme)
}
