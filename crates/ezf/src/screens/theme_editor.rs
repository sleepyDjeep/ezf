//! Theme editor: pick a theme, duplicate / rename / delete it, edit colors,
//! fonts, layout sizes, and the background image live, save as TOML, reset
//! to the default, and open the themes folder.
//!
//! Everything works with keyboard or gamepad only. Typing color hex values
//! and names uses the keyboard, like the IGDB credentials form. The editor
//! draws with the draft theme, so every change shows at once.

use crate::fonts;
use crate::screens::details::{PickerEntry, entries_for, start_dir};
use crate::screens::library::LibraryEffect;
use crate::screens::osk::{self, TextTarget};
use crate::screens::settings::ThemeChoice;
use crate::theme::{self, Colors, Theme, parse_hex_color};
use crate::widgets;
use eframe::egui::{self, Color32, Id, RichText, Sense, Vec2};
use egui_pad::EguiPad;
use std::path::{Path, PathBuf};

/// Color field labels, in the same order as `color_at` / `color_at_mut`.
pub const COLOR_LABELS: [&str; 8] = [
    "App background",
    "Panel",
    "Text",
    "Muted text",
    "Accent",
    "Focus ring",
    "Selection fill",
    "Live signal",
];

/// Read one of the eight theme colors by index.
pub fn color_at(colors: &Colors, index: usize) -> Color32 {
    match index {
        0 => colors.app_background,
        1 => colors.panel,
        2 => colors.text,
        3 => colors.muted_text,
        4 => colors.accent,
        5 => colors.focus_ring,
        6 => colors.selection_fill,
        _ => colors.live,
    }
}

/// Change one of the eight theme colors by index.
pub fn color_at_mut(colors: &mut Colors, index: usize) -> &mut Color32 {
    match index {
        0 => &mut colors.app_background,
        1 => &mut colors.panel,
        2 => &mut colors.text,
        3 => &mut colors.muted_text,
        4 => &mut colors.accent,
        5 => &mut colors.focus_ring,
        6 => &mut colors.selection_fill,
        _ => &mut colors.live,
    }
}

/// One layout / font value that can be changed with minus and plus.
struct NumField {
    label: &'static str,
    key: &'static str,
    step: f32,
    min: f32,
    max: f32,
    decimals: usize,
}

const FONT_FIELDS: [NumField; 4] = [
    NumField { label: "Heading size", key: "heading", step: 1.0, min: 8.0, max: 96.0, decimals: 0 },
    NumField { label: "Title size", key: "title", step: 1.0, min: 8.0, max: 96.0, decimals: 0 },
    NumField { label: "Body size", key: "body", step: 1.0, min: 8.0, max: 64.0, decimals: 0 },
    NumField { label: "Small size", key: "small", step: 1.0, min: 6.0, max: 48.0, decimals: 0 },
];

const LAYOUT_FIELDS: [NumField; 7] = [
    NumField { label: "Corner radius", key: "corner", step: 1.0, min: 0.0, max: 64.0, decimals: 0 },
    NumField { label: "Tile width", key: "tile_w", step: 10.0, min: 60.0, max: 600.0, decimals: 0 },
    NumField { label: "Tile height", key: "tile_h", step: 10.0, min: 60.0, max: 900.0, decimals: 0 },
    NumField { label: "List row height", key: "row_h", step: 4.0, min: 24.0, max: 240.0, decimals: 0 },
    NumField { label: "Carousel cover", key: "carousel", step: 20.0, min: 80.0, max: 900.0, decimals: 0 },
    NumField { label: "Focus scale", key: "focus_scale", step: 0.01, min: 1.0, max: 1.5, decimals: 2 },
    NumField { label: "Blade slant", key: "blade_slant", step: 2.0, min: 0.0, max: 40.0, decimals: 0 },
];

