//! SQLite open and schema migrations.
//!
//! Migrations are a fixed list of SQL batches. Each batch runs once, in order,
//! and its number is recorded in `schema_migrations`.

use crate::{now_unix, Result};
use rusqlite::{params, Connection};
use std::path::Path;

/// Schema migrations, oldest first. Never edit a batch that has shipped: add a
/// new batch at the end instead.
pub const MIGRATIONS: &[&str] = &[
    // v1: initial schema (design 8.2).
    r#"
    CREATE TABLE metadata (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        title TEXT NOT NULL,
        summary TEXT,
        genres TEXT NOT NULL DEFAULT '[]',
        publishers TEXT NOT NULL DEFAULT '[]',
        developers TEXT NOT NULL DEFAULT '[]',
        release_date TEXT,
        cover_url TEXT,
        header_url TEXT,
        background_url TEXT,
        player_current INTEGER,
        player_peak INTEGER,
        player_source TEXT,
        players_fetched_at INTEGER,
        matched_via TEXT,
        match_confidence REAL,
        fetched_at INTEGER NOT NULL DEFAULT 0,
        rating_count INTEGER
    );

    CREATE TABLE games (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        title TEXT NOT NULL,
        source TEXT NOT NULL,
        source_id TEXT NOT NULL,
        install_dir TEXT,
        exe_path TEXT,
        launch_target TEXT,
        drive TEXT,
        size_bytes INTEGER,
        added_at INTEGER NOT NULL,
        last_launched_at INTEGER,
        launch_count INTEGER NOT NULL DEFAULT 0,
        hidden INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)),
        missing INTEGER NOT NULL DEFAULT 0 CHECK (missing IN (0, 1)),
        metadata_id INTEGER REFERENCES metadata(id) ON DELETE SET NULL,
        UNIQUE (source, source_id)
    );
    CREATE INDEX idx_games_metadata_id ON games(metadata_id);

    CREATE TABLE user_prefs (
        game_id INTEGER PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
        interest INTEGER NOT NULL DEFAULT 0 CHECK (interest BETWEEN 0 AND 5),
        custom_cover TEXT,
        custom_background TEXT
    );

    CREATE TABLE settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );

    CREATE TABLE dismissed_paths (
        path TEXT PRIMARY KEY,
        dismissed_at INTEGER NOT NULL
    );
    "#,
    // v2: loose-install candidates waiting for review.
    r#"
    CREATE TABLE loose_candidates (
        path TEXT PRIMARY KEY,
        exe_name TEXT NOT NULL,
        folder TEXT NOT NULL,
        title TEXT NOT NULL,
        first_seen_at INTEGER NOT NULL
    );
    "#,
    // v3: metadata work flags on games.
    r#"
    ALTER TABLE games ADD COLUMN needs_metadata INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE games ADD COLUMN refresh_requested INTEGER NOT NULL DEFAULT 0;
    "#,
    // v4: favorites in user prefs.
    r#"
    ALTER TABLE user_prefs ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1));
    "#,
    // v5: controller bridge profiles and per-game bridge choices.
    r#"
    CREATE TABLE bridge_profiles (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL UNIQUE,
        builtin INTEGER NOT NULL DEFAULT 0 CHECK (builtin IN (0, 1)),
        bindings TEXT NOT NULL
    );
    ALTER TABLE user_prefs ADD COLUMN bridge_profile_id INTEGER
        REFERENCES bridge_profiles(id) ON DELETE SET NULL;
    ALTER TABLE user_prefs ADD COLUMN bridge_mode TEXT NOT NULL DEFAULT 'default'
        CHECK (bridge_mode IN ('default', 'on', 'off'));
    INSERT INTO bridge_profiles (name, builtin, bindings) VALUES (
        'Keyboard and mouse', 1,
        '[{"pad":"A","out":"Space"},{"pad":"B","out":"LShift"},{"pad":"X","out":"E"},{"pad":"Y","out":"R"},{"pad":"LB","out":"Q"},{"pad":"RB","out":"F"},{"pad":"Back","out":"Tab"},{"pad":"Start","out":"Escape"},{"pad":"LStickUp","out":"W"},{"pad":"LStickDown","out":"S"},{"pad":"LStickLeft","out":"A"},{"pad":"LStickRight","out":"D"},{"pad":"DpadUp","out":"Up"},{"pad":"DpadDown","out":"Down"},{"pad":"DpadLeft","out":"Left"},{"pad":"DpadRight","out":"Right"},{"pad":"LT","out":"right_mouse"},{"pad":"RT","out":"left_mouse"},{"pad":"RStickUp","out":"mouse_look"},{"pad":"RStickDown","out":"mouse_look"},{"pad":"RStickLeft","out":"mouse_look"},{"pad":"RStickRight","out":"mouse_look"}]'
    );
    "#,
    // v6: play sessions and total play time on games.
    r#"
    CREATE TABLE play_sessions (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        started_at INTEGER NOT NULL,
        ended_at INTEGER,
        duration_secs INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX idx_play_sessions_game ON play_sessions(game_id);
    ALTER TABLE games ADD COLUMN playtime_secs INTEGER NOT NULL DEFAULT 0;
    "#,
    // v7: user collections and their games.
    r#"
    CREATE TABLE collections (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL UNIQUE,
        created_at INTEGER NOT NULL
    );
    CREATE TABLE collection_games (
        collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
        game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        added_at INTEGER NOT NULL,
        PRIMARY KEY (collection_id, game_id)
    );
    CREATE INDEX idx_collection_games_game ON collection_games(game_id);
    "#,
    // v8: per-game launch options.
    r#"
    CREATE TABLE launch_options (
        game_id INTEGER PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
        args TEXT NOT NULL DEFAULT '',
        work_dir TEXT NOT NULL DEFAULT '',
        run_as_admin INTEGER NOT NULL DEFAULT 0 CHECK (run_as_admin IN (0, 1))
    );
    "#,
    // v9: metadata artworks and IGDB rating, plus bridge output mode and
    // virtual pad tuning on profiles.
    r#"
    ALTER TABLE metadata ADD COLUMN artworks TEXT NOT NULL DEFAULT '[]';
    ALTER TABLE metadata ADD COLUMN rating REAL;
    ALTER TABLE bridge_profiles ADD COLUMN output_mode TEXT NOT NULL DEFAULT 'keyboard_mouse'
        CHECK (output_mode IN ('keyboard_mouse', 'virtual_pad'));
    ALTER TABLE bridge_profiles ADD COLUMN deadzone REAL NOT NULL DEFAULT 0.25;
    ALTER TABLE bridge_profiles ADD COLUMN sensitivity REAL NOT NULL DEFAULT 1.0;
    "#,
    // v10: game status and notes, plus user tags.
    r#"
    ALTER TABLE user_prefs ADD COLUMN status TEXT NOT NULL DEFAULT 'none'
        CHECK (status IN ('none','backlog','playing','finished','on_hold','dropped'));
    ALTER TABLE user_prefs ADD COLUMN notes TEXT NOT NULL DEFAULT '';
    CREATE TABLE tags (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL UNIQUE COLLATE NOCASE,
        created_at INTEGER NOT NULL
    );
    CREATE TABLE game_tags (
        tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
        game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        PRIMARY KEY (tag_id, game_id)
    );
    CREATE INDEX idx_game_tags_game ON game_tags(game_id);
    "#,
    // v11: IGDB series on metadata and smart collection rules on collections.
    r#"
    ALTER TABLE metadata ADD COLUMN series TEXT;
    ALTER TABLE collections ADD COLUMN rules TEXT;
    "#,
    // v12: IGDB trailer link on metadata.
    r#"
    ALTER TABLE metadata ADD COLUMN video_url TEXT;
    "#,
];

