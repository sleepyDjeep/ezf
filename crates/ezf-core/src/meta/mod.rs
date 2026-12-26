//! Metadata scraping: IGDB match, Steam fill, player counts, and image cache.
//!
//! One run processes every game that needs metadata or was asked to refresh.
//! Order per game: IGDB match, then Steam fill for Steam games, then player
//! counts, then image downloads. A failed request stays on the list, is
//! marked "needs metadata", and never blocks the other games. Tools and
//! titles that IGDB has no match for leave the list.

pub mod cache;
pub mod http;
pub mod igdb;
pub mod r#match;
pub mod steam;
pub mod steamspy;

use crate::model::{Game, MatchVia, Metadata, Source};
use crate::{now_unix, repo, Error, Result};
use cache::Cache;
use http::{Fetcher, HttpClient};
use igdb::Igdb;
use std::path::PathBuf;
use std::time::Duration;

/// Settings for metadata runs.
#[derive(Debug, Clone)]
pub struct ScrapeConfig {
    pub igdb_client_id: String,
    pub igdb_client_secret: String,
    /// Folder for downloaded art (the user's `art/` folder).
    pub cache_dir: PathBuf,
    /// Largest image file accepted, in bytes.
    pub max_image_bytes: u64,
    /// How many times one request is tried (first try included).
    pub attempts: u32,
    /// Delay before the first retry. Doubles on each retry.
    pub base_delay: Duration,
    /// Smallest gap between two IGDB requests (4 requests/second = 250 ms).
    pub igdb_min_interval: Duration,
    /// Smallest gap between two Steam / SteamSpy requests.
    pub steam_min_interval: Duration,
}

impl ScrapeConfig {
    pub fn new(cache_dir: impl Into<PathBuf>) -> Self {
        Self {
            igdb_client_id: String::new(),
            igdb_client_secret: String::new(),
            cache_dir: cache_dir.into(),
            max_image_bytes: 8 * 1024 * 1024,
            attempts: 3,
            base_delay: Duration::from_millis(500),
            igdb_min_interval: Duration::from_millis(250),
            steam_min_interval: Duration::from_millis(200),
        }
    }

    /// Set the IGDB (Twitch) credentials.
    pub fn with_igdb(mut self, client_id: impl Into<String>, secret: impl Into<String>) -> Self {
        self.igdb_client_id = client_id.into();
        self.igdb_client_secret = secret.into();
        self
    }

    /// No rate limit wait and no retry delay (used by tests).
    pub fn no_wait(mut self) -> Self {
        self.base_delay = Duration::ZERO;
        self.igdb_min_interval = Duration::ZERO;
        self.steam_min_interval = Duration::ZERO;
        self
    }
}

/// Progress message for one game during a metadata run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaProgress {
    pub index: usize,
    pub total: usize,
    pub current: String,
}

/// Failure for one game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaError {
    pub game_id: i64,
    pub title: String,
    pub message: String,
}

/// What one metadata run did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaSummary {
    pub processed: usize,
    pub succeeded: usize,
    /// Games skipped on purpose: non-games (tools, launchers) and titles
    /// with no IGDB match. They leave the "needs metadata" list until the
    /// user asks for a refresh.
    pub skipped: usize,
    pub failed: usize,
    pub errors: Vec<MetaError>,
}

/// Fetch metadata for one game (refresh one). Run `scrape_pending` after it.
pub fn refresh_one(conn: &rusqlite::Connection, game_id: i64) -> Result<()> {
    repo::request_refresh(conn, game_id)
}

/// Check IGDB credentials: log in and make one small read request.
/// Returns Ok(()) when IGDB accepts the client ID and secret.
pub fn test_igdb_credentials(http: &dyn HttpClient, config: &ScrapeConfig) -> Result<()> {
    let fetcher = Fetcher::new(http, config);
    let client = Igdb::authenticate(&fetcher, config)?;
    client.test(&fetcher)
}

