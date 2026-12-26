//! Game details screen, plus the in-app file picker (custom cover and
//! background) and the IGDB match-fix search.
//!
//! Everything here works with keyboard or gamepad only: focusable widgets
//! with stable ids, theme values only.

use crate::images::{ImageLoader, is_animated_path};
use crate::screens::library::{cover_path, more_like_this, stars_text, LibraryEffect};
use crate::screens::settings::FolderPickerState;
use crate::screens::osk::{self, TextTarget};
use crate::theme::{Theme, PREVIEW_WIDTH_MAX, PREVIEW_WIDTH_MIN};
use crate::widgets;
use eframe::egui::{self, Id, RichText, Sense, Vec2};
use egui_pad::EguiPad;
use ezf_core::meta::igdb::{format_date, IgdbGame};
use ezf_core::model::{
    playtime_text, BridgeProfile, Collection, GameEntry, GameStatus, LaunchOptions, Metadata,
    PlaySession, Tag,
};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Details state
// ---------------------------------------------------------------------------

/// State of the details screen.
#[derive(Debug, Clone, Default)]
pub struct DetailsState {
    pub game_id: Option<i64>,
    /// True when the user hid the gameplay preview window for now.
    pub preview_hidden: bool,
    /// Name of the widget to focus at the next draw ("stars", "launch",
    /// "cover", "background", "fixmatch", ...).
    pub pending_focus: Option<&'static str>,
    /// Game whose launch options and gallery are loaded into the draft fields.
    loaded_game: Option<i64>,
    pub launch_args: String,
    pub launch_work_dir: String,
    pub launch_run_as_admin: bool,
    pub work_dir_picker: Option<FolderPickerState>,
    pub gallery_index: usize,
    /// Draft text of the new tag name (OSK target `NewTagName`).
    pub new_tag_name: String,
    /// Error line under the tag buttons.
    pub tag_error: Option<String>,
    /// Draft notes text, saved with `Save notes` or the OSK.
    pub notes_draft: String,
    /// Game whose notes are in the draft.
    pub loaded_notes_for: Option<i64>,
    /// Last finished sessions loaded for `sessions_for`.
    pub sessions: Vec<PlaySession>,
    /// Game the sessions belong to.
    pub sessions_for: Option<i64>,
    /// Total number of finished sessions for `sessions_for`.
    pub sessions_total: usize,
}

impl DetailsState {
    pub fn open(&mut self, game_id: i64) {
        if self.game_id != Some(game_id) {
            self.preview_hidden = false;
        }
        self.game_id = Some(game_id);
        self.pending_focus = Some("stars");
        self.loaded_game = None;
        self.work_dir_picker = None;
        self.gallery_index = 0;
        self.new_tag_name.clear();
        self.tag_error = None;
        self.loaded_notes_for = None;
        self.sessions.clear();
        self.sessions_for = None;
        self.sessions_total = 0;
    }
}

/// Number of gallery images for one metadata row.
#[cfg(test)]
pub fn gallery_len(meta: Option<&ezf_core::model::Metadata>) -> usize {
    meta.map(|m| m.artworks.len()).unwrap_or(0)
}

/// Step the gallery index with wrap-around. Empty gallery stays at 0.
pub fn gallery_step(index: usize, len: usize, step: i32) -> usize {
    if len == 0 {
        return 0;
    }
    let len_i = len as i32;
    let next = ((index as i32 + step) % len_i + len_i) % len_i;
    next as usize
}

/// Month/day/year text for a Unix time, or "never".
pub fn time_text(at: Option<i64>) -> String {
    match at {
        Some(ts) if ts > 0 => format_date(ts),
        _ => "never".to_string(),
    }
}

fn joined(values: &[String]) -> Option<String> {
    if values.is_empty() {
        None
    } else {
        Some(values.join(", "))
    }
}

