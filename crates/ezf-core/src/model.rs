//! Core data types for the EZF library.

use serde::{Deserialize, Serialize};

/// Where an installed game came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Steam,
    Epic,
    Gog,
    Loose,
    Manual,
}

impl Source {
    pub const ALL: [Source; 5] = [
        Source::Steam,
        Source::Epic,
        Source::Gog,
        Source::Loose,
        Source::Manual,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Source::Steam => "Steam",
            Source::Epic => "Epic",
            Source::Gog => "GOG",
            Source::Loose => "Loose",
            Source::Manual => "Manual",
        }
    }

    pub fn parse(s: &str) -> Option<Source> {
        match s {
            "Steam" => Some(Source::Steam),
            "Epic" => Some(Source::Epic),
            "GOG" => Some(Source::Gog),
            "Loose" => Some(Source::Loose),
            "Manual" => Some(Source::Manual),
            _ => None,
        }
    }
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An installed game row. `id == 0` means the game is not stored yet.
/// Times are Unix seconds (UTC).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Game {
    pub id: i64,
    pub title: String,
    pub source: Source,
    /// Steam app ID, Epic app name, GOG ID, path hash for loose/manual, or
    /// chosen by the user for manual adds.
    pub source_id: String,
    pub install_dir: Option<String>,
    pub exe_path: Option<String>,
    pub launch_target: Option<String>,
    pub drive: Option<String>,
    pub size_bytes: Option<i64>,
    pub added_at: i64,
    pub last_launched_at: Option<i64>,
    pub launch_count: i64,
    /// Total tracked play time in seconds.
    pub playtime_secs: i64,
    pub hidden: bool,
    pub missing: bool,
    pub metadata_id: Option<i64>,
}

impl Game {
    pub fn new(source: Source, source_id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: 0,
            title: title.into(),
            source,
            source_id: source_id.into(),
            install_dir: None,
            exe_path: None,
            launch_target: None,
            drive: None,
            size_bytes: None,
            added_at: 0,
            last_launched_at: None,
            launch_count: 0,
            playtime_secs: 0,
            hidden: false,
            missing: false,
            metadata_id: None,
        }
    }
}

/// One pad input on an Xbox controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PadInput {
    A,
    B,
    X,
    Y,
    LB,
    RB,
    Back,
    Start,
    LStickUp,
    LStickDown,
    LStickLeft,
    LStickRight,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    LT,
    RT,
    RStickUp,
    RStickDown,
    RStickLeft,
    RStickRight,
}