const MOTION_FIELDS: [NumField; 10] = [
    NumField { label: "Boot splash (ms)", key: "boot_ms", step: 100.0, min: 0.0, max: 6000.0, decimals: 0 },
    NumField { label: "Blade slide (ms)", key: "slide_ms", step: 20.0, min: 0.0, max: 1500.0, decimals: 0 },
    NumField { label: "Streak (ms)", key: "streak_ms", step: 20.0, min: 0.0, max: 1500.0, decimals: 0 },
    NumField { label: "Hero fade (ms)", key: "hero_fade_ms", step: 20.0, min: 0.0, max: 3000.0, decimals: 0 },
    NumField { label: "Hero drift", key: "hero_drift", step: 0.01, min: 0.0, max: 0.1, decimals: 2 },
    NumField { label: "Bloom pulse (ms)", key: "bloom_ms", step: 100.0, min: 0.0, max: 10000.0, decimals: 0 },
    NumField { label: "Sheen sweep (ms)", key: "sheen_ms", step: 250.0, min: 0.0, max: 30000.0, decimals: 0 },
    NumField { label: "Sparkle period (ms)", key: "sparkle_ms", step: 250.0, min: 0.0, max: 30000.0, decimals: 0 },
    NumField { label: "Focus glide (ms)", key: "focus_ms", step: 10.0, min: 0.0, max: 1000.0, decimals: 0 },
    NumField { label: "Motif drift (ms)", key: "motif_ms", step: 500.0, min: 0.0, max: 60000.0, decimals: 0 },
];

/// Background image picker used by the theme editor.
#[derive(Debug, Clone)]
pub struct ThemeBgPicker {
    pub dir: PathBuf,
    pub entries: Vec<PickerEntry>,
    pub pending_focus: Option<String>,
    pub focused: Option<String>,
}

impl ThemeBgPicker {
    pub fn open() -> Self {
        let dir = start_dir();
        let entries = entries_for(&dir);
        let pending_focus = entries.first().map(|e| path_key(&e.path));
        Self {
            dir,
            entries,
            pending_focus,
            focused: None,
        }
    }

    pub fn set_dir(&mut self, dir: PathBuf) {
        self.entries = entries_for(&dir);
        self.dir = dir;
        self.focused = None;
        self.pending_focus = self.entries.first().map(|e| path_key(&e.path));
    }
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

/// State of the theme editor screen.
#[derive(Debug, Clone)]
pub struct ThemeEditorState {
    /// Default plus the user theme files.
    pub themes: Vec<ThemeChoice>,
    /// Id of the theme being edited ("default" or a file stem).
    pub selected_id: String,
    /// Live values shown in the app.
    pub draft: Theme,
    /// Last loaded / saved values; `draft != base` means unsaved changes.
    pub base: Theme,
    /// Theme name field, used by save and rename.
    pub name_input: String,
    /// Text of the eight color hex fields.
    pub color_texts: [String; 8],
    pub color_error: Option<String>,
    pub status: String,
    pub pending_focus: Option<String>,
    pub picker: Option<ThemeBgPicker>,
    /// True while the font list is open.
    pub font_picker: bool,
    /// User theme id waiting for a second Delete press.
    pub confirm_delete: Option<String>,
}

impl Default for ThemeEditorState {
    fn default() -> Self {
        Self::new()
    }
}

impl ThemeEditorState {
    pub fn new() -> Self {
        let draft = Theme::default_theme();
        Self {
            themes: Vec::new(),
            selected_id: theme::DEFAULT_THEME_NAME.to_string(),
            base: draft.clone(),
            name_input: draft.name.clone(),
            color_texts: color_texts_of(&draft),
            draft,
            color_error: None,
            status: String::new(),
            pending_focus: None,
            picker: None,
            font_picker: false,
            confirm_delete: None,
        }
    }

    /// Prepare the editor for a visit. `theme` is the active theme.
    pub fn open(&mut self, active_id: &str, theme: Theme, themes: Vec<ThemeChoice>) {
        self.themes = themes;
        self.selected_id = active_id.to_string();
        self.load_draft(theme);
        self.picker = None;
        self.font_picker = false;
        self.confirm_delete = None;
        self.status.clear();
        self.pending_focus = Some(format!("theme:{}", self.selected_id));
    }

    /// Replace the draft and the base with a loaded theme.
    pub fn load_draft(&mut self, theme: Theme) {
        self.color_texts = color_texts_of(&theme);
        self.color_error = None;
        self.name_input = theme.name.clone();
        self.draft = theme.clone();
        self.base = theme;
        self.confirm_delete = None;
    }

    /// True when the draft has changes that are not saved.
    pub fn is_dirty(&self) -> bool {
        self.draft != self.base
    }

