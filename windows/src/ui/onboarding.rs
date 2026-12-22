//! First-run onboarding: Welcome → Mode → Permissions → done (UI spec §8.1).

use iced::widget::{button, column, container, row, text};
use iced::{Element, Alignment::Center, Fill, Length, Theme};

use crate::state::app_state::{AppState, LANG_CHOICES, Message};
use crate::state::i18n::{TextKey, t};
use crate::theme::palette::Palette;
use crate::ui;

pub fn view<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let page = match state.onboard_page {
        0 => welcome_page(state, pal),
        1 => mode_page(state, pal),
        _ => permissions_page(state, pal),
    };

    let lang_row = row![
        iced::widget::pick_list(LANG_CHOICES, Some(state.settings.lang), Message::SetLang)
            .width(Length::Fixed(190.0)),
    ]
    .align_y(Center);

    let nav = row![
        if state.onboard_page > 0 {
            button(text(t(state.lang, TextKey::Cancel)).color(pal.on_surface))
                .on_press(Message::OnboardBack)
                .padding(ui::pad_inset(8.0, 16.0))
        } else {
            button(text(t(state.lang, TextKey::Cancel)).color(pal.on_surface))
                .padding(ui::pad_inset(8.0, 16.0))
        },
        iced::widget::space().width(Fill),
        if state.onboard_page >= 2 {
            button(text(t(state.lang, TextKey::Confirm)).color(pal.on_primary))
                .on_press(Message::OnboardNext)
                .padding(ui::pad_inset(8.0, 16.0))
                .style(button::primary)
        } else {
            button(text(t(state.lang, TextKey::Confirm)).color(pal.on_primary))
                .on_press(Message::OnboardNext)
                .padding(ui::pad_inset(8.0, 16.0))
                .style(button::primary)
        },
    ]
    .align_y(Center);

    container(
        column![
            lang_row,
            ui::vspace(24.0),
            page,
            ui::vspace(24.0),
            ui::divider(),
            ui::vspace(12.0),
            nav,
        ]
        .max_width(560)
        .spacing(0),
    )
    .padding(32)
    .width(Fill)
    .height(Fill)
    .style(move |_t: &Theme| ui::flat())
    .into()
}

fn welcome_page<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    column![
        text(t(state.lang, TextKey::OnboardingWelcome))
            .size(28)
            .color(pal.on_surface),
        ui::vspace(12.0),
        text(t(state.lang, TextKey::AppName))
            .size(20)
            .color(pal.primary),
        ui::vspace(8.0),
        ui::body(t(state.lang, TextKey::Tagline), pal),
        ui::vspace(16.0),
        ui::label(format!("{} · {}", crate::APP_ID, crate::app_version()), pal),
    ]
    .spacing(0)
    .into()
}

fn mode_page<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    column![
        text(t(state.lang, TextKey::OnboardingMode))
            .size(22)
            .color(pal.on_surface),
        ui::vspace(16.0),
        mode_card(
            t(state.lang, TextKey::ModeStreamOnly),
            t(state.lang, TextKey::StreamNow),
            pal,
        ),
        ui::vspace(8.0),
        mode_card(
            t(state.lang, TextKey::ModeDownloadKeep),
            t(state.lang, TextKey::StartDownload),
            pal,
        ),
    ]
    .spacing(0)
    .into()
}

fn mode_card<'a>(
    title: &'static str,
    subtitle: &'static str,
    pal: Palette,
) -> Element<'a, Message> {
    container(column![ui::body(title, pal), ui::label(subtitle, pal)].spacing(4))
        .padding(16)
        .width(Fill)
        .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_MD))
        .into()
}

fn permissions_page<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    column![
        text(t(state.lang, TextKey::OnboardingPermissions))
            .size(22)
            .color(pal.on_surface),
        ui::vspace(16.0),
        perm_row(
            t(state.lang, TextKey::PermNotifications),
            TextKey::Optional,
            state,
            pal
        ),
        perm_row(
            t(state.lang, TextKey::PermStorage),
            TextKey::Granted,
            state,
            pal
        ),
        perm_row(
            t(state.lang, TextKey::PermBattery),
            TextKey::Optional,
            state,
            pal
        ),
    ]
    .spacing(0)
    .into()
}

fn perm_row<'a>(
    name: &'static str,
    status_key: TextKey,
    state: &'a AppState,
    pal: Palette,
) -> Element<'a, Message> {
    let status = t(state.lang, status_key);
    let (fg, bg) = match status_key {
        TextKey::Granted => (pal.on_primary, pal.primary),
        _ => (pal.on_surface_variant, pal.surface_highest),
    };
    container(
        row![
            ui::body(name, pal),
            iced::widget::space().width(Fill),
            ui::badge(status, fg, bg),
        ]
        .align_y(Center),
    )
    .padding(14)
    .width(Fill)
    .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_SM))
    .into()
}
