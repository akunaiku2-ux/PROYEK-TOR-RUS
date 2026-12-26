//! Application shell: window chrome, navigation rail, status bar, toast layer and the iced
//! program wiring (init / update / view / subscription / theme).

use std::sync::mpsc::Receiver;
use std::time::Duration;

use iced::keyboard::{self, Key, key};
use iced::widget::{button, column, container, row, scrollable, stack, text, text_input};
use iced::{Alignment::Center, Element, Fill, Length, Subscription, Task as Command, Theme};

use crate::platform;
use crate::state::app_state::{AppState, Message};
use crate::state::i18n::{TextKey, t};
use crate::state::{View, bridge::EngineBridge, portable};
use crate::theme::palette::Palette;
use crate::ui;

pub struct App {
    pub state: AppState,
    tray_rx: Option<Receiver<Message>>,
    ipc_rx: Option<Receiver<Message>>,
    tray_tooltip: String,
    /// Live engine (M4). `None` only when the core failed to init/start at boot.
    bridge: Option<EngineBridge>,
}

/// Pure keyboard-shortcut mapping (master §8.5), unit-tested at the bottom of
/// this module. Returns the reducer message for a key event, or `None` to let
/// the focused widget handle the key normally.
pub fn shortcut_message(key: &Key, modifiers: iced::keyboard::Modifiers) -> Option<Message> {
    if modifiers.control() {
        return match key {
            Key::Character(c) if c.as_str().eq_ignore_ascii_case("v") => {
                Some(Message::ClipboardPaste)
            }
            Key::Character(c) if c.as_str().eq_ignore_ascii_case("o") => {
                Some(Message::OpenTorrentFile)
            }
            Key::Character(c) if c.as_str().eq_ignore_ascii_case("f") => Some(Message::FocusSearch),
            Key::Character(c) if c.as_str().eq_ignore_ascii_case("i") => {
                Some(Message::ToggleDetail)
            }
            Key::Character(c) if c.as_str().eq_ignore_ascii_case("p") => {
                Some(Message::TogglePauseAll)
            }
            Key::Character(c) if c.as_str() == "," => Some(Message::Navigate(View::Settings)),
            Key::Character(c) if c.as_str().eq_ignore_ascii_case("n") => {
                Some(Message::ToggleAddDialog(true))
            }
            _ => None,
        };
    }
    match key {
        Key::Named(key::Named::Space) => Some(Message::SpacePressed),
        Key::Named(key::Named::Enter) => Some(Message::EnterPressed),
        Key::Named(key::Named::Delete) => Some(Message::DeletePressed),
        Key::Named(key::Named::Escape) => Some(Message::EscapePressed),
        // F5 refresh tick: the shell re-announces the selected torrent via the live engine.
        Key::Named(key::Named::F5) => Some(Message::Tick),
        _ => None,
    }
}

