//! Review screen for loose-install candidates.
//!
//! Lists exe files found by the loose scan. The user accepts one (it becomes
//! a Loose game), picks a different exe in the same game folder (including its
//! bin-style subfolders), or dismisses it.

use crate::screens::library::LibraryEffect;
use crate::theme::Theme;
use crate::widgets;
use eframe::egui::{self, Id, RichText};
use egui_pad::EguiPad;
use ezf_core::model::LooseCandidate;
use std::path::Path;

/// Other exe files found in a candidate's game folder, for "Pick different exe".
#[derive(Debug, Clone)]
pub struct ExeChoices {
    pub candidate_path: String,
    pub exes: Vec<String>,
    pub pending_focus: bool,
}

/// State of the review screen.
#[derive(Debug, Clone, Default)]
pub struct ReviewState {
    pub candidates: Vec<LooseCandidate>,
    /// True after the first candidate list arrived from the worker.
    pub loaded: bool,
    /// Candidate path that had focus last. Kept when focus moves to buttons.
    pub focused_path: Option<String>,
    /// Candidate path to focus at the next draw.
    pub pending_focus: Option<String>,
    /// The "pick a different exe" list, when open.
    pub exe_choices: Option<ExeChoices>,
    /// Candidate whose folder exes are being loaded.
    pub loading_exes_for: Option<String>,
}

impl ReviewState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Prepare for a fresh visit (list comes from the worker).
    pub fn open(&mut self) {
        self.loaded = false;
        self.focused_path = None;
        self.pending_focus = None;
        self.exe_choices = None;
        self.loading_exes_for = None;
    }

    /// Replace the candidate list after a reload. Keeps the focus on the same
    /// candidate when it is still there, else moves to the first one.
    pub fn set_candidates(&mut self, candidates: Vec<LooseCandidate>) {
        self.loaded = true;
        let keep = self
            .focused_path
            .as_ref()
            .filter(|path| candidates.iter().any(|c| &c.path == *path))
            .cloned();
        self.pending_focus = keep
            .clone()
            .or_else(|| candidates.first().map(|c| c.path.clone()));
        self.focused_path = keep;
        if let Some(choices) = &self.exe_choices {
            if !candidates.iter().any(|c| c.path == choices.candidate_path) {
                self.exe_choices = None;
            }
        }
        self.candidates = candidates;
    }

    pub fn focused_candidate(&self) -> Option<&LooseCandidate> {
        let path = self.focused_path.as_ref()?;
        self.candidates.iter().find(|c| &c.path == path)
    }

    pub fn start_loading_exes(&mut self, candidate_path: &str) {
        self.loading_exes_for = Some(candidate_path.to_string());
    }

    pub fn set_exe_choices(&mut self, candidate_path: &str, exes: Vec<String>) {
        self.loading_exes_for = None;
        self.exe_choices = Some(ExeChoices {
            candidate_path: candidate_path.to_string(),
            exes,
            pending_focus: true,
        });
    }

    pub fn close_exe_choices(&mut self) {
        self.exe_choices = None;
        self.loading_exes_for = None;
    }
}

