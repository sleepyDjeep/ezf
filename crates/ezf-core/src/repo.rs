//! Repository functions: games, metadata, user prefs, dismissed paths.
//!
//! Game identity is `(source, source_id)`. A rescan upserts by identity, so
//! the database id stays the same and prefs are never dropped.

use crate::filter::GameFilter;
use crate::model::*;
use crate::{now_unix, Error, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};

const GAME_COLS: &str = "g.id, g.title, g.source, g.source_id, g.install_dir, g.exe_path, \
    g.launch_target, g.drive, g.size_bytes, g.added_at, g.last_launched_at, g.launch_count, \
    g.hidden, g.missing, g.metadata_id, g.playtime_secs";
const GAME_FIELDS: usize = 16;

const META_COLS: &str = "m.id, m.title, m.summary, m.genres, m.publishers, m.developers, \
    m.release_date, m.cover_url, m.header_url, m.background_url, m.player_current, m.player_peak, \
    m.player_source, m.players_fetched_at, m.matched_via, m.match_confidence, m.fetched_at, \
    m.rating_count, m.artworks, m.rating, m.series, m.video_url";
const META_FIELDS: usize = 22;

fn text_list(row: &Row, idx: usize) -> rusqlite::Result<Vec<String>> {
    let raw: String = row.get(idx)?;
    Ok(serde_json::from_str(&raw).unwrap_or_default())
}

fn bool_col(row: &Row, idx: usize) -> rusqlite::Result<bool> {
    Ok(row.get::<_, i64>(idx)? != 0)
}

fn game_from_row(row: &Row, base: usize) -> rusqlite::Result<Game> {
    let source_raw: String = row.get(base + 2)?;
    let source = Source::parse(&source_raw).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            base + 2,
            rusqlite::types::Type::Text,
            format!("unknown source: {source_raw}").into(),
        )
    })?;
    Ok(Game {
        id: row.get(base)?,
        title: row.get(base + 1)?,
        source,
        source_id: row.get(base + 3)?,
        install_dir: row.get(base + 4)?,
        exe_path: row.get(base + 5)?,
        launch_target: row.get(base + 6)?,
        drive: row.get(base + 7)?,
        size_bytes: row.get(base + 8)?,
        added_at: row.get(base + 9)?,
        last_launched_at: row.get(base + 10)?,
        launch_count: row.get(base + 11)?,
        hidden: bool_col(row, base + 12)?,
        missing: bool_col(row, base + 13)?,
        metadata_id: row.get(base + 14)?,
        playtime_secs: row.get(base + 15)?,
    })
}

fn metadata_from_row(row: &Row, base: usize) -> rusqlite::Result<Metadata> {
    let matched_raw: Option<String> = row.get(base + 14)?;
    Ok(Metadata {
        id: row.get(base)?,
        title: row.get(base + 1)?,
        summary: row.get(base + 2)?,
        genres: text_list(row, base + 3)?,
        publishers: text_list(row, base + 4)?,
        developers: text_list(row, base + 5)?,
        release_date: row.get(base + 6)?,
        cover_url: row.get(base + 7)?,
        header_url: row.get(base + 8)?,
        background_url: row.get(base + 9)?,
        player_current: row.get(base + 10)?,
        player_peak: row.get(base + 11)?,
        player_source: row.get(base + 12)?,
        players_fetched_at: row.get(base + 13)?,
        matched_via: matched_raw.as_deref().and_then(MatchVia::parse),
        match_confidence: row.get(base + 15)?,
        fetched_at: row.get(base + 16)?,
        rating_count: row.get(base + 17)?,
        artworks: text_list(row, base + 18)?,
        rating: row.get(base + 19)?,
        series: row.get(base + 20)?,
        video_url: row.get(base + 21)?,
    })
}

fn entry_from_row(row: &Row) -> rusqlite::Result<GameEntry> {
    let game = game_from_row(row, 0)?;
    let metadata = if row.get::<_, Option<i64>>(GAME_FIELDS)?.is_some() {
        Some(metadata_from_row(row, GAME_FIELDS)?)
    } else {
        None
    };
    let p = GAME_FIELDS + META_FIELDS;
    let prefs = UserPrefs {
        game_id: row.get::<_, Option<i64>>(p)?.unwrap_or(game.id),
        interest: row
            .get::<_, Option<i64>>(p + 1)?
            .unwrap_or(0)
            .clamp(0, 5) as u8,
        custom_cover: row.get(p + 2)?,
        custom_background: row.get(p + 3)?,
        favorite: row.get::<_, Option<i64>>(p + 4)?.unwrap_or(0) != 0,
        bridge_profile_id: row.get(p + 5)?,
        bridge_mode: row
            .get::<_, Option<String>>(p + 6)?
            .as_deref()
            .and_then(BridgeMode::parse)
            .unwrap_or(BridgeMode::Default),
        status: row
            .get::<_, Option<String>>(p + 7)?
            .as_deref()
            .and_then(GameStatus::parse)
            .unwrap_or(GameStatus::None),
        notes: row.get::<_, Option<String>>(p + 8)?.unwrap_or_default(),
    };
    let opts_at = p + 9;
    let launch_options = LaunchOptions {
        game_id: game.id,
        args: row.get::<_, Option<String>>(opts_at)?.unwrap_or_default(),
        work_dir: row.get::<_, Option<String>>(opts_at + 1)?.unwrap_or_default(),
        run_as_admin: row.get::<_, Option<i64>>(opts_at + 2)?.unwrap_or(0) != 0,
    };
    Ok(GameEntry {
        game,
        metadata,
        prefs,
        launch_options,
    })
}

/// Upsert a game by identity `(source, source_id)`. Keeps the row id, added
/// time, prefs, hidden flag, launch stats, and metadata link. Clears `missing`.
/// Returns the row id.
pub fn upsert_game(conn: &Connection, game: &Game) -> Result<i64> {
    let added_at = if game.added_at > 0 { game.added_at } else { now_unix() };
    conn.execute(
        "INSERT INTO games (title, source, source_id, install_dir, exe_path, launch_target, \
            drive, size_bytes, added_at, hidden)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(source, source_id) DO UPDATE SET
            title = excluded.title,
            install_dir = excluded.install_dir,
            exe_path = excluded.exe_path,
            launch_target = excluded.launch_target,
            drive = excluded.drive,
            size_bytes = excluded.size_bytes,
            missing = 0",
        params![
            game.title,
            game.source.as_str(),
            game.source_id,
            game.install_dir,
            game.exe_path,
            game.launch_target,
            game.drive,
            game.size_bytes,
            added_at,
            game.hidden as i64,
        ],
    )?;
    let id: i64 = conn.query_row(
        "SELECT id FROM games WHERE source = ?1 AND source_id = ?2",
        params![game.source.as_str(), game.source_id],
        |row| row.get(0),
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO user_prefs (game_id) VALUES (?1)",
        params![id],
    )?;
    Ok(id)
}

/// Row id of a game by identity, if it exists.
pub fn find_game(conn: &Connection, source: Source, source_id: &str) -> Result<Option<i64>> {
    let mut stmt = conn.prepare("SELECT id FROM games WHERE source = ?1 AND source_id = ?2")?;
    let mut rows = stmt.query(params![source.as_str(), source_id])?;
    match rows.next()? {
        Some(row) => Ok(Some(row.get(0)?)),
        None => Ok(None),
    }
}

/// All games with metadata and prefs, sorted by title (case-insensitive).
pub fn list_games(conn: &Connection) -> Result<Vec<GameEntry>> {
    let sql = format!(
        "SELECT {GAME_COLS}, {META_COLS}, p.game_id, p.interest, p.custom_cover, \
            p.custom_background, p.favorite, p.bridge_profile_id, p.bridge_mode, \
            p.status, p.notes, lo.args, lo.work_dir, lo.run_as_admin
         FROM games g
         LEFT JOIN metadata m ON m.id = g.metadata_id
         LEFT JOIN user_prefs p ON p.game_id = g.id
         LEFT JOIN launch_options lo ON lo.game_id = g.id
         ORDER BY g.title COLLATE NOCASE, g.id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], entry_from_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// One game with metadata and prefs.
pub fn get_game(conn: &Connection, game_id: i64) -> Result<Option<GameEntry>> {
    let sql = format!(
        "SELECT {GAME_COLS}, {META_COLS}, p.game_id, p.interest, p.custom_cover, \
            p.custom_background, p.favorite, p.bridge_profile_id, p.bridge_mode, \
            p.status, p.notes, lo.args, lo.work_dir, lo.run_as_admin
         FROM games g
         LEFT JOIN metadata m ON m.id = g.metadata_id
         LEFT JOIN user_prefs p ON p.game_id = g.id
         LEFT JOIN launch_options lo ON lo.game_id = g.id
         WHERE g.id = ?1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(params![game_id])?;
    match rows.next()? {
        Some(row) => Ok(Some(entry_from_row(row)?)),
        None => Ok(None),
    }
}

/// Set hidden flag. Returns an error when the game does not exist.
pub fn set_hidden(conn: &Connection, game_id: i64, hidden: bool) -> Result<()> {
    let changed = conn.execute(
        "UPDATE games SET hidden = ?1 WHERE id = ?2",
        params![hidden as i64, game_id],
    )?;
    if changed == 0 {
        return Err(Error::Invalid(format!("unknown game id {game_id}")));
    }
    Ok(())
}

/// Set missing flag. Missing games stay in the library; they are not deleted.
pub fn set_missing(conn: &Connection, game_id: i64, missing: bool) -> Result<()> {
    let changed = conn.execute(
        "UPDATE games SET missing = ?1 WHERE id = ?2",
        params![missing as i64, game_id],
    )?;
    if changed == 0 {
        return Err(Error::Invalid(format!("unknown game id {game_id}")));
    }
    Ok(())
}

/// Mark every game of `source` as missing when its id is not in `seen_ids`.
/// Used by a store scan after a full read of that store. Returns how many
/// games were marked.
pub fn mark_source_missing_except(
    conn: &Connection,
    source: Source,
    seen_ids: &[i64],
) -> Result<usize> {
    let mut stmt = conn.prepare("SELECT id FROM games WHERE source = ?1")?;
    let ids: Vec<i64> = stmt
        .query_map(params![source.as_str()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut marked = 0;
    for id in ids {
        if !seen_ids.contains(&id) {
            conn.execute("UPDATE games SET missing = 1 WHERE id = ?1", params![id])?;
            marked += 1;
        }
    }
    Ok(marked)
}

/// Record one launch: add 1 to the count and set the last launch time.
pub fn record_launch(conn: &Connection, game_id: i64, at: i64) -> Result<()> {
    let changed = conn.execute(
        "UPDATE games SET launch_count = launch_count + 1, last_launched_at = ?1 WHERE id = ?2",
        params![at, game_id],
    )?;
    if changed == 0 {
        return Err(Error::Invalid(format!("unknown game id {game_id}")));
    }
    Ok(())
}

fn check_interest(interest: u8) -> Result<()> {
    if interest > 5 {
        return Err(Error::Invalid(format!(
            "interest must be 0..=5, got {interest}"
        )));
    }
    Ok(())
}

/// Read prefs for a game. Returns defaults when no row exists yet.
pub fn get_prefs(conn: &Connection, game_id: i64) -> Result<UserPrefs> {
    let mut stmt = conn.prepare(
        "SELECT interest, custom_cover, custom_background, favorite, bridge_profile_id, \
            bridge_mode, status, notes FROM user_prefs WHERE game_id = ?1",
    )?;
    let mut rows = stmt.query(params![game_id])?;
    match rows.next()? {
        Some(row) => Ok(UserPrefs {
            game_id,
            interest: row.get::<_, i64>(0)?.clamp(0, 5) as u8,
            custom_cover: row.get(1)?,
            custom_background: row.get(2)?,
            favorite: row.get::<_, i64>(3)? != 0,
            bridge_profile_id: row.get(4)?,
            bridge_mode: row
                .get::<_, Option<String>>(5)?
                .as_deref()
                .and_then(BridgeMode::parse)
                .unwrap_or(BridgeMode::Default),
            status: row
                .get::<_, Option<String>>(6)?
                .as_deref()
                .and_then(GameStatus::parse)
                .unwrap_or(GameStatus::None),
            notes: row.get::<_, Option<String>>(7)?.unwrap_or_default(),
        }),
        None => Ok(UserPrefs::default_for(game_id)),
    }
}

/// Write all prefs for a game (interest, custom art, favorite, bridge,
/// status, notes).
pub fn set_prefs(conn: &Connection, prefs: &UserPrefs) -> Result<()> {
    check_interest(prefs.interest)?;
    conn.execute(
        "INSERT INTO user_prefs (game_id, interest, custom_cover, custom_background, favorite, \
            bridge_profile_id, bridge_mode, status, notes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(game_id) DO UPDATE SET
            interest = excluded.interest,
            custom_cover = excluded.custom_cover,
            custom_background = excluded.custom_background,
            favorite = excluded.favorite,
            bridge_profile_id = excluded.bridge_profile_id,
            bridge_mode = excluded.bridge_mode,
            status = excluded.status,
            notes = excluded.notes",
        params![
            prefs.game_id,
            prefs.interest as i64,
            prefs.custom_cover,
            prefs.custom_background,
            prefs.favorite as i64,
            prefs.bridge_profile_id,
            prefs.bridge_mode.as_str(),
            prefs.status.as_str(),
            prefs.notes
        ],
    )?;
    Ok(())
}

/// Set the status of a game. Creates the prefs row when it is missing.
pub fn set_status(conn: &Connection, game_id: i64, status: GameStatus) -> Result<()> {
    conn.execute(
        "INSERT INTO user_prefs (game_id, status) VALUES (?1, ?2)
         ON CONFLICT(game_id) DO UPDATE SET status = excluded.status",
        params![game_id, status.as_str()],
    )?;
    Ok(())
}

/// Longest notes text, in characters.
pub const MAX_NOTES_CHARS: usize = 500;

/// Set the notes of a game. Text is trimmed at the ends and limited to 500
/// characters.
pub fn set_notes(conn: &Connection, game_id: i64, notes: &str) -> Result<()> {
    let trimmed = notes.trim();
    if trimmed.chars().count() > MAX_NOTES_CHARS {
        return Err(Error::Invalid(format!(
            "notes are limited to {MAX_NOTES_CHARS} characters"
        )));
    }
    conn.execute(
        "INSERT INTO user_prefs (game_id, notes) VALUES (?1, ?2)
         ON CONFLICT(game_id) DO UPDATE SET notes = excluded.notes",
        params![game_id, trimmed],
    )?;
    Ok(())
}

/// Move a game to Playing when it starts and has no status or is Backlog.
/// Never changes any other status. Creates the prefs row when it is missing.
pub fn promote_status_on_launch(conn: &Connection, game_id: i64) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO user_prefs (game_id) VALUES (?1)",
        params![game_id],
    )?;
    conn.execute(
        "UPDATE user_prefs SET status = 'playing'
         WHERE game_id = ?1 AND status IN ('none', 'backlog')",
        params![game_id],
    )?;
    Ok(())
}

/// Set the favorite flag. Keeps stars and custom art.
pub fn set_favorite(conn: &Connection, game_id: i64, favorite: bool) -> Result<()> {
    conn.execute(
        "INSERT INTO user_prefs (game_id, favorite) VALUES (?1, ?2)
         ON CONFLICT(game_id) DO UPDATE SET favorite = excluded.favorite",
        params![game_id, favorite as i64],
    )?;
    Ok(())
}

/// Set the interest stars (0 = unrated, 5 = top). Keeps custom art.
pub fn set_interest(conn: &Connection, game_id: i64, interest: u8) -> Result<()> {
    check_interest(interest)?;
    conn.execute(
        "INSERT INTO user_prefs (game_id, interest) VALUES (?1, ?2)
         ON CONFLICT(game_id) DO UPDATE SET interest = excluded.interest",
        params![game_id, interest as i64],
    )?;
    Ok(())
}

/// Set custom cover and background paths. `None` clears the path.
/// Keeps interest.
pub fn set_custom_art(
    conn: &Connection,
    game_id: i64,
    custom_cover: Option<&str>,
    custom_background: Option<&str>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO user_prefs (game_id, custom_cover, custom_background)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(game_id) DO UPDATE SET
            custom_cover = excluded.custom_cover,
            custom_background = excluded.custom_background",
        params![game_id, custom_cover, custom_background],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Controller bridge profiles
// ---------------------------------------------------------------------------

fn profile_from_row(row: &Row) -> rusqlite::Result<BridgeProfile> {
    let raw: String = row.get(3)?;
    let mode: String = row.get(4)?;
    Ok(BridgeProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        builtin: row.get::<_, i64>(2)? != 0,
        bindings: decode_bindings(&raw),
        output_mode: OutputMode::parse(&mode).unwrap_or(OutputMode::KeyboardMouse),
        deadzone: row.get::<_, f64>(5)? as f32,
        sensitivity: row.get::<_, f64>(6)? as f32,
    })
}

/// All bridge profiles: the built-in one first, then custom ones by name.
pub fn list_bridge_profiles(conn: &Connection) -> Result<Vec<BridgeProfile>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, builtin, bindings, output_mode, deadzone, sensitivity \
         FROM bridge_profiles ORDER BY builtin DESC, name COLLATE NOCASE, id",
    )?;
    let rows = stmt.query_map([], profile_from_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// One bridge profile by id.
pub fn get_bridge_profile(conn: &Connection, id: i64) -> Result<Option<BridgeProfile>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, builtin, bindings, output_mode, deadzone, sensitivity \
         FROM bridge_profiles WHERE id = ?1",
    )?;
    let mut rows = stmt.query(params![id])?;
    match rows.next()? {
        Some(row) => Ok(Some(profile_from_row(row)?)),
        None => Ok(None),
    }
}

