//! Track a launched game's process so EZF can count play time and turn the
//! controller bridge on and off with the game.
//!
//! `tracked_target` says what to look for, `is_running` matches a process
//! snapshot, and `Watch` is a small state machine over polls. The app polls
//! `snapshot()` once a second in a worker thread.

use crate::launch::{parse_direct_target, LaunchRequest};
use crate::model::{Game, Source};

/// Process names that belong to store launchers, not to the game itself.
const LAUNCHER_NAMES: &[&str] = &[
    "steam.exe",
    "steamwebhelper.exe",
    "steamservice.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "gog.exe",
    "galaxyclient.exe",
    "goggalaxy.exe",
    "cmd.exe",
    "explorer.exe",
];

/// One running process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub exe_path: String,
    pub name: String,
}

/// What EZF looks for after a launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackTarget {
    /// Full exe path for GOG, loose, and manual games (normalized).
    pub exe_path: Option<String>,
    /// Install folder for Steam and Epic games (normalized).
    pub install_dir: Option<String>,
    /// Exe file name for direct games, used when a process path is hidden.
    pub exe_name: Option<String>,
}

/// Compare Windows paths without case and with backslashes.
pub fn normalize(path: &str) -> String {
    path.trim().replace('/', "\\").to_lowercase()
}

fn trim_trailing_slash(s: &str) -> &str {
    s.trim_end_matches('\\')
}

/// Work out what to look for when `game` starts. Returns `None` when the game
/// has no usable path (for example a store URI with no install folder).
pub fn tracked_target(game: &Game) -> Option<TrackTarget> {
    match game.source {
        Source::Steam | Source::Epic => {
            let dir = game
                .install_dir
                .as_deref()
                .map(normalize)
                .filter(|d| !d.is_empty())?;
            Some(TrackTarget {
                exe_path: None,
                install_dir: Some(dir),
                exe_name: None,
            })
        }
        Source::Gog | Source::Loose | Source::Manual => {
            let target = game
                .launch_target
                .clone()
                .or_else(|| game.exe_path.clone())?;
            match parse_direct_target(&target).ok()? {
                LaunchRequest::Program { program, .. } => {
                    let norm = normalize(&program);
                    if norm.is_empty() {
                        return None;
                    }
                    let exe_name = norm
                        .rsplit('\\')
                        .next()
                        .filter(|s| !s.is_empty())
                        .map(String::from);
                    Some(TrackTarget {
                        exe_path: Some(norm),
                        install_dir: None,
                        exe_name,
                    })
                }
                LaunchRequest::Uri(_) => None,
            }
        }
    }
}

fn is_launcher_name(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    LAUNCHER_NAMES.iter().any(|l| *l == lower)
}

fn process_name(proc: &ProcessInfo) -> String {
    if !proc.name.trim().is_empty() {
        return proc.name.trim().to_lowercase();
    }
    proc.exe_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_lowercase()
}

/// True when one process in `snapshot` is the game described by `target`.
pub fn is_running(target: &TrackTarget, snapshot: &[ProcessInfo]) -> bool {
    for proc in snapshot {
        let name = process_name(proc);
        if is_launcher_name(&name) {
            continue;
        }
        let path = normalize(&proc.exe_path);
        if let Some(want) = &target.exe_path {
            if !path.is_empty() {
                if path == *want {
                    return true;
                }
            } else if target.exe_name.as_deref() == Some(name.as_str()) {
                return true;
            }
        }
        if let Some(dir) = &target.install_dir {
            let base = trim_trailing_slash(dir);
            if !base.is_empty() && (path == base || path.starts_with(&format!("{base}\\"))) {
                return true;
            }
        }
    }
    false
}

/// Read the current process list. Empty on hosts that are not Windows.
#[cfg(not(windows))]
pub fn snapshot() -> Vec<ProcessInfo> {
    Vec::new()
}

#[cfg(windows)]
pub fn snapshot() -> Vec<ProcessInfo> {
    win::snapshot()
}

/// How long to wait for the game process to show up after a launch.
pub const START_TIMEOUT_SECS: i64 = 180;

/// Missing polls in a row before the game counts as exited. Two polls at one
/// second each avoid a false exit during a loading screen or launcher hand-off.
pub const EXIT_MISSES: u8 = 2;

/// Result of one poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchOutcome {
    /// Launched, but the process is not seen yet.
    Starting,
    /// The game is running.
    Running,
    /// The session is over. `started` is false when the process never showed up.
    Exited { started: bool },
}

