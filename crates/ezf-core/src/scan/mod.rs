//! Library scanner: finds games from Steam, Epic, GOG, and loose installs,
//! and writes them to the database.
//!
//! Store reads are read-only. Nothing here writes to a store folder.

pub mod epic;
pub mod gog;
pub mod loose;
pub mod steam;
pub mod vdf;

use crate::model::Source;
use crate::{repo, Result};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

/// Progress message sent while a scan runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// Store or scanner name: "Steam", "Epic", "GOG", "Loose".
    pub store: String,
    /// Number of items found so far for this scanner.
    pub found: usize,
    /// Title or name of the item just found.
    pub current: String,
}

/// An error from one store scanner. The scan keeps going for other stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError {
    /// Store or scanner name: "Steam", "Epic", "GOG", "Loose".
    pub store: String,
    pub message: String,
}

impl StoreError {
    pub fn new(store: &str, message: impl Into<String>) -> Self {
        Self {
            store: store.to_string(),
            message: message.into(),
        }
    }
}

/// What one full scan did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanSummary {
    pub steam: usize,
    pub epic: usize,
    pub gog: usize,
    pub loose_candidates_added: usize,
    pub loose_candidates_removed: usize,
    /// Clear loose games accepted automatically by the scoring rules.
    pub loose_auto_accepted: usize,
    pub marked_missing: usize,
    /// Errors from scanners that failed. Other stores still ran.
    pub errors: Vec<StoreError>,
}

/// Folders and switches for a scan.
#[derive(Debug, Clone)]
pub struct ScanConfig {
    /// Every Steam root found on this PC. Each root's libraries are followed.
    pub steam_roots: Vec<PathBuf>,
    /// Folders that can hold Epic `*.item` manifests.
    pub epic_manifest_dirs: Vec<PathBuf>,
    /// Files that list Epic install folders (`LauncherInstalled.dat`).
    pub epic_installed_lists: Vec<PathBuf>,
    /// Roots for the GOG and loose scans: the saved settings list, or all
    /// fixed drives when none is saved.
    pub scan_roots: Vec<PathBuf>,
    pub run_steam: bool,
    pub run_epic: bool,
    pub run_gog: bool,
    pub run_loose: bool,
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            steam_roots: steam::detect_roots(),
            epic_manifest_dirs: epic::detect_manifest_dirs(),
            epic_installed_lists: epic::detect_installed_lists(),
            scan_roots: loose::fixed_drives().into_iter().map(PathBuf::from).collect(),
            run_steam: true,
            run_epic: true,
            run_gog: true,
            run_loose: true,
        }
    }
}

/// Add a folder when it is not in the list yet (case-insensitive on Windows).
fn push_unique_path(list: &mut Vec<PathBuf>, seen: &mut std::collections::HashSet<String>, path: PathBuf) {
    let key = path
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    if seen.insert(key) {
        list.push(path);
    }
}

impl ScanConfig {
    /// Default store folders on this PC plus the scan roots. With no saved
    /// roots, every fixed drive is scanned for GOG and loose games. With a
    /// saved list, only the saved roots are scanned, so the user can drop a
    /// drive or add a folder in Settings.
    pub fn detect(conn: &Connection) -> Result<Self> {
        let saved = crate::settings::scan_roots(conn)?;
        let mut config = Self::default();
        let mut roots = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for path in saved {
            push_unique_path(&mut roots, &mut seen, PathBuf::from(path));
        }
        config.scan_roots = roots;
        Ok(config)
    }
}

