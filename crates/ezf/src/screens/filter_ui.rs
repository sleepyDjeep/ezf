//! Shared filter toggle controls, used by the sort/filter overlay and by the
//! smart collection editor so both screens edit the same `GameFilter`.

use crate::screens::library::{all_decades, all_genres, all_publishers, GameFilter, PlayedFilter, RatingFilter};
use crate::theme::Theme;
use crate::widgets;
use eframe::egui::{self, RichText};
use egui_pad::EguiPad;
use ezf_core::model::{GameEntry, GameStatus, Source};

/// One toggle option: `✓ label` when on, plain label when off. Returns true
/// when accepted.
pub fn toggle_option(ui: &mut egui::Ui, theme: &Theme, salt: &str, label: &str, active: bool) -> bool {
    let text = if active {
        format!("✓ {label}")
    } else {
        label.to_string()
    };
    let id = egui::Id::unique(salt);
    let response = widgets::nav_button(ui, theme, id, &text, None, active);
    widgets::is_accepted(ui, &response)
}

pub fn category_label(ui: &mut egui::Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .color(theme.colors.muted_text)
            .size(theme.fonts.small_size),
    );
}

/// Draw every filter category for `filter`: source, genre, publisher, status,
/// tags, played, rating, release decade, and missing. `tag_names` are the tag
/// names in the library.
pub fn draw_filter_toggles(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    filter: &mut GameFilter,
    tag_names: &[String],
) {
    ui.label("Source");
    EguiPad::group(ui, "filter_source", |ui| {
        ui.horizontal_wrapped(|ui| {
            for source in Source::ALL {
                let active = filter.sources.contains(&source);
                let salt = format!("ezf_source_option_{}", source.as_str());
                if toggle_option(ui, theme, &salt, &source.to_string(), active) {
                    filter.toggle_source(source);
                }
            }
        });
    });

    ui.add_space(6.0);
    ui.label("Genre");
    let genres = all_genres(entries);
    EguiPad::group(ui, "filter_genre", |ui| {
        ui.horizontal_wrapped(|ui| {
            for genre in &genres {
                let active = filter.genres.contains(genre);
                let salt = format!("ezf_genre_option_{genre}");
                if toggle_option(ui, theme, &salt, genre, active) {
                    filter.toggle_genre(genre.clone());
                }
            }
            if genres.is_empty() {
                ui.label(
                    RichText::new("No genres yet. Fetch metadata first.")
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                );
            }
        });
    });

    ui.add_space(6.0);
    ui.label("Publisher");
    let publishers = all_publishers(entries);
    EguiPad::group(ui, "filter_publisher", |ui| {
        ui.horizontal_wrapped(|ui| {
            for publisher in &publishers {
                let active = filter.publishers.contains(publisher);
                let salt = format!("ezf_publisher_option_{publisher}");
                if toggle_option(ui, theme, &salt, publisher, active) {
                    filter.toggle_publisher(publisher.clone());
                }
            }
            if publishers.is_empty() {
                ui.label(
                    RichText::new("No publishers yet. Fetch metadata first.")
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                );
            }
        });
    });

    ui.add_space(6.0);
    ui.label("Status");
    EguiPad::group(ui, "filter_status", |ui| {
        ui.horizontal_wrapped(|ui| {
            for status in GameStatus::ALL {
                let active = filter.statuses.contains(&status);
                let salt = format!("ezf_status_option_{}", status.as_str());
                if toggle_option(ui, theme, &salt, status.label(), active) {
                    filter.toggle_status(status);
                }
            }
        });
    });

    ui.add_space(6.0);
    ui.label("Tags");
    EguiPad::group(ui, "filter_tag", |ui| {
        ui.horizontal_wrapped(|ui| {
            for name in tag_names {
                let active = filter.tags.contains(name);
                let salt = format!("ezf_tag_option_{name}");
                if toggle_option(ui, theme, &salt, name, active) {
                    filter.toggle_tag(name.clone());
                }
            }
            if tag_names.is_empty() {
                ui.label(
                    RichText::new("No tags yet. Add tags on a game's details screen.")
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                );
            }
        });
    });

    ui.add_space(6.0);
    ui.label("Played");
    EguiPad::group(ui, "filter_played", |ui| {
        ui.horizontal_wrapped(|ui| {
            for (option, label) in [
                (PlayedFilter::Any, "Any"),
                (PlayedFilter::Played, "Played"),
                (PlayedFilter::Unplayed, "Unplayed"),
            ] {
                let active = filter.played == option;
                let salt = format!("ezf_played_option_{label}");
                if toggle_option(ui, theme, &salt, label, active) {
                    filter.played = if option == PlayedFilter::Any || active {
                        PlayedFilter::Any
                    } else {
                        option
                    };
                }
            }
        });
    });

    ui.add_space(6.0);
    ui.label("My rating");
    EguiPad::group(ui, "filter_rating", |ui| {
        ui.horizontal_wrapped(|ui| {
            let mut choices: Vec<(RatingFilter, String)> =
                vec![(RatingFilter::Any, "Any".into())];
            for stars in 1..=5u8 {
                choices.push((RatingFilter::AtLeast(stars), format!("{stars}★+")));
            }
            choices.push((RatingFilter::Unrated, "Unrated".into()));
            for (option, label) in choices {
                let active = filter.rating == option;
                let salt = format!("ezf_rating_option_{label}");
                if toggle_option(ui, theme, &salt, &label, active) {
                    filter.rating = if option == RatingFilter::Any || active {
                        RatingFilter::Any
                    } else {
                        option
                    };
                }
            }
        });
    });

    ui.add_space(6.0);
    ui.label("Release");
    let decades = all_decades(entries);
    EguiPad::group(ui, "filter_decade", |ui| {
        ui.horizontal_wrapped(|ui| {
            let active = filter.decade.is_none();
            if toggle_option(ui, theme, "ezf_decade_option_any", "Any", active) {
                filter.decade = None;
            }
            for decade in &decades {
                let active = filter.decade == Some(*decade);
                let label = format!("{decade}s");
                let salt = format!("ezf_decade_option_{decade}");
                if toggle_option(ui, theme, &salt, &label, active) {
                    filter.decade = if active { None } else { Some(*decade) };
                }
            }
            if decades.is_empty() {
                ui.label(
                    RichText::new("No release dates yet. Fetch metadata first.")
                        .color(theme.colors.muted_text)
                        .size(theme.fonts.small_size),
                );
            }
        });
    });

    ui.add_space(6.0);
    ui.label("Missing");
    EguiPad::group(ui, "filter_missing", |ui| {
        ui.horizontal_wrapped(|ui| {
            let active = !filter.missing_only;
            if toggle_option(ui, theme, "ezf_missing_option_any", "Any", active) {
                filter.missing_only = false;
            }
            let active = filter.missing_only;
            if toggle_option(ui, theme, "ezf_missing_option_only", "Missing only", active) {
                filter.missing_only = !filter.missing_only;
            }
        });
    });
}
