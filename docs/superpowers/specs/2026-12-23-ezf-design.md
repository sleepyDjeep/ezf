# EZF (EZFrontend) — Design

Date: 2026-12-23
Status: Draft for review

## 1. Intent and why

EZF is a desktop game hub for one PC. It finds every game on the machine — from
Steam, Epic, GOG, and loose installs on any drive — and shows them in one
place. The user picks a game by cover art and launches it.

The feel is like Batocera: big art, full-screen focus, a couch-friendly hub.
The difference is customization. The user picks layouts, browsing modes,
game art, backgrounds, and themes without touching code.

Rust and egui keep the app small in memory, fast to start, and quick to draw.

## 2. Goals

- Find installed games from Steam, Epic, GOG, and loose installs on all drives.
- Start any listed game from EZF.
- Search games and sort or filter them by genre, publisher, release date, and
  the user's own interest rating.
- Scrape descriptions, genres, publishers, release dates, cover art, and
  player counts once per game. Save them on the PC. Work offline after that.
- Make controller navigation the main path on every screen. Mouse and keyboard
  also work.
- Let the user choose per view: list or tile layout, scrolling list or
  carousel.
- Let the user set custom cover art and a custom background for any game.
- Themes live in plain text files. The app has a simple theme editor screen.

## 3. Non-goals (v1)

- Buying, downloading, or installing games from stores.
- Live store sync. Data is scraped on demand and refreshed by the user.
- Emulators and ROM systems. EZF covers PC games only.
- Play-time tracking. (Last launch time and launch count are tracked.)
- Cloud sync, accounts, social features, achievements.
- Platforms other than Windows. The code stays portable, but v1 targets
  Windows only.

## 4. Anti-goals (failure even if it works)

- Heavy memory use, slow start, or stutter while browsing.
- Any screen or action that needs a mouse.
- Themes that only a programmer can edit.
- Losing user data (ratings, custom art, themes) on rescan.
- Writing to store folders or store databases. Stores are read-only to EZF.

## 5. Constraints

- Language: Rust. UI: egui with eframe, plus egui-pad for gamepad focus
  (built on gilrs).
- Data starts in a local SQLite database (rusqlite). Art cache and themes are
  plain files in the same user data folder.
- Network calls use reqwest. Scraping runs in a worker thread, never blocking
  the UI.
- Metadata sources:
  - IGDB — free for non-commercial use. Needs a Twitch client ID and secret
    from the user. Rate limit: 4 requests per second.
  - Steam store appdetails endpoint — free, no key. Undocumented and can
    throttle. Used for Steam games where the app ID is known.
  - Steam current-player endpoint — free, no key.
  - SteamSpy — player estimate and peak numbers.
  - Epic has no public API. Epic games are matched through IGDB.
- Sources can change or throttle. EZF must treat them as unreliable: cache
  everything, retry with backoff, and never block the library on a failed
  scrape.

## 6. Approaches considered

- **A. egui + egui-pad (chosen).** Draws its own UI in Rust. Custom drawing
  makes tile grids, carousels, and art easy. egui-pad adds gamepad focus
  (D-pad or stick moves focus, A activates, B goes back, focus groups).
  Themes are data files. Memory about 30 MB on Windows. Trade-off: no visual
  designer; we build the theme editor screen.
- **B. Slint.** Markup with live preview, about 10 MB memory. Only does Tab
  focus, so directional gamepad focus and carousels are manual work. Themes
  are close to code, which works against the customization goal.
- **C. GPUI.** Fastest drawing. Young API, small ecosystem, no gamepad focus
  helper. Too much risk for one developer.
- **Rejected: Tauri.** Ships a browser engine, about 127 MB memory. Works
  against "lightweight and responsive".

## 7. Main screen sketch

