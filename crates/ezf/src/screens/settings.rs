//! Settings screen: scan roots and rescan, IGDB credentials and connection
//! test, metadata refresh, dismissed loose installs with undo, per-view layout
//! and browsing mode, active theme, and window mode.
//!
//! Everything works with keyboard or gamepad only, except typing the IGDB
//! credentials (keyboard). Theme values only; no hard-coded colors.

use crate::screens::library::{
    shelf_label, view_index, view_label, LibraryEffect, SHELF_IDS, VIEW_COUNT,
};
use crate::screens::osk::{self, TextTarget};
use crate::theme::Theme;
use crate::widgets;
use eframe::egui::{self, Id, RichText};
use egui_pad::EguiPad;
use ezf_core::model::{BridgeProfile, BrowsingMode, DismissedPath, Layout, LibraryView, Tag};
use std::path::{Path, PathBuf};

/// Setting key for the window mode ("fullscreen" or "windowed").
pub const SETTING_WINDOW_MODE: &str = "window_mode";

/// One theme the user can pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeChoice {
    /// Value saved in the `active_theme` setting ("default" or a file stem).
    pub id: String,
    /// Display name.
    pub label: String,
}

/// Display name for the active theme: the theme list label when the saved
/// id is in the list, else the raw saved id.
pub fn active_theme_label(themes: &[ThemeChoice], theme_name: &str) -> String {
    themes
        .iter()
        .find(|choice| choice.id == theme_name)
        .map(|choice| choice.label.clone())
        .unwrap_or_else(|| theme_name.to_string())
}

/// Data the worker sends for the settings screen.
#[derive(Debug, Clone)]
pub struct SettingsInfoData {
    pub scan_roots: Vec<String>,
    pub dismissed: Vec<DismissedPath>,
    pub needs_metadata: i64,
    pub themes: Vec<ThemeChoice>,
    pub igdb_client_id: String,
    pub igdb_client_secret: String,
    pub layouts: [Layout; VIEW_COUNT],
    pub browsing: [BrowsingMode; VIEW_COUNT],
    pub bridge_profiles: Vec<BridgeProfile>,
    pub default_bridge_profile: Option<i64>,
    pub bridge_always_on: bool,
    pub attract_on: bool,
    pub attract_idle_secs: u32,
    pub kiosk_on: bool,
    pub shelves: Vec<String>,
    pub tags: Vec<Tag>,
    pub group_series: bool,
    pub backups: Vec<String>,
    pub startup_enabled: bool,
    pub log_text: String,
    pub virtual_pad_status: String,
}

impl Default for SettingsInfoData {
    fn default() -> Self {
        Self {
            scan_roots: Vec::new(),
            dismissed: Vec::new(),
            needs_metadata: 0,
            themes: Vec::new(),
            igdb_client_id: String::new(),
            igdb_client_secret: String::new(),
            layouts: [Layout::Tiles; VIEW_COUNT],
            browsing: [BrowsingMode::Scroll; VIEW_COUNT],
            bridge_profiles: Vec::new(),
            default_bridge_profile: None,
            bridge_always_on: false,
            attract_on: false,
            attract_idle_secs: 120,
            kiosk_on: false,
            shelves: ezf_core::settings::default_shelves(),
            tags: Vec::new(),
            group_series: false,
            backups: Vec::new(),
            startup_enabled: false,
            log_text: String::new(),
            virtual_pad_status: String::new(),
        }
    }
}

/// Read-only values owned by the app shell, shown on the settings screen.
#[derive(Debug, Clone, Copy)]
pub struct SettingsView<'a> {
    pub theme_name: &'a str,
    pub fullscreen: bool,
    pub bridge_on: bool,
    pub scan_status: &'a str,
    pub meta_status: &'a str,
    pub last_message: &'a str,
}

/// Folder browser state for "Add folder...".
#[derive(Debug, Clone)]
pub struct FolderPickerState {
    pub dir: PathBuf,
    pub entries: Vec<(PathBuf, String)>,
    pub pending_focus: Option<String>,
    pub focused: Option<String>,
}

impl FolderPickerState {
    pub fn open() -> Self {
        let dir = start_dir();
        let entries = folder_entries(&dir);
        let pending_focus = entries.first().map(|(p, _)| path_key(p));
        Self {
            dir,
            entries,
            pending_focus,
            focused: None,
        }
    }

    pub fn set_dir(&mut self, dir: PathBuf) {
        self.entries = folder_entries(&dir);
        self.dir = dir;
        self.focused = None;
        self.pending_focus = self.entries.first().map(|(p, _)| path_key(p));
    }
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

/// Where the folder browser opens: the user's home folder when it exists.
pub fn start_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let home = PathBuf::from(&profile);
        if home.is_dir() {
            return home;
        }
    }
    ezf_core::scan::loose::fixed_drives()
        .into_iter()
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\"))
}

/// Rows for the folder browser: ".." (or other drives at a drive root), then
/// folders A..Z. Files are not shown.
pub fn folder_entries(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out: Vec<(PathBuf, String)> = Vec::new();
    if let Some(parent) = dir.parent() {
        out.push((parent.to_path_buf(), "..".into()));
    } else {
        let current = path_key(dir).trim_end_matches('\\').to_ascii_lowercase();
        for drive in ezf_core::scan::loose::fixed_drives() {
            if drive.trim_end_matches('\\').to_ascii_lowercase() != current {
                out.push((PathBuf::from(&drive), drive));
            }
        }
    }
    let mut dirs: Vec<(PathBuf, String)> = Vec::new();
    if let Ok(read) = std::fs::read_dir(dir) {
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir && !name.starts_with('.') {
                dirs.push((entry.path(), name));
            }
        }
    }
    dirs.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    out.extend(dirs);
    out
}

/// Clean a scan root path: forward slashes become backslashes, trailing
/// backslashes go (a drive root keeps its backslash).
pub fn clean_root(root: &str) -> String {
    let r = root.trim().replace('/', "\\");
    let trimmed = r.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        format!("{trimmed}\\")
    } else if trimmed.is_empty() {
        r
    } else {
        trimmed.to_string()
    }
}

fn root_key(root: &str) -> String {
    clean_root(root).to_ascii_lowercase()
}

fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

fn layout_text(layout: Layout) -> &'static str {
    match layout {
        Layout::Tiles => "Tiles",
        Layout::List => "List",
    }
}

fn browsing_text(mode: BrowsingMode) -> &'static str {
    match mode {
        BrowsingMode::Scroll => "Scroll",
        BrowsingMode::Carousel => "Carousel",
    }
}

/// State of the settings screen.
#[derive(Debug, Clone)]
pub struct SettingsState {
    /// True after the first info arrived from the worker.
    pub loaded: bool,
    /// Widget key to focus at the next draw.
    pub pending_focus: Option<String>,
    pub scan_roots: Vec<String>,
    pub focused_root: Option<String>,
    pub dismissed: Vec<DismissedPath>,
    pub focused_dismissed: Option<String>,
    /// Row index to focus after an undo reloads the dismissed list.
    pub focus_dismissed_after_reload: Option<usize>,
    pub needs_metadata: i64,
    pub igdb_client_id: String,
    pub igdb_client_secret: String,
    /// True after the user edited the credential fields (not saved yet).
    pub igdb_dirty: bool,
    pub igdb_status: String,
    pub igdb_testing: bool,
    pub themes: Vec<ThemeChoice>,
    pub layouts: [Layout; VIEW_COUNT],
    pub browsing: [BrowsingMode; VIEW_COUNT],
    pub folder_picker: Option<FolderPickerState>,
    pub bridge_profiles: Vec<BridgeProfile>,
    pub focused_bridge_profile: Option<i64>,
    pub default_bridge_profile: Option<i64>,
    pub bridge_always_on: bool,
    pub bridge_status: String,
    pub attract_on: bool,
    pub attract_idle_secs: u32,
    pub kiosk_on: bool,
    pub shelves: Vec<String>,
    pub tags: Vec<Tag>,
    pub delete_confirm_tag: Option<i64>,
    pub backups: Vec<String>,
    pub focused_backup: Option<String>,
    pub restore_confirm: Option<String>,
    pub backup_status: String,
    pub export_import_path: String,
    pub log_text: String,
    pub diagnostic_status: String,
    pub startup_enabled: bool,
    pub startup_status: String,
    pub virtual_pad_status: String,
    pub manual_exe: String,
    pub manual_title: String,
    pub manual_status: String,
    pub manual_browse: Option<ExePickerState>,
}

