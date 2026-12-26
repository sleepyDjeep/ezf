//! Loose-install scanner: walks the scan roots for `.exe` files and sorts
//! them by folder.
//!
//! One exe per folder is chosen (the best score). A folder's best exe that
//! scores at or above [`AUTO_ACCEPT_SCORE`] becomes a Loose game at once.
//! Unclear ones become review candidates (`loose_candidates`): the user
//! confirms a candidate or dismisses it. Other exes in a candidate folder are
//! offered by the review screen ("Pick different exe").
//!
//! Tool folders (runtimes, SDKs, scripts, Program Files apps) are skipped.
//! Known store game folders, confirmed games, and dismissed paths are skipped.

use super::{drive_of, is_ignored_dir_name, is_ignored_exe_name, Progress};
use crate::model::{Game, LooseCandidate, Source};
use crate::{now_unix, repo, Error, Result};
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// How deep below a scan root the loose scan looks.
pub const MAX_DEPTH: usize = 8;

/// A folder's best exe with this score or more becomes a Loose game at once.
pub const AUTO_ACCEPT_SCORE: i32 = 75;

/// Exes smaller than this are never auto-accepted (stubs, icons, tiny tests).
const MIN_AUTO_ACCEPT_SIZE: u64 = 16 * 1024;

/// What one loose scan did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LooseScanResult {
    /// New candidates added for review.
    pub added: usize,
    /// Candidates removed (exe gone, or no longer the folder's best exe).
    pub removed: usize,
    /// Clear games accepted as Loose games by the scoring rules.
    pub auto_accepted: usize,
}

/// Stable identity for a loose/manual game, from its exe path.
/// The same path always gives the same id, so pref data survives rescans.
pub fn path_id(path: &str) -> String {
    let key = repo::normalize_path(path);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("path:{hash:016x}")
}

/// Fixed local drives on this PC, as root paths such as "C:\\".
#[cfg(windows)]
pub fn fixed_drives() -> Vec<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root_path_name: *const u16) -> u32;
    }
    const DRIVE_FIXED: u32 = 3;
    let mut out = Vec::new();
    for letter in b'C'..=b'Z' {
        let root = format!("{}:\\", letter as char);
        let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let kind = unsafe { GetDriveTypeW(wide.as_ptr()) };
        if kind == DRIVE_FIXED {
            out.push(root);
        }
    }
    out
}

#[cfg(not(windows))]
pub fn fixed_drives() -> Vec<String> {
    vec!["/".to_string()]
}

// ---------------------------------------------------------------------------
// Tool folders
// ---------------------------------------------------------------------------

/// Folder names that hold tools, runtimes, or app files, never a game exe.
/// Such a folder and everything below it is skipped by the loose scan.
pub fn is_tool_dir_name(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    if n.is_empty() {
        return false;
    }
    // Hidden and dot folders (.git, .cargo, .pixi, ...).
    if n.starts_with('.') {
        return true;
    }
    const EXACT: &[&str] = &[
        "python",
        "python_embeded",
        "python_embedded",
        "scripts",
        "site-packages",
        "jdk",
        "jre",
        "node",
        "nodejs",
        "node_modules",
        "redist",
        "_redist",
        "redistributable",
        "redistributables",
        "support",
        "public_tools",
        "extras",
        "devtools",
        "help",
        "splash",
        "stats",
        "setup",
        "uninstall",
        "dependencies",
        "directx",
        "dx9",
        "vcredist",
        "crashreporter",
        "engine",
        "oem",
        "preload",
        "steamfiles",
        "payload",
        "comfy",
        "comfyui",
        "envs",
        "conda",
        "miniconda",
        "anaconda",
        "conda-meta",
        "cmake",
        "llvm",
        "mingw",
        "mingw64",
        "msys",
        "msys64",
        "cygwin",
        "android",
        "android-sdk",
        "gradle",
        "maven",
        "wheels",
        "pip",
        "golang",
        "rustup",
        "cargo",
        "dotnet",
        "tools",
        "tool",
        "program files",
        "program files (x86)",
        "programdata",
    ];
    if EXACT.contains(&n.as_str()) {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "python",
        "jdk",
        "jre",
        "comfy",
        "node-",
        "node_",
        "venv",
        "conda",
    ];
    PREFIXES.iter().any(|p| n.starts_with(p))
}

/// True when any folder in `folder` is a tool folder.
pub fn is_tool_folder(folder: &str) -> bool {
    Path::new(folder).components().any(|part| {
        let text = part.as_os_str().to_string_lossy();
        is_tool_dir_name(&text)
    })
}

// ---------------------------------------------------------------------------
// Scoring
// ---------------------------------------------------------------------------

/// One exe file found in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ExeFile {
    /// Normalized lowercase path for the database and launch target.
    path: String,
    /// Path with the real folder and file case, used for name matching.
    actual_path: PathBuf,
    exe_name: String,
    title: String,
    size: u64,
}

/// Folder names that hold the real exe of a game below its install folder
/// (Unreal, Unity, and similar layouts).
fn is_exe_subdir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "bin"
            | "binaries"
            | "win64"
            | "win32"
            | "x64"
            | "x86"
            | "x64 binaries"
            | "win64 binaries"
            | "win64eos"
            | "base"
            | "exe"
    )
}