```
+--------------------------------------------------------------+
|  [All] [Steam] [Epic] [GOG] [Loose]   [Search...]   [Modes]  |
|                                                              |
|   ........... blurred or dimmed background of focus game ... |
|                                                              |
|     +--------+   +--------+   +--------+   +--------+        |
|  <  | cover  |   | cover  |   | cover  |   | cover  |  >     |
|     | FOCUS  |   |        |   |        |   |        |        |
|     +--------+   +--------+   +--------+   +--------+        |
|                                                              |
|   DARK SOULS III                                             |
|   Action RPG · FromSoftware · 2016 · 12,400 players · *****  |
|   [A] Play   [X] Details   [Y] Sort   [LB/RB] Switch view    |
+--------------------------------------------------------------+
```

The tile grid and scrolling list use the same focus model and the same info
strip. Only the arrangement changes.

## 8. Design

### 8.1 Project shape

- `ezf-core` crate: library with no UI code. Scanners, metadata, database,
  launcher, theme and settings model.
- `ezf` crate: the egui app. Screens, input mapping, drawing, theme editor.

Core is testable without a window, and the app can later add other frontends.

### 8.2 Data model (SQLite)

- **games**: id, title, source (Steam | Epic | GOG | Loose | Manual),
  source_id (Steam app ID, Epic app name, GOG ID, or a path hash for loose and
  manual), install_dir, exe_path, launch_target, drive, size_bytes, added_at,
  last_launched_at, launch_count, hidden (bool), missing (bool), metadata_id.
- **metadata**: id, title, summary, genres (JSON list), publishers (JSON
  list), developers (JSON   list), release_date, cover_url, header_url, background_url,
  player_current, player_peak, player_source, players_fetched_at,
  matched_via (IGDB | Steam | manual), match_confidence, fetched_at.
- **user_prefs**: game_id, interest (0–5 stars, 0 = unrated), custom_cover
  path, custom_background path.
- **settings**: key/value (layout per view, scan roots, credentials, active
  theme).
- **Rating and custom art are keyed by game identity**, not by scan run. A
  rescan never deletes user data. Games that vanish are marked `missing`, not
  deleted.

### 8.3 Library scanner

Store reads are read-only.

- **Steam**: read `libraryfolders.vdf` for library paths, then read each
  `appmanifest_*.acf` for app ID, name, install folder, size. Launch with
  `steam://rungameid/<appid>`.
- **Epic**: read the launcher's manifest files
  (`ProgramData/Epic/EpicGamesLauncher/Data/Manifests/*.item`, JSON) for app
  name, display name, install path, size. Launch with the Epic launcher URI
  `com.epicgames.launcher://apps/<AppName>?action=launch&silent=true`.
- **GOG**: find `goggame-*.info` files in the game folders of known GOG
  locations and of scanned drives. These files hold the game ID, name, and
  play tasks (exe path and arguments). Launch the exe directly. If GOG Galaxy
  is installed, its install folders are also read as a starting point.
- **Loose installs**: scan user-chosen drive roots (all fixed drives by
  default) for `.exe` files. Ignore system folders, installers, redistributables,
  uninstallers, and known store launcher executables. A candidate is shown as
  "needs review" with its folder and exe name. The user confirms it as a game
  (optionally picks the right exe) or dismisses it. Confirmed loose games stay
  confirmed across rescans by path. Dismissed candidates are remembered too
  (a dismissed-paths table), so rescans do not ask again. Settings has a list
  of dismissed candidates to undo a dismissal.
- **Manual add**: the user picks an exe and types a title. This is the
  fallback for anything the scanner misses.
- Scanning runs in a worker thread with progress shown in the UI. Rescan is
  incremental: unchanged games keep their ID and data.

[Call] The game launch for Steam and Epic goes through the store URI so the
store client can handle DRM and overlays. A direct-exe launch is not offered
in v1.

### 8.4 Metadata scraping

[Call] IGDB is the one metadata source for every game, Steam games included.
This keeps one genre list across the whole library (Steam says "RPG", IGDB
says "Role-playing (RPG)"; one list avoids two buckets for one genre).