/// M4 engine side effects for actions the pure reducer only models optimistically.
/// Captures engine keys from `state` *before* the reducer runs, then performs the real
/// bridge call on a blocking worker (the bridge owns its own runtime) and replaces the
/// rows with the engine's refreshed list. Returns `None` for non-engine messages.
fn engine_command(
    state: &AppState,
    bridge: &Option<EngineBridge>,
    message: &Message,
) -> Option<Command<Message>> {
    use crate::state::app_state::{AddTab, TorrentState};

    let row_hash = |id: u64| {
        state
            .torrents
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.info_hash.clone())
            .filter(|h| !h.is_empty())
    };

    match message {
        Message::SubmitAdd => {
            let valid = match state.add.tab {
                AddTab::Magnet => state.add.magnet.starts_with("magnet:?"),
                AddTab::Http => {
                    state.add.url.starts_with("http://") || state.add.url.starts_with("https://")
                }
                AddTab::Torrent => !state.add.file_path.is_empty(),
            };
            if !valid {
                return None;
            }
            let Some(bridge) = bridge.clone() else {
                return Some(Command::perform(
                    async { Message::EngineNotice("Engine unavailable — add not sent".into()) },
                    |m| m,
                ));
            };
            let tab = state.add.tab;
            let magnet = state.add.magnet.clone();
            let url = state.add.url.clone();
            let file_path = state.add.file_path.clone();
            Some(bridge_op_command(bridge, move |b| {
                match tab {
                    AddTab::Magnet => b.add_magnet(&magnet),
                    AddTab::Http => b.add_http(&url),
                    AddTab::Torrent => {
                        let bytes = std::fs::read(&file_path)
                            .map_err(|e| format!("cannot read .torrent file: {e}"))?;
                        b.add_torrent_bytes(bytes)
                    }
                }
                .map(|_| ())
            }))
        }
        Message::TogglePause(id) => {
            let hash = row_hash(*id)?;
            let was_paused = state
                .torrents
                .iter()
                .find(|t| t.id == *id)
                .map(|t| t.state == TorrentState::Paused)
                .unwrap_or(false);
            let bridge = bridge.clone()?;
            Some(bridge_op_command(bridge, move |b| {
                if was_paused {
                    b.resume(&hash)
                } else {
                    b.pause(&hash)
                }
            }))
        }
        Message::PauseAll => {
            let bridge = bridge.clone()?;
            Some(bridge_op_command(bridge, |b| b.pause_all()))
        }
        Message::ResumeAll => {
            let bridge = bridge.clone()?;
            Some(bridge_op_command(bridge, |b| b.resume_all()))
        }
        Message::KeepFile(id) => {
            let hash = row_hash(*id)?;
            let bridge = bridge.clone()?;
            Some(bridge_op_command(bridge, move |b| b.keep_file(&hash)))
        }
        Message::DeleteTorrent(id) => {
            let hash = row_hash(*id)?;
            let bridge = bridge.clone()?;
            Some(bridge_op_command(bridge, move |b| b.remove(&hash, false)))
        }
        Message::ConfirmDelete(delete_files) => {
            let id = state.pending_delete?;
            let hash = row_hash(id)?;
            let delete_files = *delete_files;
            let bridge = bridge.clone()?;
            Some(bridge_op_command(bridge, move |b| {
                b.remove(&hash, delete_files)
            }))
        }
        Message::TogglePlay(id) => {
            let label = state
                .torrents
                .iter()
                .find(|t| t.id == *id)
                .map(|t| t.name.clone())
                .unwrap_or_default();
            let Some(hash) = row_hash(*id) else {
                return Some(Command::perform(
                    async {
                        Message::PlayerLaunched(
                            "Player unavailable: this torrent is not in the live engine".into(),
                        )
                    },
                    |m| m,
                ));
            };
            let Some(bridge) = bridge.clone() else {
                return Some(Command::perform(
                    async { Message::PlayerLaunched("Player unavailable: engine offline".into()) },
                    |m| m,
                ));
            };
            Some(Command::perform(
                async move {
                    let launched = tokio::task::spawn_blocking(move || {
                        let (url, _file) = bridge.external_stream_url(&hash)?;
                        platform::player::launch_with_url(&url, &label)
                    })
                    .await;
                    match launched {
                        Ok(Ok(text)) => Message::PlayerLaunched(text),
                        Ok(Err(e)) => Message::PlayerLaunched(format!("Player launch failed: {e}")),
                        Err(e) => Message::PlayerLaunched(format!("Player launch failed: {e}")),
                    }
                },
                |m| m,
            ))
        }
        Message::Tick => {
            // F5: re-announce the selected torrent's trackers, then refresh rows.
            let bridge = bridge.clone()?;
            match state.selected_id.and_then(&row_hash) {
                Some(hash) => Some(bridge_op_command(bridge, move |b| {
                    b.force_reannounce(&hash)
                })),
                None => Some(bridge_op_command(bridge, |_| Ok(()))),
            }
        }
        Message::GlobalDlCapChanged(v) => {
            let bridge = bridge.clone()?;
            let (dl, ul) = (*v, state.settings.global_ul_cap);
            Some(bridge_op_command(bridge, move |b| {
                b.set_global_limits(dl, ul)
            }))
        }
        Message::GlobalUlCapChanged(v) => {
            let bridge = bridge.clone()?;
            let (dl, ul) = (state.settings.global_dl_cap, *v);
            Some(bridge_op_command(bridge, move |b| {
                b.set_global_limits(dl, ul)
            }))
        }
        Message::SetFilePriority(id, index, priority) => {
            let hash = row_hash(*id)?;
            let bridge = bridge.clone()?;
            let index = *index as u32;
            let priority = *priority;
            Some(bridge_op_command(bridge, move |b| {
                b.set_file_priority(&hash, index, priority)
            }))
        }
        Message::SelectTorrent(Some(id)) => {
            let hash = row_hash(*id)?;
            let bridge = bridge.clone()?;
            Some(Command::perform(
                async move {
                    let loaded =
                        tokio::task::spawn_blocking(move || bridge.piece_buckets(&hash, 128)).await;
                    match loaded {
                        Ok(Ok(buckets)) => Message::PieceMapLoaded(buckets),
                        _ => Message::PieceMapLoaded(Vec::new()),
                    }
                },
                |m| m,
            ))
        }
        _ => None,
    }
}