/// Folder/exe browser for Add game by hand.
#[derive(Debug, Clone)]
pub struct ExePickerState {
    pub dir: PathBuf,
    /// (path, name, is_dir)
    pub rows: Vec<(PathBuf, String, bool)>,
    pub pending_focus: Option<String>,
    pub focused: Option<String>,
}

impl ExePickerState {
    pub fn open(exe_hint: &str) -> Self {
        let dir = Path::new(exe_hint.trim())
            .parent()
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .unwrap_or_else(start_dir);
        let mut picker = Self {
            dir,
            rows: Vec::new(),
            pending_focus: None,
            focused: None,
        };
        picker.set_dir(picker.dir.clone());
        picker
    }

    pub fn set_dir(&mut self, dir: PathBuf) {
        let mut rows: Vec<(PathBuf, String, bool)> = Vec::new();
        for (path, name) in folder_entries(&dir) {
            rows.push((path, name, true));
        }
        let mut exes: Vec<(PathBuf, String)> = Vec::new();
        if let Ok(read) = std::fs::read_dir(&dir) {
            for entry in read.flatten() {
                let path = entry.path();
                let is_file = entry.file_type().map(|t| t.is_file()).unwrap_or(false);
                if !is_file {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                if name.to_ascii_lowercase().ends_with(".exe") {
                    exes.push((path, name));
                }
            }
        }
        exes.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        for (path, name) in exes {
            rows.push((path, name, false));
        }
        self.rows = rows;
        self.dir = dir;
        self.focused = None;
        self.pending_focus = self.rows.first().map(|(p, _, _)| p.to_string_lossy().to_string());
    }
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            loaded: false,
            pending_focus: None,
            scan_roots: Vec::new(),
            focused_root: None,
            dismissed: Vec::new(),
            focused_dismissed: None,
            focus_dismissed_after_reload: None,
            needs_metadata: 0,
            igdb_client_id: String::new(),
            igdb_client_secret: String::new(),
            igdb_dirty: false,
            igdb_status: String::new(),
            igdb_testing: false,
            themes: Vec::new(),
            layouts: [Layout::Tiles; VIEW_COUNT],
            browsing: [BrowsingMode::Scroll; VIEW_COUNT],
            folder_picker: None,
            bridge_profiles: Vec::new(),
            focused_bridge_profile: None,
            default_bridge_profile: None,
            bridge_always_on: false,
            bridge_status: String::new(),
            attract_on: false,
            attract_idle_secs: 120,
            kiosk_on: false,
            shelves: ezf_core::settings::default_shelves(),
            tags: Vec::new(),
            delete_confirm_tag: None,
            backups: Vec::new(),
            focused_backup: None,
            restore_confirm: None,
            backup_status: String::new(),
            export_import_path: String::new(),
            log_text: String::new(),
            diagnostic_status: String::new(),
            startup_enabled: false,
            startup_status: String::new(),
            virtual_pad_status: String::new(),
            manual_exe: String::new(),
            manual_title: String::new(),
            manual_status: String::new(),
            manual_browse: None,
        }
    }
}

impl SettingsState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Prepare for a visit from the library: focus "Rescan library" and drop
    /// status lines from the last visit.
    pub fn open(&mut self) {
        self.folder_picker = None;
        self.manual_browse = None;
        self.restore_confirm = None;
        self.delete_confirm_tag = None;
        self.pending_focus = Some("rescan".into());
        self.bridge_status.clear();
    }

    /// Take the data sent by the worker. Keeps typed credentials unless the
    /// saved values were just loaded for the first time.
    pub fn apply_info(&mut self, info: SettingsInfoData) {
        self.loaded = true;
        self.scan_roots = info.scan_roots;
        if let Some(root) = &self.focused_root {
            if !self.scan_roots.iter().any(|r| root_key(r) == root_key(root)) {
                self.focused_root = None;
            }
        }
        self.dismissed = info.dismissed;
        if let Some(index) = self.focus_dismissed_after_reload.take() {
            self.focused_dismissed = None;
            if !self.dismissed.is_empty() {
                let index = index.min(self.dismissed.len() - 1);
                self.pending_focus = Some(format!("dismissed:{}", self.dismissed[index].path));
            }
        }
        if let Some(path) = &self.focused_dismissed {
            if !self.dismissed.iter().any(|d| &d.path == path) {
                self.focused_dismissed = None;
            }
        }
        self.needs_metadata = info.needs_metadata;
        self.themes = info.themes;
        self.layouts = info.layouts;
        self.browsing = info.browsing;
        self.bridge_profiles = info.bridge_profiles;
        self.default_bridge_profile = info.default_bridge_profile;
        self.bridge_always_on = info.bridge_always_on;
        self.attract_on = info.attract_on;
        self.attract_idle_secs = info.attract_idle_secs.clamp(5, 3600);
        self.kiosk_on = info.kiosk_on;
        self.shelves = info.shelves;
        self.tags = info.tags;
        if let Some(id) = self.delete_confirm_tag {
            if !self.tags.iter().any(|t| t.id == id) {
                self.delete_confirm_tag = None;
            }
        }
        self.backups = info.backups;
        if let Some(backup) = &self.focused_backup {
            if !self.backups.iter().any(|b| b == backup) {
                self.focused_backup = None;
            }
        }
        self.startup_enabled = info.startup_enabled;
        self.log_text = info.log_text;
        self.virtual_pad_status = info.virtual_pad_status;
        if let Some(id) = self.focused_bridge_profile {
            if !self.bridge_profiles.iter().any(|p| p.id == id) {
                self.focused_bridge_profile = None;
            }
        }
        if !self.igdb_dirty {
            self.igdb_client_id = info.igdb_client_id;
            self.igdb_client_secret = info.igdb_client_secret;
        }
    }

    /// Add a scan root when it is not in the list yet. Returns the cleaned
    /// root when it was added.
    pub fn add_root(&mut self, root: &str) -> Option<String> {
        let clean = clean_root(root);
        if clean.is_empty() {
            return None;
        }
        if self
            .scan_roots
            .iter()
            .any(|r| root_key(r) == root_key(&clean))
        {
            return None;
        }
        self.scan_roots.push(clean.clone());
        Some(clean)
    }

    /// Remove a scan root. Returns true when one was removed.
    pub fn remove_root(&mut self, root: &str) -> bool {
        let before = self.scan_roots.len();
        let key = root_key(root);
        self.scan_roots.retain(|r| root_key(r) != key);
        self.scan_roots.len() != before
    }
}

fn take_pending(_ui: &egui::Ui, response: &egui::Response, key: &str, pending: &mut Option<String>) {
    if pending.as_deref() == Some(key) {
        response.request_focus();
        response.scroll_to_me(Some(egui::Align::Center));
        *pending = None;
    }
}

fn muted(text: impl Into<String>, theme: &Theme) -> RichText {
    RichText::new(text.into())
        .color(theme.colors.muted_text)
        .size(theme.fonts.small_size)
}

fn section_title(ui: &mut egui::Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .size(theme.fonts.title_size)
            .strong()
            .color(theme.colors.text),
    );
}

