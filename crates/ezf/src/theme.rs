//! Theme loading.
//!
//! A theme is one TOML file in the user's `themes/` folder. The built-in
//! default theme is embedded in the binary. A missing or bad theme file falls
//! back to the default with a short warning; the app never crashes over a
//! theme.

use eframe::egui::{self, Color32, FontFamily, FontId, Stroke, TextStyle};
use std::path::{Path, PathBuf};

/// Id used for the built-in theme.
pub const DEFAULT_THEME_NAME: &str = "default";

/// Display name of the built-in theme.
pub const DEFAULT_THEME_LABEL: &str = "Ember Blade";

const DEFAULT_THEME_TOML: &str = include_str!("../assets/theme_default.toml");

/// A complete theme: colors, fonts, layout sizes, background.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub name: String,
    pub colors: Colors,
    pub fonts: Fonts,
    pub layout: Layout,
    pub background: Background,
    pub media: Media,
    pub motion: Motion,
    /// Optional per-blade accent tints; missing entries use `colors.accent`.
    pub blade_tints: BladeTints,
    /// Optional per-blade background motif; missing entries draw no motif.
    pub blade_motifs: BladeMotifs,
    /// Short UI sound switches and volume.
    pub sound: Sound,
}

/// Optional per-view blade tints. A missing entry falls back to the global
/// accent, so old theme files keep their single accent color.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BladeTints {
    pub all: Option<Color32>,
    pub favorites: Option<Color32>,
    pub recent: Option<Color32>,
    pub playing: Option<Color32>,
    pub backlog: Option<Color32>,
    pub steam: Option<Color32>,
    pub epic: Option<Color32>,
    pub gog: Option<Color32>,
    pub loose: Option<Color32>,
    pub hidden: Option<Color32>,
}

impl BladeTints {
    /// Tint for a view key ("all", "favorites", ...), if set.
    pub fn get(&self, view: &str) -> Option<Color32> {
        match view {
            "all" => self.all,
            "favorites" => self.favorites,
            "recent" => self.recent,
            "playing" => self.playing,
            "backlog" => self.backlog,
            "steam" => self.steam,
            "epic" => self.epic,
            "gog" => self.gog,
            "loose" => self.loose,
            "hidden" => self.hidden,
            _ => None,
        }
    }

    /// Tint for a view key, or `fallback` when the view has no tint.
    pub fn tint(&self, view: &str, fallback: Color32) -> Color32 {
        self.get(view).unwrap_or(fallback)
    }

    fn entries(&self) -> [(&'static str, Option<Color32>); 10] {
        [
            ("all", self.all),
            ("favorites", self.favorites),
            ("recent", self.recent),
            ("playing", self.playing),
            ("backlog", self.backlog),
            ("steam", self.steam),
            ("epic", self.epic),
            ("gog", self.gog),
            ("loose", self.loose),
            ("hidden", self.hidden),
        ]
    }
}

/// Soft background motif for one blade, drawn in the blade tint behind the
/// library content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BladeMotif {
    /// Two large soft glows that drift slowly.
    Glow,
    /// Slanted soft light bands that sweep slowly across the screen.
    Bands,
    /// A fine dot grid with a slow wave of brightness.
    Dots,
    /// Soft concentric rings that breathe slowly.
    Rings,
}

impl BladeMotif {
    /// Parse a motif name from a theme file. "none" or an empty string gives
    /// `Ok(None)`; an unknown name gives a short error.
    pub fn parse(field: &str, text: Option<&str>) -> Result<Option<BladeMotif>, String> {
        let name = text.unwrap_or("").trim().to_ascii_lowercase();
        match name.as_str() {
            "" | "none" => Ok(None),
            "glow" => Ok(Some(BladeMotif::Glow)),
            "bands" => Ok(Some(BladeMotif::Bands)),
            "dots" => Ok(Some(BladeMotif::Dots)),
            "rings" => Ok(Some(BladeMotif::Rings)),
            other => Err(format!(
                "{field}: bad motif '{other}' (use glow, bands, dots, rings, or none)"
            )),
        }
    }

    /// Theme file name for this motif.
    pub fn as_str(self) -> &'static str {
        match self {
            BladeMotif::Glow => "glow",
            BladeMotif::Bands => "bands",
            BladeMotif::Dots => "dots",
            BladeMotif::Rings => "rings",
        }
    }
}

/// Optional per-blade background motif. A missing entry draws no motif, so
/// old theme files keep their plain background.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BladeMotifs {
    pub all: Option<BladeMotif>,
    pub favorites: Option<BladeMotif>,
    pub recent: Option<BladeMotif>,
    pub playing: Option<BladeMotif>,
    pub backlog: Option<BladeMotif>,
    pub steam: Option<BladeMotif>,
    pub epic: Option<BladeMotif>,
    pub gog: Option<BladeMotif>,
    pub loose: Option<BladeMotif>,
    pub hidden: Option<BladeMotif>,
}

impl BladeMotifs {
    /// Motif for a view key ("all", "favorites", ...), if set.
    pub fn get(&self, view: &str) -> Option<BladeMotif> {
        match view {
            "all" => self.all,
            "favorites" => self.favorites,
            "recent" => self.recent,
            "playing" => self.playing,
            "backlog" => self.backlog,
            "steam" => self.steam,
            "epic" => self.epic,
            "gog" => self.gog,
            "loose" => self.loose,
            "hidden" => self.hidden,
            _ => None,
        }
    }