fn missing_file(path: &Option<String>) -> bool {
    match path {
        Some(p) if !p.trim().is_empty() => !Path::new(p).is_file(),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Details drawing
// ---------------------------------------------------------------------------

/// Draw the details screen for `entry`.
pub fn draw_details(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    entry: &GameEntry,
    state: &mut DetailsState,
    images: &mut ImageLoader,
    profiles: &[BridgeProfile],
    default_profile: Option<i64>,
    playing_since: Option<i64>,
    collections: &[Collection],
    game_collections: &[i64],
    in_play_next: bool,
    tags: &[Tag],
    game_tag_ids: &[i64],
    sessions: &[PlaySession],
    sessions_total: usize,
    effects: &mut Vec<LibraryEffect>,
) {
    let game = &entry.game;
    let game_id = game.id;
    let meta = entry.metadata.as_ref();
    let artworks: Vec<String> = meta.map(|m| m.artworks.clone()).unwrap_or_default();

    if state.loaded_game != Some(game_id) {
        state.loaded_game = Some(game_id);
        state.launch_args = entry.launch_options.args.clone();
        state.launch_work_dir = entry.launch_options.work_dir.clone();
        state.launch_run_as_admin = entry.launch_options.run_as_admin;
        state.work_dir_picker = None;
        state.gallery_index = 0;
        state.notes_draft = entry.prefs.notes.clone();
        state.loaded_notes_for = Some(game_id);
        state.new_tag_name.clear();
        state.tag_error = None;
    }
    if state.gallery_index >= artworks.len() {
        state.gallery_index = 0;
    }

    // Working folder picker (reuses the Settings folder browser data).
    if state.work_dir_picker.is_some() {
        let mut open_dir: Option<PathBuf> = None;
        let mut use_folder = false;
        let mut cancel = false;
        {
            let picker = state.work_dir_picker.as_mut().unwrap();
            ui.heading("Choose working folder");
            ui.label(
                RichText::new(picker.dir.display().to_string())
                    .color(theme.colors.muted_text)
                    .size(theme.fonts.small_size),
            );
            ui.horizontal(|ui| {
                let use_button = widgets::button(ui, theme, "Use this folder");
                if widgets::is_accepted(ui, &use_button) {
                    use_folder = true;
                }
                ui.add_space(8.0);
                let cancel_button = widgets::button(ui, theme, "Cancel");
                if widgets::is_accepted(ui, &cancel_button) {
                    cancel = true;
                }
            });
            ui.add_space(6.0);
            EguiPad::group(ui, "details_work_dir_picker", |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("details_work_dir_list")
                    .max_height((ui.available_height() - 80.0).max(140.0))
                    .show(ui, |ui| {
                        let mut pending = picker.pending_focus.take();
                        let mut focused = picker.focused.clone();
                        for (path, name) in &picker.entries {
                            let key = path.to_string_lossy().to_string();
                            let id = Id::unique(("ezf_details_folder", &key));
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
                        picker.focused = focused;
                        picker.pending_focus = pending;
                    });
            });
        }
        if use_folder {
            if let Some(picker) = state.work_dir_picker.as_ref() {
                state.launch_work_dir = picker.dir.display().to_string();
            }
            state.work_dir_picker = None;
            state.pending_focus = Some("work_dir");
        } else if let Some(dir) = open_dir {
            if let Some(picker) = state.work_dir_picker.as_mut() {
                picker.set_dir(dir);
            }
        } else if cancel {
            state.work_dir_picker = None;
            state.pending_focus = Some("work_dir");
        }
        return;
    }

    let preview_source = if theme.media.preview_window {
        preview_media_with(entry, images)
    } else {
        None
    };
    let preview = preview_source
        .as_deref()
        .filter(|_| !state.preview_hidden);
    egui::ScrollArea::vertical()
        .id_salt("details_scroll")
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                // Cover and the little gameplay preview window.
                ui.vertical(|ui| {
                    let cover = cover_path(entry);
                    let texture = cover
                        .as_deref()
                        .and_then(|p| images.frame(ui.ctx(), p, theme.media.animate_cover));
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(200.0, 280.0), Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(rect, theme.corner_radius(), theme.colors.panel);
                    if let Some(texture) = texture {
                        painter.image(
                            texture.id(),
                            rect,
                            widgets::full_uv(),
                            egui::Color32::WHITE,
                        );
                    } else if let Some(path) = cover.as_deref().filter(|p| images.is_failed(p)) {
                        let badge = crate::images::media_badge(path).unwrap_or("art");
                        painter.text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            format!("Could not load {badge}"),
                            egui::FontId::new(theme.fonts.body_size, theme.font_family()),
                            theme.colors.focus_ring,
                        );
                    } else {
                        painter.text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "No cover",
                            egui::FontId::new(theme.fonts.body_size, theme.font_family()),
                            theme.colors.muted_text,
                        );
                    }
                    if let Some(badge) = cover.as_deref().and_then(crate::images::media_badge) {
                        draw_media_badge(painter, rect, badge, theme);
                    }
                    if let Some(preview) = preview {
                        ui.add_space(8.0);
                        let label = match crate::images::media_badge(preview) {
                            Some(badge) => format!("Gameplay preview · {badge}"),
                            None => "Gameplay preview".into(),
                        };
                        ui.label(
                            RichText::new(label)
                                .color(theme.colors.muted_text)
                                .size(theme.fonts.small_size),
                        );
                        let texture = images.frame(ui.ctx(), preview, true);
                        let width = theme
                            .media
                            .preview_width
                            .clamp(PREVIEW_WIDTH_MIN, PREVIEW_WIDTH_MAX);
                        let height = (width * 9.0 / 16.0).round();
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
                        let painter = ui.painter();
                        painter.rect_filled(rect, theme.corner_radius(), theme.colors.panel);
                        if let Some(texture) = texture {
                            let size = texture.resolution_vec2();
                            let scale = (rect.width() / size.x.max(1.0))
                                .min(rect.height() / size.y.max(1.0));
                            let fit = egui::Rect::from_center_size(rect.center(), size * scale);
                            painter.image(
                                texture.id(),
                                fit,
                                widgets::full_uv(),
                                egui::Color32::WHITE,
                            );
                        } else {
                            let message = if images.is_failed(preview) {
                                "Could not load this file."
                            } else {
                                "Loading preview..."
                            };
                            painter.text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                message,
                                egui::FontId::new(theme.fonts.body_size, theme.font_family()),
                                if images.is_failed(preview) {
                                    theme.colors.focus_ring
                                } else {
                                    theme.colors.muted_text
                                },
                            );
                        }
                        let hide = widgets::button(ui, theme, "Hide preview window");
                        if widgets::is_accepted(ui, &hide) {
                            state.preview_hidden = true;
                        }
                    } else if preview_source.is_some() && state.preview_hidden {
                        let show = widgets::button(ui, theme, "Show preview window");
                        if widgets::is_accepted(ui, &show) {
                            state.preview_hidden = false;
                        }
                    }
                });
                ui.add_space(18.0);

                // Text facts.
                ui.vertical(|ui| {
                    ui.heading(&game.title);
                    ui.label(
                        RichText::new(format!(
                            "{}  ·  {}{}{}",
                            game.source,
                            if entry.prefs.favorite { "♥ favorite  ·  " } else { "" },
                            if game.missing { "missing  ·  " } else { "" },
                            if game.hidden { "hidden" } else { "in library" }
                        ))
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                    );
                    ui.add_space(8.0);
                    if let Some(summary) = meta.and_then(|m| m.summary.as_deref()) {
                        ui.set_max_width(760.0);
                        ui.label(
                            RichText::new(summary)
                                .color(theme.colors.text)
                                .size(theme.fonts.body_size),
                        );
                        ui.add_space(8.0);
                    }

                    let mut facts: Vec<(String, String)> = Vec::new();
                    if let Some(genres) = meta.and_then(|m| joined(&m.genres)) {
                        facts.push(("Genres".into(), genres));
                    }
                    if let Some(publishers) = meta.and_then(|m| joined(&m.publishers)) {
                        facts.push(("Publishers".into(), publishers));
                    }
                    if let Some(developers) = meta.and_then(|m| joined(&m.developers)) {
                        facts.push(("Developers".into(), developers));
                    }
                    if let Some(date) = meta.and_then(|m| m.release_date.clone()) {
                        facts.push(("Release date".into(), date));
                    }
                    facts.push(("Players".into(), players_line(entry)));
                    if let Some(m) = meta {
                        if let Some((label, value)) = igdb_rating_fact(m) {
                            facts.push((label.into(), value));
                        }
                    }
                    facts.push((
                        "Launches".into(),
                        format!(
                            "{}  ·  last launch {}",
                            game.launch_count,
                            time_text(game.last_launched_at)
                        ),
                    ));
                    facts.push(("Playtime".into(), playtime_text(game.playtime_secs)));
                    if let Some(dir) = &game.install_dir {
                        facts.push(("Install folder".into(), dir.clone()));
                    }

                    for (label, value) in facts {
                        ui.label(
                            RichText::new(format!("{label}: {value}"))
                                .color(theme.colors.text)
                                .size(theme.fonts.small_size),
                        );
                    }

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Play history")
                            .color(theme.colors.text)
                            .size(theme.fonts.title_size)
                            .strong(),
                    );
                    if sessions.is_empty() {
                        ui.label(
                            RichText::new("No sessions yet.")
                                .color(theme.colors.muted_text)
                                .size(theme.fonts.small_size),
                        );
                    } else {
                        for session in sessions {
                            ui.label(
                                RichText::new(session_line(session))
                                    .color(theme.colors.text)
                                    .size(theme.fonts.small_size),
                            );
                        }
                        if let Some(note) = sessions_footer(sessions.len(), sessions_total) {
                            ui.label(
                                RichText::new(note)
                                    .color(theme.colors.muted_text)
                                    .size(theme.fonts.small_size),
                            );
                        }
                    }
                    if let Some(started) = playing_since {
                        let elapsed = (ezf_core::now_unix() - started).max(0);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "Playing now  ·  {}",
                                playtime_text(elapsed.max(1))
                            ))
                            .color(theme.colors.accent)
                            .size(theme.fonts.body_size),
                        );
                    }

                    if meta.is_none() {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("No metadata yet. Use Refresh metadata.")
                                .color(theme.colors.muted_text)
                                .size(theme.fonts.small_size),
                        );
                    }
                    if missing_file(&entry.prefs.custom_cover) {
                        ui.label(
                            RichText::new("Custom cover file is missing. The cover falls back to the scraped image.")
                                .color(theme.colors.focus_ring)
                                .size(theme.fonts.small_size),
                        );
                    }
                    if missing_file(&entry.prefs.custom_background) {
                        ui.label(
                            RichText::new("Custom background file is missing. The background falls back to scraped art or the theme.")
                                .color(theme.colors.focus_ring)
                                .size(theme.fonts.small_size),
                        );
                    }
                    if missing_file(&meta.and_then(|m| m.cover_url.clone())) {
                        ui.label(
                            RichText::new("Scraped cover file is missing. The game shows no cover.")
                                .color(theme.colors.focus_ring)
                                .size(theme.fonts.small_size),
                        );
                    }
                });
            });

            if !artworks.is_empty() {
                ui.add_space(12.0);
                ui.label(
                    RichText::new("Gallery")
                        .color(theme.colors.text)
                        .size(theme.fonts.title_size)
                        .strong(),
                );
                let len = artworks.len();
                let index = state.gallery_index.min(len - 1);
                let path = &artworks[index];
                let texture = images.frame(ui.ctx(), path, true);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(560.0, 220.0), Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, theme.corner_radius(), theme.colors.panel);
                if let Some(texture) = texture {
                    let size = texture.resolution_vec2();
                    let scale = (rect.width() / size.x.max(1.0))
                        .min(rect.height() / size.y.max(1.0));
                    let fit = egui::Rect::from_center_size(rect.center(), size * scale);
                    painter.image(
                        texture.id(),
                        fit,
                        widgets::full_uv(),
                        egui::Color32::WHITE,
                    );
                } else if images.is_failed(path) {
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Could not load this file.",
                        egui::FontId::new(theme.fonts.body_size, theme.font_family()),
                        theme.colors.focus_ring,
                    );
                }
                if let Some(badge) = crate::images::media_badge(path) {
                    draw_media_badge(painter, rect, badge, theme);
                }
                ui.horizontal(|ui| {
                    let prev = widgets::button(ui, theme, "◀ Previous art");
                    if widgets::is_accepted(ui, &prev) {
                        state.gallery_index = gallery_step(index, len, -1);
                    }
                    let art_label = match crate::images::media_badge(path) {
                        Some(badge) => format!("Art {} of {}  ·  {badge}", index + 1, len),
                        None => format!("Art {} of {}", index + 1, len),
                    };
                    ui.label(
                        RichText::new(art_label)
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                    let next = widgets::button(ui, theme, "Next art ▶");
                    if widgets::is_accepted(ui, &next) {
                        state.gallery_index = gallery_step(index, len, 1);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for (n, _art) in artworks.iter().enumerate() {
                        let label = if n == index {
                            format!("[{}]", n + 1)
                        } else {
                            format!("{}", n + 1)
                        };
                        let button = widgets::button(ui, theme, &label);
                        if widgets::is_accepted(ui, &button) {
                            state.gallery_index = n;
                        }
                        ui.add_space(4.0);
                    }
                });
            }

            ui.add_space(14.0);

            let pending = state.pending_focus.take();
            let mut changed_interest: Option<u8> = None;
            EguiPad::group(ui, "details_actions", |ui| {
                // Stars sit on their own row: left/right change the value,
                // down moves to the action buttons.
                ui.horizontal(|ui| {
                    let stars_resp = star_widget(ui, theme, entry.prefs.interest);
                    if pending == Some("stars") {
                        stars_resp.request_focus();
                    }
                    if widgets::has_focus(ui, &stars_resp) {
                        // Take (consume) left/right so the focus system does
                        // not move away from the stars widget.
                        let delta = ui.input_mut(|i| {
                            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                                1
                            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                                -1
                            } else {
                                0
                            }
                        });
                        if delta != 0 {
                            let next = (entry.prefs.interest as i32 + delta).clamp(0, 5) as u8;
                            if next != entry.prefs.interest {
                                changed_interest = Some(next);
                            }
                        }
                    }
                });

                ui.add_space(8.0);
                ui.label(
                    RichText::new("Status")
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                );
                ui.horizontal_wrapped(|ui| {
                    for status in GameStatus::ALL {
                        let active = entry.prefs.status == status;
                        let label = if active {
                            format!("● {}", status.label())
                        } else {
                            status.label().to_string()
                        };
                        let id = Id::unique(("ezf_details_status", status.as_str()));
                        let response = widgets::nav_button(ui, theme, id, &label, None, active);
                        if widgets::is_accepted(ui, &response) && !active {
                            effects.push(LibraryEffect::SetStatus { game_id, status });
                        }
                        ui.add_space(4.0);
                    }
                });

                ui.add_space(8.0);
                ui.label(
                    RichText::new("Tags")
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                );
                if tags.is_empty() {
                    ui.label(
                        RichText::new("No tags yet.")
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for tag in tags {
                            let on = game_tag_ids.contains(&tag.id);
                            let label = if on {
                                format!("✓ {}", tag.name)
                            } else {
                                format!("+ {}", tag.name)
                            };
                            let id = Id::unique(("ezf_details_tag", tag.id));
                            let response = widgets::nav_button(ui, theme, id, &label, None, on);
                            if widgets::is_accepted(ui, &response) {
                                if on {
                                    effects.push(LibraryEffect::RemoveTag {
                                        game_id,
                                        tag_id: tag.id,
                                    });
                                } else {
                                    effects.push(LibraryEffect::AddTag {
                                        game_id,
                                        name: tag.name.clone(),
                                    });
                                }
                            }
                            ui.add_space(4.0);
                        }
                    });
                }
                let new_tag = widgets::button(ui, theme, "+ New tag...");
                if widgets::is_accepted(ui, &new_tag) {
                    effects.push(LibraryEffect::NewTag);
                }
                if let Some(error) = state.tag_error.clone() {
                    ui.label(
                        RichText::new(error)
                            .color(theme.colors.focus_ring)
                            .size(theme.fonts.small_size),
                    );
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new("Notes")
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                );
                let mut save_notes = false;
                ui.horizontal(|ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut state.notes_draft)
                            .id(osk::field_id(TextTarget::GameNotes))
                            .hint_text("Notes about this game (up to 500 characters)")
                            .desired_width(460.0),
                    );
                    osk::keyboard_hint(ui, theme);
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        save_notes = true;
                    }
                });
                if state.notes_draft.chars().count() > 500 {
                    state.notes_draft = state.notes_draft.chars().take(500).collect();
                }
                ui.horizontal_wrapped(|ui| {
                    let save = widgets::button(ui, theme, "Save notes");
                    if widgets::is_accepted(ui, &save) {
                        save_notes = true;
                    }
                    ui.label(
                        RichText::new(format!(
                            "{}/500",
                            state.notes_draft.chars().count()
                        ))
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                    );
                });
                if save_notes {
                    effects.push(LibraryEffect::SetNotes {
                        game_id,
                        notes: state.notes_draft.clone(),
                    });
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    widgets::pad_glyph(ui, theme, "A");
                    ui.label(
                        RichText::new("Accept / hold on a tile for quick menu")
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                    ui.add_space(8.0);
                    widgets::pad_glyph(ui, theme, "B");
                    ui.label(
                        RichText::new("Back")
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                    ui.add_space(8.0);
                    widgets::pad_glyph(ui, theme, "LB");
                    widgets::pad_glyph(ui, theme, "RB");
                    ui.label(
                        RichText::new("Switch view")
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let launch = widgets::button(ui, theme, "Launch");
                    if pending == Some("launch") {
                        launch.request_focus();
                    }
                    if widgets::is_accepted(ui, &launch) {
                        effects.push(LibraryEffect::Launch(game_id));
                    }

                    let favorite_label = if entry.prefs.favorite {
                        "♥ Favorite"
                    } else {
                        "♡ Add favorite"
                    };
                    let favorite = widgets::button(ui, theme, favorite_label);
                    if pending == Some("favorite") {
                        favorite.request_focus();
                    }
                    if widgets::is_accepted(ui, &favorite) {
                        effects.push(LibraryEffect::SetFavorite {
                            game_id,
                            favorite: !entry.prefs.favorite,
                        });
                    }

                    let play_next = if in_play_next {
                        widgets::button(ui, theme, "Remove from Play next")
                    } else {
                        widgets::button(ui, theme, "Add to Play next")
                    };
                    if pending == Some("play_next") {
                        play_next.request_focus();
                    }
                    if widgets::is_accepted(ui, &play_next) {
                        effects.push(LibraryEffect::TogglePlayNext(game_id));
                    }

                    let refresh = widgets::button(ui, theme, "Refresh metadata");
                    if pending == Some("refresh") {
                        refresh.request_focus();
                    }
                    if widgets::is_accepted(ui, &refresh) {
                        effects.push(LibraryEffect::RefreshOne(game_id));
                    }

                    let fix = widgets::button(ui, theme, "Fix match");
                    if pending == Some("fixmatch") {
                        fix.request_focus();
                    }
                    if widgets::is_accepted(ui, &fix) {
                        effects.push(LibraryEffect::OpenFixMatch(game_id));
                    }

                    if let Some(url) = meta.and_then(|m| m.video_url.clone()) {
                        let trailer = widgets::button(ui, theme, "Watch trailer");
                        if pending == Some("trailer") {
                            trailer.request_focus();
                        }
                        if widgets::is_accepted(ui, &trailer) {
                            effects.push(LibraryEffect::OpenUrl {
                                game_id,
                                url,
                            });
                        }
                    }

                    let hide_label = if game.hidden { "Unhide" } else { "Hide" };
                    let hide = widgets::button(ui, theme, hide_label);
                    if pending == Some("hide") {
                        hide.request_focus();
                    }
                    if widgets::is_accepted(ui, &hide) {
                        effects.push(LibraryEffect::SetHidden {
                            game_id,
                            hidden: !game.hidden,
                        });
                    }
                });

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let choose_cover = widgets::button(ui, theme, "Choose cover");
                    if pending == Some("cover") {
                        choose_cover.request_focus();
                    }
                    if widgets::is_accepted(ui, &choose_cover) {
                        effects.push(LibraryEffect::OpenArtPicker {
                            game_id,
                            background: false,
                        });
                    }

                    let choose_bg = widgets::button(ui, theme, "Choose background");
                    if pending == Some("background") {
                        choose_bg.request_focus();
                    }
                    if widgets::is_accepted(ui, &choose_bg) {
                        effects.push(LibraryEffect::OpenArtPicker {
                            game_id,
                            background: true,
                        });
                    }

                    if entry.prefs.custom_cover.is_some() {
                        let clear = widgets::button(ui, theme, "Clear cover");
                        if widgets::is_accepted(ui, &clear) {
                            effects.push(LibraryEffect::ClearArt {
                                game_id,
                                background: false,
                            });
                        }
                    }
                    if entry.prefs.custom_background.is_some() {
                        let clear = widgets::button(ui, theme, "Clear background");
                        if widgets::is_accepted(ui, &clear) {
                            effects.push(LibraryEffect::ClearArt {
                                game_id,
                                background: true,
                            });
                        }
                    }

                    let back = widgets::button(ui, theme, "Back");
                    if pending == Some("back") {
                        back.request_focus();
                    }
                    if widgets::is_accepted(ui, &back) {
                        effects.push(LibraryEffect::CloseOverlay);
                    }
                });

                ui.add_space(8.0);
                let default_name = default_profile
                    .and_then(|id| profiles.iter().find(|p| p.id == id))
                    .or_else(|| profiles.iter().find(|p| p.builtin))
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| "Keyboard and mouse".into());
                let profile_name = entry
                    .prefs
                    .bridge_profile_id
                    .and_then(|id| profiles.iter().find(|p| p.id == id))
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| format!("Default ({default_name})"));
                ui.horizontal_wrapped(|ui| {
                    let profile_button =
                        widgets::button(ui, theme, &format!("Bridge profile: {profile_name}"));
                    if pending == Some("bridge_profile") {
                        profile_button.request_focus();
                    }
                    if widgets::is_accepted(ui, &profile_button) {
                        let mut options: Vec<Option<i64>> = vec![None];
                        options.extend(profiles.iter().map(|p| Some(p.id)));
                        let index = options
                            .iter()
                            .position(|o| *o == entry.prefs.bridge_profile_id)
                            .unwrap_or(0);
                        let next = options[(index + 1) % options.len()];
                        effects.push(LibraryEffect::SetGameBridge {
                            game_id,
                            profile_id: next,
                            mode: entry.prefs.bridge_mode,
                        });
                    }
                    let mode_button = widgets::button(
                        ui,
                        theme,
                        &format!("Bridge: {}", entry.prefs.bridge_mode.label()),
                    );
                    if pending == Some("bridge_mode") {
                        mode_button.request_focus();
                    }
                    if widgets::is_accepted(ui, &mode_button) {
                        let next = entry.prefs.bridge_mode.cycle_next(1);
                        effects.push(LibraryEffect::SetGameBridge {
                            game_id,
                            profile_id: entry.prefs.bridge_profile_id,
                            mode: next,
                        });
                    }
                });

                ui.add_space(8.0);
                ui.label(
                    RichText::new("Add to collection")
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                );
                let manual_collections: Vec<&Collection> =
                    collections.iter().filter(|c| c.rules.is_none()).collect();
                if manual_collections.is_empty() {
                    ui.label(
                        RichText::new("No collections yet. Create one with + New collection in the library sidebar.")
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for collection in &manual_collections {
                            let contains = game_collections.contains(&collection.id);
                            let label = if contains {
                                format!("✓ {}", collection.name)
                            } else {
                                format!("+ {}", collection.name)
                            };
                            let button = widgets::button(ui, theme, &label);
                            if widgets::is_accepted(ui, &button) {
                                if contains {
                                    effects.push(LibraryEffect::RemoveFromCollection {
                                        collection_id: collection.id,
                                        game_id,
                                    });
                                } else {
                                    effects.push(LibraryEffect::AddToCollection {
                                        collection_id: collection.id,
                                        game_id,
                                    });
                                }
                            }
                            ui.add_space(8.0);
                        }
                    });
                }
                if collections.iter().any(|c| c.rules.is_some()) {
                    ui.label(
                        RichText::new("Smart collections add games by their rules.")
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                }

                ui.add_space(12.0);
                ui.label(
                    RichText::new("Launch options")
                        .color(theme.colors.text)
                        .size(theme.fonts.title_size)
                        .strong(),
                );
                ui.horizontal(|ui| {
                    ui.label("Arguments");
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut state.launch_args)
                            .id(osk::field_id(TextTarget::LaunchArgs))
                            .hint_text("For example: -windowed")
                            .desired_width(360.0),
                    );
                    osk::keyboard_hint(ui, theme);
                    if pending == Some("launch_args") {
                        response.request_focus();
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "Working folder: {}",
                        if state.launch_work_dir.trim().is_empty() {
                            "(game folder)"
                        } else {
                            state.launch_work_dir.as_str()
                        }
                    ));
                    let choose = widgets::button(ui, theme, "Choose working folder...");
                    if pending == Some("work_dir") {
                        choose.request_focus();
                    }
                    if widgets::is_accepted(ui, &choose) {
                        state.work_dir_picker = Some(FolderPickerState::open());
                    }
                    if !state.launch_work_dir.trim().is_empty() {
                        let clear = widgets::button(ui, theme, "Clear folder");
                        if widgets::is_accepted(ui, &clear) {
                            state.launch_work_dir.clear();
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let admin_label = if state.launch_run_as_admin {
                        "Run as administrator: On"
                    } else {
                        "Run as administrator: Off"
                    };
                    let admin = widgets::button(ui, theme, admin_label);
                    if pending == Some("run_admin") {
                        admin.request_focus();
                    }
                    if widgets::is_accepted(ui, &admin) {
                        state.launch_run_as_admin = !state.launch_run_as_admin;
                    }
                    let save = widgets::button(ui, theme, "Save launch options");
                    if pending == Some("save_launch") {
                        save.request_focus();
                    }
                    if widgets::is_accepted(ui, &save) {
                        effects.push(LibraryEffect::SaveLaunchOptions {
                            options: LaunchOptions {
                                game_id,
                                args: state.launch_args.trim().to_string(),
                                work_dir: state.launch_work_dir.trim().to_string(),
                                run_as_admin: state.launch_run_as_admin,
                            },
                        });
                    }
                });
                ui.label(
                    RichText::new("Extra arguments, working folder, and Run as administrator apply to direct exe games. A refused UAC prompt shows an error.")
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                );
            });
            if let Some(interest) = changed_interest {
                effects.push(LibraryEffect::SetInterest { game_id, interest });
            }

            let related = more_like_this(entries, game_id);
            if !related.is_empty() {
                ui.add_space(14.0);
                ui.label(
                    RichText::new("More like this")
                        .color(theme.colors.text)
                        .size(theme.fonts.title_size)
                        .strong(),
                );
                EguiPad::group(ui, "details_more_like", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for index in related.into_iter().take(8) {
                            let other = &entries[index];
                            let cover = cover_path(other);
                            let texture = cover
                                .as_deref()
                                .and_then(|p| images.frame(ui.ctx(), p, false));
                            let id = Id::unique(("ezf_more_like", other.game.id));
                            let response = widgets::shelf_tile(
                                ui,
                                theme,
                                id,
                                &other.game.title,
                                texture.as_ref(),
                                other.prefs.favorite,
                            );
                            if widgets::is_accepted(ui, &response) {
                                effects.push(LibraryEffect::OpenDetails(other.game.id));
                            }
                            ui.add_space(8.0);
                        }
                    });
                });
            }
        });
}

