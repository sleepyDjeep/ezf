//! App shell: screen state machine, theme, input, image loader, and a worker
//! thread for scans, metadata, launches, and loose review so the UI never
//! blocks.

use crate::attract::{self, IdleTimer};
use crate::bridge::{self, ControllerBridge};
use crate::images::ImageLoader;
use crate::input::{self, Device, InputState};
use crate::screens::bridge_editor::{self, BridgeEditorState};
use crate::screens::details::{self, DetailsState, FixMatchState, PickerState};
use crate::screens::library::{
    self, GameFilter, LibraryEffect, LibraryState, SmartDraft, VIEW_COUNT,
};
use crate::screens::smart_collection;
use crate::screens::osk::{self, OskState, TextTarget};
use crate::screens::review::{self, ReviewState};
use crate::screens::settings::{
    self as settings_screen, SettingsInfoData, SettingsState, SettingsView, ThemeChoice,
};
use crate::screens::sort_filter;
use crate::screens::theme_editor::{self, ThemeEditorState};
use crate::theme::{self, Theme, DEFAULT_THEME_NAME};
use crate::widgets::{self, Hint};
use eframe::egui::{self, RichText};
use egui_pad::{Action, EguiPad, PadConfig};
use ezf_core::meta::http::ReqwestHttp;
use ezf_core::meta::igdb::IgdbGame;
use ezf_core::meta::{self, MetaProgress, MetaSummary, ScrapeConfig};
use ezf_core::model::{
    BridgeMode, BridgeProfile, BrowsingMode, Collection, GameEntry, GameStatus, LaunchOptions,
    Layout, LibraryView, LooseCandidate, PlaySession, SortKey, Tag, UserPrefs,
};
use ezf_core::process::{self, TrackTarget, Watch, WatchOutcome};
use ezf_core::scan::{self, loose, Progress as ScanProgress, ScanConfig, ScanSummary};
use ezf_core::{now_unix, DataPaths, db, repo, settings};
use rusqlite::Connection;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

/// Settings keys used by the shell.
pub const SETTING_WINDOW_MODE: &str = "window_mode";
pub const SETTING_ACTIVE_THEME: &str = "active_theme";
pub const SETTING_SORT: &str = "sort";
pub const SETTING_IGDB_CLIENT_ID: &str = "igdb_client_id";
pub const SETTING_IGDB_CLIENT_SECRET: &str = "igdb_client_secret";
pub const SETTING_GROUP_SERIES: &str = "group_series";

/// Messages from the UI to the worker thread.
pub enum Command {
    /// Scan the library (Steam, Epic, GOG, loose installs).
    Scan,
    /// Fetch metadata for games that need it (uses saved IGDB credentials).
    Scrape,
    /// Load the game list from the database and send it to the UI.
    LoadLibrary,
    /// Save one setting value.
    SetSetting { key: String, value: String },
    /// Save the interest stars (0..=5) for a game.
    SetInterest { game_id: i64, interest: u8 },
    /// Hide or unhide a game.
    SetHidden { game_id: i64, hidden: bool },
    /// Pin or unpin a game in Favorites.
    SetFavorite { game_id: i64, favorite: bool },
    /// Save the bridge profile and switch for one game.
    SetGameBridge {
        game_id: i64,
        profile_id: Option<i64>,
        mode: BridgeMode,
    },
    /// Insert a new bridge profile or update a custom one.
    SaveBridgeProfile { profile: BridgeProfile },
    /// Delete a custom bridge profile.
    DeleteBridgeProfile { id: i64 },
    /// Copy a bridge profile under a new name.
    DuplicateBridgeProfile { id: i64 },
    /// Set or clear a custom cover / background. `None` clears it.
    SetArt {
        game_id: i64,
        background: bool,
        path: Option<String>,
    },
    /// Start a game and record the launch.
    Launch { game_id: i64 },
    /// The watched game process was seen.
    GameRunning { session_id: i64 },
    /// The watched game process ended at `ended_at`.
    GameExited { session_id: i64, ended_at: i64 },
    /// Close the open play session and stop the worker.
    Shutdown { done: Sender<()> },
    /// Ask for metadata again for one game, then fetch pending metadata.
    RefreshOne { game_id: i64 },
    /// Search IGDB for a title (Fix match).
    IgdbSearch { query: String },
    /// Save a manual IGDB match for a game.
    FixMatch { game_id: i64, igdb_id: i64 },
    /// Load loose-install candidates for review.
    LoadCandidates,
    /// Accept a loose candidate as a Loose game.
    AcceptCandidate { path: String },
    /// Accept a candidate but use another exe in its folder.
    AcceptOtherExe {
        candidate_path: String,
        exe_path: String,
    },
    /// Dismiss a loose candidate.
    DismissCandidate { path: String },
    /// List the exe files in a folder (review: pick a different exe).
    FolderExes {
        candidate_path: String,
        folder: String,
    },
    /// Load settings screen data: scan roots, dismissed paths, counts, themes.
    LoadSettingsInfo,
    /// Save the scan roots list.
    SetScanRoots(Vec<String>),
    /// Save IGDB client ID and secret.
    SaveIgdb { client_id: String, secret: String },
    /// Test the typed (or saved) IGDB credentials.
    TestIgdb { client_id: String, secret: String },
    /// Ask for metadata again for every game, then fetch pending metadata.
    RefreshAll,
    /// Undo one dismissed loose-install path.
    Undismiss { path: String },
    /// Load collections and their game membership.
    LoadCollections,
    /// Create a collection with a name.
    CreateCollection { name: String },
    /// Add a game to a collection.
    AddToCollection { collection_id: i64, game_id: i64 },
    /// Remove a game from a collection.
    RemoveFromCollection { collection_id: i64, game_id: i64 },
    /// Save the smart shelves shown on the All view.
    SetShelves(Vec<String>),
    /// Save launch options for one game.
    SetLaunchOptions { options: LaunchOptions },
    /// Add a game by hand as Source::Manual.
    AddManualGame { exe_path: String, title: String },
    /// Back up the database now.
    BackupNow,
    /// Restore a backup file over the database (worker closes the DB first).
    RestoreBackup { path: String },
    /// Export user data JSON to a path (empty uses the default file).
    ExportUserData { path: String },
    /// Import user data JSON from a path.
    ImportUserData { path: String },
    /// Set the status of a game.
    SetStatus { game_id: i64, status: GameStatus },
    /// Save the notes of a game.
    SetNotes { game_id: i64, notes: String },
    /// Add a tag to a game, creating it when its name is new.
    AddTag { game_id: i64, name: String },
    /// Remove a tag from a game.
    RemoveTag { game_id: i64, tag_id: i64 },
    /// Delete a tag from every game.
    DeleteTag { tag_id: i64 },
    /// Load the last finished play sessions for a game.
    LoadSessions(i64),
    /// Create a smart collection with rules.
    CreateSmartCollection { name: String, rules: GameFilter },
    /// Rename and re-rule a smart collection.
    UpdateSmartCollection {
        id: i64,
        name: String,
        rules: GameFilter,
    },
    /// Delete any collection (manual or smart).
    DeleteCollection { id: i64 },
    /// Add several games to one manual collection.
    BulkAddToCollection {
        collection_id: i64,
        game_ids: Vec<i64>,
    },
    /// Set the status of several games.
    BulkSetStatus {
        status: GameStatus,
        game_ids: Vec<i64>,
    },
    /// Add one tag to several games.
    BulkAddTag { name: String, game_ids: Vec<i64> },
    /// Hide or unhide several games.
    BulkSetHidden { game_ids: Vec<i64>, hidden: bool },
}

/// Collections and the game ids in each collection, sent to the UI.
pub struct CollectionData {
    pub collections: Vec<Collection>,
    pub game_collections: HashMap<i64, Vec<i64>>,
    pub tags: Vec<Tag>,
    pub game_tags: HashMap<i64, Vec<i64>>,
}

/// Last finished play sessions of one game, with the total count.
pub struct SessionData {
    pub sessions: Vec<PlaySession>,
    pub total: usize,
}

/// A finished launch: which game and when.
#[derive(Debug, Clone)]
pub struct LaunchDone {
    pub game_id: i64,
    pub title: String,
    pub started_at: i64,
}

/// Messages from the worker thread back to the UI.
pub enum Event {
    ScanProgress(ScanProgress),
    ScanDone(Result<ScanSummary, String>),
    MetaProgress(MetaProgress),
    MetaDone(Result<MetaSummary, String>),
    Library(Result<Vec<GameEntry>, String>),
    /// A launch finished; Ok carries the game details.
    Launched(Result<LaunchDone, String>),
    /// The process of a launched game was seen.
    GameRunning { game_id: i64 },
    /// A tracked game ended, or never started.
    GameExited {
        game_id: i64,
        duration_secs: i64,
        started: bool,
    },
    /// A bridge profile was saved: the row id, or an error line.
    BridgeProfileSaved(Result<i64, String>),
    /// Result of a bridge profile list action (delete or copy): a fresh
    /// status line, or an error line.
    BridgeProfileAction(Result<String, String>),
    /// IGDB search results for Fix match.
    IgdbResults(Result<Vec<IgdbGame>, String>),
    /// Loose candidates for the review screen.
    Candidates(Result<Vec<LooseCandidate>, String>),
    /// Exe files in a candidate folder.
    FolderExes {
        candidate_path: String,
        exes: Result<Vec<String>, String>,
    },
    /// Data for the settings screen.
    SettingsInfo(Box<SettingsInfoData>),
    /// Collections and membership.
    Collections(Result<CollectionData, String>),
    /// Play sessions for one game.
    Sessions {
        game_id: i64,
        result: Result<SessionData, String>,
    },
    /// Result of the IGDB connection test: a pass line or the error.
    IgdbTest(Result<String, String>),
    /// A short line for the user.
    Message(String),
    /// A backup restore finished; the worker stopped using the database.
    RestoreDone(Result<String, String>),
}

/// Screens of the app. One screen shows at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Screen {
    Loading,
    Library,
    SortFilter,
    Details,
    Review,
    FilePicker,
    FixMatch,
    Settings,
    ThemeEditor,
    BridgeEditor,
    SmartCollectionEditor,
}

/// Data read before the window is created: database connection, saved
/// window mode, active theme name, per-view layouts, sort key, and whether
/// IGDB credentials are saved.
pub struct Startup {
    pub paths: DataPaths,
    pub conn: Option<Connection>,
    pub fullscreen: bool,
    /// True when Windows started EZF at sign-in and it should open minimized.
    pub start_minimized: bool,
    pub active_theme: String,
    pub has_credentials: bool,
    pub layouts: [Layout; VIEW_COUNT],
    pub browsing: [BrowsingMode; VIEW_COUNT],
    pub sort: SortKey,
    pub bridge_on: bool,
    pub bridge_profiles: Vec<BridgeProfile>,
    pub bridge_default_profile: Option<i64>,
    pub attract_on: bool,
    pub attract_idle_secs: u32,
    pub kiosk_on: bool,
    pub shelves: Vec<String>,
    pub play_next: Vec<i64>,
    pub group_series: bool,
    pub startup_error: Option<String>,
}

/// True when EZF was started by the Windows startup entry and should open
/// minimized in the taskbar. Kiosk mode and a startup error keep the window
/// visible.
fn starts_minimized(startup_launch: bool, kiosk_on: bool, has_startup_error: bool) -> bool {
    startup_launch && !kiosk_on && !has_startup_error
}

impl Startup {
    /// Read the saved state before the window exists. `startup_launch` is true
    /// when the arguments include `--startup` (see `is_startup_launch`).
    pub fn load(startup_launch: bool) -> Self {
        let paths = DataPaths::for_app();
        let mut startup = Self {
            paths: paths.clone(),
            conn: None,
            fullscreen: true,
            start_minimized: false,
            active_theme: DEFAULT_THEME_NAME.to_string(),
            has_credentials: false,
            layouts: [Layout::Tiles; VIEW_COUNT],
            browsing: [BrowsingMode::Scroll; VIEW_COUNT],
            sort: SortKey::Title,
            bridge_on: false,
            bridge_profiles: Vec::new(),
            bridge_default_profile: None,
            attract_on: false,
            attract_idle_secs: 120,
            kiosk_on: false,
            shelves: ezf_core::settings::default_shelves(),
            play_next: Vec::new(),
            group_series: false,
            startup_error: None,
        };
        if let Err(e) = paths.ensure() {
            startup.startup_error = Some(format!("Cannot create the data folder: {e}"));
            return startup;
        }
        match db::open(&paths.db()) {
            Ok(conn) => {
                let window_mode = settings::get(&conn, SETTING_WINDOW_MODE)
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                // EZF starts fullscreen. Windowed is a remembered choice.
                startup.fullscreen = !window_mode.eq_ignore_ascii_case("windowed");
                startup.active_theme = settings::get(&conn, SETTING_ACTIVE_THEME)
                    .ok()
                    .flatten()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| DEFAULT_THEME_NAME.to_string());
                startup.sort = settings::get(&conn, SETTING_SORT)
                    .ok()
                    .flatten()
                    .and_then(|s| SortKey::parse(&s))
                    .unwrap_or(SortKey::Title);
                for view in LibraryView::ALL {
                    let index = library::view_index(view);
                    startup.layouts[index] = settings::layout_for_view(&conn, view).unwrap_or(Layout::Tiles);
                    startup.browsing[index] = settings::browsing_mode_for_view(&conn, view)
                        .unwrap_or(BrowsingMode::Scroll);
                }
                startup.bridge_on = settings::get(&conn, bridge::SETTING_CONTROLLER_BRIDGE)
                    .ok()
                    .flatten()
                    .map(|v| matches!(v.as_str(), "kbm" | "on"))
                    .unwrap_or(false);
                startup.bridge_profiles = repo::list_bridge_profiles(&conn).unwrap_or_default();
                startup.bridge_default_profile =
                    settings::get(&conn, bridge::SETTING_DEFAULT_BRIDGE_PROFILE)
                        .ok()
                        .flatten()
                        .and_then(|v| v.trim().parse::<i64>().ok());
                startup.attract_on = settings::attract_mode(&conn).unwrap_or(false);
                startup.attract_idle_secs = settings::attract_idle_secs(&conn).unwrap_or(120);
                startup.kiosk_on = settings::kiosk_mode(&conn).unwrap_or(false);
                startup.shelves = settings::shelves(&conn).unwrap_or_else(|_| {
                    ezf_core::settings::default_shelves()
                });
                startup.play_next = settings::play_next(&conn).unwrap_or_default();
                startup.group_series = settings::get(&conn, SETTING_GROUP_SERIES)
                    .ok()
                    .flatten()
                    .map(|v| v == "on")
                    .unwrap_or(false);
                // Close sessions left open by a crash or power loss.
                let _ = repo::close_open_sessions(&conn, now_unix());
                startup.has_credentials = credentials_saved(&conn);
                startup.conn = Some(conn);
            }
            Err(e) => {
                startup.startup_error = Some(format!("Cannot open the database: {e}"));
            }
        }
        // A Windows startup launch opens minimized so it waits in the taskbar
        // until it is wanted. Kiosk mode and startup errors keep the window up.
        startup.start_minimized = starts_minimized(
            startup_launch,
            startup.kiosk_on,
            startup.startup_error.is_some(),
        );
        startup
    }
}

/// Bindings for the default profile: the chosen default, else the built-in.
fn idle_bindings(profiles: &[BridgeProfile], default_id: Option<i64>) -> bridge::Bindings {
    let picked = default_id
        .and_then(|id| profiles.iter().find(|p| p.id == id))
        .or_else(|| profiles.iter().find(|p| p.builtin));
    match picked {
        Some(profile) => bridge::Bindings::from_profile(profile),
        None => bridge::Bindings::builtin(),
    }
}

/// True for worker messages that report a failed action.
fn is_error_message(message: &str) -> bool {
    message.starts_with("Could not") || message.contains("failed")
}

/// Update the Settings manual-add status line from a worker message. A
/// success message clears the "Adding game..." status; a failure keeps the
/// error text.
fn update_manual_status(status: &mut String, message: &str) {
    if message.starts_with("Could not add manual game") {
        *status = message.to_string();
    } else if message.starts_with("Added game by hand") {
        status.clear();
    }
}

/// Bring the EZF window back from the launch minimize. The egui viewport
/// commands cover the normal path; this Win32 call also restores the window
/// when no egui frame runs while it is minimized. The window is restored
/// only when it is minimized, so a window the user already restored stays
/// where it is.
fn restore_main_window() {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use std::sync::atomic::{AtomicIsize, Ordering};
        type Hwnd = *mut c_void;
        type Bool = i32;
        static FOUND: AtomicIsize = AtomicIsize::new(0);

        unsafe extern "system" {
            fn EnumWindows(cb: unsafe extern "system" fn(Hwnd, isize) -> Bool, lparam: isize) -> Bool;
            fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
            fn IsWindowVisible(hwnd: Hwnd) -> Bool;
            fn IsIconic(hwnd: Hwnd) -> Bool;
            fn GetWindow(hwnd: Hwnd, cmd: u32) -> Hwnd;
            fn ShowWindow(hwnd: Hwnd, cmd: i32) -> Bool;
            fn SetForegroundWindow(hwnd: Hwnd) -> Bool;
        }

        unsafe extern "system" fn visit(hwnd: Hwnd, _lparam: isize) -> Bool {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            // Top-level, unowned, visible window of this process.
            if pid == std::process::id()
                && unsafe { IsWindowVisible(hwnd) } != 0
                && unsafe { GetWindow(hwnd, 4) }.is_null()
            {
                FOUND.store(hwnd as isize, Ordering::SeqCst);
                return 0;
            }
            1
        }

        unsafe {
            let _ = EnumWindows(visit, 0);
            let hwnd = FOUND.load(Ordering::SeqCst) as Hwnd;
            if !hwnd.is_null() && IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, 9); // SW_RESTORE
                SetForegroundWindow(hwnd);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = ();
    }
}

fn credentials_saved(conn: &Connection) -> bool {
    let read = |key: &str| {
        settings::get(conn, key)
            .ok()
            .flatten()
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    };
    read(SETTING_IGDB_CLIENT_ID) && read(SETTING_IGDB_CLIENT_SECRET)
}

fn igdb_credentials(conn: &Connection) -> (String, String) {
    let read = |key: &str| {
        settings::get(conn, key)
            .ok()
            .flatten()
            .unwrap_or_default()
    };
    (
        read(SETTING_IGDB_CLIENT_ID),
        read(SETTING_IGDB_CLIENT_SECRET),
    )
}

fn scrape_config(paths: &DataPaths, client_id: String, secret: String) -> ScrapeConfig {
    let mut config = ScrapeConfig::new(paths.art());
    if !client_id.trim().is_empty() && !secret.trim().is_empty() {
        config = config.with_igdb(client_id, secret);
    }
    config
}

