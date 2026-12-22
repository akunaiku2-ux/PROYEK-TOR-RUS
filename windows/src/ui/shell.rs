//! Application shell: window chrome, navigation rail, status bar, toast layer and the iced
//! program wiring (init / update / view / subscription / theme).

use std::sync::mpsc::Receiver;
use std::time::Duration;

use iced::keyboard::{self, key, Key};
use iced::widget::{
    button, column, container, row, scrollable, stack, text, text_input, Element,
};
use iced::{Alignment::Center, Element as El, Fill, Length, Subscription, Task as Command, Theme};

use crate::platform;
use crate::state::app_state::{AppState, Message};
use crate::state::{bridge::EngineBridge, portable, View};
use crate::theme::palette::Palette;
use crate::ui;

pub struct App {
    pub state: AppState,
    tray_rx: Option<Receiver<Message>>,
}

impl App {
    fn init(tray_rx: Option<Receiver<Message>>) -> (Self, Command<Message>) {
        let mut state = AppState::default();

        // Portable-mode path resolution (UI spec §8.3).
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_default();
        let base = directories::BaseDirs::new();
        let roaming = base
            .as_ref()
            .map(|b| b.config_dir().to_path_buf())
            .unwrap_or_else(std::env::temp_dir);
        let cache = base
            .as_ref()
            .map(|b| b.cache_dir().to_path_buf())
            .unwrap_or_else(std::env::temp_dir);
        let downloads = directories::UserDirs::new()
            .and_then(|u| u.download_dir().map(|d| d.to_path_buf()))
            .unwrap_or_else(std::env::temp_dir);
        let paths =
            portable::resolve_app_paths(&exe_dir, &roaming, &cache, &downloads, crate::APP_NAME);
        if let Err(e) = portable::ensure_dirs(&paths) {
            crate::eprint_line(&format!("alirin: failed to create app dirs: {e}"));
        }
        state.portable = paths.is_portable;
        state.status.free_space =
            platform::disk::free_space(&paths.default_downloads_dir).unwrap_or(0);
        state.paths = Some(paths.clone());

        // Engine facade (real config validation; live session arrives with core-ready at M4).
        match EngineBridge::new(&paths.db_dir) {
            Ok(bridge) => {
                state.engine_version = bridge.version().to_string();
                state.self_check_ok = true;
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

        (App { state, tray_rx }, Command::none())
    }

    fn update(&mut self, message: Message) -> Command<Message> {
        let mut tasks = Vec::new();
        if let Some(rx) = &self.tray_rx {
            while let Ok(m) = rx.try_recv() {
                tasks.push(self.state.update(m));
            }
        }
        tasks.push(self.state.update(message));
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
        let add_open = self.state.add_dialog_open;
        let detail_open = self.state.show_detail;
        let keys = keyboard::listen().filter_map(move |event| {
            let keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat: false,
                ..
            } = event
            else {
                return None;
            };
            if modifiers.control() {
                return match &key {
                    Key::Character(c) if c.as_str().eq_ignore_ascii_case("n") => {
                        Some(Message::ToggleAddDialog(true))
                    }
                    Key::Character(c) if c.as_str().eq_ignore_ascii_case("v") => {
                        Some(Message::ClipboardPaste)
                    }
                    Key::Character(c) if c.as_str().eq_ignore_ascii_case("p") => {
                        Some(Message::TogglePauseAll)
                    }
                    Key::Character(c) if c.as_str().eq_ignore_ascii_case("i") => {
                        Some(Message::ToggleDetail)
                    }
                    _ => None,
                };
            }
            match key {
                Key::Named(key::Named::Space) => Some(Message::SpacePressed),
                Key::Named(key::Named::Enter) => Some(Message::EnterPressed),
                Key::Named(key::Named::Delete) => Some(Message::DeletePressed),
                Key::Named(key::Named::Escape) => {
                    if add_open {
                        Some(Message::ToggleAddDialog(false))
                    } else if detail_open {
                        Some(Message::ToggleDetailPanel(false))
                    } else {
                        None
                    }
                }
                _ => None,
            }
        });

        let ticks = iced::time::every(Duration::from_millis(500)).map(|_| Message::Tick);
        let closes = iced::window::close_requests().map(Message::CloseRequested);
        Subscription::batch(vec![keys, ticks, closes])
    }

    fn view(&self) -> El<'_, Message> {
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

        if state.add_dialog_open {
            stack![with_toast, ui::add_dialog::view(state, pal)].into()
        } else {
            with_toast.into()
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
    .on_input(Message::SearchChanged)
    .padding(8)
    .width(Length::Fixed(320.0));

    let add_btn = button(
        text(crate::state::i18n::t(state.lang, crate::state::i18n::TextKey::AddTorrent))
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
        let btn = button(text(label).size(14).color(if selected { pal.on_primary } else { pal.on_surface }))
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
                    button("×").on_press(Message::DismissToast).padding(ui::pad_inset(2.0, 8.0)),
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

// ---------------------------------------------------------------------------
// Entry point used by `main.rs`
// ---------------------------------------------------------------------------

pub fn run(tray_rx: Option<Receiver<Message>>) -> iced::Result {
    // `BootFn` must be `Fn`, so the receiver is handed over exactly once via interior mutability.
    let tray_rx = std::sync::Mutex::new(tray_rx);
    iced::application(
        move || App::init(tray_rx.lock().expect("tray mutex").take()),
        App::update,
        App::view,
    )
    .title(App::title)
    .theme(App::theme)
    .subscription(App::subscription)
    .window_size((1180.0, 760.0))
    .centered()
    .exit_on_close_request(false)
    .run()
}
