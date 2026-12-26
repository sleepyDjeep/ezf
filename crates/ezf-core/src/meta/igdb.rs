//! IGDB client: Twitch token, title search, and fetch by id.
//!
//! API docs: https://api-docs.igdb.com. Requests go through `Fetcher`, which
//! keeps to 4 requests per second for IGDB.

use super::ScrapeConfig;
use super::http::{Fetcher, Host};
use crate::{Error, Result};

pub const TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
pub const GAMES_URL: &str = "https://api.igdb.com/v4/games";

const FIELDS: &str = "id,name,alternative_names.name,summary,genres.name,involved_companies.company.name,\
involved_companies.developer,involved_companies.publisher,first_release_date,\
cover.url,artworks.url,rating,rating_count,franchises.name,collections.name,videos.video_id";

/// One IGDB game record, reduced to the fields EZF saves.
#[derive(Debug, Clone, PartialEq)]
pub struct IgdbGame {
    pub id: i64,
    pub name: String,
    /// Other titles and short forms IGDB knows for this game ("Fallout",
    /// "MoTS", "Pool of Radiance", ...).
    pub alternative_names: Vec<String>,
    pub summary: Option<String>,
    pub genres: Vec<String>,
    pub publishers: Vec<String>,
    pub developers: Vec<String>,
    pub release_date: Option<String>,
    pub cover_url: Option<String>,
    /// Artwork image URLs, best first (server order).
    pub artworks: Vec<String>,
    pub rating: Option<f64>,
    pub rating_count: Option<i64>,
    /// Series name: first IGDB collection name, else first franchise name.
    pub series: Option<String>,
    /// Trailer watch link (YouTube) from IGDB videos, when one exists.
    pub video_url: Option<String>,
}

/// Authenticated IGDB session.
#[derive(Debug, Clone)]
pub struct Igdb {
    client_id: String,
    token: String,
}

impl Igdb {
    /// Get a Twitch app access token from the client ID and secret.
    pub fn authenticate(fetcher: &Fetcher, config: &ScrapeConfig) -> Result<Self> {
        let client_id = config.igdb_client_id.trim();
        let secret = config.igdb_client_secret.trim();
        if client_id.is_empty() || secret.is_empty() {
            return Err(Error::Meta("IGDB credentials are empty".into()));
        }
        let url = format!(
            "{TOKEN_URL}?client_id={}&client_secret={}&grant_type=client_credentials",
            url_encode(client_id),
            url_encode(secret)
        );
        let value = fetcher.post_json(
            Host::Igdb,
            &url,
            &[],
            "application/x-www-form-urlencoded",
            "",
        )?;
        let token = value
            .get("access_token")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::Meta("IGDB login: no access token in response".into()))?;
        Ok(Self {
            client_id: client_id.to_string(),
            token: token.to_string(),
        })
    }

    fn post_query(&self, fetcher: &Fetcher, body: &str) -> Result<serde_json::Value> {
        let auth = format!("Bearer {}", self.token);
        fetcher.post_json(
            Host::Igdb,
            GAMES_URL,
            &[
                ("Client-ID", self.client_id.as_str()),
                ("Authorization", auth.as_str()),
            ],
            "text/plain",
            body,
        )
    }

    /// Search IGDB games by title. Returns up to 25 candidates.
    pub fn search_games(&self, fetcher: &Fetcher, title: &str) -> Result<Vec<IgdbGame>> {
        let body = format!(
            "search \"{}\"; fields {FIELDS}; limit 25;",
            escape_query(title)
        );
        let value = self.post_query(fetcher, &body)?;
        let items = value
            .as_array()
            .ok_or_else(|| Error::Meta("IGDB: search response is not a list".into()))?;
        Ok(items.iter().filter_map(parse_game).collect())
    }

    /// Check that the session can read the IGDB games endpoint.
    pub fn test(&self, fetcher: &Fetcher) -> Result<()> {
        let value = self.post_query(fetcher, "fields id; limit 1;")?;
        if value.is_array() {
            Ok(())
        } else {
            Err(Error::Meta("IGDB: test response is not a list".into()))
        }
    }

    /// Fetch one IGDB game by id (used for a manual match fix).
    pub fn fetch_game(&self, fetcher: &Fetcher, id: i64) -> Result<Option<IgdbGame>> {
        let body = format!("fields {FIELDS}; where id = {id}; limit 1;");
        let value = self.post_query(fetcher, &body)?;
        Ok(value
            .as_array()
            .and_then(|items| items.first())
            .and_then(parse_game))
    }
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn escape_query(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Convert a raw IGDB image URL (`//images.igdb.com/.../t_thumb/x.jpg`) to
/// an https URL with the requested size (`t_cover_big`, `t_1080p`, ...).
pub fn image_url(raw: &str, size: &str) -> String {
    let url = if let Some(rest) = raw.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        raw.to_string()
    };
    if let Some(idx) = url.find("/upload/") {
        let head = &url[..idx + "/upload/".len()];
        let tail = &url[idx + "/upload/".len()..];
        if let Some(slash) = tail.find('/') {
            let (segment, rest) = tail.split_at(slash);
            if segment.starts_with("t_") {
                return format!("{head}{size}{rest}");
            }
        }
    }
    url
}

