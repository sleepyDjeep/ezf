//! Controller on-screen keyboard: a modal grid of characters.
//!
//! D-pad / stick moves the focus, A types, B removes one character, Start
//! confirms. The real keyboard still works: typed text goes into the same
//! field while the keyboard is open. Text fields carry a small "keyboard"
//! hint and a stable id, so Start knows which field the keyboard edits.

use crate::theme::Theme;
use crate::widgets;
use eframe::egui::{self, FontId, Id, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::hash::{Hash, Hasher};

/// Number of key columns in the grid.
pub const COLS: usize = 8;
/// Number of key rows in the grid.
pub const ROWS: usize = 6;
/// Total number of keys in the grid.
pub const KEY_COUNT: usize = COLS * ROWS;

/// One key on the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OskKey {
    Char(char),
    Space,
    Backspace,
    Clear,
    Shift,
    Done,
    Cancel,
}

/// The field the on-screen keyboard is editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextTarget {
    Search,
    IgdbId,
    IgdbSecret,
    ThemeName,
    ThemeColor(usize),
    BridgeName,
    FixSearch,
    NewCollectionName,
    LaunchArgs,
    ManualTitle,
    DataPath,
    NewTagName,
    GameNotes,
    NewSmartName,
    NewBulkTagName,
}

impl TextTarget {
    /// Stable key used in the egui widget id of the text field.
    pub fn key(self) -> String {
        match self {
            TextTarget::Search => "search".into(),
            TextTarget::IgdbId => "igdb_id".into(),
            TextTarget::IgdbSecret => "igdb_secret".into(),
            TextTarget::ThemeName => "theme_name".into(),
            TextTarget::ThemeColor(index) => format!("theme_color_{index}"),
            TextTarget::BridgeName => "bridge_name".into(),
            TextTarget::FixSearch => "fix_search".into(),
            TextTarget::NewCollectionName => "new_collection_name".into(),
            TextTarget::LaunchArgs => "launch_args".into(),
            TextTarget::ManualTitle => "manual_title".into(),
            TextTarget::DataPath => "data_path".into(),
            TextTarget::NewTagName => "new_tag_name".into(),
            TextTarget::GameNotes => "game_notes".into(),
            TextTarget::NewSmartName => "new_smart_name".into(),
            TextTarget::NewBulkTagName => "new_bulk_tag_name".into(),
        }
    }
}

/// Stable egui id for a text field. Drawing a field with this id lets the
/// shell find the field that has focus when Start is pressed.
pub fn field_id(target: TextTarget) -> Id {
    Id::unique(("ezf_text_field", target.key()))
}

/// Find the text field target for an egui focus id.
pub fn target_for_id(id: Id) -> Option<TextTarget> {
    let mut fixed = vec![
        TextTarget::Search,
        TextTarget::IgdbId,
        TextTarget::IgdbSecret,
        TextTarget::ThemeName,
        TextTarget::BridgeName,
        TextTarget::FixSearch,
        TextTarget::NewCollectionName,
        TextTarget::LaunchArgs,
        TextTarget::ManualTitle,
        TextTarget::DataPath,
        TextTarget::NewTagName,
        TextTarget::GameNotes,
        TextTarget::NewSmartName,
        TextTarget::NewBulkTagName,
    ];
    for index in 0..7 {
        fixed.push(TextTarget::ThemeColor(index));
    }
    fixed.into_iter().find(|target| field_id(*target) == id)
}

/// Small muted hint placed beside a text field.
pub fn keyboard_hint(ui: &mut Ui, theme: &Theme) {
    ui.label(
        RichText::new("keyboard: Start")
            .color(theme.colors.muted_text)
            .size(theme.fonts.small_size),
    );
}

/// The key at a flat grid index, row by row from the top left.
pub fn key_at(index: usize) -> Option<OskKey> {
    const KEYS: [OskKey; KEY_COUNT] = [
        OskKey::Char('a'), OskKey::Char('b'), OskKey::Char('c'), OskKey::Char('d'),
        OskKey::Char('e'), OskKey::Char('f'), OskKey::Char('g'), OskKey::Char('h'),
        OskKey::Char('i'), OskKey::Char('j'), OskKey::Char('k'), OskKey::Char('l'),
        OskKey::Char('m'), OskKey::Char('n'), OskKey::Char('o'), OskKey::Char('p'),
        OskKey::Char('q'), OskKey::Char('r'), OskKey::Char('s'), OskKey::Char('t'),
        OskKey::Char('u'), OskKey::Char('v'), OskKey::Char('w'), OskKey::Char('x'),
        OskKey::Char('y'), OskKey::Char('z'), OskKey::Char('0'), OskKey::Char('1'),
        OskKey::Char('2'), OskKey::Char('3'), OskKey::Char('4'), OskKey::Char('5'),
        OskKey::Char('6'), OskKey::Char('7'), OskKey::Char('8'), OskKey::Char('9'),
        OskKey::Char('.'), OskKey::Char('-'), OskKey::Char('_'), OskKey::Char('@'),
        OskKey::Space, OskKey::Backspace, OskKey::Shift, OskKey::Clear,
        OskKey::Done, OskKey::Cancel, OskKey::Char('!'), OskKey::Char('?'),
    ];
    KEYS.get(index).copied()
}

