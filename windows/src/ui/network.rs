//! Network: loopback/TUN status, global speed caps, proxy and diagnostics (UI §8.2).

use iced::widget::{column, container, row, slider};
use iced::{Element, Alignment::Center, Fill, Theme};

use crate::state::app_state::{AppState, Message};
use crate::state::format;
use crate::state::i18n::{TextKey, t};
use crate::theme::palette::Palette;
use crate::ui;

pub fn view<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let dl_cap = state.settings.global_dl_cap as f32;
    let ul_cap = state.settings.global_ul_cap as f32;

    let caps = container(
        column![
            ui::h2(t(state.lang, TextKey::NetworkSpeedCaps), pal),
            ui::vspace(10.0),
            ui::label(
                format!(
                    "{}: {} KiB/s",
                    t(state.lang, TextKey::StatusDown),
                    state.settings.global_dl_cap
                ),
                pal
            ),
            slider(0.0..=10240.0, dl_cap, |v| {
                Message::GlobalDlCapChanged(v as u64)
            }),
            ui::label(
                format!(
                    "{}: {} KiB/s",
                    t(state.lang, TextKey::StatusUp),
                    state.settings.global_ul_cap
                ),
                pal
            ),
            slider(0.0..=10240.0, ul_cap, |v| {
                Message::GlobalUlCapChanged(v as u64)
            }),
        ]
        .spacing(4),
    )
    .padding(16)
    .width(Fill)
    .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_MD));

    let loopback = container(
        column![
            ui::h2(t(state.lang, TextKey::Connectivity), pal),
            ui::vspace(10.0),
            row![
                ui::body(t(state.lang, TextKey::LoopbackEndpoint), pal),
                iced::widget::space().width(Fill),
                ui::badge(
                    t(state.lang, TextKey::LoopbackOnly),
                    pal.on_primary,
                    pal.complete
                ),
            ]
            .align_y(Center),
            ui::vspace(8.0),
            row![
                ui::body(t(state.lang, TextKey::CleartextTraffic), pal),
                iced::widget::space().width(Fill),
                ui::badge(
                    t(state.lang, TextKey::HttpsOnly),
                    pal.on_primary,
                    pal.complete
                ),
            ]
            .align_y(Center),
            ui::vspace(8.0),
            row![
                ui::body(t(state.lang, TextKey::StatusCache), pal),
                iced::widget::space().width(Fill),
                ui::body(
                    format!(
                        "DHT {} · :{}",
                        state.status.dht_nodes, state.status.listen_port
                    ),
                    pal
                ),
            ]
            .align_y(Center),
        ]
        .spacing(4),
    )
    .padding(16)
    .width(Fill)
    .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_MD));

    let proxy = container(
        column![
            ui::h2(t(state.lang, TextKey::Proxy), pal),
            ui::vspace(8.0),
            ui::label(t(state.lang, TextKey::EmptySubtitle), pal),
        ]
        .spacing(4),
    )
    .padding(16)
    .width(Fill)
    .style(move |_t: &Theme| ui::surface(pal, ui::RADIUS_MD));

    let diagnostics = container(
        column![
            ui::h2(t(state.lang, TextKey::Diagnostics), pal),
            ui::vspace(8.0),
            row![
                ui::body(t(state.lang, TextKey::Engine), pal),
                iced::widget::space().width(Fill),
                ui::label(state.engine_version.clone(), pal),
            ]
            .align_y(Center),
            row![
                ui::body(t(state.lang, TextKey::TotalSpeed), pal),
                iced::widget::space().width(Fill),
                ui::label(
                    format!(
                        "↓ {} ↑ {}",
                        format::format_speed(state.status.down),
                        format::format_speed(state.status.up)
                    ),
                    pal,
                ),
            ]
            .align_y(Center),
        ]
        .spacing(4),
    )
    .padding(16)
    .width(Fill)
    .style(move |_t: &Theme| ui::surface(pal, ui::RADIUS_MD));

    column![
        caps,
        ui::vspace(12.0),
        loopback,
        ui::vspace(12.0),
        proxy,
        ui::vspace(12.0),
        diagnostics
    ]
    .spacing(0)
    .into()
}