/// Parse one IGDB game object. Returns None when id or name is missing.
pub fn parse_game(value: &serde_json::Value) -> Option<IgdbGame> {
    let id = value.get("id")?.as_i64()?;
    let name = value.get("name")?.as_str()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    let summary = value
        .get("summary")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let names = |key: &str| -> Vec<String> {
        value
            .get(key)
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|o| o.get("name").and_then(|n| n.as_str()))
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    };
    let alternative_names = names("alternative_names");
    let genres = names("genres");
    let mut publishers = names("publishers");
    let mut developers = names("developers");
    // IGDB has no publishers/developers fields on games. The company roles
    // live in involved_companies, with separate developer and publisher flags.
    if let Some(items) = value.get("involved_companies").and_then(|v| v.as_array()) {
        for item in items {
            let Some(name) = item
                .get("company")
                .and_then(|c| c.get("name"))
                .and_then(|n| n.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let is_developer = item
                .get("developer")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let is_publisher = item
                .get("publisher")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if is_developer && !developers.iter().any(|d| d == name) {
                developers.push(name.to_string());
            }
            if is_publisher && !publishers.iter().any(|p| p == name) {
                publishers.push(name.to_string());
            }
        }
    }
    let release_date = value
        .get("first_release_date")
        .and_then(|v| v.as_i64())
        .map(format_date);
    let cover_url = value
        .get("cover")
        .and_then(|c| c.get("url"))
        .and_then(|u| u.as_str())
        .map(|u| image_url(u, "t_cover_big"));
    let artworks = value
        .get("artworks")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|o| o.get("url").and_then(|u| u.as_str()))
                .map(|u| image_url(u, "t_1080p"))
                .collect()
        })
        .unwrap_or_default();
    let rating_count = value.get("rating_count").and_then(|v| v.as_i64());
    let rating = value.get("rating").and_then(|v| v.as_f64());
    let first_named = |key: &str| -> Option<String> {
        value
            .get(key)
            .and_then(|v| v.as_array())
            .and_then(|items| {
                items.iter().find_map(|o| {
                    o.get("name")
                        .and_then(|n| n.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                })
            })
    };
    let series = first_named("collections").or_else(|| first_named("franchises"));
    let video_url = value
        .get("videos")
        .and_then(|v| v.as_array())
        .and_then(|items| {
            items.iter().find_map(|o| {
                o.get("video_id")
                    .and_then(|id| id.as_str())
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(|id| format!("https://www.youtube.com/watch?v={id}"))
            })
        });
    Some(IgdbGame {
        id,
        name,
        alternative_names,
        summary,
        genres,
        publishers,
        developers,
        release_date,
        cover_url,
        artworks,
        rating,
        rating_count,
        series,
        video_url,
    })
}