/// Search IGDB for a title (used by "Fix match"). Returns up to 10 entries.
pub fn search_igdb(
    http: &dyn HttpClient,
    config: &ScrapeConfig,
    query: &str,
) -> Result<Vec<igdb::IgdbGame>> {
    let fetcher = Fetcher::new(http, config);
    let client = Igdb::authenticate(&fetcher, config)?;
    client.search_games(&fetcher, query.trim())
}

/// Fetch metadata again for all games. Run `scrape_pending` after it.
/// Returns the number of games asked.
pub fn refresh_all(conn: &rusqlite::Connection) -> Result<usize> {
    repo::request_refresh_all(conn)
}

/// Process every game that needs metadata or was asked to refresh.
pub fn scrape_pending(
    conn: &rusqlite::Connection,
    http: &dyn HttpClient,
    config: &ScrapeConfig,
    progress: &mut dyn FnMut(MetaProgress),
) -> Result<MetaSummary> {
    let fetcher = Fetcher::new(http, config);
    let cache = Cache::new(&config.cache_dir, config.max_image_bytes);
    let ids = repo::game_ids_needing_metadata(conn)?;
    let total = ids.len();
    let mut summary = MetaSummary::default();
    if ids.is_empty() {
        return Ok(summary);
    }

    // One IGDB login for the whole run. Without it, Steam games still get
    // store data from Steam.
    let mut igdb_session: Option<Igdb> = None;
    let has_creds = !config.igdb_client_id.trim().is_empty()
        && !config.igdb_client_secret.trim().is_empty();
    if has_creds {
        match Igdb::authenticate(&fetcher, config) {
            Ok(client) => igdb_session = Some(client),
            Err(e) => summary.errors.push(MetaError {
                game_id: 0,
                title: "(IGDB login)".into(),
                message: e.to_string(),
            }),
        }
    }

    for (index, game_id) in ids.iter().enumerate() {
        let Some(entry) = repo::get_game(conn, *game_id)? else {
            continue;
        };
        let game = &entry.game;
        progress(MetaProgress {
            index: index + 1,
            total,
            current: game.title.clone(),
        });
        let result = scrape_one(
            conn,
            &fetcher,
            &cache,
            game,
            entry.metadata.clone(),
            igdb_session.as_ref(),
        );
        summary.processed += 1;
        match result {
            Ok(true) => summary.succeeded += 1,
            Ok(false) => summary.skipped += 1,
            Err(e) => {
                summary.failed += 1;
                let _ = repo::mark_metadata_failed(conn, *game_id);
                summary.errors.push(MetaError {
                    game_id: *game_id,
                    title: game.title.clone(),
                    message: e.to_string(),
                });
            }
        }
    }
    Ok(summary)
}

/// Fix a wrong match by hand: use the IGDB entry the user picked.
pub fn fix_match(
    conn: &rusqlite::Connection,
    http: &dyn HttpClient,
    config: &ScrapeConfig,
    game_id: i64,
    igdb_id: i64,
) -> Result<()> {
    let fetcher = Fetcher::new(http, config);
    let cache = Cache::new(&config.cache_dir, config.max_image_bytes);
    let entry = repo::get_game(conn, game_id)?
        .ok_or_else(|| Error::Invalid(format!("unknown game id {game_id}")))?;
    let client = Igdb::authenticate(&fetcher, config)?;
    let pick = client
        .fetch_game(&fetcher, igdb_id)?
        .ok_or_else(|| Error::Meta(format!("IGDB has no game with id {igdb_id}")))?;

    let mut meta = entry.metadata.unwrap_or_default();
    meta.title = pick.name.clone();
    meta.summary = pick.summary.clone();
    meta.genres = pick.genres.clone();
    meta.publishers = pick.publishers.clone();
    meta.developers = pick.developers.clone();
    meta.release_date = pick.release_date.clone();
    meta.cover_url = pick.cover_url.clone();
    meta.background_url = pick.artworks.first().cloned();
    meta.rating_count = pick.rating_count;
    meta.rating = pick.rating;
    meta.artworks = pick.artworks.iter().take(6).cloned().collect();
    meta.series = pick.series.clone();
    meta.video_url = pick.video_url.clone();
    meta.matched_via = Some(MatchVia::Manual);
    meta.match_confidence = Some(1.0);

    if meta.background_url.is_none() {
        meta.background_url = meta.header_url.clone();
    }
    let key = art_key(&entry.game);
    cache_field(&fetcher, &cache, &key, "cover", &mut meta.cover_url);
    cache_field(&fetcher, &cache, &key, "header", &mut meta.header_url);
    cache_field(&fetcher, &cache, &key, "background", &mut meta.background_url);
    for (index, slot) in meta.artworks.iter_mut().enumerate() {
        let mut item = Some(slot.clone());
        cache_field(&fetcher, &cache, &key, &format!("artwork-{index}"), &mut item);
        *slot = item.unwrap_or_default();
    }
    meta.artworks.retain(|url| !url.is_empty());
    meta.fetched_at = now_unix();

    let meta_id = repo::upsert_metadata(conn, &meta)?;
    repo::attach_metadata(conn, game_id, meta_id)?;
    repo::clear_metadata_request(conn, game_id)?;
    Ok(())
}