impl PadInput {
    pub const ALL: [PadInput; 22] = [
        PadInput::A,
        PadInput::B,
        PadInput::X,
        PadInput::Y,
        PadInput::LB,
        PadInput::RB,
        PadInput::Back,
        PadInput::Start,
        PadInput::LStickUp,
        PadInput::LStickDown,
        PadInput::LStickLeft,
        PadInput::LStickRight,
        PadInput::DpadUp,
        PadInput::DpadDown,
        PadInput::DpadLeft,
        PadInput::DpadRight,
        PadInput::LT,
        PadInput::RT,
        PadInput::RStickUp,
        PadInput::RStickDown,
        PadInput::RStickLeft,
        PadInput::RStickRight,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PadInput::A => "A",
            PadInput::B => "B",
            PadInput::X => "X",
            PadInput::Y => "Y",
            PadInput::LB => "LB",
            PadInput::RB => "RB",
            PadInput::Back => "Back",
            PadInput::Start => "Start",
            PadInput::LStickUp => "LStickUp",
            PadInput::LStickDown => "LStickDown",
            PadInput::LStickLeft => "LStickLeft",
            PadInput::LStickRight => "LStickRight",
            PadInput::DpadUp => "DpadUp",
            PadInput::DpadDown => "DpadDown",
            PadInput::DpadLeft => "DpadLeft",
            PadInput::DpadRight => "DpadRight",
            PadInput::LT => "LT",
            PadInput::RT => "RT",
            PadInput::RStickUp => "RStickUp",
            PadInput::RStickDown => "RStickDown",
            PadInput::RStickLeft => "RStickLeft",
            PadInput::RStickRight => "RStickRight",
        }
    }

    pub fn parse(s: &str) -> Option<PadInput> {
        PadInput::ALL.iter().copied().find(|p| p.as_str() == s)
    }

    /// Text shown in the profile editor.
    pub fn label(self) -> &'static str {
        match self {
            PadInput::A => "A button",
            PadInput::B => "B button",
            PadInput::X => "X button",
            PadInput::Y => "Y button",
            PadInput::LB => "LB bumper",
            PadInput::RB => "RB bumper",
            PadInput::Back => "Back button",
            PadInput::Start => "Start button",
            PadInput::LStickUp => "Left stick up",
            PadInput::LStickDown => "Left stick down",
            PadInput::LStickLeft => "Left stick left",
            PadInput::LStickRight => "Left stick right",
            PadInput::DpadUp => "D-pad up",
            PadInput::DpadDown => "D-pad down",
            PadInput::DpadLeft => "D-pad left",
            PadInput::DpadRight => "D-pad right",
            PadInput::LT => "LT trigger",
            PadInput::RT => "RT trigger",
            PadInput::RStickUp => "Right stick up",
            PadInput::RStickDown => "Right stick down",
            PadInput::RStickLeft => "Right stick left",
            PadInput::RStickRight => "Right stick right",
        }
    }
}

/// What the bridge sends for a pad input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyOutput {
    /// A keyboard key, as a Windows virtual-key code.
    Key(u16),
    MouseLeft,
    MouseRight,
    /// Right stick moves the mouse.
    MouseLook,
    /// Send nothing for this input.
    None,
}

impl KeyOutput {
    /// Keyboard keys the bridge can send, with their names.
    pub const KEYS: &'static [(&'static str, u16)] = &[
        ("A", 0x41),
        ("B", 0x42),
        ("C", 0x43),
        ("D", 0x44),
        ("E", 0x45),
        ("F", 0x46),
        ("G", 0x47),
        ("H", 0x48),
        ("I", 0x49),
        ("J", 0x4A),
        ("K", 0x4B),
        ("L", 0x4C),
        ("M", 0x4D),
        ("N", 0x4E),
        ("O", 0x4F),
        ("P", 0x50),
        ("Q", 0x51),
        ("R", 0x52),
        ("S", 0x53),
        ("T", 0x54),
        ("U", 0x55),
        ("V", 0x56),
        ("W", 0x57),
        ("X", 0x58),
        ("Y", 0x59),
        ("Z", 0x5A),
        ("0", 0x30),
        ("1", 0x31),
        ("2", 0x32),
        ("3", 0x33),
        ("4", 0x34),
        ("5", 0x35),
        ("6", 0x36),
        ("7", 0x37),
        ("8", 0x38),
        ("9", 0x39),
        ("Space", 0x20),
        ("LShift", 0xA0),
        ("LCtrl", 0xA2),
        ("Tab", 0x09),
        ("Escape", 0x1B),
        ("Enter", 0x0D),
        ("Backspace", 0x08),
        ("Up", 0x26),
        ("Down", 0x28),
        ("Left", 0x25),
        ("Right", 0x27),
    ];

    /// Stored token: key name, `left_mouse`, `right_mouse`, `mouse_look`,
    /// or `none`.
    pub fn as_str(self) -> String {
        match self {
            KeyOutput::Key(vk) => key_name(vk)
                .map(str::to_string)
                .unwrap_or_else(|| format!("key {vk}")),
            KeyOutput::MouseLeft => "left_mouse".into(),
            KeyOutput::MouseRight => "right_mouse".into(),
            KeyOutput::MouseLook => "mouse_look".into(),
            KeyOutput::None => "none".into(),
        }
    }

    pub fn parse(s: &str) -> Option<KeyOutput> {
        match s {
            "left_mouse" | "Left mouse" => Some(KeyOutput::MouseLeft),
            "right_mouse" | "Right mouse" => Some(KeyOutput::MouseRight),
            "mouse_look" | "Mouse look" => Some(KeyOutput::MouseLook),
            "none" | "None" => Some(KeyOutput::None),
            other => key_vk(other).map(KeyOutput::Key),
        }
    }

    /// Text shown in the profile editor.
    pub fn label(self) -> String {
        match self {
            KeyOutput::Key(vk) => match key_name(vk) {
                Some(name) if name.len() == 1 => format!("Key {name}"),
                Some(name) => name.to_string(),
                None => format!("key {vk}"),
            },
            KeyOutput::MouseLeft => "Left mouse".into(),
            KeyOutput::MouseRight => "Right mouse".into(),
            KeyOutput::MouseLook => "Mouse look".into(),
            KeyOutput::None => "None".into(),
        }
    }

    /// Every output the editor can cycle through.
    pub fn all() -> Vec<KeyOutput> {
        let mut out: Vec<KeyOutput> = Self::KEYS
            .iter()
            .map(|(_, vk)| KeyOutput::Key(*vk))
            .collect();
        out.extend([
            KeyOutput::MouseLeft,
            KeyOutput::MouseRight,
            KeyOutput::MouseLook,
            KeyOutput::None,
        ]);
        out
    }

    /// Next output in the cycle list after `self`.
    pub fn cycle_next(self, step: i32) -> KeyOutput {
        let all = Self::all();
        let index = all.iter().position(|o| *o == self).unwrap_or(0) as i32;
        let len = all.len() as i32;
        let next = ((index + step) % len + len) % len;
        all[next as usize]
    }
}