/// The game's own folder: the exe folder, with bin-style subfolders removed.
fn game_root(folder: &Path) -> PathBuf {
    let mut base = folder.to_path_buf();
    for _ in 0..5 {
        let Some(name) = base.file_name().map(|n| n.to_string_lossy().to_string()) else {
            break;
        };
        if is_exe_subdir(&name) {
            match base.parent() {
                Some(parent) => base = parent.to_path_buf(),
                None => break,
            }
        } else {
            break;
        }
    }
    base
}

fn is_modifier_word(token: &str) -> bool {
    matches!(
        token,
        "launcher"
            | "launch"
            | "play"
            | "start"
            | "run"
            | "game"
            | "main"
            | "client"
            | "app"
            | "edition"
            | "definitive"
            | "remastered"
            | "remaster"
            | "complete"
            | "classic"
            | "deluxe"
            | "enhanced"
            | "redux"
            | "goty"
            | "cut"
            | "gog"
            | "steam"
            | "win64"
            | "win32"
            | "x64"
            | "x86"
            | "shipping"
            | "dx11"
            | "dx12"
            | "epic"
            | "eos"
            | "hd"
    )
}

fn is_generic_suffix(rest: &str) -> bool {
    matches!(
        rest,
        "game" | "main" | "play" | "client" | "start" | "app" | "exe"
    )
}

fn roman_to_number(word: &str) -> Option<u32> {
    let value = match word {
        "ii" => 2,
        "iii" => 3,
        "iv" => 4,
        "vi" => 6,
        "vii" => 7,
        "viii" => 8,
        "ix" => 9,
        "xi" => 11,
        "xii" => 12,
        _ => return None,
    };
    Some(value)
}

fn split_roman_suffix(word: &str) -> Option<(&str, &str)> {
    const SUFFIXES: &[&str] = &["viii", "vii", "iii", "xii", "vi", "iv", "ix", "xi", "ii"];
    if word.len() < 5 || !word.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    for suffix in SUFFIXES {
        if let Some(prefix) = word.strip_suffix(suffix) {
            if prefix.len() >= 3 {
                return Some((prefix, suffix));
            }
        }
    }
    None
}

/// Split a name into lowercase words. Handles camelCase, glued digits, and
/// Roman suffixes such as GTAIV or CivilizationVI.
fn tokens(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut spaced = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            spaced.push(' ');
            continue;
        }
        if i > 0 {
            let prev = chars[i - 1];
            let next = chars.get(i + 1).copied();
            let boundary = prev.is_alphanumeric()
                && ((prev.is_lowercase() && c.is_uppercase())
                    || (prev.is_uppercase()
                        && c.is_uppercase()
                        && next.map(|n| n.is_lowercase()).unwrap_or(false))
                    || (prev.is_alphabetic() && c.is_numeric())
                    || (prev.is_numeric() && c.is_alphabetic()));
            if boundary {
                spaced.push(' ');
            }
        }
        spaced.push(c);
    }
    let mut out = Vec::new();
    for word in spaced.split_whitespace() {
        let word = word.to_ascii_lowercase();
        let pieces: Vec<String> = match split_roman_suffix(&word) {
            Some((prefix, suffix)) => vec![prefix.to_string(), suffix.to_string()],
            None => vec![word],
        };
        for piece in pieces {
            if let Some(number) = roman_to_number(&piece) {
                out.push(number.to_string());
            } else if !piece.is_empty() {
                out.push(piece);
            }
        }
    }
    out
}

fn compact(tokens: &[String]) -> String {
    tokens.concat()
}

fn remove_modifiers(tokens: &[String]) -> Vec<String> {
    tokens
        .iter()
        .filter(|t| !is_modifier_word(t))
        .cloned()
        .collect()
}

fn trim_platform_suffix(tokens: &[String]) -> Vec<String> {
    let mut out = tokens.to_vec();
    loop {
        let n = out.len();
        if n == 0 {
            break;
        }
        let last = out[n - 1].as_str();
        if matches!(
            last,
            "shipping" | "steam" | "gog" | "eos" | "x64" | "x86" | "dx11" | "dx12" | "vulkan"
        ) {
            out.pop();
            continue;
        }
        if (last == "64" || last == "32")
            && n >= 2
            && matches!(out[n - 2].as_str(), "win" | "x" | "dx")
        {
            out.pop();
            out.pop();
            continue;
        }
        if matches!(last, "11" | "12") && n >= 2 && out[n - 2] == "dx" {
            out.pop();
            out.pop();
            continue;
        }
        break;
    }
    out
}

fn strip_version(name: &str) -> String {
    let original: Vec<char> = name.chars().collect();
    for i in 1..original.len() {
        if matches!(original[i], 'v' | 'V')
            && matches!(original[i - 1], '.' | '_' | '-' | ' ')
            && original
                .get(i + 1)
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
        {
            return original[..i - 1].iter().collect();
        }
    }
    original.into_iter().collect()
}

