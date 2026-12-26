//! Follow-up plan steps 6-10 core tests.

use ezf_core::db;
use ezf_core::launch;
use ezf_core::model::{
    BridgeMode, BridgeProfile, Game, LaunchOptions, Metadata, OutputMode, Source, UserPrefs,
};
use ezf_core::scan::loose;
use ezf_core::scan::{scan_all, ScanConfig};
use ezf_core::repo;
use std::time::Duration;

fn temp_file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ezf-followup-{name}-{}", ezf_core::now_unix()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("game.exe")
}

#[test]
fn launch_options_round_trip_and_validation() {
    let conn = db::open_in_memory().unwrap();
    let game = Game::new(Source::Loose, "opt", "Options Game");
    let id = repo::upsert_game(&conn, &game).unwrap();
    let defaults = repo::get_launch_options(&conn, id).unwrap();
    assert_eq!(defaults.args, "");
    assert_eq!(defaults.work_dir, "");
    assert!(!defaults.run_as_admin);

    let options = LaunchOptions {
        game_id: id,
        args: " -windowed \"two words\" ".into(),
        work_dir: " D:\\Games ".into(),
        run_as_admin: true,
    };
    repo::set_launch_options(&conn, &options).unwrap();
    let got = repo::get_launch_options(&conn, id).unwrap();
    assert_eq!(got.args, "-windowed \"two words\"");
    assert_eq!(got.work_dir, "D:\\Games");
    assert!(got.run_as_admin);

    let missing = LaunchOptions {
        game_id: 9999,
        ..LaunchOptions::default()
    };
    assert!(repo::set_launch_options(&conn, &missing).is_err());
}

