//! Built-in font choices for themes.
//!
//! Each font is embedded from `assets/fonts/<id>/`. All are SIL Open Font
//! License 1.1; each folder has its `OFL.txt`. A theme picks a font with
//! `fonts.family = "<id>"`. The older values "proportional" and "monospace"
//! still work.

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

/// One built-in font a theme can pick.
pub struct FontChoice {
    /// Value for `fonts.family` in a theme file.
    pub id: &'static str,
    /// Name shown in the theme editor.
    pub label: &'static str,
    /// Embedded TTF file.
    pub bytes: &'static [u8],
}

/// The 20 built-in font choices.
pub const FONT_CHOICES: [FontChoice; 20] = [
    FontChoice {
        id: "rajdhani",
        label: "Rajdhani",
        bytes: include_bytes!("../assets/fonts/rajdhani/Rajdhani-Medium.ttf"),
    },
    FontChoice {
        id: "chakra-petch",
        label: "Chakra Petch",
        bytes: include_bytes!("../assets/fonts/chakra-petch/ChakraPetch-Medium.ttf"),
    },
    FontChoice {
        id: "orbitron",
        label: "Orbitron",
        bytes: include_bytes!("../assets/fonts/orbitron/Orbitron.ttf"),
    },
    FontChoice {
        id: "exo-2",
        label: "Exo 2",
        bytes: include_bytes!("../assets/fonts/exo-2/Exo2.ttf"),
    },
    FontChoice {
        id: "oxanium",
        label: "Oxanium",
        bytes: include_bytes!("../assets/fonts/oxanium/Oxanium.ttf"),
    },
    FontChoice {
        id: "russo-one",
        label: "Russo One",
        bytes: include_bytes!("../assets/fonts/russo-one/RussoOne-Regular.ttf"),
    },
    FontChoice {
        id: "audiowide",
        label: "Audiowide",
        bytes: include_bytes!("../assets/fonts/audiowide/Audiowide-Regular.ttf"),
    },
    FontChoice {
        id: "michroma",
        label: "Michroma",
        bytes: include_bytes!("../assets/fonts/michroma/Michroma-Regular.ttf"),
    },
    FontChoice {
        id: "quantico",
        label: "Quantico",
        bytes: include_bytes!("../assets/fonts/quantico/Quantico-Regular.ttf"),
    },
    FontChoice {
        id: "electrolize",
        label: "Electrolize",
        bytes: include_bytes!("../assets/fonts/electrolize/Electrolize-Regular.ttf"),
    },
    FontChoice {
        id: "press-start-2p",
        label: "Press Start 2P",
        bytes: include_bytes!("../assets/fonts/press-start-2p/PressStart2P-Regular.ttf"),
    },
    FontChoice {
        id: "vt323",
        label: "VT323",
        bytes: include_bytes!("../assets/fonts/vt323/VT323-Regular.ttf"),
    },
    FontChoice {
        id: "silkscreen",
        label: "Silkscreen",
        bytes: include_bytes!("../assets/fonts/silkscreen/Silkscreen-Regular.ttf"),
    },
    FontChoice {
        id: "pixelify-sans",
        label: "Pixelify Sans",
        bytes: include_bytes!("../assets/fonts/pixelify-sans/PixelifySans.ttf"),
    },
    FontChoice {
        id: "zen-dots",
        label: "Zen Dots",
        bytes: include_bytes!("../assets/fonts/zen-dots/ZenDots-Regular.ttf"),
    },
    FontChoice {
        id: "share-tech-mono",
        label: "Share Tech Mono",
        bytes: include_bytes!("../assets/fonts/share-tech-mono/ShareTechMono-Regular.ttf"),
    },
    FontChoice {
        id: "space-mono",
        label: "Space Mono",
        bytes: include_bytes!("../assets/fonts/space-mono/SpaceMono-Regular.ttf"),
    },
    FontChoice {
        id: "syne-mono",
        label: "Syne Mono",
        bytes: include_bytes!("../assets/fonts/syne-mono/SyneMono-Regular.ttf"),
    },
    FontChoice {
        id: "jersey-10",
        label: "Jersey 10",
        bytes: include_bytes!("../assets/fonts/jersey-10/Jersey10-Regular.ttf"),
    },
    FontChoice {
        id: "aldrich",
        label: "Aldrich",
        bytes: include_bytes!("../assets/fonts/aldrich/Aldrich-Regular.ttf"),
    },
];

