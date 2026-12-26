//! Input mapping.
//!
//! Keyboard and gamepad both come through egui-pad:
//! - Move: arrow keys / D-pad / left stick (egui-pad moves the focus itself)
//! - Accept: Enter / Space / gamepad A (egui-pad presses the focused widget)
//! - Back, Menu, View, Previous view, Next view: handled here
//!
//! A mouse click also moves focus to the clicked widget (the widgets call
//! `request_focus`). The last device used decides which button hints show.

use eframe::egui;
use egui_pad::{Action, Direction, EguiPad, FeedbackSource};

/// The device used most recently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Gamepad,
    Keyboard,
    Mouse,
}

/// The app-level actions. Move and Accept are applied by egui-pad; the rest
/// are taken with the functions below.
#[allow(dead_code)] // full list of actions; the library screen uses the rest
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppAction {
    Move(Direction),
    Accept,
    Back,
    Menu,
    View,
    PreviousView,
    NextView,
}

/// Track the last device used and whether a gamepad is connected.
#[derive(Debug, Clone)]
pub struct InputState {
    pub last_device: Device,
    pub gamepad_connected: bool,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            last_device: Device::Keyboard,
            gamepad_connected: false,
        }
    }
}

impl InputState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Read this frame's input and update the last device used.
    pub fn update(&mut self, ctx: &egui::Context) {
        let (key, pointer) = ctx.input(|i| {
            // egui-pad turns gamepad directions and A into arrow / Enter key
            // events with no physical_key. Do not count those as keyboard use,
            // or the hint bar switches to the keyboard after a gamepad press.
            let key = i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        pressed: true,
                        physical_key: Some(_),
                        ..
                    }
                )
            });
            let pointer = i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::PointerButton {
                        pressed: true,
                        ..
                    }
                )
            });
            (key, pointer)
        });
        if pointer {
            self.last_device = Device::Mouse;
        }
        if key {
            self.last_device = Device::Keyboard;
        }
        // Feedback comes from egui-pad and knows the real source. A gamepad
        // activate also injects an Enter key, so gamepad wins over keyboard.
        for event in EguiPad::feedback(ctx) {
            match event.source {
                FeedbackSource::Gamepad => self.last_device = Device::Gamepad,
                FeedbackSource::Keyboard => {
                    if self.last_device != Device::Gamepad {
                        self.last_device = Device::Keyboard;
                    }
                }
            }
        }
        self.gamepad_connected = EguiPad::gamepad_connected(ctx);
    }
}

/// Back (gamepad B / Escape). Returns true when triggered this frame.
pub fn take_back(ctx: &egui::Context) -> bool {
    let taken = EguiPad::handle(ctx, Action::Back);
    if taken {
        crate::sound::play(crate::sound::Sound::Back);
    }
    taken
}

/// Menu (gamepad Start / Alt+M).
pub fn take_menu(ctx: &egui::Context) -> bool {
    let handled = EguiPad::handle(ctx, Action::Menu);
    // While a text field is being edited, egui-pad gives every key except
    // Escape to the text, so Alt+M never becomes Action::Menu. Check the raw
    // key event too, so Start / Alt+M still opens EZF's on-screen keyboard.
    let alt_m = ctx.input(|i| {
        i.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key: egui::Key::M,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.alt
                    && !modifiers.ctrl
                    && !modifiers.command
                    && !modifiers.mac_cmd
            )
        })
    });
    handled || alt_m
}

/// View / secondary action (gamepad Select / Alt+V).
#[allow(dead_code)] // used from Phase 5 on
pub fn take_view(ctx: &egui::Context) -> bool {
    EguiPad::handle(ctx, Action::View)
}

/// Previous view (gamepad LB / Alt+Left).
pub fn take_previous_view(ctx: &egui::Context) -> bool {
    EguiPad::handle(ctx, Action::PreviousTab)
}

/// Next view (gamepad RB / Alt+Right).
pub fn take_next_view(ctx: &egui::Context) -> bool {
    EguiPad::handle(ctx, Action::NextTab)
}

/// True when Back and Start are both held on an XInput pad.
pub fn start_back_held() -> bool {
    let (back, start) = crate::bridge::held_start_back();
    back && start
}

/// True when keyboard, mouse, or gamepad input arrived this frame.
pub fn any_input(ctx: &egui::Context) -> bool {
    let event = ctx.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                egui::Event::Key { pressed: true, .. }
                    | egui::Event::PointerButton { pressed: true, .. }
                    | egui::Event::MouseWheel { .. }
                    | egui::Event::PointerMoved(_)
            )
        })
    });
    event || !EguiPad::feedback(ctx).is_empty()
}

/// A button combo that must stay held for `hold_secs`. Fires once per hold.
#[derive(Debug, Clone, Default)]
pub struct HoldTimer {
    started: Option<f64>,
    fired: bool,
}

