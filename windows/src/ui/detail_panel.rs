//! Selected-torrent detail panel: Overview / Pieces / Files / Peers / Trackers (UI §8.2).
//! The piece map renders live engine buckets when loaded (shell + bridge), falling back to a
//! deterministic verified-progress grid for rows that never came from the live engine;
//! file priorities are real UI state.

use iced::widget::{button, column, container, pick_list, progress_bar, row, scrollable, text};
use iced::{Alignment::Center, Element, Fill, Length, Theme};

use crate::state::app_state::{AppState, FilePriority, Message, TorrentRow};
use crate::state::format;
use crate::state::i18n::{Lang, TextKey, t};
use crate::theme::palette::Palette;
use crate::ui;

const TABS: [(u8, TextKey); 5] = [
    (0, TextKey::TabOverview),
    (1, TextKey::TabPieces),
    (2, TextKey::TabFiles),
    (3, TextKey::PeersLabel),
    (4, TextKey::TabTrackers),
];

const PRIO_CHOICES: [FilePriority; 4] = [
    FilePriority::High,
    FilePriority::Normal,
    FilePriority::Low,
    FilePriority::Skip,
];

pub fn view<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let Some(t) = state.selected() else {
        return container(ui::label(t_label(state, TextKey::SelectTorrent), pal))
            .padding(16)
            .width(Length::Fixed(380.0))
            .into();
    };

    let header = column![
        row![
            text(t.name.clone()).size(16).color(pal.on_surface),
            iced::widget::space().width(Fill),
            button("×")
                .on_press(Message::ToggleDetailPanel(false))
                .padding(ui::pad_inset(2.0, 10.0)),
        ]
        .align_y(Center),
        ui::vspace(8.0),
        row![
            ui::state_badge(t.state, state.lang, pal),
            iced::widget::space().width(Fill),
            ui::label(format::format_percent(t.verified_bytes, t.total_bytes), pal,),
        ]
        .align_y(Center),
    ]
    .spacing(0);

    let mut tabs = row![].spacing(4);
    for (id, key) in TABS {
        let name = t_label(state, key);
        let selected = state.detail_tab == id;
        let (fg, bg) = if selected {
            (pal.on_primary, pal.primary)
        } else {
            (pal.on_surface_variant, pal.surface_highest)
        };
        tabs = tabs.push(
            button(text(name).size(11).color(fg))
                .on_press(Message::SetDetailTab(id))
                .padding(ui::pad_inset(5.0, 9.0))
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

    let body: Element<'_, Message> = match state.detail_tab {
        1 => pieces_tab(
            t,
            state.lang,
            pal,
            if state.selected_id == Some(t.id) {
                &state.selected_piece_buckets
            } else {
                &[]
            },
        ),
        2 => files_tab(t, state, pal),
        3 => peers_tab(state, pal),
        4 => trackers_tab(state, pal),
        _ => overview_tab(t, state, pal),
    };

    container(
        column![
            header,
            ui::vspace(10.0),
            tabs,
            ui::vspace(10.0),
            scrollable(body).height(Fill),
        ]
        .spacing(0),
    )
    .padding(14)
    .width(Length::Fixed(380.0))
    .height(Fill)
    .style(move |_t: &Theme| ui::card(pal, 0.0))
    .into()
}

fn overview_tab<'a>(t: &TorrentRow, state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let progress = progress_bar(0.0..=1.0, t.percent() as f32).style({
        move |_t: &Theme| iced::widget::progress_bar::Style {
            background: iced::Background::Color(pal.surface_highest),
            bar: iced::Background::Color(pal.downloading),
            border: iced::Border {
                color: iced::Color::TRANSPARENT,
                width: 0.0,
                radius: ui::RADIUS_SM.into(),
            },
        }
    });

    column![
        progress,
        ui::vspace(12.0),
        stat_row(
            t_label(state, TextKey::StatusDown),
            format::format_speed(t.down_speed),
            pal
        ),
        stat_row(
            t_label(state, TextKey::StatusUp),
            format::format_speed(t.up_speed),
            pal
        ),
        stat_row(
            t_label(state, TextKey::PeersLabel),
            t.peers.to_string(),
            pal
        ),
        stat_row(
            t_label(state, TextKey::RatioLabel),
            format::format_ratio(t.ratio),
            pal
        ),
        stat_row(
            t_label(state, TextKey::SizeLabel),
            format!(
                "{} / {}",
                format::format_bytes(t.verified_bytes),
                format::format_bytes(t.total_bytes)
            ),
            pal,
        ),
        ui::vspace(12.0),
        row![
            button(
                text(t_label(state, TextKey::Pause))
                    .size(12)
                    .color(pal.on_surface)
            )
            .on_press(Message::TogglePause(t.id))
            .padding(ui::pad_inset(6.0, 12.0)),
            button(
                text(t_label(state, TextKey::Play))
                    .size(12)
                    .color(pal.on_primary)
            )
            .on_press(Message::TogglePlay(t.id))
            .padding(ui::pad_inset(6.0, 12.0))
            .style(button::primary),
        ]
        .spacing(6),
        ui::vspace(12.0),
        ui::label(t_label(state, TextKey::DiskFree), pal),
        ui::body(format::format_bytes(state.status.free_space), pal),
    ]
    .spacing(4)
    .into()
}