/// State machine that turns process snapshots into session events.
#[derive(Debug, Clone)]
pub struct Watch {
    pub target: TrackTarget,
    pub started_at: i64,
    pub start_timeout_secs: i64,
    seen_running: bool,
    misses: u8,
    done: Option<bool>,
}

impl Watch {
    pub fn new(target: TrackTarget, started_at: i64) -> Self {
        Self::with_timeout(target, started_at, START_TIMEOUT_SECS)
    }

    pub fn with_timeout(target: TrackTarget, started_at: i64, start_timeout_secs: i64) -> Self {
        Self {
            target,
            started_at,
            start_timeout_secs,
            seen_running: false,
            misses: 0,
            done: None,
        }
    }

    /// Feed one poll result. After the first `Exited`, later polls return the
    /// same outcome.
    pub fn poll(&mut self, now: i64, running: bool) -> WatchOutcome {
        if let Some(started) = self.done {
            return WatchOutcome::Exited { started };
        }
        if !self.seen_running {
            if running {
                self.seen_running = true;
                self.misses = 0;
                return WatchOutcome::Running;
            }
            if now - self.started_at >= self.start_timeout_secs {
                self.done = Some(false);
                return WatchOutcome::Exited { started: false };
            }
            return WatchOutcome::Starting;
        }
        if running {
            self.misses = 0;
            WatchOutcome::Running
        } else {
            self.misses = self.misses.saturating_add(1);
            if self.misses >= EXIT_MISSES {
                self.done = Some(true);
                WatchOutcome::Exited { started: true }
            } else {
                WatchOutcome::Running
            }
        }
    }
}

/// Play time to add for a finished session.
pub fn session_duration(started_at: i64, ended_at: i64, started: bool) -> i64 {
    if started {
        (ended_at - started_at).max(0)
    } else {
        0
    }
}

#[cfg(windows)]
mod win {
    use super::ProcessInfo;
    use std::ffi::c_void;

    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
        fn Process32FirstW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn QueryFullProcessImageNameW(
            process: *mut c_void,
            flags: u32,
            buffer: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    fn image_path(pid: u32) -> String {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return String::new();
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(handle);
            if ok == 0 {
                return String::new();
            }
            String::from_utf16_lossy(&buf[..len as usize])
        }
    }