/// Local calendar date for a Unix time as `YYYY-MM-DD`. Falls back to the
/// UTC date when the system does not answer.
pub fn format_local_date(unix: i64) -> String {
    #[cfg(windows)]
    {
        if let Some((y, m, d)) = windows_local_ymd(unix) {
            return format!("{y:04}-{m:02}-{d:02}");
        }
    }
    ezf_core::meta::igdb::format_date(unix)
}

#[cfg(windows)]
fn windows_local_ymd(unix: i64) -> Option<(u16, u16, u16)> {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    unsafe extern "system" {
        fn FileTimeToSystemTime(ft: *const FileTime, st: *mut SystemTime) -> i32;
        fn SystemTimeToTzSpecificLocalTime(
            tz: *const core::ffi::c_void,
            utc: *const SystemTime,
            local: *mut SystemTime,
        ) -> i32;
    }
    // 100-nanosecond ticks since 1601-01-01.
    let ticks = (i128::from(unix) + 11_644_473_600) * 10_000_000;
    if ticks < 0 || ticks > i128::from(u64::MAX) {
        return None;
    }
    let ticks = ticks as u64;
    let ft = FileTime {
        low: (ticks & 0xFFFF_FFFF) as u32,
        high: (ticks >> 32) as u32,
    };
    let mut utc = SystemTime::default();
    let mut local = SystemTime::default();
    let ok = unsafe {
        FileTimeToSystemTime(&ft, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(core::ptr::null(), &utc, &mut local) != 0
    };
    if ok {
        Some((local.year, local.month, local.day))
    } else {
        None
    }
}

/// One play history line: local date and play time, for example
/// `2026-12-24 · 1 h 12 min`.
pub fn session_line(session: &PlaySession) -> String {
    format!(
        "{} · {}",
        format_local_date(session.started_at),
        playtime_text(session.duration_secs)
    )
}

/// Footer note under the play history when more sessions exist.
pub fn sessions_footer(shown: usize, total: usize) -> Option<String> {
    if total > shown {
        Some(format!("Showing {shown} of {total} sessions."))
    } else {
        None
    }
}

/// Player counts line with source and fetch date. It shows live player
/// counts only; the IGDB rating count has its own fact line.
pub fn players_line(entry: &GameEntry) -> String {
    let Some(meta) = &entry.metadata else {
        return "no data yet".into();
    };
    let mut parts: Vec<String> = Vec::new();
    if let Some(current) = meta.player_current {
        parts.push(format!("{current} playing now"));
    }
    if let Some(peak) = meta.player_peak {
        parts.push(format!("{peak} all-time peak"));
    }
    if parts.is_empty() {
        return "no data yet".into();
    }
    let mut text = parts.join(", ");
    let source = meta.player_source.as_deref().unwrap_or("");
    if !source.is_empty() {
        text.push_str(&format!(" ({source}"));
        if let Some(at) = meta.players_fetched_at {
            text.push_str(&format!(", fetched {}", format_date(at)));
        }
        text.push(')');
    } else if let Some(at) = meta.players_fetched_at {
        text.push_str(&format!(" (fetched {})", format_date(at)));
    }
    text
}

/// IGDB rating fact for the details screen. With no numeric score the
/// rating count shows by itself under "IGDB ratings".
pub fn igdb_rating_fact(meta: &Metadata) -> Option<(&'static str, String)> {
    match (meta.rating, meta.rating_count) {
        (Some(rating), Some(count)) => Some((
            "IGDB rating",
            format!("{rating:.0} / 100  ·  {count} IGDB ratings"),
        )),
        (Some(rating), None) => Some(("IGDB rating", format!("{rating:.0} / 100"))),
        (None, Some(count)) => Some(("IGDB ratings", count.to_string())),
        (None, None) => None,
    }
}

/// Focusable interest stars widget (0..=5).
fn star_widget(ui: &mut egui::Ui, theme: &Theme, interest: u8) -> egui::Response {
    let label = format!("Interest: {}", stars_text(interest));
    let font = egui::FontId::new(theme.fonts.title_size, theme.font_family());
    let text_size = ui
        .painter()
        .layout_no_wrap(label.clone(), font.clone(), theme.colors.text)
        .size();
    let size = Vec2::new((text_size.x + 40.0).max(260.0), text_size.y + 18.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let focused = widgets::has_focus(ui, &response);
    let fill = if focused {
        theme.colors.selection_fill
    } else {
        theme.colors.panel
    };
    let stroke = if focused {
        egui::Stroke::new(2.5, theme.colors.focus_ring)
    } else {
        egui::Stroke::new(1.0, theme.colors.muted_text.gamma_multiply(0.45))
    };
    let painter = ui.painter();
    painter.rect(rect, theme.corner_radius(), fill, stroke, egui::StrokeKind::Inside);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        theme.colors.text,
    );
    if response.clicked() {
        response.request_focus();
    }
    response
}

// ---------------------------------------------------------------------------
// File picker
// ---------------------------------------------------------------------------

/// One row in the file picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerEntry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
}