fn abbreviation(folder_tokens: &[String]) -> String {
    let mut out = String::new();
    for token in folder_tokens {
        if token.chars().all(|c| c.is_ascii_digit()) {
            out.push_str(token);
        } else if let Some(c) = token.chars().next() {
            out.push(c);
        }
    }
    out
}

/// Abbreviation of a folder name, also ignoring a leading series number
/// ("3 Jedi Outcast" acts like "Jedi Outcast").
fn abbrev_candidates(folder_tokens: &[String]) -> Vec<String> {
    let mut out = vec![abbreviation(folder_tokens)];
    if folder_tokens.len() > 1 && folder_tokens[0].chars().all(|c| c.is_ascii_digit()) {
        out.push(abbreviation(&folder_tokens[1..]));
    }
    out
}

fn is_subsequence(short: &[String], long: &[String]) -> bool {
    let mut i = 0;
    for token in long {
        if i < short.len() && short[i] == *token {
            i += 1;
        }
    }
    i == short.len()
}

/// Exe title forms used to compare with folder names: the plain title, the
/// title without platform suffixes, and the title without generic modifiers.
fn exe_token_variants(title: &str) -> Vec<Vec<String>> {
    let raw = tokens(&strip_version(title));
    if raw.is_empty() {
        return Vec::new();
    }
    let trimmed = trim_platform_suffix(&raw);
    let mut variants = Vec::new();
    if !trimmed.is_empty() {
        variants.push(trimmed.clone());
    }
    let core = remove_modifiers(&trimmed);
    if !core.is_empty() && core != trimmed {
        variants.push(core);
    }
    if raw != trimmed && !raw.is_empty() {
        variants.push(raw);
    }
    variants
}

fn score_folder_tokens(folder_tokens: &[String], variants: &[Vec<String>]) -> i32 {
    let fcompact = compact(folder_tokens);
    if fcompact.len() < 2 {
        return 0;
    }
    let fcore = remove_modifiers(folder_tokens);
    let fcore_compact = compact(&fcore);
    let abbrevs = abbrev_candidates(folder_tokens);
    let mut best = 0;
    for ev in variants {
        let ecompact = compact(ev);
        if ecompact.is_empty() {
            continue;
        }
        if ecompact == fcompact {
            best = best.max(60);
        }
        if !fcore_compact.is_empty() && ecompact == fcore_compact {
            best = best.max(55);
        }
        for fabbrev in &abbrevs {
            if ecompact == *fabbrev {
                best = best.max(50);
            }
        }
        // Diablo II Resurrected Launcher -> D2R, Hard Reset Redux -> HR.
        for start in 0..=usize::from(folder_tokens.len() > 1 && folder_tokens[0].chars().all(|c| c.is_ascii_digit())) {
            for cut in start + 1..=folder_tokens.len() {
                let prefix_abbrev = abbreviation(&folder_tokens[start..cut]);
                if ecompact == prefix_abbrev
                    && folder_tokens[cut..].iter().all(|t| is_modifier_word(t))
                {
                    best = best.max(50);
                }
            }
        }
        // A short title that is the start of the folder name: CRUMB Circuit
        // Simulator -> CRUMB.
        if ecompact.len() >= 3 && ev.len() <= folder_tokens.len() && folder_tokens.starts_with(ev) {
            best = best.max(50);
        }
        if ecompact.len() >= 3 && ev.len() <= fcore.len() && fcore.starts_with(ev) {
            best = best.max(50);
        }
        // Exe adds a generic word to the folder name: TurokGame, STGame.
        if let Some(rest) = ecompact.strip_prefix(&fcompact) {
            if !rest.is_empty() && is_generic_suffix(rest) {
                best = best.max(45);
            }
        }
        for fabbrev in &abbrevs {
            if fabbrev.len() >= 2 {
                if let Some(rest) = ecompact.strip_prefix(fabbrev) {
                    if !rest.is_empty() && is_generic_suffix(rest) {
                        best = best.max(45);
                    } else if !rest.is_empty() && rest.chars().count() <= 2 {
                        best = best.max(40);
                    }
                }
            }
        }
        if ecompact.len() >= 4 && fcompact.contains(&ecompact) {
            best = best.max(35);
        }
        if fcompact.len() >= 4 && ecompact.contains(&fcompact) {
            best = best.max(35);
        }
        if !fcore.is_empty()
            && !ev.is_empty()
            && ev.len() < fcore.len()
            && ecompact.len() >= 4
            && is_subsequence(ev, &fcore)
        {
            best = best.max(45);
        }
        for et in ev {
            for ft in folder_tokens {
                if et == ft
                    || (et.len() >= 3 && ft.len() > et.len() && ft.starts_with(et.as_str()))
                    || (ft.len() >= 3 && et.len() > ft.len() && et.starts_with(ft.as_str()))
                {
                    best = best.max(35);
                }
            }
        }
    }
    best
}