/// Run one blocking bridge operation, then refresh rows from the engine itself.
fn bridge_op_command<F>(bridge: EngineBridge, op: F) -> Command<Message>
where
    F: FnOnce(EngineBridge) -> Result<(), String> + Send + 'static,
{
    Command::perform(
        async move {
            let rows_bridge = bridge.clone();
            match tokio::task::spawn_blocking(move || op(bridge)).await {
                Ok(Ok(())) => match tokio::task::spawn_blocking(move || rows_bridge.rows()).await {
                    Ok(Ok(rows)) => Message::RowsRefreshed(rows),
                    Ok(Err(e)) => Message::EngineNotice(format!("engine refresh failed: {e}")),
                    Err(e) => Message::EngineNotice(format!("engine task failed: {e}")),
                },
                Ok(Err(e)) => Message::EngineNotice(e),
                Err(e) => Message::EngineNotice(format!("engine task failed: {e}")),
            }
        },
        |m| m,
    )
}

impl App {
    fn init(
        tray_rx: Option<Receiver<Message>>,
        ipc_tx: Option<std::sync::mpsc::Sender<Message>>,
        ipc_rx: Option<Receiver<Message>>,
    ) -> (Self, Command<Message>) {
        let mut state = AppState::default();

        // Portable-mode path resolution (UI spec §8.3).
        let paths = portable::resolve_current(crate::APP_NAME);
        if let Err(e) = portable::ensure_dirs(&paths) {
            crate::eprint_line(&format!("alirin: failed to create app dirs: {e}"));
        }
        state.portable = paths.is_portable;
        state.status.free_space =
            platform::disk::free_space(&paths.default_downloads_dir).unwrap_or(0);
        state.paths = Some(paths.clone());

        // §8.5 single-instance IPC: second launches forward magnet/.torrent args here.
        if let Some(tx) = ipc_tx {
            platform::single_instance::spawn_listener(&paths.root_dir, tx);
        }

        // Live engine (M4): real self-check, start the session, load rows from the ledger.
        let mut engine_bridge: Option<EngineBridge> = None;
        match EngineBridge::new(&paths.db_dir) {
            Ok(bridge) => {
                state.engine_version = bridge.version().to_string();
                match bridge.start().and_then(|()| bridge.rows()) {
                    Ok(rows) => {
                        state.torrents = rows;
                        // Live report after start: engine_ready only counts a running session.
                        state.self_check_ok = bridge.self_check_ok();
                        engine_bridge = Some(bridge);
                    }
                    Err(e) => {
                        state.engine_version = format!("engine session failed: {e}");
                        state.self_check_ok = false;
                    }
                }
            }
            Err(e) => {
                state.engine_version = format!("engine unavailable: {e}");
                state.self_check_ok = false;
            }
        }

        // Auto-detect the user's external player (ADR-0101).
        if state.settings.default_player.is_empty()
            && let Some(p) = platform::player::detect_player()
        {
            state.settings.default_player = p.to_string_lossy().into_owned();
        }

        (
            App {
                state,
                tray_rx,
                ipc_rx,
                tray_tooltip: String::new(),
                bridge: engine_bridge,
            },
            Command::none(),
        )
    }

    fn update(&mut self, message: Message) -> Command<Message> {
        let mut tasks = Vec::new();
        if let Some(rx) = &self.tray_rx {
            while let Ok(m) = rx.try_recv() {
                tasks.push(self.state.update(m));
            }
        }
        if let Some(rx) = &self.ipc_rx {
            while let Ok(m) = rx.try_recv() {
                tasks.push(self.state.update(m));
            }
        }
        // M4: engine-backed actions run against the live bridge (reducer stays pure,
        // optimistic row changes are overwritten by the engine's own refreshed rows).
        if let Some(cmd) = engine_command(&self.state, &self.bridge, &message) {
            tasks.push(cmd);
        }
        tasks.push(self.state.update(message));
        let tip = platform::tray::tooltip_text(self.state.status.down, self.state.status.up);
        if tip != self.tray_tooltip {
            platform::tray::update_tooltip(&tip);
            self.tray_tooltip = tip;
        }
        Command::batch(tasks)
    }

