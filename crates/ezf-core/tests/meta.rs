//! Metadata scraping tests. All network calls go to a fake HTTP client.
//! No test touches the network.

use ezf_core::db;
use ezf_core::meta::http::{HttpClient, HttpError, HttpResponse};
use ezf_core::meta::{self, ScrapeConfig};
use ezf_core::model::*;
use ezf_core::repo;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

const TOKEN: &str = "POST https://id.twitch.tv/oauth2/token";
const IGDB_SEARCH_PORTAL2: &str = "POST https://api.igdb.com/v4/games search \"Portal 2\"";
const IGDB_SEARCH_CONTROL: &str = "POST https://api.igdb.com/v4/games search \"Control\"";
const IGDB_FIELDS: &str = "POST https://api.igdb.com/v4/games fields ";
const STEAM_APPDETAILS_620: &str =
    "GET https://store.steampowered.com/api/appdetails?appids=620";
const STEAM_PLAYERS_620: &str =
    "GET https://api.steampowered.com/ISteamUserStats/GetNumberOfCurrentPlayers/v1/?appid=620";
const STEAMSPY_620: &str = "GET https://steamspy.com/api.php?request=appdetails&appid=620";
const IMG_COVER_PORTAL2: &str =
    "GET https://images.igdb.com/igdb/image/upload/t_cover_big/co_portal2.jpg";
const IMG_ART_PORTAL2: &str =
    "GET https://images.igdb.com/igdb/image/upload/t_1080p/ar_portal2.jpg";
const IMG_HEADER_620: &str =
    "GET https://cdn.cloudflare.steamstatic.com/steam/apps/620/header.jpg";

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ezf-meta-{}-{}-{}",
        name,
        std::process::id(),
        ezf_core::now_unix()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Fake HTTP client: routes are prefix-matched against "METHOD url body".
/// Each route is a queue; the last response repeats when the queue has one
/// item left.
struct FakeHttp {
    routes: Vec<(String, RefCell<Vec<HttpResponse>>)>,
    log: RefCell<Vec<String>>,
}

impl FakeHttp {
    fn new() -> Self {
        Self {
            routes: Vec::new(),
            log: RefCell::new(Vec::new()),
        }
    }

    fn add_raw(&mut self, prefix: &str, status: u16, body: impl Into<Vec<u8>>) -> &mut Self {
        let response = HttpResponse {
            status,
            body: body.into(),
        };
        if let Some((_, queue)) = self.routes.iter().find(|(p, _)| p == prefix) {
            queue.borrow_mut().push(response);
        } else {
            self.routes
                .push((prefix.to_string(), RefCell::new(vec![response])));
        }
        self
    }

    fn add_fixture(&mut self, prefix: &str, file: &str) -> &mut Self {
        let body = std::fs::read(fixtures().join("meta").join(file)).unwrap();
        self.add_raw(prefix, 200, body)
    }

    fn requests(&self) -> usize {
        self.log.borrow().len()
    }

    fn count(&self, needle: &str) -> usize {
        self.log.borrow().iter().filter(|l| l.contains(needle)).count()
    }

    fn handle(&self, method_and_url: &str, body: &str) -> Result<HttpResponse, HttpError> {
        let entry = if body.is_empty() {
            method_and_url.to_string()
        } else {
            format!("{method_and_url} {body}")
        };
        self.log.borrow_mut().push(entry.clone());
        for (prefix, queue) in &self.routes {
            if entry.starts_with(prefix.as_str()) {
                let mut queue = queue.borrow_mut();
                if queue.len() > 1 {
                    return Ok(queue.remove(0));
                }
                if let Some(response) = queue.first() {
                    return Ok(response.clone());
                }
            }
        }
        Err(HttpError::Transport(format!("no fake route for: {entry}")))
    }
}

impl HttpClient for FakeHttp {
    fn get(
        &self,
        url: &str,
        _headers: &[(&str, &str)],
    ) -> Result<HttpResponse, HttpError> {
        self.handle(&format!("GET {url}"), "")
    }