/// Grid row and column for a flat index.
#[allow(dead_code)]
pub fn grid_pos(index: usize) -> (usize, usize) {
    (index / COLS, index % COLS)
}

/// Flat index for a row and column, or `None` when out of range.
pub fn grid_index(row: usize, col: usize) -> Option<usize> {
    if row < ROWS && col < COLS {
        Some(row * COLS + col)
    } else {
        None
    }
}

/// Move the grid focus one key left, right, up, or down. Moves wrap at the
/// grid edges so no key is out of reach.
#[allow(dead_code)]
pub fn move_focus(index: usize, delta_row: isize, delta_col: isize) -> usize {
    let index = index.min(KEY_COUNT - 1);
    let (row, col) = grid_pos(index);
    let row = (row as isize + delta_row).rem_euclid(ROWS as isize) as usize;
    let col = (col as isize + delta_col).rem_euclid(COLS as isize) as usize;
    grid_index(row, col).unwrap_or(0)
}

/// Text shown on a key. Letters follow Shift.
pub fn key_label(key: OskKey, shift: bool) -> String {
    match key {
        OskKey::Char(c) => {
            if shift {
                c.to_ascii_uppercase().to_string()
            } else {
                c.to_string()
            }
        }
        OskKey::Space => "Space".into(),
        OskKey::Backspace => "Backspace".into(),
        OskKey::Clear => "Clear".into(),
        OskKey::Shift => "Shift".into(),
        OskKey::Done => "Done".into(),
        OskKey::Cancel => "Cancel".into(),
    }
}

/// State of the modal keyboard.
#[derive(Debug, Clone)]
pub struct OskState {
    pub open: bool,
    pub target: Option<TextTarget>,
    /// Text being edited.
    pub buffer: String,
    /// Text before the keyboard opened, restored by Cancel.
    pub original: String,
    /// Upper-case shift; goes off after one typed letter.
    pub shift: bool,
    /// Grid index of the key that has focus.
    pub focused: usize,
    /// Key to focus on the next draw.
    pub pending_focus: Option<usize>,
    pub done: bool,
    pub cancel: bool,
}

impl Default for OskState {
    fn default() -> Self {
        Self {
            open: false,
            target: None,
            buffer: String::new(),
            original: String::new(),
            shift: false,
            focused: 0,
            pending_focus: None,
            done: false,
            cancel: false,
        }
    }
}

impl OskState {
    pub fn open(target: TextTarget, text: String) -> Self {
        Self {
            open: true,
            target: Some(target),
            original: text.clone(),
            buffer: text,
            shift: false,
            focused: 0,
            pending_focus: Some(0),
            done: false,
            cancel: false,
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.target = None;
        self.buffer.clear();
        self.original.clear();
        self.shift = false;
        self.done = false;
        self.cancel = false;
        self.pending_focus = None;
    }
}

/// Apply one key to the buffer. Done and Cancel only set their flags.
pub fn apply_key(state: &mut OskState, key: OskKey) {
    match key {
        OskKey::Char(c) => {
            let ch = if state.shift {
                c.to_ascii_uppercase()
            } else {
                c
            };
            state.buffer.push(ch);
            if ch.is_ascii_alphabetic() {
                state.shift = false;
            }
        }
        OskKey::Space => state.buffer.push(' '),
        OskKey::Backspace => backspace(state),
        OskKey::Clear => state.buffer.clear(),
        OskKey::Shift => state.shift = !state.shift,
        OskKey::Done => state.done = true,
        OskKey::Cancel => state.cancel = true,
    }
}

/// Remove the last character from the buffer.
pub fn backspace(state: &mut OskState) {
    state.buffer.pop();
}

/// Insert real-keyboard text into the buffer.
pub fn type_text(state: &mut OskState, text: &str) {
    for ch in text.chars() {
        if !ch.is_control() {
            state.buffer.push(ch);
        }
    }
}

fn key_widget_id(index: usize) -> Id {
    Id::unique(("ezf_osk_key", index))
}

fn key_rect(ui: &mut Ui, theme: &Theme, index: usize, label: &str, active: bool) -> (egui::Rect, egui::Response, bool) {
    let size = Vec2::new(98.0, 64.0);
    let (_, rect) = ui.allocate_space(size);
    let id = key_widget_id(index);
    let response = ui.interact(rect, id, Sense::click());
    let focused = widgets::has_focus(ui, &response);
    let fill = if active {
        theme.colors.accent.gamma_multiply(0.42)
    } else if focused {
        theme.colors.selection_fill
    } else {
        theme.colors.panel
    };
    let stroke = if focused {
        Stroke::new(2.5, theme.colors.focus_ring)
    } else {
        Stroke::new(1.0, theme.colors.muted_text.gamma_multiply(0.45))
    };
    let painter = ui.painter();
    if focused {
        painter.rect_stroke(
            rect.expand(4.0),
            theme.corner_radius(),
            Stroke::new(6.0, theme.colors.focus_ring.gamma_multiply(0.35)),
            StrokeKind::Outside,
        );
    }
    painter.rect(rect, theme.corner_radius(), fill, stroke, StrokeKind::Inside);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        FontId::new(theme.fonts.title_size * 0.82, theme.font_family()),
        if focused { theme.colors.text } else { theme.colors.text },
    );
    (rect, response, focused)
}