    fn title(&self) -> String {
        format!("{} — {}", crate::APP_NAME, crate::app_version())
    }

    fn theme(&self) -> Option<Theme> {
        let pal = ui::palette_of(&self.state);
        Some(Theme::custom(
            "alirin",
            iced::theme::Palette {
                background: pal.background,
                text: pal.on_surface,
                primary: pal.primary,
                success: pal.complete,
                warning: pal.warning,
                danger: pal.error,
            },
        ))
    }

    fn subscription(&self) -> Subscription<Message> {
        // iced 0.14 requires map/filter_map subscription closures to be non-capturing (ZST):
        // key handling is emitted as intents and resolved statefully in the reducer.
        let keys = keyboard::listen().filter_map(|event| {
            let keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat: false,
                ..
            } = event
            else {
                return None;
            };
            shortcut_message(&key, modifiers)
        });

        // §8.5 drag-and-drop: a dropped .torrent opens the Add dialog.
        let drops = iced::window::events().filter_map(|(_, event)| match event {
            iced::window::Event::FileDropped(path) => Some(Message::TorrentFileDropped(path)),
            _ => None,
        });

        let ticks = iced::time::every(Duration::from_millis(500)).map(|_| Message::Tick);
        let closes = iced::window::close_requests().map(Message::CloseRequested);
        Subscription::batch(vec![keys, drops, ticks, closes])
    }

    fn view(&self) -> Element<'_, Message> {
        let state = &self.state;
        let pal = ui::palette_of(state);

        if !state.onboarding_done {
            return ui::onboarding::view(state, pal);
        }

        let top_bar = top_bar(state, pal);
        let nav_rail = nav_rail(state, pal);
        let content = match state.view {
            View::Onboarding | View::Home => ui::home::view(state, pal),
            View::Library => ui::library::view(state, pal),
            View::Rss => ui::rss::view(state, pal),
            View::Storage => ui::cleaner::view(state, pal),
            View::Network => ui::network::view(state, pal),
            View::Settings => ui::settings::view(state, pal),
        };

        let main_row = if state.show_detail && state.selected().is_some() {
            row![
                nav_rail,
                container(scrollable(content).height(Fill))
                    .width(Fill)
                    .height(Fill)
                    .padding(12),
                ui::detail_panel::view(state, pal),
            ]
            .height(Fill)
        } else {
            row![
                nav_rail,
                container(scrollable(content).height(Fill))
                    .width(Fill)
                    .height(Fill)
                    .padding(12),
            ]
            .height(Fill)
        };

        let base = column![top_bar, main_row, status_bar(state, pal)]
            .width(Fill)
            .height(Fill);

        let with_toast = match &state.toast {
            Some(msg) => stack![base, toast_layer(msg, pal)],
            None => stack![base],
        };

        let with_delete: Element<'_, Message> = if state.pending_delete.is_some() {
            stack![with_toast, delete_confirm_layer(state, pal)].into()
        } else {
            with_toast.into()
        };

        if state.add_dialog_open {
            stack![with_delete, ui::add_dialog::view(state, pal)].into()
        } else {
            with_delete
        }
    }
}

// ---------------------------------------------------------------------------
// Chrome pieces
// ---------------------------------------------------------------------------

fn top_bar<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let search = text_input(
        crate::state::i18n::t(state.lang, crate::state::i18n::TextKey::SearchPlaceholder),
        &state.search,
    )
    .id(iced::widget::Id::new(crate::state::app_state::SEARCH_ID))
    .on_input(Message::SearchChanged)
    .padding(8)
    .width(Length::Fixed(320.0));

    let add_btn = button(
        text(crate::state::i18n::t(
            state.lang,
            crate::state::i18n::TextKey::AddTorrent,
        ))
        .color(pal.on_primary),
    )
    .on_press(Message::ToggleAddDialog(true))
    .padding(ui::pad_inset(8.0, 16.0))
    .style(button::primary);

    container(
        row![
            text(crate::APP_NAME).size(20).color(pal.primary),
            hspace_el(16.0),
            search,
            hspace_el(8.0),
            speed_chip(
                crate::state::format::format_speed(state.status.down),
                pal.downloading,
                pal,
            ),
            speed_chip(
                crate::state::format::format_speed(state.status.up),
                pal.complete,
                pal,
            ),
            hspace_el(8.0),
            add_btn,
        ]
        .align_y(Center)
        .spacing(0),
    )
    .padding(12)
    .width(Fill)
    .style(move |_t: &Theme| ui::surface(pal, 0.0))
    .into()
}