/// Name of a keyboard key from its virtual-key code.
pub fn key_name(vk: u16) -> Option<&'static str> {
    KeyOutput::KEYS
        .iter()
        .find(|(_, code)| *code == vk)
        .map(|(name, _)| *name)
}

/// Virtual-key code of a named keyboard key (case does not matter).
pub fn key_vk(name: &str) -> Option<u16> {
    KeyOutput::KEYS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, code)| *code)
}

/// How the bridge sends input to a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum OutputMode {
    #[default]
    KeyboardMouse,
    VirtualPad,
}

impl OutputMode {
    pub const ALL: [OutputMode; 2] = [OutputMode::KeyboardMouse, OutputMode::VirtualPad];

    pub fn as_str(self) -> &'static str {
        match self {
            OutputMode::KeyboardMouse => "keyboard_mouse",
            OutputMode::VirtualPad => "virtual_pad",
        }
    }

    pub fn parse(s: &str) -> Option<OutputMode> {
        match s {
            "keyboard_mouse" | "kbm" | "on" => Some(OutputMode::KeyboardMouse),
            "virtual_pad" => Some(OutputMode::VirtualPad),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            OutputMode::KeyboardMouse => "Keyboard and mouse",
            OutputMode::VirtualPad => "Virtual pad (Xbox 360)",
        }
    }

    pub fn cycle_next(self, step: i32) -> OutputMode {
        let index = Self::ALL.iter().position(|m| *m == self).unwrap_or(0) as i32;
        let len = Self::ALL.len() as i32;
        let next = ((index + step) % len + len) % len;
        Self::ALL[next as usize]
    }
}

/// Launch options for one game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchOptions {
    pub game_id: i64,
    /// Extra command line arguments, parsed with shell-like quoting.
    pub args: String,
    /// Working folder for the game process. Empty uses the game folder.
    pub work_dir: String,
    pub run_as_admin: bool,
}

/// One saved controller bridge profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeProfile {
    pub id: i64,
    pub name: String,
    pub builtin: bool,
    pub bindings: Vec<(PadInput, KeyOutput)>,
    pub output_mode: OutputMode,
    /// Left stick deadzone, 0..=0.9.
    pub deadzone: f32,
    /// Stick sensitivity multiplier, 0.1..=3.0.
    pub sensitivity: f32,
}