fn is_generic_match_folder(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "games"
            | "game"
            | "projects"
            | "project"
            | "staging"
            | "steamfiles"
            | "console gaming stuff"
            | "console gaming"
            | "program files"
            | "program files (x86)"
            | "users"
            | "desktop"
            | "downloads"
            | "documents"
            | "onedrive"
            | "appdata"
            | "local"
            | "roaming"
            | "windows"
            | "system32"
            | "steamapps"
            | "common"
            | "gog games"
            | "gog"
            | "steam"
            | "epic games"
            | "epic"
            | "x86"
            | "x64"
            | "win64"
            | "win32"
            | "bin"
            | "binaries"
            | "base"
            | "public_tools"
            | "client"
            | "build"
            | "builds"
            | "windows-single"
            | "windows-debug"
            | "debug"
            | "release"
            | "export"
            | "payload"
            | "invitation"
            | "addons"
            | "addon"
    )
}

/// How well the exe name matches its game folder or a nearby parent folder.
fn name_match_score(base: &Path, exe_title: &str, exe_path: &Path) -> i32 {
    let variants = exe_token_variants(exe_title);
    if variants.is_empty() {
        return 0;
    }
    let mut best = 0;
    let mut current = Some(base);
    for _ in 0..4 {
        let Some(path) = current else { break };
        if let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) {
            if !is_generic_match_folder(&name) {
                let cleaned = strip_version(&name);
                let folder_tokens = tokens(&cleaned);
                if !folder_tokens.is_empty() {
                    // The exe's own folder matters most; a parent folder is
                    // still useful for wrapper folders and project subfolders.
                    let bonus = if path == base { 0 } else if path == base.parent().unwrap_or(base) { 0 } else { -5 };
                    best = best.max(score_folder_tokens(&folder_tokens, &variants) + bonus);
                }
            }
        }
        current = path.parent();
    }
    // Also check the actual exe folder when it is a bin-style folder below base.
    if let Some(parent) = exe_path.parent() {
        if parent != base {
            if let Some(name) = parent.file_name().map(|n| n.to_string_lossy().to_string()) {
                if !is_generic_match_folder(&name) {
                    let folder_tokens = tokens(&strip_version(&name));
                    if !folder_tokens.is_empty() {
                        best = best.max(score_folder_tokens(&folder_tokens, &variants));
                    }
                }
            }
        }
    }
    best.max(0)
}

/// Exe size score: real game exes are usually a few MB or more. Small games
/// and launchers still get credit down to 64 KB.
fn size_score(size: u64) -> i32 {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if size >= 30 * MB {
        40
    } else if size >= 8 * MB {
        30
    } else if size >= MB {
        20
    } else if size >= 200 * KB {
        15
    } else if size >= 64 * KB {
        10
    } else {
        0
    }
}

/// Words in an exe name that mark a helper program, not the game.
fn is_helper_title(title: &str) -> bool {
    const HELPERS: &[&str] = &[
        "config",
        "configuration",
        "settings",
        "setup",
        "install",
        "installer",
        "unins",
        "crash",
        "crashhandler",
        "report",
        "reporter",
        "helper",
        "updater",
        "update",
        "repair",
        "benchmark",
        "benchmarks",
        "server",
        "editor",
        "editors",
        "debug",
        "test",
        "tool",
        "tools",
        "cli",
        "console",
        "python",
        "node",
        "ffmpeg",
        "7zr",
        "7za",
        "7z",
        "proxy",
        "service",
        "daemon",
        "worker",
        "agent",
        "launcher",
        "eac",
        "easyanticheat",
        "battleye",
        "activate",
        "readme",
        "manual",
        "elementviewer",
        "studiomdl",
        "dmxedit",
        "hlfaceposer",
        "vbsp",
        "vtf2tga",
        "mksheet",
        "hlmv",
        "qc",
        "eyes",
        "chromedriver",
        "notification",
        "publish",
        "epicwebhelper",
        "unrealcefsubprocess",
        "quicksfv",
        "website",
        "sysinfo",
        "splash",
        "help",
        "prep",
        "register",
        "sbzengine",
        "cef",
        "subprocess",
    ];
    tokens(title).iter().any(|t| HELPERS.contains(&t.as_str()))
}

fn is_shipping_title(title: &str) -> bool {
    tokens(title).iter().any(|t| t == "shipping")
}

/// Signs of a game folder (Unity, Unreal, Steam DLL, game data files) in the
/// exe folder and the game's own folder.
fn marker_score(folder: &Path, base: &Path) -> i32 {
    let mut data_dir = false;
    let mut steam_dll = false;
    let mut unity_player = false;
    let mut pak = false;
    let mut engine_dir = false;
    let mut dirs: Vec<&Path> = vec![folder];
    if base != folder {
        dirs.push(base);
    }
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in read.flatten() {
            let name = entry
                .file_name()
                .to_string_lossy()
                .to_ascii_lowercase();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir {
                if name.ends_with("_data") {
                    data_dir = true;
                }
                if name == "engine" || name == "content" || name == "paks" {
                    engine_dir = true;
                }
            } else {
                if name == "steam_api.dll" || name == "steam_api64.dll" {
                    steam_dll = true;
                }
                if name == "unityplayer.dll" {
                    unity_player = true;
                }
                if name.ends_with(".pak") {
                    pak = true;
                }
            }
        }
    }
    let mut score = 0;
    if data_dir && unity_player {
        score += 30;
    } else if data_dir || unity_player {
        score += 20;
    }
    if steam_dll {
        score += 25;
    }
    if pak {
        score += 20;
    }
    if engine_dir {
        score += 10;
    }
    score.min(50)
}