/// The two built-in egui font families, plus the 20 font choices, in picker
/// order: (id, display name).
pub fn picker_choices() -> Vec<(&'static str, &'static str)> {
    let mut out = vec![
        ("proportional", "Proportional"),
        ("monospace", "Monospace"),
    ];
    out.extend(FONT_CHOICES.iter().map(|c| (c.id, c.label)));
    out
}

/// True when `id` is "proportional", "monospace", or a built-in font id.
pub fn is_known_family(id: &str) -> bool {
    let id = id.trim().to_ascii_lowercase();
    matches!(id.as_str(), "proportional" | "monospace")
        || FONT_CHOICES.iter().any(|c| c.id == id)
}

/// The egui font family for a theme's `fonts.family` value.
pub fn family_for(id: &str) -> FontFamily {
    let id = id.trim().to_ascii_lowercase();
    match id.as_str() {
        "monospace" => FontFamily::Monospace,
        "proportional" => FontFamily::Proportional,
        other => FONT_CHOICES
            .iter()
            .find(|c| c.id == other)
            .map(|c| FontFamily::Name(c.id.into()))
            .unwrap_or(FontFamily::Proportional),
    }
}

/// Name to show for a theme's `fonts.family` value.
pub fn display_name(id: &str) -> &'static str {
    let id = id.trim().to_ascii_lowercase();
    match id.as_str() {
        "proportional" => "Proportional",
        "monospace" => "Monospace",
        _ => FONT_CHOICES
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.label)
            .unwrap_or("Proportional"),
    }
}

/// Register every built-in font family with egui. Each family uses the
/// chosen font first, then the default proportional fonts as fallback for
/// symbols the font does not have (stars, hearts, arrows, emoji).
pub fn install(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let fallback = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for choice in &FONT_CHOICES {
        let key = format!("ezf-font-{}", choice.id);
        defs.font_data
            .insert(key.clone(), Arc::new(FontData::from_static(choice.bytes)));
        let mut list = vec![key];
        list.extend(fallback.iter().cloned());
        defs.families.insert(FontFamily::Name(choice.id.into()), list);
    }
    ctx.set_fonts(defs);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_choices_have_unique_ids_and_data() {
        let mut ids: Vec<&str> = FONT_CHOICES.iter().map(|c| c.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), FONT_CHOICES.len());
        assert_eq!(FONT_CHOICES.len(), 20);
        for choice in &FONT_CHOICES {
            assert!(!choice.label.is_empty());
            assert!(choice.bytes.len() > 10_000, "{} has font data", choice.id);
            assert!(is_known_family(choice.id));
            assert_eq!(family_for(choice.id), FontFamily::Name(choice.id.into()));
            assert_eq!(display_name(choice.id), choice.label);
        }
    }

    #[test]
    fn built_in_families_and_unknown_names() {
        assert_eq!(family_for("proportional"), FontFamily::Proportional);
        assert_eq!(family_for("monospace"), FontFamily::Monospace);
        assert_eq!(family_for(" Monospace "), FontFamily::Monospace);
        assert_eq!(family_for("no-such-font"), FontFamily::Proportional);
        assert_eq!(display_name("no-such-font"), "Proportional");
        assert!(is_known_family("proportional"));
        assert!(is_known_family("monospace"));
        assert!(!is_known_family("comic-sans"));
        assert_eq!(picker_choices().len(), 22);
    }
}