/// Art files the picker accepts: still images, GIF loops, and MP4 videos.
pub fn is_media_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || is_animated_path(name)
}

/// Draw a small theme-colored GIF / MP4 badge in the top-left corner of a
/// media rectangle.
fn draw_media_badge(
    painter: &egui::Painter,
    rect: egui::Rect,
    badge: &str,
    theme: &Theme,
) {
    let font = egui::FontId::new(theme.fonts.small_size * 0.9, theme.font_family());
    let text_color = widgets::mix(theme.colors.live, theme.colors.text, 0.45);
    let galley = painter.layout_no_wrap(badge.to_owned(), font, text_color);
    let size = galley.size() + Vec2::new(12.0, 6.0);
    let badge_rect = egui::Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), size);
    painter.rect(
        badge_rect,
        egui::CornerRadius::same(4),
        widgets::with_alpha(theme.colors.app_background, 220),
        egui::Stroke::new(1.0, widgets::with_alpha(theme.colors.live, 170)),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        badge_rect.min + Vec2::new(6.0, 3.0),
        galley,
        text_color,
    );
}

/// First existing animated (GIF or MP4) file for the little gameplay preview
/// window on details: custom background, scraped background, header, then
/// gallery art.
pub fn preview_media(entry: &GameEntry) -> Option<String> {
    let mut candidates: Vec<&str> = Vec::new();
    if let Some(path) = &entry.prefs.custom_background {
        candidates.push(path);
    }
    if let Some(meta) = &entry.metadata {
        if let Some(path) = &meta.background_url {
            candidates.push(path);
        }
        if let Some(path) = &meta.header_url {
            candidates.push(path);
        }
        for path in &meta.artworks {
            candidates.push(path);
        }
    }
    candidates
        .into_iter()
        .find(|path| is_animated_path(path) && Path::new(path).is_file())
        .map(str::to_string)
}