/// Run every enabled scanner and write the results to the database.
///
/// A failing store does not stop the other stores. Each failure is recorded
/// in `summary.errors` under its store name. A store that did not run or
/// failed does not mark its games missing.
///
/// Steam and Epic games that were not found this time are marked missing.
/// GOG, loose, and manual games are marked missing when their exe is gone.
/// No game is ever deleted, and user prefs are kept.
pub fn scan_all(
    conn: &Connection,
    config: &ScanConfig,
    progress: &mut dyn FnMut(Progress),
) -> Result<ScanSummary> {
    let mut summary = ScanSummary::default();

    if config.run_steam && !config.steam_roots.is_empty() {
        let result: Result<(usize, usize)> = (|| {
            let games = steam::scan_roots(&config.steam_roots, progress)?;
            let mut seen = Vec::with_capacity(games.len());
            for game in &games {
                seen.push(repo::upsert_game(conn, game)?);
            }
            let missing = repo::mark_source_missing_except(conn, Source::Steam, &seen)?;
            Ok((games.len(), missing))
        })();
        match result {
            Ok((count, missing)) => {
                summary.steam = count;
                summary.marked_missing += missing;
                // Steam tools and redistributables saved by an older scan are
                // hidden, not shown as missing games.
                for entry in repo::list_games(conn)? {
                    if entry.game.source == Source::Steam
                        && entry.game.missing
                        && !entry.game.hidden
                        && steam::is_tool_title(&entry.game.title)
                    {
                        repo::set_hidden(conn, entry.game.id, true)?;
                    }
                }
            }
            Err(e) => summary.errors.push(StoreError::new("Steam", e.to_string())),
        }
    }

    if config.run_epic
        && (!config.epic_manifest_dirs.is_empty() || !config.epic_installed_lists.is_empty())
    {
        let result: Result<(usize, usize)> = (|| {
            let games = epic::scan_sources(
                &config.epic_manifest_dirs,
                &config.epic_installed_lists,
                progress,
            )?;
            let mut seen = Vec::with_capacity(games.len());
            for game in &games {
                seen.push(repo::upsert_game(conn, game)?);
            }
            let missing = repo::mark_source_missing_except(conn, Source::Epic, &seen)?;
            Ok((games.len(), missing))
        })();
        match result {
            Ok((count, missing)) => {
                summary.epic = count;
                summary.marked_missing += missing;
            }
            Err(e) => summary.errors.push(StoreError::new("Epic", e.to_string())),
        }
    }

    if config.run_gog {
        let result: Result<usize> = (|| {
            let games = gog::scan_roots(&config.scan_roots, progress)?;
            for game in &games {
                repo::upsert_game(conn, game)?;
            }
            Ok(games.len())
        })();
        match result {
            Ok(count) => summary.gog = count,
            Err(e) => summary.errors.push(StoreError::new("GOG", e.to_string())),
        }
    }

    if config.run_loose {
        match loose::scan(conn, &config.scan_roots, progress) {
            Ok(result) => {
                summary.loose_candidates_added = result.added;
                summary.loose_candidates_removed = result.removed;
                summary.loose_auto_accepted = result.auto_accepted;
            }
            Err(e) => summary.errors.push(StoreError::new("Loose", e.to_string())),
        }
    }

    // Direct-exe games: missing when the exe is gone, back when it returns.
    for entry in repo::list_games(conn)? {
        let game = &entry.game;
        if !matches!(game.source, Source::Gog | Source::Loose | Source::Manual) {
            continue;
        }
        if let Some(exe) = &game.exe_path {
            let exists = Path::new(exe).is_file();
            if !exists && !game.missing {
                repo::set_missing(conn, game.id, true)?;
                summary.marked_missing += 1;
            } else if exists && game.missing {
                repo::set_missing(conn, game.id, false)?;
            }
        }
    }

    Ok(summary)
}