    /// Reset every value to the built-in default, but keep the theme name.
    pub fn reset_values_to_default(&mut self) {
        let mut draft = Theme::default_theme();
        draft.name = self.draft.name.clone();
        self.color_texts = color_texts_of(&draft);
        self.color_error = None;
        self.draft = draft;
    }
}

fn color_texts_of(theme: &Theme) -> [String; 8] {
    std::array::from_fn(|index| color_hex(color_at(&theme.colors, index)))
}

fn color_hex(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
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

fn num_text(value: f32, decimals: usize) -> String {
    format!("{value:.decimals$}")
}

/// Draw the theme editor screen. `theme` is the draft theme (live preview).
pub fn draw(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut ThemeEditorState,
    themes_dir: &Path,
    effects: &mut Vec<LibraryEffect>,
) {
    if state.picker.is_some() {
        draw_picker(ui, theme, state);
        return;
    }
    if state.font_picker {
        draw_font_picker(ui, theme, state);
        return;
    }

    ui.add_space(6.0);
    ui.heading("Theme editor");
    ui.label(muted(
        format!(
            "Editing: {}  |  Theme files: {}",
            if state.selected_id.is_empty() {
                "none"
            } else {
                state.selected_id.as_str()
            },
            themes_dir.display()
        ),
        theme,
    ));
    if state.is_dirty() {
        ui.label(
            RichText::new("Unsaved changes. Press Save to keep them.")
                .color(theme.colors.focus_ring)
                .size(theme.fonts.small_size),
        );
    }
    if !state.status.is_empty() {
        ui.label(
            RichText::new(&state.status)
                .color(theme.colors.muted_text)
                .size(theme.fonts.small_size),
        );
    }
    ui.add_space(6.0);

    let scroll_height = (ui.available_height() - 54.0).max(160.0);
    egui::ScrollArea::vertical()
        .id_salt("theme_editor_scroll")
        .max_height(scroll_height)
        .show(ui, |ui| {
            EguiPad::group(ui, "theme_editor", |ui| {
                draw_themes_section(ui, theme, state, themes_dir, effects);
                ui.add_space(14.0);
                draw_name_section(ui, theme, state, effects);
                ui.add_space(14.0);
                draw_colors_section(ui, theme, state);
                ui.add_space(14.0);
                draw_fonts_section(ui, theme, state);
                ui.add_space(14.0);
                draw_layout_section(ui, theme, state);
                ui.add_space(14.0);
                draw_background_section(ui, theme, state);
                ui.add_space(14.0);
                draw_media_section(ui, theme, state);
                ui.add_space(14.0);
                draw_motion_section(ui, theme, state);
                ui.add_space(14.0);
                draw_sound_section(ui, theme, state);
                ui.add_space(14.0);
                let back = widgets::button(ui, theme, "Back to settings");
                take_pending(ui, &back, "back", &mut state.pending_focus);
                if widgets::is_accepted(ui, &back) {
                    effects.push(LibraryEffect::CloseOverlay);
                }
                ui.add_space(20.0);
            });
        });
}

fn draw_themes_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut ThemeEditorState,
    themes_dir: &Path,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Themes");
    ui.label(muted(
        "Pick a theme to edit it. The built-in default is always in the list.",
        theme,
    ));
    ui.add_space(4.0);
    let themes = state.themes.clone();
    let mut pick: Option<String> = None;
    for choice in &themes {
        let selected = choice.id == state.selected_id;
        let label = if selected {
            format!("{}  (editing)", choice.label)
        } else {
            choice.label.clone()
        };
        let detail = if choice.id == theme::DEFAULT_THEME_NAME {
            "built-in"
        } else {
            "file"
        };
        let id = Id::unique(("ezf_theme_editor_row", choice.id.as_str()));
        let response = widgets::list_row(ui, theme, id, &label, detail, None);
        let key = format!("theme:{}", choice.id);
        take_pending(ui, &response, &key, &mut state.pending_focus);
        if widgets::is_accepted(ui, &response) && !selected {
            pick = Some(choice.id.clone());
        }
        ui.add_space(4.0);
    }
    if let Some(id) = pick {
        let (loaded, warning) = theme::load_active(themes_dir, &id);
        state.load_draft(loaded);
        state.selected_id = id.clone();
        state.status = match warning {
            Some(warning) => warning,
            None => format!("Editing '{}'.", state.draft.name),
        };
        state.pending_focus = Some(format!("theme:{id}"));
    }

    ui.add_space(4.0);
    let mut action: Option<LibraryEffect> = None;
    ui.horizontal_wrapped(|ui| {
        let duplicate = widgets::button(ui, theme, "Duplicate");
        take_pending(ui, &duplicate, "duplicate", &mut state.pending_focus);
        if widgets::is_accepted(ui, &duplicate) {
            action = Some(LibraryEffect::ThemeEditorDuplicate);
        }
        ui.add_space(8.0);
        let rename = widgets::button(ui, theme, "Rename");
        take_pending(ui, &rename, "rename", &mut state.pending_focus);
        if widgets::is_accepted(ui, &rename) {
            action = Some(LibraryEffect::ThemeEditorRename);
        }
        ui.add_space(8.0);
        let delete = widgets::button(ui, theme, "Delete");
        take_pending(ui, &delete, "delete", &mut state.pending_focus);
        if widgets::is_accepted(ui, &delete) {
            if state.selected_id == theme::DEFAULT_THEME_NAME {
                state.status = "The built-in default theme cannot be deleted.".into();
                state.confirm_delete = None;
            } else if state.confirm_delete.as_deref() == Some(state.selected_id.as_str()) {
                state.confirm_delete = None;
                action = Some(LibraryEffect::ThemeEditorDelete(state.selected_id.clone()));
            } else {
                state.confirm_delete = Some(state.selected_id.clone());
                state.status = format!(
                    "Press Delete again to remove the file for '{}'.",
                    state.selected_id
                );
            }
        }
        ui.add_space(8.0);
        let open_folder = widgets::button(ui, theme, "Open themes folder");
        take_pending(ui, &open_folder, "open_folder", &mut state.pending_focus);
        if widgets::is_accepted(ui, &open_folder) {
            action = Some(LibraryEffect::ThemeEditorOpenFolder);
        }
    });
    if let Some(effect) = action {
        effects.push(effect);
    }
}

fn draw_name_section(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut ThemeEditorState,
    effects: &mut Vec<LibraryEffect>,
) {
    section_title(ui, theme, "Name and save");
    ui.label(muted(
        "Save writes the theme file in the themes folder. Saving the built-in default makes a new user theme.",
        theme,
    ));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Theme name");
        let response = ui.add(
            egui::TextEdit::singleline(&mut state.name_input)
                .id(osk::field_id(TextTarget::ThemeName))
                .hint_text("Theme name")
                .desired_width(320.0),
        );
        osk::keyboard_hint(ui, theme);
        take_pending(ui, &response, "name", &mut state.pending_focus);
    });
    ui.add_space(4.0);
    let mut action: Option<LibraryEffect> = None;
    ui.horizontal_wrapped(|ui| {
        let save = widgets::button(ui, theme, "Save");
        take_pending(ui, &save, "save", &mut state.pending_focus);
        if widgets::is_accepted(ui, &save) {
            action = Some(LibraryEffect::ThemeEditorSave { new_copy: false });
        }
        ui.add_space(8.0);
        let copy = widgets::button(ui, theme, "Save as copy");
        take_pending(ui, &copy, "save_copy", &mut state.pending_focus);
        if widgets::is_accepted(ui, &copy) {
            action = Some(LibraryEffect::ThemeEditorSave { new_copy: true });
        }
        ui.add_space(8.0);
        let reset = widgets::button(ui, theme, "Reset to default");
        take_pending(ui, &reset, "reset", &mut state.pending_focus);
        if widgets::is_accepted(ui, &reset) {
            state.reset_values_to_default();
            state.status = "Values reset to the default theme. Press Save to keep them.".into();
        }
    });
    if let Some(effect) = action {
        effects.push(effect);
    }
}