fn check_profile_name(conn: &Connection, name: &str, except_id: i64) -> Result<()> {
    if name.trim().is_empty() {
        return Err(Error::Invalid("a profile needs a name".into()));
    }
    let taken: i64 = conn.query_row(
        "SELECT COUNT(*) FROM bridge_profiles WHERE name = ?1 COLLATE NOCASE AND id != ?2",
        params![name.trim(), except_id],
        |row| row.get(0),
    )?;
    if taken > 0 {
        return Err(Error::Invalid(format!(
            "a profile named '{}' already exists",
            name.trim()
        )));
    }
    Ok(())
}

/// Insert a new profile (`id == 0`) or update an existing custom one.
/// Returns the row id. The built-in profile cannot be changed.
pub fn save_bridge_profile(conn: &Connection, profile: &BridgeProfile) -> Result<i64> {
    let name = profile.name.trim();
    check_profile_name(conn, name, profile.id)?;
    let raw = encode_bindings(&profile.bindings);
    let deadzone = profile.deadzone.clamp(0.0, 0.9) as f64;
    let sensitivity = profile.sensitivity.clamp(0.1, 3.0) as f64;
    if profile.id == 0 {
        conn.execute(
            "INSERT INTO bridge_profiles (name, builtin, bindings, output_mode, deadzone, sensitivity) \
             VALUES (?1, 0, ?2, ?3, ?4, ?5)",
            params![name, raw, profile.output_mode.as_str(), deadzone, sensitivity],
        )?;
        return Ok(conn.last_insert_rowid());
    }
    let builtin: Option<i64> = conn
        .query_row(
            "SELECT builtin FROM bridge_profiles WHERE id = ?1",
            params![profile.id],
            |row| row.get(0),
        )
        .optional()?;
    match builtin {
        None => Err(Error::Invalid(format!("unknown bridge profile {}", profile.id))),
        Some(1) => Err(Error::Invalid(
            "the built-in profile cannot be changed. Duplicate it first.".into(),
        )),
        Some(_) => {
            conn.execute(
                "UPDATE bridge_profiles SET name = ?1, bindings = ?2, output_mode = ?3, \
                    deadzone = ?4, sensitivity = ?5 WHERE id = ?6",
                params![name, raw, profile.output_mode.as_str(), deadzone, sensitivity, profile.id],
            )?;
            Ok(profile.id)
        }
    }
}

/// Copy a profile under a new name. Returns the new row id.
pub fn duplicate_bridge_profile(conn: &Connection, id: i64, name: &str) -> Result<i64> {
    let Some(source) = get_bridge_profile(conn, id)? else {
        return Err(Error::Invalid(format!("unknown bridge profile {id}")));
    };
    let copy = BridgeProfile {
        id: 0,
        name: name.trim().to_string(),
        builtin: false,
        bindings: source.bindings,
        output_mode: source.output_mode,
        deadzone: source.deadzone,
        sensitivity: source.sensitivity,
    };
    save_bridge_profile(conn, &copy)
}

/// Delete a custom profile. Per-game choices fall back to the default
/// profile through `ON DELETE SET NULL`.
pub fn delete_bridge_profile(conn: &Connection, id: i64) -> Result<()> {
    let builtin: Option<i64> = conn
        .query_row(
            "SELECT builtin FROM bridge_profiles WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    match builtin {
        None => Err(Error::Invalid(format!("unknown bridge profile {id}"))),
        Some(1) => Err(Error::Invalid("the built-in profile cannot be deleted".into())),
        Some(_) => {
            conn.execute("DELETE FROM bridge_profiles WHERE id = ?1", params![id])?;
            Ok(())
        }
    }
}

/// Save the per-game bridge profile and mode. `profile_id = None` keeps the
/// default profile. Creates the prefs row when it is missing.
pub fn set_game_bridge(
    conn: &Connection,
    game_id: i64,
    profile_id: Option<i64>,
    mode: BridgeMode,
) -> Result<()> {
    conn.execute(
        "INSERT INTO user_prefs (game_id, bridge_profile_id, bridge_mode) VALUES (?1, ?2, ?3)
         ON CONFLICT(game_id) DO UPDATE SET
            bridge_profile_id = excluded.bridge_profile_id,
            bridge_mode = excluded.bridge_mode",
        params![game_id, profile_id, mode.as_str()],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Collections
// ---------------------------------------------------------------------------

/// Create a collection. Names are trimmed and must be unique (case does not
/// matter). Returns the new row id.
pub fn create_collection(conn: &Connection, name: &str, at: i64) -> Result<i64> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("a collection needs a name".into()));
    }
    let taken: i64 = conn.query_row(
        "SELECT COUNT(*) FROM collections WHERE name = ?1 COLLATE NOCASE",
        params![name],
        |row| row.get(0),
    )?;
    if taken > 0 {
        return Err(Error::Invalid(format!(
            "a collection named '{name}' already exists"
        )));
    }
    conn.execute(
        "INSERT INTO collections (name, created_at) VALUES (?1, ?2)",
        params![name, at],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Check a collection name for create (except_id 0) or rename. Returns the
/// trimmed name. Names are unique ignoring case across manual and smart
/// collections.
fn check_collection_name(conn: &Connection, name: &str, except_id: i64) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("a collection needs a name".into()));
    }
    let taken: i64 = conn.query_row(
        "SELECT COUNT(*) FROM collections WHERE name = ?1 COLLATE NOCASE AND id != ?2",
        params![name, except_id],
        |row| row.get(0),
    )?;
    if taken > 0 {
        return Err(Error::Invalid(format!(
            "a collection named '{name}' already exists"
        )));
    }
    Ok(name.to_string())
}

fn rules_json(rules: &GameFilter) -> Result<String> {
    serde_json::to_string(rules).map_err(|e| Error::Invalid(format!("could not store rules: {e}")))
}

