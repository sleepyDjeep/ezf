//! Controller bridge profile editor: one row per pad input, with the output
//! the bridge sends for it.
//!
//! On a focused row, Accept captures the next key press or mouse click.
//! Left/right cycles through the output list. Works with keyboard and gamepad
//! only; typing the profile name uses the keyboard.

use crate::screens::library::LibraryEffect;
use crate::screens::osk::{self, TextTarget};
use crate::theme::Theme;
use crate::widgets;
use eframe::egui::{self, Event, Id, Key, PointerButton, RichText};
use egui_pad::EguiPad;
use ezf_core::model::{BridgeProfile, KeyOutput, PadInput};

/// State of the profile editor screen.
#[derive(Debug, Clone)]
pub struct BridgeEditorState {
    /// The profile being edited. `id == 0` is a new profile.
    pub profile: BridgeProfile,
    /// Pad input waiting for a key press or mouse click.
    pub capturing: Option<PadInput>,
    /// After a mouse-button capture, ignore clicks until the pointer is idle
    /// again so the release that set the binding does not start a new capture.
    pub ignore_click: bool,
    pub status: String,
    pub pending_focus: Option<String>,
}

impl Default for BridgeEditorState {
    fn default() -> Self {
        Self {
            profile: BridgeProfile::builtin_default(),
            capturing: None,
            ignore_click: false,
            status: String::new(),
            pending_focus: Some("name".into()),
        }
    }
}

impl BridgeEditorState {
    /// Start a new custom profile with the current mapping as a base.
    pub fn new_profile() -> Self {
        let mut profile = BridgeProfile::builtin_default();
        profile.id = 0;
        profile.builtin = false;
        profile.name = "My bridge profile".into();
        Self {
            profile,
            capturing: None,
            ignore_click: false,
            status: "Change the name and the mapping, then press Save.".into(),
            pending_focus: Some("name".into()),
        }
    }

    /// Edit an existing custom profile.
    pub fn edit(profile: BridgeProfile) -> Self {
        Self {
            profile,
            capturing: None,
            ignore_click: false,
            status: "Change the mapping, then press Save.".into(),
            pending_focus: Some("row:A".into()),
        }
    }

    /// Cycle the output of one pad input (left = -1, right = +1).
    pub fn cycle(&mut self, input: PadInput, step: i32) {
        let next = self.profile.output(input).cycle_next(step);
        self.profile.set_output(input, next);
    }

    /// Take a captured egui key event. Returns true when the capture ended.
    pub fn capture_key(&mut self, key: Key) -> bool {
        let Some(input) = self.capturing else {
            return false;
        };
        if key == Key::Escape {
            self.capturing = None;
            self.status = "Capture cancelled.".into();
            return true;
        }
        let Some(output) = output_from_egui_key(key) else {
            self.status = "That key cannot be used. Press a letter, digit, arrow, Space, Tab, Enter, or Backspace.".into();
            return false;
        };
        self.profile.set_output(input, output);
        self.capturing = None;
        self.status = format!("{} is now {}.", input.label(), output.label());
        true
    }

    /// Take a captured mouse button. Returns true when the capture ended.
    pub fn capture_mouse(&mut self, primary: bool) -> bool {
        let Some(input) = self.capturing else {
            return false;
        };
        let output = if primary {
            KeyOutput::MouseLeft
        } else {
            KeyOutput::MouseRight
        };
        self.profile.set_output(input, output);
        self.capturing = None;
        self.ignore_click = true;
        self.status = format!("{} is now {}.", input.label(), output.label());
        true
    }
}

/// Map an egui key to a bridge output. Shift, Ctrl, and similar modifier keys
/// have no egui key value, so they cannot be captured here.
pub fn output_from_egui_key(key: Key) -> Option<KeyOutput> {
    use ezf_core::model::key_vk;
    let name = match key {
        Key::A => "A",
        Key::B => "B",
        Key::C => "C",
        Key::D => "D",
        Key::E => "E",
        Key::F => "F",
        Key::G => "G",
        Key::H => "H",
        Key::I => "I",
        Key::J => "J",
        Key::K => "K",
        Key::L => "L",
        Key::M => "M",
        Key::N => "N",
        Key::O => "O",
        Key::P => "P",
        Key::Q => "Q",
        Key::R => "R",
        Key::S => "S",
        Key::T => "T",
        Key::U => "U",
        Key::V => "V",
        Key::W => "W",
        Key::X => "X",
        Key::Y => "Y",
        Key::Z => "Z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::Space => "Space",
        Key::Tab => "Tab",
        Key::Enter => "Enter",
        Key::Backspace => "Backspace",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        _ => return None,
    };
    key_vk(name).map(KeyOutput::Key)
}

fn row_key(input: PadInput) -> String {
    format!("row:{}", input.as_str())
}