#[derive(Serialize, Deserialize)]
struct BindingJson {
    pad: String,
    out: String,
}

impl BridgeProfile {
    /// The fixed keyboard-and-mouse mapping EZF started with.
    pub fn builtin_bindings() -> Vec<(PadInput, KeyOutput)> {
        use KeyOutput::*;
        vec![
            (PadInput::A, Key(0x20)),     // Space
            (PadInput::B, Key(0xA0)),     // LShift
            (PadInput::X, Key(0x45)),     // E
            (PadInput::Y, Key(0x52)),     // R
            (PadInput::LB, Key(0x51)),    // Q
            (PadInput::RB, Key(0x46)),    // F
            (PadInput::Back, Key(0x09)),  // Tab
            (PadInput::Start, Key(0x1B)), // Escape
            (PadInput::LStickUp, Key(0x57)),    // W
            (PadInput::LStickDown, Key(0x53)),  // S
            (PadInput::LStickLeft, Key(0x41)),  // A
            (PadInput::LStickRight, Key(0x44)), // D
            (PadInput::DpadUp, Key(0x26)),
            (PadInput::DpadDown, Key(0x28)),
            (PadInput::DpadLeft, Key(0x25)),
            (PadInput::DpadRight, Key(0x27)),
            (PadInput::LT, MouseRight),
            (PadInput::RT, MouseLeft),
            (PadInput::RStickUp, MouseLook),
            (PadInput::RStickDown, MouseLook),
            (PadInput::RStickLeft, MouseLook),
            (PadInput::RStickRight, MouseLook),
        ]
    }

    /// Unsaved copy of the built-in profile.
    pub fn builtin_default() -> Self {
        Self {
            id: 0,
            name: "Keyboard and mouse".into(),
            builtin: true,
            bindings: Self::builtin_bindings(),
            output_mode: OutputMode::KeyboardMouse,
            deadzone: 0.25,
            sensitivity: 1.0,
        }
    }

    /// Output bound to a pad input. Missing bindings send nothing.
    pub fn output(&self, input: PadInput) -> KeyOutput {
        self.bindings
            .iter()
            .find(|(pad, _)| *pad == input)
            .map(|(_, out)| *out)
            .unwrap_or(KeyOutput::None)
    }

    /// Change or add the output for one pad input.
    pub fn set_output(&mut self, input: PadInput, output: KeyOutput) {
        if let Some(slot) = self.bindings.iter_mut().find(|(pad, _)| *pad == input) {
            slot.1 = output;
        } else {
            self.bindings.push((input, output));
        }
    }

    /// JSON text stored in the database.
    pub fn bindings_json(&self) -> String {
        encode_bindings(&self.bindings)
    }
}

/// Encode bindings as JSON for the database.
pub fn encode_bindings(bindings: &[(PadInput, KeyOutput)]) -> String {
    let rows: Vec<BindingJson> = bindings
        .iter()
        .map(|(pad, out)| BindingJson {
            pad: pad.as_str().to_string(),
            out: out.as_str(),
        })
        .collect();
    serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into())
}

/// Decode bindings from the database. Unknown entries are skipped.
pub fn decode_bindings(raw: &str) -> Vec<(PadInput, KeyOutput)> {
    let rows: Vec<BindingJson> = match serde_json::from_str(raw) {
        Ok(rows) => rows,
        Err(_) => return Vec::new(),
    };
    let mut out: Vec<(PadInput, KeyOutput)> = Vec::new();
    for row in rows {
        let Some(pad) = PadInput::parse(&row.pad) else {
            continue;
        };
        let Some(out_key) = KeyOutput::parse(&row.out) else {
            continue;
        };
        if let Some(slot) = out.iter_mut().find(|(p, _)| *p == pad) {
            slot.1 = out_key;
        } else {
            out.push((pad, out_key));
        }
    }
    out
}