/// Draw the settings screen.
pub fn draw(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    view: &SettingsView,
    effects: &mut Vec<LibraryEffect>,
) {
    if state.folder_picker.is_some() {
        draw_folder_picker(ui, theme, state, effects);
        return;
    }
    if state.manual_browse.is_some() {
        draw_exe_picker(ui, theme, state, effects);
        return;
    }

    ui.add_space(6.0);
    ui.heading("Settings");
    if !state.loaded {
        ui.label(muted("Loading settings...", theme));
        return;
    }

    let mut status: Vec<&str> = Vec::new();
    if !view.scan_status.is_empty() {
        status.push(view.scan_status);
    }
    if !view.meta_status.is_empty() {
        status.push(view.meta_status);
    }
    if !view.last_message.is_empty() && view.last_message != "none yet" {
        status.push(view.last_message);
    }
    if !status.is_empty() {
        ui.label(muted(status.join("  ·  "), theme));
    }
    ui.add_space(6.0);

    egui::ScrollArea::vertical()
        .id_salt("settings_scroll")
        .show(ui, |ui| {
            EguiPad::group(ui, "settings_all", |ui| {
                draw_scan_section(ui, theme, state, view, effects);
                ui.add_space(16.0);
                draw_manual_add_section(ui, theme, state, effects);
                ui.add_space(16.0);
                draw_igdb_section(ui, theme, state, effects);
                ui.add_space(16.0);
                draw_metadata_section(ui, theme, state, view, effects);
                ui.add_space(16.0);
                draw_backups_section(ui, theme, state, effects);
                ui.add_space(16.0);
                draw_data_section(ui, theme, state, effects);
                ui.add_space(16.0);
                draw_dismissed_section(ui, theme, state, effects);
                ui.add_space(16.0);
                draw_layout_section(ui, theme, state, effects);
                ui.add_space(16.0);
                draw_shelves_section(ui, theme, state, effects);
                ui.add_space(16.0);
                draw_tags_section(ui, theme, state, effects);
                ui.add_space(16.0);
                draw_controller_bridge_section(ui, theme, state, view, effects);
                ui.add_space(16.0);
                draw_display_section(ui, theme, state, effects);
                ui.add_space(16.0);
                #[cfg(windows)]
                {
                    draw_start_with_windows_section(ui, theme, state, effects);
                    ui.add_space(16.0);
                }
                draw_appearance_section(ui, theme, state, view, effects);
                ui.add_space(16.0);
                draw_diagnostics_section(ui, theme, state);
                ui.add_space(18.0);
                let back = widgets::button(ui, theme, "Back to library");
                take_pending(ui, &back, "back", &mut state.pending_focus);
                if widgets::is_accepted(ui, &back) {
                    effects.push(LibraryEffect::CloseOverlay);
                }
                ui.add_space(24.0);
            });
        });
}

fn draw_scan_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    view: &SettingsView,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Library scan");
    ui.label(muted(
        "EZF looks for Steam, Epic, GOG, and loose games. Loose installs wait in the review list unless they are clear games.",
        theme,
    ));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let rescan = widgets::button(ui, theme, "Rescan library");
        take_pending(ui, &rescan, "rescan", &mut state.pending_focus);
        if widgets::is_accepted(ui, &rescan) {
            effects.push(LibraryEffect::Rescan);
        }
        ui.label(muted(
            if view.scan_status.is_empty() {
                "No scan yet."
            } else {
                view.scan_status
            },
            theme,
        ));
    });
    ui.add_space(6.0);
    ui.label(muted(
        "Scan roots: every root is searched for GOG and loose games. All fixed drives are used by default. Remove a drive to skip it.",
        theme,
    ));
    let roots = state.scan_roots.clone();
    if roots.is_empty() {
        ui.label(muted(
            "No scan roots. Nothing will be scanned until you add a folder or drive.",
            theme,
        ));
    }
    let mut focus_root = state.focused_root.clone();
    for root in &roots {
        let key = format!("root:{root}");
        let id = Id::unique(("ezf_settings_root", root.as_str()));
        let response = widgets::list_row(ui, theme, id, root, "scan root", None);
        take_pending(ui, &response, &key, &mut state.pending_focus);
        if widgets::has_focus(ui, &response) {
            focus_root = Some(root.clone());
        }
        ui.add_space(4.0);
    }
    state.focused_root = focus_root;

    let mut changed = false;
    ui.horizontal(|ui| {
        let remove = widgets::button(ui, theme, "Remove selected root");
        take_pending(ui, &remove, "remove_root", &mut state.pending_focus);
        if widgets::is_accepted(ui, &remove) {
            if let Some(root) = state.focused_root.clone() {
                if state.remove_root(&root) {
                    state.focused_root = None;
                    changed = true;
                }
            }
        }
        ui.add_space(8.0);
        let add = widgets::button(ui, theme, "Add folder...");
        take_pending(ui, &add, "add_folder", &mut state.pending_focus);
        if widgets::is_accepted(ui, &add) {
            state.folder_picker = Some(FolderPickerState::open());
        }
    });

    let missing_drives: Vec<String> = ezf_core::scan::loose::fixed_drives()
        .into_iter()
        .filter(|drive| {
            !state
                .scan_roots
                .iter()
                .any(|root| root_key(root) == root_key(drive))
        })
        .collect();
    if !missing_drives.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(muted("Add a drive:", theme));
            for drive in missing_drives {
                let label = format!("Add {drive}");
                let button = widgets::button(ui, theme, &label);
                let key = format!("drive:{drive}");
                take_pending(ui, &button, &key, &mut state.pending_focus);
                if widgets::is_accepted(ui, &button) {
                    if state.add_root(&drive).is_some() {
                        changed = true;
                    }
                }
                ui.add_space(8.0);
            }
        });
    }
    if changed {
        effects.push(LibraryEffect::SetScanRoots(state.scan_roots.clone()));
    }
}

fn draw_manual_add_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Add game by hand");
    ui.label(muted(
        "Pick an exe and type a title for a game the scans do not find. Rescans keep manual games and their settings.",
        theme,
    ));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Exe path");
        let response = ui.add(
            egui::TextEdit::singleline(&mut state.manual_exe)
                .hint_text("C:\\Games\\MyGame\\game.exe")
                .desired_width(360.0),
        );
        take_pending(ui, &response, "manual_exe", &mut state.pending_focus);
        let browse = widgets::button(ui, theme, "Browse for exe...");
        take_pending(ui, &browse, "manual_browse", &mut state.pending_focus);
        if widgets::is_accepted(ui, &browse) {
            state.manual_browse = Some(ExePickerState::open(&state.manual_exe));
        }
    });
    ui.horizontal(|ui| {
        ui.label("Title");
        let response = ui.add(
            egui::TextEdit::singleline(&mut state.manual_title)
                .id(osk::field_id(TextTarget::ManualTitle))
                .hint_text("Game title")
                .desired_width(320.0),
        );
        osk::keyboard_hint(ui, theme);
        take_pending(ui, &response, "manual_title", &mut state.pending_focus);
    });
    ui.horizontal(|ui| {
        let add = widgets::button(ui, theme, "Add game by hand");
        take_pending(ui, &add, "manual_add", &mut state.pending_focus);
        if widgets::is_accepted(ui, &add) {
            let exe = state.manual_exe.trim().to_string();
            let title = state.manual_title.trim().to_string();
            if exe.is_empty() || title.is_empty() {
                state.manual_status = "Choose an exe and type a title first.".into();
            } else {
                state.manual_status = "Adding game...".into();
                effects.push(LibraryEffect::AddManualGame {
                    exe_path: exe,
                    title,
                });
            }
        }
    });
    if !state.manual_status.is_empty() {
        ui.label(muted(state.manual_status.clone(), theme));
    }
}

