//! Steam scanner: reads `libraryfolders.vdf` and `appmanifest_*.acf`.
//! Read-only. Launch goes through `steam://rungameid/<appid>`.
//!
//! Steam can have its main install and several library folders on different
//! drives. The scanner finds every Steam root it can (registry, the usual
//! Program Files folders, and a short walk of each fixed drive), follows
//! every `libraryfolders.vdf`, and reads the manifests in every library. It
//! never stops after the first library.

use super::vdf::{self, VdfValue};
use super::{drive_of, Progress};
use crate::model::{Game, Source};
use crate::{Error, Result};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// How deep below a drive root the Steam root search goes.
const ROOT_SEARCH_DEPTH: usize = 4;

/// First Steam install folder found in the usual Program Files folders.
pub fn default_root() -> Option<PathBuf> {
    default_roots().into_iter().next()
}

/// Steam install folders in the usual Program Files folders.
pub fn default_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = std::env::var_os(var) {
            let path = PathBuf::from(base).join("Steam");
            if path.join("steamapps").is_dir() {
                out.push(path);
            }
        }
    }
    out
}

/// All Steam roots on this PC: registry entries, Program Files, and every
/// folder named `steamapps` on the fixed drives.
pub fn detect_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    for path in registry_roots()
        .into_iter()
        .chain(default_roots())
        .chain(drive_roots())
    {
        push_unique(&mut roots, &mut seen, path);
    }
    roots
}