    fn post(
        &self,
        url: &str,
        _headers: &[(&str, &str)],
        _content_type: &str,
        body: Vec<u8>,
    ) -> Result<HttpResponse, HttpError> {
        self.handle(&format!("POST {url}"), &String::from_utf8_lossy(&body))
    }
}

fn config(dir: &Path) -> ScrapeConfig {
    ScrapeConfig::new(dir).with_igdb("cid", "secret").no_wait()
}

fn add_token(http: &mut FakeHttp) {
    http.add_fixture(TOKEN, "igdb_token.json");
}

fn add_portal2_images(http: &mut FakeHttp) {
    http.add_fixture(IMG_COVER_PORTAL2, "tiny.png");
    http.add_fixture(IMG_ART_PORTAL2, "tiny.png");
    http.add_fixture(IMG_HEADER_620, "tiny.png");
}

fn add_steam_portal2_routes(http: &mut FakeHttp) {
    http.add_fixture(STEAM_APPDETAILS_620, "steam_appdetails_620.json");
    http.add_fixture(STEAM_PLAYERS_620, "steam_players_620.json");
    http.add_fixture(STEAMSPY_620, "steamspy_620.json");
}

fn is_png(path: &str) -> bool {
    std::fs::read(path)
        .map(|bytes| bytes.starts_with(&[0x89, b'P', b'N', b'G']))
        .unwrap_or(false)
}