fn draw_backups_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Backups");
    ui.label(muted(
        "EZF copies ezf.db before a database update and keeps the last 5 backups in the backups folder. Restore asks you to restart EZF.",
        theme,
    ));
    ui.add_space(4.0);
    let backup_now = widgets::button(ui, theme, "Back up now");
    take_pending(ui, &backup_now, "backup_now", &mut state.pending_focus);
    if widgets::is_accepted(ui, &backup_now) {
        state.backup_status = "Saving backup...".into();
        effects.push(LibraryEffect::BackupNow);
    }
    ui.add_space(4.0);
    let backups = state.backups.clone();
    if backups.is_empty() {
        ui.label(muted("No backups yet.", theme));
    } else {
        let mut focus_backup = state.focused_backup.clone();
        for backup in &backups {
            let key = format!("backup:{backup}");
            let name = file_name(backup);
            let id = Id::unique(("ezf_settings_backup", backup.as_str()));
            let response = widgets::list_row(ui, theme, id, &name, "backup", None);
            take_pending(ui, &response, &key, &mut state.pending_focus);
            if widgets::has_focus(ui, &response) {
                focus_backup = Some(backup.clone());
            }
            ui.add_space(4.0);
        }
        state.focused_backup = focus_backup;
        let restore_label = match &state.focused_backup {
            Some(path) => format!("Restore {}...", file_name(path)),
            None => "Restore selected backup".to_string(),
        };
        let restore = widgets::button(ui, theme, &restore_label);
        take_pending(ui, &restore, "restore_backup", &mut state.pending_focus);
        if widgets::is_accepted(ui, &restore) {
            if let Some(path) = state.focused_backup.clone() {
                state.restore_confirm = Some(path);
            } else {
                state.backup_status = "Select a backup row first.".into();
            }
        }
    }
    if let Some(path) = state.restore_confirm.clone() {
        ui.label(
            RichText::new(format!(
                "Restore {}? The current database files are replaced and EZF will ask for a restart.",
                file_name(&path)
            ))
            .color(theme.colors.focus_ring)
            .size(theme.fonts.small_size),
        );
        ui.horizontal(|ui| {
            let confirm = widgets::button(ui, theme, "Confirm restore");
            take_pending(ui, &confirm, "restore_confirm", &mut state.pending_focus);
            if widgets::is_accepted(ui, &confirm) {
                state.restore_confirm = None;
                state.backup_status = "Restoring backup...".into();
                effects.push(LibraryEffect::RestoreBackup(path.clone()));
            }
            let cancel = widgets::button(ui, theme, "Cancel restore");
            take_pending(ui, &cancel, "restore_cancel", &mut state.pending_focus);
            if widgets::is_accepted(ui, &cancel) {
                state.restore_confirm = None;
                state.backup_status = "Restore cancelled.".into();
            }
        });
    }
    if !state.backup_status.is_empty() {
        ui.label(muted(state.backup_status.clone(), theme));
    }
}

fn draw_data_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Export and import user data");
    ui.label(muted(
        "JSON file with ratings, favorites, custom art paths, collections, launch options, bridge profiles, and play time. Import merges by source and source id and never deletes games.",
        theme,
    ));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("File");
        let response = ui.add(
            egui::TextEdit::singleline(&mut state.export_import_path)
                .id(osk::field_id(TextTarget::DataPath))
                .hint_text("Leave empty to use the default export file in the EZF folder")
                .desired_width(420.0),
        );
        osk::keyboard_hint(ui, theme);
        take_pending(ui, &response, "data_path", &mut state.pending_focus);
    });
    ui.horizontal(|ui| {
        let export = widgets::button(ui, theme, "Export to file");
        take_pending(ui, &export, "export_data", &mut state.pending_focus);
        if widgets::is_accepted(ui, &export) {
            effects.push(LibraryEffect::ExportUserData(
                state.export_import_path.trim().to_string(),
            ));
        }
        let import = widgets::button(ui, theme, "Import from file");
        take_pending(ui, &import, "import_data", &mut state.pending_focus);
        if widgets::is_accepted(ui, &import) {
            let path = state.export_import_path.trim().to_string();
            if path.is_empty() {
                state.backup_status = "Type the export file path to import first.".into();
            } else {
                effects.push(LibraryEffect::ImportUserData(path));
            }
        }
    });
}

fn draw_diagnostics_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
) {
    section_title(ui, theme, "Diagnostics");
    ui.label(muted(
        "Last log lines for scan, launch, scrape, and bridge messages. Secrets are masked; game details are not logged.",
        theme,
    ));
    ui.add_space(4.0);
    let copy = widgets::button(ui, theme, "Copy log");
    take_pending(ui, &copy, "copy_log", &mut state.pending_focus);
    if widgets::is_accepted(ui, &copy) {
        ui.ctx().copy_text(state.log_text.clone());
        state.diagnostic_status = "Log copied.".into();
    }
    if !state.diagnostic_status.is_empty() {
        ui.label(muted(state.diagnostic_status.clone(), theme));
    }
    egui::ScrollArea::vertical()
        .id_salt("settings_log")
        .max_height(180.0)
        .show(ui, |ui| {
            let text = if state.log_text.trim().is_empty() {
                "No log lines yet."
            } else {
                state.log_text.as_str()
            };
            ui.label(
                RichText::new(text)
                    .font(egui::FontId::monospace(theme.fonts.small_size))
                    .color(theme.colors.muted_text),
            );
        });
}

fn draw_igdb_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "IGDB credentials");
    ui.label(muted(
        "IGDB (Twitch) gives summaries, genres, publishers, release dates, art, and player data. Steam games still get store data without it.",
        theme,
    ));
    ui.label(muted(
        "Setup: 1) Sign in at dev.twitch.tv/console. 2) Register a new application (any category). 3) Copy the Client ID and create a Client Secret. 4) Paste both below and press Save.",
        theme,
    ));
    ui.label(muted(
        "Credentials are stored in plain text in the local EZF database.",
        theme,
    ));
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.label("Client ID");
        let response = ui.add(
            egui::TextEdit::singleline(&mut state.igdb_client_id)
                .id(osk::field_id(TextTarget::IgdbId))
                .hint_text("Twitch client ID")
                .desired_width(360.0),
        );
        osk::keyboard_hint(ui, theme);
        if response.changed() {
            state.igdb_dirty = true;
        }
        take_pending(ui, &response, "igdb_id", &mut state.pending_focus);
    });
    ui.horizontal(|ui| {
        ui.label("Client secret");
        let response = ui.add(
            egui::TextEdit::singleline(&mut state.igdb_client_secret)
                .id(osk::field_id(TextTarget::IgdbSecret))
                .hint_text("Twitch client secret")
                .password(true)
                .desired_width(360.0),
        );
        osk::keyboard_hint(ui, theme);
        if response.changed() {
            state.igdb_dirty = true;
        }
        take_pending(ui, &response, "igdb_secret", &mut state.pending_focus);
    });
    ui.add_space(4.0);
    let client_id = state.igdb_client_id.trim().to_string();
    let secret = state.igdb_client_secret.trim().to_string();
    ui.horizontal(|ui| {
        let save = widgets::button(ui, theme, "Save credentials");
        take_pending(ui, &save, "save_igdb", &mut state.pending_focus);
        if widgets::is_accepted(ui, &save) {
            state.igdb_dirty = false;
            state.igdb_status = "Credentials saved.".into();
            effects.push(LibraryEffect::SaveIgdb {
                client_id: client_id.clone(),
                secret: secret.clone(),
            });
        }
        ui.add_space(8.0);
        let test = widgets::button(ui, theme, "Test connection");
        take_pending(ui, &test, "test_igdb", &mut state.pending_focus);
        if widgets::is_accepted(ui, &test) && !state.igdb_testing {
            state.igdb_testing = true;
            state.igdb_status = "Testing connection...".into();
            effects.push(LibraryEffect::TestIgdb {
                client_id: client_id.clone(),
                secret: secret.clone(),
            });
        }
    });
    if !state.igdb_status.is_empty() {
        let failed = !state.igdb_testing
            && (state.igdb_status.contains("failed") || state.igdb_status.contains("Could not"));
        let color = if failed {
            theme.colors.focus_ring
        } else {
            theme.colors.muted_text
        };
        ui.label(
            RichText::new(&state.igdb_status)
                .color(color)
                .size(theme.fonts.small_size),
        );
    }
}

