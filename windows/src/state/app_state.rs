//! Application state, messages, and the pure-ish reducer for the Windows UI.
//! The reducer keeps I/O side effects in `update` (returned `Command`s); all state transitions
//! are easy to unit-test (UI-HC-14: no `todo!()`/`TODO()` crashes in the release build).

use std::path::PathBuf;

use crate::state::i18n::{Lang, TextKey};
use iced::Task as Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Onboarding,
    Home,
    Library,
    Rss,
    Storage,
    Network,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Downloading,
    Streaming,
    Seeding,
    Paused,
    Http,
}

impl Filter {
    pub const ALL: &'static [Filter] = &[
        Filter::All,
        Filter::Downloading,
        Filter::Streaming,
        Filter::Seeding,
        Filter::Paused,
        Filter::Http,
    ];
}

/// Sort order for the torrent list (master §9.1 "[Sort ▾]"; §12.2 reducer coverage).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKind {
    #[default]
    Name,
    Progress,
    DownloadSpeed,
    Peers,
    Ratio,
}

impl SortKind {
    pub const ALL: &'static [SortKind] = &[
        SortKind::Name,
        SortKind::Progress,
        SortKind::DownloadSpeed,
        SortKind::Peers,
        SortKind::Ratio,
    ];

    pub fn cycle(self) -> Self {
        match self {
            SortKind::Name => SortKind::Progress,
            SortKind::Progress => SortKind::DownloadSpeed,
            SortKind::DownloadSpeed => SortKind::Peers,
            SortKind::Peers => SortKind::Ratio,
            SortKind::Ratio => SortKind::Name,
        }
    }

    pub fn label_key(self) -> TextKey {
        match self {
            SortKind::Name => TextKey::SortByName,
            SortKind::Progress => TextKey::SortByProgress,
            SortKind::DownloadSpeed => TextKey::SortByDownloadSpeed,
            SortKind::Peers => TextKey::SortByPeers,
            SortKind::Ratio => TextKey::SortByRatio,
        }
    }
}

/// Derived banner for the selected torrent (master §12.2: banner error/no-peers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    Error,
    NoPeers,
}

/// What the window close button does (master §8.5 Close-to-Tray default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseBehavior {
    HideToTray,
    Exit,
}

