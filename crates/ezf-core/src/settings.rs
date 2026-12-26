//! Key/value settings stored in the `settings` table.
//!
//! Layout and browsing mode are saved per sidebar view:
//! `layout.<view>` and `browsing.<view>`.

use crate::model::{BrowsingMode, Layout, LibraryView};
use crate::Result;
use rusqlite::{params, Connection, OptionalExtension};

/// Read a raw setting. Returns `None` when the key is not set.
pub fn get(conn: &Connection, key: &str) -> Result<Option<String>> {
    let value = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()?;
    Ok(value)
}

/// Write a raw setting (insert or replace).
pub fn set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// Remove a setting. Returns true when a row was removed.
pub fn remove(conn: &Connection, key: &str) -> Result<bool> {
    let changed = conn.execute("DELETE FROM settings WHERE key = ?1", params![key])?;
    Ok(changed > 0)
}

/// Key of the saved scan roots list (JSON array of folder paths).
pub const SCAN_ROOTS_KEY: &str = "scan_roots";

/// Scan roots saved by the user. When none are saved, all fixed drives.
pub fn scan_roots(conn: &Connection) -> Result<Vec<String>> {
    match get(conn, SCAN_ROOTS_KEY)? {
        Some(raw) => Ok(serde_json::from_str(&raw).unwrap_or_default()),
        None => Ok(crate::scan::loose::fixed_drives()),
    }
}

/// Save the scan roots list.
pub fn set_scan_roots(conn: &Connection, roots: &[String]) -> Result<()> {
    let raw = serde_json::to_string(roots).unwrap_or_else(|_| "[]".into());
    set(conn, SCAN_ROOTS_KEY, &raw)
}

fn layout_key(view: LibraryView) -> String {
    format!("layout.{}", view.as_str())
}

fn browsing_key(view: LibraryView) -> String {
    format!("browsing.{}", view.as_str())
}

/// Layout saved for a view. Defaults to tiles.
pub fn layout_for_view(conn: &Connection, view: LibraryView) -> Result<Layout> {
    let raw = get(conn, &layout_key(view))?;
    Ok(raw.as_deref().and_then(Layout::parse).unwrap_or(Layout::Tiles))
}

/// Save the layout for one view.
pub fn set_layout_for_view(conn: &Connection, view: LibraryView, layout: Layout) -> Result<()> {
    set(conn, &layout_key(view), layout.as_str())
}

/// Browsing mode saved for a view. Defaults to plain scrolling.
pub fn browsing_mode_for_view(conn: &Connection, view: LibraryView) -> Result<BrowsingMode> {
    let raw = get(conn, &browsing_key(view))?;
    Ok(raw
        .as_deref()
        .and_then(BrowsingMode::parse)
        .unwrap_or(BrowsingMode::Scroll))
}

/// Save the browsing mode for one view.
pub fn set_browsing_mode_for_view(
    conn: &Connection,
    view: LibraryView,
    mode: BrowsingMode,
) -> Result<()> {
    set(conn, &browsing_key(view), mode.as_str())
}

/// Settings key: attract mode on/off.
pub const ATTRACT_MODE_KEY: &str = "attract_mode";
/// Settings key: idle seconds before attract mode starts.
pub const ATTRACT_IDLE_SECS_KEY: &str = "attract_idle_secs";
/// Settings key: kiosk mode on/off.
pub const KIOSK_MODE_KEY: &str = "kiosk_mode";
/// Settings key: JSON list of shelf ids shown on the All view.
pub const SHELVES_KEY: &str = "shelves";

/// Default shelves, in order.
pub fn default_shelves() -> Vec<String> {
    vec![
        "continue".into(),
        "favorites".into(),
        "top_rated".into(),
        "unplayed".into(),
    ]
}

/// Attract mode is on when the setting is "on".
pub fn attract_mode(conn: &Connection) -> Result<bool> {
    Ok(get(conn, ATTRACT_MODE_KEY)?.as_deref() == Some("on"))
}

/// Save attract mode on/off.
pub fn set_attract_mode(conn: &Connection, on: bool) -> Result<()> {
    set(conn, ATTRACT_MODE_KEY, if on { "on" } else { "off" })
}