/// How the bridge treats one game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum BridgeMode {
    /// Use the global bridge switch.
    #[default]
    Default,
    /// Turn the bridge on when this game starts.
    On,
    /// Keep the bridge off for this game.
    Off,
}

impl BridgeMode {
    pub const ALL: [BridgeMode; 3] = [BridgeMode::Default, BridgeMode::On, BridgeMode::Off];

    pub fn as_str(self) -> &'static str {
        match self {
            BridgeMode::Default => "default",
            BridgeMode::On => "on",
            BridgeMode::Off => "off",
        }
    }

    pub fn parse(s: &str) -> Option<BridgeMode> {
        match s {
            "default" => Some(BridgeMode::Default),
            "on" => Some(BridgeMode::On),
            "off" => Some(BridgeMode::Off),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            BridgeMode::Default => "Use the bridge switch",
            BridgeMode::On => "On for this game",
            BridgeMode::Off => "Off for this game",
        }
    }

    /// Next mode in the cycle list.
    pub fn cycle_next(self, step: i32) -> BridgeMode {
        let index = Self::ALL.iter().position(|m| *m == self).unwrap_or(0) as i32;
        let len = Self::ALL.len() as i32;
        let next = ((index + step) % len + len) % len;
        Self::ALL[next as usize]
    }
}

/// Human text for a play time in seconds.
pub fn playtime_text(secs: i64) -> String {
    if secs <= 0 {
        return "not played yet".into();
    }
    if secs < 60 {
        return "less than 1 min".into();
    }
    if secs < 3600 {
        return format!("{} min", secs / 60);
    }
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    if mins == 0 {
        format!("{hours} h")
    } else {
        format!("{hours} h {mins} min")
    }
}

/// How a metadata row was matched to a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchVia {
    Igdb,
    Steam,
    Manual,
}

impl MatchVia {
    pub fn as_str(self) -> &'static str {
        match self {
            MatchVia::Igdb => "IGDB",
            MatchVia::Steam => "Steam",
            MatchVia::Manual => "manual",
        }
    }

    pub fn parse(s: &str) -> Option<MatchVia> {
        match s {
            "IGDB" => Some(MatchVia::Igdb),
            "Steam" => Some(MatchVia::Steam),
            "manual" => Some(MatchVia::Manual),
            _ => None,
        }
    }
}

/// Scraped metadata row. `id == 0` means the row is not stored yet.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    pub id: i64,
    pub title: String,
    pub summary: Option<String>,
    pub genres: Vec<String>,
    pub publishers: Vec<String>,
    pub developers: Vec<String>,
    pub release_date: Option<String>,
    pub cover_url: Option<String>,
    pub header_url: Option<String>,
    pub background_url: Option<String>,
    pub player_current: Option<i64>,
    pub player_peak: Option<i64>,
    pub player_source: Option<String>,
    pub players_fetched_at: Option<i64>,
    pub matched_via: Option<MatchVia>,
    pub match_confidence: Option<f64>,
    pub fetched_at: i64,
    /// IGDB rating count. Shown for games with no live player count.
    pub rating_count: Option<i64>,
    /// IGDB user rating, 0..=100.
    pub rating: Option<f64>,
    /// IGDB artwork image URLs, best first.
    pub artworks: Vec<String>,
    /// Series name from IGDB: first collection name, else first franchise.
    pub series: Option<String>,
    /// Trailer watch link from IGDB (a YouTube URL), shown as a button.
    pub video_url: Option<String>,
}

/// Where the user is with one game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum GameStatus {
    #[default]
    None,
    Backlog,
    Playing,
    Finished,
    OnHold,
    Dropped,
}

