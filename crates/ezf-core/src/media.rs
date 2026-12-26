//! Local media discovery in game folders.
//!
//! Steam, Epic, GOG, and loose games already have an `install_dir` in the
//! library. Many installs ship a trailer or preview video. This module looks
//! for playable loop files in the game folder and its common media folders.

use std::path::{Path, PathBuf};

/// File extensions the app can play as a loop.
pub const VIDEO_EXTS: &[&str] = &["mp4", "m4v", "mov"];
pub const GIF_EXTS: &[&str] = &["gif"];

/// Folder names that never hold game previews.
const SKIP_DIRS: &[&str] = &[
    "redist",
    "_commonredist",
    "directx",
    "vcredist",
    "dotnet",
    "dxsetup",
    "support",
    "engine",
    "binaries",
    "bin",
    "win64",
    "win32",
    "x64",
    "x86",
    "system",
    "config",
];

/// Subfolder names likely to hold trailers or previews.
const MEDIA_DIRS: &[&str] = &[
    "video", "videos", "trailer", "trailers", "media", "movie", "movies", "preview", "previews",
    "gameplay", "extras",
];

/// Most media files returned for one game.
const MAX_RESULTS: usize = 8;

/// Media file name words that make a good preview, best first.
const NAME_HINTS: &[&str] = &[
    "trailer", "preview", "gameplay", "intro", "opening", "video", "loop", "attract", "movie",
];

fn extension(path: &Path) -> Option<String> {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
}

/// True for a file the app can play as a loop (MP4, M4V, MOV, GIF).
pub fn is_loop_file(path: &Path) -> bool {
    let Some(ext) = extension(path) else {
        return false;
    };
    VIDEO_EXTS.contains(&ext.as_str()) || GIF_EXTS.contains(&ext.as_str())
}

fn is_video(path: &Path) -> bool {
    extension(path)
        .map(|e| VIDEO_EXTS.contains(&e.as_str()))
        .unwrap_or(false)
}

/// Score a file name for preview suitability: lower is better.
fn name_rank(path: &Path) -> u8 {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    for (index, hint) in NAME_HINTS.iter().enumerate() {
        if stem.contains(hint) {
            return index as u8;
        }
    }
    100
}

/// Find playable loop media in a game install folder. Videos come before
/// GIFs, files with trailer-like names first, then a stable path order.
/// Returns an empty list when the folder is missing or has no media.
pub fn discover_local_media(install_dir: &str) -> Vec<PathBuf> {
    let root = Path::new(install_dir.trim());
    if install_dir.trim().is_empty() || !root.is_dir() {
        return Vec::new();
    }
    let mut dirs: Vec<PathBuf> = vec![root.to_path_buf()];
    // Common media subfolders, and any direct child folder with a media name.
    if let Ok(read) = std::fs::read_dir(root) {
        for entry in read.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry
                .file_name()
                .to_string_lossy()
                .to_ascii_lowercase();
            if SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            if MEDIA_DIRS.contains(&name.as_str()) {
                dirs.push(path.clone());
                // One level deeper: videos/trailers, media/video, ...
                if let Ok(inner) = std::fs::read_dir(&path) {
                    for sub in inner.flatten() {
                        let sub_path = sub.path();
                        if !sub_path.is_dir() {
                            continue;
                        }
                        let sub_name = sub
                            .file_name()
                            .to_string_lossy()
                            .to_ascii_lowercase();
                        if !SKIP_DIRS.contains(&sub_name.as_str()) {
                            dirs.push(sub_path);
                        }
                    }
                }
            }
        }
    }
    let mut found: Vec<(u8, u8, u8, PathBuf)> = Vec::new();
    for (depth, dir) in dirs.iter().enumerate() {
        let Ok(read) = std::fs::read_dir(dir) else { continue };
        for entry in read.flatten() {
            let path = entry.path();
            if !path.is_file() || !is_loop_file(&path) {
                continue;
            }
            // 0 = video, 1 = GIF.
            let kind = if is_video(&path) { 0 } else { 1 };
            let depth_rank = depth.min(2) as u8;
            found.push((kind, name_rank(&path), depth_rank, path));
        }
    }
    // Sort by kind, word rank, depth, then path.
    found.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.to_string_lossy().to_lowercase().cmp(&b.3.to_string_lossy().to_lowercase()))
    });
    let mut out: Vec<PathBuf> = found.into_iter().map(|(_, _, _, path)| path).collect();
    out.truncate(MAX_RESULTS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ezf-local-media-{}-{}-{}",
            name,
            std::process::id(),
            crate::now_unix()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_trailer_in_media_subfolder_and_prefers_video() {
        let root = temp_dir("find");
        std::fs::create_dir_all(root.join("Videos").join("trailer")).unwrap();
        std::fs::write(root.join("readme.txt"), b"x").unwrap();
        std::fs::write(root.join("art.gif"), b"x").unwrap();
        std::fs::write(root.join("Videos").join("trailer").join("gameplay.mp4"), b"x").unwrap();
        std::fs::write(root.join("preview.mov"), b"x").unwrap();
        let found = discover_local_media(&root.to_string_lossy());
        let names: Vec<String> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["preview.mov", "gameplay.mp4", "art.gif"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_folder_and_skipped_folders_give_nothing() {
        assert!(discover_local_media("Z:/no/such/folder".into()).is_empty());
        let root = temp_dir("skip");
        std::fs::create_dir_all(root.join("redist")).unwrap();
        std::fs::write(root.join("redist").join("trailer.mp4"), b"x").unwrap();
        std::fs::write(root.join("notes.txt"), b"x").unwrap();
        assert!(discover_local_media(&root.to_string_lossy()).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
