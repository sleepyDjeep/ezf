//! Epic scanner: reads the Epic launcher's `*.item` manifest files (JSON)
//! and `LauncherInstalled.dat` files. Read-only. Launch goes through the
//! Epic launcher URI.
//!
//! Epic games can be installed in several folders on several drives. The
//! manifests live in more than one place (ProgramData and the Epic Games
//! Launcher folder under LocalAppData), and `LauncherInstalled.dat` lists
//! install folders even when a manifest is gone. All places are read.

use super::{drive_of, Progress};
use crate::model::{Game, Source};
use crate::{Error, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Usual Epic manifest folder: `<ProgramData>/Epic/EpicGamesLauncher/Data/Manifests`.
pub fn default_manifests_dir() -> Option<PathBuf> {
    let program_data = std::env::var_os("ProgramData")?;
    Some(
        PathBuf::from(program_data)
            .join("Epic")
            .join("EpicGamesLauncher")
            .join("Data")
            .join("Manifests"),
    )
}

/// Every folder that can hold Epic `*.item` manifests on this PC.
pub fn detect_manifest_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = default_manifests_dir() {
        dirs.push(dir);
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        // Epic Games Launcher import manifests (Epic Games folder on any
        // drive that was added to the launcher).
        dirs.push(
            local
                .join("com.epicgames.eglv2")
                .join("import-scan")
                .join("v1-items"),
        );
        dirs.push(
            local
                .join("EpicGamesLauncher")
                .join("Data")
                .join("Manifests"),
        );
    }
    dirs
}

/// Files that list Epic install folders (`LauncherInstalled.dat`).
pub fn detect_installed_lists() -> Vec<PathBuf> {
    let Some(program_data) = std::env::var_os("ProgramData") else {
        return Vec::new();
    };
    let program_data = PathBuf::from(program_data);
    vec![
        program_data
            .join("Epic")
            .join("EpicGamesLauncher")
            .join("LauncherInstalled.dat"),
        program_data
            .join("Epic")
            .join("UnrealEngineLauncher")
            .join("LauncherInstalled.dat"),
    ]
}

/// Scan every `*.item` file in one manifest folder.
pub fn scan(manifests_dir: &Path, progress: &mut dyn FnMut(Progress)) -> Result<Vec<Game>> {
    scan_sources(&[manifests_dir.to_path_buf()], &[], progress)
}

/// Scan all manifest folders and installed-game lists. Bad files are skipped;
/// missing folders are skipped. One unreadable folder does not stop the
/// others.
pub fn scan_sources(
    manifest_dirs: &[PathBuf],
    installed_lists: &[PathBuf],
    progress: &mut dyn FnMut(Progress),
) -> Result<Vec<Game>> {
    let mut games: Vec<Game> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut first_error: Option<Error> = None;

    let mut push_game = |game: Game, progress: &mut dyn FnMut(Progress)| {
        if !seen.insert(game.source_id.clone()) {
            return;
        }
        progress(Progress {
            store: "Epic".into(),
            found: games.len() + 1,
            current: game.title.clone(),
        });
        games.push(game);
    };

    for dir in manifest_dirs {
        if !dir.exists() {
            continue;
        }
        let read_dir = match std::fs::read_dir(dir) {
            Ok(read_dir) => read_dir,
            Err(e) => {
                if first_error.is_none() {
                    first_error = Some(Error::Io(e));
                }
                continue;
            }
        };
        let mut paths: Vec<PathBuf> = read_dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .map(|e| e.eq_ignore_ascii_case("item"))
                    .unwrap_or(false)
            })
            .collect();
        paths.sort();
        for path in paths {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            if let Some(game) = parse_manifest(&value) {
                push_game(game, progress);
            }
        }
    }

    for list_path in installed_lists {
        let Ok(text) = std::fs::read_to_string(list_path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let Some(entries) = value.get("InstallationList").and_then(|v| v.as_array()) else {
            continue;
        };
        for entry in entries {
            if let Some(game) = parse_installed_entry(entry) {
                push_game(game, progress);
            }
        }
    }

    if games.is_empty() {
        if let Some(error) = first_error {
            return Err(error);
        }
    }
    Ok(games)
}

/// Parse one entry of `LauncherInstalled.dat`.
pub fn parse_installed_entry(value: &serde_json::Value) -> Option<Game> {
    let app_name = value
        .get("AppName")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let install_location = value
        .get("InstallLocation")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let title = value
        .get("DisplayName")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            let trimmed = install_location.trim_end_matches(['\\', '/']);
            trimmed
                .rsplit(['\\', '/'])
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or(&app_name)
                .to_string()
        });
    let launch_executable = value
        .get("LaunchExecutable")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|exe| {
            Path::new(&install_location)
                .join(exe)
                .to_string_lossy()
                .to_string()
        });

    let mut game = Game::new(Source::Epic, app_name.clone(), title);
    game.drive = drive_of(&install_location);
    game.exe_path = launch_executable;
    game.install_dir = Some(install_location);
    game.launch_target = Some(format!(
        "com.epicgames.launcher://apps/{app_name}?action=launch&silent=true"
    ));
    Some(game)
}

/// Parse one Epic manifest value. Returns None when required fields are missing.
pub fn parse_manifest(value: &serde_json::Value) -> Option<Game> {
    let app_name = value
        .get("AppName")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let install_location = value
        .get("InstallLocation")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let title = value
        .get("DisplayName")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&app_name)
        .to_string();
    let size_bytes = match value.get("InstallSize") {
        Some(serde_json::Value::Number(n)) => n.as_i64(),
        Some(serde_json::Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    };
    let exe = value
        .get("LaunchExecutable")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|exe| {
            Path::new(&install_location)
                .join(exe)
                .to_string_lossy()
                .to_string()
        });

    let mut game = Game::new(Source::Epic, app_name.clone(), title);
    game.drive = drive_of(&install_location);
    game.exe_path = exe;
    game.install_dir = Some(install_location);
    game.size_bytes = size_bytes;
    game.launch_target = Some(format!(
        "com.epicgames.launcher://apps/{app_name}?action=launch&silent=true"
    ));
    Some(game)
}