/// Open the database at `path`, create the parent folder, and run migrations.
pub fn open(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    // Back up an existing database once before a migration changes it.
    if path.is_file() {
        let current = schema_version_optional(&conn)?;
        if current > 0 && current < MIGRATIONS.len() as i64 {
            if let Some(parent) = path.parent() {
                let backups = parent.join("backups");
                if let Err(e) = crate::repo::auto_backup_before_migration(&conn, &backups, current) {
                    eprintln!("EZF: could not back up the database before migration: {e}");
                }
            }
        }
    }
    migrate(&conn)?;
    Ok(conn)
}

/// Open a temporary in-memory database with migrations applied (for tests).
pub fn open_in_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    prepare(&conn)?;
    Ok(conn)
}

fn prepare(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrate(conn)?;
    Ok(())
}

fn schema_version_optional(conn: &Connection) -> Result<i64> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
        [],
        |row| row.get(0),
    )?;
    if exists == 0 {
        return Ok(0);
    }
    schema_version(conn)
}

/// Apply any migrations that are not applied yet. Safe to call on every open.
pub fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );",
    )?;
    let current = schema_version(conn)?;
    for (index, sql) in MIGRATIONS.iter().enumerate() {
        let version = (index + 1) as i64;
        if version <= current {
            continue;
        }
        conn.execute_batch("BEGIN")?;
        let result = (|| -> Result<()> {
            conn.execute_batch(sql)?;
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![version, now_unix()],
            )?;
            Ok(())
        })();
        match result {
            Ok(()) => conn.execute_batch("COMMIT")?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(e);
            }
        }
    }
    Ok(())
}

