//! RSS auto-download rules (UI §8.2). Feeds arrive with the engine session; the screen
//! provides the rule surface and honest empty states.

use iced::widget::{Element, button, column, container, row, text};
use iced::{Alignment::Center, Fill, Theme};

use crate::state::app_state::{AppState, Message};
use crate::state::i18n::{TextKey, t};
use crate::theme::palette::Palette;
use crate::ui;

pub fn view<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    column![
        row![
            text(t(state.lang, TextKey::RssFeeds))
                .size(18)
                .color(pal.on_surface),
            iced::widget::space().width(Fill),
            button(
                text(t(state.lang, TextKey::AddFeed))
                    .size(13)
                    .color(pal.on_primary)
            )
            .on_press(Message::NoOp)
            .padding(ui::pad_inset(8.0, 16.0))
            .style(button::primary),
        ]
        .align_y(Center),
        ui::vspace(16.0),
        container(
            column![
                ui::body(t(state.lang, TextKey::EmptyTitle), pal),
                ui::vspace(6.0),
                ui::label(t(state.lang, TextKey::EmptySubtitle), pal),
            ]
            .spacing(0),
        )
        .padding(32)
        .width(Fill)
        .style(move |_t: &Theme| ui::surface(pal, ui::RADIUS_MD)),
    ]
    .spacing(0)
    .into()
}