/// Draw the profile editor.
pub fn draw(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut BridgeEditorState,
    effects: &mut Vec<LibraryEffect>,
) {
    let pending = state.pending_focus.take();
    let mut save = false;
    let mut back = false;

    ui.add_space(6.0);
    ui.heading("Bridge profile");
    ui.label(
        RichText::new("Select a row and press Accept to capture a key or mouse button. Left and right on a row cycle the output list.")
            .color(theme.colors.muted_text)
            .size(theme.fonts.small_size),
    );
    if let Some(input) = state.capturing {
        ui.label(
            RichText::new(format!(
                "Press a key, or click a mouse button, for {}. Esc cancels.",
                input.label()
            ))
            .color(theme.colors.focus_ring)
            .size(theme.fonts.body_size),
        );
    } else if !state.status.is_empty() {
        ui.label(
            RichText::new(&state.status)
                .color(theme.colors.muted_text)
                .size(theme.fonts.small_size),
        );
    }
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        ui.label("Name");
        let response = ui.add(
            egui::TextEdit::singleline(&mut state.profile.name)
                .id(osk::field_id(TextTarget::BridgeName))
                .hint_text("Profile name")
                .desired_width(320.0),
        );
        osk::keyboard_hint(ui, theme);
        if pending.as_deref() == Some("name") {
            response.request_focus();
        }
    });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        let mode_label = format!("Output: {}", state.profile.output_mode.label());
        let mode_button = widgets::button(ui, theme, &mode_label);
        if pending.as_deref() == Some("output_mode") {
            mode_button.request_focus();
        }
        if widgets::is_accepted(ui, &mode_button) {
            state.profile.output_mode = state.profile.output_mode.cycle_next(1);
            state.status = format!("Output mode: {}.", state.profile.output_mode.label());
        }
        const DEADZONES: [f32; 4] = [0.15, 0.25, 0.35, 0.45];
        let dz = DEADZONES
            .iter()
            .copied()
            .find(|d| *d > state.profile.deadzone + 0.001)
            .unwrap_or(DEADZONES[0]);
        let dz_button = widgets::button(ui, theme, &format!("Deadzone: {:.0}%", state.profile.deadzone * 100.0));
        if pending.as_deref() == Some("deadzone") {
            dz_button.request_focus();
        }
        if widgets::is_accepted(ui, &dz_button) {
            state.profile.deadzone = dz;
        }
        const SENS: [f32; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];
        let sens = SENS
            .iter()
            .copied()
            .find(|s| *s > state.profile.sensitivity + 0.001)
            .unwrap_or(SENS[0]);
        let sens_button = widgets::button(ui, theme, &format!("Sensitivity: x{:.2}", state.profile.sensitivity));
        if pending.as_deref() == Some("sensitivity") {
            sens_button.request_focus();
        }
        if widgets::is_accepted(ui, &sens_button) {
            state.profile.sensitivity = sens;
        }
    });
    ui.label(
        RichText::new("Virtual pad sends an Xbox 360 controller through ViGEmBus. Keyboard and mouse sends keys through Win32. Both work only while a tracked game runs and EZF is in the background.")
            .color(theme.colors.muted_text)
            .size(theme.fonts.small_size),
    );
    if state.profile.builtin {
        ui.label(
            RichText::new("This is the built-in profile. Duplicate it in Settings to change a copy.")
                .color(theme.colors.focus_ring)
                .size(theme.fonts.small_size),
        );
    }
    ui.add_space(6.0);

    // The mouse release that captured a binding must not start a new capture.
    if state.ignore_click
        && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released())
    {
        state.ignore_click = false;
    }

    // A key or mouse click captured for the row that is waiting for one.
    if state.capturing.is_some() {
        let key = ui.input(|i| {
            i.events.iter().find_map(|event| match event {
                Event::Key {
                    key,
                    pressed: true,
                    ..
                } => Some(*key),
                _ => None,
            })
        });
        let mouse = ui.input(|i| {
            if i.pointer.button_pressed(PointerButton::Primary) {
                Some(true)
            } else if i.pointer.button_pressed(PointerButton::Secondary) {
                Some(false)
            } else {
                None
            }
        });
        if let Some(key) = key {
            // Enter and Space also count as Accept; remove the event so the
            // focused row does not start a new capture in the same frame.
            ui.input_mut(|i| {
                i.events.retain(|event| {
                    !matches!(event, Event::Key { key: k, pressed: true, .. } if *k == key)
                });
            });
            state.capture_key(key);
        } else if let Some(primary) = mouse {
            state.capture_mouse(primary);
        }
    }

    let scroll_height = (ui.available_height() - 110.0).max(160.0);
    egui::ScrollArea::vertical()
        .id_salt("bridge_editor_list")
        .max_height(scroll_height)
        .show(ui, |ui| {
            EguiPad::group(ui, "bridge_editor_rows", |ui| {
                for input in PadInput::ALL {
                    let key = row_key(input);
                    let output = state.profile.output(input);
                    let detail = if state.capturing == Some(input) {
                        "Press a key or click...".to_string()
                    } else {
                        output.label()
                    };
                    let id = Id::unique(("ezf_bridge_row", input.as_str()));
                    let response = widgets::list_row(ui, theme, id, input.label(), &detail, None);
                    if pending.as_deref() == Some(key.as_str()) {
                        response.request_focus();
                        response.scroll_to_me(Some(egui::Align::Center));
                    }
                    if widgets::has_focus(ui, &response) && state.capturing.is_none() {
                        // Left/right cycle the output instead of moving focus.
                        let delta = ui.input_mut(|i| {
                            if i.consume_key(egui::Modifiers::NONE, Key::ArrowRight) {
                                1
                            } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft) {
                                -1
                            } else {
                                0
                            }
                        });
                        if delta != 0 {
                            state.cycle(input, delta);
                        }
                    }
                    let keyboard_accept = widgets::has_focus(ui, &response)
                        && ui.input(|i| {
                            i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)
                        });
                    let accepted =
                        keyboard_accept || (response.clicked() && !state.ignore_click);
                    if accepted && !state.profile.builtin && state.capturing.is_none() {
                        state.capturing = Some(input);
                        state.status = format!("Waiting for a key or mouse button for {}...", input.label());
                    }
                    ui.add_space(4.0);
                }
            });
        });

    ui.add_space(6.0);
    EguiPad::group(ui, "bridge_editor_actions", |ui| {
        ui.horizontal(|ui| {
            let save_button = widgets::button(ui, theme, "Save profile");
            if pending.as_deref() == Some("save") {
                save_button.request_focus();
            }
            if widgets::is_accepted(ui, &save_button) && !state.profile.builtin {
                save = true;
            }
            ui.add_space(8.0);
            let back_button = widgets::button(ui, theme, "Back");
            if widgets::is_accepted(ui, &back_button) {
                back = true;
            }
        });
    });

    if save {
        let name = state.profile.name.trim().to_string();
        if name.is_empty() {
            state.status = "A profile needs a name.".into();
        } else if name.chars().any(|c| c.is_control()) {
            state.status = "The profile name contains a control character.".into();
        } else {
            state.capturing = None;
            state.profile.name = name;
            state.status = "Saving...".into();
            effects.push(LibraryEffect::SaveBridgeProfile {
                profile: state.profile.clone(),
            });
        }
    }
    if back {
        effects.push(LibraryEffect::CloseOverlay);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_cycles_and_captures_outputs() {
        let mut state = BridgeEditorState::new_profile();
        assert_eq!(state.profile.id, 0);
        assert!(!state.profile.builtin);
        assert_eq!(state.profile.output(PadInput::A), KeyOutput::Key(0x20));

        state.cycle(PadInput::A, 1);
        assert_ne!(state.profile.output(PadInput::A), KeyOutput::Key(0x20));

        state.capturing = Some(PadInput::A);
        assert!(state.capture_key(Key::Q));
        assert_eq!(state.profile.output(PadInput::A), KeyOutput::Key(0x51));
        assert_eq!(state.capturing, None);

        state.capturing = Some(PadInput::B);
        assert!(state.capture_key(Key::Escape));
        assert_eq!(state.capturing, None);
        assert_eq!(state.profile.output(PadInput::B), KeyOutput::Key(0xA0));

        state.capturing = Some(PadInput::X);
        assert!(!state.capture_key(Key::F1), "unusable keys keep capturing");
        assert_eq!(state.capturing, Some(PadInput::X));
        assert!(state.capture_mouse(true));
        assert_eq!(state.profile.output(PadInput::X), KeyOutput::MouseLeft);
    }

    #[test]
    fn egui_keys_map_to_bridge_keys() {
        assert_eq!(output_from_egui_key(Key::W), Some(KeyOutput::Key(0x57)));
        assert_eq!(output_from_egui_key(Key::Num5), Some(KeyOutput::Key(0x35)));
        assert_eq!(output_from_egui_key(Key::Space), Some(KeyOutput::Key(0x20)));
        assert_eq!(output_from_egui_key(Key::ArrowUp), Some(KeyOutput::Key(0x26)));
        assert_eq!(output_from_egui_key(Key::Tab), Some(KeyOutput::Key(0x09)));
        assert_eq!(output_from_egui_key(Key::F5), None);
    }

    #[test]
    fn cycle_wraps_both_ways() {
        let mut state = BridgeEditorState::edit(BridgeProfile {
            output_mode: ezf_core::model::OutputMode::KeyboardMouse,
            deadzone: 0.25,
            sensitivity: 1.0,
            id: 4,
            name: "Custom".into(),
            builtin: false,
            bindings: BridgeProfile::builtin_bindings(),
        });
        assert_eq!(state.profile.id, 4);
        state.profile.set_output(PadInput::A, KeyOutput::None);
        state.cycle(PadInput::A, 1);
        assert_eq!(state.profile.output(PadInput::A), KeyOutput::Key(0x41), "None wraps to the first key");
        state.cycle(PadInput::A, -1);
        assert_eq!(state.profile.output(PadInput::A), KeyOutput::None);
    }
}