fn draw_metadata_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    view: &SettingsView,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Metadata");
    ui.label(format!("Games needing metadata: {}", state.needs_metadata));
    ui.label(muted(
        "Refresh all asks for metadata again for every game, then fetches it. To refresh one game, open its details screen.",
        theme,
    ));
    ui.add_space(4.0);
    let refresh = widgets::button(ui, theme, "Refresh all metadata");
    take_pending(ui, &refresh, "refresh_all", &mut state.pending_focus);
    if widgets::is_accepted(ui, &refresh) {
        effects.push(LibraryEffect::RefreshAll);
    }
    ui.label(muted(
        if view.meta_status.is_empty() {
            "Not fetched yet."
        } else {
            view.meta_status
        },
        theme,
    ));
}

fn draw_dismissed_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Dismissed loose installs");
    if state.dismissed.is_empty() {
        ui.label(muted(
            "No dismissed installs. Dismissed candidates in the review screen show up here.",
            theme,
        ));
        return;
    }
    ui.label(muted(
        "Dismissed exes are not offered in review again. Undo puts the selected one back on the review list after the next scan.",
        theme,
    ));
    ui.add_space(4.0);
    let dismissed = state.dismissed.clone();
    let mut focus_dismissed = state.focused_dismissed.clone();
    let undo_label = match &focus_dismissed {
        Some(path) => format!("Undo dismissal ({})", file_name(path)),
        None => "Undo dismissal".to_string(),
    };
    let undo = widgets::button(ui, theme, &undo_label);
    take_pending(ui, &undo, "undo_dismissed", &mut state.pending_focus);
    if widgets::is_accepted(ui, &undo) {
        if let Some(path) = focus_dismissed.clone() {
            let index = state
                .dismissed
                .iter()
                .position(|d| d.path == path)
                .unwrap_or(0);
            state.focus_dismissed_after_reload = Some(index);
            state.focused_dismissed = None;
            effects.push(LibraryEffect::Undismiss(path));
        }
    }
    ui.add_space(4.0);
    for entry in &dismissed {
        let key = format!("dismissed:{}", entry.path);
        let id = Id::unique(("ezf_settings_dismissed", entry.path.as_str()));
        let name = file_name(&entry.path);
        let response = widgets::list_row(ui, theme, id, &name, &entry.path, None);
        take_pending(ui, &response, &key, &mut state.pending_focus);
        if widgets::has_focus(ui, &response) {
            focus_dismissed = Some(entry.path.clone());
        }
        ui.add_space(4.0);
    }
    state.focused_dismissed = focus_dismissed;
}

fn draw_layout_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Layouts and browsing");
    ui.label(muted(
        "Layout and browsing mode are saved for each sidebar view.",
        theme,
    ));
    ui.add_space(4.0);
    for view in LibraryView::ALL {
        let index = view_index(view);
        ui.horizontal(|ui| {
            ui.label(view_label(view));
            ui.add_space(8.0);
            let layout_label = format!("Layout: {}", layout_text(state.layouts[index]));
            let layout_button = widgets::button(ui, theme, &layout_label);
            let key = format!("layout:{}", view.as_str());
            take_pending(ui, &layout_button, &key, &mut state.pending_focus);
            if widgets::is_accepted(ui, &layout_button) {
                state.layouts[index] = match state.layouts[index] {
                    Layout::Tiles => Layout::List,
                    Layout::List => Layout::Tiles,
                };
                effects.push(LibraryEffect::SaveSetting {
                    key: format!("layout.{}", view.as_str()),
                    value: state.layouts[index].as_str().to_string(),
                });
            }
            ui.add_space(8.0);
            let browsing_label = format!("Browsing: {}", browsing_text(state.browsing[index]));
            let browsing_button = widgets::button(ui, theme, &browsing_label);
            let key = format!("browsing:{}", view.as_str());
            take_pending(ui, &browsing_button, &key, &mut state.pending_focus);
            if widgets::is_accepted(ui, &browsing_button) {
                state.browsing[index] = match state.browsing[index] {
                    BrowsingMode::Scroll => BrowsingMode::Carousel,
                    BrowsingMode::Carousel => BrowsingMode::Scroll,
                };
                effects.push(LibraryEffect::SaveSetting {
                    key: format!("browsing.{}", view.as_str()),
                    value: state.browsing[index].as_str().to_string(),
                });
            }
        });
        ui.add_space(4.0);
    }
}

fn draw_shelves_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Smart shelves");
    ui.label(muted(
        "Smart shelves show as rows above the grid on the All view. Use Up and Down to change their order, or Hide to remove one.",
        theme,
    ));
    ui.add_space(4.0);
    let mut changed = false;
    let mut index = 0;
    while index < state.shelves.len() {
        let shelf_id = state.shelves[index].clone();
        let label = shelf_label(&shelf_id).to_string();
        let mut move_up = false;
        let mut move_down = false;
        let mut hide = false;
        ui.horizontal(|ui| {
            ui.label(label);
            ui.add_space(8.0);
            let up = widgets::button(ui, theme, "Up");
            let up_key = format!("shelf_up:{shelf_id}");
            take_pending(ui, &up, &up_key, &mut state.pending_focus);
            if widgets::is_accepted(ui, &up) && index > 0 {
                move_up = true;
            }
            let down = widgets::button(ui, theme, "Down");
            let down_key = format!("shelf_down:{shelf_id}");
            take_pending(ui, &down, &down_key, &mut state.pending_focus);
            if widgets::is_accepted(ui, &down) && index + 1 < state.shelves.len() {
                move_down = true;
            }
            let hide_button = widgets::button(ui, theme, "Hide");
            let hide_key = format!("shelf_hide:{shelf_id}");
            take_pending(ui, &hide_button, &hide_key, &mut state.pending_focus);
            if widgets::is_accepted(ui, &hide_button) {
                hide = true;
            }
        });
        ui.add_space(4.0);
        if move_up {
            state.shelves.swap(index, index - 1);
            changed = true;
        } else if move_down {
            state.shelves.swap(index, index + 1);
            changed = true;
        } else if hide {
            state.shelves.remove(index);
            changed = true;
            continue;
        }
        index += 1;
    }
    let hidden: Vec<&'static str> = SHELF_IDS
        .iter()
        .copied()
        .filter(|id| !state.shelves.iter().any(|s| s == id))
        .collect();
    if !hidden.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(muted("Show a shelf:", theme));
            for id in hidden {
                let button = widgets::button(ui, theme, &format!("Show {}", shelf_label(id)));
                let key = format!("shelf_show:{id}");
                take_pending(ui, &button, &key, &mut state.pending_focus);
                if widgets::is_accepted(ui, &button) {
                    state.shelves.push(id.to_string());
                    changed = true;
                }
                ui.add_space(8.0);
            }
        });
    }
    if changed {
        effects.push(LibraryEffect::SaveShelves(state.shelves.clone()));
    }
}

fn draw_tags_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Tags");
    ui.label(muted(
        "Delete removes a tag from every game. It cannot be undone.",
        theme,
    ));
    ui.add_space(4.0);
    if state.tags.is_empty() {
        ui.label(muted(
            "No tags yet. Add tags on a game's details screen.",
            theme,
        ));
        return;
    }
    let tags = state.tags.clone();
    for tag in tags {
        ui.horizontal(|ui| {
            ui.label(format!("{} ({})", tag.name, tag.game_count));
            ui.add_space(8.0);
            if state.delete_confirm_tag == Some(tag.id) {
                let confirm = widgets::button(ui, theme, "Confirm delete");
                let key = format!("tag_confirm:{}", tag.id);
                take_pending(ui, &confirm, &key, &mut state.pending_focus);
                if widgets::is_accepted(ui, &confirm) {
                    state.delete_confirm_tag = None;
                    effects.push(LibraryEffect::DeleteTag(tag.id));
                }
                ui.add_space(4.0);
                let cancel = widgets::button(ui, theme, "Cancel");
                let key = format!("tag_cancel:{}", tag.id);
                take_pending(ui, &cancel, &key, &mut state.pending_focus);
                if widgets::is_accepted(ui, &cancel) {
                    state.delete_confirm_tag = None;
                    state.pending_focus = Some(format!("tag_delete:{}", tag.id));
                }
            } else {
                let delete = widgets::button(ui, theme, "Delete");
                let key = format!("tag_delete:{}", tag.id);
                take_pending(ui, &delete, &key, &mut state.pending_focus);
                if widgets::is_accepted(ui, &delete) {
                    state.delete_confirm_tag = Some(tag.id);
                    state.pending_focus = Some(format!("tag_confirm:{}", tag.id));
                }
            }
        });
        ui.add_space(4.0);
    }
}