/// Highest applied migration number, or 0 for a new database.
pub fn schema_version(conn: &Connection) -> Result<i64> {
    let version: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_set_schema_version() {
        let conn = open_in_memory().unwrap();
        assert_eq!(schema_version(&conn).unwrap(), MIGRATIONS.len() as i64);
    }

    #[test]
    fn migrate_twice_is_a_no_op() {
        let conn = open_in_memory().unwrap();
        let before: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        migrate(&conn).unwrap();
        let after: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(before, MIGRATIONS.len() as i64);
        assert_eq!(before, after);
    }

    #[test]
    fn seeded_bridge_profile_matches_builtin_bindings() {
        use crate::model::{BridgeProfile, decode_bindings};
        let conn = open_in_memory().unwrap();
        let (name, builtin, raw): (String, i64, String) = conn
            .query_row(
                "SELECT name, builtin, bindings FROM bridge_profiles",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(name, "Keyboard and mouse");
        assert_eq!(builtin, 1);
        assert_eq!(decode_bindings(&raw), BridgeProfile::builtin_bindings());
    }

    #[test]
    fn upgrade_from_v4_keeps_data_and_adds_profiles_and_playtime() {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at INTEGER NOT NULL
            );",
        )
        .unwrap();
        for (index, sql) in MIGRATIONS.iter().take(4).enumerate() {
            conn.execute_batch(sql).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![(index + 1) as i64, 1],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO games (title, source, source_id, added_at) VALUES ('Old Game', 'Steam', '1', 5)",
            [],
        )
        .unwrap();
        let gid = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO user_prefs (game_id, interest, favorite) VALUES (?1, 4, 1)",
            params![gid],
        )
        .unwrap();

        migrate(&conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), MIGRATIONS.len() as i64);

        // Old prefs stay; new bridge fields get their defaults.
        let (interest, favorite, profile, mode): (i64, i64, Option<i64>, String) = conn
            .query_row(
                "SELECT interest, favorite, bridge_profile_id, bridge_mode FROM user_prefs WHERE game_id = ?1",
                params![gid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!((interest, favorite, profile), (4, 1, None));
        assert_eq!(mode, "default");

        let playtime: i64 = conn
            .query_row("SELECT playtime_secs FROM games WHERE id = ?1", params![gid], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(playtime, 0);
        let profiles: i64 = conn
            .query_row("SELECT COUNT(*) FROM bridge_profiles", [], |r| r.get(0))
            .unwrap();
        assert_eq!(profiles, 1);

        // New sessions link to the old game and go away with it.
        conn.execute(
            "INSERT INTO play_sessions (game_id, started_at) VALUES (?1, 10)",
            params![gid],
        )
        .unwrap();
        let sid = conn.last_insert_rowid();
        conn.execute("DELETE FROM games WHERE id = ?1", params![gid])
            .unwrap();
        let left: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM play_sessions WHERE id = ?1",
                params![sid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0, "sessions go with the game");
    }

    #[test]
    fn migration_v10_adds_status_notes_and_tags() {
        let conn = open_in_memory().unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 12);
        assert_eq!(MIGRATIONS.len(), 12);
        conn.execute(
            "INSERT INTO games (title, source, source_id, added_at) VALUES ('Fresh', 'Steam', '1', 5)",
            [],
        )
        .unwrap();
        let gid = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO user_prefs (game_id) VALUES (?1)",
            params![gid],
        )
        .unwrap();
        let (status, notes): (String, String) = conn
            .query_row(
                "SELECT status, notes FROM user_prefs WHERE game_id = ?1",
                params![gid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(status, "none");
        assert_eq!(notes, "");

        // Tags and their links exist, with case-insensitive unique names.
        conn.execute(
            "INSERT INTO tags (name, created_at) VALUES ('RPG', 1)",
            [],
        )
        .unwrap();
        let tid = conn.last_insert_rowid();
        assert!(conn
            .execute("INSERT INTO tags (name, created_at) VALUES ('rpg', 1)", [])
            .is_err());
        conn.execute(
            "INSERT INTO game_tags (tag_id, game_id) VALUES (?1, ?2)",
            params![tid, gid],
        )
        .unwrap();
        // Deleting the tag removes its link and keeps the game.
        conn.execute("DELETE FROM tags WHERE id = ?1", params![tid])
            .unwrap();
        let links: i64 = conn
            .query_row("SELECT COUNT(*) FROM game_tags", [], |r| r.get(0))
            .unwrap();
        assert_eq!(links, 0);
        let games: i64 = conn
            .query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0))
            .unwrap();
        assert_eq!(games, 1);
    }

    #[test]
    fn upgrade_from_v9_keeps_prefs_and_starts_with_no_status() {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at INTEGER NOT NULL
            );",
        )
        .unwrap();
        for (index, sql) in MIGRATIONS.iter().take(9).enumerate() {
            conn.execute_batch(sql).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![(index + 1) as i64, 1],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO games (title, source, source_id, added_at) VALUES ('Old Game', 'GOG', '1', 5)",
            [],
        )
        .unwrap();
        let gid = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO user_prefs (game_id, interest, favorite) VALUES (?1, 4, 1)",
            params![gid],
        )
        .unwrap();

        migrate(&conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 12);
        let (interest, favorite, status, notes): (i64, i64, String, String) = conn
            .query_row(
                "SELECT interest, favorite, status, notes FROM user_prefs WHERE game_id = ?1",
                params![gid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!((interest, favorite), (4, 1));
        assert_eq!(status, "none");
        assert_eq!(notes, "");
    }

    #[test]
    fn upgrade_from_v10_adds_series_and_smart_rules() {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at INTEGER NOT NULL
            );",
        )
        .unwrap();
        for (index, sql) in MIGRATIONS.iter().take(10).enumerate() {
            conn.execute_batch(sql).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![(index + 1) as i64, 1],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO metadata (title) VALUES ('Old Meta')",
            [],
        )
        .unwrap();
        let mid = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO collections (name, created_at) VALUES ('Old Shelf', 5)",
            [],
        )
        .unwrap();

        migrate(&conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 12);
        let series: Option<String> = conn
            .query_row("SELECT series FROM metadata WHERE id = ?1", params![mid], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(series, None, "old metadata has no series");
        let rules: Option<String> = conn
            .query_row("SELECT rules FROM collections WHERE name = 'Old Shelf'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(rules, None, "old collections stay manual");
    }

    #[test]
    fn foreign_keys_are_on() {
        let conn = open_in_memory().unwrap();
        let on: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(on, 1);
    }

    #[test]
    fn open_creates_parent_folder() {
        let root = std::env::temp_dir().join(format!("ezf-test-db-{}", now_unix()));
        let _ = std::fs::remove_dir_all(&root);
        let path = root.join("nested").join("ezf.db");
        let conn = open(&path).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), MIGRATIONS.len() as i64);
        drop(conn);
        assert!(path.is_file());
        let _ = std::fs::remove_dir_all(&root);
    }
}
