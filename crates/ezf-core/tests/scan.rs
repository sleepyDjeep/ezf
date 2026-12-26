//! Integration tests for the library scanner against fixtures and temp trees.
//! No live store data and no network.

use ezf_core::db;
use ezf_core::model::*;
use ezf_core::repo;
use ezf_core::scan::{self, epic, gog, loose, steam, ScanConfig};
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ezf-scan-{}-{}-{}",
        name,
        std::process::id(),
        ezf_core::now_unix()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_file(path: &Path, data: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, data).unwrap();
}

fn write_exe(path: &Path) {
    write_file(path, b"MZ dummy exe");
}

fn vdf_escape(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "\\\\")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn drive_of_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    s[..2].to_ascii_uppercase()
}

#[test]
fn steam_scan_reads_libraries_and_manifests() {
    let root = temp_dir("steam");
    let lib0 = root.join("steam");
    let lib1 = root.join("lib1");
    std::fs::create_dir_all(lib0.join("steamapps")).unwrap();
    std::fs::create_dir_all(lib1.join("steamapps")).unwrap();

    let vdf = std::fs::read_to_string(fixtures().join("steam").join("libraryfolders.vdf"))
        .unwrap()
        .replace("{{LIB0}}", &vdf_escape(&lib0))
        .replace("{{LIB1}}", &vdf_escape(&lib1));
    write_file(&lib0.join("steamapps").join("libraryfolders.vdf"), vdf.as_bytes());
    std::fs::copy(
        fixtures().join("steam").join("appmanifest_620.acf"),
        lib0.join("steamapps").join("appmanifest_620.acf"),
    )
    .unwrap();
    std::fs::copy(
        fixtures().join("steam").join("appmanifest_1245620.acf"),
        lib1.join("steamapps").join("appmanifest_1245620.acf"),
    )
    .unwrap();
    // Not a manifest: must be skipped.
    write_file(&lib1.join("steamapps").join("notes.txt"), b"x");

    let mut events = Vec::new();
    let games = steam::scan(&lib0, &mut |p| events.push(p)).unwrap();
    assert_eq!(games.len(), 2);

    let portal = games.iter().find(|g| g.source_id == "620").unwrap();
    assert_eq!(portal.source, Source::Steam);
    assert_eq!(portal.title, "Portal 2");
    assert_eq!(portal.launch_target.as_deref(), Some("steam://rungameid/620"));
    assert_eq!(portal.size_bytes, Some(13_000_000_000));
    assert_eq!(
        portal.install_dir.as_deref(),
        Some(
            lib0.join("steamapps")
                .join("common")
                .join("Portal 2")
                .to_string_lossy()
                .as_ref()
        )
    );
    assert_eq!(portal.drive.as_deref(), Some(drive_of_path(&lib0).as_str()));

    let elden = games.iter().find(|g| g.source_id == "1245620").unwrap();
    assert_eq!(elden.title, "ELDEN RING");
    assert_eq!(elden.size_bytes, Some(70_000_000_000));
    assert_eq!(
        elden.launch_target.as_deref(),
        Some("steam://rungameid/1245620")
    );
    assert!(elden
        .install_dir
        .as_deref()
        .unwrap()
        .ends_with(&format!("lib1{}steamapps{}common{}ELDEN RING", std::path::MAIN_SEPARATOR, std::path::MAIN_SEPARATOR, std::path::MAIN_SEPARATOR)));

    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|p| p.store == "Steam"));
    assert!(events.iter().any(|p| p.current == "Portal 2"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn steam_scan_without_vdf_is_an_error() {
    let root = temp_dir("steam-missing");
    assert!(steam::scan(&root, &mut |_| {}).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn epic_scan_reads_manifests_and_skips_bad_files() {
    let mut events = Vec::new();
    let games = epic::scan(&fixtures().join("epic"), &mut |p| events.push(p)).unwrap();
    assert_eq!(games.len(), 1, "broken.item must be skipped");
    let g = &games[0];
    assert_eq!(g.source, Source::Epic);
    assert_eq!(g.source_id, "Control");
    assert_eq!(g.title, "Control");
    assert_eq!(g.install_dir.as_deref(), Some("D:\\Games\\Epic\\Control"));
    assert_eq!(g.size_bytes, Some(42_000_000_000));
    assert_eq!(g.drive.as_deref(), Some("D:"));
    assert_eq!(
        g.launch_target.as_deref(),
        Some("com.epicgames.launcher://apps/Control?action=launch&silent=true")
    );
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].store, "Epic");
}

#[test]
fn gog_scan_reads_info_files() {
    let root = temp_dir("gog");
    copy_dir(&fixtures().join("gog"), &root);

    let games = gog::scan_roots(&[root.clone()], &mut |_| {}).unwrap();
    assert_eq!(games.len(), 2);

    let witcher = games.iter().find(|g| g.source_id == "1207658924").unwrap();
    assert_eq!(witcher.source, Source::Gog);
    assert_eq!(witcher.title, "The Witcher 3: Wild Hunt");
    let expected_exe = root
        .join("TheWitcher3")
        .join("bin")
        .join("x64")
        .join("witcher3.exe")
        .to_string_lossy()
        .to_string();
    assert_eq!(witcher.exe_path.as_deref(), Some(expected_exe.as_str()));
    assert_eq!(
        witcher.launch_target.as_deref(),
        Some(format!("\"{expected_exe}\"").as_str())
    );
    assert_eq!(
        witcher.install_dir.as_deref(),
        Some(root.join("TheWitcher3").to_string_lossy().as_ref())
    );
    assert_eq!(witcher.drive.as_deref(), Some(drive_of_path(&root).as_str()));

    let retro = games.iter().find(|g| g.source_id == "9").unwrap();
    assert_eq!(retro.title, "Retro Game");
    assert!(retro.launch_target.as_deref().unwrap().ends_with("retro.exe\" --windowed"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn loose_scan_finds_candidates_and_respects_ignores() {
    let root = temp_dir("loose");
    let conn = db::open_in_memory().unwrap();

    // A known Steam game folder: exes inside it must not become candidates.
    let steam_install = root.join("SteamLibrary").join("steamapps").join("common").join("Portal 2");
    write_exe(&steam_install.join("portal2.exe"));
    let mut steam_game = Game::new(Source::Steam, "620", "Portal 2");
    steam_game.install_dir = Some(steam_install.to_string_lossy().to_string());
    repo::upsert_game(&conn, &steam_game).unwrap();

    // One real candidate.
    write_exe(&root.join("Games").join("MyGame").join("Binaries").join("Win64").join("MyGame.exe"));
    // Ignored exe names in the same folder.
    for bad in [
        "setup.exe",
        "unins000.exe",
        "vcredist_x64.exe",
        "UnityCrashHandler64.exe",
        "CrashReportClient.exe",
    ] {
        write_exe(&root.join("Games").join("MyGame").join(bad));
    }
    // Ignored folders.
    write_exe(&root.join("Windows").join("System32").join("tool.exe"));
    write_exe(&root.join("$RECYCLE.BIN").join("old.exe"));
    write_exe(&root.join("steamapps").join("common").join("other.exe"));
    // Dismissed path.
    let dismissed = root.join("Games").join("Dismissed").join("dismissed.exe");
    write_exe(&dismissed);
    repo::dismiss_path(&conn, &dismissed.to_string_lossy(), 10).unwrap();

    let result = loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    assert_eq!(result.added, 1);
    let candidates = loose::list_candidates(&conn).unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].exe_name, "MyGame.exe");
    assert_eq!(candidates[0].title, "MyGame");
    assert!(candidates[0].path.ends_with("games\\mygame\\binaries\\win64\\mygame.exe"));
    assert_eq!(
        candidates[0].folder,
        root.join("Games")
            .join("MyGame")
            .join("Binaries")
            .join("Win64")
            .to_string_lossy()
            .to_lowercase()
    );

    // Rescan: no duplicates.
    let again = loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    assert_eq!(again.added, 0);
    assert_eq!(loose::list_candidates(&conn).unwrap().len(), 1);

    // Confirm: becomes a Loose game, candidate row is gone.
    let id = loose::confirm_candidate(&conn, &candidates[0].path, None).unwrap();
    let entry = repo::get_game(&conn, id).unwrap().unwrap();
    assert_eq!(entry.game.source, Source::Loose);
    assert_eq!(entry.game.title, "MyGame");
    assert_eq!(entry.game.exe_path.as_deref(), Some(candidates[0].path.as_str()));
    assert_eq!(entry.game.launch_target.as_deref(), Some(candidates[0].path.as_str()));
    assert!(loose::list_candidates(&conn).unwrap().is_empty());

    // Next scan keeps the confirmed game and does not ask again.
    let third = loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    assert_eq!(third.added, 0);
    assert!(loose::list_candidates(&conn).unwrap().is_empty());
    assert_eq!(repo::get_game(&conn, id).unwrap().unwrap().game.source, Source::Loose);

    // Same path gives the same identity across rescans.
    assert_eq!(loose::path_id(&candidates[0].path), loose::path_id(&candidates[0].path.to_uppercase()));

    // Dismiss a new candidate: path is remembered and not offered again.
    write_exe(&root.join("Games").join("Other").join("other.exe"));
    loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    let other = loose::list_candidates(&conn).unwrap();
    assert_eq!(other.len(), 1);
    loose::dismiss_candidate(&conn, &other[0].path, 20).unwrap();
    assert!(loose::list_candidates(&conn).unwrap().is_empty());
    assert!(repo::is_path_dismissed(&conn, &other[0].path).unwrap());
    let fourth = loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    assert_eq!(fourth.added, 0);

    // Candidate whose exe disappeared is removed from the review list.
    write_exe(&root.join("Games").join("Third").join("third.exe"));
    loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    assert_eq!(loose::list_candidates(&conn).unwrap().len(), 1);
    std::fs::remove_file(root.join("Games").join("Third").join("third.exe")).unwrap();
    let fifth = loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    assert_eq!(fifth.removed, 1);
    assert!(loose::list_candidates(&conn).unwrap().is_empty());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn review_can_accept_a_different_exe_from_the_folder() {
    let root = temp_dir("loose_other_exe");
    let conn = db::open_in_memory().unwrap();
    let folder = root.join("Games").join("Packed");
    write_exe(&folder.join("Play.exe"));
    write_exe(&folder.join("Game.exe"));
    write_exe(&folder.join("setup.exe"));

    loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    // One row per folder: the best exe of the folder (a tie picks Game.exe).
    let candidates = loose::list_candidates(&conn).unwrap();
    assert_eq!(candidates.len(), 1);
    let candidate = &candidates[0];
    assert_eq!(candidate.exe_name, "Game.exe");

    // Folder exes skip ignored names like setup.exe and are sorted.
    let exes = loose::folder_exes(&candidate.folder).unwrap();
    assert_eq!(exes.len(), 2);
    assert!(exes.iter().any(|e| e.ends_with("game.exe")));
    assert!(exes.iter().any(|e| e.ends_with("play.exe")));
    assert!(!exes.iter().any(|e| e.ends_with("setup.exe")));

    let chosen = exes.iter().find(|e| e.ends_with("play.exe")).unwrap();
    let id = loose::confirm_candidate_with(&conn, &candidate.path, chosen, None).unwrap();
    let entry = repo::get_game(&conn, id).unwrap().unwrap();
    assert_eq!(entry.game.source, Source::Loose);
    assert_eq!(entry.game.exe_path.as_deref(), Some(chosen.as_str()));
    assert_eq!(entry.game.title, "Game");
    // The candidate row is gone; the folder is now a confirmed game folder,
    // so a rescan does not offer Play.exe again.
    let rest = loose::list_candidates(&conn).unwrap();
    assert!(rest.is_empty());
    loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    assert!(loose::list_candidates(&conn).unwrap().is_empty());
    assert!(loose::confirm_candidate_with(&conn, &candidate.path, "Z:/none/none.exe", None).is_err());
    assert!(loose::folder_exes("Z:/none").is_err());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn folder_exes_include_bin_style_subfolders() {
    let root = temp_dir("loose_bin_exes");
    let folder = root.join("Games").join("Packed");
    write_exe(&folder.join("Game.exe"));
    write_exe(&folder.join("bin").join("Play.exe"));
    write_exe(&folder.join("binaries").join("win64").join("Shipping.exe"));
    write_exe(&folder.join("bin").join("setup.exe"));
    // Not a bin-style folder: not part of the same game.
    write_exe(&folder.join("extras").join("Other.exe"));

    let key = repo::normalize_path(&folder.to_string_lossy());
    let exes = loose::folder_exes(&key).unwrap();
    let names: Vec<String> = exes
        .iter()
        .map(|p| {
            std::path::Path::new(p)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    // Paths are stored in lowercase, sorted by path.
    assert_eq!(names, vec!["play.exe", "shipping.exe", "game.exe"]);
    assert!(exes.iter().any(|e| e.ends_with("bin\\play.exe")));
    assert!(exes
        .iter()
        .any(|e| e.ends_with("binaries\\win64\\shipping.exe")));

    // Asking from a bin-style subfolder gives the same list.
    let from_bin = repo::normalize_path(&folder.join("bin").to_string_lossy());
    assert_eq!(loose::folder_exes(&from_bin).unwrap(), exes);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn loose_scan_groups_scores_tools_and_auto_accepts_clear_games() {
    let root = temp_dir("loose_score");
    let conn = db::open_in_memory().unwrap();

    // Clear game: exact name match + 2 MB exe + Steam DLL = 45 + 20 + 25 = 90.
    let clear = root.join("Games").join("Clear Game");
    write_file(&clear.join("ClearGame.exe"), &vec![b'x'; 2 * 1024 * 1024]);
    write_exe(&clear.join("ClearGame Config.exe"));
    write_file(&clear.join("bin").join("ClearGame Helper.exe"), &vec![b'x'; 1024 * 1024]);
    write_file(&clear.join("steam_api64.dll"), b"dll");
    // Unclear exe: small, name does not match the folder.
    write_exe(&root.join("Games").join("Unclear").join("app.exe"));
    // Folder with two unclear exes: only the best one is offered.
    let pack = root.join("Games").join("Packed");
    write_exe(&pack.join("Play.exe"));
    write_exe(&pack.join("Game.exe"));
    // Tool folders and Program Files apps are skipped, even with big exes.
    write_file(&root.join("tools").join("Foo").join("Foo.exe"), &vec![b'x'; 2 * 1024 * 1024]);
    write_file(&root.join("python").join("python.exe"), &vec![b'x'; 2 * 1024 * 1024]);
    let pf = root.join("Program Files").join("Blender");
    write_file(&pf.join("Blender.exe"), &vec![b'x'; 40 * 1024 * 1024]);

    let result = loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    assert_eq!(result.auto_accepted, 1, "only the clear game is auto-accepted");
    assert_eq!(result.added, 2, "one candidate per unclear folder");
    assert_eq!(result.removed, 0);

    let games = repo::list_games(&conn).unwrap();
    let loose_games: Vec<_> = games
        .iter()
        .filter(|e| e.game.source == Source::Loose)
        .collect();
    assert_eq!(loose_games.len(), 1);
    assert_eq!(loose_games[0].game.title, "ClearGame");
    assert!(loose_games[0]
        .game
        .exe_path
        .as_deref()
        .unwrap()
        .ends_with("games\\clear game\\cleargame.exe"));

    let candidates = loose::list_candidates(&conn).unwrap();
    let titles: Vec<&str> = candidates.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, vec!["app", "Game"]);
    assert!(!titles.contains(&"Foo"));
    assert!(!titles.contains(&"python"));
    assert!(!titles.contains(&"Blender"));
    assert!(!titles.contains(&"ClearGame Config"));

    // Rescan: the auto-accepted game stays, nothing is added twice, and the
    // helper exe in the confirmed game folder is not offered.
    let again = loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    assert_eq!(again.auto_accepted, 0);
    assert_eq!(again.added, 0);
    assert_eq!(again.removed, 0);
    assert_eq!(repo::list_games(&conn).unwrap().len(), 1);
    assert_eq!(loose::list_candidates(&conn).unwrap().len(), 2);

    // A candidate that stops being the folder's best exe is removed.
    write_file(&pack.join("Brand New Play.exe"), &vec![b'x'; 2 * 1024 * 1024]);
    let third = loose::scan(&conn, &[root.clone()], &mut |_| {}).unwrap();
    assert_eq!(third.removed, 1, "old Packed candidate is replaced");
    let candidates = loose::list_candidates(&conn).unwrap();
    assert!(candidates
        .iter()
        .any(|c| c.exe_name == "Brand New Play.exe"));
    assert!(!candidates.iter().any(|c| c.exe_name == "Game.exe"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn scan_all_writes_library_and_marks_missing() {
    let root = temp_dir("all");
    let conn = db::open_in_memory().unwrap();

    // Steam: two libraries with one game each.
    let lib0 = root.join("steam");
    let lib1 = root.join("lib1");
    std::fs::create_dir_all(lib0.join("steamapps")).unwrap();
    std::fs::create_dir_all(lib1.join("steamapps")).unwrap();
    let vdf = std::fs::read_to_string(fixtures().join("steam").join("libraryfolders.vdf"))
        .unwrap()
        .replace("{{LIB0}}", &vdf_escape(&lib0))
        .replace("{{LIB1}}", &vdf_escape(&lib1));
    write_file(&lib0.join("steamapps").join("libraryfolders.vdf"), vdf.as_bytes());
    let portal_manifest = fixtures().join("steam").join("appmanifest_620.acf");
    let elden_manifest = fixtures().join("steam").join("appmanifest_1245620.acf");
    std::fs::copy(&portal_manifest, lib0.join("steamapps").join("appmanifest_620.acf")).unwrap();
    std::fs::copy(&elden_manifest, lib1.join("steamapps").join("appmanifest_1245620.acf")).unwrap();

    // Epic: manifest folder with one valid file.
    let epic_dir = root.join("epic-manifests");
    write_file(
        &epic_dir.join("Control.item"),
        &std::fs::read(fixtures().join("epic").join("Control.item")).unwrap(),
    );

    // Scan root with GOG games (exes present) and one loose exe.
    let scan_root = root.join("drive");
    let gog_root = scan_root.join("GOG Games");
    copy_dir(&fixtures().join("gog"), &gog_root);
    write_exe(&gog_root.join("TheWitcher3").join("bin").join("x64").join("witcher3.exe"));
    write_exe(&gog_root.join("RetroGame").join("retro.exe"));
    write_exe(&scan_root.join("MyGame").join("MyGame.exe"));

    let config = ScanConfig {
        steam_roots: vec![lib0.clone()],
        epic_manifest_dirs: vec![epic_dir.clone()],
        epic_installed_lists: vec![],
        scan_roots: vec![scan_root.clone()],
        run_steam: true,
        run_epic: true,
        run_gog: true,
        run_loose: true,
    };

    let mut events = Vec::new();
    let summary = scan::scan_all(&conn, &config, &mut |p| events.push(p)).unwrap();
    assert_eq!(summary.steam, 2);
    assert_eq!(summary.epic, 1);
    assert_eq!(summary.gog, 2);
    assert_eq!(summary.loose_candidates_added, 1, "GOG exes are not loose candidates");
    assert_eq!(summary.loose_candidates_removed, 0);
    assert_eq!(summary.marked_missing, 0);

    let games = repo::list_games(&conn).unwrap();
    assert_eq!(games.len(), 5);
    for store in ["Steam", "Epic", "GOG", "Loose"] {
        assert!(events.iter().any(|p| p.store == store), "progress for {store}");
    }
    let candidates = loose::list_candidates(&conn).unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].title, "MyGame");

    // User data and a confirmed loose game.
    let elden_id = repo::find_game(&conn, Source::Steam, "1245620").unwrap().unwrap();
    repo::set_interest(&conn, elden_id, 5).unwrap();
    let loose_id = loose::confirm_candidate(&conn, &candidates[0].path, Some("My Loose Game")).unwrap();
    repo::set_interest(&conn, loose_id, 3).unwrap();

    // Rescan: same data, no duplicates.
    let second = scan::scan_all(&conn, &config, &mut |_| {}).unwrap();
    assert_eq!(second.steam, 2);
    assert_eq!(second.epic, 1);
    assert_eq!(second.gog, 2);
    assert_eq!(second.loose_candidates_added, 0);
    assert_eq!(second.marked_missing, 0);
    // 2 Steam + 1 Epic + 2 GOG + the confirmed loose game.
    assert_eq!(repo::list_games(&conn).unwrap().len(), 6);
    assert_eq!(repo::get_prefs(&conn, elden_id).unwrap().interest, 5);
    assert_eq!(repo::get_prefs(&conn, loose_id).unwrap().interest, 3);
    assert_eq!(repo::get_game(&conn, loose_id).unwrap().unwrap().game.title, "My Loose Game");

    // Remove one Steam manifest and the Epic manifest: those games are marked
    // missing, not deleted.
    std::fs::remove_file(lib1.join("steamapps").join("appmanifest_1245620.acf")).unwrap();
    std::fs::remove_file(epic_dir.join("Control.item")).unwrap();
    let third = scan::scan_all(&conn, &config, &mut |_| {}).unwrap();
    assert_eq!(third.steam, 1);
    assert_eq!(third.epic, 0);
    assert_eq!(third.marked_missing, 2);
    assert_eq!(repo::list_games(&conn).unwrap().len(), 6);
    assert!(repo::get_game(&conn, elden_id).unwrap().unwrap().game.missing);
    assert_eq!(repo::get_prefs(&conn, elden_id).unwrap().interest, 5);
    let control_id = repo::find_game(&conn, Source::Epic, "Control").unwrap().unwrap();
    assert!(repo::get_game(&conn, control_id).unwrap().unwrap().game.missing);

    // The Steam game comes back when its manifest returns.
    std::fs::copy(&elden_manifest, lib1.join("steamapps").join("appmanifest_1245620.acf")).unwrap();
    let fourth = scan::scan_all(&conn, &config, &mut |_| {}).unwrap();
    assert_eq!(fourth.steam, 2);
    assert!(!repo::get_game(&conn, elden_id).unwrap().unwrap().game.missing);

    // A loose game whose exe is gone is marked missing but kept.
    std::fs::remove_file(scan_root.join("MyGame").join("MyGame.exe")).unwrap();
    let fifth = scan::scan_all(&conn, &config, &mut |_| {}).unwrap();
    assert!(fifth.marked_missing >= 1);
    assert!(repo::get_game(&conn, loose_id).unwrap().unwrap().game.missing);
    assert_eq!(repo::list_games(&conn).unwrap().len(), 6);
    assert!(fifth.errors.is_empty(), "no errors on a clean scan");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn bad_store_does_not_stop_other_stores() {
    let root = temp_dir("bad-store");
    let conn = db::open_in_memory().unwrap();

    // Steam root with a broken VDF file.
    let steam_root = root.join("steam");
    write_file(
        &steam_root.join("steamapps").join("libraryfolders.vdf"),
        b"\"libraryfolders\" { \"0\" { broken",
    );

    // Epic manifest folder path that is a file, so it cannot be read.
    let epic_bad = root.join("epic-not-a-dir");
    write_file(&epic_bad, b"oops");

    // One good loose exe to show the scan kept going.
    let scan_root = root.join("drive");
    write_exe(&scan_root.join("MyGame").join("MyGame.exe"));

    let config = ScanConfig {
        steam_roots: vec![steam_root],
        epic_manifest_dirs: vec![epic_bad],
        epic_installed_lists: vec![],
        scan_roots: vec![scan_root],
        run_steam: true,
        run_epic: true,
        run_gog: true,
        run_loose: true,
    };

    let summary = scan::scan_all(&conn, &config, &mut |_| {}).unwrap();
    assert_eq!(summary.steam, 0);
    assert_eq!(summary.epic, 0);
    assert_eq!(summary.loose_candidates_added, 1);

    let failed: Vec<&str> = summary.errors.iter().map(|e| e.store.as_str()).collect();
    assert!(failed.contains(&"Steam"), "Steam error missing: {:?}", summary.errors);
    assert!(failed.contains(&"Epic"), "Epic error missing: {:?}", summary.errors);
    assert!(!failed.contains(&"Loose"), "Loose must not fail: {:?}", summary.errors);
    for error in &summary.errors {
        assert!(!error.message.is_empty());
    }

    assert_eq!(loose::list_candidates(&conn).unwrap().len(), 1);

    // A Steam game stored earlier is not marked missing when Steam fails.
    let mut old = Game::new(Source::Steam, "620", "Portal 2");
    old.install_dir = Some("C:\\SteamLibrary\\steamapps\\common\\Portal 2".into());
    let old_id = repo::upsert_game(&conn, &old).unwrap();
    let second = scan::scan_all(&conn, &config, &mut |_| {}).unwrap();
    assert!(!repo::get_game(&conn, old_id).unwrap().unwrap().game.missing);
    assert!(second.errors.iter().any(|e| e.store == "Steam"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn steam_scan_reads_every_root_and_every_library() {
    let root = temp_dir("steam-multi");
    // Two separate Steam installs (for example on two drives). The first
    // lists a second library folder; the second lists a third.
    let root_a = root.join("drive-c").join("Steam");
    let lib_a2 = root.join("drive-d").join("SteamLibrary");
    let root_b = root.join("drive-e").join("SteamFiles");
    let lib_b2 = root.join("drive-f").join("Games").join("SteamLib");
    for lib in [&root_a, &lib_a2, &root_b, &lib_b2] {
        std::fs::create_dir_all(lib.join("steamapps")).unwrap();
    }

    let make_vdf = |paths: &[&PathBuf]| {
        let mut text = String::from("\"libraryfolders\"\n{\n");
        for (i, path) in paths.iter().enumerate() {
            text.push_str(&format!(
                "\t\"{i}\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n",
                vdf_escape(path)
            ));
        }
        text.push_str("}\n");
        text
    };
    write_file(
        &root_a.join("steamapps").join("libraryfolders.vdf"),
        make_vdf(&[&root_a, &lib_a2]).as_bytes(),
    );
    write_file(
        &root_b.join("steamapps").join("libraryfolders.vdf"),
        make_vdf(&[&root_b, &lib_b2]).as_bytes(),
    );
    let portal = fixtures().join("steam").join("appmanifest_620.acf");
    let elden = fixtures().join("steam").join("appmanifest_1245620.acf");
    let portal_2 = std::fs::read_to_string(&portal)
        .unwrap()
        .replace("\"620\"", "\"999\"")
        .replace("Portal 2", "Portal 2 (copy)");
    std::fs::copy(&portal, root_a.join("steamapps").join("appmanifest_620.acf")).unwrap();
    std::fs::copy(&elden, lib_a2.join("steamapps").join("appmanifest_1245620.acf")).unwrap();
    // A manifest that also exists in the first library: must not duplicate.
    std::fs::copy(&portal, root_b.join("steamapps").join("appmanifest_620.acf")).unwrap();
    write_file(
        &root_b.join("steamapps").join("appmanifest_999.acf"),
        portal_2.as_bytes(),
    );

    let mut events = Vec::new();
    let games = steam::scan_roots(&[root_a, root_b], &mut |p| events.push(p)).unwrap();
    let ids: Vec<&str> = games.iter().map(|g| g.source_id.as_str()).collect();
    assert_eq!(games.len(), 3, "two roots and four libraries, deduped by app id: {ids:?}");
    assert!(ids.contains(&"620") && ids.contains(&"1245620") && ids.contains(&"999"));
    assert_eq!(events.len(), 3);
    let copy = games.iter().find(|g| g.source_id == "999").unwrap();
    assert!(copy.install_dir.as_deref().unwrap().contains("drive-e"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn steam_scan_skips_redistributables_and_tools() {
    let manifest = "\"AppState\"\n{\n\t\"appid\"\t\t\"228980\"\n\t\"name\"\t\t\"Steamworks Common Redistributables\"\n}";
    assert!(steam::parse_manifest(manifest, Path::new("C:\\Steam\\steamapps")).is_none());
    let runtime = "\"AppState\"\n{\n\t\"appid\"\t\t\"1391110\"\n\t\"name\"\t\t\"Steam Linux Runtime 3.0 (sniper)\"\n}";
    assert!(steam::parse_manifest(runtime, Path::new("C:\\Steam\\steamapps")).is_none());
}

#[test]
fn epic_scan_reads_all_manifest_folders_and_installed_list() {
    let root = temp_dir("epic-multi");
    let dir_a = root.join("Manifests");
    let dir_b = root.join("import-scan").join("v1-items");
    write_file(
        &dir_a.join("Control.item"),
        &std::fs::read(fixtures().join("epic").join("Control.item")).unwrap(),
    );
    // A second manifest folder, like the Epic Games Launcher folder under
    // LocalAppData for games on another drive.
    write_file(
        &dir_b.join("DDD.item"),
        br#"{
            "AppName": "SecondApp",
            "DisplayName": "Second Game",
            "InstallLocation": "E:\\EpicFiles\\Epic Games\\Second",
            "InstallSize": 1234,
            "LaunchExecutable": "Second.exe"
        }"#,
    );
    // LauncherInstalled.dat: one duplicate of Control and one game that has
    // no manifest file left.
    let list = root.join("LauncherInstalled.dat");
    write_file(
        &list,
        br#"{
            "InstallationList": [
                { "InstallLocation": "D:\\Games\\Epic\\Control", "AppName": "Control" },
                { "InstallLocation": "D:\\Games\\TattooTycoon", "AppName": "e75733d7dbb0463f9942ed6a2cd4acfb" }
            ]
        }"#,
    );
    // A manifest folder that does not exist is skipped, not an error.
    let missing = root.join("no-such-folder");

    let mut events = Vec::new();
    let games = epic::scan_sources(
        &[missing, dir_a, dir_b],
        &[list],
        &mut |p| events.push(p),
    )
    .unwrap();
    let ids: Vec<&str> = games.iter().map(|g| g.source_id.as_str()).collect();
    assert_eq!(games.len(), 3, "{ids:?}");
    assert!(ids.contains(&"Control") && ids.contains(&"SecondApp"));
    let tattoo = games
        .iter()
        .find(|g| g.source_id == "e75733d7dbb0463f9942ed6a2cd4acfb")
        .unwrap();
    assert_eq!(tattoo.title, "TattooTycoon");
    assert_eq!(tattoo.install_dir.as_deref(), Some("D:\\Games\\TattooTycoon"));
    assert_eq!(games.len(), events.len());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn gog_scan_reads_all_roots_and_ignores_deep_duplicates() {
    let root = temp_dir("gog-multi");
    let gog_c = root.join("C").join("GOG Games");
    let gog_d = root.join("D").join("Games").join("GOG");
    copy_dir(&fixtures().join("gog"), &gog_c);
    copy_dir(&fixtures().join("gog"), &gog_d);
    // A GOG install under Program Files must still be found.
    let pf = root.join("C").join("Program Files (x86)").join("GOG Games");
    std::fs::create_dir_all(&pf).unwrap();
    copy_dir(&fixtures().join("gog").join("RetroGame"), &pf.join("RetroGame"));

    let games = gog::scan_roots(&[root.join("C"), root.join("D")], &mut |_| {}).unwrap();
    assert_eq!(games.len(), 2, "same GOG id in three folders counts once");

    let _ = std::fs::remove_dir_all(&root);
}