    fn entries(&self) -> [(&'static str, Option<BladeMotif>); 10] {
        [
            ("all", self.all),
            ("favorites", self.favorites),
            ("recent", self.recent),
            ("playing", self.playing),
            ("backlog", self.backlog),
            ("steam", self.steam),
            ("epic", self.epic),
            ("gog", self.gog),
            ("loose", self.loose),
            ("hidden", self.hidden),
        ]
    }
}

/// Short UI sound settings from the optional `[sound]` theme table.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub enabled: bool,
    /// Playback volume, 0.0 to 1.0.
    pub volume: f32,
    pub whoosh: bool,
    pub tick: bool,
    pub accept: bool,
    pub back: bool,
    /// Chime when the library first shows.
    pub startup: bool,
    /// Launch sound with a longer tail.
    pub launch: bool,
    /// Short low tone for errors and failed launches.
    pub error: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 0.6,
            whoosh: true,
            tick: true,
            accept: true,
            back: true,
            startup: true,
            launch: true,
            error: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Colors {
    pub app_background: Color32,
    pub panel: Color32,
    pub text: Color32,
    pub muted_text: Color32,
    pub accent: Color32,
    pub focus_ring: Color32,
    pub selection_fill: Color32,
    /// Teal "live" signal color: playing now, progress, and video badges.
    pub live: Color32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fonts {
    /// "proportional" or "monospace".
    pub family: String,
    pub heading_size: f32,
    pub title_size: f32,
    pub body_size: f32,
    pub small_size: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub corner_radius: f32,
    pub tile_width: f32,
    pub tile_height: f32,
    pub list_row_height: f32,
    pub carousel_cover_size: f32,
    /// How much the focused item grows (1.05 = 5% bigger).
    pub focus_scale: f32,
    /// Slant of the right edge of lit plates, in pixels.
    pub blade_slant: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Background {
    /// Path to a background image, or None for the plain theme color.
    pub image: Option<PathBuf>,
    /// Dim level for the background image, 0.0 to 1.0.
    pub dim: f32,
    /// Strength of the warm accent wash at the top of the screen, 0.0 to 1.0.
    pub wash: f32,
}

/// Motion timings and switches. A zero duration or period turns that motion
/// off. `enabled` turns all motion off.
#[derive(Debug, Clone, PartialEq)]
pub struct Motion {
    pub enabled: bool,
    /// Blade slide time on a view change, in milliseconds.
    pub slide_ms: f32,
    /// Light streak sweep time after a view change, in milliseconds.
    pub streak_ms: f32,
    /// Hero art crossfade time on a focus change, in milliseconds.
    pub hero_fade_ms: f32,
    /// Slow hero art zoom and pan amount, 0.0 to 0.1.
    pub hero_drift: f32,
    /// Focus bloom pulse period, in milliseconds.
    pub bloom_ms: f32,
    /// Slow sheen sweep period over blades and the hero band, in ms.
    pub sheen_ms: f32,
    /// Ambient sparkle twinkle period in the background, in ms.
    pub sparkle_ms: f32,
    /// Glide time of the moving focus plate between items, in ms.
    pub focus_ms: f32,
    /// Slow drift period of the blade background motif, in ms.
    pub motif_ms: f32,
    /// Boot splash time at startup, in ms (0 = no splash).
    pub boot_ms: f32,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            enabled: true,
            slide_ms: 180.0,
            streak_ms: 380.0,
            hero_fade_ms: 280.0,
            hero_drift: 0.03,
            bloom_ms: 1600.0,
            sheen_ms: 6500.0,
            sparkle_ms: 9000.0,
            focus_ms: 140.0,
            motif_ms: 12000.0,
            boot_ms: 1500.0,
        }
    }
}

impl Motion {
    /// "Reduce motion" preset: keeps a short blade slide and a short hero
    /// fade, and turns off streak, drift, bloom, sheen, sparkle, the boot
    /// splash, the focus plate glide, and motif drift. The blade motif still
    /// shows, but still.
    pub fn reduced() -> Self {
        Self {
            enabled: true,
            slide_ms: 100.0,
            streak_ms: 0.0,
            hero_fade_ms: 120.0,
            hero_drift: 0.0,
            bloom_ms: 0.0,
            sheen_ms: 0.0,
            sparkle_ms: 0.0,
            focus_ms: 0.0,
            motif_ms: 0.0,
            boot_ms: 0.0,
        }
    }
}

/// Allowed range for the gameplay preview window width.
pub const PREVIEW_WIDTH_MIN: f32 = 160.0;
pub const PREVIEW_WIDTH_MAX: f32 = 520.0;

/// Loop playback switches for GIF and MP4 media.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    /// Play GIF / MP4 art when it has focus (tiles, covers, gallery).
    pub animate_cover: bool,
    /// Play GIF / MP4 backgrounds (game and theme).
    pub background_loop: bool,
    /// Show the little gameplay preview window on the details screen.
    pub preview_window: bool,
    /// Width of the gameplay preview window in logical pixels.
    pub preview_width: f32,
}

impl Theme {
    /// Blade tint for a view key ("all", "favorites", ...).
    pub fn blade_tint(&self, view: &str) -> Color32 {
        self.blade_tints.tint(view, self.colors.accent)
    }

    /// Background motif for a view key, or `None` when the view has none.
    pub fn blade_motif(&self, view: &str) -> Option<BladeMotif> {
        self.blade_motifs.get(view)
    }

    /// The built-in default theme.
    pub fn default_theme() -> Theme {
        Self::from_toml(DEFAULT_THEME_TOML).expect("built-in default theme is valid")
    }