/// Fetch metadata for pending games. `require_credentials` is true for a full
/// scrape (a missing login is an error); a single-game refresh still runs the
/// Steam-only path without credentials.
fn run_scrape(
    conn: &Connection,
    paths: &DataPaths,
    events: &Sender<Event>,
    ctx: &egui::Context,
    require_credentials: bool,
) -> Result<MetaSummary, String> {
    let (client_id, secret) = igdb_credentials(conn);
    let missing = client_id.trim().is_empty() || secret.trim().is_empty();
    if missing && require_credentials {
        return Err("IGDB credentials are not set yet".into());
    }
    let http = ReqwestHttp::new().map_err(|e| e.to_string())?;
    let config = scrape_config(paths, client_id, secret);
    meta::scrape_pending(conn, &http, &config, &mut |p| {
        let _ = events.send(Event::MetaProgress(p));
        ctx.request_repaint();
    })
    .map_err(|e| e.to_string())
}

/// Send the full game list to the UI (used inside the worker after a change).
fn send_library(conn: &Connection, events: &Sender<Event>) {
    let result = repo::list_games(conn).map_err(|e| e.to_string());
    let _ = events.send(Event::Library(result));
}

/// Send the loose candidate list to the UI.
fn send_candidates(conn: &Connection, events: &Sender<Event>) {
    let result = loose::list_candidates(conn).map_err(|e| e.to_string());
    let _ = events.send(Event::Candidates(result));
}

/// Open a folder in the system file manager.
fn open_folder(dir: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        Err("only supported on Windows".into())
    }
}

/// Open an http(s) link in the default browser.
fn open_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("only web links can open".into());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("only supported on Windows".into())
    }
}

/// Theme files in the user themes folder plus the built-in default.
fn theme_choices(themes_dir: &std::path::Path) -> Vec<ThemeChoice> {
    let mut out = vec![ThemeChoice {
        id: DEFAULT_THEME_NAME.to_string(),
        label: theme::DEFAULT_THEME_LABEL.into(),
    }];
    if let Ok(read) = std::fs::read_dir(themes_dir) {
        for entry in read.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let is_toml = path
                .extension()
                .map(|e| e.to_string_lossy().eq_ignore_ascii_case("toml"))
                .unwrap_or(false);
            if !is_toml {
                continue;
            }
            let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().to_string()) else {
                continue;
            };
            if stem.eq_ignore_ascii_case(DEFAULT_THEME_NAME) {
                continue;
            }
            let label = Theme::load_file(&path)
                .map(|t| t.name)
                .unwrap_or_else(|_| format!("{stem} (bad file)"));
            out.push(ThemeChoice { id: stem, label });
        }
    }
    out[1..].sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    out
}

/// Collect everything the settings screen shows.
fn settings_info(conn: &Connection, paths: &DataPaths) -> SettingsInfoData {
    let (igdb_client_id, igdb_client_secret) = igdb_credentials(conn);
    SettingsInfoData {
        scan_roots: settings::scan_roots(conn).unwrap_or_default(),
        dismissed: repo::list_dismissed(conn).unwrap_or_default(),
        needs_metadata: repo::count_needing_metadata(conn).unwrap_or(0),
        themes: theme_choices(&paths.themes()),
        igdb_client_id,
        igdb_client_secret,
        layouts: LibraryView::ALL.map(|view| {
            settings::layout_for_view(conn, view).unwrap_or(Layout::Tiles)
        }),
        browsing: LibraryView::ALL.map(|view| {
            settings::browsing_mode_for_view(conn, view).unwrap_or(BrowsingMode::Scroll)
        }),
        bridge_profiles: repo::list_bridge_profiles(conn).unwrap_or_default(),
        default_bridge_profile: settings::get(conn, bridge::SETTING_DEFAULT_BRIDGE_PROFILE)
            .ok()
            .flatten()
            .and_then(|v| v.trim().parse::<i64>().ok()),
        bridge_always_on: settings::get(conn, bridge::SETTING_BRIDGE_DEFAULT_MODE)
            .ok()
            .flatten()
            .map(|v| v == "always")
            .unwrap_or(false),
        attract_on: settings::attract_mode(conn).unwrap_or(false),
        attract_idle_secs: settings::attract_idle_secs(conn).unwrap_or(120),
        kiosk_on: settings::kiosk_mode(conn).unwrap_or(false),
        shelves: settings::shelves(conn).unwrap_or_else(|_| ezf_core::settings::default_shelves()),
        tags: repo::list_tags(conn).unwrap_or_default(),
        group_series: settings::get(conn, SETTING_GROUP_SERIES)
            .ok()
            .flatten()
            .map(|v| v == "on")
            .unwrap_or(false),
        backups: repo::list_backups(&paths.backups())
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect(),
        startup_enabled: ezf_core::startup::start_with_windows_enabled(),
        log_text: ezf_core::log::text(),
        virtual_pad_status: String::new(),
    }
}

/// Collections plus the collection ids that contain each game.
fn collection_data(conn: &Connection) -> ezf_core::Result<CollectionData> {
    let collections = repo::list_collections(conn)?;
    let mut game_collections: HashMap<i64, Vec<i64>> = HashMap::new();
    for entry in repo::list_games(conn)? {
        let ids = repo::collection_ids_for_game(conn, entry.game.id)?;
        if !ids.is_empty() {
            game_collections.insert(entry.game.id, ids);
        }
    }
    Ok(CollectionData {
        collections,
        game_collections,
        tags: repo::list_tags(conn)?,
        game_tags: repo::all_game_tags(conn)?,
    })
}

/// Send fresh collections and membership to the UI.
fn send_collections(conn: &Connection, events: &Sender<Event>) {
    let result = collection_data(conn).map_err(|e| e.to_string());
    let _ = events.send(Event::Collections(result));
}

/// Send fresh settings data to the UI.
fn send_settings_info(conn: &Connection, paths: &DataPaths, events: &Sender<Event>) {
    let _ = events.send(Event::SettingsInfo(Box::new(settings_info(conn, paths))));
}

/// One play session in the worker.
struct ActiveSession {
    session_id: i64,
    game_id: i64,
    started_at: i64,
    /// True once the game process was seen, or when there is no process to
    /// watch.
    started: bool,
    cancel: Arc<AtomicBool>,
}

impl ActiveSession {
    /// Stop the watcher and close the DB row at `ended_at`. A game that never
    /// started adds no time. Returns the seconds added.
    fn finish(self, conn: &Connection, ended_at: i64) -> ezf_core::Result<i64> {
        self.cancel.store(true, Ordering::SeqCst);
        let duration = process::session_duration(self.started_at, ended_at, self.started);
        repo::finish_session(conn, self.session_id, ended_at, duration)
    }
}

/// Close the active session at `ended_at`. Returns the seconds added.
fn close_active_session(
    conn: &Connection,
    active: &mut Option<ActiveSession>,
    ended_at: i64,
) -> ezf_core::Result<i64> {
    match active.take() {
        Some(session) => session.finish(conn, ended_at),
        None => Ok(0),
    }
}

/// Mark the watched session as running and let the bridge inject. Returns the
/// game id, or `None` when the report is for an older session.
fn mark_session_running(
    active: &mut Option<ActiveSession>,
    bridge: &ControllerBridge,
    session_id: i64,
    conn: &Connection,
) -> Option<i64> {
    let session = active.as_mut().filter(|s| s.session_id == session_id)?;
    session.started = true;
    bridge.set_game_active(true);
    let game_id = session.game_id;
    // A None or Backlog game moves to Playing when its process is seen.
    if let Err(e) = repo::promote_status_on_launch(conn, game_id) {
        ezf_core::log::push("launch", &format!("Could not update status on launch: {e}"));
    }
    Some(game_id)
}

/// Close the watched session and stop the bridge. A report for an older
/// session is ignored. Returns the game id, whether the game started, and
/// the save result.
fn finish_session_update(
    conn: &Connection,
    active: &mut Option<ActiveSession>,
    bridge: &ControllerBridge,
    session_id: i64,
    ended_at: i64,
) -> Option<(i64, bool, ezf_core::Result<i64>)> {
    let session = active.as_ref().filter(|s| s.session_id == session_id)?;
    let game_id = session.game_id;
    let started = session.started;
    let result = close_active_session(conn, active, ended_at);
    bridge.end_session();
    Some((game_id, started, result))
}

/// Bindings for the saved default profile, else the built-in mapping.
fn default_bridge_bindings(conn: &Connection) -> bridge::Bindings {
    let profiles = repo::list_bridge_profiles(conn).unwrap_or_default();
    let default_id = settings::get(conn, bridge::SETTING_DEFAULT_BRIDGE_PROFILE)
        .ok()
        .flatten()
        .and_then(|v| v.trim().parse::<i64>().ok());
    idle_bindings(&profiles, default_id)
}

/// Decide whether the bridge runs for this game and with which bindings.
fn bridge_for_game(conn: &Connection, prefs: &UserPrefs) -> (bool, bridge::Bindings) {
    let read = |key: &str| settings::get(conn, key).ok().flatten().unwrap_or_default();
    let bridge_on = matches!(read(bridge::SETTING_CONTROLLER_BRIDGE).as_str(), "kbm" | "on");
    let always_on = read(bridge::SETTING_BRIDGE_DEFAULT_MODE) == "always";
    let enabled = match prefs.bridge_mode {
        BridgeMode::On => true,
        BridgeMode::Off => false,
        BridgeMode::Default => bridge_on || always_on,
    };
    let bindings = prefs
        .bridge_profile_id
        .and_then(|id| repo::get_bridge_profile(conn, id).ok().flatten())
        .map(|p| bridge::Bindings::from_profile(&p))
        .unwrap_or_else(|| default_bridge_bindings(conn));
    (enabled, bindings)
}

/// Poll a launched game's process once a second and report start and exit
/// to the worker. The worker applies the bridge state and the play session,
/// so a minimized window never delays them.
fn spawn_watcher(
    target: TrackTarget,
    session_id: i64,
    started_at: i64,
    cancel: Arc<AtomicBool>,
    cmd_tx: Sender<Command>,
) {
    thread::spawn(move || {
        let mut watch = Watch::new(target, started_at);
        let mut reported_running = false;
        loop {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(std::time::Duration::from_millis(1000));
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            let snapshot = process::snapshot();
            let running = process::is_running(&watch.target, &snapshot);
            let now = now_unix();
            match watch.poll(now, running) {
                WatchOutcome::Starting => {}
                WatchOutcome::Running => {
                    if !reported_running {
                        reported_running = true;
                        if cmd_tx.send(Command::GameRunning { session_id }).is_err() {
                            return;
                        }
                    }
                }
                WatchOutcome::Exited { .. } => {
                    let _ = cmd_tx.send(Command::GameExited {
                        session_id,
                        ended_at: now,
                    });
                    return;
                }
            }
        }
    });
}