impl HoldTimer {
    pub fn update(&mut self, now: f64, held: bool, hold_secs: f64) -> bool {
        if !held {
            self.started = None;
            self.fired = false;
            return false;
        }
        let start = *self.started.get_or_insert(now);
        if !self.fired && now - start >= hold_secs.max(0.0) {
            self.fired = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_timer_fires_after_the_hold_time() {
        let mut timer = HoldTimer::default();
        assert!(!timer.update(10.0, true, 2.0));
        assert!(!timer.update(11.9, true, 2.0));
        assert!(timer.update(12.0, true, 2.0));
        assert!(!timer.update(13.0, true, 2.0), "fires only once per hold");
        assert!(!timer.update(14.0, false, 2.0));
        assert!(!timer.update(15.0, true, 2.0), "a new hold starts from zero");
        assert!(timer.update(17.0, true, 2.0));
    }

    #[test]
    fn hold_timer_short_press_does_not_fire() {
        let mut timer = HoldTimer::default();
        assert!(!timer.update(0.0, true, 2.0));
        assert!(!timer.update(1.5, false, 2.0));
        assert!(!timer.update(2.0, true, 2.0));
        assert!(!timer.update(3.0, true, 2.0));
        assert!(timer.update(4.0, true, 2.0));
    }

    fn raw_frame(
        ctx: &egui::Context,
        time: &mut f64,
        events: Vec<egui::Event>,
        text: &mut String,
        field: egui::Id,
    ) -> bool {
        *time += 1.0 / 60.0;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 300.0),
            )),
            time: Some(*time),
            focused: true,
            events,
            ..Default::default()
        };
        let mut menu = false;
        let output = ctx.run_ui(raw, |ui| {
            if take_menu(ui.ctx()) {
                menu = true;
                // Like the app: the normal screen is not drawn when the
                // on-screen keyboard opens, so the text event cannot reach it.
                return;
            }
            egui::CentralPanel::default().show(ui, |ui| {
                let response = ui
                    .add(egui::TextEdit::singleline(text).id(field).desired_width(280.0));
                if response.clicked() {
                    response.request_focus();
                }
            });
        });
        output.drop_without_applying_deltas();
        menu
    }

    fn enter_editing(
        ctx: &egui::Context,
        time: &mut f64,
        text: &mut String,
        field: egui::Id,
    ) {
        ctx.memory_mut(|m| m.request_focus(field));
        for _ in 0..2 {
            raw_frame(ctx, time, vec![], text, field);
        }
        assert_eq!(ctx.memory(|m| m.focused()), Some(field));
        // Enter on a focused text field starts editing in egui-pad.
        raw_frame(
            ctx,
            time,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: Some(egui::Key::Enter),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            text,
            field,
        );
        raw_frame(ctx, time, vec![], text, field);
    }

    fn key_m(modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key: egui::Key::M,
            physical_key: Some(egui::Key::M),
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn alt_m_opens_menu_while_a_text_field_is_editing() {
        let ctx = egui::Context::default();
        EguiPad::install(&ctx, egui_pad::PadConfig::directional_first());
        let field = crate::screens::osk::field_id(crate::screens::osk::TextTarget::Search);
        let mut text = String::from("abc");
        let mut time = 0.0;
        enter_editing(&ctx, &mut time, &mut text, field);
        assert!(EguiPad::is_editing_text(&ctx), "the field is editing");

        // Alt+M while editing: egui-pad leaves the key to the text, but the
        // shortcut helper still reports Menu. The normal screen is skipped,
        // so the paired text event does not add `m` to the field.
        let menu = raw_frame(
            &ctx,
            &mut time,
            vec![key_m(egui::Modifiers::ALT), egui::Event::Text("m".into())],
            &mut text,
            field,
        );
        assert!(menu, "Alt+M is a menu shortcut while editing");
        assert_eq!(text, "abc", "the m is not typed into the field");
    }

    #[test]
    fn plain_m_still_types_while_a_text_field_is_editing() {
        let ctx = egui::Context::default();
        EguiPad::install(&ctx, egui_pad::PadConfig::directional_first());
        let field = crate::screens::osk::field_id(crate::screens::osk::TextTarget::Search);
        let mut text = String::from("abc");
        let mut time = 0.0;
        enter_editing(&ctx, &mut time, &mut text, field);
        assert!(EguiPad::is_editing_text(&ctx));

        let menu = raw_frame(
            &ctx,
            &mut time,
            vec![key_m(egui::Modifiers::NONE), egui::Event::Text("m".into())],
            &mut text,
            field,
        );
        assert!(!menu, "plain m is text, not the menu shortcut");
        assert_eq!(text, "abcm");
    }
}