/// Draw the modal on-screen keyboard into `ui`.
pub fn draw(ui: &mut Ui, theme: &Theme, state: &mut OskState) {
    let target_label = match state.target {
        Some(TextTarget::Search) => "Search",
        Some(TextTarget::IgdbId) => "Client ID",
        Some(TextTarget::IgdbSecret) => "Client secret",
        Some(TextTarget::ThemeName) => "Theme name",
        Some(TextTarget::ThemeColor(_)) => "Color value",
        Some(TextTarget::BridgeName) => "Profile name",
        Some(TextTarget::FixSearch) => "IGDB search",
        Some(TextTarget::NewCollectionName) => "New collection name",
        Some(TextTarget::LaunchArgs) => "Launch arguments",
        Some(TextTarget::ManualTitle) => "Game title",
        Some(TextTarget::DataPath) => "Export / import file",
        Some(TextTarget::NewTagName) => "New tag name",
        Some(TextTarget::GameNotes) => "Game notes",
        Some(TextTarget::NewSmartName) => "Smart collection name",
        Some(TextTarget::NewBulkTagName) => "New tag name",
        None => "Text",
    };
    ui.add_space(26.0);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new("On-screen keyboard")
                .color(theme.colors.accent)
                .size(theme.fonts.title_size),
        );
        ui.label(
            RichText::new(target_label)
                .color(theme.colors.muted_text)
                .size(theme.fonts.small_size),
        );
        ui.add_space(8.0);

        let panel_width = 8.0 * 98.0 + 7.0 * 8.0 + 48.0;
        let frame = egui::Frame::new()
            .fill(theme.colors.panel)
            .stroke(Stroke::new(2.0, theme.colors.accent.gamma_multiply(0.8)))
            .corner_radius(theme.corner_radius())
            .inner_margin(egui::Margin::same(16));
        frame.show(ui, |ui| {
            ui.set_width(panel_width);
            // Current text line.
            ui.horizontal(|ui| {
                ui.label(RichText::new("Text:").color(theme.colors.muted_text));
                let shown = if state.buffer.is_empty() {
                    " ".to_string()
                } else {
                    format!("{}_", state.buffer)
                };
                ui.label(
                    RichText::new(shown)
                        .color(theme.colors.text)
                        .size(theme.fonts.body_size),
                );
            });
            ui.add_space(8.0);
            let mut activated: Option<OskKey> = None;
            let mut any_focused = false;
            for row in 0..ROWS {
                ui.horizontal(|ui| {
                    for col in 0..COLS {
                        let index = grid_index(row, col).unwrap_or(0);
                        let key = key_at(index).unwrap_or(OskKey::Space);
                        let label = key_label(key, state.shift);
                        let active = key == OskKey::Shift && state.shift;
                        let (_, response, focused) = key_rect(ui, theme, index, &label, active);
                        if state.pending_focus == Some(index) {
                            response.request_focus();
                            state.pending_focus = None;
                        }
                        if focused {
                            state.focused = index;
                            any_focused = true;
                        }
                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if response.clicked() {
                            response.request_focus();
                            activated = Some(key);
                        } else if focused && enter {
                            activated = Some(key);
                        }
                        ui.add_space(8.0);
                    }
                });
                ui.add_space(8.0);
            }
            if !any_focused && state.pending_focus.is_none() {
                // The focus left the grid (for example after the keyboard
                // opened): put it back on the last key used.
                state.pending_focus = Some(state.focused);
            }
            if let Some(key) = activated {
                apply_key(state, key);
            }
        });

        ui.add_space(10.0);
        ui.label(
            RichText::new("D-pad / stick: move  ·  A: type  ·  B: delete  ·  Start: done")
                .color(theme.colors.muted_text)
                .size(theme.fonts.small_size),
        );
    });
}