Matching order per game:

1. Any game: search IGDB by title, take the best match, and store the
   confidence score.
2. Steam game: the Steam appdetails endpoint by app ID fills any field IGDB
   left empty, and gives the header image and store details.
3. The user can fix any wrong match from the game's details screen by searching
   and picking the right entry.

Fields saved: summary, genres, publishers, developers, release date, cover
and header art URLs, background art URL, IGDB rating count.

Background art: scrape the IGDB artworks (landscape art) for each game and
pick one as the background. If a game has no artwork, fall back to its header
image. A user-set custom background always wins.

Player counts: for games with a Steam app ID, fetch current players from the
Steam endpoint and peak/estimate from SteamSpy. For others, store the IGDB
rating count and leave current players empty. Each number keeps its source
name and fetch time, and the UI shows them as "last fetched <date>".

IGDB credentials: the user enters a Twitch client ID and secret in Settings,
with short instructions. Steam games still get store data without IGDB.
Without credentials, non-Steam games stay on basic local data (title, path).

Behaviour: one worker thread, rate-limited (IGDB max 4 per second, gentle on
Steam), retries with backoff, progress in the UI, resumable. A failed scrape
marks the game "needs metadata" and never blocks browsing. Art is downloaded
to the local cache folder; the database stores the cache path.

Refresh: the user can refresh one game or all games. No background polling.

### 8.5 Launching

Start the game from its launch target, then minimize the EZF window and
record the launch. If the start fails, show a short error with the reason.
EZF does not wait for or watch the game process in v1.

### 8.6 Input and focus

- All input becomes a small set of actions: Move (left/right/up/down),
  Accept, Back, Menu, Previous view, Next view.
- Sources: gamepad via egui-pad/gilrs, arrow keys and Enter/Escape as the
  keyboard path, mouse clicks (a click also moves focus to the clicked item).
- Focus is always visible: the focused item is scaled up and gets the theme's
  focus color. Scrolling follows focus.
- Every screen, including settings and the theme editor, is fully usable by
  gamepad. Text entry is the only place where a keyboard is required; gamepad
  text entry uses egui-pad's TV-style fields.
- Moving the mouse does not steal focus from the gamepad. The last device
  used decides the current hints shown.
- [Call] egui-pad is new. If it falls short, the fallback is a thin focus
  layer of our own on top of gilrs.

### 8.7 Screens

- **Library (home)**: left sidebar with views (All, Steam, Epic, GOG, Loose,
  Hidden), top bar with search and sort, main area with the chosen layout,
  bottom info strip for the focused game, button hints.
  [Call] Genre and publisher are filters inside the current view, not sidebar
  views. They narrow the current list; the view's saved layout stays. The
  Hidden view lists hidden games so the user can unhide them. Search covers
  title, publisher, and genre.
- **Game details**: big cover, art override buttons, summary, genres,
  publishers, developer, release date, player counts with source and date,
  interest stars, match fix, refresh, hide, launch.
- **Sort and filter**: overlay from the library. Sort by title, release date,
  publisher, genre, interest, last played, recently added. Interest sorts
  rated games first, highest first, unrated last.
- **Settings**: scan roots, rescan, dismissed candidates (undo), IGDB
  credentials, metadata refresh, layout choices per view, active theme,
  window mode.
- **Startup**: EZF starts fullscreen. Settings can switch to windowed, and
  the app remembers the last choice.
- **Theme editor**: pick a theme, adjust its values live, save as a new theme,
  reset to default, open the themes folder. Same values as the theme file.

### 8.8 Layouts and browsing modes

[Call] Layout and browsing mode are settings per sidebar view (All, Steam,
Epic, GOG, Loose, Hidden), saved in settings:

- **Tile grid**: rows of covers in a grid, focus moves cell by cell.
- **List**: rows with small cover, title, and key facts, focus moves row by
  row.
- **Carousel**: one horizontal row of covers with the focused one enlarged
  and centered; it shows the focused game's info and background. Vertical
  moves go to the info strip actions.