fn pieces_tab<'a>(
    torrent: &'a TorrentRow,
    lang: Lang,
    pal: Palette,
    live_buckets: &[u8],
) -> Element<'a, Message> {
    // Live buckets from the engine when present (0=none, 1=some, 2=all there); otherwise a
    // deterministic synthesis from verified progress (rows not from the live engine).
    const COLS: usize = 32;
    const PIECES: usize = 128;
    let states: Vec<u8> = if live_buckets.is_empty() {
        let done = (torrent.percent() * PIECES as f64) as usize;
        (0..PIECES)
            .map(|i| {
                if i < done {
                    3u8
                } else if i == done && torrent.verified_bytes < torrent.total_bytes {
                    2
                } else {
                    0
                }
            })
            .collect()
    } else {
        live_buckets
            .iter()
            .map(|&b| match b {
                2 => 3u8,
                1 => 2,
                _ => 0,
            })
            .collect()
    };
    let mut grid = column![].spacing(2);
    for chunk in states.chunks(COLS) {
        let mut line = row![].spacing(2);
        for &state in chunk {
            let color = ui::piece_color(state, pal);
            line = line.push(
                container(iced::widget::space())
                    .width(Length::Fixed(8.0))
                    .height(Length::Fixed(14.0))
                    .style(move |_t: &Theme| container::Style {
                        text_color: None,
                        background: Some(iced::Background::Color(color)),
                        border: iced::Border {
                            color: iced::Color::TRANSPARENT,
                            width: 0.0,
                            radius: 2.0.into(),
                        },
                        shadow: iced::Shadow {
                            color: iced::Color::TRANSPARENT,
                            offset: iced::Vector::new(0.0, 0.0),
                            blur_radius: 0.0,
                        },
                        snap: false,
                    }),
            );
        }
        grid = grid.push(line);
    }

    let legend = row![
        ui::badge(
            t(lang, TextKey::PieceMissing),
            pal.on_surface_variant,
            pal.piece_missing
        ),
        ui::badge(
            t(lang, TextKey::PieceDownloading),
            iced::Color::WHITE,
            pal.piece_downloading
        ),
        ui::badge(
            t(lang, TextKey::PieceComplete),
            iced::Color::WHITE,
            pal.piece_complete
        ),
    ]
    .spacing(6);

    column![grid, ui::vspace(10.0), legend].spacing(0).into()
}

fn files_tab<'a>(t: &'a TorrentRow, state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let priority = state
        .file_priorities
        .get(&(t.id, 0))
        .copied()
        .unwrap_or(FilePriority::Normal);

    let file_row = row![
        text(t.name.clone()).size(13).color(pal.on_surface),
        iced::widget::space().width(Fill),
        pick_list(PRIO_CHOICES.as_slice(), Some(priority), move |p| {
            Message::SetFilePriority(t.id, 0, p)
        },)
        .width(Length::Fixed(110.0)),
    ]
    .align_y(Center);

    column![
        container(file_row)
            .padding(12)
            .width(Fill)
            .style(move |_t: &Theme| ui::surface(pal, ui::RADIUS_SM)),
        ui::vspace(8.0),
        row![
            button(
                text(t_label(state, TextKey::SelectAll))
                    .size(12)
                    .color(pal.on_surface)
            )
            .padding(ui::pad_inset(6.0, 12.0)),
            button(
                text(t_label(state, TextKey::SelectVideoOnly))
                    .size(12)
                    .color(pal.on_surface)
            )
            .padding(ui::pad_inset(6.0, 12.0)),
        ]
        .spacing(6),
    ]
    .spacing(0)
    .into()
}

fn peers_tab<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    empty_list(t_label(state, TextKey::NoPeersYet), pal)
}

fn trackers_tab<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    empty_list(t_label(state, TextKey::NoTrackersYet), pal)
}

fn empty_list<'a>(what: &str, pal: Palette) -> Element<'a, Message> {
    container(ui::label(what.to_string(), pal))
        .padding(24)
        .width(Fill)
        .into()
}

fn stat_row<'a>(name: &str, value: String, pal: Palette) -> Element<'a, Message> {
    row![
        ui::label(name, pal),
        iced::widget::space().width(Fill),
        ui::body(value, pal),
    ]
    .align_y(Center)
    .into()
}

fn t_label(state: &AppState, key: TextKey) -> &'static str {
    t(state.lang, key)
}