/// Score one exe in a folder. Higher means "more likely the game".
pub fn score_exe(base: &Path, exe_path: &Path, markers: i32, title: &str, size: u64) -> i32 {
    let mut score =
        markers + name_match_score(base, title, exe_path) + size_score(size);
    if exe_path.parent() == Some(base) {
        score += 20;
    }
    if is_shipping_title(title) {
        score += 20;
    }
    if is_helper_title(title) {
        score -= 50;
    }
    score
}

/// Pick the best exe in one game folder, with its score. `base` is the game's
/// own folder; exes may sit in it or in a bin-style subfolder.
fn best_exe<'a>(base: &Path, exes: &'a [ExeFile]) -> Option<(&'a ExeFile, i32)> {
    exes.iter()
        .map(|exe| {
            let exe_path = exe.actual_path.as_path();
            let folder = exe_path.parent().unwrap_or(base);
            let markers = marker_score(folder, base);
            (exe, score_exe(base, exe_path, markers, &exe.title, exe.size))
        })
        .max_by(|(a, sa), (b, sb)| {
            sa.cmp(sb)
                .then_with(|| a.size.cmp(&b.size))
                // Lower path wins a full tie, so the pick is stable.
                .then_with(|| b.path.cmp(&a.path))
        })
}

// ---------------------------------------------------------------------------
// Scan
// ---------------------------------------------------------------------------

/// Walk the roots, group exes by folder, auto-accept clear games, and add
/// the unclear folder bests to the review list.
pub fn scan(
    conn: &Connection,
    roots: &[PathBuf],
    progress: &mut dyn FnMut(Progress),
) -> Result<LooseScanResult> {
    let known_dirs = known_game_dirs(conn)?;
    let confirmed_exes = confirmed_exes(conn)?;
    let dismissed: HashSet<String> = repo::list_dismissed(conn)?
        .into_iter()
        .map(|d| d.path)
        .collect();

    // 1. Walk the roots and group usable exes by folder. The key is the
    //    normalized lowercase folder; the value keeps the real-case folder
    //    path so camelCase names like MechWarrior still split into words.
    let mut folders: BTreeMap<String, (PathBuf, Vec<ExeFile>)> = BTreeMap::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let walker = WalkDir::new(root)
            .max_depth(MAX_DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 || !e.file_type().is_dir() {
                    return true;
                }
                let name = e.file_name().to_string_lossy().to_string();
                // GOG game folders are handled by the GOG scanner.
                !is_ignored_dir_name(&name)
                    && !is_tool_dir_name(&name)
                    && !name.eq_ignore_ascii_case("gog games")
            });
        for entry in walker.flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let exe_name = entry.file_name().to_string_lossy().to_string();
            if !exe_name.to_ascii_lowercase().ends_with(".exe") {
                continue;
            }
            if is_ignored_exe_name(&exe_name) {
                continue;
            }
            let path = repo::normalize_path(&entry.path().to_string_lossy());
            if confirmed_exes.contains(&path) || dismissed.contains(&path) {
                continue;
            }
            if known_dirs.iter().any(|dir| is_under(&path, dir)) {
                continue;
            }
            let actual_path = entry.path().to_path_buf();
            let actual_folder = actual_path.parent().unwrap_or(Path::new(""));
            let folder = repo::normalize_path(&actual_folder.to_string_lossy());
            if is_tool_folder(&folder) {
                continue;
            }
            // Group by the game's own folder, so bin-style subfolders
            // (Binaries\Win64, bin, ...) count as the same game.
            let actual_base = game_root(actual_folder);
            let group = repo::normalize_path(&actual_base.to_string_lossy());
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let title = title_from_exe(&exe_name);
            folders.entry(group).or_insert_with(|| (actual_base, Vec::new())).1.push(ExeFile {
                path,
                actual_path,
                exe_name,
                title,
                size,
            });
        }
    }

    // 2. One exe per game folder: accept clear games, keep unclear ones for
    //    review. The candidate keeps the folder that holds its exe.
    let now = now_unix();
    let mut proposed: HashSet<String> = HashSet::new();
    let mut added = 0usize;
    let mut auto_accepted = 0usize;
    for (base, (base_actual, exes)) in &folders {
        let root_size = exes
            .iter()
            .filter(|e| e.actual_path.parent() == Some(base_actual.as_path()))
            .map(|e| e.size)
            .max()
            .unwrap_or(0);
        if root_size > 0 {
            // A wrapper folder holds a small launcher/stub exe and one child
            // game folder. Use the real game exe in the child folder.
            let child_groups: Vec<&String> = folders
                .keys()
                .filter(|other| other.as_str() != base.as_str() && is_under(other, base))
                .collect();
            let known_child = known_dirs.iter().any(|dir| dir != base && is_under(dir, base));
            if child_groups.len() == 1 && !known_child {
                let child_max = folders[child_groups[0]]
                    .1
                    .iter()
                    .map(|e| e.size)
                    .max()
                    .unwrap_or(0);
                if child_max >= 8 * 1024 * 1024 && child_max >= root_size.saturating_mul(4) {
                    continue;
                }
            } else if child_groups.is_empty() && known_child && root_size <= 5 * 1024 * 1024 {
                continue;
            }
        }
        let Some((best, score)) = best_exe(base_actual, exes) else {
            continue;
        };
        let folder = Path::new(&best.path)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        if score >= AUTO_ACCEPT_SCORE && best.size >= MIN_AUTO_ACCEPT_SIZE {
            let key = path_id(&best.path);
            let known = repo::find_game(conn, Source::Loose, &key)?;
            if known.is_none() {
                add_loose_game(conn, &best.path, &best.title)?;
                auto_accepted += 1;
                progress(Progress {
                    store: "Loose".into(),
                    found: auto_accepted,
                    current: best.title.clone(),
                });
            }
        } else {
            proposed.insert(best.path.clone());
            let changed = conn.execute(
                "INSERT OR IGNORE INTO loose_candidates (path, exe_name, folder, title, first_seen_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![best.path, best.exe_name, &folder, best.title, now],
            )?;
            if changed > 0 {
                added += 1;
                progress(Progress {
                    store: "Loose".into(),
                    found: added,
                    current: best.title.clone(),
                });
            }
        }
    }

    // 3. Drop candidates that are no longer offered (exe gone, auto-accepted,
    //    or replaced by the folder's best exe).
    let mut removed = 0usize;
    for candidate in list_candidates(conn)? {
        if !proposed.contains(&candidate.path) {
            conn.execute(
                "DELETE FROM loose_candidates WHERE path = ?1",
                params![candidate.path],
            )?;
            removed += 1;
        }
    }

    Ok(LooseScanResult {
        added,
        removed,
        auto_accepted,
    })
}