fn draw_display_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Attract mode and kiosk");
    ui.label(muted(
        "Attract mode starts a slow slideshow of Favorites, then Recent, then games with art after the library is idle. Any input returns to the library. Kiosk mode hides the sidebar and Settings.",
        theme,
    ));
    ui.add_space(4.0);
    let attract_label = if state.attract_on {
        "Attract mode: On"
    } else {
        "Attract mode: Off"
    };
    let attract_button = widgets::button(ui, theme, attract_label);
    take_pending(ui, &attract_button, "attract_mode", &mut state.pending_focus);
    if widgets::is_accepted(ui, &attract_button) {
        state.attract_on = !state.attract_on;
        effects.push(LibraryEffect::SaveSetting {
            key: ezf_core::settings::ATTRACT_MODE_KEY.to_string(),
            value: if state.attract_on { "on" } else { "off" }.into(),
        });
    }
    ui.add_space(4.0);
    const IDLE_PRESETS: [u32; 6] = [15, 30, 60, 120, 300, 600];
    let idle_button = widgets::button(
        ui,
        theme,
        &format!("Attract idle time: {} s", state.attract_idle_secs),
    );
    take_pending(ui, &idle_button, "attract_idle", &mut state.pending_focus);
    if widgets::is_accepted(ui, &idle_button) {
        let next = IDLE_PRESETS
            .iter()
            .copied()
            .find(|secs| *secs > state.attract_idle_secs)
            .unwrap_or(IDLE_PRESETS[0]);
        state.attract_idle_secs = next;
        effects.push(LibraryEffect::SaveSetting {
            key: ezf_core::settings::ATTRACT_IDLE_SECS_KEY.to_string(),
            value: next.to_string(),
        });
    }
    ui.add_space(4.0);
    let kiosk_label = if state.kiosk_on {
        "Kiosk mode: On (hold Back + Start for 2 s to leave)"
    } else {
        "Kiosk mode: Off"
    };
    let kiosk_button = widgets::button(ui, theme, kiosk_label);
    take_pending(ui, &kiosk_button, "kiosk_mode", &mut state.pending_focus);
    if widgets::is_accepted(ui, &kiosk_button) {
        state.kiosk_on = !state.kiosk_on;
        effects.push(LibraryEffect::SaveSetting {
            key: ezf_core::settings::KIOSK_MODE_KEY.to_string(),
            value: if state.kiosk_on { "on" } else { "off" }.into(),
        });
    }
}

/// Windows-only: start EZF with Windows through the HKCU Run key.
#[cfg(windows)]
fn draw_start_with_windows_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Start with Windows");
    let startup_label = if state.startup_enabled {
        "Start EZF with Windows: On"
    } else {
        "Start EZF with Windows: Off"
    };
    let startup_button = widgets::button(ui, theme, startup_label);
    take_pending(ui, &startup_button, "startup", &mut state.pending_focus);
    if widgets::is_accepted(ui, &startup_button) {
        let enable = !state.startup_enabled;
        state.startup_enabled = enable;
        state.startup_status = if enable {
            "Turning on Start with Windows...".into()
        } else {
            "Turning off Start with Windows...".into()
        };
        effects.push(LibraryEffect::SetStartWithWindows(enable));
    }
    ui.label(muted(
        "Start with Windows writes one value in HKCU Run only when you press the button. At sign-in, EZF opens minimized unless kiosk mode is on.",
        theme,
    ));
    if !state.startup_status.is_empty() {
        ui.label(muted(state.startup_status.clone(), theme));
    }
}