/// Preview media including auto-detected files in the game install folder.
/// Manual and scraped animated art wins over local folder media.
pub fn preview_media_with(entry: &GameEntry, images: &mut ImageLoader) -> Option<String> {
    preview_media(entry).or_else(|| images.local_media_preview(entry))
}

fn entry_key(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

/// Where the picker opens: the user's Pictures folder when it exists.
pub fn start_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let pictures = PathBuf::from(&profile).join("Pictures");
        if pictures.is_dir() {
            return pictures;
        }
        let home = PathBuf::from(&profile);
        if home.is_dir() {
            return home;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("C:\\"))
}

/// Rows for a folder: ".." and other drives at a drive root, then folders,
/// then image files. Sorted so the list is stable.
pub fn entries_for(dir: &Path) -> Vec<PickerEntry> {
    let mut parents: Vec<PickerEntry> = Vec::new();
    let mut dirs: Vec<PickerEntry> = Vec::new();
    let mut files: Vec<PickerEntry> = Vec::new();
    if let Some(parent) = dir.parent() {
        parents.push(PickerEntry {
            path: parent.to_path_buf(),
            name: "..".into(),
            is_dir: true,
        });
    } else {
        // At a drive root: offer the other fixed drives.
        let current = entry_key(dir).to_ascii_lowercase();
        for drive in ezf_core::scan::loose::fixed_drives() {
            if drive.to_ascii_lowercase() != current {
                parents.push(PickerEntry {
                    path: PathBuf::from(&drive),
                    name: drive,
                    is_dir: true,
                });
            }
        }
    }
    if let Ok(read) = std::fs::read_dir(dir) {
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                dirs.push(PickerEntry {
                    path,
                    name,
                    is_dir: true,
                });
            } else if kind.is_file() && is_media_file(&name) {
                files.push(PickerEntry {
                    path,
                    name,
                    is_dir: false,
                });
            }
        }
    }
    let by_name = |a: &PickerEntry, b: &PickerEntry| a.name.to_lowercase().cmp(&b.name.to_lowercase());
    dirs.sort_by(by_name);
    files.sort_by(by_name);
    let mut out = parents;
    out.extend(dirs);
    out.extend(files);
    out
}