/// Score one wanted name against an IGDB candidate: its main title and all
/// its alternative names. A candidate with a subtitle after ':' also gets a
/// moderate score when the wanted name matches the part before ':'
/// ("MechWarrior 2" -> "MechWarrior 2: 31st Century Combat").
fn score_candidate(wanted: &str, candidate: &igdb::IgdbGame) -> f64 {
    let mut best = r#match::score(wanted, &candidate.name);
    for alt in &candidate.alternative_names {
        let alt = r#match::clean_alt_name(alt);
        if alt.is_empty() {
            continue;
        }
        // An alternative name only counts on a near-exact hit. A loose
        // fuzzy alt such as "MW4" for Call of Duty must not beat the real
        // game from the folder name.
        let alt_score = r#match::score(wanted, &alt);
        if alt_score >= 0.95 {
            best = best.max(alt_score);
        }
    }
    if best >= 0.99 {
        return best;
    }
    let names = std::iter::once(candidate.name.as_str())
        .chain(candidate.alternative_names.iter().map(|s| s.as_str()));
    for name in names {
        if let Some((base, _)) = name.split_once(':') {
            // 0.95 includes glued words like "MechWarrior" vs "mechwarrior".
            if r#match::score(wanted, base.trim()) >= 0.95 {
                best = best.max(0.72);
            }
        }
    }
    best
}

/// Pick the best IGDB candidate across the game's title and its folder-name
/// aliases. Equal title scores prefer the entry with more IGDB ratings (this
/// skips empty duplicate entries such as an old re-release with the same name).
fn best_igdb_candidate(
    candidates: &[igdb::IgdbGame],
    names: &[String],
) -> (Option<(igdb::IgdbGame, f64)>, Option<(igdb::IgdbGame, f64)>) {
    let mut best_alias: Option<(igdb::IgdbGame, f64)> = None;
    let mut best_normal: Option<(igdb::IgdbGame, f64)> = None;
    for candidate in candidates {
        let title_score = names
            .first()
            .map(|name| score_candidate(name, candidate))
            .unwrap_or(0.0);
        // Folder aliases help when the exe has a codename, but a short folder
        // name like "Dark Sun 2" must not beat a real subtitle match. Only a
        // strong alias match counts.
        let alias_score = names
            .iter()
            .skip(1)
            .map(|name| score_candidate(name, candidate))
            .fold(0.0_f64, f64::max);
        if alias_score >= 0.70 {
            better_candidate(&mut best_alias, candidate, alias_score);
        }
        let normal_score = if alias_score >= 0.70 {
            title_score.max(alias_score)
        } else {
            title_score
        };
        better_candidate(&mut best_normal, candidate, normal_score);
    }
    (best_alias, best_normal)
}

fn better_candidate(best: &mut Option<(igdb::IgdbGame, f64)>, candidate: &igdb::IgdbGame, score: f64) {
    let better = match best {
        None => true,
        Some((current, best_score)) => {
            score > *best_score + 1e-9
                || ((score - *best_score).abs() <= 1e-9
                    && candidate.rating_count.unwrap_or(0) > current.rating_count.unwrap_or(0))
        }
    };
    if better {
        *best = Some((candidate.clone(), score));
    }
}