fn draw_controller_bridge_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    view: &SettingsView,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Controller bridge");
    ui.label(muted(
        "Keyboard and mouse fallback for games without controller support. EZF reads an Xbox controller with XInput and sends keyboard and mouse input to the game in front. It does nothing while EZF is in front.",
        theme,
    ));
    ui.add_space(4.0);
    let label = if view.bridge_on {
        "Controller bridge: On (keyboard + mouse)"
    } else {
        "Controller bridge: Off"
    };
    let button = widgets::button(ui, theme, label);
    take_pending(ui, &button, "bridge_switch", &mut state.pending_focus);
    if widgets::is_accepted(ui, &button) {
        effects.push(LibraryEffect::SaveSetting {
            key: crate::bridge::SETTING_CONTROLLER_BRIDGE.to_string(),
            value: if view.bridge_on { "off" } else { "kbm" }.to_string(),
        });
    }
    ui.add_space(4.0);
    ui.label(muted(
        "The bridge turns on when a tracked game starts and turns off when it exits. Each game can pick its own profile and switch on the details screen.",
        theme,
    ));
    ui.label(muted(
        if state.virtual_pad_status.is_empty() {
            "Virtual pad output: checking...".to_string()
        } else {
            format!("Virtual pad output: {}", state.virtual_pad_status)
        },
        theme,
    ));
    ui.add_space(6.0);

    // Default profile for games without their own profile.
    let default_name = state
        .default_bridge_profile
        .and_then(|id| state.bridge_profiles.iter().find(|p| p.id == id))
        .or_else(|| state.bridge_profiles.iter().find(|p| p.builtin))
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Keyboard and mouse".into());
    let default_button = widgets::button(ui, theme, &format!("Default profile: {default_name}"));
    take_pending(ui, &default_button, "bridge_default", &mut state.pending_focus);
    if widgets::is_accepted(ui, &default_button) {
        let ids: Vec<i64> = state.bridge_profiles.iter().map(|p| p.id).collect();
        if !ids.is_empty() {
            let current = state.default_bridge_profile.or_else(|| {
                state
                    .bridge_profiles
                    .iter()
                    .find(|p| p.builtin)
                    .map(|p| p.id)
            });
            let index = current
                .and_then(|id| ids.iter().position(|x| *x == id))
                .unwrap_or(0);
            let next = ids[(index + 1) % ids.len()];
            state.default_bridge_profile = Some(next);
            effects.push(LibraryEffect::SaveSetting {
                key: crate::bridge::SETTING_DEFAULT_BRIDGE_PROFILE.to_string(),
                value: next.to_string(),
            });
        }
    }
    ui.add_space(4.0);

    // What games set to Default do.
    let mode_label = if state.bridge_always_on {
        "Games set to Default: bridge always on"
    } else {
        "Games set to Default: follow the bridge switch"
    };
    let mode_button = widgets::button(ui, theme, mode_label);
    take_pending(ui, &mode_button, "bridge_mode_default", &mut state.pending_focus);
    if widgets::is_accepted(ui, &mode_button) {
        state.bridge_always_on = !state.bridge_always_on;
        effects.push(LibraryEffect::SaveSetting {
            key: crate::bridge::SETTING_BRIDGE_DEFAULT_MODE.to_string(),
            value: if state.bridge_always_on { "always" } else { "global" }.into(),
        });
    }
    ui.add_space(8.0);

    // Profiles list.
    ui.label(
        RichText::new("Profiles")
            .strong()
            .color(theme.colors.text),
    );
    let profiles = state.bridge_profiles.clone();
    let mut focus_profile = state.focused_bridge_profile;
    for profile in &profiles {
        let id = Id::unique(("ezf_bridge_profile_row", profile.id));
        let detail = format!(
            "{} · {} · deadzone {:.0}% · x{:.2}",
            if profile.builtin { "built-in" } else { "custom" },
            profile.output_mode.label(),
            profile.deadzone * 100.0,
            profile.sensitivity
        );
        let response = widgets::list_row(ui, theme, id, &profile.name, &detail, None);
        let key = format!("bridge_row:{}", profile.id);
        take_pending(ui, &response, &key, &mut state.pending_focus);
        if widgets::has_focus(ui, &response) {
            focus_profile = Some(profile.id);
        }
        ui.add_space(4.0);
    }
    state.focused_bridge_profile = focus_profile;
    let focused = state
        .focused_bridge_profile
        .and_then(|id| state.bridge_profiles.iter().find(|p| p.id == id).cloned());
    let focused_builtin = focused.as_ref().map(|p| p.builtin).unwrap_or(false);
    ui.horizontal_wrapped(|ui| {
        let new_button = widgets::button(ui, theme, "New profile...");
        take_pending(ui, &new_button, "bridge_new", &mut state.pending_focus);
        if widgets::is_accepted(ui, &new_button) {
            state.bridge_status = "New profile. It starts from the built-in mapping.".into();
            effects.push(LibraryEffect::OpenBridgeEditor(None));
        }
        let edit_label = match &focused {
            Some(p) if !p.builtin => format!("Edit '{}'", p.name),
            _ => "Edit profile".to_string(),
        };
        let edit_button = widgets::button(ui, theme, &edit_label);
        take_pending(ui, &edit_button, "bridge_edit", &mut state.pending_focus);
        if widgets::is_accepted(ui, &edit_button) {
            if focused_builtin {
                state.bridge_status =
                    "The built-in profile is read-only. Use Duplicate to change a copy.".into();
            } else if let Some(p) = &focused {
                state.bridge_status = format!("Editing '{}'.", p.name);
                effects.push(LibraryEffect::OpenBridgeEditor(Some(p.id)));
            } else {
                state.bridge_status = "Select a profile row first.".into();
            }
        }
        let dup_button = widgets::button(ui, theme, "Duplicate");
        take_pending(ui, &dup_button, "bridge_dup", &mut state.pending_focus);
        if widgets::is_accepted(ui, &dup_button) {
            let source = focused
                .clone()
                .or_else(|| state.bridge_profiles.iter().find(|p| p.builtin).cloned());
            if let Some(source) = source {
                state.bridge_status = format!("Copying '{}'...", source.name);
                effects.push(LibraryEffect::DuplicateBridgeProfile(source.id));
            }
        }
        let del_button = widgets::button(ui, theme, "Delete profile");
        if widgets::is_accepted(ui, &del_button) {
            if let Some(p) = &focused {
                if p.builtin {
                    state.bridge_status = "The built-in profile cannot be deleted.".into();
                } else {
                    state.bridge_status = format!("Deleting '{}'...", p.name);
                    effects.push(LibraryEffect::DeleteBridgeProfile(p.id));
                }
            } else {
                state.bridge_status = "Select a profile row first.".into();
            }
        }
    });
    if !state.bridge_status.is_empty() {
        ui.label(muted(state.bridge_status.clone(), theme));
    }
    ui.add_space(4.0);
    ui.label(muted(
        "Built-in mapping: left stick WASD · D-pad arrows · right stick mouse look · RT left click · LT right click · A Space · B Left Shift · X E · Y R · LB Q · RB F · Back Tab · Start Escape.",
        theme,
    ));
    ui.label(muted(
        "Use this for keyboard-only games. For games that read a controller directly, leave it off. Pair the pad as an Xbox controller first (for example with Steam Input or DS4Windows).",
        theme,
    ));
}

fn draw_appearance_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    view: &SettingsView,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Appearance");
    let active_label = active_theme_label(&state.themes, view.theme_name);
    ui.label(muted(
        format!("Active theme: {active_label}. Theme files live in the EZF themes folder."),
        theme,
    ));
    ui.add_space(4.0);
    let themes = state.themes.clone();
    ui.horizontal_wrapped(|ui| {
        for choice in themes {
            let active = choice.id == view.theme_name;
            let label = if active {
                format!("{} (active)", choice.label)
            } else {
                choice.label.clone()
            };
            let button = widgets::button(ui, theme, &label);
            let key = format!("theme:{}", choice.id);
            take_pending(ui, &button, &key, &mut state.pending_focus);
            if widgets::is_accepted(ui, &button) && !active {
                effects.push(LibraryEffect::SetTheme(choice.id.clone()));
            }
            ui.add_space(8.0);
        }
    });
    ui.add_space(8.0);
    let editor_button = widgets::button(ui, theme, "Open theme editor...");
    take_pending(ui, &editor_button, "theme_editor", &mut state.pending_focus);
    if widgets::is_accepted(ui, &editor_button) {
        effects.push(LibraryEffect::OpenThemeEditor);
    }
    ui.add_space(6.0);
    let window_label = if view.fullscreen {
        "Window mode: Fullscreen"
    } else {
        "Window mode: Windowed"
    };
    let window_button = widgets::button(ui, theme, window_label);
    take_pending(ui, &window_button, "window", &mut state.pending_focus);
    if widgets::is_accepted(ui, &window_button) {
        effects.push(LibraryEffect::SaveSetting {
            key: SETTING_WINDOW_MODE.to_string(),
            value: if view.fullscreen {
                "windowed".to_string()
            } else {
                "fullscreen".to_string()
            },
        });
    }
}

/// Sub-view: browse folders and .exe files for Add game by hand.
fn draw_exe_picker(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    let mut open_dir: Option<PathBuf> = None;
    let mut chosen_exe: Option<String> = None;
    let mut cancel = false;
    {
        let Some(picker) = state.manual_browse.as_mut() else {
            return;
        };
        ui.add_space(6.0);
        ui.heading("Choose game exe");
        ui.label(muted(picker.dir.display().to_string(), theme));
        ui.label(muted(
            "Enter opens a folder. Enter on an exe fills the exe path and returns to Add game by hand.",
            theme,
        ));
        ui.add_space(6.0);
        let cancel_button = widgets::button(ui, theme, "Cancel");
        if widgets::is_accepted(ui, &cancel_button) {
            cancel = true;
        }
        ui.add_space(6.0);
        let mut pending = picker.pending_focus.take();
        let mut focused = picker.focused.clone();
        EguiPad::group(ui, "manual_exe_picker", |ui| {
            egui::ScrollArea::vertical()
                .id_salt("settings_exe_list")
                .max_height((ui.available_height() - 120.0).max(160.0))
                .show(ui, |ui| {
                    for (path, name, is_dir) in &picker.rows {
                        let key = path_key(path);
                        let id = Id::unique(("ezf_settings_exe", &key));
                        let response = widgets::list_row(
                            ui,
                            theme,
                            id,
                            name,
                            if *is_dir { "folder" } else { "exe" },
                            None,
                        );
                        if pending.as_deref() == Some(key.as_str()) {
                            response.request_focus();
                            response.scroll_to_me(Some(egui::Align::Center));
                            pending = None;
                        }
                        if widgets::has_focus(ui, &response) {
                            focused = Some(key.clone());
                        }
                        if widgets::is_accepted(ui, &response) {
                            if *is_dir {
                                open_dir = Some(path.clone());
                            } else {
                                chosen_exe = Some(key.clone());
                            }
                        }
                        ui.add_space(4.0);
                    }
                });
        });
        picker.focused = focused;
        picker.pending_focus = pending;
    }
    if let Some(exe) = chosen_exe {
        state.manual_exe = exe;
        state.manual_browse = None;
        state.pending_focus = Some("manual_title".into());
    } else if let Some(dir) = open_dir {
        if let Some(picker) = state.manual_browse.as_mut() {
            picker.set_dir(dir);
        }
    } else if cancel {
        state.manual_browse = None;
        state.pending_focus = Some("manual_browse".into());
    }
    let _ = effects;
}