/// Draw the review screen.
pub fn draw(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut ReviewState,
    effects: &mut Vec<LibraryEffect>,
) {
    if state.exe_choices.is_some() {
        draw_exe_choices(ui, theme, state, effects);
        return;
    }

    ui.heading("Review loose installs");
    if !state.loaded {
        ui.label(
            RichText::new("Loading candidates...")
                .color(theme.colors.muted_text),
        );
        return;
    }
    if state.candidates.is_empty() {
        ui.label(
            RichText::new("No loose installs are waiting for review.")
                .color(theme.colors.muted_text),
        );
        return;
    }
    ui.label(
        RichText::new(format!(
            "{} exe file{} found by the loose scan. Pick a row, then Accept adds the game, Pick different exe uses another exe from the same game folder, Dismiss skips it.",
            state.candidates.len(),
            if state.candidates.len() == 1 { "" } else { "s" }
        ))
        .color(theme.colors.muted_text)
        .size(theme.fonts.small_size),
    );
    ui.add_space(8.0);

    // Action buttons sit above the list, right aligned: Up from the first
    // candidate row reaches Accept directly.
    let focused_path = state.focused_path.clone();
    let focused_folder = state.focused_candidate().map(|c| c.folder.clone());
    let mut pick_requested: Option<(String, String)> = None;
    EguiPad::group(ui, "review_actions", |ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 44.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
            let dismiss = widgets::button(ui, theme, "Dismiss");
            if widgets::is_accepted(ui, &dismiss) {
                if let Some(path) = &focused_path {
                    effects.push(LibraryEffect::DismissCandidate(path.clone()));
                }
            }
            ui.add_space(8.0);
            let pick = widgets::button(ui, theme, "Pick different exe");
            if widgets::is_accepted(ui, &pick) {
                if let (Some(path), Some(folder)) = (&focused_path, &focused_folder) {
                    if state.loading_exes_for.as_deref() != Some(path.as_str())
                        && state.exe_choices.is_none()
                    {
                        pick_requested = Some((path.clone(), folder.clone()));
                    }
                }
            }
            ui.add_space(8.0);
            let accept = widgets::button(ui, theme, "Accept");
            if widgets::is_accepted(ui, &accept) {
                if let Some(path) = &focused_path {
                    effects.push(LibraryEffect::AcceptCandidate(path.clone()));
                }
            }
            },
        );
    });
    if let Some((path, folder)) = pick_requested {
        state.start_loading_exes(&path);
        effects.push(LibraryEffect::LoadFolderExes {
            candidate_path: path,
            folder,
        });
    }

    // Focused candidate details: title, exe name, folder.
    ui.add_space(6.0);
    if let Some(candidate) = state.focused_candidate() {
        let candidate = candidate.clone();
        egui::Frame::new()
            .fill(theme.colors.panel)
            .corner_radius(theme.corner_radius())
            .inner_margin(egui::Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(&candidate.title)
                        .size(theme.fonts.title_size)
                        .strong()
                        .color(theme.colors.text),
                );
                ui.label(
                    RichText::new(format!(
                        "{}  ·  {}",
                        candidate.exe_name, candidate.folder
                    ))
                    .size(theme.fonts.small_size)
                    .color(theme.colors.muted_text),
                );
            });
    } else {
        ui.label(
            RichText::new("No candidate selected. Press Down to focus a row.")
                .color(theme.colors.muted_text)
                .size(theme.fonts.small_size),
        );
    }
    if state.loading_exes_for.is_some() {
        ui.label(
            RichText::new("Looking for other exe files in the folder...")
                .color(theme.colors.muted_text)
                .size(theme.fonts.small_size),
        );
    }
    ui.add_space(8.0);

    let list_height = (ui.available_height() - 120.0).max(140.0);
    let mut pending = state.pending_focus.take();
    let mut focused = state.focused_path.clone();
    egui::ScrollArea::vertical()
        .id_salt("review_candidates")
        .max_height(list_height)
        .show(ui, |ui| {
            EguiPad::group(ui, "review_candidates_list", |ui| {
                for candidate in &state.candidates {
                    let id = Id::unique(("ezf_review_row", &candidate.path));
                    let response = widgets::list_row(
                        ui,
                        theme,
                        id,
                        &candidate.title,
                        &candidate.exe_name,
                        None,
                    );
                    if pending.as_deref() == Some(candidate.path.as_str()) {
                        response.request_focus();
                        response.scroll_to_me(Some(egui::Align::Center));
                        pending = None;
                    }
                    if widgets::has_focus(ui, &response) {
                        focused = Some(candidate.path.clone());
                    }
                    ui.add_space(6.0);
                }
            });
        });
    state.focused_path = focused;
    // Keep an unconsumed pending focus for the next draw (for example when
    // the row was not drawn yet).
    if pending.is_some() {
        state.pending_focus = pending;
    }
}