    /// Parse a theme from TOML text. Bad values give a short error message.
    pub fn from_toml(text: &str) -> Result<Theme, String> {
        let raw: RawTheme = toml::from_str(text).map_err(|e| e.to_string())?;
        let name = raw.name.trim().to_string();
        if name.is_empty() {
            return Err("theme name is empty".into());
        }
        let colors = Colors {
            app_background: parse_color("colors.app_background", &raw.colors.app_background)?,
            panel: parse_color("colors.panel", &raw.colors.panel)?,
            text: parse_color("colors.text", &raw.colors.text)?,
            muted_text: parse_color("colors.muted_text", &raw.colors.muted_text)?,
            accent: parse_color("colors.accent", &raw.colors.accent)?,
            focus_ring: parse_color("colors.focus_ring", &raw.colors.focus_ring)?,
            selection_fill: parse_color("colors.selection_fill", &raw.colors.selection_fill)?,
            live: parse_color("colors.live", &raw.colors.live)?,
        };
        let family = raw.fonts.family.trim().to_ascii_lowercase();
        if !crate::fonts::is_known_family(&family) {
            return Err(format!(
                "fonts.family '{}' is not known (use proportional, monospace, or a built-in font id)",
                raw.fonts.family
            ));
        }
        for (field, value) in [
            ("fonts.heading_size", raw.fonts.heading_size),
            ("fonts.title_size", raw.fonts.title_size),
            ("fonts.body_size", raw.fonts.body_size),
            ("fonts.small_size", raw.fonts.small_size),
        ] {
            if !(value.is_finite() && value > 0.0) {
                return Err(format!("{field} must be a positive number"));
            }
        }
        for (field, value) in [
            ("layout.tile_width", raw.layout.tile_width),
            ("layout.tile_height", raw.layout.tile_height),
            ("layout.list_row_height", raw.layout.list_row_height),
            ("layout.carousel_cover_size", raw.layout.carousel_cover_size),
        ] {
            if !(value.is_finite() && value > 0.0) {
                return Err(format!("{field} must be a positive number"));
            }
        }
        if !(raw.layout.corner_radius.is_finite() && raw.layout.corner_radius >= 0.0) {
            return Err("layout.corner_radius must be zero or more".into());
        }
        if !(raw.layout.focus_scale.is_finite() && raw.layout.focus_scale >= 1.0) {
            return Err("layout.focus_scale must be 1.0 or more".into());
        }
        if !(raw.layout.blade_slant.is_finite() && (0.0..=40.0).contains(&raw.layout.blade_slant)) {
            return Err("layout.blade_slant must be between 0 and 40".into());
        }
        let dim = raw.background.dim.unwrap_or(0.65);
        if !(dim.is_finite() && (0.0..=1.0).contains(&dim)) {
            return Err("background.dim must be between 0.0 and 1.0".into());
        }
        let wash = raw.background.wash.unwrap_or(0.0);
        if !(wash.is_finite() && (0.0..=1.0).contains(&wash)) {
            return Err("background.wash must be between 0.0 and 1.0".into());
        }
        let image = raw.background.image.trim();
        let image = if image.is_empty() {
            None
        } else {
            Some(PathBuf::from(image))
        };
        if !(raw.media.preview_width.is_finite()
            && (PREVIEW_WIDTH_MIN..=PREVIEW_WIDTH_MAX).contains(&raw.media.preview_width))
        {
            return Err(format!(
                "media.preview_width must be between {PREVIEW_WIDTH_MIN} and {PREVIEW_WIDTH_MAX}"
            ));
        }
        for (field, value, max) in [
            ("motion.slide_ms", raw.motion.slide_ms, 1500.0),
            ("motion.streak_ms", raw.motion.streak_ms, 1500.0),
            ("motion.hero_fade_ms", raw.motion.hero_fade_ms, 3000.0),
            ("motion.hero_drift", raw.motion.hero_drift, 0.1),
            ("motion.bloom_ms", raw.motion.bloom_ms, 10_000.0),
            ("motion.sheen_ms", raw.motion.sheen_ms, 30_000.0),
            ("motion.sparkle_ms", raw.motion.sparkle_ms, 30_000.0),
            ("motion.focus_ms", raw.motion.focus_ms, 1000.0),
            ("motion.motif_ms", raw.motion.motif_ms, 60_000.0),
            ("motion.boot_ms", raw.motion.boot_ms, 6000.0),
        ] {
            if !(value.is_finite() && (0.0..=max).contains(&value)) {
                return Err(format!("{field} must be between 0 and {max}"));
            }
        }
        let blade_tints = BladeTints {
            all: parse_optional_color("blade_tints.all", raw.blade_tints.all.as_deref())?,
            favorites: parse_optional_color(
                "blade_tints.favorites",
                raw.blade_tints.favorites.as_deref(),
            )?,
            recent: parse_optional_color("blade_tints.recent", raw.blade_tints.recent.as_deref())?,
            playing: parse_optional_color(
                "blade_tints.playing",
                raw.blade_tints.playing.as_deref(),
            )?,
            backlog: parse_optional_color(
                "blade_tints.backlog",
                raw.blade_tints.backlog.as_deref(),
            )?,
            steam: parse_optional_color("blade_tints.steam", raw.blade_tints.steam.as_deref())?,
            epic: parse_optional_color("blade_tints.epic", raw.blade_tints.epic.as_deref())?,
            gog: parse_optional_color("blade_tints.gog", raw.blade_tints.gog.as_deref())?,
            loose: parse_optional_color("blade_tints.loose", raw.blade_tints.loose.as_deref())?,
            hidden: parse_optional_color("blade_tints.hidden", raw.blade_tints.hidden.as_deref())?,
        };
        let blade_motifs = BladeMotifs {
            all: BladeMotif::parse("blade_motifs.all", raw.blade_motifs.all.as_deref())?,
            favorites: BladeMotif::parse(
                "blade_motifs.favorites",
                raw.blade_motifs.favorites.as_deref(),
            )?,
            recent: BladeMotif::parse("blade_motifs.recent", raw.blade_motifs.recent.as_deref())?,
            playing: BladeMotif::parse(
                "blade_motifs.playing",
                raw.blade_motifs.playing.as_deref(),
            )?,
            backlog: BladeMotif::parse(
                "blade_motifs.backlog",
                raw.blade_motifs.backlog.as_deref(),
            )?,
            steam: BladeMotif::parse("blade_motifs.steam", raw.blade_motifs.steam.as_deref())?,
            epic: BladeMotif::parse("blade_motifs.epic", raw.blade_motifs.epic.as_deref())?,
            gog: BladeMotif::parse("blade_motifs.gog", raw.blade_motifs.gog.as_deref())?,
            loose: BladeMotif::parse("blade_motifs.loose", raw.blade_motifs.loose.as_deref())?,
            hidden: BladeMotif::parse("blade_motifs.hidden", raw.blade_motifs.hidden.as_deref())?,
        };
        let volume = raw.sound.volume;
        if !(volume.is_finite() && (0.0..=1.0).contains(&volume)) {
            return Err("sound.volume must be between 0 and 1".into());
        }
        let sound = Sound {
            enabled: raw.sound.enabled,
            volume,
            whoosh: raw.sound.whoosh,
            tick: raw.sound.tick,
            accept: raw.sound.accept,
            back: raw.sound.back,
            startup: raw.sound.startup,
            launch: raw.sound.launch,
            error: raw.sound.error,
        };
        Ok(Theme {
            name,
            colors,
            fonts: Fonts {
                family,
                heading_size: raw.fonts.heading_size,
                title_size: raw.fonts.title_size,
                body_size: raw.fonts.body_size,
                small_size: raw.fonts.small_size,
            },
            layout: Layout {
                corner_radius: raw.layout.corner_radius,
                tile_width: raw.layout.tile_width,
                tile_height: raw.layout.tile_height,
                list_row_height: raw.layout.list_row_height,
                carousel_cover_size: raw.layout.carousel_cover_size,
                focus_scale: raw.layout.focus_scale,
                blade_slant: raw.layout.blade_slant,
            },
            background: Background { image, dim, wash },
            media: Media {
                animate_cover: raw.media.animate_cover,
                background_loop: raw.media.background_loop,
                preview_window: raw.media.preview_window,
                preview_width: raw.media.preview_width,
            },
            motion: Motion {
                enabled: raw.motion.enabled,
                slide_ms: raw.motion.slide_ms,
                streak_ms: raw.motion.streak_ms,
                hero_fade_ms: raw.motion.hero_fade_ms,
                hero_drift: raw.motion.hero_drift,
                bloom_ms: raw.motion.bloom_ms,
                sheen_ms: raw.motion.sheen_ms,
                sparkle_ms: raw.motion.sparkle_ms,
                focus_ms: raw.motion.focus_ms,
                motif_ms: raw.motion.motif_ms,
                boot_ms: raw.motion.boot_ms,
            },
            blade_tints,
            blade_motifs,
            sound,
        })
    }