/// Format Unix seconds as `YYYY-MM-DD` (UTC). No date library needed.
pub fn format_date(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    // Days from civil, after Howard Hinnant's algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_dates() {
        assert_eq!(format_date(0), "1970-01-01");
        assert_eq!(format_date(1_646_870_400), "2022-03-10");
        assert_eq!(format_date(1_566_864_000), "2019-08-27");
        assert_eq!(format_date(1_303_171_200), "2011-04-19");
        assert_eq!(format_date(951_782_400), "2000-02-29");
    }

    #[test]
    fn rewrites_image_urls() {
        assert_eq!(
            image_url("//images.igdb.com/igdb/image/upload/t_thumb/co123.jpg", "t_cover_big"),
            "https://images.igdb.com/igdb/image/upload/t_cover_big/co123.jpg"
        );
        assert_eq!(
            image_url("https://images.igdb.com/igdb/image/upload/t_thumb/ar1.jpg", "t_1080p"),
            "https://images.igdb.com/igdb/image/upload/t_1080p/ar1.jpg"
        );
        // Already sized or plain URLs are left usable.
        assert_eq!(
            image_url("https://images.igdb.com/igdb/image/upload/t_1080p/ar1.jpg", "t_1080p"),
            "https://images.igdb.com/igdb/image/upload/t_1080p/ar1.jpg"
        );
        assert_eq!(
            image_url("https://example.com/pic.jpg", "t_cover_big"),
            "https://example.com/pic.jpg"
        );
    }

    #[test]
    fn parses_a_game_object() {
        let value: serde_json::Value = serde_json::from_str(
            r#"{
                "id": 75, "name": "Portal 2", "summary": "Puzzle game.",
                "genres": [{"name": "Puzzle"}], "publishers": [{"name": "Valve"}],
                "developers": [{"name": "Valve"}], "first_release_date": 1303171200,
                "cover": {"url": "//images.igdb.com/igdb/image/upload/t_thumb/co1.jpg"},
                "artworks": [{"url": "//images.igdb.com/igdb/image/upload/t_thumb/ar1.jpg"}],
                "rating": 92.5,
                "rating_count": 2000
            }"#,
        )
        .unwrap();
        let g = parse_game(&value).unwrap();
        assert_eq!(g.id, 75);
        assert_eq!(g.name, "Portal 2");
        assert_eq!(g.genres, vec!["Puzzle"]);
        assert_eq!(g.release_date.as_deref(), Some("2011-04-19"));
        assert_eq!(
            g.cover_url.as_deref(),
            Some("https://images.igdb.com/igdb/image/upload/t_cover_big/co1.jpg")
        );
        assert_eq!(
            g.artworks,
            vec!["https://images.igdb.com/igdb/image/upload/t_1080p/ar1.jpg".to_string()]
        );
        assert_eq!(g.rating, Some(92.5));
        assert_eq!(g.rating_count, Some(2000));

        // Companies come from involved_companies when IGDB sends that shape.
        let real = serde_json::json!({
            "id": 75, "name": "Portal 2",
            "involved_companies": [
                {"company": {"name": "Valve"}, "developer": true, "publisher": true},
                {"company": {"name": "Other"}, "developer": true, "publisher": false}
            ]
        });
        let r = parse_game(&real).unwrap();
        assert_eq!(r.developers, vec!["Valve", "Other"]);
        assert_eq!(r.publishers, vec!["Valve"]);

        // Missing id or name gives None.
        assert!(parse_game(&serde_json::json!({"name": "No Id"})).is_none());
        assert!(parse_game(&serde_json::json!({"id": 1, "name": "  "})).is_none());
        // Empty optional fields are fine.
        let minimal = parse_game(&serde_json::json!({"id": 2, "name": "Minimal"})).unwrap();
        assert!(minimal.summary.is_none());
        assert!(minimal.genres.is_empty());
        assert!(minimal.artworks.is_empty());
        assert!(minimal.alternative_names.is_empty());
        assert!(minimal.series.is_none());

        // Series comes from collections first, then franchises.
        let collection = parse_game(&serde_json::json!({
            "id": 3, "name": "Mass Effect 2",
            "collections": [{"name": "  Mass Effect  "}],
            "franchises": [{"name": "Mass Effect Franchise"}]
        }))
        .unwrap();
        assert_eq!(collection.series.as_deref(), Some("Mass Effect"));
        let franchise = parse_game(&serde_json::json!({
            "id": 4, "name": "Only Franchise",
            "franchises": [{"name": ""}, {"name": "Fallout"}]
        }))
        .unwrap();
        assert_eq!(franchise.series.as_deref(), Some("Fallout"));
        let neither = parse_game(&serde_json::json!({
            "id": 5, "name": "Neither", "collections": [], "franchises": []
        }))
        .unwrap();
        assert!(neither.series.is_none());
    }
}