fn hspace_el(w: f32) -> Element<'static, Message> {
    iced::widget::space().width(Length::Fixed(w)).into()
}

fn speed_chip<'a>(value: String, color: iced::Color, pal: Palette) -> Element<'a, Message> {
    container(text(value).size(13).color(color))
        .padding(ui::pad_inset(4.0, 10.0))
        .style(move |_t: &Theme| ui::surface(pal, ui::RADIUS_SM))
        .into()
}

fn nav_rail<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let items = [
        (View::Home, crate::state::i18n::TextKey::NavHome),
        (View::Library, crate::state::i18n::TextKey::NavLibrary),
        (View::Rss, crate::state::i18n::TextKey::NavRss),
        (View::Storage, crate::state::i18n::TextKey::NavStorage),
        (View::Network, crate::state::i18n::TextKey::NavNetwork),
        (View::Settings, crate::state::i18n::TextKey::NavSettings),
    ];

    let mut rail = column![].spacing(4).padding(8).width(Length::Fixed(180.0));
    for (view, key) in items {
        let selected = state.view == view || (view == View::Home && state.view == View::Onboarding);
        let label = crate::state::i18n::t(state.lang, key);
        let btn = button(text(label).size(14).color(if selected {
            pal.on_primary
        } else {
            pal.on_surface
        }))
        .on_press(Message::Navigate(view))
        .width(Fill)
        .padding(ui::pad_inset(10.0, 12.0))
        .style(move |_t: &Theme, _s: iced::widget::button::Status| {
            if selected {
                iced::widget::button::Style {
                    background: Some(iced::Background::Color(pal.primary)),
                    text_color: pal.on_primary,
                    border: iced::Border {
                        color: pal.primary,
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
            } else {
                iced::widget::button::Style {
                    background: None,
                    text_color: pal.on_surface,
                    border: iced::Border {
                        color: iced::Color::TRANSPARENT,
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
            }
        });
        rail = rail.push(btn);
    }

    container(rail)
        .height(Fill)
        .style(move |_t: &Theme| ui::card(pal, 0.0))
        .into()
}

fn status_bar<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let s = &state.status;
    let line = format!(
        "{} {} · {} {} · DHT {} · :{} · {} {}",
        crate::state::i18n::t(state.lang, crate::state::i18n::TextKey::StatusDown),
        crate::state::format::format_speed(s.down),
        crate::state::i18n::t(state.lang, crate::state::i18n::TextKey::StatusUp),
        crate::state::format::format_speed(s.up),
        s.dht_nodes,
        s.listen_port,
        crate::state::i18n::t(state.lang, crate::state::i18n::TextKey::DiskFree),
        crate::state::format::format_bytes(s.free_space),
    );
    container(text(line).size(12).color(pal.on_surface_variant))
        .padding(ui::pad_inset(6.0, 12.0))
        .width(Fill)
        .style(move |_t: &Theme| ui::surface(pal, 0.0))
        .into()
}

fn toast_layer<'a>(msg: &str, pal: Palette) -> Element<'a, Message> {
    container(
        row![
            iced::widget::space().width(Fill),
            container(
                row![
                    text(msg.to_string()).size(13).color(pal.on_surface),
                    hspace_el(12.0),
                    button("×")
                        .on_press(Message::DismissToast)
                        .padding(ui::pad_inset(2.0, 8.0)),
                ]
                .align_y(Center),
            )
            .padding(12)
            .style(move |_t: &Theme| ui::card(pal, ui::RADIUS_MD)),
        ]
        .align_y(Center),
    )
    .padding(16)
    .width(Fill)
    .height(Length::Shrink)
    .into()
}

/// §8.5 delete confirmation: Remove Only vs Remove And Delete Files.
fn delete_confirm_layer<'a>(state: &'a AppState, pal: Palette) -> Element<'a, Message> {
    let name = state
        .pending_delete
        .and_then(|id| state.torrents.iter().find(|t| t.id == id))
        .map(|t| t.name.clone())
        .unwrap_or_default();
    let card = container(
        column![
            text(t(state.lang, TextKey::Delete))
                .size(18)
                .color(pal.on_surface),
            ui::vspace(6.0),
            text(name).size(14).color(pal.on_surface_variant),
            ui::vspace(16.0),
            row![
                button(
                    text(t(state.lang, TextKey::RemoveOnly))
                        .size(13)
                        .color(pal.on_surface),
                )
                .on_press(Message::ConfirmDelete(false))
                .padding(ui::pad_inset(8.0, 14.0)),
                button(
                    text(t(state.lang, TextKey::RemoveAndDelete))
                        .size(13)
                        .color(pal.error),
                )
                .on_press(Message::ConfirmDelete(true))
                .padding(ui::pad_inset(8.0, 14.0)),
                button(
                    text(t(state.lang, TextKey::Cancel))
                        .size(13)
                        .color(pal.on_surface)
                )
                .on_press(Message::CancelDelete)
                .padding(ui::pad_inset(8.0, 14.0)),
            ]
            .spacing(8)
            .align_y(Center),
        ]
        .spacing(0),
    )
    .padding(24)
    .width(Length::Fixed(460.0))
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

// ---------------------------------------------------------------------------
// Entry point used by `main.rs`
// ---------------------------------------------------------------------------

pub fn run(
    tray_rx: Option<Receiver<Message>>,
    ipc_tx: Option<std::sync::mpsc::Sender<Message>>,
    ipc_rx: Option<Receiver<Message>>,
) -> iced::Result {
    // `BootFn` must be `Fn`, so the channels are handed over exactly once via interior mutability.
    let tray_rx = std::sync::Mutex::new(tray_rx);
    let ipc_tx = std::sync::Mutex::new(ipc_tx);
    let ipc_rx = std::sync::Mutex::new(ipc_rx);
    iced::application(
        move || {
            App::init(
                tray_rx.lock().expect("tray mutex").take(),
                ipc_tx.lock().expect("ipc tx mutex").take(),
                ipc_rx.lock().expect("ipc rx mutex").take(),
            )
        },
        App::update,
        App::view,
    )
    .title(App::title)
    .theme(App::theme)
    .subscription(App::subscription)
    .window_size((1280.0, 760.0))
    .centered()
    .exit_on_close_request(false)
    .run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::Modifiers;

    fn ctrl() -> Modifiers {
        Modifiers::CTRL
    }

    fn char_key(c: &str) -> Key {
        Key::Character(c.into())
    }

    #[test]
    fn ctrl_shortcuts_map_to_spec_messages() {
        assert!(matches!(
            shortcut_message(&char_key("v"), ctrl()),
            Some(Message::ClipboardPaste)
        ));
        assert!(matches!(
            shortcut_message(&char_key("O"), ctrl()),
            Some(Message::OpenTorrentFile)
        ));
        assert!(matches!(
            shortcut_message(&char_key("f"), ctrl()),
            Some(Message::FocusSearch)
        ));
        assert!(matches!(
            shortcut_message(&char_key("i"), ctrl()),
            Some(Message::ToggleDetail)
        ));
        assert!(matches!(
            shortcut_message(&char_key("p"), ctrl()),
            Some(Message::TogglePauseAll)
        ));
        assert!(matches!(
            shortcut_message(&char_key(","), ctrl()),
            Some(Message::Navigate(View::Settings))
        ));
        assert!(matches!(
            shortcut_message(&char_key("n"), ctrl()),
            Some(Message::ToggleAddDialog(true))
        ));
        assert!(shortcut_message(&char_key("x"), ctrl()).is_none());
    }

    #[test]
    fn plain_shortcuts_map_to_spec_messages() {
        let none = Modifiers::NONE;
        assert!(matches!(
            shortcut_message(&Key::Named(key::Named::Space), none),
            Some(Message::SpacePressed)
        ));
        assert!(matches!(
            shortcut_message(&Key::Named(key::Named::Enter), none),
            Some(Message::EnterPressed)
        ));
        assert!(matches!(
            shortcut_message(&Key::Named(key::Named::Delete), none),
            Some(Message::DeletePressed)
        ));
        assert!(matches!(
            shortcut_message(&Key::Named(key::Named::Escape), none),
            Some(Message::EscapePressed)
        ));
        assert!(matches!(
            shortcut_message(&Key::Named(key::Named::F5), none),
            Some(Message::Tick)
        ));
        assert!(
            shortcut_message(&char_key("v"), none).is_none(),
            "plain V must keep typing into the search field"
        );
    }
}