    /// Read and parse a theme file.
    pub fn load_file(path: &Path) -> Result<Theme, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Self::from_toml(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Write the theme as TOML text. The output parses back with `from_toml`.
    pub fn to_toml(&self) -> String {
        let image = self
            .background
            .image
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut out = String::new();
        out.push_str("# EZF theme file. Edit values here or in the EZF theme editor.\n\n");
        out.push_str(&format!("name = {}\n\n", toml_string(&self.name)));
        out.push_str("[colors]\n");
        out.push_str(&format!("app_background = \"{}\"\n", color_hex(self.colors.app_background)));
        out.push_str(&format!("panel = \"{}\"\n", color_hex(self.colors.panel)));
        out.push_str(&format!("text = \"{}\"\n", color_hex(self.colors.text)));
        out.push_str(&format!("muted_text = \"{}\"\n", color_hex(self.colors.muted_text)));
        out.push_str(&format!("accent = \"{}\"\n", color_hex(self.colors.accent)));
        out.push_str(&format!("focus_ring = \"{}\"\n", color_hex(self.colors.focus_ring)));
        out.push_str(&format!("selection_fill = \"{}\"\n", color_hex(self.colors.selection_fill)));
        out.push_str(&format!("live = \"{}\"\n", color_hex(self.colors.live)));
        out.push_str("\n[fonts]\n");
        out.push_str(&format!("family = \"{}\"\n", self.fonts.family));
        out.push_str(&format!("heading_size = {}\n", num(self.fonts.heading_size)));
        out.push_str(&format!("title_size = {}\n", num(self.fonts.title_size)));
        out.push_str(&format!("body_size = {}\n", num(self.fonts.body_size)));
        out.push_str(&format!("small_size = {}\n", num(self.fonts.small_size)));
        out.push_str("\n[layout]\n");
        out.push_str(&format!("corner_radius = {}\n", num(self.layout.corner_radius)));
        out.push_str(&format!("tile_width = {}\n", num(self.layout.tile_width)));
        out.push_str(&format!("tile_height = {}\n", num(self.layout.tile_height)));
        out.push_str(&format!("list_row_height = {}\n", num(self.layout.list_row_height)));
        out.push_str(&format!("carousel_cover_size = {}\n", num(self.layout.carousel_cover_size)));
        out.push_str(&format!("focus_scale = {}\n", num(self.layout.focus_scale)));
        out.push_str(&format!("blade_slant = {}\n", num(self.layout.blade_slant)));
        out.push_str("\n[background]\n");
        out.push_str(&format!("image = {}\n", toml_string(&image)));
        out.push_str(&format!("dim = {}\n", num(self.background.dim)));
        out.push_str(&format!("wash = {}\n", num(self.background.wash)));
        out.push_str("\n[media]\n");
        out.push_str(&format!("animate_cover = {}\n", self.media.animate_cover));
        out.push_str(&format!("background_loop = {}\n", self.media.background_loop));
        out.push_str(&format!("preview_window = {}\n", self.media.preview_window));
        out.push_str(&format!("preview_width = {}\n", num(self.media.preview_width)));
        out.push_str("\n[blade_tints]\n");
        for (key, value) in self.blade_tints.entries() {
            if let Some(color) = value {
                out.push_str(&format!("{key} = \"{}\"\n", color_hex(color)));
            }
        }
        out.push_str("\n[blade_motifs]\n");
        for (key, value) in self.blade_motifs.entries() {
            if let Some(motif) = value {
                out.push_str(&format!("{key} = \"{}\"\n", motif.as_str()));
            }
        }
        out.push_str("\n[motion]\n");
        out.push_str(&format!("enabled = {}\n", self.motion.enabled));
        out.push_str(&format!("boot_ms = {}\n", num(self.motion.boot_ms)));
        out.push_str(&format!("slide_ms = {}\n", num(self.motion.slide_ms)));
        out.push_str(&format!("streak_ms = {}\n", num(self.motion.streak_ms)));
        out.push_str(&format!("hero_fade_ms = {}\n", num(self.motion.hero_fade_ms)));
        out.push_str(&format!("hero_drift = {}\n", num(self.motion.hero_drift)));
        out.push_str(&format!("bloom_ms = {}\n", num(self.motion.bloom_ms)));
        out.push_str(&format!("sheen_ms = {}\n", num(self.motion.sheen_ms)));
        out.push_str(&format!("sparkle_ms = {}\n", num(self.motion.sparkle_ms)));
        out.push_str(&format!("focus_ms = {}\n", num(self.motion.focus_ms)));
        out.push_str(&format!("motif_ms = {}\n", num(self.motion.motif_ms)));
        out.push_str("\n[sound]\n");
        out.push_str(&format!("enabled = {}\n", self.sound.enabled));
        out.push_str(&format!("volume = {}\n", num(self.sound.volume)));
        out.push_str(&format!("whoosh = {}\n", self.sound.whoosh));
        out.push_str(&format!("tick = {}\n", self.sound.tick));
        out.push_str(&format!("accept = {}\n", self.sound.accept));
        out.push_str(&format!("back = {}\n", self.sound.back));
        out.push_str(&format!("startup = {}\n", self.sound.startup));
        out.push_str(&format!("launch = {}\n", self.sound.launch));
        out.push_str(&format!("error = {}\n", self.sound.error));
        out
    }

    /// Save the theme to a TOML file, creating the folder when needed.
    pub fn save_file(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        std::fs::write(path, self.to_toml())
            .map_err(|e| format!("cannot write {}: {e}", path.display()))
    }

    /// Font family for text drawn by widgets.
    pub fn font_family(&self) -> FontFamily {
        crate::fonts::family_for(&self.fonts.family)
    }

    /// Corner radius as egui expects it.
    pub fn corner_radius(&self) -> egui::CornerRadius {
        egui::CornerRadius::same(self.layout.corner_radius.round().clamp(0.0, 255.0) as u8)
    }

    /// Apply the theme to the egui style (fonts, text and panel colors).
    pub fn apply(&self, ctx: &egui::Context) {
        let family = self.font_family();
        ctx.all_styles_mut(|style| {
            style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(self.fonts.heading_size, family.clone()),
        );
        style.text_styles.insert(
            TextStyle::Name("Title".into()),
            FontId::new(self.fonts.title_size, family.clone()),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(self.fonts.body_size, family.clone()));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(self.fonts.body_size, family.clone()),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(self.fonts.small_size, family.clone()),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(self.fonts.body_size, FontFamily::Monospace),
        );

        style.visuals.panel_fill = self.colors.app_background;
        style.visuals.window_fill = self.colors.panel;
        style.visuals.extreme_bg_color = self.colors.panel;
        style.visuals.override_text_color = Some(self.colors.text);
        style.visuals.selection.bg_fill = self.colors.selection_fill;
        style.visuals.selection.stroke = Stroke::new(1.0, self.colors.focus_ring);
        style.visuals.hyperlink_color = self.colors.accent;
        style.visuals.widgets.noninteractive.bg_fill = self.colors.panel;
        style.visuals.widgets.inactive.bg_fill = self.colors.panel;
        style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.colors.text);
        style.visuals.widgets.hovered.bg_fill = self.colors.selection_fill;
        style.visuals.widgets.active.bg_fill = self.colors.accent;
        });
    }
}

/// Load the active theme by name. "default" (or empty) uses the built-in
/// theme. Any problem with a user theme gives the default plus a warning.
pub fn load_active(themes_dir: &Path, active: &str) -> (Theme, Option<String>) {
    let name = active.trim();
    if name.is_empty() || name.eq_ignore_ascii_case(DEFAULT_THEME_NAME) {
        return (Theme::default_theme(), None);
    }
    let mut file = themes_dir.join(name);
    if file.extension().is_none() {
        file.set_extension("toml");
    }
    match Theme::load_file(&file) {
        Ok(theme) => {
            let warning = theme
                .background
                .image
                .as_ref()
                .filter(|path| !path.as_os_str().is_empty() && !path.is_file())
                .map(|path| {
                    format!(
                        "Theme '{name}' background image not found ({}). Using the plain theme background.",
                        path.display()
                    )
                });
            (theme, warning)
        }
        Err(error) => (
            Theme::default_theme(),
            Some(format!(
                "Theme '{name}' could not be loaded ({error}). Using the default theme."
            )),
        ),
    }
}

/// File path for a user theme id in `themes_dir`.
pub fn theme_path(themes_dir: &Path, id: &str) -> PathBuf {
    let mut file = themes_dir.join(id.trim());
    if file.extension().is_none() {
        file.set_extension("toml");
    }
    file
}

/// File stem for a theme name: lowercase ASCII letters, digits, and dashes.
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !slug.is_empty() {
            slug.push('-');
            dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "theme".into()
    } else {
        slug
    }
}

