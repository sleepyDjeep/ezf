//! GOG scanner: finds `goggame-*.info` JSON files in the scan roots.
//! Read-only. Launch goes directly to the exe and arguments in the info file.

use super::{drive_of, is_ignored_dir_name, Progress};
use crate::model::{Game, Source};
use crate::Result;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// How deep below a scan root the GOG scan looks. GOG games sit at
/// `<root>\<Game Title>\goggame-<id>.info` in the usual layouts, sometimes
/// inside extra folders such as a repack folder.
pub const MAX_DEPTH: usize = 8;

/// Folders the GOG walk does not go into. Unlike the loose scan, GOG games
/// installed under `Program Files` or `Program Files (x86)` are still found.
fn is_ignored_gog_dir(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if matches!(n.as_str(), "program files" | "program files (x86)") {
        return false;
    }
    is_ignored_dir_name(name)
}

/// Scan the given roots for `goggame-*.info` files.
pub fn scan_roots(roots: &[PathBuf], progress: &mut dyn FnMut(Progress)) -> Result<Vec<Game>> {
    let mut games = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let walker = WalkDir::new(root)
            .max_depth(MAX_DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                e.depth() == 0
                    || !(e.file_type().is_dir() && is_ignored_gog_dir(&e.file_name().to_string_lossy()))
            });
        for entry in walker.flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !(name.starts_with("goggame-") && name.ends_with(".info")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            let Some(folder) = entry.path().parent() else {
                continue;
            };
            if let Some(game) = parse_info(&value, folder) {
                if seen.insert(game.source_id.clone()) {
                    progress(Progress {
                        store: "GOG".into(),
                        found: games.len() + 1,
                        current: game.title.clone(),
                    });
                    games.push(game);
                }
            }
        }
    }
    Ok(games)
}

/// Parse one `goggame-*.info` value. The folder is the game's install folder.
pub fn parse_info(value: &serde_json::Value, folder: &Path) -> Option<Game> {
    let game_id = match value.get("gameId") {
        Some(serde_json::Value::String(s)) => s.trim().to_string(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => return None,
    };
    if game_id.is_empty() {
        return None;
    }
    let title = value
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| folder.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| "GOG Game".into());

    // The first file play task: exe path (relative to the folder) and arguments.
    let task = value
        .get("playTasks")
        .and_then(|v| v.as_array())
        .and_then(|tasks| {
            tasks.iter().find(|t| {
                let is_file = t
                    .get("type")
                    .and_then(|v| v.as_str())
                    .map(|s| s.eq_ignore_ascii_case("FileTask"))
                    .unwrap_or(false);
                is_file && t.get("path").and_then(|v| v.as_str()).is_some()
            })
        })?;
    let rel = task.get("path").and_then(|v| v.as_str())?.trim();
    if rel.is_empty() {
        return None;
    }
    let args = task
        .get("arguments")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();

    let rel_path: PathBuf = rel.split(['\\', '/']).collect();
    let exe = folder.join(rel_path).to_string_lossy().to_string();
    let install_dir = folder.to_string_lossy().to_string();

    let mut game = Game::new(Source::Gog, game_id, title);
    game.drive = drive_of(&install_dir);
    game.install_dir = Some(install_dir);
    game.exe_path = Some(exe.clone());
    game.launch_target = Some(quote_target(&exe, &args));
    Some(game)
}

/// Direct-exe launch target: quoted exe path, then arguments if any.
pub(crate) fn quote_target(exe: &str, args: &str) -> String {
    let args = args.trim();
    if args.is_empty() {
        format!("\"{exe}\"")
    } else {
        format!("\"{exe}\" {args}")
    }
}
