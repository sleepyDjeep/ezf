//! Steam store appdetails and current-player count.
//! Both endpoints are free and need no key. Read-only.

use super::http::{Fetcher, Host};
use super::strip_html;
use crate::Result;

/// Store data for one Steam app.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SteamAppDetails {
    pub name: String,
    pub summary: Option<String>,
    pub genres: Vec<String>,
    pub publishers: Vec<String>,
    pub developers: Vec<String>,
    pub release_date: Option<String>,
    pub header_image: Option<String>,
}

/// Fetch appdetails for a Steam app ID. Returns None when Steam says the
/// app has no data.
pub fn appdetails(fetcher: &Fetcher, app_id: &str) -> Result<Option<SteamAppDetails>> {
    let url = format!("https://store.steampowered.com/api/appdetails?appids={app_id}&l=english");
    let value = fetcher.get_json(Host::Steam, &url, &[])?;
    Ok(parse_appdetails(&value, app_id))
}

/// Parse the appdetails response for `app_id`.
pub fn parse_appdetails(value: &serde_json::Value, app_id: &str) -> Option<SteamAppDetails> {
    let entry = value.get(app_id)?;
    if entry.get("success").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    let data = entry.get("data")?;
    let name = data
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let summary = data
        .get("short_description")
        .and_then(|v| v.as_str())
        .map(strip_html)
        .filter(|s| !s.is_empty());
    let genres = data
        .get("genres")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|g| g.get("description").and_then(|d| d.as_str()))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let plain = |key: &str| -> Vec<String> {
        data.get(key)
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|x| x.as_str())
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    };
    let publishers = plain("publishers");
    let developers = plain("developers");
    let release_date = data
        .get("release_date")
        .and_then(|r| r.get("date"))
        .and_then(|d| d.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let header_image = data
        .get("header_image")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    Some(SteamAppDetails {
        name,
        summary,
        genres,
        publishers,
        developers,
        release_date,
        header_image,
    })
}

/// Current players for a Steam app ID. None when Steam has no number.
pub fn current_players(fetcher: &Fetcher, app_id: &str) -> Result<Option<i64>> {
    let url = format!(
        "https://api.steampowered.com/ISteamUserStats/GetNumberOfCurrentPlayers/v1/?appid={app_id}"
    );
    let value = fetcher.get_json(Host::Steam, &url, &[])?;
    Ok(value
        .get("response")
        .and_then(|r| r.get("player_count"))
        .and_then(|n| n.as_i64()))
}