/// Free theme id for a name. Avoids the built-in "default" id and existing files.
pub fn unique_theme_id(themes_dir: &Path, name: &str) -> String {
    let base = slugify(name);
    let taken = |id: &str| {
        id.eq_ignore_ascii_case(DEFAULT_THEME_NAME) || theme_path(themes_dir, id).exists()
    };
    if !taken(&base) {
        return base;
    }
    let mut n = 2;
    loop {
        let id = format!("{base}-{n}");
        if !taken(&id) {
            return id;
        }
        n += 1;
    }
}

/// Save a copy of `theme` as a new user theme. Returns the new id and theme.
pub fn save_new_theme(
    themes_dir: &Path,
    theme: &Theme,
    name: &str,
) -> Result<(String, Theme), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("theme name is empty".into());
    }
    let mut saved = theme.clone();
    saved.name = name.to_string();
    let id = unique_theme_id(themes_dir, name);
    saved.save_file(&theme_path(themes_dir, &id))?;
    Ok((id, saved))
}

/// Save over an existing user theme. "default" or an empty id saves a new
/// theme instead, because the built-in default is never written to disk.
pub fn save_theme(
    themes_dir: &Path,
    id: &str,
    theme: &Theme,
    name: &str,
) -> Result<(String, Theme), String> {
    let id = id.trim();
    if id.is_empty() || id.eq_ignore_ascii_case(DEFAULT_THEME_NAME) {
        return save_new_theme(themes_dir, theme, name);
    }
    let name = name.trim();
    if name.is_empty() {
        return Err("theme name is empty".into());
    }
    let mut saved = theme.clone();
    saved.name = name.to_string();
    saved.save_file(&theme_path(themes_dir, id))?;
    Ok((id.to_string(), saved))
}

/// Rename a user theme to `new_name` and move its file to the matching id.
/// Renaming the built-in default saves a copy as a new user theme.
pub fn rename_theme(
    themes_dir: &Path,
    id: &str,
    new_name: &str,
) -> Result<(String, Theme), String> {
    let new_name = new_name.trim();
    if new_name.is_empty() {
        return Err("theme name is empty".into());
    }
    if id.trim().is_empty() || id.eq_ignore_ascii_case(DEFAULT_THEME_NAME) {
        return save_new_theme(themes_dir, &Theme::default_theme(), new_name);
    }
    let old_path = theme_path(themes_dir, id);
    let mut theme = Theme::load_file(&old_path)?;
    theme.name = new_name.to_string();
    let new_id = if slugify(new_name).eq_ignore_ascii_case(id) {
        id.to_string()
    } else {
        unique_theme_id(themes_dir, new_name)
    };
    let new_path = theme_path(themes_dir, &new_id);
    theme.save_file(&new_path)?;
    if new_path != old_path {
        std::fs::remove_file(&old_path)
            .map_err(|e| format!("cannot remove {}: {e}", old_path.display()))?;
    }
    Ok((new_id, theme))
}

/// Delete a user theme file. The built-in default cannot be deleted.
pub fn delete_theme(themes_dir: &Path, id: &str) -> Result<bool, String> {
    let id = id.trim();
    if id.is_empty() || id.eq_ignore_ascii_case(DEFAULT_THEME_NAME) {
        return Ok(false);
    }
    let path = theme_path(themes_dir, id);
    if !path.is_file() {
        return Ok(false);
    }
    std::fs::remove_file(&path).map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
    Ok(true)
}

fn color_hex(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}

fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// TOML float text that always has a decimal point.
fn num(value: f32) -> String {
    let mut s = format!("{value:.4}");
    while s.ends_with('0') && !s.ends_with(".0") {
        s.pop();
    }
    if s.ends_with('.') {
        s.push('0');
    }
    s
}

/// Parse a theme color from `#RRGGBB` or `#RRGGBBAA` (the `#` is optional).
pub fn parse_hex_color(hex: &str) -> Result<Color32, String> {
    parse_color("color", hex)
}

fn parse_optional_color(field: &str, hex: Option<&str>) -> Result<Option<Color32>, String> {
    match hex {
        None => Ok(None),
        Some(text) if text.trim().is_empty() => Ok(None),
        Some(text) => parse_color(field, text).map(Some),
    }
}

