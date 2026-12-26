//! Attract mode: a slow full-screen slideshow after a period without input
//! on the library. Favorites come first, then Recent, then all other games
//! with art. Any input returns to the library.

use crate::images::ImageLoader;
use crate::screens::library::{background_path_cached, cover_path};
use crate::theme::Theme;
use crate::widgets;
use eframe::egui::{self, RichText};
use ezf_core::model::GameEntry;

/// Seconds each slide stays on screen.
pub const SLIDE_SECS: f64 = 7.0;

/// Tracks the time of the last input.
#[derive(Debug, Clone)]
pub struct IdleTimer {
    pub last_input: f64,
}

impl IdleTimer {
    pub fn new(now: f64) -> Self {
        Self { last_input: now }
    }

    pub fn touch(&mut self, now: f64) {
        self.last_input = now;
    }

    pub fn idle_secs(&self, now: f64) -> f64 {
        (now - self.last_input).max(0.0)
    }

    #[allow(dead_code)]
    pub fn is_due(&self, now: f64, limit_secs: f64) -> bool {
        self.idle_secs(now) >= limit_secs.max(0.0)
    }
}

/// True when attract mode should start on this frame.
pub fn should_start(
    attract_on: bool,
    on_library: bool,
    keyboard_open: bool,
    idle_secs: f64,
    limit_secs: u32,
) -> bool {
    attract_on && on_library && !keyboard_open && idle_secs >= limit_secs as f64
}

fn file_ok(path: Option<&String>) -> bool {
    path.map(|p| !p.trim().is_empty() && std::path::Path::new(p).is_file())
        .unwrap_or(false)
}

/// True when the game itself has cover, background, or header art. The theme
/// background image does not count.
pub fn has_art(entry: &GameEntry) -> bool {
    if cover_path(entry).is_some() || file_ok(entry.prefs.custom_background.as_ref()) {
        return true;
    }
    match &entry.metadata {
        Some(meta) => file_ok(meta.background_url.as_ref()) || file_ok(meta.header_url.as_ref()),
        None => false,
    }
}

/// Ordered slide game ids: Favorites first, then Recent (launched games,
/// newest launch first), then all other visible games with art. Hidden
/// games never slide.
pub fn slides(entries: &[GameEntry], _theme: &Theme) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    let mut push = |id: i64| {
        if !out.contains(&id) {
            out.push(id);
        }
    };

    let mut favorites: Vec<&GameEntry> = entries
        .iter()
        .filter(|e| !e.game.hidden && e.prefs.favorite)
        .collect();
    favorites.sort_by(|a, b| {
        a.game
            .title
            .to_lowercase()
            .cmp(&b.game.title.to_lowercase())
    });
    for entry in favorites {
        push(entry.game.id);
    }

    let mut recent: Vec<&GameEntry> = entries
        .iter()
        .filter(|e| !e.game.hidden && e.game.launch_count > 0)
        .collect();
    recent.sort_by(|a, b| {
        b.game
            .last_launched_at
            .unwrap_or(0)
            .cmp(&a.game.last_launched_at.unwrap_or(0))
            .then_with(|| a.game.title.to_lowercase().cmp(&b.game.title.to_lowercase()))
    });
    for entry in recent {
        push(entry.game.id);
    }

    let mut rest: Vec<&GameEntry> = entries
        .iter()
        .filter(|e| !e.game.hidden && has_art(e))
        .collect();
    rest.sort_by(|a, b| {
        a.game
            .title
            .to_lowercase()
            .cmp(&b.game.title.to_lowercase())
    });
    for entry in rest {
        push(entry.game.id);
    }
    out
}

/// Slide index after `elapsed` seconds since the slideshow started.
pub fn slide_index(slide_count: usize, slide_started: f64, now: f64) -> usize {
    if slide_count == 0 {
        return 0;
    }
    let elapsed = (now - slide_started).max(0.0);
    ((elapsed / SLIDE_SECS).floor() as usize) % slide_count
}