/// Idle seconds before attract mode starts. Default 120, clamped to
/// 5..=3600.
pub fn attract_idle_secs(conn: &Connection) -> Result<u32> {
    let stored = get(conn, ATTRACT_IDLE_SECS_KEY)?
        .and_then(|raw| raw.trim().parse::<u32>().ok());
    Ok(stored.unwrap_or(120).clamp(5, 3600))
}

/// Save the attract idle seconds (clamped to 5..=3600).
pub fn set_attract_idle_secs(conn: &Connection, secs: u32) -> Result<()> {
    set(
        conn,
        ATTRACT_IDLE_SECS_KEY,
        &secs.clamp(5, 3600).to_string(),
    )
}

/// Kiosk mode is on when the setting is "on".
pub fn kiosk_mode(conn: &Connection) -> Result<bool> {
    Ok(get(conn, KIOSK_MODE_KEY)?.as_deref() == Some("on"))
}

/// Save kiosk mode on/off.
pub fn set_kiosk_mode(conn: &Connection, on: bool) -> Result<()> {
    set(conn, KIOSK_MODE_KEY, if on { "on" } else { "off" })
}

/// Shelf ids shown on the All view, in order. Falls back to the default list
/// when the setting is missing or is not a JSON list of strings.
pub fn shelves(conn: &Connection) -> Result<Vec<String>> {
    let Some(raw) = get(conn, SHELVES_KEY)? else {
        return Ok(default_shelves());
    };
    match serde_json::from_str::<Vec<String>>(&raw) {
        Ok(list) => Ok(list),
        Err(_) => Ok(default_shelves()),
    }
}

/// Save the shelf ids shown on the All view, in order.
pub fn set_shelves(conn: &Connection, shelves: &[String]) -> Result<()> {
    let raw = serde_json::to_string(shelves).unwrap_or_else(|_| "[]".into());
    set(conn, SHELVES_KEY, &raw)
}

/// Settings key: JSON list of game ids waiting in the Play next queue.
pub const PLAY_NEXT_KEY: &str = "play_next_queue";

/// Read the Play next queue (game ids, in order). Bad JSON is empty.
pub fn play_next(conn: &Connection) -> Result<Vec<i64>> {
    let Some(raw) = get(conn, PLAY_NEXT_KEY)? else {
        return Ok(Vec::new());
    };
    Ok(serde_json::from_str::<Vec<i64>>(&raw).unwrap_or_default())
}