/// Create a smart collection whose membership comes from `rules`. Names are
/// trimmed and unique ignoring case with manual collections. Rejects a filter
/// with no active rule.
pub fn create_smart_collection(
    conn: &Connection,
    name: &str,
    rules: &GameFilter,
    at: i64,
) -> Result<i64> {
    let name = check_collection_name(conn, name, 0)?;
    if !rules.is_active() {
        return Err(Error::Invalid(
            "a smart collection needs at least one rule".into(),
        ));
    }
    let raw = rules_json(rules)?;
    conn.execute(
        "INSERT INTO collections (name, created_at, rules) VALUES (?1, ?2, ?3)",
        params![name, at, raw],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Replace the rules of a collection. Rejects a filter with no active rule.
pub fn update_collection_rules(
    conn: &Connection,
    id: i64,
    rules: &GameFilter,
) -> Result<()> {
    if !rules.is_active() {
        return Err(Error::Invalid(
            "a smart collection needs at least one rule".into(),
        ));
    }
    let raw = rules_json(rules)?;
    let changed = conn.execute(
        "UPDATE collections SET rules = ?1 WHERE id = ?2",
        params![raw, id],
    )?;
    if changed == 0 {
        return Err(Error::Invalid(format!("unknown smart collection {id}")));
    }
    Ok(())
}

/// Rename and re-rule one smart collection.
pub fn update_smart_collection(
    conn: &Connection,
    id: i64,
    name: &str,
    rules: &GameFilter,
) -> Result<()> {
    let name = check_collection_name(conn, name, id)?;
    if !rules.is_active() {
        return Err(Error::Invalid(
            "a smart collection needs at least one rule".into(),
        ));
    }
    let raw = rules_json(rules)?;
    let changed = conn.execute(
        "UPDATE collections SET name = ?1, rules = ?2 WHERE id = ?3 AND rules IS NOT NULL",
        params![name, raw, id],
    )?;
    if changed == 0 {
        return Err(Error::Invalid(format!("unknown smart collection {id}")));
    }
    Ok(())
}

/// All collections with their game counts, sorted by name.
pub fn list_collections(conn: &Connection) -> Result<Vec<Collection>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.name, c.created_at, COUNT(cg.game_id), c.rules
         FROM collections c
         LEFT JOIN collection_games cg ON cg.collection_id = c.id
         GROUP BY c.id
         ORDER BY c.name COLLATE NOCASE, c.id",
    )?;
    let rows = stmt.query_map([], |row| {
        let rules_raw: Option<String> = row.get(4)?;
        let rules = rules_raw.and_then(|raw| serde_json::from_str::<GameFilter>(&raw).ok());
        Ok(Collection {
            id: row.get(0)?,
            name: row.get(1)?,
            created_at: row.get(2)?,
            game_count: row.get(3)?,
            rules,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Delete a collection. Its membership rows are removed by cascade.
pub fn delete_collection(conn: &Connection, id: i64) -> Result<()> {
    let changed = conn.execute("DELETE FROM collections WHERE id = ?1", params![id])?;
    if changed == 0 {
        return Err(Error::Invalid(format!("unknown collection {id}")));
    }
    Ok(())
}

/// Add a game to a collection. Returns true when it was newly added, false
/// when the game was already in the collection.
pub fn add_game_to_collection(
    conn: &Connection,
    collection_id: i64,
    game_id: i64,
    at: i64,
) -> Result<bool> {
    let exists = |sql: &str, id: i64| -> Result<bool> {
        let count: i64 = conn.query_row(sql, params![id], |row| row.get(0))?;
        Ok(count > 0)
    };
    if !exists("SELECT COUNT(*) FROM collections WHERE id = ?1", collection_id)? {
        return Err(Error::Invalid(format!("unknown collection {collection_id}")));
    }
    let smart: Option<Option<String>> = conn
        .query_row(
            "SELECT rules FROM collections WHERE id = ?1",
            params![collection_id],
            |row| row.get(0),
        )
        .optional()?;
    if smart.flatten().is_some() {
        return Err(Error::Invalid(
            "smart collections add games by their rules".into(),
        ));
    }
    if !exists("SELECT COUNT(*) FROM games WHERE id = ?1", game_id)? {
        return Err(Error::Invalid(format!("unknown game id {game_id}")));
    }
    let changed = conn.execute(
        "INSERT OR IGNORE INTO collection_games (collection_id, game_id, added_at)
         VALUES (?1, ?2, ?3)",
        params![collection_id, game_id, at],
    )?;
    Ok(changed > 0)
}

/// Remove a game from a collection. Returns true when a row was removed.
pub fn remove_game_from_collection(
    conn: &Connection,
    collection_id: i64,
    game_id: i64,
) -> Result<bool> {
    let changed = conn.execute(
        "DELETE FROM collection_games WHERE collection_id = ?1 AND game_id = ?2",
        params![collection_id, game_id],
    )?;
    Ok(changed > 0)
}

/// Ids of the collections that contain `game_id`, sorted by id.
pub fn collection_ids_for_game(conn: &Connection, game_id: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT collection_id FROM collection_games WHERE game_id = ?1 ORDER BY collection_id",
    )?;
    let rows = stmt.query_map(params![game_id], |row| row.get(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Play sessions
// ---------------------------------------------------------------------------

/// Longest time one session can add. Keeps a stale open session from adding
/// days of play time after a crash.
pub const MAX_SESSION_SECS: i64 = 24 * 3600;

/// Start a play session for a game. Returns the session id.
pub fn start_session(conn: &Connection, game_id: i64, at: i64) -> Result<i64> {
    conn.execute(
        "INSERT INTO play_sessions (game_id, started_at) VALUES (?1, ?2)",
        params![game_id, at],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Finished play sessions for a game, newest first. Open sessions are left
/// out. `limit` caps how many rows come back.
pub fn list_play_sessions(
    conn: &Connection,
    game_id: i64,
    limit: usize,
) -> Result<Vec<PlaySession>> {
    let mut stmt = conn.prepare(
        "SELECT id, game_id, started_at, ended_at, duration_secs
         FROM play_sessions
         WHERE game_id = ?1 AND ended_at IS NOT NULL
         ORDER BY started_at DESC, id DESC
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![game_id, limit as i64], |row| {
        Ok(PlaySession {
            id: row.get(0)?,
            game_id: row.get(1)?,
            started_at: row.get(2)?,
            ended_at: row.get(3)?,
            duration_secs: row.get(4)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Number of finished play sessions for a game.
pub fn count_play_sessions(conn: &Connection, game_id: i64) -> Result<i64> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM play_sessions WHERE game_id = ?1 AND ended_at IS NOT NULL",
        params![game_id],
        |row| row.get(0),
    )?;
    Ok(count)
}

// ---------------------------------------------------------------------------
// Tags
// ---------------------------------------------------------------------------

/// Longest tag name, in characters.
pub const MAX_TAG_CHARS: usize = 32;

fn clean_tag_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("a tag needs a name".into()));
    }
    if name.chars().count() > MAX_TAG_CHARS {
        return Err(Error::Invalid(format!(
            "tag names are limited to {MAX_TAG_CHARS} characters"
        )));
    }
    Ok(name)
}

/// All tags with their game counts, sorted by name ignoring case.
pub fn list_tags(conn: &Connection) -> Result<Vec<Tag>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.name, COUNT(gt.game_id)
         FROM tags t
         LEFT JOIN game_tags gt ON gt.tag_id = t.id
         GROUP BY t.id
         ORDER BY t.name COLLATE NOCASE, t.id",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(Tag {
            id: row.get(0)?,
            name: row.get(1)?,
            game_count: row.get(2)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Create a tag. Names are trimmed, limited to 32 characters, and unique
/// ignoring case. Returns the new row id.
pub fn create_tag(conn: &Connection, name: &str, at: i64) -> Result<i64> {
    let name = clean_tag_name(name)?;
    let taken: Option<i64> = conn
        .query_row(
            "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE",
            params![name],
            |row| row.get(0),
        )
        .optional()?;
    if taken.is_some() {
        return Err(Error::Invalid(format!(
            "a tag named '{name}' already exists"
        )));
    }
    conn.execute(
        "INSERT INTO tags (name, created_at) VALUES (?1, ?2)",
        params![name, at],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Add a tag to a game, creating the tag when its name is new (case does not
/// matter). Returns the tag id.
pub fn add_tag_to_game(conn: &Connection, game_id: i64, name: &str, at: i64) -> Result<i64> {
    let name = clean_tag_name(name)?;
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM games WHERE id = ?1",
        params![game_id],
        |row| row.get(0),
    )?;
    if exists == 0 {
        return Err(Error::Invalid(format!("unknown game id {game_id}")));
    }
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE",
            params![name],
            |row| row.get(0),
        )
        .optional()?;
    let tag_id = match existing {
        Some(id) => id,
        None => {
            conn.execute(
                "INSERT INTO tags (name, created_at) VALUES (?1, ?2)",
                params![name, at],
            )?;
            conn.last_insert_rowid()
        }
    };
    conn.execute(
        "INSERT OR IGNORE INTO game_tags (tag_id, game_id) VALUES (?1, ?2)",
        params![tag_id, game_id],
    )?;
    Ok(tag_id)
}

/// Remove a tag from a game. Returns true when a link was removed.
pub fn remove_tag_from_game(conn: &Connection, game_id: i64, tag_id: i64) -> Result<bool> {
    let changed = conn.execute(
        "DELETE FROM game_tags WHERE game_id = ?1 AND tag_id = ?2",
        params![game_id, tag_id],
    )?;
    Ok(changed > 0)
}

/// Delete a tag. Its links go with it through cascade; games stay. Removes the
/// tag name from every smart collection rule (ignoring case) and returns the
/// number of smart collections changed. A rule left empty is stored as-is.
pub fn delete_tag(conn: &Connection, tag_id: i64) -> Result<usize> {
    let name: Option<String> = conn
        .query_row(
            "SELECT name FROM tags WHERE id = ?1",
            params![tag_id],
            |row| row.get(0),
        )
        .optional()?;
    conn.execute("DELETE FROM tags WHERE id = ?1", params![tag_id])?;
    let Some(name) = name else {
        return Ok(0);
    };
    let rows: Vec<(i64, String)> = {
        let mut stmt = conn.prepare(
            "SELECT id, rules FROM collections WHERE rules IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out
    };
    let mut changed = 0;
    for (id, raw) in rows {
        let Ok(mut rules) = serde_json::from_str::<GameFilter>(&raw) else {
            continue;
        };
        let before = rules.tags.len();
        rules.tags.retain(|t| !t.eq_ignore_ascii_case(&name));
        if rules.tags.len() == before {
            continue;
        }
        let json = rules_json(&rules)?;
        conn.execute(
            "UPDATE collections SET rules = ?1 WHERE id = ?2",
            params![json, id],
        )?;
        changed += 1;
    }
    Ok(changed)
}

/// Set the status of many games in one transaction. Missing game ids are
/// ignored. Returns the number of games whose status changed.
pub fn set_status_many(conn: &Connection, game_ids: &[i64], status: GameStatus) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let mut changed = 0;
    for &game_id in game_ids {
        let exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM games WHERE id = ?1",
            params![game_id],
            |row| row.get(0),
        )?;
        if exists == 0 {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO user_prefs (game_id) VALUES (?1)",
            params![game_id],
        )?;
        changed += tx.execute(
            "UPDATE user_prefs SET status = ?1 WHERE game_id = ?2 AND status != ?1",
            params![status.as_str(), game_id],
        )?;
    }
    tx.commit()?;
    Ok(changed)
}

/// Add many games to one manual collection in one transaction. Existing links
/// are skipped and missing game ids are ignored. Rejects a smart collection.
/// Returns the number of new links.
pub fn add_to_collection_many(
    conn: &Connection,
    collection_id: i64,
    game_ids: &[i64],
    at: i64,
) -> Result<usize> {
    let rules: Option<Option<String>> = conn
        .query_row(
            "SELECT rules FROM collections WHERE id = ?1",
            params![collection_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(rules) = rules else {
        return Err(Error::Invalid(format!(
            "unknown collection {collection_id}"
        )));
    };
    if rules.is_some() {
        return Err(Error::Invalid(
            "smart collections add games by their rules".into(),
        ));
    }
    let tx = conn.unchecked_transaction()?;
    let mut changed = 0;
    for &game_id in game_ids {
        let exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM games WHERE id = ?1",
            params![game_id],
            |row| row.get(0),
        )?;
        if exists == 0 {
            continue;
        }
        changed += tx.execute(
            "INSERT OR IGNORE INTO collection_games (collection_id, game_id, added_at)
             VALUES (?1, ?2, ?3)",
            params![collection_id, game_id, at],
        )?;
    }
    tx.commit()?;
    Ok(changed)
}

/// Add one tag name to many games in one transaction, creating the tag when
/// its name is new. Missing game ids are ignored. Returns the number of new
/// links.
pub fn add_tag_many(conn: &Connection, game_ids: &[i64], name: &str, at: i64) -> Result<usize> {
    let name = clean_tag_name(name)?;
    let tx = conn.unchecked_transaction()?;
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE",
            params![name],
            |row| row.get(0),
        )
        .optional()?;
    let tag_id = match existing {
        Some(id) => id,
        None => {
            tx.execute(
                "INSERT INTO tags (name, created_at) VALUES (?1, ?2)",
                params![name, at],
            )?;
            tx.last_insert_rowid()
        }
    };
    let mut changed = 0;
    for &game_id in game_ids {
        let exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM games WHERE id = ?1",
            params![game_id],
            |row| row.get(0),
        )?;
        if exists == 0 {
            continue;
        }
        changed += tx.execute(
            "INSERT OR IGNORE INTO game_tags (tag_id, game_id) VALUES (?1, ?2)",
            params![tag_id, game_id],
        )?;
    }
    tx.commit()?;
    Ok(changed)
}

/// Hide or unhide many games in one transaction. Missing game ids are ignored.
/// Returns the number of games whose hidden flag changed.
pub fn set_hidden_many(conn: &Connection, game_ids: &[i64], hidden: bool) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let mut changed = 0;
    for &game_id in game_ids {
        changed += tx.execute(
            "UPDATE games SET hidden = ?1 WHERE id = ?2 AND hidden != ?1",
            params![hidden as i64, game_id],
        )?;
    }
    tx.commit()?;
    Ok(changed)
}

/// Ids of the tags on a game, sorted by tag id.
pub fn tag_ids_for_game(conn: &Connection, game_id: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT tag_id FROM game_tags WHERE game_id = ?1 ORDER BY tag_id",
    )?;
    let rows = stmt.query_map(params![game_id], |row| row.get(0))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Game id -> tag ids, for every game that has at least one tag.
pub fn all_game_tags(conn: &Connection) -> Result<std::collections::HashMap<i64, Vec<i64>>> {
    let mut stmt = conn.prepare(
        "SELECT game_id, tag_id FROM game_tags ORDER BY game_id, tag_id",
    )?;
    let rows = stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?;
    let mut out: std::collections::HashMap<i64, Vec<i64>> = std::collections::HashMap::new();
    for row in rows {
        let (game_id, tag_id) = row?;
        out.entry(game_id).or_default().push(tag_id);
    }
    Ok(out)
}

/// End a session with `duration_secs` and add that time to
/// `games.playtime_secs`. Does nothing when the session is already closed.
/// The duration is clamped to `0..=MAX_SESSION_SECS`. Returns the seconds
/// added.
pub fn finish_session(
    conn: &Connection,
    session_id: i64,
    ended_at: i64,
    duration_secs: i64,
) -> Result<i64> {
    let open: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM play_sessions WHERE id = ?1 AND ended_at IS NULL",
            params![session_id],
            |row| row.get(0),
        )
        .optional()?;
    if open.is_none() {
        return Ok(0);
    }
    let duration = duration_secs.clamp(0, MAX_SESSION_SECS);
    conn.execute(
        "UPDATE play_sessions SET ended_at = ?1, duration_secs = ?2 WHERE id = ?3",
        params![ended_at, duration, session_id],
    )?;
    conn.execute(
        "UPDATE games SET playtime_secs = playtime_secs + ?1 \
         WHERE id = (SELECT game_id FROM play_sessions WHERE id = ?2)",
        params![duration, session_id],
    )?;
    Ok(duration)
}

/// Close sessions left open by a crash or power loss. Time is capped at
/// `MAX_SESSION_SECS`. Returns how many sessions were closed.
pub fn close_open_sessions(conn: &Connection, at: i64) -> Result<usize> {
    let rows: Vec<(i64, i64)> = {
        let mut stmt = conn.prepare(
            "SELECT id, started_at FROM play_sessions WHERE ended_at IS NULL",
        )?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out
    };
    let closed = rows.len();
    for (id, started_at) in rows {
        finish_session(conn, id, at, (at - started_at).max(0))?;
    }
    Ok(closed)
}

/// Insert a new metadata row (`meta.id == 0`) or update an existing one.
/// Returns the row id.
pub fn upsert_metadata(conn: &Connection, meta: &Metadata) -> Result<i64> {
    let genres = serde_json::to_string(&meta.genres).unwrap_or_else(|_| "[]".into());
    let publishers = serde_json::to_string(&meta.publishers).unwrap_or_else(|_| "[]".into());
    let developers = serde_json::to_string(&meta.developers).unwrap_or_else(|_| "[]".into());
    let matched_via = meta.matched_via.map(|m| m.as_str());
    let fetched_at = if meta.fetched_at > 0 { meta.fetched_at } else { now_unix() };
    let artworks = serde_json::to_string(&meta.artworks).unwrap_or_else(|_| "[]".into());

    if meta.id > 0 {
        let changed = conn.execute(
            "UPDATE metadata SET title = ?1, summary = ?2, genres = ?3, publishers = ?4, \
                developers = ?5, release_date = ?6, cover_url = ?7, header_url = ?8, \
                background_url = ?9, player_current = ?10, player_peak = ?11, \
                player_source = ?12, players_fetched_at = ?13, matched_via = ?14, \
                match_confidence = ?15, fetched_at = ?16, rating_count = ?17, \
                artworks = ?18, rating = ?19, series = ?20, video_url = ?21
             WHERE id = ?22",
            params![
                meta.title,
                meta.summary,
                genres,
                publishers,
                developers,
                meta.release_date,
                meta.cover_url,
                meta.header_url,
                meta.background_url,
                meta.player_current,
                meta.player_peak,
                meta.player_source,
                meta.players_fetched_at,
                matched_via,
                meta.match_confidence,
                fetched_at,
                meta.rating_count,
                artworks,
                meta.rating,
                meta.series,
                meta.video_url,
                meta.id,
            ],
        )?;
        if changed == 0 {
            return Err(Error::Invalid(format!("unknown metadata id {}", meta.id)));
        }
        return Ok(meta.id);
    }

    conn.execute(
        "INSERT INTO metadata (title, summary, genres, publishers, developers, release_date, \
            cover_url, header_url, background_url, player_current, player_peak, player_source, \
            players_fetched_at, matched_via, match_confidence, fetched_at, rating_count, \
            artworks, rating, series, video_url)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
            ?18, ?19, ?20, ?21)",
        params![
            meta.title,
            meta.summary,
            genres,
            publishers,
            developers,
            meta.release_date,
            meta.cover_url,
            meta.header_url,
            meta.background_url,
            meta.player_current,
            meta.player_peak,
            meta.player_source,
            meta.players_fetched_at,
            matched_via,
            meta.match_confidence,
            fetched_at,
            meta.rating_count,
            artworks,
            meta.rating,
            meta.series,
            meta.video_url,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Link a game to its metadata row.
pub fn attach_metadata(conn: &Connection, game_id: i64, metadata_id: i64) -> Result<()> {
    let changed = conn.execute(
        "UPDATE games SET metadata_id = ?1 WHERE id = ?2",
        params![metadata_id, game_id],
    )?;
    if changed == 0 {
        return Err(Error::Invalid(format!("unknown game id {game_id}")));
    }
    Ok(())
}

//// Row ids of games that need metadata or were asked to refresh, oldest first.
pub fn game_ids_needing_metadata(conn: &Connection) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM games WHERE needs_metadata = 1 OR refresh_requested = 1 ORDER BY id",
    )?;
    let ids = stmt
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    Ok(ids)
}

/// How many games need metadata or a refresh.
pub fn count_needing_metadata(conn: &Connection) -> Result<i64> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM games WHERE needs_metadata = 1 OR refresh_requested = 1",
        [],
        |row| row.get(0),
    )?;
    Ok(count)
}

/// Ask for one game's metadata to be fetched again.
pub fn request_refresh(conn: &Connection, game_id: i64) -> Result<()> {
    let changed = conn.execute(
        "UPDATE games SET refresh_requested = 1 WHERE id = ?1",
        params![game_id],
    )?;
    if changed == 0 {
        return Err(Error::Invalid(format!("unknown game id {game_id}")));
    }
    Ok(())
}

/// Ask for all games to be fetched again. Returns the number of games asked.
pub fn request_refresh_all(conn: &Connection) -> Result<usize> {
    let changed = conn.execute("UPDATE games SET refresh_requested = 1", [])?;
    Ok(changed)
}

/// Mark a game's metadata work as done (matched or refreshed).
pub fn clear_metadata_request(conn: &Connection, game_id: i64) -> Result<()> {
    conn.execute(
        "UPDATE games SET needs_metadata = 0, refresh_requested = 0 WHERE id = ?1",
        params![game_id],
    )?;
    Ok(())
}

/// A metadata run failed: keep the game on the list, do not retry at once.
pub fn mark_metadata_failed(conn: &Connection, game_id: i64) -> Result<()> {
    conn.execute(
        "UPDATE games SET needs_metadata = 1, refresh_requested = 0 WHERE id = ?1",
        params![game_id],
    )?;
    Ok(())
}

// Path key used for dismissed-path checks: Windows paths compare without
/// case and with backslashes.
pub fn normalize_path(path: &str) -> String {
    path.trim().replace('/', "\\").to_lowercase()
}

/// Remember a dismissed loose-install path so scans do not ask again.
pub fn dismiss_path(conn: &Connection, path: &str, at: i64) -> Result<()> {
    let key = normalize_path(path);
    conn.execute(
        "INSERT INTO dismissed_paths (path, dismissed_at) VALUES (?1, ?2)
         ON CONFLICT(path) DO UPDATE SET dismissed_at = excluded.dismissed_at",
        params![key, at],
    )?;
    Ok(())
}

/// Undo a dismissal. Returns true when a row was removed.
pub fn undismiss_path(conn: &Connection, path: &str) -> Result<bool> {
    let key = normalize_path(path);
    let changed = conn.execute(
        "DELETE FROM dismissed_paths WHERE path = ?1",
        params![key],
    )?;
    Ok(changed > 0)
}

/// Check whether a path is dismissed.
pub fn is_path_dismissed(conn: &Connection, path: &str) -> Result<bool> {
    let key = normalize_path(path);
    let found: i64 = conn.query_row(
        "SELECT COUNT(*) FROM dismissed_paths WHERE path = ?1",
        params![key],
        |row| row.get(0),
    )?;
    Ok(found > 0)
}

/// All dismissed paths, sorted.
pub fn list_dismissed(conn: &Connection) -> Result<Vec<DismissedPath>> {
    let mut stmt = conn.prepare("SELECT path, dismissed_at FROM dismissed_paths ORDER BY path")?;
    let rows = stmt.query_map([], |row| {
        Ok(DismissedPath {
            path: row.get(0)?,
            dismissed_at: row.get(1)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Launch options
// ---------------------------------------------------------------------------

/// Read launch options for a game. Returns empty options when none are saved.
pub fn get_launch_options(conn: &Connection, game_id: i64) -> Result<LaunchOptions> {
    let row = conn
        .query_row(
            "SELECT args, work_dir, run_as_admin FROM launch_options WHERE game_id = ?1",
            params![game_id],
            |row| -> rusqlite::Result<(String, String, i64)> {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            },
        )
        .optional()?;
    Ok(match row {
        Some((args, work_dir, admin)) => LaunchOptions {
            game_id,
            args,
            work_dir,
            run_as_admin: admin != 0,
        },
        None => LaunchOptions {
            game_id,
            ..LaunchOptions::default()
        },
    })
}

/// Save launch options for a game.
pub fn set_launch_options(conn: &Connection, options: &LaunchOptions) -> Result<()> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM games WHERE id = ?1",
        params![options.game_id],
        |row| row.get(0),
    )?;
    if exists == 0 {
        return Err(Error::Invalid(format!("unknown game id {}", options.game_id)));
    }
    conn.execute(
        "INSERT INTO launch_options (game_id, args, work_dir, run_as_admin)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(game_id) DO UPDATE SET
            args = excluded.args,
            work_dir = excluded.work_dir,
            run_as_admin = excluded.run_as_admin",
        params![
            options.game_id,
            options.args.trim(),
            options.work_dir.trim(),
            options.run_as_admin as i64
        ],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Backup and restore
// ---------------------------------------------------------------------------

fn schema_version_optional(conn: &Connection) -> i64 {
    let exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if exists == 0 {
        return 0;
    }
    conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )
    .unwrap_or(0)
}

/// Sortable file-safe timestamp for a backup name.
pub fn backup_stamp(unix: i64) -> String {
    crate::log::timestamp(unix)
        .chars()
        .map(|c| if c == ':' || c == ' ' { '-' } else { c })
        .collect()
}

fn prune_backups(dir: &std::path::Path, keep: usize) -> Result<()> {
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("ezf-") && n.ends_with(".db"))
                    .unwrap_or(false)
        })
        .collect();
    files.sort();
    while files.len() > keep {
        let oldest = files.remove(0);
        let _ = std::fs::remove_file(oldest);
    }
    Ok(())
}

/// Copy the live database into `dir` as `ezf-<schema>-<date>.db`.
/// Keeps the last 5 backup files. Returns the new backup path.
pub fn backup_database(conn: &Connection, dir: &std::path::Path) -> Result<std::path::PathBuf> {
    let schema = schema_version_optional(conn);
    backup_database_as(conn, dir, schema)
}

fn backup_database_as(
    conn: &Connection,
    dir: &std::path::Path,
    schema: i64,
) -> Result<std::path::PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stamp = backup_stamp(now_unix());
    let mut dest = dir.join(format!("ezf-{schema}-{stamp}.db"));
    let mut n = 2;
    while dest.exists() {
        dest = dir.join(format!("ezf-{schema}-{stamp}-{n}.db"));
        n += 1;
    }
    let dest_text = dest.to_string_lossy().to_string();
    conn.execute("VACUUM INTO ?1", params![dest_text])?;
    prune_backups(dir, 5)?;
    Ok(dest)
}

/// Make one automatic backup before a schema migration. Does nothing when a
/// backup for this schema already exists.
pub fn auto_backup_before_migration(
    conn: &Connection,
    dir: &std::path::Path,
    schema: i64,
) -> Result<Option<std::path::PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let prefix = format!("ezf-{schema}-");
    let already = std::fs::read_dir(dir)?
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .any(|name| name.starts_with(&prefix) && name.ends_with(".db"));
    if already {
        return Ok(None);
    }
    Ok(Some(backup_database_as(conn, dir, schema)?))
}

/// Backup files in `dir`, newest first.
pub fn list_backups(dir: &std::path::Path) -> Result<Vec<std::path::PathBuf>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("ezf-") && n.ends_with(".db"))
                    .unwrap_or(false)
        })
        .collect();
    files.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    Ok(files)
}