impl GameStatus {
    pub const ALL: [GameStatus; 6] = [
        GameStatus::None,
        GameStatus::Backlog,
        GameStatus::Playing,
        GameStatus::Finished,
        GameStatus::OnHold,
        GameStatus::Dropped,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            GameStatus::None => "none",
            GameStatus::Backlog => "backlog",
            GameStatus::Playing => "playing",
            GameStatus::Finished => "finished",
            GameStatus::OnHold => "on_hold",
            GameStatus::Dropped => "dropped",
        }
    }

    pub fn parse(s: &str) -> Option<GameStatus> {
        match s {
            "none" => Some(GameStatus::None),
            "backlog" => Some(GameStatus::Backlog),
            "playing" => Some(GameStatus::Playing),
            "finished" => Some(GameStatus::Finished),
            "on_hold" => Some(GameStatus::OnHold),
            "dropped" => Some(GameStatus::Dropped),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GameStatus::None => "No status",
            GameStatus::Backlog => "Backlog",
            GameStatus::Playing => "Playing",
            GameStatus::Finished => "Finished",
            GameStatus::OnHold => "On hold",
            GameStatus::Dropped => "Dropped",
        }
    }
}

/// One user tag, with the number of games that have it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub game_count: i64,
}

/// One finished play session of a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaySession {
    pub id: i64,
    pub game_id: i64,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub duration_secs: i64,
}

/// Per-game user data. Never touched by store scans.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserPrefs {
    pub game_id: i64,
    /// 0 = unrated, 1..=5 stars.
    pub interest: u8,
    pub custom_cover: Option<String>,
    pub custom_background: Option<String>,
    /// Pinned to the Favorites view.
    pub favorite: bool,
    /// Bridge profile for this game. `None` uses the default profile.
    pub bridge_profile_id: Option<i64>,
    /// When the bridge turns on for this game.
    pub bridge_mode: BridgeMode,
    /// Where the user is with this game.
    pub status: GameStatus,
    /// Single-line notes, up to 500 characters.
    pub notes: String,
}

impl UserPrefs {
    pub fn default_for(game_id: i64) -> Self {
        Self {
            game_id,
            interest: 0,
            custom_cover: None,
            custom_background: None,
            favorite: false,
            bridge_profile_id: None,
            bridge_mode: BridgeMode::Default,
            status: GameStatus::None,
            notes: String::new(),
        }
    }
}

/// One library row: game plus optional metadata and prefs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameEntry {
    pub game: Game,
    pub metadata: Option<Metadata>,
    pub prefs: UserPrefs,
    pub launch_options: LaunchOptions,
}

/// A user-made collection of games. `game_count` is filled by the repo list.
/// `rules` is `None` for a manual collection and holds the filter for a smart
/// collection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub game_count: i64,
    #[serde(default)]
    pub rules: Option<crate::filter::GameFilter>,
}

/// A loose-install executable waiting for the user to confirm or dismiss it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LooseCandidate {
    /// Normalized exe path (lowercase, backslashes).
    pub path: String,
    pub exe_name: String,
    pub folder: String,
    pub title: String,
    pub first_seen_at: i64,
}

/// A loose-install path the user dismissed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DismissedPath {
    pub path: String,
    pub dismissed_at: i64,
}

/// Sidebar views in the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LibraryView {
    All,
    Favorites,
    Recent,
    Playing,
    Backlog,
    Steam,
    Epic,
    Gog,
    Loose,
    Hidden,
}