/// File picker state for a custom cover or background.
#[derive(Debug, Clone)]
pub struct PickerState {
    pub game_id: i64,
    /// True when picking a background, false for a cover.
    pub background: bool,
    pub dir: PathBuf,
    pub entries: Vec<PickerEntry>,
    pub pending_focus: Option<String>,
    pub focused: Option<String>,
}

impl PickerState {
    pub fn open(game_id: i64, background: bool) -> Self {
        let dir = start_dir();
        let entries = entries_for(&dir);
        let pending_focus = entries.first().map(|e| entry_key(&e.path));
        Self {
            game_id,
            background,
            dir,
            entries,
            pending_focus,
            focused: None,
        }
    }

    /// Move to another folder and list its rows.
    pub fn set_dir(&mut self, dir: PathBuf) {
        self.entries = entries_for(&dir);
        self.dir = dir;
        self.focused = None;
        self.pending_focus = self.entries.first().map(|e| entry_key(&e.path));
    }
}

/// Draw the file picker for `title` (the game title).
pub fn draw_picker(
    ui: &mut egui::Ui,
    theme: &Theme,
    title: &str,
    state: &mut PickerState,
    images: &mut ImageLoader,
    effects: &mut Vec<LibraryEffect>,
) {
    let kind = if state.background { "background" } else { "cover" };
    ui.heading(format!("Choose {kind}"));
    ui.label(
        RichText::new(format!("{title}  ·  {}", state.dir.display()))
            .color(theme.colors.muted_text)
            .size(theme.fonts.small_size),
    );
    ui.label(
        RichText::new("Folders, PNG / JPEG images, GIF loops, and MP4 videos. Enter opens a folder or picks a file.")
            .color(theme.colors.muted_text)
            .size(theme.fonts.small_size),
    );
    ui.add_space(8.0);

    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            let list_height = (ui.available_height() - 70.0).max(160.0);
            let pending = state.pending_focus.take();
            let mut focused = state.focused.clone();
            let mut open_dir: Option<PathBuf> = None;
            egui::ScrollArea::vertical()
                .id_salt("picker_list")
                .max_height(list_height)
                .max_width(560.0)
                .show(ui, |ui| {
                    EguiPad::group(ui, "picker_rows", |ui| {
                        for entry in &state.entries {
                            let key = entry_key(&entry.path);
                            let id = Id::unique(("ezf_picker_row", &key));
                            let detail = if entry.is_dir { "folder" } else { "image" };
                            let response = widgets::list_row(
                                ui,
                                theme,
                                id,
                                &entry.name,
                                detail,
                                None,
                            );
                            if pending.as_deref() == Some(key.as_str()) {
                                response.request_focus();
                                response.scroll_to_me(Some(egui::Align::Center));
                            }
                            if widgets::has_focus(ui, &response) {
                                focused = Some(key.clone());
                            }
                            if widgets::is_accepted(ui, &response) {
                                if entry.is_dir {
                                    open_dir = Some(entry.path.clone());
                                } else {
                                    effects.push(LibraryEffect::ArtPicked {
                                        game_id: state.game_id,
                                        background: state.background,
                                        path: key.clone(),
                                    });
                                }
                            }
                            ui.add_space(6.0);
                        }
                    });
                });
            state.focused = focused;
            if let Some(dir) = open_dir {
                state.set_dir(dir);
            }
        });

        ui.add_space(16.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new("Preview")
                    .color(theme.colors.muted_text)
                    .size(theme.fonts.small_size),
            );
            let size = Vec2::new(380.0, 280.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, theme.corner_radius(), theme.colors.panel);
            let focused_is_image = state
                .focused
                .as_ref()
                .and_then(|key| state.entries.iter().find(|e| entry_key(&e.path) == *key))
                .filter(|e| !e.is_dir)
                .map(|e| entry_key(&e.path));
            if let Some(path) = &focused_is_image {
                if let Some(texture) = images.frame(ui.ctx(), path, true) {
                    if let Some(fit) = contain_rect(rect, texture.resolution_vec2()) {
                        painter.image(
                            texture.id(),
                            fit,
                            widgets::full_uv(),
                            egui::Color32::WHITE,
                        );
                    }
                    if let Some(badge) = crate::images::media_badge(path) {
                        draw_media_badge(painter, rect, badge, theme);
                    }
                } else {
                    let failed = images.is_failed(path);
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        if failed {
                            "Could not load this file."
                        } else {
                            "Loading..."
                        },
                        egui::FontId::new(theme.fonts.body_size, theme.font_family()),
                        if failed {
                            theme.colors.focus_ring
                        } else {
                            theme.colors.muted_text
                        },
                    );
                }
            } else {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Pick an image to preview",
                    egui::FontId::new(theme.fonts.body_size, theme.font_family()),
                    theme.colors.muted_text,
                );
            }
            if let Some(key) = &state.focused {
                if focused_is_image.is_some() {
                    ui.label(
                        RichText::new(key)
                            .color(theme.colors.muted_text)
                            .size(theme.fonts.small_size),
                    );
                }
            }
        });
    });
}