/// Hash helper so the keyboard screen has a stable egui-pad screen salt.
#[allow(dead_code)]
pub fn screen_salt() -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "ezf_osk".hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_index_math() {
        assert_eq!(grid_pos(0), (0, 0));
        assert_eq!(grid_pos(7), (0, 7));
        assert_eq!(grid_pos(8), (1, 0));
        assert_eq!(grid_pos(KEY_COUNT - 1), (ROWS - 1, COLS - 1));
        assert_eq!(grid_index(2, 5), Some(21));
        assert_eq!(grid_index(ROWS, 0), None);
        assert_eq!(grid_index(0, COLS), None);
        assert_eq!(key_at(0), Some(OskKey::Char('a')));
        assert_eq!(key_at(KEY_COUNT - 8), Some(OskKey::Space));
        assert_eq!(key_at(KEY_COUNT - 1), Some(OskKey::Char('?')));
        assert_eq!(key_at(KEY_COUNT), None);
        // Every key is reachable and the control keys are present.
        let keys: Vec<OskKey> = (0..KEY_COUNT).filter_map(key_at).collect();
        assert_eq!(keys.len(), KEY_COUNT);
        for wanted in [
            OskKey::Space,
            OskKey::Backspace,
            OskKey::Clear,
            OskKey::Shift,
            OskKey::Done,
            OskKey::Cancel,
        ] {
            assert!(keys.contains(&wanted), "missing {wanted:?}");
        }
    }

    #[test]
    fn focus_moves_and_wraps() {
        assert_eq!(move_focus(0, 0, 1), 1);
        assert_eq!(move_focus(0, 0, -1), 7, "left wraps to the end of the row");
        assert_eq!(move_focus(7, 0, 1), 0, "right wraps to the start");
        assert_eq!(move_focus(0, 1, 0), 8);
        assert_eq!(move_focus(0, -1, 0), (ROWS - 1) * COLS, "up wraps to the bottom");
        assert_eq!(move_focus((ROWS - 1) * COLS, 1, 0), 0);
    }

    #[test]
    fn text_editing_shift_backspace_clear() {
        let mut state = OskState::open(TextTarget::Search, String::new());
        apply_key(&mut state, OskKey::Shift);
        assert!(state.shift);
        apply_key(&mut state, OskKey::Char('p'));
        assert_eq!(state.buffer, "P");
        assert!(!state.shift, "shift goes off after one letter");
        apply_key(&mut state, OskKey::Char('o'));
        apply_key(&mut state, OskKey::Space);
        apply_key(&mut state, OskKey::Char('2'));
        assert_eq!(state.buffer, "Po 2");
        assert_eq!(key_label(OskKey::Char('a'), true), "A");
        assert_eq!(key_label(OskKey::Char('a'), false), "a");

        backspace(&mut state);
        assert_eq!(state.buffer, "Po ");
        apply_key(&mut state, OskKey::Backspace);
        assert_eq!(state.buffer, "Po");
        type_text(&mut state, "rtal");
        assert_eq!(state.buffer, "Portal");
        apply_key(&mut state, OskKey::Clear);
        assert!(state.buffer.is_empty());
        apply_key(&mut state, OskKey::Done);
        assert!(state.done);
        assert!(!state.cancel);

        let mut cancelled = OskState::open(TextTarget::Search, "old".into());
        cancelled.buffer.push('!');
        apply_key(&mut cancelled, OskKey::Cancel);
        assert!(cancelled.cancel);
        assert_eq!(cancelled.original, "old");
    }

    #[test]
    fn field_ids_round_trip() {
        for target in [
            TextTarget::Search,
            TextTarget::IgdbId,
            TextTarget::IgdbSecret,
            TextTarget::ThemeName,
            TextTarget::ThemeColor(0),
            TextTarget::ThemeColor(6),
            TextTarget::BridgeName,
            TextTarget::FixSearch,
            TextTarget::NewCollectionName,
            TextTarget::LaunchArgs,
            TextTarget::ManualTitle,
            TextTarget::DataPath,
            TextTarget::NewTagName,
            TextTarget::GameNotes,
            TextTarget::NewSmartName,
            TextTarget::NewBulkTagName,
        ] {
            assert_eq!(target_for_id(field_id(target)), Some(target));
        }
        assert_eq!(target_for_id(Id::unique("something_else")), None);
    }
}