/// Steam folders named in the Windows registry.
#[cfg(windows)]
fn registry_roots() -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(
            hkey: isize,
            sub_key: *const u16,
            options: u32,
            sam_desired: u32,
            result: *mut isize,
        ) -> i32;
        fn RegQueryValueExW(
            hkey: isize,
            value_name: *const u16,
            reserved: *mut u32,
            kind: *mut u32,
            data: *mut u8,
            size: *mut u32,
        ) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }

    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
    const KEY_READ: u32 = 0x20019;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_value(hive: isize, sub_key: &str, value_name: &str) -> Option<String> {
        let sub_key = wide(sub_key);
        let mut key: isize = 0;
        let opened = unsafe {
            RegOpenKeyExW(hive, sub_key.as_ptr(), 0, KEY_READ, &mut key)
        };
        if opened != 0 {
            return None;
        }
        let name = wide(value_name);
        let mut size: u32 = 0;
        let mut kind: u32 = 0;
        let asked = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if asked != 0 || size == 0 || size > 8192 {
            unsafe { RegCloseKey(key) };
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        let read = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                buf.as_mut_ptr() as *mut u8,
                &mut size,
            )
        };
        unsafe { RegCloseKey(key) };
        if read != 0 {
            return None;
        }
        let text = std::ffi::OsString::from_wide(&buf)
            .to_string_lossy()
            .trim_end_matches('\0')
            .trim()
            .to_string();
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }

    let candidates = [
        (HKEY_CURRENT_USER, "Software\\Valve\\Steam", "SteamPath"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\Valve\\Steam", "InstallPath"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Valve\\Steam", "InstallPath"),
    ];
    let mut out = Vec::new();
    for (hive, sub_key, value) in candidates {
        if let Some(path) = read_value(hive, sub_key, value) {
            let path = PathBuf::from(path.replace('/', "\\"));
            if path.join("steamapps").is_dir() {
                out.push(path);
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn registry_roots() -> Vec<PathBuf> {
    Vec::new()
}

/// Walk each fixed drive a few folders deep for folders named `steamapps`.
fn drive_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for drive in super::loose::fixed_drives() {
        let walker = WalkDir::new(&drive)
            .max_depth(ROOT_SEARCH_DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                if !e.file_type().is_dir() {
                    return false;
                }
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                name == "steamapps" || !prune_root_search_dir(&name)
            });
        for entry in walker.flatten() {
            if entry.file_type().is_dir()
                && entry.file_name().to_string_lossy().eq_ignore_ascii_case("steamapps")
            {
                if let Some(parent) = entry.path().parent() {
                    out.push(parent.to_path_buf());
                }
            }
        }
    }
    out
}

/// Folders the Steam root search does not go into.
fn prune_root_search_dir(name: &str) -> bool {
    matches!(
        name,
        "windows"
            | "windows.old"
            | "programdata"
            | "users"
            | "$recycle.bin"
            | "system volume information"
            | "recovery"
            | "perflogs"
            | "msocache"
            | "boot"
            | "config.msi"
            | "documents and settings"
            | "node_modules"
            | ".git"
            | "program files"
            | "program files (x86)"
            | "appdata"
            | "$sysreset"
            | "xboxgames"
            | "windowsapps"
    )
}

fn key_of(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

fn push_unique(roots: &mut Vec<PathBuf>, seen: &mut HashSet<String>, path: PathBuf) {
    if seen.insert(key_of(&path)) {
        roots.push(path);
    }
}

/// Scan one Steam root and every library its `libraryfolders.vdf` names.
pub fn scan(steam_root: &Path, progress: &mut dyn FnMut(Progress)) -> Result<Vec<Game>> {
    scan_roots(&[steam_root.to_path_buf()], progress)
}

/// Scan every given Steam root and every library named in their
/// `libraryfolders.vdf` files. All libraries on all drives are read; one
/// unreadable VDF does not stop the others.
pub fn scan_roots(roots: &[PathBuf], progress: &mut dyn FnMut(Progress)) -> Result<Vec<Game>> {
    let mut queue: VecDeque<PathBuf> = VecDeque::new();
    let mut seen: HashSet<String> = HashSet::new();
    for root in roots {
        if seen.insert(key_of(root)) {
            queue.push_back(root.clone());
        }
    }

    let mut libraries: Vec<PathBuf> = Vec::new();
    let mut first_error: Option<Error> = None;

    while let Some(root) = queue.pop_front() {
        if root.join("steamapps").is_dir() && !libraries.iter().any(|l| key_of(l) == key_of(&root)) {
            libraries.push(root.clone());
        }
        // Newer Steam keeps it in steamapps/libraryfolders.vdf, older in
        // config/libraryfolders.vdf. Read both when they exist.
        for vdf_path in [
            root.join("steamapps").join("libraryfolders.vdf"),
            root.join("config").join("libraryfolders.vdf"),
        ] {
            if !vdf_path.is_file() {
                continue;
            }
            match library_paths(&vdf_path) {
                Ok(paths) => {
                    for path in paths {
                        if seen.insert(key_of(&path)) {
                            queue.push_back(path);
                        }
                    }
                }
                Err(e) => {
                    if first_error.is_none() {
                        first_error = Some(e);
                    }
                }
            }
        }
    }

    if libraries.is_empty() {
        if let Some(error) = first_error {
            return Err(error);
        }
        return Err(Error::Invalid(
            "steam: no Steam library folders found".into(),
        ));
    }

    let mut games: Vec<Game> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    for library in libraries {
        let steamapps = library.join("steamapps");
        let Ok(read_dir) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        let mut manifests: Vec<PathBuf> = read_dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                name.starts_with("appmanifest_") && name.ends_with(".acf")
            })
            .collect();
        manifests.sort();
        for manifest in manifests {
            let Ok(text) = std::fs::read_to_string(&manifest) else {
                continue;
            };
            if let Some(game) = parse_manifest(&text, &steamapps) {
                if !seen_ids.insert(game.source_id.clone()) {
                    continue;
                }
                progress(Progress {
                    store: "Steam".into(),
                    found: games.len() + 1,
                    current: game.title.clone(),
                });
                games.push(game);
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

/// Library folders named in one `libraryfolders.vdf`.
fn library_paths(vdf_path: &Path) -> Result<Vec<PathBuf>> {
    let text = std::fs::read_to_string(vdf_path)?;
    let doc = vdf::parse(&text)?;
    let folders = doc
        .get("libraryfolders")
        .ok_or_else(|| Error::Invalid("steam: libraryfolders.vdf has no libraryfolders block".into()))?;

    let mut libraries: Vec<PathBuf> = Vec::new();
    for (_, value) in folders.entries() {
        match value {
            VdfValue::Str(s) if !s.trim().is_empty() => libraries.push(PathBuf::from(s)),
            VdfValue::Object(_) => {
                if let Some(p) = value.get("path").and_then(|v| v.as_str()) {
                    if !p.trim().is_empty() {
                        libraries.push(PathBuf::from(p));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(libraries)
}

/// Titles of Steam tools and redistributables that are installed with games
/// but are not games.
pub fn is_tool_title(title: &str) -> bool {
    let lower = title.trim().to_ascii_lowercase();
    lower.starts_with("steamworks common redistributables")
        || lower.starts_with("steam linux runtime")
        || lower.starts_with("proton ")
}

/// Parse one appmanifest file. Returns None when required fields are missing.
pub fn parse_manifest(text: &str, steamapps_dir: &Path) -> Option<Game> {
    let doc = vdf::parse(text).ok()?;
    let state = doc.get("AppState")?;
    let appid = state.get("appid")?.as_str()?.trim().to_string();
    let title = state.get("name")?.as_str()?.trim().to_string();
    if appid.is_empty() || title.is_empty() {
        return None;
    }
    // Steam tools and redistributables are not games.
    if is_tool_title(&title) {
        return None;
    }

    let install_dir = state
        .get("installdir")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|dir| {
            steamapps_dir
                .join("common")
                .join(dir)
                .to_string_lossy()
                .to_string()
        });
    let size_bytes = state
        .get("SizeOnDisk")
        .and_then(|v| v.as_str())
        .and_then(|s| s.trim().parse::<i64>().ok());

    let mut game = Game::new(Source::Steam, appid.clone(), title);
    game.drive = install_dir.as_deref().and_then(drive_of);
    game.install_dir = install_dir;
    game.size_bytes = size_bytes;
    game.launch_target = Some(format!("steam://rungameid/{appid}"));
    Some(game)
}