/// Candidates waiting for review, sorted by title.
pub fn list_candidates(conn: &Connection) -> Result<Vec<LooseCandidate>> {
    let mut stmt = conn.prepare(
        "SELECT path, exe_name, folder, title, first_seen_at FROM loose_candidates
         ORDER BY title COLLATE NOCASE, path",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(LooseCandidate {
            path: row.get(0)?,
            exe_name: row.get(1)?,
            folder: row.get(2)?,
            title: row.get(3)?,
            first_seen_at: row.get(4)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Confirm a candidate as a Loose game. `title` replaces the guessed title
/// when given. The candidate row is removed. Returns the new game id.
pub fn confirm_candidate(conn: &Connection, path: &str, title: Option<&str>) -> Result<i64> {
    let key = repo::normalize_path(path);
    if !Path::new(&key).is_file() {
        return Err(Error::Invalid(format!("file not found: {key}")));
    }
    let candidate = list_candidates(conn)?.into_iter().find(|c| c.path == key);
    let fallback_title = Path::new(&key)
        .file_name()
        .map(|n| title_from_exe(&n.to_string_lossy()))
        .unwrap_or_else(|| "Game".into());
    let title = title
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(String::from)
        .or_else(|| candidate.as_ref().map(|c| c.title.clone()))
        .unwrap_or(fallback_title);

    let id = add_loose_game(conn, &key, &title)?;
    conn.execute("DELETE FROM loose_candidates WHERE path = ?1", params![key])?;
    Ok(id)
}

/// Confirm a candidate but use a different exe in its folder as the start
/// target. The chosen exe becomes a Loose game and the candidate row is
/// removed.
pub fn confirm_candidate_with(
    conn: &Connection,
    candidate_path: &str,
    exe_path: &str,
    title: Option<&str>,
) -> Result<i64> {
    let candidate_key = repo::normalize_path(candidate_path);
    let exe_key = repo::normalize_path(exe_path);
    if !Path::new(&exe_key).is_file() {
        return Err(Error::Invalid(format!("file not found: {exe_key}")));
    }
    let candidate = list_candidates(conn)?
        .into_iter()
        .find(|c| c.path == candidate_key);
    let title = title
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(String::from)
        .or_else(|| candidate.as_ref().map(|c| c.title.clone()))
        .unwrap_or_else(|| {
            Path::new(&exe_key)
                .file_name()
                .map(|n| title_from_exe(&n.to_string_lossy()))
                .unwrap_or_else(|| "Game".into())
        });
    let id = add_loose_game(conn, &exe_key, &title)?;
    conn.execute(
        "DELETE FROM loose_candidates WHERE path = ?1",
        params![candidate_key],
    )?;
    Ok(id)
}

/// Exe files in a game folder, sorted by path. Used by the review screen to
/// pick a different exe than the guessed one. Includes exes in the folder and
/// in its bin-style subfolders (`bin`, `binaries`, `win64`, ...), because the
/// scan groups those folders as one game. Other subfolders are not included.
pub fn folder_exes(folder: &str) -> Result<Vec<String>> {
    let dir = Path::new(folder);
    if !dir.is_dir() {
        return Err(Error::Invalid(format!("folder not found: {folder}")));
    }
    let base = game_root(dir);
    let mut out = Vec::new();
    for entry in WalkDir::new(&base)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.to_ascii_lowercase().ends_with(".exe") || is_ignored_exe_name(&name) {
            continue;
        }
        let parent = entry.path().parent().unwrap_or(&base);
        if game_root(parent) != base {
            continue;
        }
        out.push(repo::normalize_path(&entry.path().to_string_lossy()));
    }
    out.sort_by_key(|p| p.to_lowercase());
    out.dedup();
    Ok(out)
}

/// Dismiss a candidate: remember the path and remove the candidate row.
pub fn dismiss_candidate(conn: &Connection, path: &str, at: i64) -> Result<()> {
    let key = repo::normalize_path(path);
    repo::dismiss_path(conn, &key, at)?;
    conn.execute("DELETE FROM loose_candidates WHERE path = ?1", params![key])?;
    Ok(())
}

/// Add a Loose game for an exe path (used by confirm and manual add).
/// Returns the game id.
pub fn add_loose_game(conn: &Connection, exe_path: &str, title: &str) -> Result<i64> {
    let key = repo::normalize_path(exe_path);
    let mut game = Game::new(Source::Loose, path_id(&key), title);
    let folder = Path::new(&key).parent().map(|p| p.to_string_lossy().to_string());
    game.drive = folder.as_deref().and_then(drive_of);
    game.install_dir = folder;
    game.exe_path = Some(key.clone());
    game.launch_target = Some(key);
    repo::upsert_game(conn, &game)
}

/// Stable 64-bit FNV-1a hash of a normalized path, as hex.
pub fn manual_path_hash(normalized_path: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in normalized_path.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Stable identity for a manually added game: `manual:<path hash>`.
pub fn manual_source_id(exe_path: &str) -> String {
    let key = repo::normalize_path(exe_path);
    format!("manual:{}", manual_path_hash(&key))
}

/// Add a game by hand as `Source::Manual`. The same exe path gives the same
/// identity, so a repeat add or rescan keeps the row and its prefs.
/// Returns the game id.
pub fn add_manual_game(conn: &Connection, exe_path: &str, title: &str) -> Result<i64> {
    let key = repo::normalize_path(exe_path);
    if key.is_empty() {
        return Err(Error::Invalid("choose an exe file first".into()));
    }
    if !Path::new(&key).is_file() {
        return Err(Error::Invalid(format!("file not found: {key}")));
    }
    let title = title.trim();
    if title.is_empty() {
        return Err(Error::Invalid("a manual game needs a title".into()));
    }
    let folder = Path::new(&key).parent().map(|p| p.to_string_lossy().to_string());
    let mut game = Game::new(Source::Manual, manual_source_id(&key), title);
    game.drive = folder.as_deref().and_then(drive_of);
    game.install_dir = folder;
    game.exe_path = Some(key.clone());
    game.launch_target = Some(key);
    repo::upsert_game(conn, &game)
}

fn title_from_exe(exe_name: &str) -> String {
    let stem = if exe_name.to_ascii_lowercase().ends_with(".exe") {
        &exe_name[..exe_name.len() - 4]
    } else {
        exe_name
    };
    let cleaned = stem.replace('_', " ");
    let mut title = cleaned.trim().to_string();
    for suffix in [
        "-win64-shipping",
        "-win32-shipping",
        "-shipping",
        "-win64",
        "-win32",
        ".x64",
        "-x64",
    ] {
        if title.to_ascii_lowercase().ends_with(suffix) {
            let new_len = title.len() - suffix.len();
            title.truncate(new_len);
            title = title.trim_end_matches(['-', ' ', '_']).to_string();
            break;
        }
    }
    if title.is_empty() {
        "Game".into()
    } else {
        title
    }
}

/// True when `path` is `dir` or inside `dir`. Both must be normalized.
fn is_under(path: &str, dir: &str) -> bool {
    if dir.is_empty() {
        return false;
    }
    if path == dir {
        return true;
    }
    let prefix = if dir.ends_with('\\') {
        dir.to_string()
    } else {
        format!("{dir}\\")
    };
    path.starts_with(&prefix)
}

fn normalize_dir(dir: &str) -> String {
    let mut key = repo::normalize_path(dir);
    while key.len() > 3 && key.ends_with('\\') {
        key.pop();
    }
    key
}

/// Install folders of known games (stores, plus confirmed Loose / Manual
/// games). Exes below them are never candidates.
fn known_game_dirs(conn: &Connection) -> Result<Vec<String>> {
    let mut dirs = Vec::new();
    for entry in repo::list_games(conn)? {
        let game = &entry.game;
        if let Some(dir) = &game.install_dir {
            let key = normalize_dir(dir);
            if !key.is_empty() {
                // Cover the game root, not only the exe's bin subfolder.
                let root = normalize_dir(&game_root(Path::new(&key)).to_string_lossy());
                if !root.is_empty() && !dirs.contains(&root) {
                    dirs.push(root);
                }
            }
        }
        if let Some(exe) = &game.exe_path {
            if let Some(parent) = Path::new(exe).parent() {
                let key = normalize_dir(&parent.to_string_lossy());
                let root = normalize_dir(&game_root(Path::new(&key)).to_string_lossy());
                if !root.is_empty() && !dirs.contains(&root) {
                    dirs.push(root);
                }
            }
        }
    }
    Ok(dirs)
}

/// Exe paths of confirmed Loose and Manual games.
fn confirmed_exes(conn: &Connection) -> Result<HashSet<String>> {
    let mut out = HashSet::new();
    for entry in repo::list_games(conn)? {
        let game = &entry.game;
        if matches!(game.source, Source::Loose | Source::Manual) {
            if let Some(exe) = &game.exe_path {
                out.insert(repo::normalize_path(exe));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_folders_are_recognized() {
        for bad in [
            "python",
            "python_embeded",
            "jdk17",
            "node_modules",
            "comfy",
            "comfy-env",
            "tools",
            "Program Files",
            "Program Files (x86)",
            ".git",
            "scripts",
            ".pixi",
        ] {
            assert!(is_tool_dir_name(bad), "{bad} must be a tool folder");
        }
        for good in ["Games", "GOG Games", "60 parsecs!", "MyGame", "bin", "Win64"] {
            assert!(!is_tool_dir_name(good), "{good} must be kept");
        }
        assert!(is_tool_folder("d:\\moved\\comfy-env\\.pixi\\envs\\x\\bin"));
        assert!(!is_tool_folder("d:\\games\\mygame\\binaries\\win64"));
    }

    #[test]
    fn scores_clear_game_high_and_helper_low() {
        let base = Path::new("d:\\games\\My Game");
        let exe = base.join("MyGame.exe");
        // Exact name match (60) + 10 MB exe (30) + Steam DLL (25) + root exe (20).
        let score = score_exe(base, &exe, 25, "MyGame", 10 * 1024 * 1024);
        assert_eq!(score, 135);
        assert!(score >= AUTO_ACCEPT_SCORE, "clear game score: {score}");
        // Helper name gets a penalty even with the same size.
        let helper = score_exe(base, &exe, 0, "MyGame Config", 10 * 1024 * 1024);
        let plain = score_exe(base, &exe, 0, "MyGame", 10 * 1024 * 1024);
        assert!(helper < plain, "helper {helper} must score below plain {plain}");
        // Small unknown exe stays under the threshold.
        let unclear = Path::new("d:\\games\\stuff\\random.exe");
        let unclear = score_exe(Path::new("d:\\games\\stuff"), unclear, 0, "random", 1000);
        assert!(unclear < AUTO_ACCEPT_SCORE);
    }

    #[test]
    fn obvious_short_exe_names_match_their_folders() {
        let score = |folder: &str, exe: &str, size: u64| {
            let base = Path::new(folder);
            let path = base.join(exe);
            score_exe(base, &path, 0, exe.trim_end_matches(".exe"), size)
        };
        let mb = 1024 * 1024;
        for (folder, exe, size) in [
            ("d:\\games\\half-life 2", "hl2.exe", 300 * 1024),
            ("d:\\games\\black mesa", "bms.exe", 300 * 1024),
            ("d:\\games\\star wars galactic racer", "swgr.exe", 2 * mb),
            ("d:\\games\\hunting unlimited 2011", "hu2011.exe", 2 * mb),
            ("d:\\games\\diablo ii resurrected launcher", "d2r.exe", 20 * mb),
            ("d:\\games\\starship troopers", "stgame.exe", 300 * 1024),
            ("d:\\games\\hard reset redux", "hr.x64.exe", 10 * mb),
            ("d:\\games\\grand theft auto iv", "gtaiv.exe", 10 * mb),
            ("d:\\games\\the chronicles of riddick - escape from butcher bay", "riddick.exe", 2 * mb),
            ("d:\\games\\turok 2008\\turok", "TurokGame.exe", 8 * mb),
            ("d:\\games\\crumb.circuit.simulator.v1.3.5\\crumb circuit simulator", "crumb.exe", 300 * 1024),
            ("d:\\games\\gta.vice.city.definitive.v1.0\\gta.vice.city.definitive.v1.0\\gameface", "ViceCity.exe", 20 * mb),
        ] {
            let s = score(folder, exe, size);
            assert!(s >= AUTO_ACCEPT_SCORE, "{exe} in {folder}: score {s}");
        }
        // A helper tool in a bin folder must stay below the real game exe.
        let base = Path::new("d:\\games\\half-life 2");
        let hl2 = base.join("hl2.exe");
        let tool = base.join("bin").join("elementviewer.exe");
        let game_score = score_exe(base, &hl2, 0, "hl2", 300 * 1024);
        let tool_score = score_exe(base, &tool, 0, "elementviewer", 3 * mb);
        assert!(game_score >= AUTO_ACCEPT_SCORE);
        assert!(tool_score < AUTO_ACCEPT_SCORE);
    }

    #[test]
    fn bin_subfolders_map_to_the_game_folder() {
        assert_eq!(
            game_root(Path::new("d:\\games\\My Game\\Binaries\\Win64")),
            PathBuf::from("d:\\games\\My Game")
        );
        assert_eq!(
            game_root(Path::new("d:\\games\\My Game")),
            PathBuf::from("d:\\games\\My Game")
        );
    }
}