/// Copy a backup file over the database path. The caller must close the
/// database first. Old SQLite side files are removed.
pub fn restore_database(
    backup: &std::path::Path,
    db_path: &std::path::Path,
) -> Result<()> {
    if !backup.is_file() {
        return Err(Error::Invalid(format!(
            "backup file not found: {}",
            backup.display()
        )));
    }
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(backup, db_path)?;
    for suffix in ["-wal", "-shm", "-journal"] {
        let side = std::path::PathBuf::from(format!("{}{suffix}", db_path.display()));
        let _ = std::fs::remove_file(side);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Export and import of user data
// ---------------------------------------------------------------------------

/// Launch options in an export file.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ExportLaunch {
    pub args: String,
    pub work_dir: String,
    pub run_as_admin: bool,
}

/// One game's user data in an export file, keyed by `(source, source_id)`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ExportGame {
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub interest: u8,
    pub favorite: bool,
    pub custom_cover: Option<String>,
    pub custom_background: Option<String>,
    pub bridge_profile: Option<String>,
    pub bridge_mode: String,
    pub playtime_secs: i64,
    pub launch: Option<ExportLaunch>,
    pub collections: Vec<String>,
    /// Status token, for example `playing`. Old files have no value.
    #[serde(default)]
    pub status: String,
    /// Notes text. Old files have no value.
    #[serde(default)]
    pub notes: String,
    /// Tag names. Old files have no value.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// One bridge profile in an export file.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ExportProfile {
    pub name: String,
    pub builtin: bool,
    pub bindings: String,
    pub output_mode: String,
    pub deadzone: f32,
    pub sensitivity: f32,
}