impl LibraryView {
    pub const ALL: [LibraryView; 10] = [
        LibraryView::All,
        LibraryView::Favorites,
        LibraryView::Recent,
        LibraryView::Playing,
        LibraryView::Backlog,
        LibraryView::Steam,
        LibraryView::Epic,
        LibraryView::Gog,
        LibraryView::Loose,
        LibraryView::Hidden,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            LibraryView::All => "all",
            LibraryView::Favorites => "favorites",
            LibraryView::Recent => "recent",
            LibraryView::Playing => "playing",
            LibraryView::Backlog => "backlog",
            LibraryView::Steam => "steam",
            LibraryView::Epic => "epic",
            LibraryView::Gog => "gog",
            LibraryView::Loose => "loose",
            LibraryView::Hidden => "hidden",
        }
    }

    pub fn parse(s: &str) -> Option<LibraryView> {
        match s {
            "all" => Some(LibraryView::All),
            "favorites" => Some(LibraryView::Favorites),
            "recent" => Some(LibraryView::Recent),
            "playing" => Some(LibraryView::Playing),
            "backlog" => Some(LibraryView::Backlog),
            "steam" => Some(LibraryView::Steam),
            "epic" => Some(LibraryView::Epic),
            "gog" => Some(LibraryView::Gog),
            "loose" => Some(LibraryView::Loose),
            "hidden" => Some(LibraryView::Hidden),
            _ => None,
        }
    }
}

/// How the sidebar view arranges games.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    Tiles,
    List,
}

impl Layout {
    pub fn as_str(self) -> &'static str {
        match self {
            Layout::Tiles => "tiles",
            Layout::List => "list",
        }
    }

    pub fn parse(s: &str) -> Option<Layout> {
        match s {
            "tiles" => Some(Layout::Tiles),
            "list" => Some(Layout::List),
            _ => None,
        }
    }
}

/// How the library scrolls: plain scrolling or the carousel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrowsingMode {
    Scroll,
    Carousel,
}

impl BrowsingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            BrowsingMode::Scroll => "scroll",
            BrowsingMode::Carousel => "carousel",
        }
    }

    pub fn parse(s: &str) -> Option<BrowsingMode> {
        match s {
            "scroll" => Some(BrowsingMode::Scroll),
            "carousel" => Some(BrowsingMode::Carousel),
            _ => None,
        }
    }
}

/// Sort options for the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortKey {
    Title,
    ReleaseDate,
    Publisher,
    Genre,
    Interest,
    LastPlayed,
    RecentlyAdded,
    Playtime,
}

