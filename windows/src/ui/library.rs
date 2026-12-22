//! Library: Continue Watching (Stream-Only cache) and Completed downloads (UI §8.2).

use iced::widget::{Element, button, column, container, row, text};
use iced::{Alignment::Center, Fill, Theme};

use crate::state::app_state::{AppState, Message};
use crate::state::format;
use crate::state::i18n::{TextKey, t};
use crate::theme::palette::Palette;
use crate::ui;

pub fn view<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let continuing: Vec<_> = state.torrents.iter().filter(|t| t.is_stream_only).collect();
    let completed: Vec<_> = state
        .torrents
        .iter()
        .filter(|t| !t.is_stream_only && t.total_bytes > 0 && t.verified_bytes >= t.total_bytes)
        .collect();

    column![
        section_header(t(state.lang, TextKey::LibraryContinue), pal),
        ui::vspace(8.0),
        if continuing.is_empty() {
            ui::label(t(state.lang, TextKey::EmptySubtitle), pal)
        } else {
            column(
                continuing
                    .into_iter()
                    .map(|t| library_row(t, true, state, pal))
                    .collect::<Vec<_>>(),
            )
            .spacing(8)
            .into()
        },
        ui::vspace(20.0),
        section_header(t(state.lang, TextKey::LibraryCompleted), pal),
        ui::vspace(8.0),
        if completed.is_empty() {
            ui::label(t(state.lang, TextKey::EmptySubtitle), pal)
        } else {
            column(
                completed
                    .into_iter()
                    .map(|t| library_row(t, false, state, pal))
                    .collect::<Vec<_>>(),
            )
            .spacing(8)
            .into()
        },
    ]
    .spacing(0)
    .into()
}

fn section_header<'a>(title: &'static str, pal: Palette) -> Element<'a, Message> {
    text(title).size(17).color(pal.on_surface).into()
}

fn library_row<'a>(
    t: &crate::state::app_state::TorrentRow,
    stream_only: bool,
    state: &'a AppState,
    pal: Palette,
) -> Element<'a, Message> {
    let actions: Element<'_, Message> = if stream_only {
        row![
            button(
                text(t_label(state, TextKey::StreamNow))
                    .size(12)
                    .color(pal.on_primary)
            )
            .on_press(Message::TogglePlay(t.id))
            .padding(ui::pad_inset(6.0, 12.0))
            .style(button::primary),
            button(
                text(t_label(state, TextKey::Keep))
                    .size(12)
                    .color(pal.on_surface)
            )
            .on_press(Message::KeepFile(t.id))
            .padding(ui::pad_inset(6.0, 12.0)),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    } else {
        row![
            button(
                text(t_label(state, TextKey::Play))
                    .size(12)
                    .color(pal.on_primary)
            )
            .on_press(Message::TogglePlay(t.id))
            .padding(ui::pad_inset(6.0, 12.0))
            .style(button::primary),
            button(
                text(t_label(state, TextKey::Delete))
                    .size(12)
                    .color(pal.error)
            )
            .on_press(Message::DeleteTorrent(t.id))
            .padding(ui::pad_inset(6.0, 12.0)),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    };

    container(
        column![
            row![
                text(t.name.clone()).size(14).color(pal.on_surface),
                iced::widget::space().width(Fill),
                ui::label(format::format_bytes(t.total_bytes), pal),
            ]
            .align_y(Center),
            ui::vspace(6.0),
            row![
                ui::label(format::format_percent(t.verified_bytes, t.total_bytes), pal),
                iced::widget::space().width(Fill),
                actions,
            ]
            .align_y(Center),
        ]
        .spacing(0),
    )
    .padding(12)
    .width(Fill)
    .style(move |_t: &Theme| ui::surface(pal, ui::RADIUS_MD))
    .into()
}

fn t_label(state: &AppState, key: TextKey) -> &'static str {
    t(state.lang, key)
}