[Call] The carousel is a browsing mode inside the library, not a separate
boot screen. A "Start in carousel" setting can make it the first thing shown.

### 8.9 Themes and custom art

Theme file: TOML, one file per theme, stored in the user themes folder.
Contents: name, colors (app background, panel, text, muted text, accent,
focus ring, selection fill), font family and sizes, corner radius, background
image path and dim level, tile width/height, list row height, carousel cover
size, and optional per-screen overrides is not needed in v1.

- A theme is a complete set of files and values in one folder. Copying a
  folder copies a theme. Editing colors in a text editor works.
- The built-in default theme ships in the app. The editor saves a user copy.
- Custom game cover: any image file the user picks. It replaces the cover
  everywhere. Custom background: shown behind the library while that game is
  focused, in place of the theme background. User files are referenced by
  path, not copied.
- Missing image or bad theme file: fall back to the default with a short
  warning; never crash.

### 8.10 Files on disk

- `%APPDATA%/EZF/` — `ezf.db`, `art/` (downloaded covers), `themes/`,
  `settings` values in the DB.
- Credentials are stored in the settings table in plain text for v1. The doc
  notes this so the UI can say so. [Call]

## 9. Decisions the user made

- Sources: Steam, Epic, GOG, loose installs on all drives.
- Metadata may be fetched once and cached; it does not need to be live.
- Controller-first navigation, with mouse and keyboard beside it.
- Layouts: list and tile; browsing: scrolling list and carousel.
- Custom game art, custom backgrounds, and an easy theme path.
- UI toolkit: egui + egui-pad (approach A).

## 10. Calls made by the builder (check these)

1. Windows only for v1; core stays portable.
2. Steam and Epic launch through store URIs; GOG and loose launch their exe.
3. Play-time tracking is out; only launch count and last launch time.
4. Loose install results need user confirmation before they count as games.
5. IGDB credentials come from the user; Steam data works without them.
6. Player counts keep their source and fetch date; IGDB-only games show
   rating count instead of live players.
7. Interest is a 0–5 star rating; unrated sorts last.
8. Layout and browsing mode are settings per library view; carousel is a
   library mode, with an optional "start in carousel" setting.
9. Themes are one TOML file plus optional assets; credentials stored in plain
   text in the local database for v1.
10. egui-pad is the focus layer, with a gilrs fallback plan.
11. IGDB is the one metadata source for all games, including Steam, so genres
    and publishers share one list. Steam data fills gaps and gives player
    counts.
12. Background art is a scraped IGDB artwork per game, with the header image
    as fallback.
13. Genre and publisher are filters inside the current view, not sidebar
    views. Layout is saved per sidebar view. Hidden games have their own view.
14. Dismissed loose candidates are remembered and can be undone in Settings.
15. EZF starts fullscreen; windowed is a setting, remembered.
16. Search covers title, publisher, and genre.

## 11. What is left to the builder

- Crate module layout and file names.
- Exact TOML key names and the default theme's values.
- How loose-install ignoring rules are written and tuned.
- Fuzzy matching details for IGDB title search.
- Animation timings, image decoding and cache sizing, and which image formats
  to support (at least PNG and JPG).
- Windows packaging and installer; code signing is out of scope.
- Test plan: unit tests for scanners (with sample manifest files), matcher,
  and database; manual checklist for UI and gamepad.

## 12. Risks

- **egui-pad is young.** Fallback: own focus layer on gilrs.
- **Steam endpoints are undocumented** and can throttle. Mitigation: cache,
  backoff, and Steam data is optional on top of IGDB.
- **IGDB needs Twitch credentials.** Mitigation: clear setup steps; app works
  without them for Steam games.
- **Loose-install detection is guesswork.** Mitigation: review step and manual
  add.
- **Store formats change.** Manifest reading is isolated in the scanner
  module, per store, so one broken store does not break the rest.
