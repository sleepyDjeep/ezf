//! Launch tests. Nothing here starts a real game.

use ezf_core::db;
use ezf_core::launch::{self, LaunchRequest};
use ezf_core::model::{Game, Source};
use ezf_core::repo;

#[test]
fn resolves_store_uris_and_direct_exes() {
    let steam = Game::new(Source::Steam, "620", "Portal 2");
    assert_eq!(
        launch::resolve(&steam).unwrap(),
        LaunchRequest::Uri("steam://rungameid/620".into())
    );

    let epic = Game::new(Source::Epic, "Control", "Control");
    assert_eq!(
        launch::resolve(&epic).unwrap(),
        LaunchRequest::Uri("com.epicgames.launcher://apps/Control?action=launch&silent=true".into())
    );

    let mut gog = Game::new(Source::Gog, "1207658924", "Witcher 3");
    gog.launch_target =
        Some("\"C:\\GOG Games\\Witcher\\witcher3.exe\" --windowed".into());
    assert_eq!(
        launch::resolve(&gog).unwrap(),
        LaunchRequest::Program {
            program: "C:\\GOG Games\\Witcher\\witcher3.exe".into(),
            args: vec!["--windowed".into()],
            work_dir: None,
            run_as_admin: false,
        }
    );

    let mut loose = Game::new(Source::Loose, "path:x", "My Game");
    loose.launch_target = Some("C:\\Games\\My Game\\MyGame.exe".into());
    assert_eq!(
        launch::resolve(&loose).unwrap(),
        LaunchRequest::Program {
            program: "C:\\Games\\My Game\\MyGame.exe".into(),
            args: vec![],
            work_dir: None,
            run_as_admin: false,
        }
    );

    // exe_path is used when launch_target is empty.
    let mut manual = Game::new(Source::Manual, "path:y", "Manual Game");
    manual.exe_path = Some("D:\\Games\\manual.exe".into());
    assert_eq!(
        launch::resolve(&manual).unwrap(),
        LaunchRequest::Program {
            program: "D:\\Games\\manual.exe".into(),
            args: vec![],
            work_dir: None,
            run_as_admin: false,
        }
    );

    // No target at all gives a clear error.
    let bare = Game::new(Source::Loose, "path:z", "No Target");
    let err = launch::resolve(&bare).unwrap_err().to_string();
    assert!(err.contains("no start target"), "unexpected error: {err}");
}

#[test]
fn failed_launch_does_not_record() {
    let conn = db::open_in_memory().unwrap();
    let mut game = Game::new(Source::Loose, "path:missing", "Missing");
    game.launch_target = Some(
        std::env::temp_dir()
            .join("ezf-does-not-exist-12345.exe")
            .to_string_lossy()
            .to_string(),
    );
    let id = repo::upsert_game(&conn, &game).unwrap();
    game.id = id;

    let result = launch::launch(&conn, &game, 123);
    assert!(result.is_err());
    let entry = repo::get_game(&conn, id).unwrap().unwrap();
    assert_eq!(entry.game.launch_count, 0);
    assert_eq!(entry.game.last_launched_at, None);
}

#[cfg(windows)]
#[test]
fn launch_records_after_start() {
    let conn = db::open_in_memory().unwrap();
    let mut game = Game::new(Source::Loose, "path:cmd", "Cmd");
    game.launch_target = Some("\"cmd.exe\" /C exit 0".into());
    let id = repo::upsert_game(&conn, &game).unwrap();
    game.id = id;

    launch::launch(&conn, &game, 456).unwrap();
    let entry = repo::get_game(&conn, id).unwrap().unwrap();
    assert_eq!(entry.game.launch_count, 1);
    assert_eq!(entry.game.last_launched_at, Some(456));
}