/// Draw the attract screen: background art, theme, logo, and the game title.
pub fn draw(
    ui: &mut egui::Ui,
    theme: &Theme,
    entries: &[GameEntry],
    slides: &[i64],
    slide_started: f64,
    now: f64,
    images: &mut ImageLoader,
) {
    widgets::fill_background(ui, theme);
    let index = slide_index(slides.len(), slide_started, now);
    let entry = slides
        .get(index)
        .and_then(|id| entries.iter().find(|e| e.game.id == *id));
    if let Some(entry) = entry {
        if let Some(path) =
            background_path_cached(entry, theme, images).or_else(|| cover_path(entry))
        {
            if let Some(texture) = images.frame(ui.ctx(), &path, theme.media.background_loop) {
                widgets::paint_background_image(ui, theme, &texture);
            }
        }
    }

    let screen = ui.max_rect();
    // The logo and theme stay visible over the art.
    ui.scope_builder(egui::UiBuilder::new().max_rect(screen), |ui| {
        ui.add_space(28.0);
        ui.horizontal(|ui| {
            ui.add_space(30.0);
            widgets::brand_logo(ui, theme);
        });
    });

    if let Some(entry) = entry {
        let painter = ui.painter();
        let title_pos = egui::pos2(screen.left() + 44.0, screen.bottom() - 84.0);
        painter.text(
            title_pos,
            egui::Align2::LEFT_BOTTOM,
            &entry.game.title,
            egui::FontId::new(theme.fonts.heading_size, theme.font_family()),
            theme.colors.text,
        );
        let sub_pos = egui::pos2(screen.left() + 46.0, screen.bottom() - 44.0);
        let mut facts = vec![format!("Slide {} of {}", index + 1, slides.len())];
        if entry.prefs.favorite {
            facts.push("♥ favorite".into());
        }
        if entry.game.playtime_secs > 0 {
            facts.push(format!(
                "played {}",
                ezf_core::model::playtime_text(entry.game.playtime_secs)
            ));
        }
        painter.text(
            sub_pos,
            egui::Align2::LEFT_BOTTOM,
            facts.join("  ·  "),
            egui::FontId::new(theme.fonts.body_size, theme.font_family()),
            theme.colors.accent,
        );
    }

    let hint = if slides.is_empty() {
        "No games with art for the slideshow yet"
    } else {
        "Press any button to return"
    };
    egui::Area::new(egui::Id::unique("ezf_attract_hint"))
        .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-28.0, -22.0))
        .interactable(false)
        .show(ui.ctx(), |ui| {
            ui.label(
                RichText::new(hint)
                    .color(theme.colors.muted_text)
                    .size(theme.fonts.small_size),
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ezf_core::model::{Game, Source, UserPrefs};

    const ART: &str = "../ezf-core/tests/fixtures/meta/tiny.png";

    fn entry(id: i64, title: &str, favorite: bool, launch: i64, last: Option<i64>, art: bool) -> GameEntry {
        let mut game = Game::new(Source::Loose, id.to_string(), title);
        game.id = id;
        game.launch_count = launch;
        game.last_launched_at = last;
        let metadata = if art {
            Some(ezf_core::model::Metadata {
                cover_url: Some(ART.into()),
                ..Default::default()
            })
        } else {
            None
        };
        GameEntry {
            game,
            metadata,
            prefs: UserPrefs {
                game_id: id,
                favorite,
                ..UserPrefs::default_for(id)
            },
            launch_options: Default::default(),
        }
    }

    #[test]
    fn idle_timer_starts_at_limit_and_resets_on_input() {
        let mut timer = IdleTimer::new(10.0);
        assert!(!timer.is_due(119.0, 120.0));
        assert!(timer.is_due(130.0, 120.0));
        timer.touch(125.0);
        assert!(!timer.is_due(130.0, 120.0));
        assert_eq!(timer.idle_secs(125.0), 0.0);
        assert!(should_start(true, true, false, 120.0, 120));
        assert!(!should_start(false, true, false, 120.0, 120));
        assert!(!should_start(true, false, false, 120.0, 120));
        assert!(!should_start(true, true, true, 120.0, 120));
        assert!(!should_start(true, true, false, 119.9, 120));
    }

    #[test]
    fn slide_order_is_favorites_then_recent_then_art() {
        let theme = Theme::default_theme();
        let entries = vec![
            entry(1, "Plain", false, 0, None, false),
            entry(2, "Art Only", false, 0, None, true),
            entry(3, "Recent Old", false, 1, Some(100), true),
            entry(4, "Recent New", false, 2, Some(200), false),
            entry(5, "Favorite", true, 0, None, false),
            entry(6, "Both", true, 1, Some(150), true),
        ];
        assert_eq!(slides(&entries, &theme), vec![6, 5, 4, 3, 2]);
        let mut hidden = entries.clone();
        hidden[5].game.hidden = true;
        hidden[2].game.hidden = true;
        assert_eq!(
            slides(&hidden, &theme),
            vec![5, 4, 2],
            "hidden games never slide; Recent does not need art, other games do"
        );
    }

    #[test]
    fn slide_index_advances_and_wraps() {
        assert_eq!(slide_index(0, 0.0, 100.0), 0);
        assert_eq!(slide_index(3, 10.0, 10.0), 0);
        assert_eq!(slide_index(3, 10.0, 10.0 + SLIDE_SECS), 1);
        assert_eq!(slide_index(3, 10.0, 10.0 + 2.5 * SLIDE_SECS), 2);
        assert_eq!(slide_index(3, 10.0, 10.0 + 3.0 * SLIDE_SECS), 0);
    }
}