/// Save the Play next queue, dropping duplicates and keeping order.
pub fn set_play_next(conn: &Connection, queue: &[i64]) -> Result<()> {
    let mut clean: Vec<i64> = Vec::new();
    for id in queue {
        if !clean.contains(id) {
            clean.push(*id);
        }
    }
    let raw = serde_json::to_string(&clean).unwrap_or_else(|_| "[]".into());
    set(conn, PLAY_NEXT_KEY, &raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn settings_round_trip() {
        let conn = open_in_memory().unwrap();
        assert_eq!(get(&conn, "active_theme").unwrap(), None);
        set(&conn, "active_theme", "default").unwrap();
        assert_eq!(get(&conn, "active_theme").unwrap().as_deref(), Some("default"));
        set(&conn, "active_theme", "neon").unwrap();
        assert_eq!(get(&conn, "active_theme").unwrap().as_deref(), Some("neon"));
        assert!(remove(&conn, "active_theme").unwrap());
        assert_eq!(get(&conn, "active_theme").unwrap(), None);
        assert!(!remove(&conn, "active_theme").unwrap());
    }

    #[test]
    fn layout_defaults_and_is_saved_per_view() {
        let conn = open_in_memory().unwrap();
        assert_eq!(layout_for_view(&conn, LibraryView::All).unwrap(), Layout::Tiles);
        set_layout_for_view(&conn, LibraryView::All, Layout::List).unwrap();
        set_layout_for_view(&conn, LibraryView::Gog, Layout::List).unwrap();

        assert_eq!(layout_for_view(&conn, LibraryView::All).unwrap(), Layout::List);
        assert_eq!(layout_for_view(&conn, LibraryView::Gog).unwrap(), Layout::List);
        assert_eq!(layout_for_view(&conn, LibraryView::Steam).unwrap(), Layout::Tiles);
        // The raw key follows the documented format.
        assert_eq!(get(&conn, "layout.all").unwrap().as_deref(), Some("list"));
    }

    #[test]
    fn browsing_mode_defaults_and_is_saved_per_view() {
        let conn = open_in_memory().unwrap();
        assert_eq!(
            browsing_mode_for_view(&conn, LibraryView::All).unwrap(),
            BrowsingMode::Scroll
        );
        set_browsing_mode_for_view(&conn, LibraryView::Loose, BrowsingMode::Carousel).unwrap();
        assert_eq!(
            browsing_mode_for_view(&conn, LibraryView::Loose).unwrap(),
            BrowsingMode::Carousel
        );
        assert_eq!(
            browsing_mode_for_view(&conn, LibraryView::All).unwrap(),
            BrowsingMode::Scroll
        );
    }

    #[test]
    fn bad_stored_value_falls_back_to_default() {
        let conn = open_in_memory().unwrap();
        set(&conn, "layout.all", "spiral").unwrap();
        assert_eq!(layout_for_view(&conn, LibraryView::All).unwrap(), Layout::Tiles);
    }

    #[test]
    fn attract_and_kiosk_settings_round_trip() {
        let conn = open_in_memory().unwrap();
        assert!(!attract_mode(&conn).unwrap());
        assert!(!kiosk_mode(&conn).unwrap());
        set_attract_mode(&conn, true).unwrap();
        set_kiosk_mode(&conn, true).unwrap();
        assert!(attract_mode(&conn).unwrap());
        assert!(kiosk_mode(&conn).unwrap());
        assert_eq!(get(&conn, ATTRACT_MODE_KEY).unwrap().as_deref(), Some("on"));
        assert_eq!(get(&conn, KIOSK_MODE_KEY).unwrap().as_deref(), Some("on"));
        set_attract_mode(&conn, false).unwrap();
        set_kiosk_mode(&conn, false).unwrap();
        assert!(!attract_mode(&conn).unwrap());
        assert!(!kiosk_mode(&conn).unwrap());
    }

    #[test]
    fn attract_idle_seconds_default_and_clamp() {
        let conn = open_in_memory().unwrap();
        assert_eq!(attract_idle_secs(&conn).unwrap(), 120);
        set_attract_idle_secs(&conn, 1).unwrap();
        assert_eq!(attract_idle_secs(&conn).unwrap(), 5);
        set_attract_idle_secs(&conn, 90_000).unwrap();
        assert_eq!(attract_idle_secs(&conn).unwrap(), 3600);
        set_attract_idle_secs(&conn, 45).unwrap();
        assert_eq!(attract_idle_secs(&conn).unwrap(), 45);
        // Garbage stored text falls back to the default, not an error.
        set(&conn, ATTRACT_IDLE_SECS_KEY, "soon").unwrap();
        assert_eq!(attract_idle_secs(&conn).unwrap(), 120);
    }

    #[test]
    fn play_next_keeps_order_and_drops_duplicates_and_bad_json() {
        let conn = open_in_memory().unwrap();
        assert!(play_next(&conn).unwrap().is_empty());
        set_play_next(&conn, &[5, 2, 5, 9]).unwrap();
        assert_eq!(play_next(&conn).unwrap(), vec![5, 2, 9]);
        set(&conn, PLAY_NEXT_KEY, "not json").unwrap();
        assert!(play_next(&conn).unwrap().is_empty());
    }

    #[test]
    fn shelves_default_round_trip_and_bad_value_fallback() {
        let conn = open_in_memory().unwrap();
        assert_eq!(shelves(&conn).unwrap(), default_shelves());
        let picked = vec!["unplayed".to_string(), "continue".to_string()];
        set_shelves(&conn, &picked).unwrap();
        assert_eq!(shelves(&conn).unwrap(), picked);
        set(&conn, SHELVES_KEY, "not json").unwrap();
        assert_eq!(shelves(&conn).unwrap(), default_shelves());
    }
}