/// One smart collection in an export file: name plus its rules.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ExportSmartCollection {
    pub name: String,
    pub rules: GameFilter,
}

/// The whole export file.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LibraryExport {
    pub version: u32,
    pub exported_at: i64,
    pub games: Vec<ExportGame>,
    pub profiles: Vec<ExportProfile>,
    /// Smart collection rules. Old files have no value.
    #[serde(default)]
    pub smart_collections: Vec<ExportSmartCollection>,
}

/// What an import changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub matched_games: usize,
    pub skipped_games: usize,
    pub profiles_added: usize,
    pub collections_added: usize,
}

/// Build the JSON export text for the current library's user data.
pub fn export_user_data(conn: &Connection) -> Result<String> {
    let profiles = list_bridge_profiles(conn)?;
    let profile_names: std::collections::HashMap<i64, String> = profiles
        .iter()
        .map(|p| (p.id, p.name.clone()))
        .collect();
    let collections = list_collections(conn)?;
    let tags = list_tags(conn)?;
    let mut games = Vec::new();
    for entry in list_games(conn)? {
        let opts = get_launch_options(conn, entry.game.id)?;
        let launch = if opts.args.is_empty() && opts.work_dir.is_empty() && !opts.run_as_admin {
            None
        } else {
            Some(ExportLaunch {
                args: opts.args,
                work_dir: opts.work_dir,
                run_as_admin: opts.run_as_admin,
            })
        };
        let ids = collection_ids_for_game(conn, entry.game.id)?;
        let game_collections: Vec<String> = collections
            .iter()
            .filter(|c| ids.contains(&c.id))
            .map(|c| c.name.clone())
            .collect();
        let tag_ids = tag_ids_for_game(conn, entry.game.id)?;
        let game_tags: Vec<String> = tags
            .iter()
            .filter(|t| tag_ids.contains(&t.id))
            .map(|t| t.name.clone())
            .collect();
        games.push(ExportGame {
            source: entry.game.source.as_str().into(),
            source_id: entry.game.source_id.clone(),
            title: entry.game.title.clone(),
            interest: entry.prefs.interest,
            favorite: entry.prefs.favorite,
            custom_cover: entry.prefs.custom_cover.clone(),
            custom_background: entry.prefs.custom_background.clone(),
            bridge_profile: entry
                .prefs
                .bridge_profile_id
                .and_then(|id| profile_names.get(&id).cloned()),
            bridge_mode: entry.prefs.bridge_mode.as_str().into(),
            playtime_secs: entry.game.playtime_secs,
            launch,
            collections: game_collections,
            status: entry.prefs.status.as_str().into(),
            notes: entry.prefs.notes.clone(),
            tags: game_tags,
        });
    }
    let smart_collections: Vec<ExportSmartCollection> = collections
        .iter()
        .filter_map(|c| {
            c.rules.as_ref().map(|rules| ExportSmartCollection {
                name: c.name.clone(),
                rules: rules.clone(),
            })
        })
        .collect();
    let export = LibraryExport {
        version: 1,
        exported_at: now_unix(),
        games,
        smart_collections,
        profiles: profiles
            .iter()
            .map(|p| ExportProfile {
                name: p.name.clone(),
                builtin: p.builtin,
                bindings: p.bindings_json(),
                output_mode: p.output_mode.as_str().into(),
                deadzone: p.deadzone,
                sensitivity: p.sensitivity,
            })
            .collect(),
    };
    serde_json::to_string_pretty(&export)
        .map_err(|e| Error::Invalid(format!("could not build export: {e}")))
}

