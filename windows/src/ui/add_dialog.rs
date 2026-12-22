//! Add Torrent dialog: Magnet / .torrent file / HTTP URL tabs, Stream-Only options,
//! advanced settings preview (UI §8.2). Rendered as a modal layer over the shell.

use iced::widget::{button, checkbox, column, container, row, text, text_input, toggler};
use iced::{Alignment::Center, Element, Fill, Length, Theme};

use crate::state::app_state::{AddTab, AppState, Message};
use crate::state::i18n::{TextKey, t};
use crate::theme::palette::Palette;
use crate::ui;

pub fn view<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let card = container(dialog_body(state, pal))
        .padding(24)
        .width(Length::Fixed(620.0))
        .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_LG));

    container(
        container(card)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill),
    )
    .width(Fill)
    .height(Fill)
    .style(move |_t: &Theme| container::Style {
        text_color: None,
        background: Some(iced::Background::Color(iced::Color {
            a: 0.55,
            ..pal.background
        })),
        border: iced::Border {
            color: iced::Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        shadow: iced::Shadow {
            color: iced::Color::TRANSPARENT,
            offset: iced::Vector::new(0.0, 0.0),
            blur_radius: 0.0,
        },
        snap: false,
    })
    .into()
}

fn dialog_body<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let title = text(t(state.lang, TextKey::AddTorrent))
        .size(20)
        .color(pal.on_surface);

    // Tab row.
    let tabs = [
        (AddTab::Magnet, TextKey::TabMagnet),
        (AddTab::Torrent, TextKey::TabTorrent),
        (AddTab::Http, TextKey::TabHttp),
    ];
    let mut tab_row = row![].spacing(6);
    for (tab, key) in tabs {
        let selected = state.add.tab == tab;
        let (fg, bg) = if selected {
            (pal.on_primary, pal.primary)
        } else {
            (pal.on_surface_variant, pal.surface_highest)
        };
        tab_row = tab_row.push(
            button(text(t(state.lang, key)).size(13).color(fg))
                .on_press(Message::AddTabChanged(tab))
                .padding(ui::pad_inset(6.0, 14.0))
                .style(move |_t: &Theme, _s: iced::widget::button::Status| {
                    iced::widget::button::Style {
                        background: Some(iced::Background::Color(bg)),
                        text_color: fg,
                        border: iced::Border {
                            color: bg,
                            width: 0.0,
                            radius: ui::RADIUS_SM.into(),
                        },
                        shadow: iced::Shadow {
                            color: iced::Color::TRANSPARENT,
                            offset: iced::Vector::new(0.0, 0.0),
                            blur_radius: 0.0,
                        },
                        snap: false,
                    }
                }),
        );
    }

    let source: Element<'_, Message> = match state.add.tab {
        AddTab::Magnet => text_input("magnet:?xt=urn:btih:…", &state.add.magnet)
            .on_input(Message::MagnetChanged)
            .on_submit(Message::SubmitAdd)
            .padding(10)
            .width(Fill)
            .into(),
        AddTab::Torrent => row![
            text_input("path/to/file.torrent", &state.add.file_path)
                .on_input(|_| Message::NoOp)
                .padding(10)
                .width(Fill),
            button(
                text(t(state.lang, TextKey::OpenTorrent))
                    .size(13)
                    .color(pal.on_primary)
            )
            .on_press(Message::PickFile)
            .padding(ui::pad_inset(8.0, 14.0))
            .style(button::primary),
        ]
        .spacing(8)
        .align_y(Center)
        .into(),
        AddTab::Http => text_input("https://…/file.torrent", &state.add.url)
            .on_input(Message::UrlChanged)
            .on_submit(Message::SubmitAdd)
            .padding(10)
            .width(Fill)
            .into(),
    };

    let options = column![
        toggler(state.add.mode_stream_only)
            .label(t(state.lang, TextKey::ModeStreamOnly))
            .on_toggle(Message::ToggleStreamOnly),
        toggler(state.add.no_seed)
            .label(t(state.lang, TextKey::NoSeed))
            .on_toggle(Message::ToggleNoSeed),
        toggler(state.add.sequential)
            .label(t(state.lang, TextKey::Sequential))
            .on_toggle(Message::ToggleSequential),
    ]
    .spacing(8);

    let advanced = container(
        column![
            ui::label(t(state.lang, TextKey::DiskSelected), pal),
            ui::body(
                format!(
                    "{} — {}",
                    t(state.lang, TextKey::DiskFree),
                    crate::state::format::format_bytes(state.status.free_space)
                ),
                pal,
            ),
            ui::vspace(4.0),
            checkbox(false).label(t(state.lang, TextKey::SelectVideoOnly)),
        ]
        .spacing(4),
    )
    .padding(12)
    .width(Fill)
    .style(move |_t: &Theme| ui::surface(pal, ui::RADIUS_SM));

    let buttons = row![
        button(text(t(state.lang, TextKey::Cancel)).color(pal.on_surface))
            .on_press(Message::ToggleAddDialog(false))
            .padding(ui::pad_inset(8.0, 18.0)),
        iced::widget::space().width(Fill),
        button(text(t(state.lang, TextKey::AddTorrent)).color(pal.on_primary))
            .on_press(Message::SubmitAdd)
            .padding(ui::pad_inset(8.0, 18.0))
            .style(button::primary),
    ]
    .align_y(Center);

    column![
        row![
            title,
            iced::widget::space().width(Fill),
            button("×")
                .on_press(Message::ToggleAddDialog(false))
                .padding(ui::pad_inset(2.0, 10.0)),
        ]
        .align_y(Center),
        ui::vspace(12.0),
        tab_row,
        ui::vspace(12.0),
        source,
        ui::vspace(12.0),
        options,
        ui::vspace(12.0),
        advanced,
        ui::vspace(16.0),
        buttons,
    ]
    .spacing(0)
    .into()
}