fn draw_colors_section(ui: &mut egui::Ui, theme: &Theme, state: &mut ThemeEditorState) {
    section_title(ui, theme, "Colors");
    ui.label(muted(
        "Edit a hex value (#RRGGBB) with the keyboard or the on-screen keyboard (Start). Changes show at once.",
        theme,
    ));
    ui.add_space(4.0);
    for index in 0..COLOR_LABELS.len() {
        let label = COLOR_LABELS[index];
        ui.horizontal(|ui| {
            ui.add_sized(
                [150.0, ui.available_height()],
                egui::Label::new(RichText::new(label).color(theme.colors.text)),
            );
            let swatch = color_at(&state.draft.colors, index);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(34.0, 20.0), Sense::hover());
            ui.painter().rect_filled(rect, theme.corner_radius(), swatch);
            ui.add_space(6.0);
            let response = ui.add(
                egui::TextEdit::singleline(&mut state.color_texts[index])
                    .id(osk::field_id(TextTarget::ThemeColor(index)))
                    .hint_text("#rrggbb")
                    .desired_width(120.0),
            );
            osk::keyboard_hint(ui, theme);
            let key = format!("color:{index}");
            take_pending(ui, &response, &key, &mut state.pending_focus);
            if response.changed() {
                match parse_hex_color(&state.color_texts[index]) {
                    Ok(color) => {
                        *color_at_mut(&mut state.draft.colors, index) = color;
                        state.color_error = None;
                    }
                    Err(error) => {
                        state.color_error = Some(format!("{label}: {error}"));
                    }
                }
            }
        });
        ui.add_space(2.0);
    }
    if let Some(error) = &state.color_error {
        ui.label(
            RichText::new(error)
                .color(theme.colors.focus_ring)
                .size(theme.fonts.small_size),
        );
    }
}