/// Merge export JSON into the library. Matches games by `(source, source_id)`.
/// Never deletes anything: values only fill in or raise play time.
pub fn import_user_data(conn: &Connection, json: &str) -> Result<ImportSummary> {
    let import: LibraryExport = serde_json::from_str(json)
        .map_err(|e| Error::Invalid(format!("not a valid EZF export file: {e}")))?;
    let mut summary = ImportSummary::default();
    let now = now_unix();

    // Profiles first, so game prefs can point to them by name.
    for profile in &import.profiles {
        if profile.builtin {
            continue;
        }
        let name = profile.name.trim();
        if name.is_empty() {
            continue;
        }
        let existing = list_bridge_profiles(conn)?
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name) && !p.builtin);
        let id = existing.as_ref().map(|p| p.id).unwrap_or(0);
        let saved = BridgeProfile {
            id,
            name: name.to_string(),
            builtin: false,
            bindings: decode_bindings(&profile.bindings),
            output_mode: OutputMode::parse(&profile.output_mode)
                .unwrap_or(OutputMode::KeyboardMouse),
            deadzone: profile.deadzone,
            sensitivity: profile.sensitivity,
        };
        if existing.is_none() {
            summary.profiles_added += 1;
        }
        save_bridge_profile(conn, &saved)?;
    }

    // Smart collections: add missing names; never overwrite an existing one.
    for smart in &import.smart_collections {
        let name = smart.name.trim();
        if name.is_empty() || !smart.rules.is_active() {
            continue;
        }
        let exists = list_collections(conn)?
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(name));
        if exists {
            continue;
        }
        create_smart_collection(conn, name, &smart.rules, now)?;
        summary.collections_added += 1;
    }

    let profile_id_by_name = |conn: &Connection, name: &str| -> Result<Option<i64>> {
        Ok(list_bridge_profiles(conn)?
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .map(|p| p.id))
    };

    for game in &import.games {
        let Some(source) = Source::parse(&game.source) else {
            summary.skipped_games += 1;
            continue;
        };
        let Some(game_id) = find_game(conn, source, &game.source_id)? else {
            summary.skipped_games += 1;
            continue;
        };
        summary.matched_games += 1;
        let mut prefs = get_prefs(conn, game_id)?;
        if game.interest > prefs.interest {
            prefs.interest = game.interest.min(5);
        }
        if game.favorite {
            prefs.favorite = true;
        }
        if game.custom_cover.is_some() {
            prefs.custom_cover = game.custom_cover.clone();
        }
        if game.custom_background.is_some() {
            prefs.custom_background = game.custom_background.clone();
        }
        if let Some(name) = &game.bridge_profile {
            if let Some(id) = profile_id_by_name(conn, name)? {
                prefs.bridge_profile_id = Some(id);
            }
        }
        if let Some(mode) = BridgeMode::parse(&game.bridge_mode) {
            prefs.bridge_mode = mode;
        }
        // Merge: status and notes fill in only when they are empty locally.
        if prefs.status == GameStatus::None {
            if let Some(status) = GameStatus::parse(&game.status) {
                if status != GameStatus::None {
                    prefs.status = status;
                }
            }
        }
        if prefs.notes.trim().is_empty() {
            let incoming = game.notes.trim();
            if !incoming.is_empty() {
                prefs.notes = incoming.chars().take(MAX_NOTES_CHARS).collect();
            }
        }
        set_prefs(conn, &prefs)?;
        for tag_name in &game.tags {
            if let Err(_e) = add_tag_to_game(conn, game_id, tag_name, now) {
                // An empty or too-long tag name is skipped, not a failed import.
                continue;
            }
        }

        if game.playtime_secs > 0 {
            conn.execute(
                "UPDATE games SET playtime_secs = MAX(playtime_secs, ?1) WHERE id = ?2",
                params![game.playtime_secs, game_id],
            )?;
        }
        if let Some(launch) = &game.launch {
            set_launch_options(
                conn,
                &LaunchOptions {
                    game_id,
                    args: launch.args.clone(),
                    work_dir: launch.work_dir.clone(),
                    run_as_admin: launch.run_as_admin,
                },
            )?;
        }
        for collection_name in &game.collections {
            let name = collection_name.trim();
            if name.is_empty() {
                continue;
            }
            let collection_id = match list_collections(conn)?
                .into_iter()
                .find(|c| c.name.eq_ignore_ascii_case(name) && c.rules.is_none())
            {
                Some(c) => c.id,
                None => {
                    summary.collections_added += 1;
                    create_collection(conn, name, now)?
                }
            };
            add_game_to_collection(conn, collection_id, game_id, now)?;
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::filter::{PlayedFilter, RatingFilter};

    fn game(source: Source, source_id: &str, title: &str) -> Game {
        Game::new(source, source_id, title)
    }

    #[test]
    fn identity_is_stable_across_rescans() {
        let conn = open_in_memory().unwrap();
        let mut g = game(Source::Steam, "1245620", "ELDEN RING");
        g.install_dir = Some("D:/Steam/steamapps/common/ELDEN RING".into());
        g.size_bytes = Some(100);
        let first = upsert_game(&conn, &g).unwrap();

        // A rescan sees a new title and size for the same app id.
        g.title = "ELDEN RING (updated)".into();
        g.size_bytes = Some(200);
        let second = upsert_game(&conn, &g).unwrap();

        assert_eq!(first, second);
        let all = list_games(&conn).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].game.title, "ELDEN RING (updated)");
        assert_eq!(all[0].game.size_bytes, Some(200));
    }

    #[test]
    fn different_sources_with_same_id_are_different_games() {
        let conn = open_in_memory().unwrap();
        let a = upsert_game(&conn, &game(Source::Steam, "42", "Game A")).unwrap();
        let b = upsert_game(&conn, &game(Source::Gog, "42", "Game A")).unwrap();
        assert_ne!(a, b);
        assert_eq!(list_games(&conn).unwrap().len(), 2);
    }

    #[test]
    fn rescan_never_drops_prefs() {
        let conn = open_in_memory().unwrap();
        let mut g = game(Source::Gog, "123", "Witcher");
        let id = upsert_game(&conn, &g).unwrap();

        let prefs = UserPrefs {
            game_id: id,
            interest: 4,
            custom_cover: Some("C:/art/witcher.png".into()),
            custom_background: Some("C:/art/witcher-bg.png".into()),
            favorite: true,
            ..UserPrefs::default_for(id)
        };
        set_prefs(&conn, &prefs).unwrap();
        set_hidden(&conn, id, true).unwrap();
        record_launch(&conn, id, 1000).unwrap();

        // Rescan with new install data.
        g.title = "The Witcher 3".into();
        g.exe_path = Some("C:/GOG/Witcher/witcher3.exe".into());
        let id2 = upsert_game(&conn, &g).unwrap();
        assert_eq!(id, id2);

        let entry = get_game(&conn, id).unwrap().unwrap();
        assert_eq!(entry.prefs, prefs);
        assert!(entry.game.hidden);
        assert_eq!(entry.game.launch_count, 1);
        assert_eq!(entry.game.last_launched_at, Some(1000));
        assert_eq!(entry.game.title, "The Witcher 3");

        // And through list_games.
        let listed = list_games(&conn).unwrap();
        assert_eq!(listed[0].prefs, prefs);
    }

    #[test]
    fn missing_games_are_marked_not_deleted() {
        let conn = open_in_memory().unwrap();
        let a = upsert_game(&conn, &game(Source::Steam, "1", "Alpha")).unwrap();
        let b = upsert_game(&conn, &game(Source::Steam, "2", "Beta")).unwrap();
        let c = upsert_game(&conn, &game(Source::Epic, "3", "Gamma")).unwrap();

        let marked = mark_source_missing_except(&conn, Source::Steam, &[a]).unwrap();
        assert_eq!(marked, 1);

        let entries = list_games(&conn).unwrap();
        assert_eq!(entries.len(), 3, "games are not deleted");
        let by_id = |id: i64| entries.iter().find(|e| e.game.id == id).unwrap().game.missing;
        assert!(!by_id(a));
        assert!(by_id(b));
        assert!(!by_id(c), "other sources are not touched");

        // Next scan sees Beta again: it is no longer missing.
        let mut beta = game(Source::Steam, "2", "Beta");
        beta.missing = true; // a stale flag from the scan struct must not stick
        upsert_game(&conn, &beta).unwrap();
        let beta_row = get_game(&conn, b).unwrap().unwrap();
        assert!(!beta_row.game.missing);

        // Prefs survive a missing mark too.
        set_interest(&conn, b, 3).unwrap();
        mark_source_missing_except(&conn, Source::Steam, &[a]).unwrap();
        assert_eq!(get_prefs(&conn, b).unwrap().interest, 3);
    }

    #[test]
    fn dismissed_paths_are_remembered() {
        let conn = open_in_memory().unwrap();
        dismiss_path(&conn, "C:/Games/Tool/setup.exe", 500).unwrap();

        // Same path written with backslashes and other case.
        assert!(is_path_dismissed(&conn, "c:\\games\\tool\\SETUP.EXE").unwrap());
        assert!(!is_path_dismissed(&conn, "C:/Games/Other/game.exe").unwrap());

        let list = list_dismissed(&conn).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].path, "c:\\games\\tool\\setup.exe");
        assert_eq!(list[0].dismissed_at, 500);

        // Dismissing twice keeps one row.
        dismiss_path(&conn, "C:/Games/Tool/setup.exe", 600).unwrap();
        assert_eq!(list_dismissed(&conn).unwrap().len(), 1);
        assert_eq!(list_dismissed(&conn).unwrap()[0].dismissed_at, 600);

        assert!(undismiss_path(&conn, "C:/Games/Tool/setup.exe").unwrap());
        assert!(!is_path_dismissed(&conn, "C:/Games/Tool/setup.exe").unwrap());
        assert!(!undismiss_path(&conn, "C:/Games/Tool/setup.exe").unwrap());
    }

    #[test]
    fn interest_is_checked_and_keeps_art() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Loose, "hash1", "Loose Game")).unwrap();

        assert!(set_interest(&conn, id, 6).is_err());
        let bad = UserPrefs {
            game_id: id,
            interest: 9,
            ..UserPrefs::default_for(id)
        };
        assert!(set_prefs(&conn, &bad).is_err());

        set_interest(&conn, id, 5).unwrap();
        set_custom_art(&conn, id, Some("C:/covers/x.png"), None).unwrap();
        let prefs = get_prefs(&conn, id).unwrap();
        assert_eq!(prefs.interest, 5);
        assert_eq!(prefs.custom_cover.as_deref(), Some("C:/covers/x.png"));
        assert_eq!(prefs.custom_background, None);

        // Changing interest keeps custom art.
        set_interest(&conn, id, 2).unwrap();
        let prefs = get_prefs(&conn, id).unwrap();
        assert_eq!(prefs.interest, 2);
        assert_eq!(prefs.custom_cover.as_deref(), Some("C:/covers/x.png"));
    }

    #[test]
    fn prefs_default_for_unknown_game() {
        let conn = open_in_memory().unwrap();
        let prefs = get_prefs(&conn, 999).unwrap();
        assert_eq!(prefs, UserPrefs::default_for(999));
    }

    #[test]
    fn favorite_is_kept_with_stars_and_art() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Steam, "fav", "Favorite Game")).unwrap();
        set_favorite(&conn, id, true).unwrap();
        set_interest(&conn, id, 4).unwrap();
        set_custom_art(&conn, id, Some("C:/covers/fav.png"), None).unwrap();
        let entry = get_game(&conn, id).unwrap().unwrap();
        assert!(entry.prefs.favorite);
        assert_eq!(entry.prefs.interest, 4);
        assert_eq!(entry.prefs.custom_cover.as_deref(), Some("C:/covers/fav.png"));
        set_favorite(&conn, id, false).unwrap();
        let prefs = get_prefs(&conn, id).unwrap();
        assert!(!prefs.favorite);
        assert_eq!(prefs.interest, 4);
    }

    #[test]
    fn set_prefs_requires_existing_game() {
        let conn = open_in_memory().unwrap();
        let prefs = UserPrefs::default_for(999);
        assert!(set_prefs(&conn, &prefs).is_err(), "foreign key must reject it");
    }

    #[test]
    fn metadata_series_round_trips_and_defaults_to_none() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Steam, "ser1", "Series Game")).unwrap();
        let meta = Metadata {
            title: "Series Game".into(),
            series: Some("Mass Effect".into()),
            ..Metadata::default()
        };
        let meta_id = upsert_metadata(&conn, &meta).unwrap();
        attach_metadata(&conn, id, meta_id).unwrap();
        let saved = get_game(&conn, id).unwrap().unwrap().metadata.unwrap();
        assert_eq!(saved.series.as_deref(), Some("Mass Effect"));

        // Update clears or changes the series like any other field.
        let mut changed = saved.clone();
        changed.series = None;
        upsert_metadata(&conn, &changed).unwrap();
        assert_eq!(
            get_game(&conn, id).unwrap().unwrap().metadata.unwrap().series,
            None
        );
        // A metadata row without a series reads None.
        let plain = Metadata {
            title: "Plain".into(),
            ..Metadata::default()
        };
        let plain_id = upsert_metadata(&conn, &plain).unwrap();
        let plain_row: Option<String> = conn
            .query_row(
                "SELECT series FROM metadata WHERE id = ?1",
                params![plain_id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(plain_row.is_none());
    }

    #[test]
    fn smart_collections_create_update_and_delete() {
        let conn = open_in_memory().unwrap();
        let manual = create_collection(&conn, "Manual", 1).unwrap();
        create_smart_collection(&conn, "Empty", &GameFilter::default(), 1).unwrap_err();
        let rules = GameFilter {
            sources: vec![Source::Gog],
            played: PlayedFilter::Unplayed,
            rating: RatingFilter::AtLeast(4),
            ..GameFilter::default()
        };
        let smart = create_smart_collection(&conn, "  GOG picks ", &rules, 2).unwrap();
        // Names are shared with manual collections, ignoring case.
        assert!(create_smart_collection(&conn, "manual", &rules, 3).is_err());
        assert!(create_collection(&conn, "gog PICKS", 3).is_err());
        // A smart collection has no manual members and rejects adds.
        let gid = upsert_game(&conn, &game(Source::Gog, "sg1", "Smart Game")).unwrap();
        assert!(add_game_to_collection(&conn, smart, gid, 1).is_err());
        assert!(add_to_collection_many(&conn, smart, &[gid], 5).is_err());

        let list = list_collections(&conn).unwrap();
        let row = list.iter().find(|c| c.id == smart).unwrap();
        assert_eq!(row.name, "GOG picks");
        assert_eq!(row.rules.as_ref(), Some(&rules));
        let manual_row = list.iter().find(|c| c.id == manual).unwrap();
        assert!(manual_row.rules.is_none());

        // Update rules and rename.
        let mut changed = rules.clone();
        changed.tags = vec!["RPG".into()];
        update_collection_rules(&conn, smart, &changed).unwrap();
        assert!(update_collection_rules(&conn, smart, &GameFilter::default()).is_err());
        let row = list_collections(&conn)
            .unwrap()
            .into_iter()
            .find(|c| c.id == smart)
            .unwrap();
        assert_eq!(row.rules.unwrap().tags, vec!["RPG"]);
        update_smart_collection(&conn, smart, "Renamed picks", &rules).unwrap();
        let row = list_collections(&conn)
            .unwrap()
            .into_iter()
            .find(|c| c.id == smart)
            .unwrap();
        assert_eq!(row.name, "Renamed picks");
        assert!(update_smart_collection(&conn, smart, "Manual", &rules).is_err());
        // Manual collections have no rules to update.
        assert!(update_smart_collection(&conn, manual, "Other", &rules).is_err());
        delete_collection(&conn, smart).unwrap();
        assert!(list_collections(&conn).unwrap().iter().all(|c| c.id != smart));
    }

    #[test]
    fn delete_tag_cleans_smart_rules_and_reports_count() {
        let conn = open_in_memory().unwrap();
        let gid = upsert_game(&conn, &game(Source::Steam, "dt1", "Tagged")).unwrap();
        let rpg = add_tag_to_game(&conn, gid, "RPG", 1).unwrap();
        let coop = add_tag_to_game(&conn, gid, "Co-op", 1).unwrap();

        let rules_one = GameFilter {
            tags: vec!["rpg".into()],
            sources: vec![Source::Steam],
            ..GameFilter::default()
        };
        let rules_two = GameFilter {
            tags: vec!["Co-op".into(), "RPG".into()],
            ..GameFilter::default()
        };
        let rules_other = GameFilter {
            tags: vec!["Co-op".into()],
            ..GameFilter::default()
        };
        let c1 = create_smart_collection(&conn, "One", &rules_one, 1).unwrap();
        let c2 = create_smart_collection(&conn, "Two", &rules_two, 1).unwrap();
        let c3 = create_smart_collection(&conn, "Three", &rules_other, 1).unwrap();

        // Deleting RPG touches the two rules that use it (ignoring case).
        assert_eq!(delete_tag(&conn, rpg).unwrap(), 2);
        let list = list_collections(&conn).unwrap();
        let rules_of = |id: i64| {
            list.iter()
                .find(|c| c.id == id)
                .unwrap()
                .rules
                .clone()
                .unwrap()
        };
        assert!(rules_of(c1).tags.is_empty(), "rule keeps its source");
        assert_eq!(rules_of(c1).sources, vec![Source::Steam]);
        assert_eq!(rules_of(c2).tags, vec!["Co-op"]);
        assert_eq!(rules_of(c3).tags, vec!["Co-op"]);
        // Deleting Co-op then cleans the other two.
        assert_eq!(delete_tag(&conn, coop).unwrap(), 2);
        let list = list_collections(&conn).unwrap();
        let c2_row = list.iter().find(|c| c.id == c2).unwrap();
        let rules = c2_row.rules.clone().unwrap();
        assert!(rules.tags.is_empty());
        assert!(!rules.is_active(), "rule left empty is stored as-is");
        // Unknown tag changes nothing.
        assert_eq!(delete_tag(&conn, 9999).unwrap(), 0);
    }

    #[test]
    fn bulk_actions_count_changes_and_ignore_unknown_ids() {
        let conn = open_in_memory().unwrap();
        let a = upsert_game(&conn, &game(Source::Steam, "b1", "Alpha")).unwrap();
        let b = upsert_game(&conn, &game(Source::Gog, "b2", "Beta")).unwrap();

        assert_eq!(
            set_status_many(&conn, &[a, b, 9999], GameStatus::Backlog).unwrap(),
            2
        );
        assert_eq!(
            set_status_many(&conn, &[a, b], GameStatus::Backlog).unwrap(),
            0,
            "second call changes nothing"
        );
        assert_eq!(get_prefs(&conn, a).unwrap().status, GameStatus::Backlog);
        assert_eq!(set_status_many(&conn, &[a], GameStatus::Playing).unwrap(), 1);
        assert_eq!(get_prefs(&conn, a).unwrap().status, GameStatus::Playing);

        let shelf = create_collection(&conn, "Bulk shelf", 1).unwrap();
        assert_eq!(
            add_to_collection_many(&conn, shelf, &[a, b, 9999], 2).unwrap(),
            2
        );
        assert_eq!(add_to_collection_many(&conn, shelf, &[a, b], 2).unwrap(), 0);
        assert_eq!(collection_ids_for_game(&conn, a).unwrap(), vec![shelf]);
        assert!(add_to_collection_many(&conn, 9999, &[a], 2).is_err());

        assert_eq!(add_tag_many(&conn, &[a, b, 9999], " RP G ", 3).unwrap(), 2);
        assert_eq!(add_tag_many(&conn, &[a, b], "rp g", 4).unwrap(), 0);
        let tags = list_tags(&conn).unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].game_count, 2);
        assert!(add_tag_many(&conn, &[a], "  ", 5).is_err());
        let tag_id = tags[0].id;
        assert_eq!(tag_ids_for_game(&conn, a).unwrap(), vec![tag_id]);

        assert_eq!(set_hidden_many(&conn, &[a, b, 9999], true).unwrap(), 2);
        assert_eq!(set_hidden_many(&conn, &[a, b], true).unwrap(), 0);
        assert!(get_game(&conn, a).unwrap().unwrap().game.hidden);
        assert_eq!(set_hidden_many(&conn, &[a], false).unwrap(), 1);
        assert!(!get_game(&conn, a).unwrap().unwrap().game.hidden);
    }

    #[test]
    fn metadata_is_joined_into_game_entries() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Epic, "abc", "Control")).unwrap();

        let meta = Metadata {
            title: "Control".into(),
            summary: Some("A game about a building.".into()),
            genres: vec!["Action".into(), "Shooter".into()],
            publishers: vec!["505 Games".into()],
            developers: vec!["Remedy".into()],
            release_date: Some("2019-08-27".into()),
            cover_url: Some("C:/art/control-cover.jpg".into()),
            header_url: Some("C:/art/control-header.jpg".into()),
            background_url: Some("C:/art/control-bg.jpg".into()),
            player_current: Some(120),
            player_peak: Some(9000),
            player_source: Some("Steam".into()),
            players_fetched_at: Some(777),
            matched_via: Some(MatchVia::Igdb),
            match_confidence: Some(0.92),
            fetched_at: 700,
            rating_count: Some(4500),
            ..Metadata::default()
        };
        let meta_id = upsert_metadata(&conn, &meta).unwrap();
        assert!(meta_id > 0);
        attach_metadata(&conn, id, meta_id).unwrap();

        let entry = get_game(&conn, id).unwrap().unwrap();
        let m = entry.metadata.expect("metadata joined");
        assert_eq!(m.id, meta_id);
        assert_eq!(m.genres, vec!["Action", "Shooter"]);
        assert_eq!(m.publishers, vec!["505 Games"]);
        assert_eq!(m.developers, vec!["Remedy"]);
        assert_eq!(m.matched_via, Some(MatchVia::Igdb));
        assert_eq!(m.match_confidence, Some(0.92));
        assert_eq!(m.player_current, Some(120));
        assert_eq!(m.player_source.as_deref(), Some("Steam"));
        assert_eq!(m.rating_count, Some(4500));

        // Update the same row by id.
        let mut changed = m.clone();
        changed.summary = Some("New summary".into());
        changed.genres = vec!["Action".into()];
        let same_id = upsert_metadata(&conn, &changed).unwrap();
        assert_eq!(same_id, meta_id);
        let m2 = get_game(&conn, id).unwrap().unwrap().metadata.unwrap();
        assert_eq!(m2.summary.as_deref(), Some("New summary"));
        assert_eq!(m2.genres, vec!["Action"]);
        // Only one metadata row exists.
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM metadata", [], |r| r.get(0)).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn game_without_metadata_has_none() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Loose, "h", "No Meta")).unwrap();
        let entry = get_game(&conn, id).unwrap().unwrap();
        assert!(entry.metadata.is_none());
    }

    #[test]
    fn launches_are_counted() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Steam, "10", "Launch Me")).unwrap();
        record_launch(&conn, id, 111).unwrap();
        record_launch(&conn, id, 222).unwrap();
        let g = get_game(&conn, id).unwrap().unwrap().game;
        assert_eq!(g.launch_count, 2);
        assert_eq!(g.last_launched_at, Some(222));
        assert!(record_launch(&conn, 999, 1).is_err());
    }

    #[test]
    fn sitelist_is_sorted_by_title_ignoring_case() {
        let conn = open_in_memory().unwrap();
        for (id, title) in [("1", "zelda"), ("2", "Alpha"), ("3", "beta")] {
            upsert_game(&conn, &game(Source::Steam, id, title)).unwrap();
        }
        let titles: Vec<String> = list_games(&conn)
            .unwrap()
            .into_iter()
            .map(|e| e.game.title)
            .collect();
        assert_eq!(titles, vec!["Alpha", "beta", "zelda"]);
    }

    #[test]
    fn hide_and_unhide() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Steam, "7", "Hide Me")).unwrap();
        set_hidden(&conn, id, true).unwrap();
        assert!(get_game(&conn, id).unwrap().unwrap().game.hidden);
        set_hidden(&conn, id, false).unwrap();
        assert!(!get_game(&conn, id).unwrap().unwrap().game.hidden);
        assert!(set_hidden(&conn, 999, true).is_err());
    }

    #[test]
    fn bridge_profiles_round_trip_and_builtin_is_read_only() {
        let conn = open_in_memory().unwrap();
        let list = list_bridge_profiles(&conn).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].builtin);
        assert_eq!(list[0].bindings, BridgeProfile::builtin_bindings());

        // The built-in profile cannot be changed or deleted.
        let mut builtin = list[0].clone();
        builtin.name = "Changed".into();
        assert!(save_bridge_profile(&conn, &builtin).is_err());
        assert!(delete_bridge_profile(&conn, builtin.id).is_err());

        // New custom profile.
        let mut custom = BridgeProfile {
            id: 0,
            name: "Mouse only".into(),
            builtin: false,
            bindings: BridgeProfile::builtin_bindings(),
            output_mode: OutputMode::KeyboardMouse,
            deadzone: 0.25,
            sensitivity: 1.0,
        };
        custom.set_output(PadInput::A, KeyOutput::MouseLeft);
        let id = save_bridge_profile(&conn, &custom).unwrap();
        assert!(id > 0);
        // Duplicate names are refused (case does not matter).
        assert!(duplicate_bridge_profile(&conn, id, "mouse ONLY").is_err());
        assert!(save_bridge_profile(&conn, &BridgeProfile { id: 0, name: "  ".into(), builtin: false, bindings: vec![], output_mode: OutputMode::KeyboardMouse, deadzone: 0.25, sensitivity: 1.0 }).is_err());

        // Duplicate copies every binding.
        let copy_id = duplicate_bridge_profile(&conn, id, "Mouse only copy").unwrap();
        let copy = get_bridge_profile(&conn, copy_id).unwrap().unwrap();
        assert_eq!(copy.output(PadInput::A), KeyOutput::MouseLeft);
        assert!(!copy.builtin);

        // Update by id.
        custom.id = id;
        custom.set_output(PadInput::A, KeyOutput::MouseRight);
        custom.name = "Mouse right".into();
        assert_eq!(save_bridge_profile(&conn, &custom).unwrap(), id);
        assert_eq!(
            get_bridge_profile(&conn, id).unwrap().unwrap().output(PadInput::A),
            KeyOutput::MouseRight
        );

        let names: Vec<String> = list_bridge_profiles(&conn)
            .unwrap()
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, vec!["Keyboard and mouse", "Mouse only copy", "Mouse right"]);
    }

    #[test]
    fn per_game_bridge_survives_rescan_and_profile_delete() {
        let conn = open_in_memory().unwrap();
        let gid = upsert_game(&conn, &game(Source::Steam, "77", "Bridge Game")).unwrap();
        let mut custom = BridgeProfile {
            id: 0,
            name: "Custom".into(),
            builtin: false,
            bindings: BridgeProfile::builtin_bindings(),
            output_mode: OutputMode::VirtualPad,
            deadzone: 0.3,
            sensitivity: 1.5,
        };
        custom.set_output(PadInput::B, KeyOutput::None);
        let pid = save_bridge_profile(&conn, &custom).unwrap();

        set_game_bridge(&conn, gid, Some(pid), BridgeMode::Off).unwrap();
        let entry = get_game(&conn, gid).unwrap().unwrap();
        assert_eq!(entry.prefs.bridge_profile_id, Some(pid));
        assert_eq!(entry.prefs.bridge_mode, BridgeMode::Off);
        assert_eq!(get_prefs(&conn, gid).unwrap().bridge_mode, BridgeMode::Off);

        // A rescan keeps both values.
        upsert_game(&conn, &game(Source::Steam, "77", "Bridge Game")).unwrap();
        let listed = list_games(&conn).unwrap();
        assert_eq!(listed[0].prefs.bridge_profile_id, Some(pid));
        assert_eq!(listed[0].prefs.bridge_mode, BridgeMode::Off);

        // Writing the full prefs struct keeps them too.
        let mut prefs = get_prefs(&conn, gid).unwrap();
        prefs.interest = 5;
        set_prefs(&conn, &prefs).unwrap();
        assert_eq!(get_prefs(&conn, gid).unwrap().bridge_profile_id, Some(pid));

        // Deleting the custom profile clears the per-game profile but keeps the mode.
        delete_bridge_profile(&conn, pid).unwrap();
        let after = get_prefs(&conn, gid).unwrap();
        assert_eq!(after.bridge_profile_id, None);
        assert_eq!(after.bridge_mode, BridgeMode::Off);
    }

    #[test]
    fn play_sessions_add_time_once() {
        let conn = open_in_memory().unwrap();
        let gid = upsert_game(&conn, &game(Source::Gog, "g1", "Played")).unwrap();
        let sid = start_session(&conn, gid, 1000).unwrap();
        assert_eq!(finish_session(&conn, sid, 1600, 600).unwrap(), 600);
        assert_eq!(get_game(&conn, gid).unwrap().unwrap().game.playtime_secs, 600);
        // Finishing twice adds nothing.
        assert_eq!(finish_session(&conn, sid, 9000, 8000).unwrap(), 0);
        assert_eq!(get_game(&conn, gid).unwrap().unwrap().game.playtime_secs, 600);

        // A second session adds on top.
        let sid2 = start_session(&conn, gid, 2000).unwrap();
        assert_eq!(finish_session(&conn, sid2, 2600, 600).unwrap(), 600);
        assert_eq!(get_game(&conn, gid).unwrap().unwrap().game.playtime_secs, 1200);

        // A negative duration adds nothing, and a huge one is capped.
        let sid3 = start_session(&conn, gid, 5000).unwrap();
        assert_eq!(finish_session(&conn, sid3, 5100, -50).unwrap(), 0);
        let sid4 = start_session(&conn, gid, 6000).unwrap();
        assert_eq!(
            finish_session(&conn, sid4, 6001, MAX_SESSION_SECS + 100).unwrap(),
            MAX_SESSION_SECS
        );
    }

    #[test]
    fn open_sessions_close_on_start_and_are_capped() {
        let conn = open_in_memory().unwrap();
        let gid = upsert_game(&conn, &game(Source::Steam, "8", "Crash")).unwrap();
        start_session(&conn, gid, 100).unwrap();
        start_session(&conn, gid, 86_400).unwrap();
        assert_eq!(close_open_sessions(&conn, 86_700).unwrap(), 2);
        // The old one would add 86,600 seconds and is capped at 24 hours.
        // The recent one adds 300 seconds.
        let expected = MAX_SESSION_SECS + 300;
        assert_eq!(get_game(&conn, gid).unwrap().unwrap().game.playtime_secs, expected);
        // Closing again is a no-op.
        assert_eq!(close_open_sessions(&conn, 20_000).unwrap(), 0);
        assert_eq!(get_game(&conn, gid).unwrap().unwrap().game.playtime_secs, expected);
    }

    #[test]
    fn rescan_keeps_playtime() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Loose, "h9", "Loose")).unwrap();
        let sid = start_session(&conn, id, 100).unwrap();
        finish_session(&conn, sid, 1300, 1200).unwrap();
        upsert_game(&conn, &game(Source::Loose, "h9", "Loose")).unwrap();
        assert_eq!(get_game(&conn, id).unwrap().unwrap().game.playtime_secs, 1200);
    }

    #[test]
    fn collections_create_list_and_delete() {
        let conn = open_in_memory().unwrap();
        let a = upsert_game(&conn, &game(Source::Steam, "c1", "Alpha")).unwrap();
        let b = upsert_game(&conn, &game(Source::Gog, "c2", "Beta")).unwrap();
        let rpg = create_collection(&conn, "  RPG ", 100).unwrap();
        let co = create_collection(&conn, "Co-op", 200).unwrap();
        assert!(create_collection(&conn, "  ", 300).is_err());
        assert!(create_collection(&conn, "rpg", 300).is_err(), "names ignore case");

        assert!(add_game_to_collection(&conn, rpg, a, 400).unwrap());
        assert!(!add_game_to_collection(&conn, rpg, a, 500).unwrap(), "no duplicates");
        assert!(add_game_to_collection(&conn, rpg, b, 500).unwrap());
        assert!(add_game_to_collection(&conn, co, b, 500).unwrap());
        assert!(add_game_to_collection(&conn, 999, a, 500).is_err());
        assert!(add_game_to_collection(&conn, rpg, 999, 500).is_err());

        let list = list_collections(&conn).unwrap();
        assert_eq!(list.len(), 2);
        let names: Vec<&str> = list.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Co-op", "RPG"]);
        let rpg_row = list.iter().find(|c| c.id == rpg).unwrap();
        assert_eq!(rpg_row.game_count, 2);
        assert_eq!(rpg_row.created_at, 100);
        assert_eq!(collection_ids_for_game(&conn, b).unwrap(), vec![rpg.min(co), rpg.max(co)]);

        assert!(remove_game_from_collection(&conn, rpg, a).unwrap());
        assert!(!remove_game_from_collection(&conn, rpg, a).unwrap());
        assert_eq!(collection_ids_for_game(&conn, a).unwrap(), Vec::<i64>::new());

        // Deleting a collection removes its membership rows only.
        delete_collection(&conn, rpg).unwrap();
        assert!(delete_collection(&conn, rpg).is_err());
        let remaining = list_collections(&conn).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, co);
        assert_eq!(remaining[0].game_count, 1);
        assert_eq!(collection_ids_for_game(&conn, b).unwrap(), vec![co]);
    }

    #[test]
    fn collection_membership_survives_rescan_and_game_delete() {
        let conn = open_in_memory().unwrap();
        let gid = upsert_game(&conn, &game(Source::Loose, "keep", "Kept")).unwrap();
        let cid = create_collection(&conn, "Favorites too", 10).unwrap();
        assert!(add_game_to_collection(&conn, cid, gid, 20).unwrap());

        // A rescan upserts the game and keeps its row id and membership.
        let again = upsert_game(&conn, &game(Source::Loose, "keep", "Kept")).unwrap();
        assert_eq!(again, gid);
        assert_eq!(list_collections(&conn).unwrap()[0].game_count, 1);
        assert_eq!(collection_ids_for_game(&conn, gid).unwrap(), vec![cid]);

        // Deleting the game removes its membership rows (cascade).
        conn.execute("DELETE FROM games WHERE id = ?1", params![gid]).unwrap();
        assert_eq!(list_collections(&conn).unwrap()[0].game_count, 0);
        assert!(collection_ids_for_game(&conn, gid).unwrap().is_empty());
    }

    #[test]
    fn status_round_trips_and_notes_trim_and_limit() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Steam, "s1", "Status Game")).unwrap();
        assert_eq!(get_prefs(&conn, id).unwrap().status, GameStatus::None);
        set_status(&conn, id, GameStatus::Playing).unwrap();
        assert_eq!(get_prefs(&conn, id).unwrap().status, GameStatus::Playing);
        let entry = get_game(&conn, id).unwrap().unwrap();
        assert_eq!(entry.prefs.status, GameStatus::Playing);
        let listed = list_games(&conn).unwrap();
        assert_eq!(listed[0].prefs.status, GameStatus::Playing);
        set_status(&conn, id, GameStatus::OnHold).unwrap();
        assert_eq!(get_prefs(&conn, id).unwrap().status, GameStatus::OnHold);

        set_notes(&conn, id, "  Beat the first boss  ").unwrap();
        assert_eq!(get_prefs(&conn, id).unwrap().notes, "Beat the first boss");
        assert_eq!(get_game(&conn, id).unwrap().unwrap().prefs.notes, "Beat the first boss");
        let limit = "a".repeat(MAX_NOTES_CHARS);
        set_notes(&conn, id, &limit).unwrap();
        assert!(set_notes(&conn, id, &format!("{limit}b")).is_err());
        // The old notes stay after a rejected write.
        assert_eq!(get_prefs(&conn, id).unwrap().notes, limit);
    }

    #[test]
    fn launch_promotes_none_and_backlog_only() {
        let conn = open_in_memory().unwrap();
        for (key, status) in [
            ("a", GameStatus::None),
            ("b", GameStatus::Backlog),
            ("c", GameStatus::Finished),
            ("d", GameStatus::Dropped),
            ("e", GameStatus::OnHold),
            ("f", GameStatus::Playing),
        ] {
            let id = upsert_game(&conn, &game(Source::Loose, key, key)).unwrap();
            set_status(&conn, id, status).unwrap();
            promote_status_on_launch(&conn, id).unwrap();
            let expected = match status {
                GameStatus::None | GameStatus::Backlog => GameStatus::Playing,
                other => other,
            };
            assert_eq!(get_prefs(&conn, id).unwrap().status, expected, "{key}");
        }
        // A game with no prefs row yet gets one with Playing.
        let id = upsert_game(&conn, &game(Source::Loose, "new", "New")).unwrap();
        conn.execute("DELETE FROM user_prefs WHERE game_id = ?1", params![id])
            .unwrap();
        promote_status_on_launch(&conn, id).unwrap();
        assert_eq!(get_prefs(&conn, id).unwrap().status, GameStatus::Playing);
    }

    #[test]
    fn partial_pref_writers_keep_status_and_notes() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Steam, "p1", "Partial")).unwrap();
        set_status(&conn, id, GameStatus::Playing).unwrap();
        set_notes(&conn, id, "Keep me").unwrap();

        set_interest(&conn, id, 5).unwrap();
        set_favorite(&conn, id, true).unwrap();
        set_custom_art(&conn, id, Some("C:/covers/p.png"), None).unwrap();
        set_game_bridge(&conn, id, None, BridgeMode::Off).unwrap();
        let prefs = get_prefs(&conn, id).unwrap();
        assert_eq!(prefs.status, GameStatus::Playing);
        assert_eq!(prefs.notes, "Keep me");
        assert_eq!(prefs.interest, 5);
        assert!(prefs.favorite);

        // And through the full writer.
        let mut changed = prefs.clone();
        changed.interest = 3;
        set_prefs(&conn, &changed).unwrap();
        let after = get_prefs(&conn, id).unwrap();
        assert_eq!(after.status, GameStatus::Playing);
        assert_eq!(after.notes, "Keep me");
    }

    #[test]
    fn tags_create_reuse_link_and_delete() {
        let conn = open_in_memory().unwrap();
        let a = upsert_game(&conn, &game(Source::Steam, "t1", "Alpha")).unwrap();
        let b = upsert_game(&conn, &game(Source::Gog, "t2", "Beta")).unwrap();

        assert!(add_tag_to_game(&conn, a, "   ", 1).is_err());
        assert!(add_tag_to_game(&conn, a, &"x".repeat(MAX_TAG_CHARS + 1), 1).is_err());
        assert!(add_tag_to_game(&conn, 999, "RPG", 1).is_err());

        let rpg = add_tag_to_game(&conn, a, "  RPG ", 10).unwrap();
        // Same name in other case reuses the tag.
        assert_eq!(add_tag_to_game(&conn, b, "rpg", 20).unwrap(), rpg);
        assert_eq!(add_tag_to_game(&conn, a, "RPG", 30).unwrap(), rpg);
        let fav = add_tag_to_game(&conn, a, "Favorite", 40).unwrap();
        assert_ne!(fav, rpg);

        let tags = list_tags(&conn).unwrap();
        let names: Vec<&str> = tags.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["Favorite", "RPG"]);
        let rpg_row = tags.iter().find(|t| t.id == rpg).unwrap();
        assert_eq!(rpg_row.game_count, 2);
        assert_eq!(tag_ids_for_game(&conn, a).unwrap(), vec![rpg.min(fav), rpg.max(fav)]);
        let map = all_game_tags(&conn).unwrap();
        assert_eq!(map.get(&a).unwrap().len(), 2);
        assert_eq!(map.get(&b).unwrap(), &vec![rpg]);

        assert!(remove_tag_from_game(&conn, a, fav).unwrap());
        assert!(!remove_tag_from_game(&conn, a, fav).unwrap());
        assert_eq!(tag_ids_for_game(&conn, a).unwrap(), vec![rpg]);

        // Rescan keeps tags and status, linked to the same game row.
        set_status(&conn, a, GameStatus::Backlog).unwrap();
        upsert_game(&conn, &game(Source::Steam, "t1", "Alpha renamed")).unwrap();
        assert_eq!(tag_ids_for_game(&conn, a).unwrap(), vec![rpg]);
        assert_eq!(get_prefs(&conn, a).unwrap().status, GameStatus::Backlog);

        // Deleting a tag removes its links and leaves games.
        assert_eq!(delete_tag(&conn, rpg).unwrap(), 0);
        assert!(tag_ids_for_game(&conn, a).unwrap().is_empty());
        assert!(tag_ids_for_game(&conn, b).unwrap().is_empty());
        assert_eq!(list_games(&conn).unwrap().len(), 2);
        let left = list_tags(&conn).unwrap();
        assert!(left.iter().all(|t| t.id != rpg));
    }

    #[test]
    fn finished_sessions_are_listed_newest_first_and_limited() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Steam, "ps", "Played")).unwrap();
        for (start, end) in [(100, 160), (300, 420), (200, 260)] {
            let sid = start_session(&conn, id, start).unwrap();
            finish_session(&conn, sid, end, end - start).unwrap();
        }
        // An open session is left out.
        start_session(&conn, id, 900).unwrap();

        let all = list_play_sessions(&conn, id, 10).unwrap();
        assert_eq!(all.len(), 3);
        let starts: Vec<i64> = all.iter().map(|s| s.started_at).collect();
        assert_eq!(starts, vec![300, 200, 100]);
        assert_eq!(all[0].duration_secs, 120);
        assert_eq!(all[0].ended_at, Some(420));
        assert_eq!(count_play_sessions(&conn, id).unwrap(), 3);

        let two = list_play_sessions(&conn, id, 2).unwrap();
        assert_eq!(two.len(), 2);
        assert_eq!(two[0].started_at, 300);
        assert!(list_play_sessions(&conn, 999, 10).unwrap().is_empty());
    }

    #[test]
    fn export_import_round_trips_status_notes_and_tags() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Gog, "ex1", "Export Me")).unwrap();
        set_status(&conn, id, GameStatus::Playing).unwrap();
        set_notes(&conn, id, "Halfway done").unwrap();
        add_tag_to_game(&conn, id, "Co-op", 10).unwrap();
        add_tag_to_game(&conn, id, "RPG", 20).unwrap();

        let json = export_user_data(&conn).unwrap();
        let conn2 = open_in_memory().unwrap();
        let other = upsert_game(&conn2, &game(Source::Gog, "ex1", "Export Me")).unwrap();
        let summary = import_user_data(&conn2, &json).unwrap();
        assert_eq!(summary.matched_games, 1);
        let prefs = get_prefs(&conn2, other).unwrap();
        assert_eq!(prefs.status, GameStatus::Playing);
        assert_eq!(prefs.notes, "Halfway done");
        let names: Vec<String> = list_tags(&conn2)
            .unwrap()
            .into_iter()
            .filter(|t| tag_ids_for_game(&conn2, other).unwrap().contains(&t.id))
            .map(|t| t.name)
            .collect();
        assert_eq!(names, vec!["Co-op", "RPG"]);

        // Importing again does not duplicate tags or overwrite values.
        import_user_data(&conn2, &json).unwrap();
        assert_eq!(list_tags(&conn2).unwrap().len(), 2);
        assert_eq!(tag_ids_for_game(&conn2, other).unwrap().len(), 2);
    }

    #[test]
    fn old_export_without_new_fields_still_imports() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Steam, "old1", "Old Game")).unwrap();
        let old_json = r#"{
            "version": 1,
            "exported_at": 100,
            "games": [{
                "source": "Steam",
                "source_id": "old1",
                "title": "Old Game",
                "interest": 4,
                "favorite": true,
                "custom_cover": null,
                "custom_background": null,
                "bridge_profile": null,
                "bridge_mode": "default",
                "playtime_secs": 0,
                "launch": null,
                "collections": ["Old shelf"]
            }],
            "profiles": []
        }"#;
        let summary = import_user_data(&conn, old_json).unwrap();
        assert_eq!(summary.matched_games, 1);
        assert_eq!(summary.collections_added, 1);
        let prefs = get_prefs(&conn, id).unwrap();
        assert_eq!(prefs.interest, 4);
        assert!(prefs.favorite);
        assert_eq!(prefs.status, GameStatus::None);
        assert_eq!(prefs.notes, "");
        assert!(all_game_tags(&conn).unwrap().is_empty());
    }

    #[test]
    fn smart_collections_export_import_and_do_not_overwrite() {
        let conn = open_in_memory().unwrap();
        let rules = GameFilter {
            sources: vec![Source::Gog],
            played: PlayedFilter::Unplayed,
            rating: RatingFilter::AtLeast(4),
            ..GameFilter::default()
        };
        create_smart_collection(&conn, "GOG top", &rules, 1).unwrap();
        let json = export_user_data(&conn).unwrap();
        assert!(json.contains("smart_collections"));

        // Import into an empty library creates the smart collection.
        let target = open_in_memory().unwrap();
        let summary = import_user_data(&target, &json).unwrap();
        assert_eq!(summary.collections_added, 1);
        let list = list_collections(&target).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "GOG top");
        assert_eq!(list[0].rules.as_ref(), Some(&rules));

        // An existing name (manual or smart) is left alone.
        let other = open_in_memory().unwrap();
        let manual = create_collection(&other, "gog TOP", 1).unwrap();
        let summary = import_user_data(&other, &json).unwrap();
        assert_eq!(summary.collections_added, 0);
        let row = list_collections(&other)
            .unwrap()
            .into_iter()
            .find(|c| c.id == manual)
            .unwrap();
        assert!(row.rules.is_none(), "manual collection stays manual");

        // An inactive exported rule is skipped.
        let inactive = r#"{
            "version": 1, "exported_at": 100, "games": [], "profiles": [],
            "smart_collections": [
                {"name": "Empty rule", "rules": {}},
                {"name": "GOG top", "rules": {"sources": ["Gog"], "played": "Unplayed", "rating": {"AtLeast": 4}}}
            ]
        }"#;
        let skipped = open_in_memory().unwrap();
        let summary = import_user_data(&skipped, inactive).unwrap();
        assert_eq!(summary.collections_added, 1);
        let names: Vec<String> = list_collections(&skipped)
            .unwrap()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, vec!["GOG top"]);
    }

    #[test]
    fn import_does_not_overwrite_local_status_or_notes() {
        let conn = open_in_memory().unwrap();
        let id = upsert_game(&conn, &game(Source::Epic, "imp1", "Import Game")).unwrap();
        let json = r#"{
            "version": 1,
            "exported_at": 100,
            "games": [{
                "source": "Epic",
                "source_id": "imp1",
                "title": "Import Game",
                "interest": 0,
                "favorite": false,
                "custom_cover": null,
                "custom_background": null,
                "bridge_profile": null,
                "bridge_mode": "default",
                "playtime_secs": 0,
                "launch": null,
                "collections": [],
                "status": "finished",
                "notes": "Imported notes",
                "tags": ["Imported", "  ", "x"]
            }],
            "profiles": []
        }"#;
        set_status(&conn, id, GameStatus::Backlog).unwrap();
        set_notes(&conn, id, "Local notes").unwrap();
        import_user_data(&conn, json).unwrap();
        let prefs = get_prefs(&conn, id).unwrap();
        assert_eq!(prefs.status, GameStatus::Backlog, "local status stays");
        assert_eq!(prefs.notes, "Local notes", "local notes stay");
        // Valid tag names were added; the blank one was skipped.
        let names: Vec<String> = list_tags(&conn).unwrap().into_iter().map(|t| t.name).collect();
        assert_eq!(names, vec!["Imported", "x"]);

        // Importing the same tag twice is harmless.
        import_user_data(&conn, json).unwrap();
        assert_eq!(list_tags(&conn).unwrap().len(), 2);
    }
}