#[test]
fn manual_game_identity_survives_rescan_and_missing_exe() {
    let conn = db::open_in_memory().unwrap();
    let file = temp_file("manual");
    std::fs::write(&file, b"fake").unwrap();
    let path = file.to_string_lossy().to_string();
    let id = loose::add_manual_game(&conn, &path, "My Manual Game").unwrap();
    let entry = repo::get_game(&conn, id).unwrap().unwrap();
    assert_eq!(entry.game.source, Source::Manual);
    assert!(entry.game.source_id.starts_with("manual:"));
    assert_eq!(entry.game.source_id, loose::manual_source_id(&path));
    repo::set_favorite(&conn, id, true).unwrap();

    // A second add of the same exe reuses the row and keeps prefs.
    let again = loose::add_manual_game(&conn, &path, "Renamed Manual").unwrap();
    assert_eq!(again, id);
    let entry = repo::get_game(&conn, id).unwrap().unwrap();
    assert_eq!(entry.game.title, "Renamed Manual");
    assert!(entry.prefs.favorite);

    // A rescan with every store off keeps the manual row and its favorite.
    let config = ScanConfig {
        steam_roots: vec![],
        epic_manifest_dirs: vec![],
        epic_installed_lists: vec![],
        scan_roots: vec![],
        run_steam: false,
        run_epic: false,
        run_gog: false,
        run_loose: false,
    };
    scan_all(&conn, &config, &mut |_| {}).unwrap();
    let entry = repo::get_game(&conn, id).unwrap().unwrap();
    assert!(entry.prefs.favorite);
    assert!(!entry.game.missing, "existing exe is not missing");

    // Removing the exe marks it missing but never deletes it.
    std::fs::remove_file(&file).unwrap();
    scan_all(&conn, &config, &mut |_| {}).unwrap();
    let entry = repo::get_game(&conn, id).unwrap().unwrap();
    assert!(entry.game.missing);
    assert!(entry.prefs.favorite);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn works_without_a_title_or_missing_file() {
    let conn = db::open_in_memory().unwrap();
    let file = temp_file("manual-invalid");
    let path = file.to_string_lossy().to_string();
    assert!(loose::add_manual_game(&conn, &path, "  ").is_err());
    assert!(loose::add_manual_game(&conn, "Z:\\no\\such\\game.exe", "Nope").is_err());
}

#[test]
fn backup_keeps_five_auto_backs_up_once_per_schema_and_restores() {
    let root = std::env::temp_dir().join(format!("ezf-backup-{}", ezf_core::now_unix()));
    let _ = std::fs::remove_dir_all(&root);
    let db_path = root.join("ezf.db");
    let conn = db::open(&db_path).unwrap();
    let game = Game::new(Source::Loose, "bak", "Backup Game");
    let id = repo::upsert_game(&conn, &game).unwrap();
    repo::set_favorite(&conn, id, true).unwrap();
    let backups_dir = root.join("backups");

    // Auto backup: one per schema only.
    let first = repo::auto_backup_before_migration(&conn, &backups_dir, 7).unwrap();
    assert!(first.is_some());
    assert!(first.as_ref().unwrap().is_file());
    let second = repo::auto_backup_before_migration(&conn, &backups_dir, 7).unwrap();
    assert!(second.is_none());

    // Manual backups prune to the last 5.
    for _ in 0..6 {
        repo::backup_database(&conn, &backups_dir).unwrap();
    }
    let backups = repo::list_backups(&backups_dir).unwrap();
    assert_eq!(backups.len(), 5);

    // Restore copies the backup back over another database path.
    let restored_path = root.join("restored.db");
    repo::restore_database(&backups[0], &restored_path).unwrap();
    let restored = db::open(&restored_path).unwrap();
    let entry = repo::get_game(&restored, id).unwrap().unwrap();
    assert!(entry.prefs.favorite);

    // A missing backup gives a clear error.
    assert!(repo::restore_database(&root.join("missing.db"), &restored_path).is_err());
    drop(conn);
    drop(restored);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn export_import_round_trip_and_merge_never_deletes() {
    let conn = db::open_in_memory().unwrap();
    let game = Game::new(Source::Manual, "manual:abc", "Export Game");
    let id = repo::upsert_game(&conn, &game).unwrap();
    conn.execute(
        "UPDATE games SET playtime_secs = 3600 WHERE id = ?1",
        [id],
    )
    .unwrap();
    let mut prefs = UserPrefs::default_for(id);
    prefs.interest = 4;
    prefs.favorite = true;
    prefs.custom_cover = Some("C:\\art\\cover.png".into());
    prefs.bridge_mode = BridgeMode::On;
    repo::set_prefs(&conn, &prefs).unwrap();
    repo::set_launch_options(
        &conn,
        &LaunchOptions {
            game_id: id,
            args: "-windowed".into(),
            work_dir: "C:\\Games".into(),
            run_as_admin: true,
        },
    )
    .unwrap();
    let collection = repo::create_collection(&conn, "Backlog", 10).unwrap();
    repo::add_game_to_collection(&conn, collection, id, 10).unwrap();
    let mut profile = BridgeProfile::builtin_default();
    profile.id = 0;
    profile.builtin = false;
    profile.name = "Pad Profile".into();
    profile.output_mode = OutputMode::VirtualPad;
    profile.deadzone = 0.35;
    profile.sensitivity = 1.4;
    let profile_id = repo::save_bridge_profile(&conn, &profile).unwrap();
    prefs.bridge_profile_id = Some(profile_id);
    repo::set_prefs(&conn, &prefs).unwrap();
    // Metadata artworks and rating round-trip through the database.
    let meta = Metadata {
        title: "Export Game".into(),
        rating: Some(88.0),
        artworks: vec!["C:\\art\\one.jpg".into(), "C:\\art\\two.jpg".into()],
        ..Metadata::default()
    };
    let meta_id = repo::upsert_metadata(&conn, &meta).unwrap();
    repo::attach_metadata(&conn, id, meta_id).unwrap();
    let saved_meta = repo::get_game(&conn, id).unwrap().unwrap().metadata.unwrap();
    assert_eq!(saved_meta.artworks.len(), 2);
    assert_eq!(saved_meta.rating, Some(88.0));

    let json = repo::export_user_data(&conn).unwrap();

    // Import into another library that already has this game and one extra game.
    let target = db::open_in_memory().unwrap();
    let target_id = repo::upsert_game(&target, &game).unwrap();
    let extra = Game::new(Source::Loose, "keep", "Keep Me");
    let extra_id = repo::upsert_game(&target, &extra).unwrap();
    repo::set_favorite(&target, extra_id, true).unwrap();

    let summary = repo::import_user_data(&target, &json).unwrap();
    assert_eq!(summary.matched_games, 1);
    assert_eq!(summary.skipped_games, 0);
    assert_eq!(summary.profiles_added, 1);
    assert_eq!(summary.collections_added, 1);

    let entry = repo::get_game(&target, target_id).unwrap().unwrap();
    assert_eq!(entry.prefs.interest, 4);
    assert!(entry.prefs.favorite);
    assert_eq!(entry.prefs.custom_cover.as_deref(), Some("C:\\art\\cover.png"));
    assert_eq!(entry.game.playtime_secs, 3600);
    assert_eq!(entry.prefs.bridge_mode, BridgeMode::On);
    let opts = repo::get_launch_options(&target, target_id).unwrap();
    assert_eq!(opts.args, "-windowed");
    assert!(opts.run_as_admin);
    let imported_profile_id = entry.prefs.bridge_profile_id.unwrap();
    let imported_profile = repo::get_bridge_profile(&target, imported_profile_id)
        .unwrap()
        .unwrap();
    assert_eq!(imported_profile.output_mode, OutputMode::VirtualPad);
    assert!((imported_profile.deadzone - 0.35).abs() < 0.001);
    assert_eq!(repo::collection_ids_for_game(&target, target_id).unwrap().len(), 1);

    // Never deletes: the extra game and its favorite stay.
    let extra_entry = repo::get_game(&target, extra_id).unwrap().unwrap();
    assert!(extra_entry.prefs.favorite);

    // Importing the same data again does not duplicate collections or profiles.
    let again = repo::import_user_data(&target, &json).unwrap();
    assert_eq!(again.profiles_added, 0);
    assert_eq!(again.collections_added, 0);
    assert_eq!(repo::list_collections(&target).unwrap().len(), 1);

    // A bad file is refused with a clear error.
    assert!(repo::import_user_data(&target, "not json").is_err());
}

#[cfg(windows)]
#[test]
fn launch_passes_the_working_directory_to_the_child() {
    let root = std::env::temp_dir().join(format!("ezf-workdir-{}", ezf_core::now_unix()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let conn = db::open_in_memory().unwrap();
    let mut game = Game::new(Source::Manual, "manual:workdir", "Work Dir Game");
    game.exe_path = Some("cmd.exe".into());
    let id = repo::upsert_game(&conn, &game).unwrap();
    game.id = id;
    let options = LaunchOptions {
        game_id: id,
        args: "/C cd > where.txt".into(),
        work_dir: root.to_string_lossy().to_string(),
        run_as_admin: false,
    };
    launch::launch_with_options(&conn, &game, Some(&options), 123).unwrap();
    let output = root.join("where.txt");
    let mut text = String::new();
    for _ in 0..100 {
        if let Ok(read) = std::fs::read_to_string(&output) {
            text = read;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let want = std::fs::canonicalize(&root).unwrap();
    let got = text.trim().trim_matches('"');
    assert!(
        !got.is_empty(),
        "child did not write its working directory"
    );
    let got_canon = std::fs::canonicalize(got).unwrap_or_else(|_| std::path::PathBuf::from(got));
    assert_eq!(got_canon, want);
    let _ = std::fs::remove_dir_all(&root);
}