fn parse_color(field: &str, hex: &str) -> Result<Color32, String> {
    let s = hex.trim().trim_start_matches('#');
    let bad = || format!("{field}: bad color '{hex}' (use #RRGGBB or #RRGGBBAA)");
    if s.len() != 6 && s.len() != 8 {
        return Err(bad());
    }
    let byte = |start: usize| u8::from_str_radix(&s[start..start + 2], 16).map_err(|_| bad());
    let r = byte(0)?;
    let g = byte(2)?;
    let b = byte(4)?;
    if s.len() == 8 {
        Ok(Color32::from_rgba_unmultiplied(r, g, b, byte(6)?))
    } else {
        Ok(Color32::from_rgb(r, g, b))
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTheme {
    name: String,
    colors: RawColors,
    fonts: RawFonts,
    layout: RawLayout,
    #[serde(default)]
    background: RawBackground,
    #[serde(default)]
    media: RawMedia,
    #[serde(default)]
    motion: RawMotion,
    #[serde(default)]
    blade_tints: RawBladeTints,
    #[serde(default)]
    blade_motifs: RawBladeMotifs,
    #[serde(default)]
    sound: RawSound,
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct RawBladeMotifs {
    all: Option<String>,
    favorites: Option<String>,
    recent: Option<String>,
    playing: Option<String>,
    backlog: Option<String>,
    steam: Option<String>,
    epic: Option<String>,
    gog: Option<String>,
    loose: Option<String>,
    hidden: Option<String>,
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct RawBladeTints {
    all: Option<String>,
    favorites: Option<String>,
    recent: Option<String>,
    playing: Option<String>,
    backlog: Option<String>,
    steam: Option<String>,
    epic: Option<String>,
    gog: Option<String>,
    loose: Option<String>,
    hidden: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawSound {
    enabled: bool,
    volume: f32,
    whoosh: bool,
    tick: bool,
    accept: bool,
    back: bool,
    startup: bool,
    launch: bool,
    error: bool,
}

impl Default for RawSound {
    fn default() -> Self {
        let s = Sound::default();
        Self {
            enabled: s.enabled,
            volume: s.volume,
            whoosh: s.whoosh,
            tick: s.tick,
            accept: s.accept,
            back: s.back,
            startup: s.startup,
            launch: s.launch,
            error: s.error,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawColors {
    app_background: String,
    panel: String,
    text: String,
    muted_text: String,
    accent: String,
    focus_ring: String,
    selection_fill: String,
    /// Optional in old theme files.
    #[serde(default = "default_live_color")]
    live: String,
}

fn default_live_color() -> String {
    "#2FBFB3".into()
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFonts {
    family: String,
    heading_size: f32,
    title_size: f32,
    body_size: f32,
    small_size: f32,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLayout {
    corner_radius: f32,
    tile_width: f32,
    tile_height: f32,
    list_row_height: f32,
    carousel_cover_size: f32,
    #[serde(default = "default_focus_scale")]
    focus_scale: f32,
    #[serde(default = "default_blade_slant")]
    blade_slant: f32,
}

fn default_focus_scale() -> f32 {
    1.05
}

fn default_blade_slant() -> f32 {
    16.0
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawBackground {
    #[serde(default)]
    image: String,
    #[serde(default)]
    dim: Option<f32>,
    #[serde(default)]
    wash: Option<f32>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawMedia {
    animate_cover: bool,
    background_loop: bool,
    preview_window: bool,
    preview_width: f32,
}

impl Default for RawMedia {
    fn default() -> Self {
        Self {
            animate_cover: true,
            background_loop: true,
            preview_window: true,
            preview_width: 260.0,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawMotion {
    enabled: bool,
    slide_ms: f32,
    streak_ms: f32,
    hero_fade_ms: f32,
    hero_drift: f32,
    bloom_ms: f32,
    sheen_ms: f32,
    sparkle_ms: f32,
    focus_ms: f32,
    motif_ms: f32,
    boot_ms: f32,
}

impl Default for RawMotion {
    fn default() -> Self {
        let m = Motion::default();
        Self {
            enabled: m.enabled,
            slide_ms: m.slide_ms,
            streak_ms: m.streak_ms,
            hero_fade_ms: m.hero_fade_ms,
            hero_drift: m.hero_drift,
            bloom_ms: m.bloom_ms,
            sheen_ms: m.sheen_ms,
            sparkle_ms: m.sparkle_ms,
            focus_ms: m.focus_ms,
            motif_ms: m.motif_ms,
            boot_ms: m.boot_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_parses() {
        let theme = Theme::default_theme();
        assert_eq!(theme.name, DEFAULT_THEME_LABEL);
        assert_eq!(theme.name, "Ember Blade");
        assert_eq!(theme.fonts.family, "proportional");
        assert_eq!(theme.layout.tile_width, 196.0);
        assert_eq!(theme.layout.corner_radius, 8.0);
        assert_eq!(theme.layout.blade_slant, 16.0);
        assert!(theme.background.image.is_none());
        assert_eq!(theme.background.dim, 0.72);
        assert_eq!(theme.background.wash, 0.18);
        assert_eq!(theme.colors.app_background, Color32::from_rgb(0x12, 0x0b, 0x07));
        assert_eq!(theme.colors.text, Color32::from_rgb(0xff, 0xf2, 0xdc));
        assert_eq!(theme.colors.accent, Color32::from_rgb(0xff, 0xb0, 0x21));
        assert_eq!(theme.colors.focus_ring, Color32::from_rgb(0xff, 0xd9, 0x8a));
        assert_eq!(theme.colors.live, Color32::from_rgb(0x2f, 0xbf, 0xb3));
        assert!(theme.media.animate_cover);
        assert!(theme.media.background_loop);
        assert!(theme.media.preview_window);
        assert_eq!(theme.media.preview_width, 260.0);
        assert_eq!(theme.motion, Motion::default());
        assert!(theme.motion.enabled);
        assert_eq!(theme.motion.slide_ms, 180.0);
        assert_eq!(theme.motion.streak_ms, 380.0);
        assert_eq!(theme.motion.hero_fade_ms, 280.0);
        assert_eq!(theme.motion.hero_drift, 0.03);
        assert_eq!(theme.motion.bloom_ms, 1600.0);
        assert_eq!(theme.motion.sheen_ms, 6500.0);
        assert_eq!(theme.motion.sparkle_ms, 9000.0);
        assert_eq!(theme.motion.focus_ms, 140.0);
        assert_eq!(theme.motion.motif_ms, 12000.0);
        assert_eq!(theme.motion.boot_ms, 1500.0);
        assert_eq!(theme.blade_motifs.all, Some(BladeMotif::Glow));
        assert_eq!(theme.blade_motifs.favorites, Some(BladeMotif::Rings));
        assert_eq!(theme.blade_motifs.recent, Some(BladeMotif::Bands));
        assert_eq!(theme.blade_motifs.playing, Some(BladeMotif::Dots));
        assert_eq!(theme.blade_motif("steam"), Some(BladeMotif::Dots));
        assert_eq!(theme.blade_motif("unknown"), None);
        assert_eq!(theme.blade_tints.all, Some(Color32::from_rgb(0xff, 0xb0, 0x21)));
        assert_eq!(theme.blade_tints.favorites, Some(Color32::from_rgb(0xff, 0x6b, 0x7a)));
        assert_eq!(theme.blade_tint("steam"), Color32::from_rgb(0x6f, 0xb6, 0xff));
        assert_eq!(theme.sound, Sound::default());
        assert!(theme.sound.enabled);
        assert_eq!(theme.sound.volume, 0.6);
        assert!(theme.sound.whoosh && theme.sound.tick && theme.sound.accept && theme.sound.back);
        assert!(theme.sound.startup && theme.sound.launch && theme.sound.error);
    }

    #[test]
    fn new_sound_switches_round_trip_and_old_files_default_to_on() {
        let mut sound = Sound::default();
        sound.startup = false;
        sound.launch = false;
        sound.error = false;
        let mut theme = Theme::default_theme();
        theme.sound = sound.clone();
        let parsed = Theme::from_toml(&theme.to_toml()).unwrap();
        assert_eq!(parsed.sound, sound, "the three new switches save and load");
        // An old file with only the first four switches keeps the new ones on.
        let old = DEFAULT_THEME_TOML
            .lines()
            .filter(|line| {
                let line = line.trim_start();
                !(line.starts_with("startup =")
                    || line.starts_with("launch =")
                    || line.starts_with("error ="))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let theme = Theme::from_toml(&old).unwrap();
        assert!(theme.sound.startup && theme.sound.launch && theme.sound.error);
    }

    #[test]
    fn reduce_motion_preset_is_calm_and_valid() {
        let calm = Motion::reduced();
        assert!(calm.enabled);
        assert_eq!(calm.slide_ms, 100.0);
        assert_eq!(calm.hero_fade_ms, 120.0);
        assert_eq!(calm.streak_ms, 0.0);
        assert_eq!(calm.hero_drift, 0.0);
        assert_eq!(calm.bloom_ms, 0.0);
        assert_eq!(calm.sheen_ms, 0.0);
        assert_eq!(calm.sparkle_ms, 0.0);
        assert_eq!(calm.focus_ms, 0.0);
        assert_eq!(calm.motif_ms, 0.0, "motif stays but does not drift");
        assert_eq!(calm.boot_ms, 0.0, "no boot splash in the calm preset");
        let mut theme = Theme::default_theme();
        theme.motion = calm.clone();
        let parsed = Theme::from_toml(&theme.to_toml()).unwrap();
        assert_eq!(parsed.motion, calm);
        assert_eq!(Theme::default_theme().motion, Motion::default());
    }

    #[test]
    fn old_theme_without_blade_tints_and_sound_uses_accent_and_defaults() {
        let text = DEFAULT_THEME_TOML
            .split("[blade_tints]")
            .next()
            .unwrap()
            .to_string()
            + "\n[motion]\n";
        let theme = Theme::from_toml(&text).unwrap();
        assert_eq!(theme.blade_tints, BladeTints::default());
        for view in ["all", "favorites", "recent", "playing", "hidden", "unknown"] {
            assert_eq!(theme.blade_tint(view), theme.colors.accent);
            assert_eq!(theme.blade_motif(view), None, "old themes draw no motif");
        }
        assert_eq!(theme.sound, Sound::default());
        let bad_tint = DEFAULT_THEME_TOML.replace("favorites = \"#FF6B7A\"", "favorites = \"nope\"");
        assert!(
            Theme::from_toml(&bad_tint)
                .unwrap_err()
                .contains("blade_tints.favorites")
        );
        let bad_volume = DEFAULT_THEME_TOML.replace("volume = 0.6", "volume = 1.5");
        assert!(Theme::from_toml(&bad_volume).unwrap_err().contains("sound.volume"));
        let bad_focus = DEFAULT_THEME_TOML.replace("focus_ms = 140.0", "focus_ms = 5000.0");
        assert!(Theme::from_toml(&bad_focus).unwrap_err().contains("focus_ms"));
        let instant = DEFAULT_THEME_TOML.replace("focus_ms = 140.0", "focus_ms = 0.0");
        assert_eq!(Theme::from_toml(&instant).unwrap().motion.focus_ms, 0.0);
    }

    #[test]
    fn blade_motifs_round_trip_and_old_themes_keep_a_plain_background() {
        let mut theme = Theme::default_theme();
        theme.blade_motifs.favorites = None;
        theme.blade_motifs.steam = Some(BladeMotif::Glow);
        theme.motion.motif_ms = 0.0;
        let parsed = Theme::from_toml(&theme.to_toml()).unwrap();
        assert_eq!(parsed.blade_motifs, theme.blade_motifs);
        assert_eq!(parsed.motion.motif_ms, 0.0);
        assert_eq!(parsed.blade_motif("favorites"), None, "none removes a motif");
        assert_eq!(parsed.blade_motif("steam"), Some(BladeMotif::Glow));
        for motif in [BladeMotif::Glow, BladeMotif::Bands, BladeMotif::Dots, BladeMotif::Rings] {
            assert_eq!(
                BladeMotif::parse("x", Some(motif.as_str())).unwrap(),
                Some(motif),
                "every motif name parses back"
            );
        }
        // An old file with no [blade_motifs] section and no motif_ms line
        // draws no motif and uses the default drift period.
        let old_text = DEFAULT_THEME_TOML
            .split("[blade_tints]")
            .next()
            .unwrap()
            .to_string()
            + "\n[motion]\n";
        let old = Theme::from_toml(&old_text).unwrap();
        assert_eq!(old.blade_motifs, BladeMotifs::default());
        assert_eq!(old.blade_motif("all"), None);
        assert_eq!(old.motion.motif_ms, 12000.0);
        let no_motif_ms = DEFAULT_THEME_TOML
            .lines()
            .filter(|line| !line.trim_start().starts_with("motif_ms ="))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(Theme::from_toml(&no_motif_ms).unwrap().motion.motif_ms, 12000.0);
        let bad_motif = DEFAULT_THEME_TOML.replace("all = \"glow\"", "all = \"sparkles\"");
        let error = Theme::from_toml(&bad_motif).unwrap_err();
        assert!(error.contains("blade_motifs.all"), "{error}");
        let bad_range = DEFAULT_THEME_TOML.replace("motif_ms = 12000.0", "motif_ms = 70000.0");
        assert!(Theme::from_toml(&bad_range).unwrap_err().contains("motif_ms"));
        let none_motif = DEFAULT_THEME_TOML.replace("all = \"glow\"", "all = \"none\"");
        assert_eq!(Theme::from_toml(&none_motif).unwrap().blade_motif("all"), None);
    }

    #[test]
    fn old_theme_without_motion_section_uses_defaults() {
        let text = DEFAULT_THEME_TOML
            .split("[motion]")
            .next()
            .unwrap()
            .to_string();
        let theme = Theme::from_toml(&text).unwrap();
        assert_eq!(theme.motion, Motion::default());
        let bad_range = format!("{text}\n[motion]\nslide_ms = 9999.0\n");
        assert!(Theme::from_toml(&bad_range).unwrap_err().contains("slide_ms"));
        let bad_drift = format!("{text}\n[motion]\nhero_drift = 0.5\n");
        assert!(Theme::from_toml(&bad_drift).unwrap_err().contains("hero_drift"));
        let bad_negative = format!("{text}\n[motion]\nsheen_ms = -1.0\n");
        assert!(Theme::from_toml(&bad_negative).is_err());
        let bad_sparkle = format!("{text}\n[motion]\nsparkle_ms = 40000.0\n");
        assert!(Theme::from_toml(&bad_sparkle).unwrap_err().contains("sparkle_ms"));
        let no_sparkle = format!("{text}\n[motion]\nsparkle_ms = 0.0\n");
        assert_eq!(Theme::from_toml(&no_sparkle).unwrap().motion.sparkle_ms, 0.0);
        let unknown = format!("{text}\n[motion]\nturbo = 1\n");
        assert!(Theme::from_toml(&unknown).is_err());
        // An old file with a [motion] table but no boot_ms keeps the default.
        let no_boot = format!("{text}\n[motion]\nslide_ms = 200.0\n");
        assert_eq!(Theme::from_toml(&no_boot).unwrap().motion.boot_ms, 1500.0);
        let bad_boot = format!("{text}\n[motion]\nboot_ms = 7000.0\n");
        assert!(Theme::from_toml(&bad_boot)
            .unwrap_err()
            .contains("boot_ms"));
        let no_boot_splash = format!("{text}\n[motion]\nboot_ms = 0.0\n");
        assert_eq!(Theme::from_toml(&no_boot_splash).unwrap().motion.boot_ms, 0.0);
    }

    #[test]
    fn old_theme_without_new_fields_uses_defaults() {
        let text = DEFAULT_THEME_TOML
            .lines()
            .filter(|line| {
                let line = line.trim_start();
                !(line.starts_with("live =")
                    || line.starts_with("blade_slant =")
                    || line.starts_with("wash ="))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let theme = Theme::from_toml(&text).unwrap();
        assert_eq!(theme.colors.live, Color32::from_rgb(0x2f, 0xbf, 0xb3));
        assert_eq!(theme.layout.blade_slant, 16.0);
        assert_eq!(theme.background.wash, 0.0);
        let bad_live = DEFAULT_THEME_TOML.replace("live = \"#2FBFB3\"", "live = \"nope\"");
        assert!(Theme::from_toml(&bad_live).is_err());
        let bad_slant = DEFAULT_THEME_TOML.replace("blade_slant = 16.0", "blade_slant = 99.0");
        assert!(Theme::from_toml(&bad_slant).is_err());
        let bad_wash_range = DEFAULT_THEME_TOML.replace("wash = 0.18", "wash = 2.0");
        assert!(Theme::from_toml(&bad_wash_range).is_err());
    }

    #[test]
    fn built_in_font_families_load_and_unknown_ones_fail() {
        let theme = Theme::from_toml(&DEFAULT_THEME_TOML.replace("proportional", "rajdhani")).unwrap();
        assert_eq!(theme.fonts.family, "rajdhani");
        assert_eq!(theme.font_family(), FontFamily::Name("rajdhani".into()));
        let unknown = DEFAULT_THEME_TOML.replace("proportional", "comic-sans");
        assert!(Theme::from_toml(&unknown).unwrap_err().contains("family"));
    }

    #[test]
    fn old_theme_without_media_section_uses_defaults() {
        let text = DEFAULT_THEME_TOML
            .split("[media]")
            .next()
            .unwrap()
            .to_string();
        let theme = Theme::from_toml(&text).unwrap();
        assert!(theme.media.animate_cover);
        assert_eq!(theme.media.preview_width, 260.0);
        let bad = format!(
            "{text}\n[media]\npreview_width = 5.0\n"
        );
        assert!(Theme::from_toml(&bad).is_err());
    }

    #[test]
    fn colors_parse_and_reject_bad_values() {
        assert_eq!(parse_color("x", "#fff000").unwrap(), Color32::from_rgb(0xff, 0xf0, 0x00));
        assert_eq!(parse_color("x", "00ff00").unwrap(), Color32::from_rgb(0, 255, 0));
        assert!(parse_color("x", "#12345").is_err());
        assert!(parse_color("x", "#gggggg").is_err());
        assert!(parse_color("x", "").is_err());
    }

    #[test]
    fn bad_theme_gives_a_clear_error() {
        assert!(Theme::from_toml("name = \"Broken\"").is_err());
        let bad_color = DEFAULT_THEME_TOML.replace("#FFD98A", "not-a-color");
        let error = Theme::from_toml(&bad_color).unwrap_err();
        assert!(error.contains("focus_ring"), "{error}");
        let bad_family = DEFAULT_THEME_TOML.replace("proportional", "comic");
        assert!(Theme::from_toml(&bad_family).unwrap_err().contains("family"));
        let zero_tile = DEFAULT_THEME_TOML.replace("tile_width = 196.0", "tile_width = 0.0");
        assert!(Theme::from_toml(&zero_tile).is_err());
        let unknown = format!("{DEFAULT_THEME_TOML}\nunknown_key = 1\n");
        assert!(Theme::from_toml(&unknown).is_err());
    }

    #[test]
    fn load_active_falls_back_to_default_with_warning() {
        let dir = std::env::temp_dir().join("ezf-no-such-theme-dir");
        let (theme, warning) = load_active(&dir, "missing-theme");
        assert_eq!(theme, Theme::default_theme());
        assert!(warning.is_some());
        let (theme, warning) = load_active(&dir, "default");
        assert_eq!(theme, Theme::default_theme());
        assert!(warning.is_none());
        let (theme, warning) = load_active(&dir, "");
        assert_eq!(theme, Theme::default_theme());
        assert!(warning.is_none());
    }

    #[test]
    fn toml_output_round_trips() {
        let mut theme = Theme::default_theme();
        theme.name = "My \"Neon\" Theme".into();
        theme.colors.focus_ring = Color32::from_rgb(0x00, 0xff, 0xcc);
        theme.layout.tile_width = 200.5;
        theme.layout.corner_radius = 0.0;
        theme.background.image = Some(PathBuf::from(r"C:\Users\me\Pictures\bg 1.png"));
        theme.background.dim = 0.4;
        theme.blade_tints.favorites = Some(Color32::from_rgb(1, 2, 3));
        theme.blade_tints.hidden = None;
        theme.blade_motifs.hidden = Some(BladeMotif::Bands);
        theme.motion.motif_ms = 9000.0;
        theme.sound.volume = 0.25;
        theme.sound.tick = false;
        theme.motion.focus_ms = 80.0;
        let text = theme.to_toml();
        let parsed = Theme::from_toml(&text).unwrap();
        assert_eq!(parsed, theme);
        let default_text = Theme::default_theme().to_toml();
        assert_eq!(Theme::from_toml(&default_text).unwrap(), Theme::default_theme());
    }

    #[test]
    fn new_save_rename_and_delete_user_themes() {
        let dir = std::env::temp_dir().join(format!("ezf-theme-ops-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let base = Theme::default_theme();
        let (id, saved) = save_new_theme(&dir, &base, "Sunset Glow").unwrap();
        assert_eq!(id, "sunset-glow");
        assert_eq!(saved.name, "Sunset Glow");
        assert!(theme_path(&dir, &id).is_file());
        let (id2, _) = save_new_theme(&dir, &base, "Sunset Glow").unwrap();
        assert_eq!(id2, "sunset-glow-2");
        let (id3, _) = save_new_theme(&dir, &base, "default").unwrap();
        assert_ne!(id3, DEFAULT_THEME_NAME);

        let mut edited = saved.clone();
        edited.colors.accent = Color32::from_rgb(1, 2, 3);
        let (same_id, reread) = save_theme(&dir, &id, &edited, "Sunset Glow").unwrap();
        assert_eq!(same_id, id);
        assert_eq!(Theme::load_file(&theme_path(&dir, &id)).unwrap(), reread);

        let (new_id, renamed) = rename_theme(&dir, &id, "Night Sky").unwrap();
        assert_eq!(new_id, "night-sky");
        assert_eq!(renamed.name, "Night Sky");
        assert!(!theme_path(&dir, &id).exists(), "old file is gone");
        assert!(theme_path(&dir, &new_id).is_file());
        assert_eq!(Theme::load_file(&theme_path(&dir, &new_id)).unwrap().colors.accent, Color32::from_rgb(1, 2, 3));

        assert!(delete_theme(&dir, &new_id).unwrap());
        assert!(!theme_path(&dir, &new_id).exists());
        assert!(!delete_theme(&dir, DEFAULT_THEME_NAME).unwrap(), "default stays");
        assert!(!delete_theme(&dir, &new_id).unwrap(), "second delete is a no-op");

        // Saving over the built-in default makes a new user copy.
        let (copy_id, _) = save_theme(&dir, DEFAULT_THEME_NAME, &base, "Default").unwrap();
        assert_ne!(copy_id, DEFAULT_THEME_NAME);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slugs_are_safe_file_names() {
        assert_eq!(slugify("  Neon  Vibes! "), "neon-vibes");
        assert_eq!(slugify("***"), "theme");
        assert_eq!(slugify("C:\\Games"), "c-games");
    }

    #[test]
    fn loads_a_user_theme_file() {
        let dir = std::env::temp_dir().join(format!("ezf-theme-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let custom = DEFAULT_THEME_TOML
            .replace("name = \"Ember Blade\"", "name = \"Neon\"")
            .replace("#FFD98A", "#00ffcc");
        std::fs::write(dir.join("neon.toml"), custom).unwrap();
        let (theme, warning) = load_active(&dir, "neon");
        assert!(warning.is_none());
        assert_eq!(theme.name, "Neon");
        assert_eq!(theme.colors.focus_ring, Color32::from_rgb(0, 255, 0xcc));

        // A missing background image keeps the theme and adds a warning.
        let missing = DEFAULT_THEME_TOML
            .replace("name = \"Ember Blade\"", "name = \"No Image\"")
            .replace("image = \"\"", "image = \"C:\\\\no-such-folder\\\\missing-bg.png\"");
        std::fs::write(dir.join("no-image.toml"), missing).unwrap();
        let (theme, warning) = load_active(&dir, "no-image");
        assert_eq!(theme.name, "No Image");
        assert!(warning.unwrap_or_default().contains("background image not found"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