/// Sub-view: pick another exe from the candidate's folder.
fn draw_exe_choices(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut ReviewState,
    effects: &mut Vec<LibraryEffect>,
) {
    let Some(choices) = state.exe_choices.as_mut() else {
        return;
    };
    ui.heading("Pick the exe to use");
    ui.label(
        RichText::new(format!("Candidate: {}", choices.candidate_path))
            .color(theme.colors.muted_text)
            .size(theme.fonts.small_size),
    );
    ui.add_space(8.0);

    if choices.exes.is_empty() {
        ui.label(
            RichText::new("No other usable exe files in this folder.")
                .color(theme.colors.muted_text),
        );
        return;
    }

    let list_height = (ui.available_height() - 110.0).max(140.0);
    let mut picked: Option<String> = None;
    let pending = choices.pending_focus;
    let mut first = pending;
    let candidate_path = choices.candidate_path.clone();
    egui::ScrollArea::vertical()
        .id_salt("review_exe_choices")
        .max_height(list_height)
        .show(ui, |ui| {
            EguiPad::group(ui, "review_exe_list", |ui| {
                for exe in &choices.exes {
                    let id = Id::unique(("ezf_review_exe", exe));
                    let name = Path::new(exe)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| exe.clone());
                    let response = widgets::list_row(ui, theme, id, &name, exe, None);
                    if first {
                        response.request_focus();
                        response.scroll_to_me(Some(egui::Align::Center));
                        first = false;
                    }
                    if widgets::is_accepted(ui, &response) {
                        picked = Some(exe.clone());
                    }
                    ui.add_space(6.0);
                }
            });
        });
    choices.pending_focus = false;
    if let Some(exe_path) = picked {
        effects.push(LibraryEffect::AcceptOtherExe {
            candidate_path,
            exe_path,
        });
    }
    ui.add_space(6.0);
    let back = widgets::button(ui, theme, "Back");
    if widgets::is_accepted(ui, &back) {
        state.close_exe_choices();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(path: &str, title: &str) -> LooseCandidate {
        LooseCandidate {
            path: path.into(),
            exe_name: "game.exe".into(),
            folder: "c:\\games".into(),
            title: title.into(),
            first_seen_at: 1,
        }
    }

    #[test]
    fn candidates_are_stored_and_focus_is_kept_across_reloads() {
        let mut state = ReviewState::new();
        state.open();
        assert!(!state.loaded);
        state.set_candidates(vec![
            candidate("c:\\games\\a\\game.exe", "Alpha"),
            candidate("c:\\games\\b\\game.exe", "Beta"),
        ]);
        assert!(state.loaded);
        assert_eq!(state.candidates.len(), 2);
        assert_eq!(state.pending_focus.as_deref(), Some("c:\\games\\a\\game.exe"));

        // User moved to Beta; a reload keeps Beta focused.
        state.focused_path = Some("c:\\games\\b\\game.exe".into());
        state.set_candidates(vec![
            candidate("c:\\games\\b\\game.exe", "Beta"),
            candidate("c:\\games\\c\\game.exe", "Gamma"),
        ]);
        assert_eq!(state.focused_path.as_deref(), Some("c:\\games\\b\\game.exe"));
        assert_eq!(state.pending_focus.as_deref(), Some("c:\\games\\b\\game.exe"));
        assert_eq!(state.focused_candidate().unwrap().title, "Beta");

        // Accepted Beta: the reload focuses the first remaining candidate.
        state.focused_path = None;
        state.set_candidates(vec![candidate("c:\\games\\c\\game.exe", "Gamma")]);
        assert_eq!(state.pending_focus.as_deref(), Some("c:\\games\\c\\game.exe"));

        state.set_candidates(vec![]);
        assert!(state.candidates.is_empty());
        assert_eq!(state.pending_focus, None);
        assert_eq!(state.focused_candidate(), None);
    }

    #[test]
    fn exe_choices_open_and_close() {
        let mut state = ReviewState::new();
        state.set_candidates(vec![candidate("c:\\games\\a\\game.exe", "Alpha")]);
        state.start_loading_exes("c:\\games\\a\\game.exe");
        assert_eq!(state.loading_exes_for.as_deref(), Some("c:\\games\\a\\game.exe"));
        state.set_exe_choices(
            "c:\\games\\a\\game.exe",
            vec!["c:\\games\\a\\play.exe".into()],
        );
        assert!(state.loading_exes_for.is_none());
        let choices = state.exe_choices.as_ref().unwrap();
        assert_eq!(choices.exes.len(), 1);
        assert!(choices.pending_focus);
        state.close_exe_choices();
        assert!(state.exe_choices.is_none());
    }
}
