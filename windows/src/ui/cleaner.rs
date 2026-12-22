//! Storage Cleaner: real on-disk category sizes and reclaim estimate (UI §8.2).

use iced::widget::{button, column, container, row, text};
use iced::{Alignment::Center, Element, Fill, Theme};

use crate::state::app_state::{AppState, Message};
use crate::state::format;
use crate::state::i18n::{TextKey, t};
use crate::theme::palette::Palette;
use crate::ui;

pub fn view<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let total: u64 = state.cleaner.categories.iter().map(|(_, s)| s).sum();

    let scan_btn = if state.cleaner.scanning {
        button(
            text(t(state.lang, TextKey::Scanning))
                .size(13)
                .color(pal.on_surface_variant),
        )
        .padding(ui::pad_inset(8.0, 16.0))
    } else {
        button(
            text(t(state.lang, TextKey::Scan))
                .size(13)
                .color(pal.on_primary),
        )
        .on_press(Message::ScanCleaner)
        .padding(ui::pad_inset(8.0, 16.0))
        .style(button::primary)
    };

    let mut rows = column![].spacing(8);
    for (name, size) in &state.cleaner.categories {
        rows = rows.push(
            container(
                row![
                    ui::body(name.clone(), pal),
                    iced::widget::space().width(Fill),
                    ui::body(format::format_bytes(*size), pal),
                ]
                .align_y(Center),
            )
            .padding(12)
            .width(Fill)
            .style(move |_t: &Theme| ui::surface(pal, ui::RADIUS_SM)),
        );
    }

    column![
        row![
            text(t(state.lang, TextKey::CleanerTitle))
                .size(18)
                .color(pal.on_surface),
            iced::widget::space().width(Fill),
            scan_btn,
        ]
        .align_y(Center),
        ui::vspace(16.0),
        rows,
        ui::vspace(16.0),
        ui::divider(),
        ui::vspace(8.0),
        row![
            ui::body(t(state.lang, TextKey::Total), pal),
            iced::widget::space().width(Fill),
            text(format::format_bytes(total))
                .size(16)
                .color(pal.primary),
        ]
        .align_y(Center),
    ]
    .spacing(0)
    .into()
}