/// Drive letter of a path, as "C:" or "D:". None when there is no drive.
pub(crate) fn drive_of(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some(format!("{}:", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

/// Folder names the loose and GOG scans never look inside.
pub(crate) fn is_ignored_dir_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    matches!(
        n.as_str(),
        "windows"
            | "windows.old"
            | "windowsapps"
            | "$recycle.bin"
            | "$windows.~bt"
            | "$windows.~ws"
            | "system volume information"
            | "programdata"
            | "appdata"
            | "recovery"
            | "perflogs"
            | "msocache"
            | "boot"
            | "config.msi"
            | "documents and settings"
            | "node_modules"
            | ".git"
            | "steamapps"
            | "program files"
            | "program files (x86)"
            | "steam"
            | "epic games"
            | "gog galaxy"
            | "intel"
            | "amd"
            | "nvidia"
    )
}

/// Exe names that are never a game (installers, uninstallers, redists,
/// crash handlers, store clients).
pub(crate) fn is_ignored_exe_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if matches!(
        n.as_str(),
        "steam.exe"
            | "steamwebhelper.exe"
            | "epicgameslauncher.exe"
            | "galaxyclient.exe"
            | "goggalaxy.exe"
            | "gameoverlayui.exe"
            | "launcher.exe"
            | "dxdiag.exe"
            | "help.exe"
            | "splash.exe"
            | "website.exe"
            | "sysinfo.exe"
            | "xcopy.exe"
            | "elementviewer.exe"
            | "studiomdl.exe"
            | "dmxedit.exe"
            | "hlfaceposer.exe"
            | "vbsp.exe"
            | "vtf2tga.exe"
            | "mksheet.exe"
            | "hlmv.exe"
            | "qc_eyes.exe"
            | "epicwebhelper.exe"
            | "unrealcefsubprocess.exe"
            | "chromedriver.exe"
            | "notification_helper.exe"
            | "quicksfv.exe"
            | "dosbox.exe"
            | "dos4gw.exe"
            | "dos4g.exe"
            | "sbzengine.exe"
    ) {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "unins",
        "vcredist",
        "vc_redist",
        "dxsetup",
        "dxwebsetup",
        "directx",
        "dotnet",
        "ndp",
        "oalinst",
        "openal",
        "physx",
        "xnafx",
        "ue4prereq",
        "ueprereq",
        "easyanticheat",
        "eac_",
        "beservice",
        "battleye",
        "crashreport",
        "crashpad",
        "crashreporter",
        "bugsplat",
        "errorreport",
        "reportcrash",
        "unitycrashhandler",
        "setup",
        "install",
        "uninstall",
        "activate",
        "elementviewer",
        "studiomdl",
        "dmxedit",
        "hlfaceposer",
        "vbsp",
        "vtf2tga",
        "mksheet",
        "hlmv",
        "qc_eyes",
        "epicwebhelper",
        "unrealcefsubprocess",
        "chromedriver",
        "notification_helper",
        "quicksfv",
        "dos4gw",
        "dos4g",
        "sbzengine",
    ];
    const CONTAINS: &[&str] = &[
        "unins",
        "setup",
        "installer",
        "redist",
        "prereq",
        "crashhandler",
        "crashreporter",
        "easyanticheat",
        "elementviewer",
        "studiomdl",
        "quicksfv",
        "epicwebhelper",
        "unrealcefsubprocess",
    ];
    PREFIXES.iter().any(|p| n.starts_with(p)) || CONTAINS.iter().any(|c| n.contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_is_read_from_path() {
        assert_eq!(drive_of("D:\\Games\\x.exe").as_deref(), Some("D:"));
        assert_eq!(drive_of("c:/games/x.exe").as_deref(), Some("C:"));
        assert_eq!(drive_of("/home/user/x.exe"), None);
        assert_eq!(drive_of("relative.exe"), None);
    }

    #[test]
    fn ignore_rules_pick_out_non_game_exes() {
        for bad in [
            "unins000.exe",
            "setup.exe",
            "vcredist_x64.exe",
            "vc_redist.x64.exe",
            "dxsetup.exe",
            "UnityCrashHandler64.exe",
            "CrashReportClient.exe",
            "steam.exe",
            "EpicGamesLauncher.exe",
            "EasyAntiCheat_Setup.exe",
            "GameInstaller.exe",
        ] {
            assert!(is_ignored_exe_name(bad), "{bad} must be ignored");
        }
        for good in ["MyGame.exe", "witcher3.exe", "Portal 2.exe", "Game.exe"] {
            assert!(!is_ignored_exe_name(good), "{good} must be kept");
        }
    }

    #[test]
    fn ignore_rules_pick_out_system_folders() {
        for bad in ["Windows", "$RECYCLE.BIN", "ProgramData", "steamapps", "node_modules"] {
            assert!(is_ignored_dir_name(bad), "{bad} must be skipped");
        }
        assert!(!is_ignored_dir_name("Games"));
        assert!(!is_ignored_dir_name("SteamLibrary"));
    }
}