fn contain_rect(area: egui::Rect, size: Vec2) -> Option<egui::Rect> {
    if size.x <= 0.0 || size.y <= 0.0 {
        return None;
    }
    let scale = (area.width() / size.x).min(area.height() / size.y);
    Some(egui::Rect::from_center_size(area.center(), size * scale))
}

// ---------------------------------------------------------------------------
// Fix match (IGDB search)
// ---------------------------------------------------------------------------

/// State of the "Fix match" screen.
#[derive(Debug, Clone)]
pub struct FixMatchState {
    pub game_id: i64,
    pub title: String,
    pub query: String,
    pub results: Vec<IgdbGame>,
    pub status: String,
    pub searching: bool,
    pub has_credentials: bool,
    /// Widget to focus at the next draw: "query", "search", "result".
    pub pending_focus: Option<&'static str>,
}

impl FixMatchState {
    pub fn open(game_id: i64, title: &str, has_credentials: bool) -> Self {
        Self {
            game_id,
            title: title.to_string(),
            query: title.to_string(),
            results: Vec::new(),
            status: if has_credentials {
                "Press Search to look on IGDB.".into()
            } else {
                "IGDB credentials are not set yet. Add them in Settings.".into()
            },
            searching: false,
            has_credentials,
            pending_focus: Some("query"),
        }
    }
}