#[test]
fn igdb_test_connection_reports_pass_and_fail() {
    let dir = temp_dir("igdb-test");
    let cfg = config(&dir);

    // Pass: token plus one small games read.
    let mut http = FakeHttp::new();
    add_token(&mut http);
    http.add_raw(
        "POST https://api.igdb.com/v4/games fields id; limit 1;",
        200,
        r#"[{"id":1}]"#,
    );
    assert!(meta::test_igdb_credentials(&http, &cfg).is_ok());
    assert_eq!(http.count("api.igdb.com"), 1);

    // Missing credentials never touch the network.
    let empty = ScrapeConfig::new(&dir);
    assert!(meta::test_igdb_credentials(&http, &empty).is_err());
    assert_eq!(http.count("api.igdb.com"), 1);

    // Bad credentials: the token endpoint refuses (401).
    let mut bad = FakeHttp::new();
    bad.add_raw(TOKEN, 401, r#"{"status":401,"message":"invalid client"}"#);
    let error = meta::test_igdb_credentials(&bad, &cfg).unwrap_err();
    assert!(!error.to_string().is_empty());
}

#[test]
fn steam_game_gets_igdb_steam_fill_players_and_images() {
    let dir = temp_dir("steam-full");
    let conn = db::open_in_memory().unwrap();
    let game = Game::new(Source::Steam, "620", "Portal 2");
    let id = repo::upsert_game(&conn, &game).unwrap();
    assert_eq!(repo::count_needing_metadata(&conn).unwrap(), 1);

    let mut http = FakeHttp::new();
    add_token(&mut http);
    http.add_fixture(IGDB_SEARCH_PORTAL2, "igdb_search_portal2.json");
    add_steam_portal2_routes(&mut http);
    add_portal2_images(&mut http);

    let cfg = config(&dir);
    let mut events = Vec::new();
    let summary = meta::scrape_pending(&conn, &http, &cfg, &mut |p| events.push(p)).unwrap();
    assert_eq!(summary.processed, 1);
    assert_eq!(summary.succeeded, 1);
    assert_eq!(summary.failed, 0);
    assert!(summary.errors.is_empty(), "{:?}", summary.errors);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].index, 1);
    assert_eq!(events[0].total, 1);
    assert_eq!(events[0].current, "Portal 2");

    let m = repo::get_game(&conn, id).unwrap().unwrap().metadata.unwrap();
    assert_eq!(m.title, "Portal 2");
    assert_eq!(m.summary.as_deref(), Some("Portal 2 is a first-person puzzle game."));
    // Genres and publisher come from IGDB (single genre list).
    assert_eq!(m.genres, vec!["Puzzle", "Platform"]);
    assert_eq!(m.publishers, vec!["Valve Corporation"]);
    assert_eq!(m.developers, vec!["Valve Corporation"]);
    assert_eq!(m.release_date.as_deref(), Some("2011-04-19"));
    assert_eq!(m.matched_via, Some(MatchVia::Igdb));
    assert_eq!(m.match_confidence, Some(1.0));
    assert_eq!(m.rating_count, Some(12345));
    assert_eq!(m.player_current, Some(1234));
    assert_eq!(m.player_peak, Some(25000));
    assert_eq!(m.player_source.as_deref(), Some("Steam"));
    assert!(m.players_fetched_at.is_some());
    assert!(m.fetched_at > 0);

    let cover = m.cover_url.clone().expect("cover cached");
    let header = m.header_url.clone().expect("header cached");
    let background = m.background_url.clone().expect("background cached");
    for path in [&cover, &header, &background] {
        assert!(Path::new(path).is_file(), "missing file {path}");
        assert!(is_png(path), "not a PNG: {path}");
        assert!(path.starts_with(&dir.to_string_lossy().to_string()));
    }
    assert!(cover.ends_with(".png"));
    assert_ne!(cover, background, "artwork and cover are separate files");
    assert_ne!(header, background);
    assert_eq!(repo::count_needing_metadata(&conn).unwrap(), 0);

    // Nothing left to do: no more requests.
    let before = http.requests();
    let second = meta::scrape_pending(&conn, &http, &cfg, &mut |_| {}).unwrap();
    assert_eq!(second.processed, 0);
    assert_eq!(http.requests(), before);
    assert_eq!(repo::count_needing_metadata(&conn).unwrap(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn epic_game_uses_igdb_only_and_picks_best_candidate() {
    let dir = temp_dir("epic-igdb");
    let conn = db::open_in_memory().unwrap();
    let game = Game::new(Source::Epic, "Control", "Control");
    let id = repo::upsert_game(&conn, &game).unwrap();

    let mut http = FakeHttp::new();
    add_token(&mut http);
    // The fixture lists "Control 2" first; the matcher must pick "Control".
    http.add_fixture(IGDB_SEARCH_CONTROL, "igdb_search_control.json");
    http.add_fixture(
        "GET https://images.igdb.com/igdb/image/upload/t_cover_big/co_control.jpg",
        "tiny.png",
    );
    http.add_fixture(
        "GET https://images.igdb.com/igdb/image/upload/t_1080p/ar_control.jpg",
        "tiny.png",
    );

    let cfg = config(&dir);
    let summary = meta::scrape_pending(&conn, &http, &cfg, &mut |_| {}).unwrap();
    assert_eq!(summary.succeeded, 1);
    assert_eq!(summary.failed, 0);

    let m = repo::get_game(&conn, id).unwrap().unwrap().metadata.unwrap();
    assert_eq!(m.title, "Control", "must not pick Control 2");
    assert_eq!(m.summary.as_deref(), Some("A game about a building."));
    assert_eq!(m.genres, vec!["Shooter", "Adventure"]);
    assert_eq!(m.publishers, vec!["505 Games"]);
    assert_eq!(m.developers, vec!["Remedy Entertainment"]);
    assert_eq!(m.release_date.as_deref(), Some("2019-08-27"));
    assert_eq!(m.matched_via, Some(MatchVia::Igdb));
    assert_eq!(m.match_confidence, Some(1.0));
    assert_eq!(m.rating_count, Some(4500));
    // No live player numbers for non-Steam games.
    assert_eq!(m.player_current, None);
    assert_eq!(m.player_peak, None);
    assert_eq!(m.player_source, None);
    assert_eq!(m.header_url, None);
    assert!(is_png(m.cover_url.as_deref().unwrap()));
    assert!(is_png(m.background_url.as_deref().unwrap()));
    assert_ne!(m.cover_url, m.background_url);

    // No Steam or SteamSpy requests for an Epic game.
    assert_eq!(http.count("steampowered"), 0);
    assert_eq!(http.count("steamspy"), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn steam_game_without_igdb_creds_gets_steam_data() {
    let dir = temp_dir("steam-only");
    let conn = db::open_in_memory().unwrap();
    let game = Game::new(Source::Steam, "620", "Portal 2");
    let id = repo::upsert_game(&conn, &game).unwrap();

    let mut http = FakeHttp::new();
    add_steam_portal2_routes(&mut http);
    // The header image is fetched twice: once as header, once as the
    // background fallback (no IGDB artwork).
    http.add_fixture(IMG_HEADER_620, "tiny.png");

    let cfg = ScrapeConfig::new(&dir).no_wait();
    let summary = meta::scrape_pending(&conn, &http, &cfg, &mut |_| {}).unwrap();
    assert_eq!(summary.succeeded, 1);
    assert_eq!(summary.failed, 0);
    assert!(summary.errors.is_empty());
    assert_eq!(http.count("api.igdb.com"), 0, "no IGDB call without credentials");
    assert_eq!(http.count("id.twitch.tv"), 0);

    let m = repo::get_game(&conn, id).unwrap().unwrap().metadata.unwrap();
    assert_eq!(m.title, "Portal 2");
    assert_eq!(
        m.summary.as_deref(),
        Some("Portal 2 is a first-person puzzle game."),
        "HTML tags are stripped"
    );
    assert_eq!(m.genres, vec!["Action", "Adventure"]);
    assert_eq!(m.publishers, vec!["Valve"]);
    assert_eq!(m.developers, vec!["Valve"]);
    assert_eq!(m.release_date.as_deref(), Some("Apr 19, 2011"));
    assert_eq!(m.matched_via, Some(MatchVia::Steam));
    assert_eq!(m.match_confidence, Some(1.0));
    assert_eq!(m.cover_url, None);
    assert_eq!(m.player_current, Some(1234));
    assert_eq!(m.player_peak, Some(25000));
    assert_eq!(m.player_source.as_deref(), Some("Steam"));

    let header = m.header_url.clone().expect("header cached");
    let background = m.background_url.clone().expect("background falls back to header");
    assert!(is_png(&header));
    assert!(is_png(&background));
    assert_ne!(header, background, "background is its own cached file");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn glued_title_falls_back_to_spaced_search_and_matches() {
    let dir = temp_dir("glued-title");
    let conn = db::open_in_memory().unwrap();
    let mut game = Game::new(Source::Loose, "path:theforest", "TheForest");
    game.install_dir = Some(r"d:\games\the.forest.v2025.10.03\the forest".into());
    let id = repo::upsert_game(&conn, &game).unwrap();

    let mut http = FakeHttp::new();
    add_token(&mut http);
    // Original glued query finds nothing; the spaced query finds the game.
    http.add_raw(
        "POST https://api.igdb.com/v4/games search \"TheForest\"",
        200,
        r#"[]"#,
    );
    http.add_raw(
        "POST https://api.igdb.com/v4/games search \"The Forest\"",
        200,
        r#"[{"id": 7504, "name": "The Forest", "summary": "Survive in a forest.", "rating_count": 9000}]"#,
    );

    let cfg = config(&dir);
    let summary = meta::scrape_pending(&conn, &http, &cfg, &mut |_| {}).unwrap();
    assert_eq!(summary.succeeded, 1, "{:?}", summary.errors);
    assert_eq!(summary.failed, 0);
    let m = repo::get_game(&conn, id).unwrap().unwrap().metadata.unwrap();
    assert_eq!(m.title, "The Forest");
    assert_eq!(m.match_confidence, Some(1.0));
    assert_eq!(http.count("search \"TheForest\""), 1);
    assert_eq!(http.count("search \"The Forest\""), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_match_clears_the_game_from_the_pending_list() {
    let dir = temp_dir("no-match");
    let conn = db::open_in_memory().unwrap();
    let game = Game::new(Source::Epic, "x", "Mystery Game");
    let id = repo::upsert_game(&conn, &game).unwrap();

    let mut http = FakeHttp::new();
    add_token(&mut http);
    http.add_fixture(
        "POST https://api.igdb.com/v4/games search \"Mystery Game\"",
        "igdb_search_control.json",
    );

    let cfg = config(&dir);
    let summary = meta::scrape_pending(&conn, &http, &cfg, &mut |_| {}).unwrap();
    assert_eq!(summary.succeeded, 0);
    assert_eq!(summary.skipped, 1);
    assert_eq!(summary.failed, 0);
    assert!(summary.errors.is_empty(), "{:?}", summary.errors);

    let entry = repo::get_game(&conn, id).unwrap().unwrap();
    assert!(entry.metadata.is_none());
    assert_eq!(repo::count_needing_metadata(&conn).unwrap(), 0);

    // Refresh all asks again, so a later IGDB entry can still be found.
    meta::refresh_all(&conn).unwrap();
    assert_eq!(repo::count_needing_metadata(&conn).unwrap(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn alternative_names_match_games_with_subtitled_igdb_titles() {
    let dir = temp_dir("alt-names");
    let conn = db::open_in_memory().unwrap();
    let game = Game::new(Source::Loose, "path:fallout", "Fallout");
    let id = repo::upsert_game(&conn, &game).unwrap();

    let mut http = FakeHttp::new();
    add_token(&mut http);
    // IGDB has no game named just "Fallout"; the game is
    // "Fallout: A Post Nuclear Role Playing Game" with alt name "Fallout".
    http.add_raw(
        "POST https://api.igdb.com/v4/games search \"Fallout\"",
        200,
        r#"[{"id": 13, "name": "Fallout: A Post Nuclear Role Playing Game", "alternative_names": [{"name": "Fallout"}], "summary": "A classic RPG.", "rating_count": 672}]"#,
    );

    let cfg = config(&dir);
    let summary = meta::scrape_pending(&conn, &http, &cfg, &mut |_| {}).unwrap();
    assert_eq!(summary.succeeded, 1, "{:?}", summary.errors);
    let m = repo::get_game(&conn, id).unwrap().unwrap().metadata.unwrap();
    assert_eq!(m.title, "Fallout: A Post Nuclear Role Playing Game");
    assert_eq!(m.match_confidence, Some(1.0));
    assert_eq!(repo::count_needing_metadata(&conn).unwrap(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tools_and_launchers_leave_the_pending_list_without_lookup() {
    let dir = temp_dir("non-game");
    let conn = db::open_in_memory().unwrap();
    let game = Game::new(Source::Loose, "path:dos4gw", "DOS4GW");
    let id = repo::upsert_game(&conn, &game).unwrap();

    let mut http = FakeHttp::new();
    add_token(&mut http);
    // No search route: an IGDB lookup would fail with a transport error.
    let cfg = config(&dir);
    let summary = meta::scrape_pending(&conn, &http, &cfg, &mut |_| {}).unwrap();
    assert_eq!(summary.skipped, 1);
    assert_eq!(summary.failed, 0);
    assert!(summary.errors.is_empty(), "{:?}", summary.errors);
    assert!(repo::get_game(&conn, id).unwrap().unwrap().metadata.is_none());
    assert_eq!(repo::count_needing_metadata(&conn).unwrap(), 0);
    assert_eq!(http.count("api.igdb.com"), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn request_failure_is_retried_then_succeeds() {
    let dir = temp_dir("retry");
    let conn = db::open_in_memory().unwrap();
    let game = Game::new(Source::Epic, "Control", "Control");
    let id = repo::upsert_game(&conn, &game).unwrap();

    let mut http = FakeHttp::new();
    add_token(&mut http);
    // First search call fails with 500, second one returns the fixture.
    http.add_raw(IGDB_SEARCH_CONTROL, 500, b"server error".to_vec());
    http.add_fixture(IGDB_SEARCH_CONTROL, "igdb_search_control.json");
    http.add_fixture(
        "GET https://images.igdb.com/igdb/image/upload/t_cover_big/co_control.jpg",
        "tiny.png",
    );
    http.add_fixture(
        "GET https://images.igdb.com/igdb/image/upload/t_1080p/ar_control.jpg",
        "tiny.png",
    );

    let cfg = config(&dir);
    let summary = meta::scrape_pending(&conn, &http, &cfg, &mut |_| {}).unwrap();
    assert_eq!(summary.succeeded, 1);
    assert_eq!(summary.failed, 0);
    assert_eq!(
        http.count("api.igdb.com/v4/games"),
        2,
        "one failed try plus one retry"
    );
    assert!(repo::get_game(&conn, id).unwrap().unwrap().metadata.is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_or_too_large_images_do_not_fail_the_metadata() {
    // Bad image bytes: the cover is dropped, the other fields are saved.
    let dir = temp_dir("bad-image");
    let conn = db::open_in_memory().unwrap();
    let game = Game::new(Source::Steam, "620", "Portal 2");
    let id = repo::upsert_game(&conn, &game).unwrap();

    let mut http = FakeHttp::new();
    add_token(&mut http);
    http.add_fixture(IGDB_SEARCH_PORTAL2, "igdb_search_portal2.json");
    add_steam_portal2_routes(&mut http);
    http.add_raw(IMG_COVER_PORTAL2, 200, b"this is not an image".to_vec());
    http.add_fixture(IMG_ART_PORTAL2, "tiny.png");
    http.add_fixture(IMG_HEADER_620, "tiny.png");

    let cfg = config(&dir);
    let summary = meta::scrape_pending(&conn, &http, &cfg, &mut |_| {}).unwrap();
    assert_eq!(summary.succeeded, 1);
    assert_eq!(summary.failed, 0);
    let m = repo::get_game(&conn, id).unwrap().unwrap().metadata.unwrap();
    assert_eq!(m.cover_url, None, "bad cover is not saved");
    assert!(is_png(m.background_url.as_deref().unwrap()));
    assert!(is_png(m.header_url.as_deref().unwrap()));
    assert_eq!(m.summary.as_deref(), Some("Portal 2 is a first-person puzzle game."));

    // Size cap: tiny.png is 67 bytes; with a cap of 8 no image is kept.
    let dir2 = temp_dir("big-image");
    let conn2 = db::open_in_memory().unwrap();
    let game2 = Game::new(Source::Epic, "Control", "Control");
    let id2 = repo::upsert_game(&conn2, &game2).unwrap();
    let mut http2 = FakeHttp::new();
    add_token(&mut http2);
    http2.add_fixture(IGDB_SEARCH_CONTROL, "igdb_search_control.json");
    http2.add_fixture(
        "GET https://images.igdb.com/igdb/image/upload/t_cover_big/co_control.jpg",
        "tiny.png",
    );
    http2.add_fixture(
        "GET https://images.igdb.com/igdb/image/upload/t_1080p/ar_control.jpg",
        "tiny.png",
    );
    let mut cfg2 = config(&dir2);
    cfg2.max_image_bytes = 8;
    let summary2 = meta::scrape_pending(&conn2, &http2, &cfg2, &mut |_| {}).unwrap();
    assert_eq!(summary2.succeeded, 1);
    let m2 = repo::get_game(&conn2, id2).unwrap().unwrap().metadata.unwrap();
    assert_eq!(m2.cover_url, None);
    assert_eq!(m2.background_url, None);
    assert_eq!(m2.genres, vec!["Shooter", "Adventure"]);

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn refresh_one_and_refresh_all_fetch_again_and_keep_prefs() {
    let dir = temp_dir("refresh");
    let conn = db::open_in_memory().unwrap();
    let a = repo::upsert_game(&conn, &Game::new(Source::Steam, "620", "Portal 2")).unwrap();
    // Second game: an Epic game with no IGDB data; it stays skipped.
    let b = repo::upsert_game(&conn, &Game::new(Source::Epic, "other", "Other Game")).unwrap();

    let mut http = FakeHttp::new();
    add_token(&mut http);
    http.add_fixture(IGDB_SEARCH_PORTAL2, "igdb_search_portal2.json");
    http.add_fixture(
        "POST https://api.igdb.com/v4/games search \"Other Game\"",
        "igdb_search_portal2.json",
    );
    add_steam_portal2_routes(&mut http);
    add_portal2_images(&mut http);

    let cfg = config(&dir);
    let first = meta::scrape_pending(&conn, &http, &cfg, &mut |_| {}).unwrap();
    assert_eq!(first.succeeded, 1);
    assert_eq!(first.skipped, 1, "Other Game has no match");
    let meta_id = repo::get_game(&conn, a).unwrap().unwrap().metadata.unwrap().id;
    repo::set_interest(&conn, a, 4).unwrap();

    // Refresh one game. Other Game left the pending list on no match.
    meta::refresh_one(&conn, a).unwrap();
    assert_eq!(repo::count_needing_metadata(&conn).unwrap(), 1, "a refreshed");
    let second = meta::scrape_pending(&conn, &http, &cfg, &mut |_| {}).unwrap();
    assert_eq!(second.succeeded, 1);
    assert_eq!(second.processed, 1);
    let entry = repo::get_game(&conn, a).unwrap().unwrap();
    assert_eq!(entry.metadata.as_ref().unwrap().id, meta_id, "same metadata row");
    assert_eq!(entry.prefs.interest, 4, "prefs kept across refresh");
    assert_eq!(entry.metadata.as_ref().unwrap().player_current, Some(1234));

    // Refresh all: both games are asked again.
    let asked = meta::refresh_all(&conn).unwrap();
    assert_eq!(asked, 2);
    assert_eq!(repo::count_needing_metadata(&conn).unwrap(), 2);
    // b is Epic: no IGDB match in the route? It matches Portal 2 by
    // threshold? No: "Other Game" vs "Portal 2" is far below the threshold.
    let _ = b;

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fix_match_uses_the_chosen_igdb_entry() {
    let dir = temp_dir("fix-match");
    let conn = db::open_in_memory().unwrap();
    let id = repo::upsert_game(&conn, &Game::new(Source::Epic, "wrong", "Wrong Title")).unwrap();

    let mut http = FakeHttp::new();
    add_token(&mut http);
    http.add_fixture(IGDB_FIELDS, "igdb_search_portal2.json");
    http.add_fixture(IMG_COVER_PORTAL2, "tiny.png");
    http.add_fixture(IMG_ART_PORTAL2, "tiny.png");

    let cfg = config(&dir);
    meta::fix_match(&conn, &http, &cfg, id, 75).unwrap();

    let m = repo::get_game(&conn, id).unwrap().unwrap().metadata.unwrap();
    assert_eq!(m.title, "Portal 2");
    assert_eq!(m.genres, vec!["Puzzle", "Platform"]);
    assert_eq!(m.release_date.as_deref(), Some("2011-04-19"));
    assert_eq!(m.matched_via, Some(MatchVia::Manual));
    assert_eq!(m.match_confidence, Some(1.0));
    assert!(is_png(m.cover_url.as_deref().unwrap()));
    assert!(is_png(m.background_url.as_deref().unwrap()));
    assert_eq!(repo::count_needing_metadata(&conn).unwrap(), 0);
    assert_eq!(http.count("where id = 75"), 1);

    let _ = std::fs::remove_dir_all(&dir);
}
