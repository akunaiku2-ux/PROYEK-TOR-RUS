//! Home: torrent list with filter chips, per-row actions and empty/loading states (UI §8.2).

use iced::widget::{button, column, container, progress_bar, row, text};
use iced::{Alignment::Center, Element, Fill, Theme};

use crate::state::app_state::{AppState, BannerKind, Filter, Message, TorrentRow, TorrentState};
use crate::state::format;
use crate::state::i18n::{TextKey, t};
use crate::theme::palette::Palette;
use crate::ui;

pub fn view<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let chips = filter_chips(state, pal);

    let rows = state.visible_torrents();
    let list: Element<'_, Message> = if rows.is_empty() {
        empty_state(state, pal)
    } else {
        column(
            rows.into_iter()
                .map(|t| torrent_row(t, state, pal))
                .collect::<Vec<_>>(),
        )
        .spacing(8)
        .into()
    };

    let banner: Element<'_, Message> = match state.banner() {
        Some(kind) => banner_view(state, pal, kind),
        None => ui::vspace(0.0),
    };

    column![chips, ui::vspace(4.0), banner, list]
        .spacing(0)
        .into()
}

fn filter_chips<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let labels = [
        (Filter::All, TextKey::FilterAll),
        (Filter::Downloading, TextKey::FilterDownloading),
        (Filter::Streaming, TextKey::FilterStreaming),
        (Filter::Seeding, TextKey::FilterSeeding),
        (Filter::Paused, TextKey::FilterPaused),
        (Filter::Http, TextKey::FilterHttp),
    ];
    let mut chips = row![].spacing(6).align_y(Center);
    for (filter, key) in labels {
        let selected = state.filter == filter;
        let label = t(state.lang, key);
        let (fg, bg) = if selected {
            (pal.on_primary, pal.primary)
        } else {
            (pal.on_surface_variant, pal.surface_highest)
        };
        chips = chips.push(
            button(text(label).size(12).color(fg))
                .on_press(Message::SetFilter(filter))
                .padding(ui::pad_inset(6.0, 12.0))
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
    chips = chips.push(iced::widget::space().width(Fill));
    let sort_label = format!(
        "{}: {}",
        t(state.lang, TextKey::SortLabel),
        t(state.lang, state.sort.label_key())
    );
    chips = chips.push(
        button(text(sort_label).size(12).color(pal.on_surface_variant))
            .on_press(Message::CycleSort)
            .padding(ui::pad_inset(6.0, 12.0)),
    );
    chips.into()
}

fn banner_view<'a>(state: &'a AppState, pal: Palette, kind: BannerKind) -> Element<'a, Message> {
    let (key, accent) = match kind {
        BannerKind::Error => (TextKey::StateError, pal.error),
        BannerKind::NoPeers => (TextKey::NoPeersYet, pal.warning),
    };
    container(text(t(state.lang, key)).size(13).color(accent))
        .padding(ui::pad_inset(8.0, 12.0))
        .width(Fill)
        .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_SM))
        .into()
}

fn empty_state<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    container(
        column![
            text(t(state.lang, TextKey::EmptyTitle))
                .size(18)
                .color(pal.on_surface),
            ui::vspace(6.0),
            ui::label(t(state.lang, TextKey::EmptySubtitle), pal),
            ui::vspace(16.0),
            button(text(t(state.lang, TextKey::PasteMagnet)).color(pal.on_primary),)
                .on_press(Message::ClipboardPaste)
                .padding(ui::pad_inset(8.0, 16.0))
                .style(button::primary),
        ]
        .align_x(Center),
    )
    .padding(48)
    .width(Fill)
    .style(move |_t: &Theme| ui::flat())
    .into()
}

fn torrent_row<'a>(t: &TorrentRow, state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let selected = state.selected_id == Some(t.id);
    let percent = (t.percent() * 100.0) as f32;

    let progress = progress_bar(0.0..=100.0, percent).style({
        let bar = match t.state {
            TorrentState::Seeding => pal.complete,
            TorrentState::Streaming => pal.streaming,
            TorrentState::Paused => pal.surface_highest,
            TorrentState::Error => pal.error,
            _ => pal.downloading,
        };
        move |_t: &Theme| iced::widget::progress_bar::Style {
            background: iced::Background::Color(pal.surface_highest),
            bar: iced::Background::Color(bar),
            border: iced::Border {
                color: iced::Color::TRANSPARENT,
                width: 0.0,
                radius: ui::RADIUS_SM.into(),
            },
        }
    });

    let meta = format!(
        "{} · ↓ {} · ↑ {} · {} {} · {} {} · {}",
        format::format_percent(t.verified_bytes, t.total_bytes),
        format::format_speed(t.down_speed),
        format::format_speed(t.up_speed),
        t_label(state, TextKey::PeersLabel),
        t.peers,
        t_label(state, TextKey::RatioLabel),
        format::format_ratio(t.ratio),
        format::format_eta(None),
    );

    let actions = row![
        button(
            text(t_label(state, TextKey::Pause))
                .size(12)
                .color(pal.on_surface)
        )
        .on_press(Message::TogglePause(t.id))
        .padding(ui::pad_inset(6.0, 10.0)),
        button(
            text(t_label(state, TextKey::Play))
                .size(12)
                .color(pal.on_primary)
        )
        .on_press(Message::TogglePlay(t.id))
        .padding(ui::pad_inset(6.0, 10.0))
        .style(button::primary),
        button(
            text(t_label(state, TextKey::Delete))
                .size(12)
                .color(pal.error)
        )
        .on_press(Message::RequestDelete(t.id))
        .padding(ui::pad_inset(6.0, 10.0)),
    ]
    .spacing(6)
    .align_y(Center);

    let row_content = column![
        row![
            text(t.name.clone()).size(15).color(pal.on_surface),
            iced::widget::space().width(Fill),
            ui::state_badge(t.state, state.lang, pal),
            if t.is_stream_only {
                ui::badge(
                    t_label(state, TextKey::StreamOnlyBadge),
                    pal.on_primary,
                    pal.streaming,
                )
            } else if t.is_http {
                ui::badge("HTTP", pal.on_primary, pal.primary)
            } else {
                ui::badge(" ", iced::Color::TRANSPARENT, iced::Color::TRANSPARENT)
            },
        ]
        .align_y(Center)
        .spacing(8),
        ui::vspace(8.0),
        progress,
        ui::vspace(6.0),
        row![
            ui::label(meta, pal),
            iced::widget::space().width(Fill),
            actions,
        ]
        .align_y(Center),
    ]
    .spacing(0);

    container(row_content)
        .padding(14)
        .width(Fill)
        .style(move |_t: &Theme| {
            if selected {
                ui::card(pal, ui::RADIUS_MD)
            } else {
                ui::surface(pal, ui::RADIUS_MD)
            }
        })
        .into()
}

fn t_label(state: &AppState, key: TextKey) -> &'static str {
    t(state.lang, key)
}