/// Draw the IGDB search screen for "Fix match".
pub fn draw_fix_match(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut FixMatchState,
    effects: &mut Vec<LibraryEffect>,
) {
    ui.heading("Fix match");
    ui.label(
        RichText::new(format!("Game: {}", state.title))
            .color(theme.colors.muted_text)
            .size(theme.fonts.small_size),
    );
    ui.add_space(8.0);

    let pending = state.pending_focus.take();
    let mut start_search = false;
    EguiPad::group(ui, "fix_search", |ui| {
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut state.query)
                    .id(osk::field_id(TextTarget::FixSearch))
                    .hint_text("IGDB title")
                    .desired_width(360.0),
            );
            osk::keyboard_hint(ui, theme);
            if pending == Some("query") {
                response.request_focus();
            }
            if response.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && !state.query.trim().is_empty()
            {
                start_search = true;
            }
            ui.add_space(8.0);
            let button = widgets::button(ui, theme, "Search");
            if pending == Some("search") {
                button.request_focus();
            }
            if widgets::is_accepted(ui, &button) && !state.query.trim().is_empty() {
                start_search = true;
            }
        });
    });
    if start_search && state.has_credentials && !state.searching {
        state.searching = true;
        state.status = "Searching IGDB...".into();
        state.results.clear();
        effects.push(LibraryEffect::SearchIgdb(state.query.clone()));
    }

    ui.add_space(6.0);
    ui.label(
        RichText::new(&state.status)
            .color(theme.colors.muted_text)
            .size(theme.fonts.small_size),
    );
    ui.add_space(6.0);

    let scroll_height = (ui.available_height() - 120.0).max(120.0);
    let mut picked: Option<i64> = None;
    let pending_result = pending == Some("result");
    let mut first_result = pending_result;
    egui::ScrollArea::vertical()
        .id_salt("fix_results")
        .max_height(scroll_height)
        .show(ui, |ui| {
            EguiPad::group(ui, "fix_results_list", |ui| {
                for game in &state.results {
                    let id = Id::unique(("ezf_fix_row", game.id));
                    let detail = game
                        .release_date
                        .clone()
                        .unwrap_or_else(|| "no date".into());
                    let response = widgets::list_row(ui, theme, id, &game.name, &detail, None);
                    if first_result {
                        response.request_focus();
                        response.scroll_to_me(Some(egui::Align::Center));
                        first_result = false;
                    }
                    if widgets::is_accepted(ui, &response) {
                        picked = Some(game.id);
                    }
                    ui.add_space(6.0);
                }
            });
        });
    if let Some(igdb_id) = picked {
        effects.push(LibraryEffect::FixMatch {
            game_id: state.game_id,
            igdb_id,
        });
    }

    ui.add_space(6.0);
    EguiPad::group(ui, "fix_back", |ui| {
        let back = widgets::button(ui, theme, "Back");
        if pending == Some("back") {
            back.request_focus();
        }
        if widgets::is_accepted(ui, &back) {
            effects.push(LibraryEffect::CloseOverlay);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn art_filter_accepts_stills_gifs_and_mp4_videos() {
        assert!(is_media_file("cover.PNG"));
        assert!(is_media_file("art.jpg"));
        assert!(is_media_file("art.jpeg"));
        assert!(is_media_file("anim.gif"));
        assert!(is_media_file("clip.MP4"));
        assert!(is_media_file("clip.m4v"));
        assert!(!is_media_file("game.exe"));
        assert!(!is_media_file("notes.txt"));
    }

    #[test]
    fn preview_media_prefers_animated_background_then_artwork() {
        let fixture = "../ezf-core/tests/fixtures/meta/tiny.png";
        let mut entry = GameEntry {
            game: ezf_core::model::Game::new(ezf_core::model::Source::Loose, "x", "X"),
            metadata: Some(Metadata {
                background_url: Some(fixture.into()),
                artworks: vec!["Z:/missing.gif".into()],
                ..Default::default()
            }),
            prefs: ezf_core::model::UserPrefs::default_for(0),
            launch_options: Default::default(),
        };
        // A still background is not a preview video.
        assert_eq!(preview_media(&entry), None);
        entry.prefs.custom_background = Some("Z:/missing.mp4".into());
        assert_eq!(preview_media(&entry), None, "missing files are skipped");
        entry.metadata.as_mut().unwrap().header_url = Some(fixture.into());
        assert_eq!(preview_media(&entry), None, "still header is not a preview");
        entry.prefs.custom_background = Some(fixture.into());
        assert_eq!(preview_media(&entry), None, "still custom background is not a preview");
    }

    #[test]
    fn picker_lists_parent_folders_and_images_only() {
        let root = std::env::temp_dir().join(format!("ezf_picker_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let sub = root.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join("b.jpg"), b"x").unwrap();
        std::fs::write(root.join("a.PNG"), b"x").unwrap();
        std::fs::write(root.join("game.exe"), b"x").unwrap();
        std::fs::write(root.join("notes.txt"), b"x").unwrap();
        let items = entries_for(&root);
        let names: Vec<&str> = items.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["..", "sub", "a.PNG", "b.jpg"]);
        assert!(items[0].is_dir && items[1].is_dir);
        assert!(items[0].path == root.parent().unwrap());
        assert!(!items[2].is_dir);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn gallery_index_wraps_and_empty_stays_at_zero() {
        assert_eq!(gallery_step(0, 3, 1), 1);
        assert_eq!(gallery_step(2, 3, 1), 0);
        assert_eq!(gallery_step(0, 3, -1), 2);
        assert_eq!(gallery_step(0, 0, 1), 0);
        let meta = ezf_core::model::Metadata {
            artworks: vec!["a".into(), "b".into()],
            ..Default::default()
        };
        assert_eq!(gallery_len(Some(&meta)), 2);
        assert_eq!(gallery_len(None), 0);
    }

    #[test]
    fn igdb_rating_fact_shows_count_without_a_score() {
        let meta = Metadata {
            rating: Some(88.0),
            rating_count: Some(2000),
            ..Default::default()
        };
        assert_eq!(
            igdb_rating_fact(&meta),
            Some(("IGDB rating", "88 / 100  ·  2000 IGDB ratings".into()))
        );
        let meta = Metadata {
            rating: Some(80.0),
            ..Default::default()
        };
        assert_eq!(igdb_rating_fact(&meta), Some(("IGDB rating", "80 / 100".into())));
        let meta = Metadata {
            rating_count: Some(19),
            ..Default::default()
        };
        assert_eq!(igdb_rating_fact(&meta), Some(("IGDB ratings", "19".into())));
        assert_eq!(igdb_rating_fact(&Metadata::default()), None);
    }

    #[test]
    fn players_line_does_not_label_ratings_as_players() {
        let mut entry = GameEntry {
            game: ezf_core::model::Game::new(ezf_core::model::Source::Loose, "x", "X"),
            metadata: Some(Metadata {
                rating_count: Some(19),
                ..Default::default()
            }),
            prefs: ezf_core::model::UserPrefs::default_for(0),
            launch_options: Default::default(),
        };
        assert_eq!(players_line(&entry), "no data yet");
        entry.metadata = Some(Metadata {
            player_current: Some(12),
            rating_count: Some(19),
            ..Default::default()
        });
        assert_eq!(players_line(&entry), "12 playing now");
    }

    #[test]
    fn time_text_uses_never_for_no_launch() {
        assert_eq!(time_text(None), "never");
        assert_eq!(time_text(Some(0)), "never");
        assert_eq!(time_text(Some(1_646_870_400)), "2022-03-10");
    }

    #[test]
    fn play_history_lines_use_local_date_and_playtime() {
        let date = format_local_date(1_646_870_400);
        assert_eq!(date.len(), 10, "YYYY-MM-DD");
        let bytes = date.as_bytes();
        assert!(bytes[..4].iter().all(u8::is_ascii_digit));
        assert_eq!(bytes[4], b'-');
        assert_eq!(bytes[7], b'-');
        assert!(bytes[5..7].iter().all(u8::is_ascii_digit));
        assert!(bytes[8..].iter().all(u8::is_ascii_digit));

        let session = PlaySession {
            id: 1,
            game_id: 2,
            started_at: 1_646_870_400,
            ended_at: Some(1_646_874_720),
            duration_secs: 3720,
        };
        let line = session_line(&session);
        assert_eq!(line, format!("{date} · 1 h 2 min"));
        let short = PlaySession { duration_secs: 600, ..session };
        assert_eq!(session_line(&short), format!("{date} · 10 min"));

        assert_eq!(sessions_footer(10, 10), None);
        assert_eq!(sessions_footer(3, 3), None);
        assert_eq!(
            sessions_footer(10, 14).as_deref(),
            Some("Showing 10 of 14 sessions.")
        );
    }

    #[test]
    fn hidden_preview_stays_hidden_for_same_game_and_resets_for_another() {
        let mut state = DetailsState::default();
        state.open(1);
        state.preview_hidden = true;
        state.open(1);
        assert!(state.preview_hidden, "same game keeps the hide choice");
        state.open(2);
        assert!(!state.preview_hidden, "another game shows previews again");
    }
}