/// Find an IGDB match for a game. The original title is searched first; when
/// that gives no strong match, spelling variants and the install folder names
/// are tried. Stops early once a confident match is found.
fn find_igdb_match(client: &Igdb, fetcher: &Fetcher, game: &Game) -> Result<Option<(igdb::IgdbGame, f64)>> {
    let title = r#match::clean_title(&game.title);
    let build_name = r#match::is_build_name(&game.title);
    let generic = r#match::is_generic_title(&title);
    let all_aliases = r#match::match_aliases(game.install_dir.as_deref().unwrap_or(""));
    let aliases: Vec<String> = all_aliases
        .iter()
        .filter(|alias| build_name || generic || r#match::alias_is_plausible(&title, alias))
        .cloned()
        .collect();
    let queries = r#match::search_queries(&title, &aliases);
    let title_key = r#match::normalize(&title).replace(' ', "");
    let mut names = vec![title];
    if !aliases.is_empty() {
        // The title related to the folder, so the folder also tells which
        // variant is installed ("MW4" in "...\blackknight" is Black Knight).
        // A folder alias that just repeats the title adds nothing when
        // deeper folders give real names ("dark" inside "1_dark_forces").
        let has_other = all_aliases
            .iter()
            .any(|alias| r#match::normalize(alias).replace(' ', "") != title_key);
        for alias in &all_aliases {
            if has_other && r#match::normalize(alias).replace(' ', "") == title_key {
                continue;
            }
            names.push(alias.clone());
        }
    }
    let short_title = title_key.chars().count() <= 4;
    let prefer_alias = short_title && !aliases.is_empty();
    let mut best: Option<(igdb::IgdbGame, f64)> = None;
    let mut best_alias: Option<(igdb::IgdbGame, f64)> = None;
    for query in queries {
        let candidates = client.search_games(fetcher, &query)?;
        let (found_alias, found_normal) = best_igdb_candidate(&candidates, &names);
        if let Some((candidate, score)) = found_alias {
            better_candidate(&mut best_alias, &candidate, score);
        }
        if let Some((candidate, score)) = found_normal {
            better_candidate(&mut best, &candidate, score);
        }
        if prefer_alias {
            // Short ambiguous titles wait for a folder-alias hit.
            if best_alias.as_ref().map(|(_, s)| *s >= 0.85).unwrap_or(false) {
                break;
            }
        } else if best.as_ref().map(|(_, s)| *s >= 0.85).unwrap_or(false) {
            // A near-exact hit is good enough; skip the remaining fallback queries.
            break;
        }
    }
    // Short exe titles like "MW2", "hr", or "DARK" are ambiguous ("MW2" is
    // also an IGDB alt name for Call of Duty). When a related folder name
    // gives a strong match, trust the folder; otherwise use the title score.
    let chosen = if prefer_alias
        && best_alias
            .as_ref()
            .map(|(_, s)| *s >= 0.70)
            .unwrap_or(false)
    {
        best_alias
    } else {
        best
    };
    Ok(chosen.filter(|(_, score)| *score >= r#match::MATCH_THRESHOLD))
}

/// Tools, emulators, and launchers are not games. They get no IGDB lookup
/// and leave the pending list.
pub fn non_game_reason(game: &Game) -> Option<&'static str> {
    const TOOLS: &[&str] = &[
        "dosbox",
        "dos4gw",
        "autorun",
        "telegram",
        "gamegurumax",
        "godotengine",
        "steamworkscommonredistributables",
        "alpinefactionlauncher",
        "yuzu",
        "pcsx2qt",
        "xemu",
        "gzdoom",
        "ymirsdl3",
        "openjkdf264",
        "crocotile3d",
        "rmg",
        "ssf",
        "atlasgen",
        "dw15",
        "elementviewer",
        "engine",
        "xpdfimport",
        "blenderkitclientwindowsarm64",
        "eregip",
    ];
    let title_compact = r#match::normalize(&game.title).replace(' ', "");
    let raw_title_compact: String = game
        .title
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    // Check the title only: a real game may start through "dosbox.exe" or a
    // "launcher.exe" helper exe, and it must still get its metadata.
    if TOOLS.contains(&title_compact.as_str()) || TOOLS.contains(&raw_title_compact.as_str()) {
        return Some("tool or launcher");
    }
    if title_compact.contains("launcher") || title_compact.contains("redistributable") {
        return Some("tool or launcher");
    }
    None
}

fn scrape_one(
    conn: &rusqlite::Connection,
    fetcher: &Fetcher,
    cache: &Cache,
    game: &Game,
    existing: Option<Metadata>,
    igdb: Option<&Igdb>,
) -> Result<bool> {
    let now = now_unix();
    let had_meta = existing.is_some();
    let mut meta: Option<Metadata> = existing;

    // Tools, emulators, and launchers are not games: clear them from the
    // pending list without an IGDB lookup.
    if !had_meta && non_game_reason(game).is_some() {
        repo::clear_metadata_request(conn, game.id)?;
        return Ok(false);
    }

    // 1. IGDB match.
    if let Some(client) = igdb {
        match find_igdb_match(client, fetcher, game)? {
            Some((pick, score)) => {
                let m = meta.get_or_insert_with(|| Metadata {
                    title: pick.name.clone(),
                    ..Metadata::default()
                });
                m.title = pick.name.clone();
                m.summary = pick.summary.clone();
                m.genres = pick.genres.clone();
                m.publishers = pick.publishers.clone();
                m.developers = pick.developers.clone();
                m.release_date = pick.release_date.clone();
                m.cover_url = pick.cover_url.clone();
                m.background_url = pick.artworks.first().cloned();
                m.rating_count = pick.rating_count;
                m.rating = pick.rating;
                m.artworks = pick.artworks.iter().take(6).cloned().collect();
                m.series = pick.series.clone();
                m.video_url = pick.video_url.clone();
                m.matched_via = Some(MatchVia::Igdb);
                m.match_confidence = Some(score);
            }
            None => {
                if !had_meta {
                    // No IGDB match is final: clear the request so the game
                    // does not stay on the pending list forever. "Refresh
                    // all" retries it later.
                    repo::clear_metadata_request(conn, game.id)?;
                    return Ok(false);
                }
            }
        }
    }

    // 2. Steam fill for Steam games (also the only source without IGDB).
    if game.source == Source::Steam {
        let app_id = game.source_id.trim().to_string();
        if !app_id.is_empty() {
            let details = steam::appdetails(fetcher, &app_id)?;
            match &details {
                Some(details) => fill_from_steam(&mut meta, details, game),
                None => {
                    if meta.is_none() {
                        // The app has no store page (redistributable, tool):
                        // clear it from the pending list.
                        repo::clear_metadata_request(conn, game.id)?;
                        return Ok(false);
                    }
                }
            }
            // Player numbers are optional: a failure here keeps the metadata.
            let current = steam::current_players(fetcher, &app_id).ok().flatten();
            let peak = steamspy::peak_players(fetcher, &app_id).ok().flatten();
            if let Some(m) = meta.as_mut() {
                if current.is_some() || peak.is_some() {
                    if let Some(c) = current {
                        m.player_current = Some(c);
                    }
                    if let Some(p) = peak {
                        m.player_peak = Some(p);
                    }
                    m.players_fetched_at = Some(now);
                    m.player_source =
                        Some(if current.is_some() { "Steam" } else { "SteamSpy" }.into());
                }
            }
        }
    }

    // No data source at hand: keep the game on the "needs metadata" list.
    let Some(mut m) = meta else {
        return Ok(false);
    };

    // 3. Images. Background falls back to the header image when there is no
    //    artwork.
    if m.background_url.is_none() {
        m.background_url = m.header_url.clone();
    }
    let key = art_key(game);
    cache_field(fetcher, cache, &key, "cover", &mut m.cover_url);
    cache_field(fetcher, cache, &key, "header", &mut m.header_url);
    cache_field(fetcher, cache, &key, "background", &mut m.background_url);
    for (index, slot) in m.artworks.iter_mut().enumerate() {
        let mut item = Some(slot.clone());
        cache_field(fetcher, cache, &key, &format!("artwork-{index}"), &mut item);
        *slot = item.unwrap_or_default();
    }
    m.artworks.retain(|url| !url.is_empty());
    m.fetched_at = now;

    let meta_id = repo::upsert_metadata(conn, &m)?;
    repo::attach_metadata(conn, game.id, meta_id)?;
    repo::clear_metadata_request(conn, game.id)?;
    Ok(true)
}

/// Fill empty metadata fields from Steam store details. Creates the metadata
/// row when there is none yet (Steam-only path).
fn fill_from_steam(meta: &mut Option<Metadata>, details: &steam::SteamAppDetails, game: &Game) {
    let m = meta.get_or_insert_with(|| Metadata {
        title: if details.name.is_empty() {
            game.title.clone()
        } else {
            details.name.clone()
        },
        ..Metadata::default()
    });
    if m.title.trim().is_empty() {
        m.title = if details.name.is_empty() {
            game.title.clone()
        } else {
            details.name.clone()
        };
    }
    let is_blank = |s: &Option<String>| s.as_deref().map(str::trim).unwrap_or("").is_empty();
    if is_blank(&m.summary) {
        if let Some(summary) = &details.summary {
            m.summary = Some(summary.clone());
        }
    }
    if m.genres.is_empty() {
        m.genres = details.genres.clone();
    }
    if m.publishers.is_empty() {
        m.publishers = details.publishers.clone();
    }
    if m.developers.is_empty() {
        m.developers = details.developers.clone();
    }
    if is_blank(&m.release_date) {
        if let Some(date) = &details.release_date {
            m.release_date = Some(date.clone());
        }
    }
    if let Some(header) = &details.header_image {
        if !header.is_empty() {
            m.header_url = Some(header.clone());
        }
    }
    if m.matched_via.is_none() {
        m.matched_via = Some(MatchVia::Steam);
        m.match_confidence = Some(1.0);
    }
}

fn is_http(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// Download a URL field into the cache and replace it with the local path.
/// A failed download clears the field so a later refresh can try again.
fn cache_field(
    fetcher: &Fetcher,
    cache: &Cache,
    key: &str,
    kind: &str,
    field: &mut Option<String>,
) {
    let Some(current) = field
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
    else {
        *field = None;
        return;
    };
    if !is_http(&current) {
        return;
    }
    let stem = format!("{kind}_{key}");
    match cache.fetch(fetcher, &current, &stem) {
        Ok(path) => *field = Some(path.to_string_lossy().to_string()),
        Err(_) => *field = None,
    }
}

/// Stable cache key for a game, from its identity.
fn art_key(game: &Game) -> String {
    let key = format!("{}:{}", game.source.as_str(), game.source_id.trim()).to_ascii_lowercase();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Remove simple HTML tags and collapse whitespace (Steam descriptions).
pub(crate) fn strip_html(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::new();
    let mut in_tag = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_tag {
            if c == '>' {
                in_tag = false;
                out.push(' ');
            }
        } else if c == '<' {
            // Only a real tag start counts; a bare "a < b" stays as text.
            let next = chars.get(i + 1).copied();
            if next
                .map(|n| n.is_ascii_alphabetic() || n == '/' || n == '!')
                .unwrap_or(false)
            {
                in_tag = true;
            } else {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_html_tags() {
        assert_eq!(
            strip_html("<p>Portal 2 is a <b>puzzle</b> game.</p>"),
            "Portal 2 is a puzzle game."
        );
        assert_eq!(strip_html("  plain   text "), "plain text");
        // A bare "<" is text, not a tag.
        assert_eq!(strip_html("a < b and c > d"), "a < b and c > d");
        assert_eq!(strip_html("line<br/>break"), "line break");
    }
}