/// Stable text-input id for the top-bar search field (Ctrl+F focus target).
pub const SEARCH_ID: &str = "alirin-search";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
    Amoled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddTab {
    Magnet,
    Torrent,
    Http,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilePriority {
    High,
    Normal,
    Low,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TorrentState {
    Downloading,
    Streaming,
    Seeding,
    Paused,
    Error,
    Checking,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TorrentRow {
    pub id: u64,
    /// Engine key: info hash (hex) for torrents, engine id for HTTP downloads.
    /// Empty for rows that never came from the live engine (unit-test fixtures).
    pub info_hash: String,
    pub name: String,
    pub state: TorrentState,
    pub verified_bytes: u64,
    pub total_bytes: u64,
    pub down_speed: f64,
    pub up_speed: f64,
    pub peers: u32,
    pub ratio: f64,
    pub is_stream_only: bool,
    pub is_http: bool,
}

impl TorrentRow {
    pub fn percent(&self) -> f64 {
        if self.total_bytes == 0 {
            0.0
        } else {
            self.verified_bytes as f64 / self.total_bytes as f64
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AddDialogState {
    pub tab: AddTab,
    pub magnet: String,
    pub url: String,
    pub file_path: String,
    pub mode_stream_only: bool,
    pub no_seed: bool,
    pub sequential: bool,
    pub selected_bytes: u64,
}

impl Default for AddDialogState {
    fn default() -> Self {
        Self {
            tab: AddTab::Magnet,
            magnet: String::new(),
            url: String::new(),
            file_path: String::new(),
            mode_stream_only: true,
            no_seed: false,
            sequential: true,
            selected_bytes: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsState {
    pub theme: ThemeMode,
    pub lang: Lang,
    pub dynamic_color: bool,
    pub amoled_black: bool,
    pub keep_screen_on: bool,
    pub close_to_tray: bool,
    pub default_player: String,
    pub global_dl_cap: u64,
    pub global_ul_cap: u64,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            lang: Lang::En,
            dynamic_color: true,
            amoled_black: false,
            keep_screen_on: true,
            close_to_tray: true,
            default_player: String::new(),
            global_dl_cap: 0,
            global_ul_cap: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatusLine {
    pub down: f64,
    pub up: f64,
    pub dht_nodes: u32,
    pub listen_port: u16,
    pub free_space: u64,
}

impl Default for StatusLine {
    fn default() -> Self {
        Self {
            down: 0.0,
            up: 0.0,
            dht_nodes: 0,
            listen_port: 0,
            free_space: 0,
        }
    }
}

/// Storage-cleaner scan results (real on-disk sizes; UI spec "Storage Cleaner").
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CleanerState {
    pub scanning: bool,
    pub categories: Vec<(String, u64)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppState {
    pub view: View,
    pub filter: Filter,
    pub sort: SortKind,
    pub search: String,
    pub search_focused: bool,
    pub lang: Lang,
    pub theme: ThemeMode,
    pub torrents: Vec<TorrentRow>,
    pub selected_id: Option<u64>,
    pub pending_delete: Option<u64>,
    pub window_hidden: bool,
    pub add_dialog_open: bool,
    pub add: AddDialogState,
    pub settings: SettingsState,
    pub onboarding_done: bool,
    pub show_detail: bool,
    pub portable: bool,
    pub status: StatusLine,
    pub self_check_ok: bool,
    pub engine_version: String,
    pub clipboard_magnet: Option<String>,
    pub toast: Option<String>,
    pub cleaner: CleanerState,
    pub file_priorities: std::collections::HashMap<(u64, usize), FilePriority>,
    pub paths: Option<crate::state::portable::AppPaths>,
    pub onboard_page: u8,
    pub detail_tab: u8,
    /// Live piece buckets for the selected torrent (shell + bridge); empty = synthesize
    /// from progress in the detail panel.
    pub selected_piece_buckets: Vec<u8>,
}

impl AppState {
    /// Visible torrents after applying the active filter, search query and sort order.
    pub fn visible_torrents(&self) -> Vec<&TorrentRow> {
        let mut rows: Vec<&TorrentRow> = self
            .torrents
            .iter()
            .filter(|t| matches_filter(t, self.filter))
            .filter(|t| {
                self.search.is_empty()
                    || t.name.to_lowercase().contains(&self.search.to_lowercase())
            })
            .collect();
        rows.sort_by(|a, b| compare_torrents(a, b, self.sort));
        rows
    }

    /// Banner for the currently selected torrent: Error state wins; a downloading
    /// torrent with zero peers surfaces the friendly no-peers banner (master §12.2).
    pub fn banner(&self) -> Option<BannerKind> {
        let t = self.selected()?;
        if t.state == TorrentState::Error {
            Some(BannerKind::Error)
        } else if t.peers == 0
            && matches!(
                t.state,
                TorrentState::Downloading | TorrentState::Streaming | TorrentState::Checking
            )
        {
            Some(BannerKind::NoPeers)
        } else {
            None
        }
    }

    /// True while any live transfer is running (drives Close-to-Tray, §8.5).
    pub fn has_active_transfer(&self) -> bool {
        self.status.down > 0.0
            || self.status.up > 0.0
            || self.torrents.iter().any(|t| {
                matches!(
                    t.state,
                    TorrentState::Downloading | TorrentState::Streaming | TorrentState::Checking
                )
            })
    }

    /// Close-button behavior: hide to tray only when enabled AND transferring.
    pub fn close_behavior(&self) -> CloseBehavior {
        if self.settings.close_to_tray && self.has_active_transfer() {
            CloseBehavior::HideToTray
        } else {
            CloseBehavior::Exit
        }
    }

    pub fn selected(&self) -> Option<&TorrentRow> {
        self.selected_id
            .and_then(|id| self.torrents.iter().find(|t| t.id == id))
    }
}

fn compare_torrents(a: &TorrentRow, b: &TorrentRow, sort: SortKind) -> std::cmp::Ordering {
    let by_name = a
        .name
        .to_lowercase()
        .cmp(&b.name.to_lowercase())
        .then_with(|| a.id.cmp(&b.id));
    match sort {
        SortKind::Name => by_name,
        SortKind::Progress => b
            .percent()
            .partial_cmp(&a.percent())
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| by_name),
        SortKind::DownloadSpeed => b
            .down_speed
            .partial_cmp(&a.down_speed)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| by_name),
        SortKind::Peers => b.peers.cmp(&a.peers).then_with(|| by_name),
        SortKind::Ratio => b
            .ratio
            .partial_cmp(&a.ratio)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| by_name),
    }
}

pub fn matches_filter(t: &TorrentRow, f: Filter) -> bool {
    match f {
        Filter::All => true,
        Filter::Downloading => {
            t.state == TorrentState::Downloading || t.state == TorrentState::Checking
        }
        Filter::Streaming => t.state == TorrentState::Streaming,
        Filter::Seeding => t.state == TorrentState::Seeding,
        Filter::Paused => t.state == TorrentState::Paused || t.state == TorrentState::Error,
        Filter::Http => t.is_http,
    }
}

/// All messages the UI can emit.
#[derive(Debug, Clone)]
pub enum Message {
    Navigate(View),
    SetFilter(Filter),
    SetSort(SortKind),
    CycleSort,
    SearchChanged(String),
    ToggleAddDialog(bool),
    AddTabChanged(AddTab),
    PickFile,
    OpenTorrentFile,
    MagnetChanged(String),
    UrlChanged(String),
    FileChosen(String),
    ToggleStreamOnly(bool),
    ToggleNoSeed(bool),
    ToggleSequential(bool),
    SubmitAdd,
    SelectTorrent(Option<u64>),
    TogglePause(u64),
    PauseAll,
    ResumeAll,
    TogglePauseAll,
    TogglePlay(u64),
    KeepFile(u64),
    DeleteTorrent(u64),
    RequestDelete(u64),
    ConfirmDelete(bool),
    CancelDelete,
    TorrentFileDropped(PathBuf),
    SpacePressed,
    EnterPressed,
    DeletePressed,
    EscapePressed,
    FocusSearch,
    ToggleDetail,
    ClipboardPaste,
    ClipboardText(String),
    ToggleDetailPanel(bool),
    SetTheme(ThemeMode),
    SetLang(Lang),
    ToggleDynamicColor(bool),
    ToggleAmoled(bool),
    ToggleKeepScreenOn(bool),
    ToggleCloseToTray(bool),
    DefaultPlayerChanged(String),
    GlobalDlCapChanged(u64),
    GlobalUlCapChanged(u64),
    OnboardNext,
    OnboardBack,
    SetDetailTab(u8),
    ChoosePlayer,
    SetFilePriority(u64, usize, FilePriority),
    ScanCleaner,
    CleanerScanned(Vec<(String, u64)>),
    ExportConfig,
    ImportConfig,
    ConfigDone(String),
    ConfigLoaded(Result<SettingsState, String>),
    CloseRequested(iced::window::Id),
    TrayOpen,
    TrayToggle,
    TrayQuit,
    WindowFound(Option<iced::window::Id>),
    Tick,
    OnboardDone,
    ClipboardDetected(String),
    PlayerLaunched(String),
    /// Toast text produced by a finished engine operation (shell + bridge).
    EngineNotice(String),
    /// Rows replaced wholesale from the live engine (shell + bridge, M4).
    RowsRefreshed(Vec<TorrentRow>),
    /// Live piece buckets for the selected torrent (shell + bridge).
    PieceMapLoaded(Vec<u8>),
    DismissToast,
    NoOp,
}

impl AppState {
    /// The reducer. State transitions are synchronous; side-effecting actions return `Command`s.
    pub fn update(&mut self, message: Message) -> Command<Message> {
        match message {
            Message::Navigate(v) => {
                self.view = v;
                if v != View::Settings {
                    self.show_detail = false;
                }
                Command::none()
            }
            Message::SetFilter(f) => {
                self.filter = f;
                Command::none()
            }
            Message::SetSort(kind) => {
                self.sort = kind;
                Command::none()
            }
            Message::CycleSort => {
                self.sort = self.sort.cycle();
                Command::none()
            }
            Message::SearchChanged(s) => {
                self.search = s;
                Command::none()
            }
            Message::FocusSearch => {
                self.search_focused = true;
                iced::widget::operation::focus(iced::widget::Id::new(SEARCH_ID))
            }
            Message::ToggleAddDialog(open) => {
                self.add_dialog_open = open;
                if open {
                    self.add = AddDialogState::default();
                }
                Command::none()
            }
            Message::AddTabChanged(t) => {
                self.add.tab = t;
                Command::none()
            }
            Message::PickFile => Command::perform(pick_torrent_file(), std::convert::identity),
            Message::OpenTorrentFile => {
                self.add = AddDialogState::default();
                self.add.tab = AddTab::Torrent;
                self.add_dialog_open = true;
                Command::perform(pick_torrent_file(), std::convert::identity)
            }
            Message::MagnetChanged(s) => {
                self.add.magnet = s;
                Command::none()
            }
            Message::UrlChanged(s) => {
                self.add.url = s;
                Command::none()
            }
            Message::FileChosen(p) => {
                if p.is_empty() {
                    self.toast = Some("No file selected".into());
                } else {
                    self.add.file_path = p.clone();
                    self.add.tab = AddTab::Torrent;
                    self.toast = Some(format!("Selected: {p}"));
                }
                Command::none()
            }
            Message::ToggleStreamOnly(v) => {
                self.add.mode_stream_only = v;
                Command::none()
            }
            Message::ToggleNoSeed(v) => {
                self.add.no_seed = v;
                Command::none()
            }
            Message::ToggleSequential(v) => {
                self.add.sequential = v;
                Command::none()
            }
            Message::SubmitAdd => {
                let valid = match self.add.tab {
                    AddTab::Magnet => self.add.magnet.starts_with("magnet:?"),
                    AddTab::Http => {
                        self.add.url.starts_with("http://") || self.add.url.starts_with("https://")
                    }
                    AddTab::Torrent => !self.add.file_path.is_empty(),
                };
                if valid {
                    // The shell forwards valid adds to the live engine bridge and replaces
                    // this toast with the engine's own result (EngineNotice / RowsRefreshed).
                    self.toast = Some("Adding to engine…".into());
                    self.add_dialog_open = false;
                } else {
                    self.toast = Some("Enter a valid magnet, URL, or .torrent file".into());
                }
                Command::none()
            }
            Message::SelectTorrent(id) => {
                if self.selected_id != id {
                    // Buckets belong to the previous torrent; the shell reloads them.
                    self.selected_piece_buckets.clear();
                }
                self.selected_id = id;
                if id.is_some() {
                    self.show_detail = true;
                }
                Command::none()
            }
            Message::TogglePause(id) => {
                if let Some(t) = self.torrents.iter_mut().find(|t| t.id == id) {
                    t.state = match t.state {
                        TorrentState::Paused | TorrentState::Error => TorrentState::Downloading,
                        _ => TorrentState::Paused,
                    };
                }
                Command::none()
            }
            Message::TogglePlay(id) => {
                // ADR-0101: the shell owns the side effect — it asks the live engine for a
                // loopback stream URL and launches the external player with it, then reports
                // back via PlayerLaunched. The reducer stays pure.
                let _ = id;
                Command::none()
            }
            Message::PauseAll => {
                for t in &mut self.torrents {
                    if t.state != TorrentState::Seeding && t.state != TorrentState::Error {
                        t.state = TorrentState::Paused;
                    }
                }
                Command::none()
            }
            Message::ResumeAll => {
                for t in &mut self.torrents {
                    if t.state == TorrentState::Paused {
                        t.state = TorrentState::Downloading;
                    }
                }
                Command::none()
            }
            Message::TogglePauseAll => {
                if self
                    .torrents
                    .iter()
                    .all(|t| t.state == TorrentState::Paused)
                {
                    self.update(Message::ResumeAll)
                } else {
                    self.update(Message::PauseAll)
                }
            }
            Message::SpacePressed => {
                if let Some(id) = self.selected_id {
                    self.update(Message::TogglePause(id))
                } else {
                    Command::none()
                }
            }
            Message::EnterPressed => {
                if let Some(id) = self.selected_id {
                    self.show_detail = true;
                    self.update(Message::TogglePlay(id))
                } else {
                    Command::none()
                }
            }
            Message::DeletePressed => {
                if let Some(id) = self.selected_id {
                    self.update(Message::RequestDelete(id))
                } else {
                    Command::none()
                }
            }
            Message::EscapePressed => {
                if self.pending_delete.is_some() {
                    self.update(Message::CancelDelete)
                } else if self.add_dialog_open {
                    self.update(Message::ToggleAddDialog(false))
                } else {
                    // §8.5: Esc closes modal / clears selection.
                    self.selected_id = None;
                    self.show_detail = false;
                    Command::none()
                }
            }
            Message::ToggleDetail => {
                self.show_detail = !self.show_detail;
                Command::none()
            }
            Message::ClipboardPaste => Command::perform(read_clipboard(), Message::ClipboardText),
            Message::ClipboardText(text) => {
                use crate::platform::clipboard::{ClipTarget, classify_clipboard};
                match classify_clipboard(&text) {
                    Some(ClipTarget::Magnet(_)) | Some(ClipTarget::Http(_)) => {
                        self.add = AddDialogState::default();
                        match classify_clipboard(&text) {
                            Some(ClipTarget::Http(_)) => {
                                self.add.tab = AddTab::Http;
                                self.add.url = text;
                            }
                            _ => {
                                self.add.tab = AddTab::Magnet;
                                self.add.magnet = text;
                            }
                        }
                        self.add_dialog_open = true;
                        Command::none()
                    }
                    None => {
                        self.toast = Some("Clipboard is not a torrent source".into());
                        Command::none()
                    }
                }
            }
            Message::KeepFile(id) => {
                if let Some(t) = self.torrents.iter_mut().find(|t| t.id == id) {
                    t.is_stream_only = false;
                }
                self.toast = Some("File kept (promoted from Stream-Only cache)".into());
                Command::none()
            }
            Message::DeleteTorrent(id) => {
                self.torrents.retain(|t| t.id != id);
                if self.selected_id == Some(id) {
                    self.selected_id = None;
                    self.show_detail = false;
                }
                Command::none()
            }
            Message::RequestDelete(id) => {
                if self.torrents.iter().any(|t| t.id == id) {
                    self.pending_delete = Some(id);
                }
                Command::none()
            }
            Message::ConfirmDelete(delete_files) => {
                if let Some(id) = self.pending_delete.take() {
                    let cmd = self.update(Message::DeleteTorrent(id));
                    if delete_files {
                        self.toast = Some("Torrent and files removed".into());
                    }
                    cmd
                } else {
                    Command::none()
                }
            }
            Message::CancelDelete => {
                self.pending_delete = None;
                Command::none()
            }
            Message::TorrentFileDropped(path) => {
                let is_torrent = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("torrent"));
                if is_torrent {
                    self.add = AddDialogState::default();
                    self.add.tab = AddTab::Torrent;
                    self.add.file_path = path.to_string_lossy().into_owned();
                    self.add_dialog_open = true;
                    self.toast = Some(format!("Selected: {}", self.add.file_path));
                } else {
                    self.toast = Some("Only .torrent files can be dropped".into());
                }
                Command::none()
            }
            Message::ToggleDetailPanel(v) => {
                self.show_detail = v;
                Command::none()
            }
            Message::SetTheme(tm) => {
                self.theme = tm;
                self.settings.theme = tm;
                Command::none()
            }
            Message::SetLang(l) => {
                self.lang = l;
                self.settings.lang = l;
                Command::none()
            }
            Message::ToggleDynamicColor(v) => {
                self.settings.dynamic_color = v;
                Command::none()
            }
            Message::ToggleAmoled(v) => {
                self.settings.amoled_black = v;
                Command::none()
            }
            Message::ToggleCloseToTray(v) => {
                self.settings.close_to_tray = v;
                Command::none()
            }
            Message::ToggleKeepScreenOn(v) => {
                self.settings.keep_screen_on = v;
                Command::none()
            }
            Message::DefaultPlayerChanged(s) => {
                self.settings.default_player = s;
                Command::none()
            }
            Message::GlobalDlCapChanged(v) => {
                self.settings.global_dl_cap = v;
                Command::none()
            }
            Message::GlobalUlCapChanged(v) => {
                self.settings.global_ul_cap = v;
                Command::none()
            }
            Message::OnboardNext => {
                if self.onboard_page >= 2 {
                    return self.update(Message::OnboardDone);
                }
                self.onboard_page += 1;
                Command::none()
            }
            Message::OnboardBack => {
                self.onboard_page = self.onboard_page.saturating_sub(1);
                Command::none()
            }
            Message::SetDetailTab(tab) => {
                self.detail_tab = tab;
                Command::none()
            }
            Message::ChoosePlayer => {
                Command::perform(pick_player_file(), Message::DefaultPlayerChanged)
            }
            Message::SetFilePriority(id, index, priority) => {
                self.file_priorities.insert((id, index), priority);
                Command::none()
            }
            Message::ScanCleaner => {
                self.cleaner.scanning = true;
                let paths = self.paths.clone();
                Command::perform(scan_cleaner(paths), Message::CleanerScanned)
            }
            Message::CleanerScanned(categories) => {
                self.cleaner.categories = categories;
                self.cleaner.scanning = false;
                Command::none()
            }
            Message::ExportConfig => {
                let settings = self.settings.clone();
                let paths = self.paths.clone();
                Command::perform(export_config(settings, paths), Message::ConfigDone)
            }
            Message::ImportConfig => {
                let paths = self.paths.clone();
                Command::perform(import_config(paths), Message::ConfigLoaded)
            }
            Message::ConfigDone(msg) => {
                self.toast = Some(msg);
                Command::none()
            }
            Message::ConfigLoaded(result) => match result {
                Ok(settings) => {
                    self.theme = settings.theme;
                    self.lang = settings.lang;
                    self.settings = settings;
                    self.toast = Some("Config imported".into());
                    Command::none()
                }
                Err(e) => {
                    self.toast = Some(e);
                    Command::none()
                }
            },
            Message::CloseRequested(id) => match self.close_behavior() {
                // §8.5: Close-to-Tray is on by default only while a transfer runs.
                CloseBehavior::HideToTray => {
                    self.window_hidden = true;
                    iced::window::set_mode(id, iced::window::Mode::Hidden)
                }
                CloseBehavior::Exit => iced::exit(),
            },
            Message::TrayToggle => {
                // §8.5: left-click on the tray icon shows/hides the window.
                if self.window_hidden {
                    iced::window::latest().map(Message::WindowFound)
                } else {
                    iced::window::latest().map(|o| o.map_or(Message::NoOp, Message::CloseRequested))
                }
            }
            Message::TrayOpen => iced::window::latest().map(Message::WindowFound),
            Message::TrayQuit => iced::exit(),
            Message::WindowFound(found) => match found {
                Some(id) => {
                    self.window_hidden = false;
                    Command::batch(vec![
                        iced::window::set_mode(id, iced::window::Mode::Windowed),
                        iced::window::gain_focus(id),
                    ])
                }
                None => {
                    self.window_hidden = false;
                    let (id, _opened) = iced::window::open(iced::window::Settings::default());
                    Command::batch(vec![
                        _opened.discard(),
                        iced::window::set_mode(id, iced::window::Mode::Windowed),
                        iced::window::gain_focus(id),
                    ])
                }
            },
            Message::Tick => Command::none(),
            Message::OnboardDone => {
                self.onboarding_done = true;
                self.view = View::Home;
                Command::none()
            }
            Message::ClipboardDetected(text) => {
                if text.starts_with("magnet:?") {
                    self.clipboard_magnet = Some(text);
                    self.toast = Some("Magnet link detected in clipboard".into());
                }
                Command::none()
            }
            Message::PlayerLaunched(status) => {
                self.toast = Some(status);
                Command::none()
            }
            Message::EngineNotice(text) => {
                self.toast = Some(text);
                Command::none()
            }
            Message::PieceMapLoaded(buckets) => {
                self.selected_piece_buckets = buckets;
                Command::none()
            }
            Message::RowsRefreshed(rows) => {
                self.torrents = rows;
                if let Some(selected) = self.selected_id
                    && !self.torrents.iter().any(|t| t.id == selected)
                {
                    self.selected_id = None;
                }
                Command::none()
            }
            Message::DismissToast => {
                self.toast = None;
                Command::none()
            }
            Message::NoOp => Command::none(),
        }
    }
}

// Side-effecting helpers used by the reducer (kept here so `update` stays the single entry point).
async fn pick_torrent_file() -> Message {
    let path = tokio::task::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("Torrent", &["torrent"])
            .pick_file()
    })
    .await
    .ok()
    .flatten();
    match path {
        Some(p) => Message::FileChosen(p.to_string_lossy().into_owned()),
        None => Message::FileChosen(String::new()),
    }
}

async fn read_clipboard() -> String {
    tokio::task::spawn_blocking(|| {
        arboard::Clipboard::new()
            .and_then(|mut c| c.get_text())
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}

async fn pick_player_file() -> String {
    tokio::task::spawn_blocking(|| {
        rfd::FileDialog::new()
            .add_filter("Executable", &["exe"])
            .pick_file()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}

/// Recursively sum the size of a directory tree (best-effort; unreadable entries count as 0).
fn dir_size(path: &std::path::Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            match entry.metadata() {
                Ok(md) if md.is_dir() => total = total.saturating_add(dir_size(&entry.path())),
                Ok(md) => total = total.saturating_add(md.len()),
                Err(_) => {}
            }
        }
    }
    total
}

/// Scan the real app directories and report category sizes (Storage Cleaner).
async fn scan_cleaner(paths: Option<crate::state::portable::AppPaths>) -> Vec<(String, u64)> {
    tokio::task::spawn_blocking(move || match paths {
        Some(p) => vec![
            ("Cache".to_string(), dir_size(&p.cache_dir)),
            ("Logs".to_string(), dir_size(&p.logs_dir)),
            ("Database".to_string(), dir_size(&p.db_dir)),
            ("Downloads".to_string(), dir_size(&p.default_downloads_dir)),
        ],
        None => Vec::new(),
    })
    .await
    .unwrap_or_default()
}

fn settings_to_ini(s: &SettingsState) -> String {
    format!(
        "theme={}\nlang={}\ndynamic_color={}\namoled_black={}\nkeep_screen_on={}\nclose_to_tray={}\ndefault_player={}\nglobal_dl_cap={}\nglobal_ul_cap={}\n",
        s.theme as u8,
        s.lang.code(),
        s.dynamic_color,
        s.amoled_black,
        s.keep_screen_on,
        s.close_to_tray,
        s.default_player,
        s.global_dl_cap,
        s.global_ul_cap,
    )
}

fn settings_from_ini(text: &str) -> Result<SettingsState, String> {
    use crate::state::i18n::Lang;
    let mut s = SettingsState::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "theme" => {
                s.theme = match value.trim() {
                    "0" => ThemeMode::System,
                    "1" => ThemeMode::Light,
                    "2" => ThemeMode::Dark,
                    "3" => ThemeMode::Amoled,
                    _ => s.theme,
                };
            }
            "lang" => s.lang = Lang::from_code(value.trim()),
            "dynamic_color" => s.dynamic_color = value.trim() == "true",
            "amoled_black" => s.amoled_black = value.trim() == "true",
            "keep_screen_on" => s.keep_screen_on = value.trim() == "true",
            "close_to_tray" => s.close_to_tray = value.trim() == "true",
            "default_player" => s.default_player = value.trim().to_string(),
            "global_dl_cap" => {
                s.global_dl_cap = value.trim().parse().map_err(|_| "bad global_dl_cap")?;
            }
            "global_ul_cap" => {
                s.global_ul_cap = value.trim().parse().map_err(|_| "bad global_ul_cap")?;
            }
            _ => {}
        }
    }
    Ok(s)
}

async fn export_config(
    settings: SettingsState,
    paths: Option<crate::state::portable::AppPaths>,
) -> String {
    tokio::task::spawn_blocking(move || {
        let Some(paths) = paths else {
            return "Export failed: app paths unavailable".to_string();
        };
        let target = paths.root_dir.join("alirin-config.ini");
        match std::fs::write(&target, settings_to_ini(&settings)) {
            Ok(()) => format!("Config exported to {}", target.display()),
            Err(e) => format!("Export failed: {e}"),
        }
    })
    .await
    .unwrap_or_else(|_| "Export failed".to_string())
}

async fn import_config(
    paths: Option<crate::state::portable::AppPaths>,
) -> Result<SettingsState, String> {
    tokio::task::spawn_blocking(move || {
        let Some(paths) = paths else {
            return Err("Import failed: app paths unavailable".to_string());
        };
        let target = paths.root_dir.join("alirin-config.ini");
        let text = std::fs::read_to_string(&target).map_err(|e| format!("Import failed: {e}"))?;
        settings_from_ini(&text)
    })
    .await
    .unwrap_or_else(|_| Err("Import failed".to_string()))
}

impl std::fmt::Display for FilePriority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            FilePriority::High => "High",
            FilePriority::Normal => "Normal",
            FilePriority::Low => "Low",
            FilePriority::Skip => "Skip",
        };
        f.write_str(s)
    }
}

impl std::fmt::Display for Filter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Filter::All => "All",
            Filter::Downloading => "Downloading",
            Filter::Streaming => "Streaming",
            Filter::Seeding => "Seeding",
            Filter::Paused => "Paused",
            Filter::Http => "HTTP",
        };
        f.write_str(s)
    }
}

