//! Settings: appearance, player, limits, config export/import and about (UI §8.2).

use iced::widget::{button, column, container, pick_list, row, text, text_input, toggler};
use iced::{Alignment::Center, Element, Fill, Length, Theme};

use crate::state::app_state::{AppState, LANG_CHOICES, Message, THEME_CHOICES};
use crate::state::i18n::{TextKey, t};
use crate::theme::palette::Palette;
use crate::ui;

pub fn view<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    column![
        ui::h2(t(state.lang, TextKey::SettingsTitle), pal),
        ui::vspace(12.0),
        appearance(state, pal),
        ui::vspace(12.0),
        player(state, pal),
        ui::vspace(12.0),
        limits(state, pal),
        ui::vspace(12.0),
        config(state, pal),
        ui::vspace(12.0),
        about(state, pal),
    ]
    .spacing(0)
    .into()
}

fn appearance<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    container(
        column![
            ui::h2(t(state.lang, TextKey::Appearance), pal),
            ui::vspace(10.0),
            row![
                ui::body(t(state.lang, TextKey::Language), pal),
                iced::widget::space().width(Fill),
                pick_list(LANG_CHOICES, Some(state.settings.lang), Message::SetLang)
                    .width(Length::Fixed(190.0)),
            ]
            .align_y(Center),
            row![
                ui::body(t(state.lang, TextKey::ThemeLabel), pal),
                iced::widget::space().width(Fill),
                pick_list(THEME_CHOICES, Some(state.settings.theme), Message::SetTheme)
                    .width(Length::Fixed(190.0)),
            ]
            .align_y(Center),
            toggler(state.settings.amoled_black)
                .label(t(state.lang, TextKey::AmoledBlack))
                .on_toggle(Message::ToggleAmoled),
            toggler(state.settings.keep_screen_on)
                .label(t(state.lang, TextKey::KeepScreenOn))
                .on_toggle(Message::ToggleKeepScreenOn),
            toggler(state.settings.close_to_tray)
                .label(t(state.lang, TextKey::CloseToTray))
                .on_toggle(Message::ToggleCloseToTray),
            toggler(state.settings.dynamic_color).label(t(state.lang, TextKey::DynamicColor)),
        ]
        .spacing(10),
    )
    .padding(16)
    .width(Fill)
    .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_MD))
    .into()
}

fn player<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let detected = crate::platform::player::resolve_player(&state.settings.default_player);
    let status = match &detected {
        Some(p) => p.display().to_string(),
        None => t(state.lang, TextKey::NoPlayerFound).to_string(),
    };

    container(
        column![
            ui::h2(t(state.lang, TextKey::PlayerTitle), pal),
            ui::vspace(10.0),
            ui::label(t(state.lang, TextKey::ExternalPlayer), pal),
            row![
                text_input(
                    t(state.lang, TextKey::ChoosePlayer),
                    &state.settings.default_player
                )
                .on_input(Message::DefaultPlayerChanged)
                .padding(8)
                .width(Fill),
                button(text("…").color(pal.on_surface))
                    .on_press(Message::ChoosePlayer)
                    .padding(ui::pad_inset(8.0, 14.0)),
            ]
            .spacing(8)
            .align_y(Center),
            ui::vspace(6.0),
            ui::label(status, pal),
        ]
        .spacing(6),
    )
    .padding(16)
    .width(Fill)
    .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_MD))
    .into()
}

fn limits<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    container(
        column![
            ui::h2(t(state.lang, TextKey::NetworkSpeedCaps), pal),
            ui::vspace(10.0),
            ui::label(format!("↓ {} KiB/s", state.settings.global_dl_cap), pal),
            slider_row(state.settings.global_dl_cap, Message::GlobalDlCapChanged),
            ui::label(format!("↑ {} KiB/s", state.settings.global_ul_cap), pal),
            slider_row(state.settings.global_ul_cap, Message::GlobalUlCapChanged),
        ]
        .spacing(6),
    )
    .padding(16)
    .width(Fill)
    .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_MD))
    .into()
}

fn slider_row(cap: u64, msg: fn(u64) -> Message) -> Element<'static, Message> {
    iced::widget::slider(0.0..=10240.0, cap as f32, move |v| msg(v as u64)).into()
}

fn config<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    container(
        column![
            ui::h2(t(state.lang, TextKey::ConfigLabel), pal),
            ui::vspace(10.0),
            row![
                button(
                    text(t(state.lang, TextKey::ExportConfig))
                        .size(13)
                        .color(pal.on_primary)
                )
                .on_press(Message::ExportConfig)
                .padding(ui::pad_inset(8.0, 16.0))
                .style(button::primary),
                button(
                    text(t(state.lang, TextKey::ImportConfig))
                        .size(13)
                        .color(pal.on_surface)
                )
                .on_press(Message::ImportConfig)
                .padding(ui::pad_inset(8.0, 16.0)),
            ]
            .spacing(8),
        ]
        .spacing(6),
    )
    .padding(16)
    .width(Fill)
    .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_MD))
    .into()
}

fn about<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let mode = if state.portable {
        t(state.lang, TextKey::PortableMode)
    } else {
        t(state.lang, TextKey::Installed)
    };
    let self_check = if state.self_check_ok {
        t(state.lang, TextKey::SelfCheckOk)
    } else {
        t(state.lang, TextKey::SelfCheckFail)
    };

    container(
        column![
            ui::h2(t(state.lang, TextKey::About), pal),
            ui::vspace(10.0),
            info_row(t(state.lang, TextKey::Version), crate::app_version(), pal),
            info_row(t(state.lang, TextKey::PortableMode), mode, pal),
            info_row(t(state.lang, TextKey::Engine), &state.engine_version, pal),
            info_row(t(state.lang, TextKey::SelfCheckOk), self_check, pal),
        ]
        .spacing(6),
    )
    .padding(16)
    .width(Fill)
    .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_MD))
    .into()
}

fn info_row<'a>(name: &str, value: &str, pal: Palette) -> Element<'a, Message> {
    row![
        ui::label(name, pal),
        iced::widget::space().width(Fill),
        ui::body(value.to_string(), pal),
    ]
    .align_y(Center)
    .into()
}