fn draw_num_row(
    ui: &mut egui::Ui,
    theme: &Theme,
    field: &NumField,
    value: &mut f32,
    display: Option<String>,
    pending: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [150.0, ui.available_height()],
            egui::Label::new(RichText::new(field.label).color(theme.colors.text)),
        );
        let minus_key = format!("minus:{}", field.key);
        let minus = widgets::button(ui, theme, "-");
        take_pending(ui, &minus, &minus_key, pending);
        if widgets::is_accepted(ui, &minus) {
            *value = (*value - field.step).clamp(field.min, field.max);
        }
        let text = display.unwrap_or_else(|| num_text(*value, field.decimals));
        ui.add_sized(
            [72.0, ui.available_height()],
            egui::Label::new(RichText::new(text).color(theme.colors.text)),
        );
        let plus_key = format!("plus:{}", field.key);
        let plus = widgets::button(ui, theme, "+");
        take_pending(ui, &plus, &plus_key, pending);
        if widgets::is_accepted(ui, &plus) {
            *value = (*value + field.step).clamp(field.min, field.max);
        }
    });
    ui.add_space(2.0);
}

fn draw_fonts_section(ui: &mut egui::Ui, theme: &Theme, state: &mut ThemeEditorState) {
    section_title(ui, theme, "Fonts");
    ui.horizontal(|ui| {
        let family_label = format!("Font: {}", fonts::display_name(&state.draft.fonts.family));
        let family = widgets::button(ui, theme, &family_label);
        take_pending(ui, &family, "family", &mut state.pending_focus);
        if widgets::is_accepted(ui, &family) {
            state.pending_focus = Some(format!("font:{}", state.draft.fonts.family));
            state.font_picker = true;
        }
    });
    ui.label(muted(
        "Pick from 20 built-in game and retro fonts, or Proportional and Monospace. Changes show at once.",
        theme,
    ));
    ui.add_space(4.0);
    let sizes: [&mut f32; 4] = [
        &mut state.draft.fonts.heading_size,
        &mut state.draft.fonts.title_size,
        &mut state.draft.fonts.body_size,
        &mut state.draft.fonts.small_size,
    ];
    for (field, value) in FONT_FIELDS.iter().zip(sizes) {
        draw_num_row(ui, theme, field, value, None, &mut state.pending_focus);
    }
}

fn draw_layout_section(ui: &mut egui::Ui, theme: &Theme, state: &mut ThemeEditorState) {
    section_title(ui, theme, "Layout");
    let values: [&mut f32; 7] = [
        &mut state.draft.layout.corner_radius,
        &mut state.draft.layout.tile_width,
        &mut state.draft.layout.tile_height,
        &mut state.draft.layout.list_row_height,
        &mut state.draft.layout.carousel_cover_size,
        &mut state.draft.layout.focus_scale,
        &mut state.draft.layout.blade_slant,
    ];
    for (field, value) in LAYOUT_FIELDS.iter().zip(values) {
        draw_num_row(ui, theme, field, value, None, &mut state.pending_focus);
    }
}