/// Sub-view: browse folders to add a scan root.
fn draw_folder_picker(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsState,
    effects: &mut Vec<LibraryEffect>,
) {
    let mut open_dir: Option<PathBuf> = None;
    let mut use_folder = false;
    let mut cancel = false;
    {
        let Some(picker) = state.folder_picker.as_mut() else {
            return;
        };
        ui.add_space(6.0);
        ui.heading("Add scan folder");
        ui.label(muted(picker.dir.display().to_string(), theme));
        ui.label(muted(
            "Enter opens a folder. Use this folder adds the folder shown above as a scan root.",
            theme,
        ));
        ui.add_space(6.0);
        let mut pending = picker.pending_focus.take();
        let mut focused = picker.focused.clone();
        EguiPad::group(ui, "folder_picker", |ui| {
            ui.horizontal(|ui| {
                let use_button = widgets::button(ui, theme, "Use this folder");
                take_pending(ui, &use_button, "use", &mut pending);
                if widgets::is_accepted(ui, &use_button) {
                    use_folder = true;
                }
                ui.add_space(8.0);
                let cancel_button = widgets::button(ui, theme, "Cancel");
                take_pending(ui, &cancel_button, "cancel", &mut pending);
                if widgets::is_accepted(ui, &cancel_button) {
                    cancel = true;
                }
            });
            ui.add_space(6.0);
            let list_height = (ui.available_height() - 120.0).max(160.0);
            egui::ScrollArea::vertical()
                .id_salt("settings_folder_list")
                .max_height(list_height)
                .show(ui, |ui| {
                    for (path, name) in &picker.entries {
                        let key = path_key(path);
                        let id = Id::unique(("ezf_settings_folder", &key));
                        let response = widgets::list_row(ui, theme, id, name, "folder", None);
                        if pending.as_deref() == Some(key.as_str()) {
                            response.request_focus();
                            response.scroll_to_me(Some(egui::Align::Center));
                            pending = None;
                        }
                        if widgets::has_focus(ui, &response) {
                            focused = Some(key.clone());
                        }
                        if widgets::is_accepted(ui, &response) {
                            open_dir = Some(path.clone());
                        }
                        ui.add_space(4.0);
                    }
                });
        });
        picker.focused = focused;
        picker.pending_focus = pending;
    }

    if use_folder {
        let dir = state.folder_picker.as_ref().map(|p| p.dir.clone());
        if let Some(dir) = dir {
            let text = path_key(&dir);
            let added = state.add_root(&text);
            state.folder_picker = None;
            state.pending_focus = added
                .map(|root| format!("root:{root}"))
                .or_else(|| Some("add_folder".into()));
            effects.push(LibraryEffect::SetScanRoots(state.scan_roots.clone()));
        }
        return;
    }
    if let Some(dir) = open_dir {
        if let Some(picker) = state.folder_picker.as_mut() {
            picker.set_dir(dir);
        }
        return;
    }
    if cancel {
        state.folder_picker = None;
        state.pending_focus = Some("add_folder".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_roots_are_cleaned_and_unique() {
        let mut state = SettingsState::new();
        assert_eq!(state.add_root("d:/Games/").as_deref(), Some("d:\\Games"));
        assert!(state.add_root("D:\\games").is_none(), "duplicate is ignored");
        assert_eq!(state.add_root("c:").as_deref(), Some("c:\\"));
        assert_eq!(state.scan_roots, vec!["d:\\Games", "c:\\"]);
        assert!(state.remove_root("D:\\GAMES\\"));
        assert_eq!(state.scan_roots, vec!["c:\\"]);
        assert!(!state.remove_root("z:\\"));
        assert_eq!(clean_root("  C:\\  "), "C:\\");
        assert_eq!(clean_root(""), "");
    }

    #[test]
    fn active_theme_label_uses_the_theme_list_name() {
        let themes = vec![
            ThemeChoice {
                id: "default".into(),
                label: "Ember Blade".into(),
            },
            ThemeChoice {
                id: "neon".into(),
                label: "Neon".into(),
            },
        ];
        assert_eq!(active_theme_label(&themes, "default"), "Ember Blade");
        assert_eq!(active_theme_label(&themes, "neon"), "Neon");
        assert_eq!(active_theme_label(&themes, "missing"), "missing");
        assert_eq!(active_theme_label(&[], "default"), "default");
    }

    #[test]
    fn opening_settings_clears_the_old_bridge_status() {
        let mut state = SettingsState::new();
        state.bridge_status = "Deleted 'Old profile'.".into();
        state.open();
        assert!(state.bridge_status.is_empty());
    }

    #[test]
    fn info_keeps_typed_credentials_until_saved() {
        let mut state = SettingsState::new();
        state.apply_info(SettingsInfoData {
            scan_roots: vec!["c:\\".into()],
            igdb_client_id: "saved-id".into(),
            igdb_client_secret: "saved-secret".into(),
            ..Default::default()
        });
        assert!(state.loaded);
        assert_eq!(state.igdb_client_id, "saved-id");
        assert_eq!(state.igdb_client_secret, "saved-secret");

        state.igdb_client_id = "typed-id".into();
        state.igdb_dirty = true;
        state.apply_info(SettingsInfoData {
            igdb_client_id: "saved-id".into(),
            igdb_client_secret: "saved-secret".into(),
            ..Default::default()
        });
        assert_eq!(state.igdb_client_id, "typed-id", "typed value stays");
    }

    #[test]
    fn info_loads_saved_layouts_and_browsing_modes() {
        let mut state = SettingsState::new();
        let mut layouts = [Layout::Tiles; VIEW_COUNT];
        layouts[0] = Layout::List;
        let mut browsing = [BrowsingMode::Scroll; VIEW_COUNT];
        browsing[2] = BrowsingMode::Carousel;
        state.apply_info(SettingsInfoData {
            layouts,
            browsing,
            ..Default::default()
        });
        assert_eq!(state.layouts[0], Layout::List);
        assert_eq!(state.browsing[2], BrowsingMode::Carousel);
        assert_eq!(state.layouts[1], Layout::Tiles);
    }

    #[test]
    fn undo_focus_moves_to_the_next_dismissed_row() {
        let mut state = SettingsState::new();
        state.focus_dismissed_after_reload = Some(5);
        state.apply_info(SettingsInfoData {
            dismissed: vec![
                DismissedPath {
                    path: "c:\\games\\a.exe".into(),
                    dismissed_at: 1,
                },
                DismissedPath {
                    path: "c:\\games\\b.exe".into(),
                    dismissed_at: 2,
                },
            ],
            ..Default::default()
        });
        assert_eq!(state.focused_dismissed, None);
        assert_eq!(
            state.pending_focus.as_deref(),
            Some("dismissed:c:\\games\\b.exe")
        );
    }

    #[test]
    fn info_loads_tags_and_clears_a_deleted_confirm() {
        let mut state = SettingsState::new();
        state.apply_info(SettingsInfoData {
            tags: vec![Tag {
                id: 3,
                name: "RPG".into(),
                game_count: 2,
            }],
            ..Default::default()
        });
        assert_eq!(state.tags.len(), 1);
        state.delete_confirm_tag = Some(3);
        state.apply_info(SettingsInfoData {
            tags: Vec::new(),
            ..Default::default()
        });
        assert!(state.tags.is_empty());
        assert_eq!(state.delete_confirm_tag, None);
    }

    #[test]
    fn folder_entries_lists_parent_and_folders_only() {
        let root = std::env::temp_dir().join(format!("ezf-settings-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Beta")).unwrap();
        std::fs::create_dir_all(root.join("alpha")).unwrap();
        std::fs::write(root.join("file.txt"), b"x").unwrap();
        let entries = folder_entries(&root);
        let names: Vec<&str> = entries.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(names, vec!["..", "alpha", "Beta"]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
