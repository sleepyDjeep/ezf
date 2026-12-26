//! Smart collection editor screen: name field (OSK), the same filter toggles
//! as the sort/filter overlay, and Save / Cancel / Delete.

use crate::screens::filter_ui::{category_label, draw_filter_toggles};
use crate::screens::library::{GameFilter, LibraryEffect, LibraryState};
use crate::screens::osk::{self, TextTarget};
use crate::theme::Theme;
use crate::widgets;
use eframe::egui::{self, RichText};
use egui_pad::EguiPad;
use ezf_core::model::GameEntry;

/// Validate the draft: trimmed non-empty name and at least one rule.
pub fn validate(name: &str, rules: &GameFilter) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A smart collection needs a name.".into());
    }
    if !rules.is_active() {
        return Err("Pick at least one rule.".into());
    }
    Ok(name.to_string())
}

/// Draw the smart collection editor into `ui`.
pub fn draw(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    state: &mut LibraryState,
    effects: &mut Vec<LibraryEffect>,
) {
    let tag_names: Vec<String> = state.tags.iter().map(|t| t.name.clone()).collect();
    let Some(draft) = state.smart_draft.as_mut() else {
        effects.push(LibraryEffect::CloseOverlay);
        return;
    };
    egui::ScrollArea::vertical()
        .id_salt("smart_collection_scroll")
        .show(ui, |ui| {
            ui.add_space(8.0);
            ui.heading(if draft.id.is_some() {
                "Edit smart collection"
            } else {
                "New smart collection"
            });
            ui.label(
                RichText::new(
                    "Games join this collection by the rules below. Status, tags, and other values can change at any time.",
                )
                .color(theme.colors.muted_text)
                .size(theme.fonts.small_size),
            );
            ui.add_space(8.0);

            ui.label("Name");
            let name_response = ui.add(
                egui::TextEdit::singleline(&mut draft.name)
                    .id(osk::field_id(TextTarget::NewSmartName))
                    .hint_text("Collection name")
                    .desired_width(360.0),
            );
            if draft.pending_focus {
                name_response.request_focus();
                draft.pending_focus = false;
            }
            osk::keyboard_hint(ui, theme);
            if let Some(error) = &draft.error {
                ui.label(
                    RichText::new(error)
                        .color(theme.colors.focus_ring)
                        .size(theme.fonts.small_size),
                );
            }
            ui.add_space(8.0);

            category_label(ui, theme, "RULES");
            draw_filter_toggles(ui, theme, entries, &mut draft.rules, &tag_names);

            ui.add_space(10.0);
            EguiPad::group(ui, "smart_actions", |ui| {
                ui.horizontal_wrapped(|ui| {
                    let save = widgets::button(ui, theme, "Save");
                    if widgets::is_accepted(ui, &save) {
                        match validate(&draft.name, &draft.rules) {
                            Ok(name) => {
                                draft.error = None;
                                effects.push(LibraryEffect::SaveSmartCollection {
                                    id: draft.id,
                                    name,
                                    rules: draft.rules.clone(),
                                });
                                effects.push(LibraryEffect::CloseOverlay);
                            }
                            Err(error) => draft.error = Some(error),
                        }
                    }
                    let cancel = widgets::button(ui, theme, "Cancel");
                    if widgets::is_accepted(ui, &cancel) {
                        effects.push(LibraryEffect::CloseOverlay);
                    }
                    if let Some(id) = draft.id {
                        if draft.delete_confirm {
                            let confirm = widgets::button(ui, theme, "Confirm delete");
                            if widgets::is_accepted(ui, &confirm) {
                                effects.push(LibraryEffect::DeleteSmartCollection(id));
                                effects.push(LibraryEffect::CloseOverlay);
                            }
                            let keep = widgets::button(ui, theme, "Cancel");
                            if widgets::is_accepted(ui, &keep) {
                                draft.delete_confirm = false;
                            }
                        } else {
                            let delete = widgets::button(ui, theme, "Delete");
                            if widgets::is_accepted(ui, &delete) {
                                draft.delete_confirm = true;
                            }
                        }
                    }
                });
            });
            ui.add_space(12.0);
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::library::PlayedFilter;

    #[test]
    fn validate_checks_name_and_rules() {
        let rules = GameFilter {
            played: PlayedFilter::Unplayed,
            ..GameFilter::default()
        };
        assert_eq!(
            validate("  GOG picks ", &rules),
            Ok("GOG picks".to_string())
        );
        assert_eq!(
            validate("  ", &rules),
            Err("A smart collection needs a name.".into())
        );
        assert_eq!(
            validate("Name", &GameFilter::default()),
            Err("Pick at least one rule.".into())
        );
    }
}