fn draw_background_section(ui: &mut egui::Ui, theme: &Theme, state: &mut ThemeEditorState) {
    section_title(ui, theme, "Background");
    let path_text = state
        .draft
        .background
        .image
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "None (plain theme background)".into());
    ui.label(muted(path_text, theme));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let choose = widgets::button(ui, theme, "Choose image...");
        take_pending(ui, &choose, "bg_choose", &mut state.pending_focus);
        if widgets::is_accepted(ui, &choose) {
            state.picker = Some(ThemeBgPicker::open());
        }
        ui.add_space(8.0);
        let clear = widgets::button(ui, theme, "Clear image");
        take_pending(ui, &clear, "bg_clear", &mut state.pending_focus);
        if widgets::is_accepted(ui, &clear) {
            state.draft.background.image = None;
        }
    });
    ui.add_space(4.0);
    let dim_field = NumField {
        label: "Image dim",
        key: "dim",
        step: 0.05,
        min: 0.0,
        max: 1.0,
        decimals: 2,
    };
    let percent = format!("{:.0}%", state.draft.background.dim * 100.0);
    let dim = &mut state.draft.background.dim;
    draw_num_row(
        ui,
        theme,
        &dim_field,
        dim,
        Some(percent),
        &mut state.pending_focus,
    );
    let wash_field = NumField {
        label: "Top wash",
        key: "wash",
        step: 0.04,
        min: 0.0,
        max: 1.0,
        decimals: 2,
    };
    let wash_percent = format!("{:.0}%", state.draft.background.wash * 100.0);
    let wash = &mut state.draft.background.wash;
    draw_num_row(
        ui,
        theme,
        &wash_field,
        wash,
        Some(wash_percent),
        &mut state.pending_focus,
    );
}

fn draw_media_section(ui: &mut egui::Ui, theme: &Theme, state: &mut ThemeEditorState) {
    section_title(ui, theme, "Media loops");
    ui.label(muted(
        "Choose where GIF and MP4 loops play. Changes show at once.",
        theme,
    ));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let cover_label = if state.draft.media.animate_cover {
            "Animate focused cover: On"
        } else {
            "Animate focused cover: Off"
        };
        let cover = widgets::button(ui, theme, cover_label);
        take_pending(ui, &cover, "media_cover", &mut state.pending_focus);
        if widgets::is_accepted(ui, &cover) {
            state.draft.media.animate_cover = !state.draft.media.animate_cover;
        }
        ui.add_space(8.0);
        let bg_label = if state.draft.media.background_loop {
            "Background loop: On"
        } else {
            "Background loop: Off"
        };
        let bg = widgets::button(ui, theme, bg_label);
        take_pending(ui, &bg, "media_bg", &mut state.pending_focus);
        if widgets::is_accepted(ui, &bg) {
            state.draft.media.background_loop = !state.draft.media.background_loop;
        }
        ui.add_space(8.0);
        let preview_label = if state.draft.media.preview_window {
            "Preview window: On"
        } else {
            "Preview window: Off"
        };
        let preview = widgets::button(ui, theme, preview_label);
        take_pending(ui, &preview, "media_preview", &mut state.pending_focus);
        if widgets::is_accepted(ui, &preview) {
            state.draft.media.preview_window = !state.draft.media.preview_window;
        }
    });
    ui.add_space(4.0);
    let width_field = NumField {
        label: "Preview width",
        key: "preview_width",
        step: 20.0,
        min: crate::theme::PREVIEW_WIDTH_MIN,
        max: crate::theme::PREVIEW_WIDTH_MAX,
        decimals: 0,
    };
    let width = &mut state.draft.media.preview_width;
    draw_num_row(ui, theme, &width_field, width, None, &mut state.pending_focus);
}

fn draw_motion_section(ui: &mut egui::Ui, theme: &Theme, state: &mut ThemeEditorState) {
    section_title(ui, theme, "Motion");
    ui.label(muted(
        "Timings in milliseconds; 0 turns a motion off. Changes show at once.",
        theme,
    ));
    ui.add_space(4.0);
    let toggle_label = if state.draft.motion.enabled {
        "Motion: On"
    } else {
        "Motion: Off"
    };
    let toggle = widgets::button(ui, theme, toggle_label);
    take_pending(ui, &toggle, "motion_enabled", &mut state.pending_focus);
    if widgets::is_accepted(ui, &toggle) {
        state.draft.motion.enabled = !state.draft.motion.enabled;
    }
    ui.add_space(4.0);
    let reduce = widgets::button(ui, theme, "Reduce motion preset");
    take_pending(ui, &reduce, "motion_reduce", &mut state.pending_focus);
    if widgets::is_accepted(ui, &reduce) {
        state.draft.motion = crate::theme::Motion::reduced();
        state.status = "Reduce motion preset applied. Press Save to keep it.".into();
    }
    ui.add_space(4.0);
    let values: [&mut f32; 10] = [
        &mut state.draft.motion.boot_ms,
        &mut state.draft.motion.slide_ms,
        &mut state.draft.motion.streak_ms,
        &mut state.draft.motion.hero_fade_ms,
        &mut state.draft.motion.hero_drift,
        &mut state.draft.motion.bloom_ms,
        &mut state.draft.motion.sheen_ms,
        &mut state.draft.motion.sparkle_ms,
        &mut state.draft.motion.focus_ms,
        &mut state.draft.motion.motif_ms,
    ];
    for (field, value) in MOTION_FIELDS.iter().zip(values) {
        draw_num_row(ui, theme, field, value, None, &mut state.pending_focus);
    }
}