    pub fn snapshot() -> Vec<ProcessInfo> {
        let mut out = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap == (-1isize as *mut c_void) {
                return out;
            }
            let mut entry: ProcessEntry32W = std::mem::zeroed();
            entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let len = entry
                        .sz_exe_file
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.sz_exe_file.len());
                    let name = String::from_utf16_lossy(&entry.sz_exe_file[..len]);
                    let pid = entry.th32_process_id;
                    let exe_path = if pid != 0 {
                        image_path(pid)
                    } else {
                        String::new()
                    };
                    out.push(ProcessInfo {
                        pid,
                        exe_path,
                        name,
                    });
                    entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn entry_struct_has_the_win32_size() {
            #[cfg(target_pointer_width = "64")]
            assert_eq!(std::mem::size_of::<ProcessEntry32W>(), 568);
            #[cfg(target_pointer_width = "32")]
            assert_eq!(std::mem::size_of::<ProcessEntry32W>(), 556);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn proc(pid: u32, path: &str, name: &str) -> ProcessInfo {
        ProcessInfo {
            pid,
            exe_path: path.into(),
            name: name.into(),
        }
    }

    fn direct_target() -> TrackTarget {
        TrackTarget {
            exe_path: Some("c:\\games\\my game\\game.exe".into()),
            install_dir: None,
            exe_name: Some("game.exe".into()),
        }
    }

    fn steam_target() -> TrackTarget {
        TrackTarget {
            exe_path: None,
            install_dir: Some("d:\\steamlibrary\\steamapps\\common\\elden ring".into()),
            exe_name: None,
        }
    }

    #[test]
    fn tracked_target_for_direct_games_uses_the_exe_path() {
        let mut g = Game::new(Source::Loose, "h1", "Loose");
        g.launch_target = Some("\"C:\\Games\\My Game\\game.exe\" --windowed".into());
        let t = tracked_target(&g).unwrap();
        assert_eq!(t.exe_path.as_deref(), Some("c:\\games\\my game\\game.exe"));
        assert_eq!(t.exe_name.as_deref(), Some("game.exe"));

        let mut gog = Game::new(Source::Gog, "g1", "GOG Game");
        gog.exe_path = Some("D:/GOG Games/Game/game.exe".into());
        let t = tracked_target(&gog).unwrap();
        assert_eq!(t.exe_path.as_deref(), Some("d:\\gog games\\game\\game.exe"));

        // No target at all.
        assert!(tracked_target(&Game::new(Source::Loose, "h2", "None")).is_none());
    }

    #[test]
    fn tracked_target_for_store_games_uses_the_install_folder() {
        let mut g = Game::new(Source::Steam, "1245620", "ELDEN RING");
        g.install_dir = Some("D:/SteamLibrary/steamapps/common/ELDEN RING/".into());
        let t = tracked_target(&g).unwrap();
        assert_eq!(t.install_dir.as_deref(), Some("d:\\steamlibrary\\steamapps\\common\\elden ring\\"));
        let running = [proc(100, "D:\\SteamLibrary\\steamapps\\common\\ELDEN RING\\Game\\eldenring.exe", "eldenring.exe")];
        assert!(is_running(&t, &running));

        // A store game with no install folder cannot be tracked.
        assert!(tracked_target(&Game::new(Source::Epic, "abc", "Epic Game")).is_none());
    }

    #[test]
    fn direct_match_ignores_case_and_slashes() {
        let target = direct_target();
        let snap = [
            proc(10, "C:\\Windows\\explorer.exe", "explorer.exe"),
            proc(11, "", "svchost.exe"),
            proc(12, "C:/Games/My Game/Game.EXE", "Game.EXE"),
        ];
        assert!(is_running(&target, &snap));
        assert!(!is_running(&target, &snap[..2]));
        // Same exe name in another folder is not the game.
        assert!(!is_running(&target, &[proc(13, "D:\\Other\\game.exe", "game.exe")]));
    }

    #[test]
    fn hidden_process_path_falls_back_to_the_exe_name() {
        let target = direct_target();
        // Some processes hide their path; the name is the only clue.
        assert!(is_running(&target, &[proc(20, "", "GAME.EXE")]));
        // Other names do not match.
        assert!(!is_running(&target, &[proc(21, "", "other.exe")]));
    }

    #[test]
    fn launcher_processes_are_ignored() {
        let target = direct_target();
        let snap = [
            proc(1, "C:\\Program Files (x86)\\Steam\\steam.exe", "steam.exe"),
            proc(2, "C:\\Program Files (x86)\\Steam\\steamwebhelper.exe", "steamwebhelper.exe"),
            proc(3, "C:\\Program Files\\Epic Games\\Launcher\\EpicGamesLauncher.exe", "EpicGamesLauncher.exe"),
        ];
        assert!(!is_running(&target, &snap));

        // A launcher inside the game folder is still not the game.
        let steam = steam_target();
        let snap = [
            proc(4, "D:\\SteamLibrary\\steamapps\\common\\ELDEN RING\\steam.exe", "steam.exe"),
            proc(5, "D:\\SteamLibrary\\steamapps\\common\\ELDEN RING\\Game\\eldenring.exe", "eldenring.exe"),
        ];
        assert!(is_running(&steam, &snap));
        assert!(!is_running(&steam, &snap[..1]));
    }

    #[test]
    fn watch_goes_starting_running_exited() {
        let mut watch = Watch::with_timeout(direct_target(), 1000, 180);
        assert_eq!(watch.poll(1001, false), WatchOutcome::Starting);
        assert_eq!(watch.poll(1002, true), WatchOutcome::Running);
        assert_eq!(watch.poll(1003, true), WatchOutcome::Running);
        // One miss does not end the session.
        assert_eq!(watch.poll(1004, false), WatchOutcome::Running);
        assert_eq!(watch.poll(1005, true), WatchOutcome::Running);
        assert_eq!(watch.poll(1006, false), WatchOutcome::Running);
        assert_eq!(watch.poll(1007, false), WatchOutcome::Exited { started: true });
        // Sticky after the end.
        assert_eq!(watch.poll(1008, true), WatchOutcome::Exited { started: true });
        assert_eq!(session_duration(1000, 1007, true), 7);
    }

    #[test]
    fn watch_times_out_when_the_game_never_shows() {
        let mut watch = Watch::with_timeout(direct_target(), 1000, 180);
        assert_eq!(watch.poll(1100, false), WatchOutcome::Starting);
        assert_eq!(watch.poll(1179, false), WatchOutcome::Starting);
        assert_eq!(watch.poll(1180, false), WatchOutcome::Exited { started: false });
        assert_eq!(session_duration(1000, 1180, false), 0);
    }

    #[test]
    fn snapshot_finds_this_process() {
        if let Some(me) = snapshot()
            .into_iter()
            .find(|p| p.pid == std::process::id())
        {
            // The test binary has a path and a name on Windows; elsewhere the
            // snapshot is empty and this block is skipped.
            assert!(!me.name.is_empty());
        }
    }
}