/// Worker thread loop. Owns the database connection and runs scans, metadata,
/// launches, and loose review off the UI thread.
fn worker_loop(
    conn: Connection,
    paths: DataPaths,
    bridge: ControllerBridge,
    cmd_tx: Sender<Command>,
    commands: Receiver<Command>,
    events: Sender<Event>,
    ctx: egui::Context,
) {
    let mut active_session: Option<ActiveSession> = None;
    while let Ok(command) = commands.recv() {
        match command {
            Command::Scan => {
                ezf_core::log::push("scan", "Scan started");
                let result = (|| -> ezf_core::Result<ScanSummary> {
                    let config = ScanConfig::detect(&conn)?;
                    scan::scan_all(&conn, &config, &mut |p| {
                        let _ = events.send(Event::ScanProgress(p));
                        ctx.request_repaint();
                    })
                })();
                match &result {
                    Ok(s) => ezf_core::log::push(
                        "scan",
                        &format!(
                            "Scan finished: Steam {}, Epic {}, GOG {}, {} loose candidates, {} missing",
                            s.steam, s.epic, s.gog, s.loose_candidates_added, s.marked_missing
                        ),
                    ),
                    Err(_) => ezf_core::log::push("scan", "Scan failed"),
                }
                let _ = events.send(Event::ScanDone(result.map_err(|e| e.to_string())));
                send_settings_info(&conn, &paths, &events);
                ctx.request_repaint();
            }
            Command::Scrape => {
                ezf_core::log::push("scrape", "Metadata fetch started");
                let result = run_scrape(&conn, &paths, &events, &ctx, true);
                match &result {
                    Ok(s) => ezf_core::log::push(
                        "scrape",
                        &format!(
                            "Metadata fetch finished: {} ok, {} skipped, {} failed",
                            s.succeeded, s.skipped, s.failed
                        ),
                    ),
                    Err(_) => ezf_core::log::push("scrape", "Metadata fetch failed"),
                }
                let _ = events.send(Event::MetaDone(result));
                send_settings_info(&conn, &paths, &events);
                ctx.request_repaint();
            }
            Command::LoadLibrary => {
                let result = repo::list_games(&conn).map_err(|e| e.to_string());
                let _ = events.send(Event::Library(result));
                ctx.request_repaint();
            }
            Command::SetSetting { key, value } => {
                match settings::set(&conn, &key, &value) {
                    Ok(()) => {
                        if key == bridge::SETTING_CONTROLLER_BRIDGE {
                            bridge.set_enabled(matches!(value.as_str(), "kbm" | "on"));
                        } else if key == bridge::SETTING_DEFAULT_BRIDGE_PROFILE {
                            bridge.set_idle_bindings(default_bridge_bindings(&conn));
                        }
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not save {key}: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::SetInterest { game_id, interest } => {
                match repo::set_interest(&conn, game_id, interest) {
                    Ok(()) => {
                        let _ = events.send(Event::Message(format!("Interest: {interest} star(s)")));
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not save stars: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::SetHidden { game_id, hidden } => {
                match repo::set_hidden(&conn, game_id, hidden) {
                    Ok(()) => {
                        let _ = events.send(Event::Message(if hidden {
                            "Hidden. Find the game in the Hidden view.".into()
                        } else {
                            "Game is back in the library.".into()
                        }));
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not hide game: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::SetFavorite { game_id, favorite } => {
                match repo::set_favorite(&conn, game_id, favorite) {
                    Ok(()) => {
                        let _ = events.send(Event::Message(if favorite {
                            "Added to Favorites.".into()
                        } else {
                            "Removed from Favorites.".into()
                        }));
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!(
                            "Could not save favorite: {e}"
                        )));
                    }
                }
                ctx.request_repaint();
            }
            Command::SetArt {
                game_id,
                background,
                path,
            } => {
                let picked = path.is_some();
                let result = (|| -> ezf_core::Result<()> {
                    let prefs = repo::get_prefs(&conn, game_id)?;
                    let (cover, bg) = if background {
                        (prefs.custom_cover, path)
                    } else {
                        (path, prefs.custom_background)
                    };
                    repo::set_custom_art(&conn, game_id, cover.as_deref(), bg.as_deref())
                })();
                match result {
                    Ok(()) => {
                        let _ = events.send(Event::Message(if picked {
                            "Custom art saved.".into()
                        } else {
                            "Custom art cleared.".into()
                        }));
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not save art: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::Launch { game_id } => {
                // Stop tracking an earlier game before this launch.
                if active_session.is_some() {
                    if let Err(e) = close_active_session(&conn, &mut active_session, now_unix()) {
                        let _ =
                            events.send(Event::Message(format!("Could not save play time: {e}")));
                    }
                    bridge.end_session();
                }
                let result =
                    (|| -> ezf_core::Result<(LaunchDone, Option<TrackTarget>, i64, bool, bridge::Bindings)> {
                    let entry = repo::get_game(&conn, game_id)?
                        .ok_or_else(|| ezf_core::Error::Launch("game not found".into()))?;
                    let at = now_unix();
                    ezf_core::launch::launch_with_options(
                        &conn,
                        &entry.game,
                        Some(&entry.launch_options),
                        at,
                    )?;
                    let session_id = repo::start_session(&conn, game_id, at)?;
                    let target = process::tracked_target(&entry.game);
                    let done = LaunchDone {
                        game_id,
                        title: entry.game.title,
                        started_at: at,
                    };
                    let (enabled, bindings) = bridge_for_game(&conn, &entry.prefs);
                    Ok((done, target, session_id, enabled, bindings))
                })();
                match result {
                    Ok((done, target, session_id, enabled, bindings)) => {
                        ezf_core::log::push("launch", "Launch started");
                        let bridge_line = if enabled {
                            format!("Bridge session started ({})", bindings.output_mode.as_str())
                        } else {
                            "Bridge session started (off)".into()
                        };
                        ezf_core::log::push("bridge", &bridge_line);
                        let cancel = Arc::new(AtomicBool::new(false));
                        let trackable = target.is_some();
                        bridge.begin_session(enabled, bindings);
                        if let Some(target) = target {
                            spawn_watcher(target, session_id, done.started_at, cancel.clone(), cmd_tx.clone());
                        } else {
                            // No process to watch: the bridge stays on while EZF
                            // is in the background, and the game counts as
                            // started right away.
                            bridge.set_game_active(true);
                            if let Err(e) = repo::promote_status_on_launch(&conn, game_id) {
                                ezf_core::log::push(
                                    "launch",
                                    &format!("Could not update status on launch: {e}"),
                                );
                            }
                        }
                        active_session = Some(ActiveSession {
                            session_id,
                            game_id,
                            started_at: done.started_at,
                            started: !trackable,
                            cancel,
                        });
                        let _ = events.send(Event::Launched(Ok(done)));
                    }
                    Err(e) => {
                        ezf_core::log::push("launch", "Launch failed");
                        let _ = events.send(Event::Launched(Err(e.to_string())));
                    }
                }
                ctx.request_repaint();
            }
            Command::GameRunning { session_id } => {
                if let Some(game_id) =
                    mark_session_running(&mut active_session, &bridge, session_id, &conn)
                {
                    let _ = events.send(Event::GameRunning { game_id });
                    send_library(&conn, &events);
                    ctx.request_repaint();
                }
            }
            Command::GameExited { session_id, ended_at } => {
                if let Some((game_id, started, result)) =
                    finish_session_update(&conn, &mut active_session, &bridge, session_id, ended_at)
                {
                    ezf_core::log::push("bridge", "Bridge session ended");
                    let duration_secs = match result {
                        Ok(secs) => secs,
                        Err(e) => {
                            let _ = events
                                .send(Event::Message(format!("Could not save play time: {e}")));
                            0
                        }
                    };
                    let _ = events.send(Event::GameExited {
                        game_id,
                        duration_secs,
                        started,
                    });
                    send_library(&conn, &events);
                    // Restore the window even when no egui frame runs while
                    // it is minimized.
                    restore_main_window();
                    ctx.request_repaint();
                }
            }
            Command::Shutdown { done } => {
                // Close the open session at the exit time, so no time is added
                // while EZF is closed.
                if active_session.is_some() {
                    if let Err(e) = close_active_session(&conn, &mut active_session, now_unix()) {
                        let _ =
                            events.send(Event::Message(format!("Could not save play time: {e}")));
                    }
                }
                ezf_core::log::push("bridge", "Bridge session ended");
                bridge.shutdown();
                let _ = done.send(());
                return;
            }
            Command::SetGameBridge {
                game_id,
                profile_id,
                mode,
            } => {
                match repo::set_game_bridge(&conn, game_id, profile_id, mode) {
                    Ok(()) => send_library(&conn, &events),
                    Err(e) => {
                        let _ = events.send(Event::Message(format!(
                            "Could not save bridge settings: {e}"
                        )));
                    }
                }
                ctx.request_repaint();
            }
            Command::SaveBridgeProfile { profile } => {
                match repo::save_bridge_profile(&conn, &profile) {
                    Ok(id) => {
                        let _ = events.send(Event::BridgeProfileSaved(Ok(id)));
                        send_settings_info(&conn, &paths, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::BridgeProfileSaved(Err(e.to_string())));
                    }
                }
                ctx.request_repaint();
            }
            Command::DeleteBridgeProfile { id } => {
                match repo::delete_bridge_profile(&conn, id) {
                    Ok(()) => {
                        let _ = events.send(Event::BridgeProfileAction(Ok(
                            "Bridge profile deleted.".into(),
                        )));
                        send_settings_info(&conn, &paths, &events);
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::BridgeProfileAction(Err(format!(
                            "Could not delete profile: {e}"
                        ))));
                    }
                }
                ctx.request_repaint();
            }
            Command::DuplicateBridgeProfile { id } => {
                let result = (|| -> ezf_core::Result<String> {
                    let source = repo::get_bridge_profile(&conn, id)?.ok_or_else(|| {
                        ezf_core::Error::Invalid(format!("unknown bridge profile {id}"))
                    })?;
                    let taken: Vec<String> = repo::list_bridge_profiles(&conn)?
                        .into_iter()
                        .map(|p| p.name.to_lowercase())
                        .collect();
                    let mut name = format!("{} copy", source.name);
                    let mut n = 2;
                    while taken.contains(&name.to_lowercase()) {
                        name = format!("{} copy {}", source.name, n);
                        n += 1;
                    }
                    repo::duplicate_bridge_profile(&conn, id, &name)?;
                    Ok(name)
                })();
                match result {
                    Ok(name) => {
                        let _ = events.send(Event::BridgeProfileAction(Ok(format!(
                            "Profile copied as '{name}'."
                        ))));
                        send_settings_info(&conn, &paths, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::BridgeProfileAction(Err(format!(
                            "Could not copy profile: {e}"
                        ))));
                    }
                }
                ctx.request_repaint();
            }
            Command::RefreshOne { game_id } => {
                let result = meta::refresh_one(&conn, game_id)
                    .map_err(|e| e.to_string())
                    .and_then(|()| run_scrape(&conn, &paths, &events, &ctx, false));
                let _ = events.send(Event::MetaDone(result));
                send_settings_info(&conn, &paths, &events);
                ctx.request_repaint();
            }
            Command::IgdbSearch { query } => {
                let result = (|| -> Result<Vec<IgdbGame>, String> {
                    let (client_id, secret) = igdb_credentials(&conn);
                    if client_id.trim().is_empty() || secret.trim().is_empty() {
                        return Err("IGDB credentials are not set yet".into());
                    }
                    let http = ReqwestHttp::new().map_err(|e| e.to_string())?;
                    let config = scrape_config(&paths, client_id, secret);
                    meta::search_igdb(&http, &config, &query).map_err(|e| e.to_string())
                })();
                let _ = events.send(Event::IgdbResults(result));
                ctx.request_repaint();
            }
            Command::FixMatch { game_id, igdb_id } => {
                let result = (|| -> Result<(), String> {
                    let (client_id, secret) = igdb_credentials(&conn);
                    if client_id.trim().is_empty() || secret.trim().is_empty() {
                        return Err("IGDB credentials are not set yet".into());
                    }
                    let http = ReqwestHttp::new().map_err(|e| e.to_string())?;
                    let config = scrape_config(&paths, client_id, secret);
                    meta::fix_match(&conn, &http, &config, game_id, igdb_id)
                        .map_err(|e| e.to_string())
                })();
                match result {
                    Ok(()) => {
                        let _ = events.send(Event::Message("Match fixed and metadata saved.".into()));
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Fix match failed: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::LoadCandidates => {
                let result = loose::list_candidates(&conn).map_err(|e| e.to_string());
                let _ = events.send(Event::Candidates(result));
                ctx.request_repaint();
            }
            Command::AcceptCandidate { path } => {
                match loose::confirm_candidate(&conn, &path, None) {
                    Ok(_) => {
                        let _ = events.send(Event::Message("Added to Loose games.".into()));
                        send_library(&conn, &events);
                        send_candidates(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not accept: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::AcceptOtherExe {
                candidate_path,
                exe_path,
            } => {
                match loose::confirm_candidate_with(&conn, &candidate_path, &exe_path, None) {
                    Ok(_) => {
                        let _ = events.send(Event::Message("Added to Loose games.".into()));
                        send_library(&conn, &events);
                        send_candidates(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not accept: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::DismissCandidate { path } => {
                match loose::dismiss_candidate(&conn, &path, now_unix()) {
                    Ok(()) => {
                        let _ = events.send(Event::Message("Dismissed.".into()));
                        send_candidates(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not dismiss: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::FolderExes {
                candidate_path,
                folder,
            } => {
                let exes = loose::folder_exes(&folder).map_err(|e| e.to_string());
                let _ = events.send(Event::FolderExes {
                    candidate_path,
                    exes,
                });
                ctx.request_repaint();
            }
            Command::LoadSettingsInfo => {
                send_settings_info(&conn, &paths, &events);
                ctx.request_repaint();
            }
            Command::SetScanRoots(roots) => {
                match settings::set_scan_roots(&conn, &roots) {
                    Ok(()) => {
                        let _ = events.send(Event::Message("Scan roots saved.".into()));
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not save scan roots: {e}")));
                    }
                }
                send_settings_info(&conn, &paths, &events);
                ctx.request_repaint();
            }
            Command::SaveIgdb { client_id, secret } => {
                let result = settings::set(&conn, SETTING_IGDB_CLIENT_ID, client_id.trim())
                    .and_then(|()| settings::set(&conn, SETTING_IGDB_CLIENT_SECRET, secret.trim()));
                match result {
                    Ok(()) => {
                        let _ = events.send(Event::Message("IGDB credentials saved.".into()));
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not save credentials: {e}")));
                    }
                }
                send_settings_info(&conn, &paths, &events);
                ctx.request_repaint();
            }
            Command::TestIgdb { client_id, secret } => {
                let result = (|| -> Result<String, String> {
                    let http = ReqwestHttp::new().map_err(|e| e.to_string())?;
                    let config = ScrapeConfig::new(paths.art()).with_igdb(client_id.clone(), secret.clone());
                    meta::test_igdb_credentials(&http, &config).map_err(|e| e.to_string())?;
                    Ok("Connection OK. IGDB accepted the credentials.".into())
                })();
                match &result {
                    Ok(_) => ezf_core::log::push("scrape", "IGDB connection test ok"),
                    Err(e) => ezf_core::log::push_masked(
                        "scrape",
                        &format!("IGDB connection test failed: {e}"),
                        &secret,
                    ),
                }
                let _ = events.send(Event::IgdbTest(result));
                ctx.request_repaint();
            }
            Command::RefreshAll => {
                let result = meta::refresh_all(&conn)
                    .map_err(|e| e.to_string())
                    .and_then(|_| run_scrape(&conn, &paths, &events, &ctx, false));
                let _ = events.send(Event::MetaDone(result));
                send_settings_info(&conn, &paths, &events);
                ctx.request_repaint();
            }
            Command::Undismiss { path } => {
                match repo::undismiss_path(&conn, &path) {
                    Ok(true) => {
                        let _ = events.send(Event::Message(
                            "Dismissal undone. The exe can return to review after the next scan.".into(),
                        ));
                    }
                    Ok(false) => {
                        let _ = events.send(Event::Message("That path was not dismissed.".into()));
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not undo dismissal: {e}")));
                    }
                }
                send_settings_info(&conn, &paths, &events);
                ctx.request_repaint();
            }
            Command::LoadCollections => {
                send_collections(&conn, &events);
                ctx.request_repaint();
            }
            Command::CreateCollection { name } => {
                match repo::create_collection(&conn, &name, now_unix()) {
                    Ok(_) => {
                        let _ = events.send(Event::Message(format!(
                            "Collection '{}' created.",
                            name.trim()
                        )));
                        send_collections(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events
                            .send(Event::Message(format!("Could not create collection: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::AddToCollection {
                collection_id,
                game_id,
            } => {
                match repo::add_game_to_collection(&conn, collection_id, game_id, now_unix()) {
                    Ok(added) => {
                        let _ = events.send(Event::Message(if added {
                            "Added to collection.".into()
                        } else {
                            "The game is already in that collection.".into()
                        }));
                        send_collections(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events
                            .send(Event::Message(format!("Could not add to collection: {e}")));
                        send_collections(&conn, &events);
                    }
                }
                ctx.request_repaint();
            }
            Command::RemoveFromCollection {
                collection_id,
                game_id,
            } => {
                match repo::remove_game_from_collection(&conn, collection_id, game_id) {
                    Ok(removed) => {
                        let _ = events.send(Event::Message(if removed {
                            "Removed from collection.".into()
                        } else {
                            "The game was not in that collection.".into()
                        }));
                        send_collections(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events
                            .send(Event::Message(format!("Could not remove from collection: {e}")));
                        send_collections(&conn, &events);
                    }
                }
                ctx.request_repaint();
            }
            Command::SetShelves(shelves) => {
                if let Err(e) = settings::set_shelves(&conn, &shelves) {
                    let _ = events.send(Event::Message(format!("Could not save shelves: {e}")));
                }
                ctx.request_repaint();
            }
            Command::SetLaunchOptions { options } => {
                match repo::set_launch_options(&conn, &options) {
                    Ok(()) => {
                        let _ = events.send(Event::Message("Launch options saved.".into()));
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!(
                            "Could not save launch options: {e}"
                        )));
                    }
                }
                ctx.request_repaint();
            }
            Command::AddManualGame { exe_path, title } => {
                match loose::add_manual_game(&conn, &exe_path, &title) {
                    Ok(_) => {
                        ezf_core::log::push("scan", "Manual game added");
                        let _ = events.send(Event::Message("Added game by hand.".into()));
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!(
                            "Could not add manual game: {e}"
                        )));
                    }
                }
                send_settings_info(&conn, &paths, &events);
                ctx.request_repaint();
            }
            Command::BackupNow => {
                match repo::backup_database(&conn, &paths.backups()) {
                    Ok(path) => {
                        ezf_core::log::push("backup", "Manual backup saved");
                        let _ = events.send(Event::Message(format!(
                            "Backup saved: {}",
                            path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                        )));
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not save backup: {e}")));
                    }
                }
                send_settings_info(&conn, &paths, &events);
                ctx.request_repaint();
            }
            Command::RestoreBackup { path } => {
                if active_session.is_some() {
                    let _ = close_active_session(&conn, &mut active_session, now_unix());
                }
                bridge.end_session();
                drop(conn);
                let result = repo::restore_database(std::path::Path::new(&path), &paths.db())
                    .map(|()| "Backup restored. Restart EZF to use it.".to_string())
                    .map_err(|e| format!("Could not restore backup: {e}"));
                match &result {
                    Ok(_) => ezf_core::log::push("backup", "Backup restored; restart needed"),
                    Err(_) => ezf_core::log::push("backup", "Backup restore failed"),
                }
                let _ = events.send(Event::RestoreDone(result));
                ctx.request_repaint();
                return;
            }
            Command::ExportUserData { path } => {
                let result = (|| -> ezf_core::Result<String> {
                    let json = repo::export_user_data(&conn)?;
                    let file = if path.trim().is_empty() {
                        paths.root().join(format!(
                            "ezf-export-{}.json",
                            repo::backup_stamp(now_unix())
                        ))
                    } else {
                        std::path::PathBuf::from(path.trim())
                    };
                    if let Some(parent) = file.parent() {
                        if !parent.as_os_str().is_empty() {
                            std::fs::create_dir_all(parent)?;
                        }
                    }
                    std::fs::write(&file, json)?;
                    Ok(file.to_string_lossy().to_string())
                })();
                match result {
                    Ok(file) => {
                        ezf_core::log::push("data", "User data exported");
                        let _ = events.send(Event::Message(format!("Exported user data to {file}")));
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not export user data: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::SetStatus { game_id, status } => {
                match repo::set_status(&conn, game_id, status) {
                    Ok(()) => {
                        let _ = events
                            .send(Event::Message(format!("Status: {}.", status.label())));
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events
                            .send(Event::Message(format!("Could not save status: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::SetNotes { game_id, notes } => {
                match repo::set_notes(&conn, game_id, &notes) {
                    Ok(()) => {
                        let _ = events.send(Event::Message("Notes saved.".into()));
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not save notes: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::AddTag { game_id, name } => {
                match repo::add_tag_to_game(&conn, game_id, &name, now_unix()) {
                    Ok(_) => {
                        let _ = events.send(Event::Message("Tag added.".into()));
                        send_library(&conn, &events);
                        send_collections(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not add tag: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::RemoveTag { game_id, tag_id } => {
                match repo::remove_tag_from_game(&conn, game_id, tag_id) {
                    Ok(removed) => {
                        let _ = events.send(Event::Message(if removed {
                            "Tag removed.".into()
                        } else {
                            "The game did not have that tag.".into()
                        }));
                        send_library(&conn, &events);
                        send_collections(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events
                            .send(Event::Message(format!("Could not remove tag: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::DeleteTag { tag_id } => {
                match repo::delete_tag(&conn, tag_id) {
                    Ok(changed) => {
                        let message = if changed > 0 {
                            format!("Tag deleted. {changed} smart collection(s) updated.")
                        } else {
                            "Tag deleted.".to_string()
                        };
                        let _ = events.send(Event::Message(message));
                        send_library(&conn, &events);
                        send_collections(&conn, &events);
                        send_settings_info(&conn, &paths, &events);
                    }
                    Err(e) => {
                        let _ = events
                            .send(Event::Message(format!("Could not delete tag: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::CreateSmartCollection { name, rules } => {
                match repo::create_smart_collection(&conn, &name, &rules, now_unix()) {
                    Ok(_) => {
                        let _ = events.send(Event::Message(format!(
                            "Smart collection '{}' created.",
                            name.trim()
                        )));
                        send_collections(&conn, &events);
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!(
                            "Could not save smart collection: {e}"
                        )));
                    }
                }
                ctx.request_repaint();
            }
            Command::UpdateSmartCollection { id, name, rules } => {
                match repo::update_smart_collection(&conn, id, &name, &rules) {
                    Ok(()) => {
                        let _ = events.send(Event::Message("Smart collection saved.".into()));
                        send_collections(&conn, &events);
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!(
                            "Could not save smart collection: {e}"
                        )));
                    }
                }
                ctx.request_repaint();
            }
            Command::DeleteCollection { id } => {
                match repo::delete_collection(&conn, id) {
                    Ok(()) => {
                        let _ = events.send(Event::Message("Collection deleted.".into()));
                        send_collections(&conn, &events);
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!(
                            "Could not delete collection: {e}"
                        )));
                    }
                }
                ctx.request_repaint();
            }
            Command::BulkAddToCollection {
                collection_id,
                game_ids,
            } => {
                match repo::add_to_collection_many(&conn, collection_id, &game_ids, now_unix()) {
                    Ok(n) => {
                        let _ = events.send(Event::Message(format!("Updated {n} games.")));
                        send_library(&conn, &events);
                        send_collections(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!(
                            "Could not add to collection: {e}"
                        )));
                        send_collections(&conn, &events);
                    }
                }
                ctx.request_repaint();
            }
            Command::BulkSetStatus { status, game_ids } => {
                match repo::set_status_many(&conn, &game_ids, status) {
                    Ok(n) => {
                        let _ = events.send(Event::Message(format!("Updated {n} games.")));
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!(
                            "Could not set status: {e}"
                        )));
                    }
                }
                ctx.request_repaint();
            }
            Command::BulkAddTag { name, game_ids } => {
                match repo::add_tag_many(&conn, &game_ids, &name, now_unix()) {
                    Ok(n) => {
                        let _ = events.send(Event::Message(format!("Updated {n} games.")));
                        send_library(&conn, &events);
                        send_collections(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events
                            .send(Event::Message(format!("Could not add tag: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::BulkSetHidden { game_ids, hidden } => {
                match repo::set_hidden_many(&conn, &game_ids, hidden) {
                    Ok(n) => {
                        let _ = events.send(Event::Message(format!("Updated {n} games.")));
                        send_library(&conn, &events);
                    }
                    Err(e) => {
                        let _ = events
                            .send(Event::Message(format!("Could not hide game: {e}")));
                    }
                }
                ctx.request_repaint();
            }
            Command::LoadSessions(game_id) => {
                let result = (|| -> ezf_core::Result<SessionData> {
                    let sessions = repo::list_play_sessions(&conn, game_id, 10)?;
                    let total = repo::count_play_sessions(&conn, game_id)?.max(0) as usize;
                    Ok(SessionData { sessions, total })
                })()
                .map_err(|e| e.to_string());
                let _ = events.send(Event::Sessions { game_id, result });
                ctx.request_repaint();
            }
            Command::ImportUserData { path } => {
                let result = (|| -> ezf_core::Result<repo::ImportSummary> {
                    let json = std::fs::read_to_string(path.trim())?;
                    repo::import_user_data(&conn, &json)
                })();
                match result {
                    Ok(s) => {
                        ezf_core::log::push("data", "User data imported");
                        let _ = events.send(Event::Message(format!(
                            "Import done: {} games matched, {} skipped, {} profiles added, {} collections added.",
                            s.matched_games, s.skipped_games, s.profiles_added, s.collections_added
                        )));
                        send_library(&conn, &events);
                        send_collections(&conn, &events);
                        send_settings_info(&conn, &paths, &events);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Message(format!("Could not import user data: {e}")));
                    }
                }
                ctx.request_repaint();
            }
        }
    }
}

/// The game whose play session is open right now.
struct RunningGame {
    game_id: i64,
    started_at: i64,
}

pub struct EzfApp {
    theme: Theme,
    theme_name: String,
    theme_warning: Option<String>,
    paths: DataPaths,
    input: InputState,
    /// Widget that had focus last frame, for the focus move tick sound.
    last_focus: Option<egui::Id>,
    /// Shared push transition for screen and overlay changes.
    screen_push: crate::motion::ScreenPush,
    /// Screen drawn on the last frame, used to detect a change.
    last_screen_drawn: Option<Screen>,
    /// Short launch wipe shown while a game starts.
    launch_wipe: crate::motion::LaunchWipe,
    launch_title: String,
    /// True after the startup chime played once for this run.
    startup_chimed: bool,
    /// Short boot splash shown once at startup over the screen.
    boot: crate::motion::BootSplash,
    /// True until the boot splash had its one chance to start.
    boot_pending: bool,
    /// True until the first frame sends the minimized state for a Windows
    /// startup launch.
    start_minimized_once: bool,
    /// True while the first-show hook for a minimized startup launch is set.
    minimize_hook: bool,
    screen: Screen,
    fullscreen: bool,
    has_credentials: bool,
    bridge_on: bool,
    bridge_profiles: Vec<BridgeProfile>,
    bridge_default_profile: Option<i64>,
    running: Option<RunningGame>,
    bridge_editor: BridgeEditorState,
    cmd_tx: Sender<Command>,
    evt_rx: Receiver<Event>,
    images: ImageLoader,
    entries: Vec<GameEntry>,
    library: LibraryState,
    details: DetailsState,
    review: ReviewState,
    settings: SettingsState,
    picker: Option<PickerState>,
    fix: Option<FixMatchState>,
    theme_editor: ThemeEditorState,
    scan_status: String,
    meta_status: String,
    last_message: String,
    /// Short error shown in a non-blocking banner until this egui time.
    error: Option<(String, f64)>,
    startup_error: Option<String>,
    kiosk_on: bool,
    kiosk_hold: input::HoldTimer,
    attract_on: bool,
    attract_idle_secs: u32,
    attract_active: bool,
    attract_slides: Vec<i64>,
    attract_slide_started: f64,
    attract_exit_guard: f64,
    attract_idle: IdleTimer,
    osk: OskState,
    new_collection_name: String,
    /// Marked game ids waiting for the new bulk tag name (OSK Done adds it).
    bulk_tag_ids: Vec<i64>,
    bulk_tag_name: String,
    play_next: Vec<i64>,
    pending_play_next: Option<i64>,
    play_next_focus: bool,
    vigem_status: String,
}

fn pad_config() -> PadConfig {
    let mut config = PadConfig::directional_first();
    // The hints and the manual checklist say LB / RB switch views, but
    // egui-pad maps PreviousTab / NextTab to the analog triggers (LT / RT)
    // by default. Bind the bumpers as well and keep the triggers as extras.
    let buttons = &mut config.gamepad.buttons;
    buttons.bind(Action::PreviousTab, egui_pad::gilrs::Button::LeftTrigger);
    buttons.bind(Action::NextTab, egui_pad::gilrs::Button::RightTrigger);
    buttons.previous_tab.push(egui_pad::gilrs::Button::LeftTrigger2);
    buttons.next_tab.push(egui_pad::gilrs::Button::RightTrigger2);
    config
}

impl EzfApp {
    pub fn new(cc: &eframe::CreationContext<'_>, startup: Startup) -> Self {
        EguiPad::install(&cc.egui_ctx, pad_config());
        crate::fonts::install(&cc.egui_ctx);

        let (theme, theme_warning) =
            theme::load_active(&startup.paths.themes(), &startup.active_theme);
        theme.apply(&cc.egui_ctx);
        let start_notice = startup.startup_error.clone().or_else(|| theme_warning.clone());
        let start_error = startup
            .startup_error
            .clone()
            .map(|message| (message, f64::INFINITY))
            .or_else(|| {
                let now = cc.egui_ctx.input(|i| i.time);
                theme_warning
                    .clone()
                    .map(|message| (message, now + 15.0))
            });
        let images = ImageLoader::new(cc.egui_ctx.clone());

        let (cmd_tx, cmd_rx) = channel();
        let (evt_tx, evt_rx) = channel();
        let worker_ready = startup.conn.is_some();
        if let Some(conn) = startup.conn {
            let idle = idle_bindings(&startup.bridge_profiles, startup.bridge_default_profile);
            let bridge = ControllerBridge::start(startup.bridge_on, idle);
            let paths = startup.paths.clone();
            let ctx = cc.egui_ctx.clone();
            let worker_cmd_tx = cmd_tx.clone();
            thread::spawn(move || {
                worker_loop(
                    conn,
                    paths,
                    bridge,
                    worker_cmd_tx,
                    cmd_rx,
                    evt_tx,
                    ctx,
                )
            });
        }

        let vigem_status = match bridge::virtual_pad_status() {
            Ok(()) => "Available (ViGEmBus found).".to_string(),
            Err(reason) => format!("Unavailable. {reason}"),
        };
        let mut app = Self {
            bridge_on: startup.bridge_on,
            bridge_profiles: startup.bridge_profiles.clone(),
            bridge_default_profile: startup.bridge_default_profile,
            running: None,
            bridge_editor: BridgeEditorState::default(),
            theme,
            theme_name: startup.active_theme.clone(),
            theme_warning,
            paths: startup.paths.clone(),
            input: InputState::new(),
            last_focus: None,
            screen_push: crate::motion::ScreenPush::default(),
            last_screen_drawn: None,
            launch_wipe: crate::motion::LaunchWipe::default(),
            launch_title: String::new(),
            startup_chimed: false,
            boot: crate::motion::BootSplash::default(),
            boot_pending: true,
            start_minimized_once: startup.start_minimized,
            minimize_hook: false,
            screen: if worker_ready {
                Screen::Loading
            } else {
                Screen::Library
            },
            fullscreen: startup.fullscreen,
            has_credentials: startup.has_credentials,
            cmd_tx,
            evt_rx,
            images,
            entries: Vec::new(),
            library: {
                let mut library = LibraryState::new(startup.layouts, startup.browsing, startup.sort);
                library.shelves = startup.shelves.clone();
                library.group_series = startup.group_series;
                library
            },
            details: DetailsState::default(),
            review: ReviewState::new(),
            settings: SettingsState::new(),
            picker: None,
            fix: None,
            theme_editor: ThemeEditorState::new(),
            scan_status: String::new(),
            meta_status: String::new(),
            last_message: start_notice.clone().unwrap_or_else(|| "none yet".into()),
            error: start_error,
            startup_error: startup.startup_error.clone(),
            kiosk_on: startup.kiosk_on,
            kiosk_hold: input::HoldTimer::default(),
            attract_on: startup.attract_on,
            attract_idle_secs: startup.attract_idle_secs,
            attract_active: false,
            attract_slides: Vec::new(),
            attract_slide_started: 0.0,
            attract_exit_guard: 0.0,
            attract_idle: IdleTimer::new(0.0),
            osk: OskState::default(),
            new_collection_name: String::new(),
            bulk_tag_ids: Vec::new(),
            bulk_tag_name: String::new(),
            play_next: startup.play_next.clone(),
            pending_play_next: None,
            play_next_focus: false,
            vigem_status,
        };
        app.library.play_next = app.play_next.clone();
        ezf_core::log::push("app", "EZF started");
        if worker_ready {
            app.scan_status = "Scanning your library...".into();
            let _ = app.cmd_tx.send(Command::LoadLibrary);
            let _ = app.cmd_tx.send(Command::LoadCollections);
            let _ = app.cmd_tx.send(Command::Scan);
        }
        app
    }

    /// Show a short error in the banner for a few seconds. Also kept as the
    /// last message so the status line matches.
    fn report_error(&mut self, ctx: &egui::Context, message: String) {
        let now = ctx.input(|i| i.time);
        self.last_message = message.clone();
        self.error = Some((message, now + 8.0));
        crate::sound::play(crate::sound::Sound::Error);
    }

    /// Start the short launch wipe for a game that is about to start.
    fn start_launch_wipe(&mut self, ctx: &egui::Context, game_id: i64) {
        let now = ctx.input(|i| i.time);
        let duration = if self.theme.motion.enabled {
            crate::motion::LAUNCH_WIPE_MS
        } else {
            0.0
        };
        self.launch_wipe.start(now, duration);
        // Launch sound: a rising sweep with a longer soft tail.
        crate::sound::play(crate::sound::Sound::Launch);
        self.launch_title = self
            .entries
            .iter()
            .find(|e| e.game.id == game_id)
            .map(|e| e.game.title.clone())
            .unwrap_or_default();
    }

    /// Refresh the theme list in Settings and the theme editor.
    fn refresh_theme_lists(&mut self) {
        let choices = theme_choices(&self.paths.themes());
        self.settings.themes = choices.clone();
        self.theme_editor.themes = choices;
    }

    /// Switch the active theme, apply it, and save the choice.
    fn activate_theme(&mut self, ctx: &egui::Context, name: &str) {
        let (theme, warning) = theme::load_active(&self.paths.themes(), name);
        theme.apply(ctx);
        self.theme = theme;
        self.theme_name = name.to_string();
        self.theme_warning = warning.clone();
        if let Some(warning) = warning {
            self.report_error(ctx, warning);
        }
        let _ = self.cmd_tx.send(Command::SetSetting {
            key: SETTING_ACTIVE_THEME.into(),
            value: name.to_string(),
        });
    }

    fn handle_events(&mut self, ctx: &egui::Context, events: Vec<Event>) {
        for event in events {
            match event {
                Event::ScanProgress(p) => {
                    self.scan_status = format!("{}: {} — {}", p.store, p.found, p.current);
                }
                Event::ScanDone(Ok(summary)) => {
                    self.scan_status = format!(
                        "Scan done: Steam {}, Epic {}, GOG {}, {} loose auto-accepted, {} loose candidates, {} missing.",
                        summary.steam,
                        summary.epic,
                        summary.gog,
                        summary.loose_auto_accepted,
                        summary.loose_candidates_added,
                        summary.marked_missing
                    );
                    if self.screen == Screen::Loading {
                        self.screen = Screen::Library;
                    }
                    let _ = self.cmd_tx.send(Command::LoadLibrary);
                    if self.has_credentials {
                        self.meta_status = "Fetching metadata...".into();
                        let _ = self.cmd_tx.send(Command::Scrape);
                    } else {
                        self.meta_status = "No IGDB credentials saved.".into();
                    }
                }
                Event::ScanDone(Err(e)) => {
                    self.scan_status = format!("Scan failed: {e}");
                    self.report_error(ctx, format!("Scan failed: {e}"));
                    if self.screen == Screen::Loading {
                        self.screen = Screen::Library;
                    }
                }
                Event::MetaProgress(p) => {
                    self.meta_status = format!("Metadata [{}/{}]: {}", p.index, p.total, p.current);
                }
                Event::MetaDone(Ok(summary)) => {
                    self.meta_status = format!(
                        "Metadata done: {} ok, {} skipped, {} failed.",
                        summary.succeeded, summary.skipped, summary.failed
                    );
                    let _ = self.cmd_tx.send(Command::LoadLibrary);
                }
                Event::MetaDone(Err(e)) => {
                    self.meta_status = format!("Metadata: {e}");
                    self.report_error(ctx, format!("Metadata failed: {e}"));
                }
                Event::Library(Ok(entries)) => {
                    self.entries = entries;
                    self.library.on_library_changed(&self.entries);
                    // Controller-first: the first game gets focus, not the
                    // search field.
                    self.library.focus_first_game(&self.entries);
                    self.clean_queue();
                }
                Event::Library(Err(e)) => {
                    self.report_error(ctx, format!("Could not load the library: {e}"));
                }
                Event::Launched(Ok(done)) => {
                    self.launch_wipe.cancel();
                    self.launch_title.clear();
                    // Minimize so the game is in front.
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    self.last_message = format!("Launched {}", done.title);
                    self.running = Some(RunningGame {
                        game_id: done.game_id,
                        started_at: done.started_at,
                    });
                    let _ = self.cmd_tx.send(Command::LoadLibrary);
                }
                Event::Launched(Err(e)) => {
                    // Cancel the launch wipe at once; the error banner is the
                    // only thing left for the user.
                    self.launch_wipe.cancel();
                    self.launch_title.clear();
                    let detail = e.strip_prefix("launch failed: ").unwrap_or(&e);
                    self.report_error(ctx, format!("Launch failed: {detail}"));
                }
                Event::GameRunning { game_id } => {
                    if self.running.as_ref().map(|r| r.game_id) == Some(game_id) {
                        if let Some(entry) = self.entries.iter().find(|e| e.game.id == game_id) {
                            self.last_message = format!("Playing {}", entry.game.title);
                        }
                    }
                }
                Event::GameExited {
                    game_id,
                    duration_secs,
                    started,
                } => {
                    if self.running.as_ref().map(|r| r.game_id) == Some(game_id) {
                        self.running = None;
                        self.last_message = if started {
                            format!("Played for {}.", ezf_core::model::playtime_text(duration_secs))
                        } else {
                            "The game did not start.".into()
                        };
                        self.clean_queue();
                        if let Some(next) = self.play_next.first().copied() {
                            self.play_next.remove(0);
                            self.pending_play_next = Some(next);
                            self.play_next_focus = true;
                            self.persist_queue();
                            if let Some(entry) = self.entries.iter().find(|e| e.game.id == next) {
                                self.last_message = format!("Play next: {}", entry.game.title);
                            }
                        }
                        // Bring EZF back from the launch minimize so the user
                        // sees the result and the Play next prompt.
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        restore_main_window();
                        if self.screen == Screen::Details && self.details.game_id == Some(game_id) {
                            let _ = self.cmd_tx.send(Command::LoadSessions(game_id));
                        }
                        ctx.request_repaint();
                    }
                }
                Event::BridgeProfileSaved(result) => match result {
                    Ok(id) => {
                        self.bridge_editor.profile.id = id;
                        match self.screen {
                            Screen::BridgeEditor => {
                                self.bridge_editor.status = "Profile saved.".into();
                            }
                            Screen::Settings => {
                                self.settings.bridge_status = "Profile saved.".into();
                            }
                            _ => {}
                        }
                        self.last_message = "Bridge profile saved.".into();
                    }
                    Err(e) => {
                        let text = format!("Could not save the profile: {e}");
                        match self.screen {
                            Screen::BridgeEditor => self.bridge_editor.status = text.clone(),
                            Screen::Settings => self.settings.bridge_status = text.clone(),
                            _ => {}
                        }
                        self.report_error(ctx, text);
                    }
                },
                Event::BridgeProfileAction(result) => match result {
                    Ok(text) => {
                        if self.screen == Screen::Settings {
                            self.settings.bridge_status = text.clone();
                        }
                        self.last_message = text;
                    }
                    Err(text) => {
                        if self.screen == Screen::Settings {
                            self.settings.bridge_status = text.clone();
                        }
                        self.report_error(ctx, text);
                    }
                },
                Event::IgdbResults(result) => {
                    if let Some(fix) = &mut self.fix {
                        fix.searching = false;
                        match result {
                            Ok(list) => {
                                fix.pending_focus = Some("result");
                                fix.status = if list.is_empty() {
                                    "No IGDB results. Try another title.".into()
                                } else {
                                    format!("{} result(s). Enter picks one.", list.len())
                                };
                                fix.results = list;
                            }
                            Err(e) => {
                                fix.status = format!("IGDB search failed: {e}");
                            }
                        }
                    }
                }
                Event::Candidates(Ok(list)) => {
                    self.review.set_candidates(list);
                }
                Event::Candidates(Err(e)) => {
                    self.review.loaded = true;
                    self.report_error(ctx, format!("Could not load candidates: {e}"));
                }
                Event::FolderExes {
                    candidate_path,
                    exes,
                } => match exes {
                    Ok(list) => self.review.set_exe_choices(&candidate_path, list),
                    Err(e) => {
                        self.review.loading_exes_for = None;
                        self.report_error(ctx, format!("Could not read folder: {e}"));
                    }
                },
                Event::SettingsInfo(info) => {
                    self.has_credentials = !info.igdb_client_id.trim().is_empty()
                        && !info.igdb_client_secret.trim().is_empty();
                    self.bridge_profiles = info.bridge_profiles.clone();
                    self.bridge_default_profile = info.default_bridge_profile;
                    self.attract_on = info.attract_on;
                    self.attract_idle_secs = info.attract_idle_secs;
                    self.kiosk_on = info.kiosk_on;
                    self.library.shelves = info.shelves.clone();
                    self.library.group_series = info.group_series;
                    self.settings.apply_info(*info);
                    if self.settings.virtual_pad_status.is_empty() {
                        self.settings.virtual_pad_status = self.vigem_status.clone();
                    }
                }
                Event::Collections(result) => match result {
                    Ok(data) => {
                        self.library.set_collections(
                            data.collections,
                            data.game_collections,
                            data.tags,
                            data.game_tags,
                        );
                    }
                    Err(e) => {
                        self.report_error(ctx, format!("Could not load collections: {e}"));
                    }
                },
                Event::Sessions { game_id, result } => {
                    if self.details.game_id == Some(game_id) {
                        match result {
                            Ok(data) => {
                                self.details.sessions = data.sessions;
                                self.details.sessions_total = data.total;
                                self.details.sessions_for = Some(game_id);
                            }
                            Err(e) => {
                                self.details.sessions.clear();
                                self.details.sessions_total = 0;
                                self.report_error(ctx, format!("Could not load play history: {e}"));
                            }
                        }
                    }
                },
                Event::IgdbTest(result) => {
                    self.settings.igdb_testing = false;
                    match result {
                        Ok(message) => {
                            self.settings.igdb_status = message.clone();
                            self.last_message = message;
                        }
                        Err(e) => {
                            self.settings.igdb_status = format!("Connection failed: {e}");
                            self.report_error(ctx, self.settings.igdb_status.clone());
                        }
                    }
                }
                Event::Message(m) => {
                    if m.starts_with("Could not add tag") {
                        self.details.tag_error = Some(m.clone());
                    } else if m.starts_with("Tag added.") || m.starts_with("Tag removed.") {
                        self.details.tag_error = None;
                    }
                    update_manual_status(&mut self.settings.manual_status, &m);
                    if is_error_message(&m) {
                        if m.starts_with("Could not save backup")
                            || m.starts_with("Could not export")
                        {
                            self.settings.backup_status = m.clone();
                        }
                        self.report_error(ctx, m);
                    } else {
                        if m.starts_with("Backup saved") {
                            self.settings.backup_status = m.clone();
                        }
                        self.last_message = m;
                    }
                }
                Event::RestoreDone(result) => match result {
                    Ok(message) => {
                        self.settings.backup_status = message.clone();
                        self.last_message = message;
                    }
                    Err(message) => {
                        self.settings.backup_status = message.clone();
                        self.report_error(ctx, message);
                    }
                },
            }
        }
    }

    /// Remove ids that are no longer in the library from Play next.
    fn clean_queue(&mut self) {
        let cleaned = library::clean_play_next(&self.play_next, &self.entries);
        if cleaned != self.play_next {
            self.play_next = cleaned;
            self.library.play_next = self.play_next.clone();
            self.persist_queue();
        }
        if let Some(pending) = self.pending_play_next {
            if !self.play_next.contains(&pending) {
                // The prompt consumes the id from the queue, so only clear it
                // when the game itself is gone from the library.
                if !self.entries.iter().any(|e| e.game.id == pending) {
                    self.pending_play_next = None;
                }
            }
        }
    }

    /// Save the Play next queue in settings as a JSON list.
    fn persist_queue(&mut self) {
        self.library.play_next = self.play_next.clone();
        let value = serde_json::to_string(&self.play_next).unwrap_or_else(|_| "[]".into());
        let _ = self.cmd_tx.send(Command::SetSetting {
            key: settings::PLAY_NEXT_KEY.to_string(),
            value,
        });
    }

    /// Close the current overlay or sub-screen and go back one step.
    fn close_screen(&mut self, ctx: &egui::Context) {
        match self.screen {
            Screen::SortFilter => self.screen = Screen::Library,
            Screen::ThemeEditor => {
                // Drop the live preview and go back to the saved active theme.
                let name = self.theme_name.clone();
                let (theme, warning) = theme::load_active(&self.paths.themes(), &name);
                theme.apply(ctx);
                self.theme = theme;
                self.theme_warning = warning.clone();
                if let Some(warning) = warning {
                    self.report_error(ctx, warning);
                }
                self.theme_editor.picker = None;
                self.theme_editor.font_picker = false;
                self.settings.pending_focus = Some("theme_editor".into());
                self.screen = Screen::Settings;
            }
            Screen::Details => {
                self.library.pending_game_focus = self.details.game_id;
                self.library.focus_in_content = true;
                self.screen = Screen::Library;
            }
            Screen::FilePicker => {
                let background = self.picker.as_ref().map(|p| p.background).unwrap_or(false);
                self.picker = None;
                self.details.pending_focus = Some(if background { "background" } else { "cover" });
                self.screen = Screen::Details;
            }
            Screen::FixMatch => {
                self.fix = None;
                self.details.pending_focus = Some("fixmatch");
                self.screen = Screen::Details;
            }
            Screen::Review => {
                self.review.close_exe_choices();
                self.screen = Screen::Library;
            }
            Screen::BridgeEditor => {
                self.settings.pending_focus = Some("bridge_edit".into());
                self.settings.bridge_status.clear();
                self.screen = Screen::Settings;
            }
            Screen::SmartCollectionEditor => {
                self.library.smart_draft = None;
                self.screen = Screen::Library;
            }
            _ => self.screen = Screen::Library,
        }
    }

    fn apply_effect(&mut self, ctx: &egui::Context, effect: LibraryEffect) {
        match effect {
            LibraryEffect::OpenSortFilter => self.screen = Screen::SortFilter,
            LibraryEffect::CloseOverlay => self.close_screen(ctx),
            LibraryEffect::SaveSetting { key, value } => {
                if key == SETTING_WINDOW_MODE {
                    self.fullscreen = !value.eq_ignore_ascii_case("windowed");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
                }
                if key == bridge::SETTING_CONTROLLER_BRIDGE {
                    self.bridge_on = matches!(value.as_str(), "kbm" | "on");
                    self.last_message = if self.bridge_on {
                        "Controller bridge on. Keep EZF in the background while you play.".into()
                    } else {
                        "Controller bridge off.".into()
                    };
                }
                if key == bridge::SETTING_DEFAULT_BRIDGE_PROFILE {
                    self.bridge_default_profile = value.trim().parse::<i64>().ok();
                    let name = self
                        .bridge_default_profile
                        .and_then(|id| self.bridge_profiles.iter().find(|p| p.id == id))
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| "Keyboard and mouse".into());
                    self.last_message = format!("Default bridge profile: {name}");
                }
                if key == bridge::SETTING_BRIDGE_DEFAULT_MODE {
                    self.last_message = if value == "always" {
                        "Bridge default: always on for games set to Default.".into()
                    } else {
                        "Bridge default: games set to Default follow the bridge switch.".into()
                    };
                }
                if key == ezf_core::settings::ATTRACT_MODE_KEY {
                    self.attract_on = value == "on";
                    self.settings.attract_on = self.attract_on;
                    let now = ctx.input(|i| i.time);
                    self.attract_idle.touch(now);
                    if !self.attract_on {
                        self.attract_active = false;
                    }
                    self.last_message = if self.attract_on {
                        format!("Attract mode on after {} s idle.", self.attract_idle_secs)
                    } else {
                        "Attract mode off.".into()
                    };
                }
                if key == ezf_core::settings::ATTRACT_IDLE_SECS_KEY {
                    let secs = value.trim().parse::<u32>().unwrap_or(120).clamp(5, 3600);
                    self.attract_idle_secs = secs;
                    self.settings.attract_idle_secs = secs;
                    let now = ctx.input(|i| i.time);
                    self.attract_idle.touch(now);
                    self.last_message = format!("Attract idle time: {secs} s.");
                }
                if key == ezf_core::settings::KIOSK_MODE_KEY {
                    self.kiosk_on = value == "on";
                    self.settings.kiosk_on = self.kiosk_on;
                    self.kiosk_hold = input::HoldTimer::default();
                    self.last_message = if self.kiosk_on {
                        "Kiosk mode on. Hold Back + Start for 2 seconds to leave.".into()
                    } else {
                        "Kiosk mode off.".into()
                    };
                }
                if let Some(view) = key.strip_prefix("layout.") {
                    if let Some(view) = LibraryView::parse(view) {
                        if let Some(layout) = Layout::parse(&value) {
                            self.library.layouts[library::view_index(view)] = layout;
                        }
                    }
                }
                if let Some(view) = key.strip_prefix("browsing.") {
                    if let Some(view) = LibraryView::parse(view) {
                        if let Some(mode) = BrowsingMode::parse(&value) {
                            self.library.browsing[library::view_index(view)] = mode;
                        }
                    }
                }
                if key == SETTING_GROUP_SERIES {
                    self.library.group_series = value == "on";
                    self.last_message = if self.library.group_series {
                        "Group by series on.".into()
                    } else {
                        "Group by series off.".into()
                    };
                }
                let _ = self.cmd_tx.send(Command::SetSetting { key, value });
            }
            LibraryEffect::OpenUrl { game_id: _, url } => {
                if let Err(error) = open_url(&url) {
                    self.report_error(ctx, format!("Could not open trailer: {error}"));
                } else {
                    self.last_message = "Trailer opened in the browser.".into();
                }
            }
            LibraryEffect::OpenDetails(game_id) => {
                self.details.open(game_id);
                self.screen = Screen::Details;
                let _ = self.cmd_tx.send(Command::LoadSessions(game_id));
            }
            LibraryEffect::OpenReview => {
                self.review.open();
                let _ = self.cmd_tx.send(Command::LoadCandidates);
                self.screen = Screen::Review;
            }
            LibraryEffect::SetInterest { game_id, interest } => {
                let _ = self.cmd_tx.send(Command::SetInterest { game_id, interest });
            }
            LibraryEffect::SetHidden { game_id, hidden } => {
                let _ = self.cmd_tx.send(Command::SetHidden { game_id, hidden });
            }
            LibraryEffect::SetFavorite { game_id, favorite } => {
                let _ = self.cmd_tx
                    .send(Command::SetFavorite { game_id, favorite });
            }
            LibraryEffect::Launch(game_id) => {
                self.last_message = "Starting...".into();
                self.start_launch_wipe(ctx, game_id);
                let _ = self.cmd_tx.send(Command::Launch { game_id });
            }
            LibraryEffect::RefreshOne(game_id) => {
                self.meta_status = "Refreshing metadata...".into();
                let _ = self.cmd_tx.send(Command::RefreshOne { game_id });
            }
            LibraryEffect::OpenFixMatch(game_id) => {
                let title = self
                    .entries
                    .iter()
                    .find(|e| e.game.id == game_id)
                    .map(|e| e.game.title.clone())
                    .unwrap_or_default();
                self.fix = Some(FixMatchState::open(
                    game_id,
                    &title,
                    self.has_credentials,
                ));
                self.screen = Screen::FixMatch;
            }
            LibraryEffect::OpenArtPicker { game_id, background } => {
                self.picker = Some(PickerState::open(game_id, background));
                self.screen = Screen::FilePicker;
            }
            LibraryEffect::ArtPicked {
                game_id,
                background,
                path,
            } => {
                let _ = self.cmd_tx.send(Command::SetArt {
                    game_id,
                    background,
                    path: Some(path),
                });
                self.picker = None;
                self.details.pending_focus = Some(if background { "background" } else { "cover" });
                self.screen = Screen::Details;
            }
            LibraryEffect::ClearArt { game_id, background } => {
                let _ = self.cmd_tx.send(Command::SetArt {
                    game_id,
                    background,
                    path: None,
                });
                self.details.pending_focus = Some(if background { "background" } else { "cover" });
                self.screen = Screen::Details;
            }
            LibraryEffect::SearchIgdb(query) => {
                let _ = self.cmd_tx.send(Command::IgdbSearch { query });
            }
            LibraryEffect::FixMatch { game_id, igdb_id } => {
                self.last_message = "Fixing match...".into();
                let _ = self.cmd_tx.send(Command::FixMatch { game_id, igdb_id });
                self.fix = None;
                self.details.game_id = Some(game_id);
                self.details.pending_focus = Some("fixmatch");
                self.screen = Screen::Details;
            }
            LibraryEffect::AcceptCandidate(path) => {
                self.last_message = "Adding game...".into();
                self.review.pending_focus = None;
                self.review.focused_path = None;
                let _ = self.cmd_tx.send(Command::AcceptCandidate { path });
            }
            LibraryEffect::AcceptOtherExe {
                candidate_path,
                exe_path,
            } => {
                self.last_message = "Adding game...".into();
                self.review.close_exe_choices();
                self.review.focused_path = None;
                let _ = self.cmd_tx.send(Command::AcceptOtherExe {
                    candidate_path,
                    exe_path,
                });
            }
            LibraryEffect::DismissCandidate(path) => {
                self.last_message = "Dismissing...".into();
                self.review.pending_focus = None;
                self.review.focused_path = None;
                let _ = self.cmd_tx.send(Command::DismissCandidate { path });
            }
            LibraryEffect::LoadFolderExes {
                candidate_path,
                folder,
            } => {
                let _ = self
                    .cmd_tx
                    .send(Command::FolderExes { candidate_path, folder });
            }
            LibraryEffect::OpenSettings => {
                if self.kiosk_on {
                    self.last_message = "Settings are hidden in kiosk mode.".into();
                    return;
                }
                self.settings.open();
                let _ = self.cmd_tx.send(Command::LoadSettingsInfo);
                self.screen = Screen::Settings;
            }
            LibraryEffect::SetGameBridge {
                game_id,
                profile_id,
                mode,
            } => {
                self.last_message = "Bridge settings saved.".into();
                let _ = self.cmd_tx.send(Command::SetGameBridge {
                    game_id,
                    profile_id,
                    mode,
                });
            }
            LibraryEffect::OpenBridgeEditor(id) => {
                self.settings.bridge_status.clear();
                self.bridge_editor = match id.and_then(|id| {
                    self.bridge_profiles.iter().find(|p| p.id == id).cloned()
                }) {
                    Some(profile) if !profile.builtin => BridgeEditorState::edit(profile),
                    Some(profile) => {
                        // The built-in profile is read-only: edit a copy.
                        let mut copy = profile;
                        copy.id = 0;
                        copy.builtin = false;
                        copy.name = format!("{} copy", copy.name);
                        BridgeEditorState::edit(copy)
                    }
                    None => BridgeEditorState::new_profile(),
                };
                self.screen = Screen::BridgeEditor;
            }
            LibraryEffect::SaveBridgeProfile { profile } => {
                self.last_message = "Saving bridge profile...".into();
                let _ = self.cmd_tx.send(Command::SaveBridgeProfile { profile });
            }
            LibraryEffect::DeleteBridgeProfile(id) => {
                let _ = self.cmd_tx.send(Command::DeleteBridgeProfile { id });
            }
            LibraryEffect::DuplicateBridgeProfile(id) => {
                let _ = self.cmd_tx.send(Command::DuplicateBridgeProfile { id });
            }
            LibraryEffect::Rescan => {
                self.scan_status = "Scanning your library...".into();
                self.last_message = "Rescan started.".into();
                let _ = self.cmd_tx.send(Command::Scan);
            }
            LibraryEffect::SetScanRoots(roots) => {
                let _ = self.cmd_tx.send(Command::SetScanRoots(roots));
            }
            LibraryEffect::SaveIgdb { client_id, secret } => {
                self.has_credentials = !client_id.trim().is_empty() && !secret.trim().is_empty();
                self.settings.igdb_testing = false;
                self.settings.igdb_status = "Credentials saved.".into();
                self.meta_status = if self.has_credentials {
                    "IGDB credentials saved.".into()
                } else {
                    "No IGDB credentials saved.".into()
                };
                let _ = self.cmd_tx.send(Command::SaveIgdb { client_id, secret });
            }
            LibraryEffect::TestIgdb { client_id, secret } => {
                let _ = self.cmd_tx.send(Command::TestIgdb { client_id, secret });
            }
            LibraryEffect::RefreshAll => {
                self.meta_status = "Refreshing metadata for all games...".into();
                let _ = self.cmd_tx.send(Command::RefreshAll);
            }
            LibraryEffect::Undismiss(path) => {
                self.last_message = "Undoing dismissal...".into();
                let _ = self.cmd_tx.send(Command::Undismiss { path });
            }
            LibraryEffect::SetTheme(name) => {
                self.activate_theme(ctx, &name);
                self.last_message = format!("Theme: {name}");
            }
            LibraryEffect::OpenThemeEditor => {
                let active_id = self.theme_name.clone();
                let themes = theme_choices(&self.paths.themes());
                let (loaded, _) = theme::load_active(&self.paths.themes(), &active_id);
                self.theme_editor.open(&active_id, loaded, themes);
                self.screen = Screen::ThemeEditor;
            }
            LibraryEffect::ThemeEditorSave { new_copy } => {
                let dir = self.paths.themes();
                let draft = self.theme_editor.draft.clone();
                let name = self.theme_editor.name_input.clone();
                let selected = self.theme_editor.selected_id.clone();
                let result = if new_copy || selected == DEFAULT_THEME_NAME {
                    theme::save_new_theme(&dir, &draft, &name)
                } else {
                    theme::save_theme(&dir, &selected, &draft, &name)
                };
                match result {
                    Ok((saved_id, saved)) => {
                        self.theme_editor.selected_id = saved_id.clone();
                        self.theme_editor.load_draft(saved);
                        self.theme_editor.status = format!(
                            "Saved to {}",
                            theme::theme_path(&dir, &saved_id).display()
                        );
                        self.theme_editor.pending_focus = Some("save".into());
                        self.activate_theme(ctx, &saved_id);
                        self.refresh_theme_lists();
                        self.last_message = format!("Theme saved: {saved_id}");
                    }
                    Err(e) => {
                        self.theme_editor.status = format!("Could not save the theme: {e}");
                    }
                }
            }
            LibraryEffect::ThemeEditorDuplicate => {
                let dir = self.paths.themes();
                let draft = self.theme_editor.draft.clone();
                let name = format!("{} copy", draft.name);
                match theme::save_new_theme(&dir, &draft, &name) {
                    Ok((saved_id, saved)) => {
                        self.theme_editor.selected_id = saved_id.clone();
                        self.theme_editor.load_draft(saved);
                        self.theme_editor.pending_focus = Some(format!("theme:{saved_id}"));
                        self.theme_editor.status = format!("Copied as '{saved_id}'.");
                        self.activate_theme(ctx, &saved_id);
                        self.refresh_theme_lists();
                        self.last_message = format!("Theme copied: {saved_id}");
                    }
                    Err(e) => {
                        self.theme_editor.status = format!("Could not duplicate the theme: {e}");
                    }
                }
            }
            LibraryEffect::ThemeEditorRename => {
                let dir = self.paths.themes();
                let old_id = self.theme_editor.selected_id.clone();
                let name = self.theme_editor.name_input.clone();
                match theme::rename_theme(&dir, &old_id, &name) {
                    Ok((new_id, saved)) => {
                        self.theme_editor.selected_id = new_id.clone();
                        self.theme_editor.load_draft(saved);
                        self.theme_editor.pending_focus = Some("rename".into());
                        self.theme_editor.status = format!("Renamed to '{new_id}'.");
                        if self.theme_name == old_id || old_id == DEFAULT_THEME_NAME {
                            self.activate_theme(ctx, &new_id);
                        }
                        self.refresh_theme_lists();
                        self.last_message = format!("Theme renamed: {new_id}");
                    }
                    Err(e) => {
                        self.theme_editor.status = format!("Could not rename the theme: {e}");
                    }
                }
            }
            LibraryEffect::ThemeEditorDelete(id) => {
                let dir = self.paths.themes();
                match theme::delete_theme(&dir, &id) {
                    Ok(removed) => {
                        if removed {
                            self.theme_editor.selected_id = DEFAULT_THEME_NAME.to_string();
                            self.theme_editor.load_draft(Theme::default_theme());
                            self.theme_editor.pending_focus = Some("theme:default".into());
                            self.theme_editor.status = format!("Theme '{id}' deleted.");
                            if self.theme_name == id {
                                self.activate_theme(ctx, DEFAULT_THEME_NAME);
                            }
                            self.refresh_theme_lists();
                            self.last_message = format!("Theme deleted: {id}");
                        } else {
                            self.theme_editor.status =
                                "The built-in default theme cannot be deleted.".into();
                        }
                    }
                    Err(e) => {
                        self.theme_editor.status = format!("Could not delete the theme: {e}");
                    }
                }
            }
            LibraryEffect::ThemeEditorOpenFolder => {
                let dir = self.paths.themes();
                match open_folder(&dir) {
                    Ok(()) => {
                        self.theme_editor.status = format!("Opened {}", dir.display());
                    }
                    Err(e) => {
                        self.theme_editor.status =
                            format!("Could not open {}. The folder is there for you to open. ({e})", dir.display());
                    }
                }
            }
            LibraryEffect::NewCollection => {
                self.open_osk(TextTarget::NewCollectionName);
            }
            LibraryEffect::AddToCollection {
                collection_id,
                game_id,
            } => {
                self.last_message = "Adding to collection...".into();
                let _ = self.cmd_tx.send(Command::AddToCollection {
                    collection_id,
                    game_id,
                });
            }
            LibraryEffect::RemoveFromCollection {
                collection_id,
                game_id,
            } => {
                self.last_message = "Removing from collection...".into();
                let _ = self.cmd_tx.send(Command::RemoveFromCollection {
                    collection_id,
                    game_id,
                });
            }
            LibraryEffect::SaveShelves(shelves) => {
                self.library.shelves = shelves.clone();
                self.settings.shelves = shelves.clone();
                self.last_message = "Smart shelves saved.".into();
                let _ = self.cmd_tx.send(Command::SetShelves(shelves));
            }
            LibraryEffect::SaveLaunchOptions { options } => {
                self.last_message = "Saving launch options...".into();
                let _ = self.cmd_tx.send(Command::SetLaunchOptions { options });
            }
            LibraryEffect::TogglePlayNext(game_id) => {
                if let Some(index) = self.play_next.iter().position(|id| *id == game_id) {
                    self.play_next.remove(index);
                    self.last_message = "Removed from Play next.".into();
                    if self.pending_play_next == Some(game_id) {
                        self.pending_play_next = None;
                    }
                } else {
                    self.play_next.push(game_id);
                    self.last_message = "Added to Play next.".into();
                }
                self.persist_queue();
            }
            LibraryEffect::AddManualGame { exe_path, title } => {
                self.settings.manual_status = "Adding game...".into();
                self.last_message = "Adding game...".into();
                let _ = self.cmd_tx.send(Command::AddManualGame { exe_path, title });
            }
            LibraryEffect::BackupNow => {
                self.settings.backup_status = "Saving backup...".into();
                let _ = self.cmd_tx.send(Command::BackupNow);
            }
            LibraryEffect::RestoreBackup(path) => {
                self.settings.backup_status = "Restoring backup...".into();
                let _ = self.cmd_tx.send(Command::RestoreBackup { path });
            }
            LibraryEffect::ExportUserData(path) => {
                self.last_message = "Exporting user data...".into();
                let _ = self.cmd_tx.send(Command::ExportUserData { path });
            }
            LibraryEffect::ImportUserData(path) => {
                self.last_message = "Importing user data...".into();
                let _ = self.cmd_tx.send(Command::ImportUserData { path });
            }
            LibraryEffect::SetStatus { game_id, status } => {
                let _ = self.cmd_tx.send(Command::SetStatus { game_id, status });
            }
            LibraryEffect::SetNotes { game_id, notes } => {
                let _ = self.cmd_tx.send(Command::SetNotes { game_id, notes });
            }
            LibraryEffect::AddTag { game_id, name } => {
                self.details.tag_error = None;
                let _ = self.cmd_tx.send(Command::AddTag { game_id, name });
            }
            LibraryEffect::RemoveTag { game_id, tag_id } => {
                self.details.tag_error = None;
                let _ = self.cmd_tx.send(Command::RemoveTag { game_id, tag_id });
            }
            LibraryEffect::NewTag => {
                self.details.new_tag_name.clear();
                self.details.tag_error = None;
                self.open_osk(TextTarget::NewTagName);
            }
            LibraryEffect::DeleteTag(tag_id) => {
                self.last_message = "Deleting tag...".into();
                let _ = self.cmd_tx.send(Command::DeleteTag { tag_id });
            }
            LibraryEffect::NewSmartCollection => {
                self.library.smart_draft = Some(SmartDraft::new());
                self.screen = Screen::SmartCollectionEditor;
            }
            LibraryEffect::EditSmartCollection(id) => {
                if let Some(collection) = self
                    .library
                    .collections
                    .iter()
                    .find(|c| c.id == id && c.rules.is_some())
                    .cloned()
                {
                    self.library.smart_draft = Some(SmartDraft::edit(&collection));
                    self.screen = Screen::SmartCollectionEditor;
                }
            }
            LibraryEffect::SaveSmartCollection { id, name, rules } => {
                self.last_message = "Saving smart collection...".into();
                match id {
                    Some(id) => {
                        let _ = self
                            .cmd_tx
                            .send(Command::UpdateSmartCollection { id, name, rules });
                    }
                    None => {
                        let _ = self
                            .cmd_tx
                            .send(Command::CreateSmartCollection { name, rules });
                    }
                }
            }
            LibraryEffect::DeleteSmartCollection(id) => {
                self.last_message = "Deleting collection...".into();
                let _ = self.cmd_tx.send(Command::DeleteCollection { id });
            }
            LibraryEffect::NewBulkTag => {
                self.bulk_tag_ids = self.library.selected.iter().copied().collect();
                self.bulk_tag_name.clear();
                self.library.bulk_picker = None;
                self.library.bulk_picker_focus = false;
                self.open_osk(TextTarget::NewBulkTagName);
            }
            LibraryEffect::BulkAddToCollection {
                collection_id,
                game_ids,
            } => {
                self.last_message = "Adding to collection...".into();
                let _ = self.cmd_tx.send(Command::BulkAddToCollection {
                    collection_id,
                    game_ids,
                });
            }
            LibraryEffect::BulkSetStatus { status, game_ids } => {
                self.last_message = "Setting status...".into();
                let _ = self
                    .cmd_tx
                    .send(Command::BulkSetStatus { status, game_ids });
            }
            LibraryEffect::BulkAddTag { name, game_ids } => {
                self.last_message = "Adding tag...".into();
                let _ = self.cmd_tx.send(Command::BulkAddTag { name, game_ids });
            }
            LibraryEffect::BulkSetHidden { game_ids, hidden } => {
                self.last_message = if hidden {
                    "Hiding games...".into()
                } else {
                    "Unhiding games...".into()
                };
                let _ = self
                    .cmd_tx
                    .send(Command::BulkSetHidden { game_ids, hidden });
            }
            LibraryEffect::SetStartWithWindows(enable) => {
                let exe = ezf_core::startup::current_exe();
                match ezf_core::startup::set_start_with_windows(&exe, enable) {
                    Ok(line) => {
                        self.settings.startup_enabled = enable;
                        self.settings.startup_status = line.clone();
                        self.last_message = line;
                        ezf_core::log::push("app", "Start with Windows changed");
                    }
                    Err(e) => {
                        self.settings.startup_status =
                            format!("Could not change Start with Windows: {e}");
                        self.last_message = self.settings.startup_status.clone();
                    }
                }
                let _ = self.cmd_tx.send(Command::LoadSettingsInfo);
            }
        }
    }

    /// Text of the field the on-screen keyboard targets.
    fn target_text(&self, target: TextTarget) -> String {
        match target {
            TextTarget::Search => self.library.search.clone(),
            TextTarget::IgdbId => self.settings.igdb_client_id.clone(),
            TextTarget::IgdbSecret => self.settings.igdb_client_secret.clone(),
            TextTarget::ThemeName => self.theme_editor.name_input.clone(),
            TextTarget::ThemeColor(index) => self
                .theme_editor
                .color_texts
                .get(index)
                .cloned()
                .unwrap_or_default(),
            TextTarget::BridgeName => self.bridge_editor.profile.name.clone(),
            TextTarget::FixSearch => self
                .fix
                .as_ref()
                .map(|fix| fix.query.clone())
                .unwrap_or_default(),
            TextTarget::NewCollectionName => self.new_collection_name.clone(),
            TextTarget::LaunchArgs => self.details.launch_args.clone(),
            TextTarget::ManualTitle => self.settings.manual_title.clone(),
            TextTarget::DataPath => self.settings.export_import_path.clone(),
            TextTarget::NewTagName => self.details.new_tag_name.clone(),
            TextTarget::GameNotes => self.details.notes_draft.clone(),
            TextTarget::NewSmartName => self
                .library
                .smart_draft
                .as_ref()
                .map(|d| d.name.clone())
                .unwrap_or_default(),
            TextTarget::NewBulkTagName => self.bulk_tag_name.clone(),
        }
    }

    /// Write text back into the field the on-screen keyboard targets.
    fn set_target_text(&mut self, target: TextTarget, text: String) {
        match target {
            TextTarget::Search => self.library.search = text,
            TextTarget::IgdbId => {
                if self.settings.igdb_client_id != text {
                    self.settings.igdb_client_id = text;
                    self.settings.igdb_dirty = true;
                }
            }
            TextTarget::IgdbSecret => {
                if self.settings.igdb_client_secret != text {
                    self.settings.igdb_client_secret = text;
                    self.settings.igdb_dirty = true;
                }
            }
            TextTarget::ThemeName => self.theme_editor.name_input = text,
            TextTarget::ThemeColor(index) => {
                if index >= theme_editor::COLOR_LABELS.len() {
                    return;
                }
                let Some(slot) = self.theme_editor.color_texts.get_mut(index) else {
                    return;
                };
                if *slot == text {
                    return;
                }
                *slot = text;
                let label = theme_editor::COLOR_LABELS[index];
                match theme::parse_hex_color(&self.theme_editor.color_texts[index]) {
                    Ok(color) => {
                        *theme_editor::color_at_mut(&mut self.theme_editor.draft.colors, index) = color;
                        self.theme_editor.color_error = None;
                    }
                    Err(error) => {
                        self.theme_editor.color_error = Some(format!("{label}: {error}"));
                    }
                }
            }
            TextTarget::BridgeName => self.bridge_editor.profile.name = text,
            TextTarget::FixSearch => {
                if let Some(fix) = &mut self.fix {
                    fix.query = text;
                }
            }
            TextTarget::NewCollectionName => self.new_collection_name = text,
            TextTarget::LaunchArgs => self.details.launch_args = text,
            TextTarget::ManualTitle => self.settings.manual_title = text,
            TextTarget::DataPath => self.settings.export_import_path = text,
            TextTarget::NewTagName => self.details.new_tag_name = text,
            TextTarget::GameNotes => self.details.notes_draft = text,
            TextTarget::NewSmartName => {
                if let Some(draft) = &mut self.library.smart_draft {
                    draft.name = text;
                }
            }
            TextTarget::NewBulkTagName => self.bulk_tag_name = text,
        }
    }

    /// Open the modal keyboard for one text field.
    fn open_osk(&mut self, target: TextTarget) {
        let text = self.target_text(target);
        self.osk = OskState::open(target, text);
    }

    /// Copy the keyboard buffer into the target field while it is open.
    fn sync_osk_text(&mut self) {
        if let Some(target) = self.osk.target {
            let text = self.osk.buffer.clone();
            self.set_target_text(target, text);
        }
    }

    /// Close the keyboard: Done keeps the text, Cancel restores the old text.
    fn finish_osk(&mut self, ctx: &egui::Context) {
        let Some(target) = self.osk.target else {
            self.osk.close();
            return;
        };
        if self.osk.cancel {
            let original = self.osk.original.clone();
            self.set_target_text(target, original);
            if target == TextTarget::NewCollectionName {
                self.new_collection_name.clear();
            }
            if target == TextTarget::NewTagName {
                self.details.new_tag_name.clear();
                self.details.tag_error = None;
            }
            if target == TextTarget::NewBulkTagName {
                self.bulk_tag_name.clear();
                self.bulk_tag_ids.clear();
            }
            self.osk.close();
            return;
        }
        // Done: text is already synced into the field.
        if target == TextTarget::NewCollectionName {
            let name = self.osk.buffer.trim().to_string();
            self.osk.close();
            self.new_collection_name.clear();
            if name.is_empty() {
                self.last_message = "A collection needs a name.".into();
            } else {
                self.last_message = "Creating collection...".into();
                let _ = self.cmd_tx.send(Command::CreateCollection { name });
            }
        } else if target == TextTarget::NewTagName {
            let name = self.osk.buffer.trim().to_string();
            self.osk.close();
            self.details.new_tag_name.clear();
            let game_id = self.details.game_id;
            if name.is_empty() {
                self.details.tag_error = Some("A tag needs a name.".into());
            } else if name.chars().count() > ezf_core::repo::MAX_TAG_CHARS {
                self.details.tag_error = Some(format!(
                    "Tag names are limited to {} characters.",
                    ezf_core::repo::MAX_TAG_CHARS
                ));
            } else if let Some(game_id) = game_id {
                self.details.tag_error = None;
                self.last_message = "Adding tag...".into();
                let _ = self.cmd_tx.send(Command::AddTag { game_id, name });
            }
        } else if target == TextTarget::GameNotes {
            let notes = self.osk.buffer.trim().chars().take(500).collect::<String>();
            self.osk.close();
            self.details.notes_draft = notes.clone();
            if let Some(game_id) = self.details.game_id {
                let _ = self.cmd_tx.send(Command::SetNotes { game_id, notes });
            }
        } else if target == TextTarget::NewBulkTagName {
            let name = self.osk.buffer.trim().to_string();
            self.osk.close();
            self.bulk_tag_name.clear();
            let ids = std::mem::take(&mut self.bulk_tag_ids);
            if name.is_empty() {
                self.report_error(ctx, "A tag needs a name.".into());
            } else if name.chars().count() > ezf_core::repo::MAX_TAG_CHARS {
                self.report_error(
                    ctx,
                    format!(
                        "Tag names are limited to {} characters.",
                        ezf_core::repo::MAX_TAG_CHARS
                    ),
                );
            } else if ids.is_empty() {
                self.report_error(ctx, "No games are selected.".into());
            } else {
                self.last_message = "Adding tag...".into();
                let _ = self.cmd_tx.send(Command::BulkAddTag { name, game_ids: ids });
            }
        } else {
            self.osk.close();
        }
    }

    /// OSK keys and real-keyboard input while the keyboard is open.
    fn handle_osk_navigation(&mut self, ctx: &egui::Context) {
        if input::take_menu(ctx) {
            // Alt+M also sends a text event with `m`. Do not type it into
            // the keyboard buffer on the way to Done.
            self.osk.done = true;
            self.sync_osk_text();
            return;
        }
        if input::take_back(ctx) {
            osk::backspace(&mut self.osk);
        }
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            match event {
                egui::Event::Text(text) => osk::type_text(&mut self.osk, &text),
                egui::Event::Key {
                    key: egui::Key::Backspace,
                    pressed: true,
                    physical_key: Some(_),
                    ..
                } => osk::backspace(&mut self.osk),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    pressed: true,
                    physical_key: Some(_),
                    ..
                } => self.osk.done = true,
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    physical_key: Some(_),
                    ..
                } => self.osk.cancel = true,
                _ => {}
            }
        }
        self.sync_osk_text();
    }

    /// Start, advance, or leave attract mode. Returns true when input just
    /// left the attract screen, so that input must not reach the library.
    fn update_attract(&mut self, ctx: &egui::Context, now: f64) -> bool {
        let on_library = self.screen == Screen::Library;
        let keyboard_open = self.osk.open;
        let any = input::any_input(ctx);
        if any || !on_library || keyboard_open {
            self.attract_idle.touch(now);
        }
        if self.attract_active {
            if any || !on_library || keyboard_open {
                self.attract_active = false;
                self.attract_exit_guard = now + 0.4;
                self.last_message = "Library".into();
                return true;
            }
            if self.attract_slides.is_empty() {
                self.attract_active = false;
                return false;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            return false;
        }
        if attract::should_start(
            self.attract_on,
            on_library,
            keyboard_open,
            self.attract_idle.idle_secs(now),
            self.attract_idle_secs,
        ) {
            let slides = attract::slides(&self.entries, &self.theme);
            if !slides.is_empty() {
                self.attract_active = true;
                self.attract_slides = slides;
                self.attract_slide_started = now;
                self.last_message = "Attract mode".into();
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        false
    }

    /// Leave kiosk mode when Back + Start stay held for 2 seconds.
    fn tick_kiosk(&mut self, ctx: &egui::Context, now: f64) {
        if !self.kiosk_on || self.screen != Screen::Library || self.osk.open {
            return;
        }
        let held = input::start_back_held();
        if self.kiosk_hold.update(now, held, 2.0) {
            self.kiosk_on = false;
            self.settings.kiosk_on = false;
            self.last_message = "Kiosk mode off.".into();
            let _ = self.cmd_tx.send(Command::SetSetting {
                key: ezf_core::settings::KIOSK_MODE_KEY.into(),
                value: "off".into(),
            });
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    /// Apply app-level actions: Back, Menu (layout), View (sort/filter),
    /// previous/next sidebar view.
    fn handle_navigation(&mut self, ctx: &egui::Context, effects: &mut Vec<LibraryEffect>) {
        if self.pending_play_next.is_some() && input::take_back(ctx) {
            self.pending_play_next = None;
            self.last_message = "Play next cancelled.".into();
            return;
        }
        let start = input::take_menu(ctx);
        if start {
            if let Some(target) = ctx.memory(|m| m.focused()).and_then(osk::target_for_id) {
                self.open_osk(target);
                return;
            }
        }
        match self.screen {
            Screen::Library => {
                if self.library.jump_open {
                    if input::take_back(ctx) {
                        self.library.close_jump();
                        self.last_message = "Jump closed.".into();
                    }
                    return;
                }
                if self.library.quick_menu.is_some() {
                    if input::take_back(ctx) {
                        self.library.quick_menu = None;
                        self.last_message = "Quick menu closed.".into();
                    }
                    return;
                }
                if self.library.bulk_picker.is_some() {
                    if input::take_back(ctx) {
                        self.library.bulk_picker = None;
                        self.library.bulk_picker_focus = false;
                        self.last_message = "Picker closed.".into();
                    }
                    return;
                }
                if self.library.select_mode {
                    if input::take_back(ctx) {
                        self.library.exit_select();
                        self.last_message = "Selection cancelled.".into();
                    }
                    return;
                }
                if input::take_next_view(ctx) {
                    self.library.next_blade();
                    self.last_message = format!("View: {}", self.library.current_view_label());
                }
                if input::take_previous_view(ctx) {
                    self.library.previous_blade();
                    self.last_message = format!("View: {}", self.library.current_view_label());
                }
                if start {
                    self.library.cycle_layout(effects);
                    self.last_message = format!("Layout: {}", self.library.layout_label());
                }
                if input::take_view(ctx) {
                    effects.push(LibraryEffect::OpenSortFilter);
                }
                if input::take_back(ctx) {
                    self.last_message = "Back (B / Escape)".into();
                }
            }
            Screen::SortFilter => {
                if input::take_back(ctx) {
                    effects.push(LibraryEffect::CloseOverlay);
                }
            }
            Screen::Details => {
                if input::take_back(ctx) {
                    if self.details.work_dir_picker.is_some() {
                        self.details.work_dir_picker = None;
                        self.details.pending_focus = Some("work_dir");
                    } else {
                        effects.push(LibraryEffect::CloseOverlay);
                    }
                }
            }
            Screen::FilePicker | Screen::FixMatch => {
                if input::take_back(ctx) {
                    effects.push(LibraryEffect::CloseOverlay);
                }
            }
            Screen::Review => {
                if input::take_back(ctx) {
                    if self.review.exe_choices.is_some() {
                        self.review.close_exe_choices();
                    } else {
                        effects.push(LibraryEffect::CloseOverlay);
                    }
                }
            }
            Screen::Settings => {
                if input::take_back(ctx) {
                    if self.settings.manual_browse.is_some() {
                        self.settings.manual_browse = None;
                        self.settings.pending_focus = Some("manual_browse".into());
                    } else if self.settings.folder_picker.is_some() {
                        self.settings.folder_picker = None;
                        self.settings.pending_focus = Some("add_folder".into());
                    } else if self.settings.restore_confirm.is_some() {
                        self.settings.restore_confirm = None;
                        self.settings.backup_status = "Restore cancelled.".into();
                    } else {
                        self.screen = Screen::Library;
                    }
                }
            }
            Screen::ThemeEditor => {
                if input::take_back(ctx) {
                    if self.theme_editor.picker.is_some() {
                        self.theme_editor.picker = None;
                        self.theme_editor.pending_focus = Some("bg_choose".into());
                    } else if self.theme_editor.font_picker {
                        self.theme_editor.font_picker = false;
                        self.theme_editor.pending_focus = Some("family".into());
                    } else {
                        effects.push(LibraryEffect::CloseOverlay);
                    }
                }
            }
            Screen::BridgeEditor => {
                if input::take_back(ctx) {
                    effects.push(LibraryEffect::CloseOverlay);
                }
            }
            Screen::SmartCollectionEditor => {
                if input::take_back(ctx) {
                    effects.push(LibraryEffect::CloseOverlay);
                }
            }
            Screen::Loading => {}
        }
    }

    fn hints(&self) -> Vec<Hint> {
        if self.attract_active {
            return vec![];
        }
        if self.osk.open {
            return match self.input.last_device {
                Device::Gamepad => vec![
                    ("D-pad", "Move"),
                    ("A", "Type"),
                    ("B", "Delete"),
                    ("Start", "Done"),
                ],
                Device::Keyboard => vec![
                    ("Arrows", "Move"),
                    ("Enter", "Type"),
                    ("Esc", "Delete"),
                    ("Alt+M", "Done"),
                ],
                Device::Mouse => vec![("Click", "Type")],
            };
        }
        match self.screen {
            Screen::Library => match self.input.last_device {
                Device::Gamepad => {
                    let mut hints = vec![
                        ("D-pad", "Move"),
                        ("A", "Accept"),
                        ("B", "Back"),
                        ("View", "Sort & filter"),
                        ("Start", "Layout / keyboard"),
                        ("LB / RB", "Switch view"),
                    ];
                    if self.kiosk_on {
                        hints.push(("Back+Start 2s", "Leave kiosk"));
                    }
                    hints
                }
                Device::Keyboard => vec![
                    ("Arrows", "Move"),
                    ("Enter", "Accept"),
                    ("Esc", "Back"),
                    ("Alt+V", "Sort & filter"),
                    ("Alt+M", "Layout / keyboard"),
                    ("Alt+←/→", "Switch view"),
                ],
                Device::Mouse => vec![("Click", "Select"), ("Wheel", "Scroll")],
            },
            Screen::SortFilter => match self.input.last_device {
                Device::Gamepad => vec![("D-pad", "Move"), ("A", "Choose"), ("B", "Close")],
                Device::Keyboard => vec![("Arrows", "Move"), ("Enter", "Choose"), ("Esc", "Close")],
                Device::Mouse => vec![("Click", "Select"), ("Wheel", "Scroll")],
            },
            Screen::Details => match self.input.last_device {
                Device::Gamepad => vec![
                    ("D-pad", "Move"),
                    ("◀ / ▶", "Stars"),
                    ("A", "Accept"),
                    ("B", "Back"),
                ],
                Device::Keyboard => vec![
                    ("Arrows", "Move"),
                    ("← / →", "Stars"),
                    ("Enter", "Accept"),
                    ("Esc", "Back"),
                ],
                Device::Mouse => vec![("Click", "Select"), ("Wheel", "Scroll")],
            },
            Screen::Review => match self.input.last_device {
                Device::Gamepad => vec![("D-pad", "Move"), ("A", "Accept"), ("B", "Back")],
                Device::Keyboard => vec![("Arrows", "Move"), ("Enter", "Accept"), ("Esc", "Back")],
                Device::Mouse => vec![("Click", "Select"), ("Wheel", "Scroll")],
            },
            Screen::FilePicker | Screen::FixMatch => match self.input.last_device {
                Device::Gamepad => vec![("D-pad", "Move"), ("A", "Choose"), ("B", "Cancel")],
                Device::Keyboard => vec![("Arrows", "Move"), ("Enter", "Choose"), ("Esc", "Cancel")],
                Device::Mouse => vec![("Click", "Select"), ("Wheel", "Scroll")],
            },
            Screen::BridgeEditor => match self.input.last_device {
                Device::Gamepad => vec![
                    ("D-pad", "Move"),
                    ("◀ / ▶", "Cycle output"),
                    ("A", "Capture key"),
                    ("B", "Back"),
                ],
                Device::Keyboard => vec![
                    ("Arrows", "Move"),
                    ("← / →", "Cycle output"),
                    ("Enter", "Capture key"),
                    ("Esc", "Back"),
                ],
                Device::Mouse => vec![("Click", "Cycle or capture")],
            },
            Screen::Settings | Screen::ThemeEditor | Screen::SmartCollectionEditor => {
                match self.input.last_device {
                    Device::Gamepad => vec![("D-pad", "Move"), ("A", "Accept"), ("B", "Back")],
                    Device::Keyboard => vec![("Arrows", "Move"), ("Enter", "Accept"), ("Esc", "Back")],
                    Device::Mouse => vec![("Click", "Select")],
                }
            }
            Screen::Loading => vec![],
        }
    }

    fn loading_screen(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        ui.add_space(48.0);
        widgets::brand_logo_shining(ui, &self.theme, 104.0, now as f32);
        ui.add_space(22.0);
        ui.label(
            RichText::new("PRESS START ON YOUR LIBRARY")
                .color(self.theme.colors.accent)
                .size(self.theme.fonts.title_size * 0.8),
        );
        ui.add_space(6.0);
        ui.label("Loading your library...");
        if !self.scan_status.is_empty() {
            ui.label(
                RichText::new(&self.scan_status)
                    .color(self.theme.colors.muted_text)
                    .size(self.theme.fonts.small_size),
            );
        }
        if let Some(error) = &self.startup_error {
            ui.add_space(8.0);
            ui.colored_label(self.theme.colors.focus_ring, error);
        }
    }

    /// Boot splash painted above the whole window in a foreground area: an
    /// opaque cover that hides the library and the strips, soft accent glows,
    /// the emblem with a shine, and the press-start line. `state.cover` fades
    /// the cover out at the end to reveal the screen below; `state.alpha`
    /// fades the content. The area takes pointer input while it shows, so
    /// clicks do not reach the screen under it.
    fn draw_boot_splash(&self, ctx: &egui::Context, state: crate::motion::SplashState) {
        let theme = &self.theme;
        let screen = ctx.content_rect();
        let cover = state.cover.clamp(0.0, 1.0);
        let alpha = state.alpha.clamp(0.0, 1.0);
        let fade = |base: f32, scale: f32| (base * scale).round().clamp(0.0, 255.0) as u8;
        // Shine timing follows the splash itself, not the app clock, so the
        // emblem and the light band shine from the first frame.
        let shine_time = state.progress * self.boot.duration_ms / 1000.0;
        egui::Area::new(egui::Id::unique("ezf_boot_splash"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (area, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click_and_drag());
                let painter = ui.painter().with_clip_rect(area);
                painter.rect_filled(
                    area,
                    egui::CornerRadius::ZERO,
                    widgets::with_alpha(theme.colors.app_background, fade(255.0, cover)),
                );
                let center = egui::pos2(area.center().x, area.center().y - area.height() * 0.05);
                let logo_size = (area.height() * 0.21).clamp(110.0, 190.0);
                // Stacked low-alpha circles give a smooth accent glow behind
                // the emblem without visible rings.
                for layer in 0..16 {
                    let radius = logo_size * (1.95 - 0.06 * layer as f32);
                    painter.circle_filled(
                        center,
                        radius,
                        widgets::with_alpha(theme.colors.accent, fade(3.5, cover)),
                    );
                }
                // Slow light band across the splash, in step with the emblem shine.
                if theme.motion.enabled && theme.motion.sheen_ms > 0.0 {
                    if let Some(t) =
                        crate::motion::sweep_phase(shine_time, crate::motion::LOADING_SHINE_MS)
                    {
                        widgets::paint_sheen_band(
                            &painter,
                            area,
                            theme.layout.blade_slant.clamp(0.0, 40.0),
                            theme,
                            t,
                            fade(52.0, cover),
                            0.26,
                        );
                    }
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                    ui.set_opacity(alpha);
                    let logo_rect =
                        egui::Rect::from_center_size(center, egui::vec2(logo_size, logo_size));
                    widgets::paint_brand_logo(ui.painter(), theme, logo_rect, Some(shine_time));
                    let text_y = logo_rect.bottom() + (logo_size * 0.22).max(24.0);
                    ui.painter().text(
                        egui::pos2(area.center().x, text_y),
                        egui::Align2::CENTER_CENTER,
                        "PRESS START ON YOUR LIBRARY",
                        egui::FontId::new(
                            (theme.fonts.title_size * 0.8).max(13.0),
                            theme.font_family(),
                        ),
                        theme.colors.accent,
                    );
                    let line = egui::Rect::from_center_size(
                        egui::pos2(area.center().x, text_y + theme.fonts.title_size + 12.0),
                        egui::vec2((logo_size * 1.6).min(300.0), 2.0),
                    );
                    widgets::horizontal_fade(
                        ui.painter(),
                        line,
                        theme.colors.focus_ring,
                        widgets::with_alpha(theme.colors.accent, 0),
                    );
                });
            });
    }

    fn draw_screen(&mut self, ui: &mut egui::Ui, screen: Screen, effects: &mut Vec<LibraryEffect>) {
        match screen {
            Screen::Loading => self.loading_screen(ui),
            Screen::Library => {
                library::draw(
                    ui,
                    &self.theme,
                    &self.entries,
                    &mut self.library,
                    &mut self.images,
                    effects,
                    self.kiosk_on,
                );
            }
            Screen::SortFilter => {
                sort_filter::draw(ui, &self.theme, &self.entries, &mut self.library, effects);
            }
            Screen::Details => {
                let game_id = self.details.game_id;
                if let Some(entry) = game_id.and_then(|id| {
                    self.entries.iter().find(|e| e.game.id == id)
                }) {
                    let playing_since = self
                        .running
                        .as_ref()
                        .filter(|r| r.game_id == entry.game.id)
                        .map(|r| r.started_at);
                    let collections = &self.library.collections;
                    let game_collections = self.library.game_collections(entry.game.id).to_vec();
                    let in_play_next = self.play_next.contains(&entry.game.id);
                    let tags = self.library.tags.clone();
                    let game_tag_ids = self.library.game_tag_ids(entry.game.id).to_vec();
                    let sessions = self.details.sessions.clone();
                    let sessions_total = self.details.sessions_total;
                    details::draw_details(
                        ui,
                        &self.theme,
                        &self.entries,
                        entry,
                        &mut self.details,
                        &mut self.images,
                        &self.bridge_profiles,
                        self.bridge_default_profile,
                        playing_since,
                        collections,
                        &game_collections,
                        in_play_next,
                        &tags,
                        &game_tag_ids,
                        &sessions,
                        sessions_total,
                        effects,
                    );
                } else {
                    ui.heading("Game details");
                    ui.label(
                        RichText::new("This game is no longer in the library.")
                            .color(self.theme.colors.muted_text),
                    );
                }
            }
            Screen::Review => {
                review::draw(ui, &self.theme, &mut self.review, effects);
            }
            Screen::FilePicker => {
                if let Some(picker) = &mut self.picker {
                    let title = self
                        .entries
                        .iter()
                        .find(|e| e.game.id == picker.game_id)
                        .map(|e| e.game.title.clone())
                        .unwrap_or_default();
                    details::draw_picker(
                        ui,
                        &self.theme,
                        &title,
                        picker,
                        &mut self.images,
                        effects,
                    );
                }
            }
            Screen::FixMatch => {
                if let Some(fix) = &mut self.fix {
                    details::draw_fix_match(ui, &self.theme, fix, effects);
                }
            }
            Screen::Settings => {
                let view = SettingsView {
                    theme_name: &self.theme_name,
                    fullscreen: self.fullscreen,
                    bridge_on: self.bridge_on,
                    scan_status: &self.scan_status,
                    meta_status: &self.meta_status,
                    last_message: &self.last_message,
                };
                settings_screen::draw(ui, &self.theme, &mut self.settings, &view, effects);
            }
            Screen::ThemeEditor => {
                let themes_dir = self.paths.themes();
                theme_editor::draw(
                    ui,
                    &self.theme,
                    &mut self.theme_editor,
                    &themes_dir,
                    effects,
                );
            }
            Screen::BridgeEditor => {
                bridge_editor::draw(ui, &self.theme, &mut self.bridge_editor, effects);
            }
            Screen::SmartCollectionEditor => {
                smart_collection::draw(ui, &self.theme, &self.entries, &mut self.library, effects);
            }
        }
    }

    /// Status text shown on the right side of the top strip: the last action
    /// and metadata progress, without duplicating an open error banner.
    fn status_text(&self) -> String {
        let error_text = self.error.as_ref().map(|(message, _)| message.as_str());
        let mut parts: Vec<&str> = Vec::new();
        if !self.last_message.is_empty()
            && self.last_message != "none yet"
            && error_text != Some(self.last_message.as_str())
        {
            parts.push(&self.last_message);
        }
        if !self.meta_status.is_empty() {
            parts.push(&self.meta_status);
        }
        parts.join("  ·  ")
    }

    /// Values for the top status strip: blade tint, blade title, short
    /// detail, and status text.
    fn strip_info(&self) -> (egui::Color32, String, String, String) {
        let detail = match self.screen {
            Screen::Library => {
                let count = library::visible_games(&self.entries, &self.library).len();
                format!("{count} in this blade")
            }
            Screen::Details => self
                .details
                .game_id
                .and_then(|id| self.entries.iter().find(|e| e.game.id == id))
                .map(|e| e.game.title.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
        let (title, tint): (String, egui::Color32) = match self.screen {
            Screen::Library => {
                let title = self.library.current_view_label();
                let tint = match self.library.collection_id {
                    Some(_) => self.theme.colors.accent,
                    None => self.theme.blade_tint(self.library.view.as_str()),
                };
                (title, tint)
            }
            Screen::SortFilter => ("Sort & filter".into(), self.theme.colors.accent),
            Screen::Details => ("Details".into(), self.theme.colors.accent),
            Screen::Review => ("Review installs".into(), self.theme.colors.accent),
            Screen::FilePicker => ("Choose art".into(), self.theme.colors.accent),
            Screen::FixMatch => ("Fix match".into(), self.theme.colors.accent),
            Screen::Settings => ("Settings".into(), self.theme.colors.accent),
            Screen::ThemeEditor => ("Theme editor".into(), self.theme.colors.accent),
            Screen::BridgeEditor => ("Controller bridge".into(), self.theme.colors.accent),
            Screen::SmartCollectionEditor => ("Smart collection".into(), self.theme.colors.accent),
            Screen::Loading => ("Loading".into(), self.theme.colors.accent),
        };
        (tint, title, detail, self.status_text())
    }

    /// One muted status line in the top-right corner: scan/metadata progress
    /// and the last action. Kept out of the focus order and out of the way of
    /// the hint bar. Shown only when the top strip is hidden (kiosk mode).
    fn draw_status_line(&self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        let status = self.status_text();
        if status.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("ezf_status_line"))
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16.0, 20.0))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_max_width(480.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(status)
                            .color(self.theme.colors.muted_text)
                            .size(self.theme.fonts.small_size),
                    )
                    .truncate(),
                );
            });
    }
}

impl eframe::App for EzfApp {
    fn on_exit(&mut self) {
        // Close the open play session at the exit time before the process ends.
        let (done_tx, done_rx) = channel();
        if self.cmd_tx.send(Command::Shutdown { done: done_tx }).is_ok() {
            let _ = done_rx.recv_timeout(std::time::Duration::from_secs(2));
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // eframe calls logic while the window is minimized, but does not run
        // ui. Handle worker events here so GameExited can restore the window.
        // Pause background loops while minimized.
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if minimized {
            self.images.set_paused(true);
        }
        let events: Vec<Event> = self.evt_rx.try_iter().collect();
        self.handle_events(ctx, events);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.images.poll(&ctx);
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        self.images.set_paused(minimized);
        self.input.update(&ctx);
        // A Windows startup launch opens minimized in the taskbar. Kiosk mode
        // and startup errors never set this flag.
        let starting_minimized = self.start_minimized_once;
        if starting_minimized {
            self.start_minimized_once = false;
            if !minimized {
                // Show the window minimized on its very first show, so it
                // never flashes fullscreen at sign-in. The Minimized command
                // still runs as the fallback.
                self.minimize_hook = crate::startup_window::arm_minimize_on_first_show();
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        } else if self.minimize_hook && !minimized {
            // The window is visible again: make sure winit has its window
            // procedure back.
            crate::startup_window::disarm_minimize_on_first_show();
            self.minimize_hook = false;
        }

        // Boot splash: one short startup emblem with a shine and the startup
        // chime, then a fade to the library. `boot_ms = 0` or motion off
        // skips it. A minimized startup launch skips it too, so nothing
        // chimes at sign-in; the chime plays when the library first shows.
        let boot_duration = if self.theme.motion.enabled {
            self.theme.motion.boot_ms
        } else {
            0.0
        };
        if self.boot_pending {
            self.boot_pending = false;
            if !starting_minimized && boot_duration > 0.0 && self.startup_error.is_none() {
                self.boot.start(now, boot_duration);
            }
        }
        let boot = self.boot.sample(now);
        let boot_active = boot.is_some();
        if boot_active {
            ctx.request_repaint();
            // The splash is up: keep keys, pad presses, and text away from the
            // widgets under it. The splash area also takes pointer input.
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_))
                });
            });
            // The chime belongs to the splash; do not play it again when the
            // library shows.
            if !self.startup_chimed && !minimized {
                crate::sound::play(crate::sound::Sound::Startup);
                self.startup_chimed = true;
            }
        }

        let exited_attract = self.update_attract(&ctx, now);
        if exited_attract {
            // The input that leaves attract mode must not also activate a
            // library control.
            ctx.input_mut(|i| i.events.clear());
        }
        self.tick_kiosk(&ctx, now);

        // Gamepad A on a text field starts editing in egui-pad. That is the
        // moment to show EZF's on-screen keyboard.
        let attract_blocked = self.attract_active || now < self.attract_exit_guard;
        if !self.osk.open
            && !attract_blocked
            && !boot_active
            && self.input.last_device == Device::Gamepad
            && EguiPad::is_editing_text(&ctx)
        {
            if let Some(target) = ctx.memory(|m| m.focused()).and_then(osk::target_for_id) {
                self.open_osk(target);
            }
        }

        let mut effects: Vec<LibraryEffect> = Vec::new();
        if !attract_blocked && !exited_attract && !boot_active {
            if self.osk.open {
                self.handle_osk_navigation(&ctx);
                self.sync_osk_text();
                if self.osk.done || self.osk.cancel {
                    self.finish_osk(&ctx);
                }
            } else {
                self.handle_navigation(&ctx, &mut effects);
            }
        }

        // Theme editor: show the draft theme live while editing.
        if self.screen == Screen::ThemeEditor && self.theme != self.theme_editor.draft {
            self.theme = self.theme_editor.draft.clone();
            self.theme.apply(&ctx);
        }
        crate::sound::set_config(&self.theme.sound);
        // Startup chime once, when the library first shows.
        if !self.startup_chimed
            && self.screen == Screen::Library
            && !minimized
            && !starting_minimized
            && !attract_blocked
        {
            crate::sound::play(crate::sound::Sound::Startup);
            self.startup_chimed = true;
        }

        // Drop an expired error banner.
        if let Some((_, until)) = &self.error {
            if now > *until {
                self.error = None;
            }
        }

        let screen = self.screen;
        let attract_active = attract_blocked;
        let osk_open = self.osk.open;
        let mut screen_effects: Vec<LibraryEffect> = Vec::new();
        // Shared push transition when the screen or overlay changes.
        if self.last_screen_drawn != Some(screen) {
            if self.last_screen_drawn.is_some() && screen != Screen::Loading {
                let motion_cfg = &self.theme.motion;
                let dir = if screen == Screen::Library { -1.0 } else { 1.0 };
                let duration = if motion_cfg.enabled {
                    motion_cfg.slide_ms
                } else {
                    0.0
                };
                self.screen_push.start(now, duration, dir);
            }
            self.last_screen_drawn = Some(screen);
        }
        let push = self.screen_push.sample(now);
        if push.is_some() {
            ctx.request_repaint();
        }
        let hints = if attract_active { Vec::new() } else { self.hints() };
        let strip = if screen != Screen::Loading && !self.kiosk_on {
            Some(self.strip_info())
        } else {
            None
        };
        let theme = self.theme.clone();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme.colors.app_background))
            .show(ui, |ui| {
                widgets::fill_background(ui, &self.theme);
                if attract_active {
                    attract::draw(
                        ui,
                        &self.theme,
                        &self.entries,
                        &self.attract_slides,
                        self.attract_slide_started,
                        now,
                        &mut self.images,
                    );
                } else {
                    // Top status strip and bottom button-hint strip frame the
                    // screen like the 360 dashboard chrome. Both take layout
                    // space, so no screen content sits under them.
                    if let Some((tint, title, detail, status)) = &strip {
                        egui::Panel::top("ezf_top_strip")
                            .frame(egui::Frame::NONE)
                            .exact_size(widgets::TOP_STRIP_HEIGHT)
                            .resizable(false)
                            .show_separator_line(false)
                            .show(ui, |ui| {
                                widgets::top_strip(ui, &self.theme, *tint, title, detail, status);
                            });
                    }
                    if !hints.is_empty() {
                        egui::Panel::bottom("ezf_hint_strip")
                            .frame(egui::Frame::NONE)
                            .exact_size(widgets::HINT_STRIP_HEIGHT)
                            .resizable(false)
                            .show_separator_line(false)
                            .show(ui, |ui| {
                                let width = ui.available_width();
                                widgets::hint_strip(ui, &self.theme, &hints, width);
                            });
                    }
                    if osk_open {
                        EguiPad::screen(ui, "ezf_osk", |ui| {
                            osk::draw(ui, &self.theme, &mut self.osk);
                        });
                    } else {
                        // The push offset and fade wrap every screen the same way;
                        // the same scope is used at rest so widget ids stay stable.
                        let (shift, alpha) = match push {
                            Some(p) => (p.offset * p.dir * 28.0, p.alpha),
                            None => (0.0, 1.0),
                        };
                        // The available rect excludes the top and bottom strips.
                        let area = ui.available_rect_before_wrap();
                        let clip = ui.clip_rect().intersect(area);
                        let rect = area.translate(egui::vec2(shift, 0.0));
                        ui.scope_builder(
                            egui::UiBuilder::new().max_rect(rect).layout(*ui.layout()),
                            |ui| {
                                ui.set_clip_rect(clip);
                                ui.set_opacity(alpha);
                                EguiPad::screen(ui, screen, |ui| {
                                    self.draw_screen(ui, screen, &mut screen_effects);
                                });
                            },
                        );
                    }
                }
            });
        // The boot splash sits above the whole window, strips included, and
        // takes pointer input so clicks cannot reach the screen below.
        if let Some(splash) = boot {
            self.draw_boot_splash(&ctx, splash);
        }
        // Pause loops that were not drawn this frame (other screens, modals,
        // and hidden windows) so they keep their place without decoding.
        self.images.end_frame(&ctx);
        if self.osk.open {
            self.sync_osk_text();
            if self.osk.done || self.osk.cancel {
                self.finish_osk(&ctx);
            }
        }
        for effect in effects.drain(..).chain(screen_effects.drain(..)) {
            self.apply_effect(&ctx, effect);
        }

        // Short launch wipe with the game title while the game starts.
        if let Some(wipe) = self.launch_wipe.sample(now) {
            let title = self.launch_title.clone();
            let shown = if title.chars().count() > 30 {
                title.chars().take(29).collect::<String>() + "…"
            } else {
                title
            };
            let theme = &self.theme;
            let alpha = wipe.alpha;
            let t = crate::motion::blade_curve(wipe.progress);
            egui::Area::new(egui::Id::unique("ezf_launch_wipe"))
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .order(egui::Order::Foreground)
                .interactable(false)
                .show(&ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(380.0, 74.0),
                        egui::Sense::hover(),
                    );
                    let painter = ui.painter();
                    let faded = |color: egui::Color32| {
                        widgets::with_alpha(color, (color.a() as f32 * alpha).round() as u8)
                    };
                    painter.rect(
                        rect,
                        theme.corner_radius(),
                        faded(theme.colors.panel),
                        egui::Stroke::new(2.0, faded(theme.colors.accent)),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("Launching {shown}"),
                        egui::FontId::new(
                            theme.fonts.title_size * 0.8,
                            theme.font_family(),
                        ),
                        faded(theme.colors.text),
                    );
                    widgets::paint_sheen_band(
                        &painter.with_clip_rect(rect),
                        rect.shrink(2.0),
                        theme.layout.blade_slant.clamp(0.0, 40.0),
                        theme,
                        t,
                        (120.0 * alpha).round() as u8,
                        0.35,
                    );
                });
            ctx.request_repaint();
        }

        // Soft tick when focus moves from one widget to another. Silent while
        // the boot splash covers the screen.
        let focused_now = ctx.memory(|m| m.focused());
        if !boot_active {
            if let (Some(was), Some(now_id)) = (self.last_focus, focused_now) {
                if was != now_id {
                    crate::sound::play(crate::sound::Sound::Tick);
                }
            }
        }
        self.last_focus = focused_now;

        if !matches!(self.screen, Screen::Loading)
            && !self.attract_active
            && !self.osk.open
            && self.kiosk_on
            && !boot_active
        {
            self.draw_status_line(ui);
        }

        if let Some((message, _)) = &self.error {
            egui::Area::new(egui::Id::unique("ezf_error_banner"))
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 52.0))
                .interactable(false)
                .show(&ctx, |ui| {
                    egui::Frame::new()
                        .fill(self.theme.colors.panel)
                        .stroke(egui::Stroke::new(2.0, self.theme.colors.focus_ring))
                        .corner_radius(self.theme.corner_radius())
                        .inner_margin(egui::Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.set_max_width(640.0);
                            ui.label(
                                RichText::new(message)
                                    .color(self.theme.colors.text)
                                    .size(self.theme.fonts.body_size),
                            );
                        });
                });
        }

        if let Some(next) = self.pending_play_next {
            if !self.attract_active && !self.osk.open {
                if let Some(title) = self
                    .entries
                    .iter()
                    .find(|e| e.game.id == next)
                    .map(|e| e.game.title.clone())
                {
                    let mut confirm = false;
                    let mut dismiss = false;
                    egui::Area::new(egui::Id::unique("ezf_play_next_prompt"))
                        .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -54.0))
                        .show(&ctx, |ui| {
                            egui::Frame::new()
                                .fill(self.theme.colors.panel)
                                .stroke(egui::Stroke::new(2.0, self.theme.colors.accent))
                                .corner_radius(self.theme.corner_radius())
                                .inner_margin(egui::Margin::symmetric(16, 10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(format!("Play next: {title}"))
                                                .color(self.theme.colors.text)
                                                .size(self.theme.fonts.body_size),
                                        );
                                        let launch = widgets::button(ui, &self.theme, "Launch");
                                        if self.play_next_focus {
                                            launch.request_focus();
                                        }
                                        if widgets::is_accepted(ui, &launch) {
                                            confirm = true;
                                        }
                                        let not_now = widgets::button(ui, &self.theme, "Not now");
                                        if widgets::is_accepted(ui, &not_now) {
                                            dismiss = true;
                                        }
                                    });
                                });
                        });
                    self.play_next_focus = false;
                    if confirm {
                        self.pending_play_next = None;
                        self.last_message = "Starting...".into();
                        self.start_launch_wipe(&ctx, next);
                        let _ = self.cmd_tx.send(Command::Launch { game_id: next });
                    } else if dismiss {
                        self.pending_play_next = None;
                        self.last_message = "Play next skipped.".into();
                    }
                } else {
                    self.pending_play_next = None;
                }
            }
        }

        if matches!(self.screen, Screen::Loading) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let _ = (SETTING_ACTIVE_THEME, SETTING_IGDB_CLIENT_ID, SETTING_IGDB_CLIENT_SECRET);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ezf_core::db::open_in_memory;
    use ezf_core::model::{Game, Source};

    fn active(session_id: i64, game_id: i64, started_at: i64, started: bool) -> ActiveSession {
        ActiveSession {
            session_id,
            game_id,
            started_at,
            started,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn startup_launch_opens_minimized_unless_kiosk_or_error() {
        assert!(
            !starts_minimized(false, false, false),
            "a normal launch stays visible"
        );
        assert!(
            starts_minimized(true, false, false),
            "a startup launch opens minimized"
        );
        assert!(
            !starts_minimized(true, true, false),
            "kiosk mode opens visible"
        );
        assert!(
            !starts_minimized(true, false, true),
            "a startup error opens visible"
        );
    }

    /// A successful manual add clears the "Adding game..." status; a failure
    /// keeps the error text in the section.
    #[test]
    fn manual_add_status_clears_after_success() {
        let mut status = "Adding game...".to_string();
        update_manual_status(&mut status, "Added game by hand.");
        assert!(status.is_empty());

        let mut status = "Adding game...".to_string();
        update_manual_status(&mut status, "Could not add manual game: exe not found");
        assert_eq!(status, "Could not add manual game: exe not found");

        let mut status = "Choose an exe and type a title first.".to_string();
        update_manual_status(&mut status, "Added game by hand.");
        assert!(status.is_empty());
    }

    /// A tracked game that exits while the window is minimized must stop the
    /// bridge and close the play session at the exit time. No UI repaint and
    /// no event handling run in this test.
    #[test]
    fn game_exit_closes_session_and_stops_bridge_without_ui() {
        // Global bridge switch is off; this game turns the bridge on.
        let bridge = ControllerBridge::detached(false, crate::bridge::Bindings::builtin());
        bridge.begin_session(true, crate::bridge::Bindings::builtin());
        assert_eq!(bridge.test_state(), (true, false, true));

        let conn = open_in_memory().unwrap();
        let game = Game::new(Source::Loose, "test-game", "Test Game");
        let game_id = repo::upsert_game(&conn, &game).unwrap();
        let session_id = repo::start_session(&conn, game_id, 1000).unwrap();
        let mut active_session = Some(active(session_id, game_id, 1000, false));

        // The game process is seen: the bridge can inject, and a Backlog game
        // moves to Playing.
        repo::set_status(&conn, game_id, GameStatus::Backlog).unwrap();
        assert_eq!(
            mark_session_running(&mut active_session, &bridge, session_id, &conn),
            Some(game_id)
        );
        assert_eq!(
            repo::get_prefs(&conn, game_id).unwrap().status,
            GameStatus::Playing
        );
        assert_eq!(bridge.test_state(), (true, true, true));

        // The game exits at 1006: the session closes and the bridge stops at
        // once. The UI is not involved.
        let (closed_game, started, result) =
            finish_session_update(&conn, &mut active_session, &bridge, session_id, 1006)
                .expect("active session matches");
        assert_eq!(closed_game, game_id);
        assert!(started);
        assert_eq!(result.unwrap(), 6);
        assert!(active_session.is_none());
        assert_eq!(bridge.test_state(), (false, false, false));

        let entry = repo::get_game(&conn, game_id).unwrap().unwrap();
        assert_eq!(entry.game.playtime_secs, 6);
        let (db_ended, db_duration): (Option<i64>, i64) = conn
            .query_row(
                "SELECT ended_at, duration_secs FROM play_sessions WHERE id = ?1",
                [session_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(db_ended, Some(1006));
        assert_eq!(db_duration, 6);
        // Exiting the game never changes the status.
        assert_eq!(
            repo::get_prefs(&conn, game_id).unwrap().status,
            GameStatus::Playing
        );
    }

    /// A Finished or Dropped game keeps its status when it starts.
    #[test]
    fn launch_keeps_user_chosen_final_status() {
        let bridge = ControllerBridge::detached(false, crate::bridge::Bindings::builtin());
        let conn = open_in_memory().unwrap();
        for (key, status) in [
            ("fin", GameStatus::Finished),
            ("drop", GameStatus::Dropped),
            ("hold", GameStatus::OnHold),
        ] {
            let game = Game::new(Source::Loose, key, key);
            let game_id = repo::upsert_game(&conn, &game).unwrap();
            repo::set_status(&conn, game_id, status).unwrap();
            let session_id = repo::start_session(&conn, game_id, 1000).unwrap();
            let mut active_session = Some(active(session_id, game_id, 1000, false));
            assert_eq!(
                mark_session_running(&mut active_session, &bridge, session_id, &conn),
                Some(game_id)
            );
            assert_eq!(repo::get_prefs(&conn, game_id).unwrap().status, status);
        }
    }

    /// A launch that never shows a process ends with zero play time.
    #[test]
    fn game_that_never_starts_adds_no_playtime() {
        let bridge = ControllerBridge::detached(false, crate::bridge::Bindings::builtin());
        bridge.begin_session(true, crate::bridge::Bindings::builtin());
        let conn = open_in_memory().unwrap();
        let game = Game::new(Source::Loose, "no-show", "No Show");
        let game_id = repo::upsert_game(&conn, &game).unwrap();
        let session_id = repo::start_session(&conn, game_id, 1000).unwrap();
        let mut active_session = Some(active(session_id, game_id, 1000, false));

        // Start timeout 180 s later: the game never showed.
        let (_, started, result) =
            finish_session_update(&conn, &mut active_session, &bridge, session_id, 1180)
                .expect("active session matches");
        assert!(!started);
        assert_eq!(result.unwrap(), 0);
        assert_eq!(bridge.test_state(), (false, false, false));
        assert_eq!(
            repo::get_game(&conn, game_id).unwrap().unwrap().game.playtime_secs,
            0
        );
    }

    /// A late exit report from an older session must not touch the next one.
    #[test]
    fn stale_exit_does_not_close_the_next_session() {
        let bridge = ControllerBridge::detached(false, crate::bridge::Bindings::builtin());
        bridge.begin_session(true, crate::bridge::Bindings::builtin());
        let conn = open_in_memory().unwrap();
        let game = Game::new(Source::Loose, "next", "Next Game");
        let game_id = repo::upsert_game(&conn, &game).unwrap();
        let old_id = repo::start_session(&conn, game_id, 1000).unwrap();
        let new_id = repo::start_session(&conn, game_id, 1010).unwrap();
        let mut active_session = Some(active(new_id, game_id, 1010, true));
        assert_eq!(
            mark_session_running(&mut active_session, &bridge, new_id, &conn),
            Some(game_id)
        );

        assert!(finish_session_update(&conn, &mut active_session, &bridge, old_id, 1005).is_none());
        assert_eq!(active_session.as_ref().map(|s| s.session_id), Some(new_id));
        assert_eq!(bridge.test_state(), (true, true, true));
        let entry = repo::get_game(&conn, game_id).unwrap().unwrap();
        assert_eq!(entry.game.playtime_secs, 0);
    }

    /// App exit closes the open session at the exit time, so no time is added
    /// while EZF is closed.
    #[test]
    fn exit_closes_the_open_session_at_the_exit_time() {
        let conn = open_in_memory().unwrap();
        let game = Game::new(Source::Loose, "running", "Running");
        let game_id = repo::upsert_game(&conn, &game).unwrap();
        let session_id = repo::start_session(&conn, game_id, 1000).unwrap();
        let mut active_session = Some(active(session_id, game_id, 1000, true));
        assert_eq!(
            close_active_session(&conn, &mut active_session, 1300).unwrap(),
            300
        );
        assert_eq!(
            repo::get_game(&conn, game_id).unwrap().unwrap().game.playtime_secs,
            300
        );
        // No session is left open, so the next start adds nothing.
        assert_eq!(repo::close_open_sessions(&conn, 9999).unwrap(), 0);
        assert_eq!(
            repo::get_game(&conn, game_id).unwrap().unwrap().game.playtime_secs,
            300
        );
    }

    /// The bridge follows the saved global switch and default profile.
    #[test]
    fn bridge_for_game_uses_per_game_mode_and_profile() {
        let conn = open_in_memory().unwrap();
        let game = Game::new(Source::Loose, "mode", "Mode Game");
        let game_id = repo::upsert_game(&conn, &game).unwrap();
        let mut prefs = repo::get_prefs(&conn, game_id).unwrap();

        // Default mode with the global switch off: off.
        assert!(!bridge_for_game(&conn, &prefs).0);
        settings::set(&conn, bridge::SETTING_CONTROLLER_BRIDGE, "kbm").unwrap();
        assert!(bridge_for_game(&conn, &prefs).0);
        // Per-game Off wins over the global switch and always-on default.
        settings::set(&conn, bridge::SETTING_BRIDGE_DEFAULT_MODE, "always").unwrap();
        prefs.bridge_mode = BridgeMode::Off;
        assert!(!bridge_for_game(&conn, &prefs).0);
        // Per-game On wins with the global switch off.
        settings::set(&conn, bridge::SETTING_CONTROLLER_BRIDGE, "off").unwrap();
        prefs.bridge_mode = BridgeMode::On;
        assert!(bridge_for_game(&conn, &prefs).0);
    }
}