fn draw_sound_section(ui: &mut egui::Ui, theme: &Theme, state: &mut ThemeEditorState) {
    section_title(ui, theme, "Sound");
    ui.label(muted(
        "Short UI sounds: blade whoosh, focus tick, Accept, Back, the startup chime, the launch sound, and the error tone. Changes show at once.",
        theme,
    ));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let enabled_label = if state.draft.sound.enabled {
            "Sound: On"
        } else {
            "Sound: Off"
        };
        let enabled = widgets::button(ui, theme, enabled_label);
        take_pending(ui, &enabled, "sound_enabled", &mut state.pending_focus);
        if widgets::is_accepted(ui, &enabled) {
            state.draft.sound.enabled = !state.draft.sound.enabled;
        }
        for (key, label, value) in [
            ("sound_whoosh", "Blade whoosh", &mut state.draft.sound.whoosh),
            ("sound_tick", "Focus tick", &mut state.draft.sound.tick),
            ("sound_accept", "Accept", &mut state.draft.sound.accept),
            ("sound_back", "Back", &mut state.draft.sound.back),
            ("sound_startup", "Startup chime", &mut state.draft.sound.startup),
            ("sound_launch", "Launch sound", &mut state.draft.sound.launch),
            ("sound_error", "Error tone", &mut state.draft.sound.error),
        ] {
            ui.add_space(8.0);
            let text = format!("{label}: {}", if *value { "On" } else { "Off" });
            let button = widgets::button(ui, theme, &text);
            take_pending(ui, &button, key, &mut state.pending_focus);
            if widgets::is_accepted(ui, &button) {
                *value = !*value;
            }
        }
    });
    ui.add_space(4.0);
    let volume_field = NumField {
        label: "Volume",
        key: "volume",
        step: 0.05,
        min: 0.0,
        max: 1.0,
        decimals: 2,
    };
    let volume = &mut state.draft.sound.volume;
    draw_num_row(ui, theme, &volume_field, volume, None, &mut state.pending_focus);
}

fn draw_font_picker(ui: &mut egui::Ui, theme: &Theme, state: &mut ThemeEditorState) {
    ui.add_space(6.0);
    ui.heading("Choose font");
    ui.label(muted(
        "The font applies to the whole theme. The page previews it at once. Press Save to keep it.",
        theme,
    ));
    ui.add_space(6.0);
    let list_height = (ui.available_height() - 90.0).max(160.0);
    let current = state.draft.fonts.family.clone();
    let mut pending = state.pending_focus.take();
    let mut chosen: Option<&'static str> = None;
    egui::ScrollArea::vertical()
        .id_salt("theme_font_picker")
        .max_height(list_height)
        .show(ui, |ui| {
            EguiPad::group(ui, "theme_font_picker_rows", |ui| {
                for (id, label) in fonts::picker_choices() {
                    let key = format!("font:{id}");
                    let detail = if id == current { "selected" } else { "" };
                    let widget_id = Id::unique(("ezf_theme_font_row", id));
                    let response = widgets::list_row(ui, theme, widget_id, label, detail, None);
                    if pending.as_deref() == Some(key.as_str()) {
                        response.request_focus();
                        response.scroll_to_me(Some(egui::Align::Center));
                        pending = None;
                    }
                    if widgets::is_accepted(ui, &response) {
                        chosen = Some(id);
                    }
                    ui.add_space(4.0);
                }
            });
        });
    state.pending_focus = pending;
    if let Some(id) = chosen {
        state.draft.fonts.family = id.to_string();
        state.font_picker = false;
        state.pending_focus = Some("family".into());
        state.status = format!(
            "Font set to {}. Press Save to keep it.",
            fonts::display_name(id)
        );
        return;
    }
    ui.add_space(8.0);
    let back = widgets::button(ui, theme, "Back to fonts");
    if widgets::is_accepted(ui, &back) {
        state.font_picker = false;
        state.pending_focus = Some("family".into());
    }
}