impl std::fmt::Display for ThemeMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            ThemeMode::System => "System",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
            ThemeMode::Amoled => "Pure AMOLED",
        };
        f.write_str(s)
    }
}

impl std::fmt::Display for Lang {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Lang::En => "English",
            Lang::Id => "Bahasa Indonesia",
        })
    }
}

pub const THEME_CHOICES: &[ThemeMode] = &[
    ThemeMode::System,
    ThemeMode::Light,
    ThemeMode::Dark,
    ThemeMode::Amoled,
];

pub const LANG_CHOICES: &[Lang] = &[Lang::En, Lang::Id];

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> TorrentRow {
        TorrentRow {
            id: 1,
            info_hash: "a".repeat(40),
            name: "Big Buck Bunny 2160p.mkv".into(),
            state: TorrentState::Downloading,
            verified_bytes: 1_850_000_000,
            total_bytes: 3_850_000_000,
            down_speed: 12_400_000.0,
            up_speed: 0.0,
            peers: 42,
            ratio: 0.0,
            is_stream_only: true,
            is_http: false,
        }
    }

    #[test]
    fn piece_map_loaded_stores_buckets_and_selection_clears() {
        let mut s = AppState::default();
        s.torrents.push(sample());
        let _ = s.update(Message::SelectTorrent(Some(1)));
        let _ = s.update(Message::PieceMapLoaded(vec![2, 1, 0]));
        assert_eq!(s.selected_piece_buckets, vec![2, 1, 0]);
        let _ = s.update(Message::SelectTorrent(Some(99)));
        assert!(s.selected_piece_buckets.is_empty());
    }

    #[test]
    fn filter_downloading_matches() {
        let t = sample();
        assert!(matches_filter(&t, Filter::All));
        assert!(matches_filter(&t, Filter::Downloading));
        assert!(!matches_filter(&t, Filter::Seeding));
        assert!(!matches_filter(&t, Filter::Http));
    }

    #[test]
    fn visible_torrents_applies_search() {
        let mut s = AppState::default();
        s.torrents.push(sample());
        s.search = "bunny".into();
        assert_eq!(s.visible_torrents().len(), 1);
        s.search = "ubuntu".into();
        assert_eq!(s.visible_torrents().len(), 0);
    }

    #[test]
    fn submit_add_validates_magnet() {
        let mut s = AppState::default();
        s.add.tab = AddTab::Magnet;
        s.add.magnet = "magnet:?xt=urn:btih:abc".into();
        let _ = s.update(Message::SubmitAdd);
        assert!(s.toast.is_some());
        assert!(!s.add_dialog_open);

        s.add_dialog_open = true;
        s.add.magnet = "not a magnet".into();
        let _ = s.update(Message::SubmitAdd);
        assert!(s.add_dialog_open); // stays open on invalid input
    }

    #[test]
    fn pause_toggles_state() {
        let mut s = AppState::default();
        s.torrents.push(sample());
        let _ = s.update(Message::TogglePause(1));
        assert_eq!(s.torrents[0].state, TorrentState::Paused);
        let _ = s.update(Message::TogglePause(1));
        assert_eq!(s.torrents[0].state, TorrentState::Downloading);
    }

    #[test]
    fn delete_removes_and_clears_selection() {
        let mut s = AppState::default();
        s.torrents.push(sample());
        s.selected_id = Some(1);
        s.show_detail = true;
        // §8.5: deletion goes through the confirmation dialog first.
        let _ = s.update(Message::RequestDelete(1));
        assert_eq!(s.pending_delete, Some(1));
        assert_eq!(s.torrents.len(), 1, "nothing removed before confirmation");
        let _ = s.update(Message::ConfirmDelete(false));
        assert!(s.torrents.is_empty());
        assert_eq!(s.pending_delete, None);
        assert_eq!(s.selected_id, None);
        assert!(!s.show_detail);
    }

    #[test]
    fn keep_file_promotes_stream_only() {
        let mut s = AppState::default();
        s.torrents.push(sample());
        let _ = s.update(Message::KeepFile(1));
        assert!(!s.torrents[0].is_stream_only);
    }

    #[test]
    fn pause_all_and_resume_all() {
        let mut s = AppState::default();
        s.torrents.push(sample());
        let _ = s.update(Message::PauseAll);
        assert_eq!(s.torrents[0].state, TorrentState::Paused);
        let _ = s.update(Message::ResumeAll);
        assert_eq!(s.torrents[0].state, TorrentState::Downloading);
    }

    #[test]
    fn sort_orders_visible_torrents() {
        fn row(
            id: u64,
            name: &str,
            verified: u64,
            down: f64,
            peers: u32,
            ratio: f64,
        ) -> TorrentRow {
            let mut r = sample();
            r.id = id;
            r.name = name.into();
            r.verified_bytes = verified;
            r.total_bytes = 100;
            r.down_speed = down;
            r.peers = peers;
            r.ratio = ratio;
            r
        }
        let mut s = AppState {
            torrents: vec![
                row(1, "Charlie", 90, 10.0, 1, 0.1),
                row(2, "Alpha", 10, 100.0, 5, 2.0),
                row(3, "Bravo", 50, 50.0, 50, 1.0),
            ],
            ..AppState::default()
        };
        let ids = |st: &AppState| {
            st.visible_torrents()
                .iter()
                .map(|t| t.id)
                .collect::<Vec<u64>>()
        };
        assert_eq!(ids(&s), vec![2, 3, 1], "default sort is by name");
        let _ = s.update(Message::SetSort(SortKind::Progress));
        assert_eq!(ids(&s), vec![1, 3, 2]);
        let _ = s.update(Message::SetSort(SortKind::DownloadSpeed));
        assert_eq!(ids(&s), vec![2, 3, 1]);
        let _ = s.update(Message::SetSort(SortKind::Peers));
        assert_eq!(ids(&s), vec![3, 2, 1]);
        let _ = s.update(Message::SetSort(SortKind::Ratio));
        assert_eq!(ids(&s), vec![2, 3, 1]);
        let _ = s.update(Message::CycleSort);
        assert_eq!(s.sort, SortKind::Name, "CycleSort wraps Ratio -> Name");
    }

    #[test]
    fn banner_reflects_error_and_no_peers() {
        let mut s = AppState::default();
        assert_eq!(s.banner(), None, "no selection -> no banner");
        let mut t = sample();
        t.state = TorrentState::Error;
        s.torrents.push(t);
        let _ = s.update(Message::SelectTorrent(Some(1)));
        assert_eq!(s.banner(), Some(BannerKind::Error));
        s.torrents[0].state = TorrentState::Downloading;
        s.torrents[0].peers = 0;
        assert_eq!(s.banner(), Some(BannerKind::NoPeers));
        s.torrents[0].peers = 7;
        assert_eq!(s.banner(), None);
        let _ = s.update(Message::SelectTorrent(None));
        assert_eq!(s.banner(), None);
    }

    #[test]
    fn keyboard_shortcuts_are_pure_transitions() {
        let mut s = AppState::default();
        s.torrents.push(sample());
        let _ = s.update(Message::SelectTorrent(Some(1)));
        assert_eq!(s.selected_id, Some(1));
        assert!(s.show_detail);
        // Space toggles pause on the selection.
        let _ = s.update(Message::SpacePressed);
        assert_eq!(s.torrents[0].state, TorrentState::Paused);
        let _ = s.update(Message::SpacePressed);
        assert_eq!(s.torrents[0].state, TorrentState::Downloading);
        // Ctrl+F focuses the search field (state flag + focus operation).
        let _ = s.update(Message::FocusSearch);
        assert!(s.search_focused);
        // Esc with no modal open clears the selection (master §8.5).
        let _ = s.update(Message::EscapePressed);
        assert!(!s.show_detail);
        assert_eq!(s.selected_id, None, "Esc clears the selection");
        // Del opens the confirmation dialog; Esc cancels it.
        let _ = s.update(Message::SelectTorrent(Some(1)));
        let _ = s.update(Message::DeletePressed);
        assert_eq!(s.pending_delete, Some(1));
        assert_eq!(
            s.torrents.len(),
            1,
            "Del must not delete before confirmation"
        );
        let _ = s.update(Message::EscapePressed);
        assert_eq!(
            s.pending_delete, None,
            "Esc cancels the delete confirmation"
        );
        assert_eq!(s.torrents.len(), 1);
        // Confirming Remove-Only deletes and clears detail state.
        let _ = s.update(Message::DeletePressed);
        let _ = s.update(Message::ConfirmDelete(false));
        assert!(s.torrents.is_empty());
        assert_eq!(s.selected_id, None);
        assert!(!s.show_detail);
        assert_eq!(s.pending_delete, None);
    }

    #[test]
    fn dropped_torrent_file_opens_add_dialog() {
        let mut s = AppState::default();
        let _ = s.update(Message::TorrentFileDropped(PathBuf::from(
            "C:/x/movie.torrent",
        )));
        assert!(s.add_dialog_open);
        assert_eq!(s.add.tab, AddTab::Torrent);
        assert!(s.add.file_path.ends_with("movie.torrent"));
        let _ = s.update(Message::TorrentFileDropped(PathBuf::from("notes.txt")));
        assert_eq!(
            s.toast.as_deref(),
            Some("Only .torrent files can be dropped")
        );
    }

    #[test]
    fn close_behavior_follows_transfer_and_setting() {
        let mut s = AppState::default();
        assert!(s.settings.close_to_tray, "Close to Tray defaults on (§8.5)");
        assert_eq!(
            s.close_behavior(),
            CloseBehavior::Exit,
            "idle app exits on close"
        );
        s.torrents.push(sample()); // Downloading
        assert_eq!(s.close_behavior(), CloseBehavior::HideToTray);
        let _ = s.update(Message::ToggleCloseToTray(false));
        assert_eq!(
            s.close_behavior(),
            CloseBehavior::Exit,
            "setting off always exits"
        );
        let _ = s.update(Message::ToggleCloseToTray(true));
        s.torrents[0].state = TorrentState::Seeding;
        assert_eq!(
            s.close_behavior(),
            CloseBehavior::Exit,
            "zero speeds are not an active transfer"
        );
        s.status.down = 1.0;
        assert_eq!(
            s.close_behavior(),
            CloseBehavior::HideToTray,
            "live speed counts as an active transfer"
        );
    }

    #[test]
    fn tray_toggle_tracks_window_visibility() {
        let mut s = AppState::default();
        assert!(!s.window_hidden, "window starts visible");
        // Showing (or creating) the window clears the hidden flag.
        let _ = s.update(Message::WindowFound(None));
        assert!(!s.window_hidden);
        // Toggle queries the window manager; issuing it must not corrupt state.
        let _ = s.update(Message::TrayToggle);
        assert!(!s.window_hidden);
    }

    #[test]
    fn open_torrent_file_prepares_torrent_tab() {
        let mut s = AppState::default();
        s.add.tab = AddTab::Magnet;
        let _ = s.update(Message::OpenTorrentFile);
        assert!(s.add_dialog_open);
        assert_eq!(s.add.tab, AddTab::Torrent);
    }
}
