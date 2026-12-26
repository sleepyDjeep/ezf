//! Sort and filter overlay for the library.
//!
//! One overlay screen: sort options, Group by series, then multi-select
//! filters (source, genre, publisher, status, tags, played, rating, release
//! decade, missing). Picking a sort option applies it and returns to the
//! library. Accept on a filter toggles it and keeps the overlay open. Back
//! (B / Escape) closes the overlay.

use crate::screens::filter_ui::{category_label, draw_filter_toggles, toggle_option};
use crate::screens::library::{sort_label, LibraryEffect, LibraryState};
use crate::theme::Theme;
use crate::widgets;
use eframe::egui::{self, RichText};
use egui_pad::EguiPad;
use ezf_core::model::{GameEntry, SortKey};

/// Draw the sort/filter overlay into `ui`.
pub fn draw(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    state: &mut LibraryState,
    effects: &mut Vec<LibraryEffect>,
) {
    egui::ScrollArea::vertical()
        .id_salt("sort_filter_scroll")
        .show(ui, |ui| {
            ui.add_space(8.0);
            ui.heading("Sort & Filter");
            ui.label(
                RichText::new("Accept toggles a filter and keeps this panel open. Back closes it.")
                    .color(theme.colors.muted_text)
                    .size(theme.fonts.small_size),
            );
            ui.add_space(8.0);

            // ---- Sort ----
            category_label(ui, theme, "SORT BY");
            EguiPad::group(ui, "sort_options", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for key in SortKey::ALL {
                        let active = state.sort == key;
                        let label = if active {
                            format!("● {}", sort_label(key))
                        } else {
                            sort_label(key).to_string()
                        };
                        let id = egui::Id::unique(("ezf_sort_option", key.as_str()));
                        let response = widgets::nav_button(ui, theme, id, &label, None, active);
                        if widgets::is_accepted(ui, &response) {
                            state.set_sort(key, entries);
                            effects.push(LibraryEffect::SaveSetting {
                                key: "sort".into(),
                                value: key.as_str().to_string(),
                            });
                            effects.push(LibraryEffect::CloseOverlay);
                        }
                    }
                });
            });
            if state.group_series {
                ui.label(
                    RichText::new("Sort is paused while Group by series is on.")
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                );
            }
            ui.add_space(10.0);

            // ---- Group by series ----
            category_label(ui, theme, "GROUP");
            ui.label("Group by series");
            EguiPad::group(ui, "filter_group_series", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (on, label) in [(false, "Off"), (true, "On")] {
                        let active = state.group_series == on;
                        let salt = format!("ezf_group_series_{label}");
                        if toggle_option(ui, theme, &salt, label, active) && !active {
                            state.group_series = on;
                            effects.push(LibraryEffect::SaveSetting {
                                key: "group_series".into(),
                                value: if on { "on" } else { "off" }.into(),
                            });
                            effects.push(LibraryEffect::CloseOverlay);
                        }
                    }
                });
            });
            ui.add_space(10.0);

            // ---- Filters ----
            let active_count = state.filter.chips().len();
            let filter_heading = if active_count > 0 {
                format!("FILTERS (inside the current view) · {active_count} active")
            } else {
                "FILTERS (inside the current view)".to_string()
            };
            category_label(ui, theme, &filter_heading);
            let clear = widgets::button(ui, theme, "Clear all filters");
            if widgets::is_accepted(ui, &clear) {
                state.filter.clear();
            }

            ui.add_space(6.0);
            let tag_names: Vec<String> = state.tags.iter().map(|t| t.name.clone()).collect();
            draw_filter_toggles(ui, theme, entries, &mut state.filter, &tag_names);

            ui.add_space(10.0);
            EguiPad::group(ui, "filter_actions", |ui| {
                ui.horizontal(|ui| {
                    let response = widgets::button(ui, theme, "Clear all filters");
                    if widgets::is_accepted(ui, &response) {
                        state.filter.clear();
                    }
                    let response = widgets::button(ui, theme, "Back to library");
                    if widgets::is_accepted(ui, &response) {
                        effects.push(LibraryEffect::CloseOverlay);
                    }
                });
            });
            ui.add_space(12.0);
        });
}