impl SortKey {
    pub const ALL: [SortKey; 8] = [
        SortKey::Title,
        SortKey::ReleaseDate,
        SortKey::Publisher,
        SortKey::Genre,
        SortKey::Interest,
        SortKey::LastPlayed,
        SortKey::RecentlyAdded,
        SortKey::Playtime,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SortKey::Title => "title",
            SortKey::ReleaseDate => "release_date",
            SortKey::Publisher => "publisher",
            SortKey::Genre => "genre",
            SortKey::Interest => "interest",
            SortKey::LastPlayed => "last_played",
            SortKey::RecentlyAdded => "recently_added",
            SortKey::Playtime => "playtime",
        }
    }

    pub fn parse(s: &str) -> Option<SortKey> {
        match s {
            "title" => Some(SortKey::Title),
            "release_date" => Some(SortKey::ReleaseDate),
            "publisher" => Some(SortKey::Publisher),
            "genre" => Some(SortKey::Genre),
            "interest" => Some(SortKey::Interest),
            "last_played" => Some(SortKey::LastPlayed),
            "recently_added" => Some(SortKey::RecentlyAdded),
            "playtime" => Some(SortKey::Playtime),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_strings_round_trip() {
        for s in Source::ALL {
            assert_eq!(Source::parse(s.as_str()), Some(s));
        }
        for v in LibraryView::ALL {
            assert_eq!(LibraryView::parse(v.as_str()), Some(v));
        }
        for k in SortKey::ALL {
            assert_eq!(SortKey::parse(k.as_str()), Some(k));
        }
        for s in GameStatus::ALL {
            assert_eq!(GameStatus::parse(s.as_str()), Some(s));
        }
        assert_eq!(GameStatus::None.label(), "No status");
        assert_eq!(GameStatus::OnHold.label(), "On hold");
        assert_eq!(GameStatus::parse("unknown"), None);
        assert_eq!(Layout::parse(Layout::List.as_str()), Some(Layout::List));
        assert_eq!(
            BrowsingMode::parse(BrowsingMode::Carousel.as_str()),
            Some(BrowsingMode::Carousel)
        );
        assert_eq!(MatchVia::parse(MatchVia::Igdb.as_str()), Some(MatchVia::Igdb));
        assert_eq!(Source::parse("unknown"), None);
    }

    #[test]
    fn pad_inputs_and_bridge_modes_round_trip() {
        for pad in PadInput::ALL {
            assert_eq!(PadInput::parse(pad.as_str()), Some(pad));
        }
        for mode in BridgeMode::ALL {
            assert_eq!(BridgeMode::parse(mode.as_str()), Some(mode));
        }
        for mode in OutputMode::ALL {
            assert_eq!(OutputMode::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(OutputMode::VirtualPad.cycle_next(1), OutputMode::KeyboardMouse);
        assert_eq!(OutputMode::KeyboardMouse.cycle_next(1), OutputMode::VirtualPad);
        assert_eq!(BridgeMode::default(), BridgeMode::Default);
        assert_eq!(BridgeMode::Off.cycle_next(1), BridgeMode::Default);
        assert_eq!(BridgeMode::Default.cycle_next(-1), BridgeMode::Off);
    }

    #[test]
    fn key_outputs_store_and_parse() {
        for (name, vk) in KeyOutput::KEYS {
            let out = KeyOutput::Key(*vk);
            assert_eq!(out.as_str(), *name);
            assert_eq!(KeyOutput::parse(name), Some(out));
            assert!(KeyOutput::parse(&name.to_lowercase()).is_some(), "names ignore case");
        }
        for out in [
            KeyOutput::MouseLeft,
            KeyOutput::MouseRight,
            KeyOutput::MouseLook,
            KeyOutput::None,
        ] {
            assert_eq!(KeyOutput::parse(&out.as_str()), Some(out));
        }
        assert_eq!(KeyOutput::parse("no such thing"), None);
        assert_eq!(KeyOutput::parse("Space").unwrap().label(), "Space");
        assert_eq!(KeyOutput::parse("E").unwrap().label(), "Key E");
        assert_eq!(KeyOutput::MouseLeft.label(), "Left mouse");
    }

    #[test]
    fn bindings_encode_and_decode() {
        let builtin = BridgeProfile::builtin_bindings();
        let json = encode_bindings(&builtin);
        let mut back = decode_bindings(&json);
        assert_eq!(back, builtin);
        // Unknown rows are skipped, the rest still decode.
        let mixed = r#"[{"pad":"A","out":"Space"},{"pad":"Nope","out":"E"},{"pad":"B","out":"NoKey"}]"#;
        back = decode_bindings(mixed);
        assert_eq!(back, vec![(PadInput::A, KeyOutput::Key(0x20))]);
        assert!(decode_bindings("not json").is_empty());
    }

    #[test]
    fn profile_output_and_set_output() {
        let mut profile = BridgeProfile::builtin_default();
        assert_eq!(profile.output(PadInput::A), KeyOutput::Key(0x20));
        profile.set_output(PadInput::A, KeyOutput::MouseLeft);
        assert_eq!(profile.output(PadInput::A), KeyOutput::MouseLeft);
        profile.set_output(PadInput::A, KeyOutput::None);
        assert_eq!(profile.output(PadInput::A), KeyOutput::None);
        // A missing binding sends nothing.
        profile.bindings.clear();
        assert_eq!(profile.output(PadInput::A), KeyOutput::None);
    }

    #[test]
    fn playtime_text_reads_naturally() {
        assert_eq!(playtime_text(0), "not played yet");
        assert_eq!(playtime_text(-5), "not played yet");
        assert_eq!(playtime_text(45), "less than 1 min");
        assert_eq!(playtime_text(600), "10 min");
        assert_eq!(playtime_text(3600), "1 h");
        assert_eq!(playtime_text(11_520), "3 h 12 min");
    }
}