fn draw_picker(ui: &mut egui::Ui, theme: &Theme, state: &mut ThemeEditorState) {
    let mut chosen: Option<PathBuf> = None;
    let mut open_dir: Option<PathBuf> = None;
    {
        let Some(picker) = state.picker.as_mut() else {
            return;
        };
        ui.add_space(6.0);
        ui.heading("Choose background image");
        ui.label(muted(picker.dir.display().to_string(), theme));
        ui.label(muted(
            "PNG, JPEG, GIF loops and MP4 videos. Enter opens a folder or picks a file.",
            theme,
        ));
        ui.add_space(6.0);
        let list_height = (ui.available_height() - 90.0).max(160.0);
        let pending = picker.pending_focus.take();
        let mut pending = pending;
        let mut focused = picker.focused.clone();
        egui::ScrollArea::vertical()
            .id_salt("theme_bg_picker")
            .max_height(list_height)
            .show(ui, |ui| {
                EguiPad::group(ui, "theme_bg_picker_rows", |ui| {
                    for entry in &picker.entries {
                        let key = path_key(&entry.path);
                        let id = Id::unique(("ezf_theme_bg_row", key.as_str()));
                        let detail = if entry.is_dir { "folder" } else { "image" };
                        let response = widgets::list_row(ui, theme, id, &entry.name, detail, None);
                        if pending.as_deref() == Some(key.as_str()) {
                            response.request_focus();
                            response.scroll_to_me(Some(egui::Align::Center));
                            pending = None;
                        }
                        if widgets::has_focus(ui, &response) {
                            focused = Some(key.clone());
                        }
                        if widgets::is_accepted(ui, &response) {
                            if entry.is_dir {
                                open_dir = Some(entry.path.clone());
                            } else {
                                chosen = Some(entry.path.clone());
                            }
                        }
                        ui.add_space(4.0);
                    }
                });
            });
        picker.focused = focused;
        picker.pending_focus = pending;
    }
    if let Some(path) = chosen {
        state.draft.background.image = Some(path);
        state.picker = None;
        state.pending_focus = Some("bg_choose".into());
        state.status = "Background image set. Press Save to keep it.".into();
        return;
    }
    if let Some(dir) = open_dir {
        if let Some(picker) = state.picker.as_mut() {
            picker.set_dir(dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_index_matches_labels_and_text_round_trip() {
        let mut theme = Theme::default_theme();
        *color_at_mut(&mut theme.colors, 5) = Color32::from_rgb(0, 255, 204);
        assert_eq!(color_at(&theme.colors, 5), Color32::from_rgb(0, 255, 204));
        let texts = color_texts_of(&theme);
        assert_eq!(texts[5], "#00ffcc");
        let mut state = ThemeEditorState::new();
        state.draft = theme.clone();
        state.base = theme;
        assert!(state.color_texts[5].starts_with('#'));
        assert!(!state.is_dirty());
    }

    #[test]
    fn reset_keeps_the_theme_name_and_starts_unsaved() {
        let mut state = ThemeEditorState::new();
        let mut custom = Theme::default_theme();
        custom.name = "Night Sky".into();
        custom.colors.focus_ring = Color32::from_rgb(1, 2, 3);
        custom.layout.tile_width = 300.0;
        state.load_draft(custom.clone());
        state.base = custom;
        state.draft.colors.focus_ring = Color32::from_rgb(9, 9, 9);
        assert!(state.is_dirty());
        state.reset_values_to_default();
        assert_eq!(state.draft.name, "Night Sky");
        assert_eq!(state.draft.colors.focus_ring, Theme::default_theme().colors.focus_ring);
        assert_eq!(state.draft.layout.tile_width, 196.0);
        assert_eq!(state.color_texts[4], "#ffb021");
        assert_eq!(state.color_texts[7], "#2fbfb3");
    }

    #[test]
    fn loading_a_theme_clears_dirty_and_delete_confirm() {
        let mut state = ThemeEditorState::new();
        state.draft.colors.accent = Color32::from_rgb(1, 1, 1);
        state.confirm_delete = Some("x".into());
        let fresh = Theme::default_theme();
        state.load_draft(fresh.clone());
        assert!(!state.is_dirty());
        assert_eq!(state.confirm_delete, None);
        assert_eq!(state.name_input, "Ember Blade");
        assert_eq!(state.draft, fresh);
    }
}
