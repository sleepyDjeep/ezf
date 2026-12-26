# EZF — Build Plan

Date: 2026-12-23
Design: `docs/superpowers/specs/2026-12-23-ezf-design.md`
Toolchain on this machine: rustc 1.97.1, cargo 1.97.1

The plan builds EZF in small steps. Each phase ends in something that builds
and can be checked. Core logic comes first so it can be tested without a
window. The UI follows, using the core through a small set of commands.

Do the phases in order. Stop at each checkpoint and check before going on.

## Phase 0 — Workspace and early risk spike

Goal: a building workspace, and a first look at egui-pad before we depend on
it in every screen.

1. Create a Cargo workspace:
   - `crates/ezf-core` — library, no UI code.
   - `crates/ezf` — the app binary (egui + eframe + egui-pad).
2. Pin dependencies in the workspace `Cargo.toml`: eframe, egui, egui-pad,
   gilrs, rusqlite (bundled), reqwest (blocking, with json and rustls), serde,
   serde_json, toml, image, anyhow/thiserror, directories, walkdir, fuzzy
   matching crate (e.g. strsim or nucleo-matcher).
3. Spike: a 50-line window with 10 focusable tiles in a grid. Test with the
   gamepad: D-pad/stick moves focus, A selects, B goes back, focus is visible.
   Also test keyboard arrows and Enter, and a mouse click setting focus.
4. If egui-pad cannot do this, stop and report. Fallback is a small focus
   layer on gilrs (design section 8.6).

Done when: `cargo check --workspace` passes, and the spike works on this
machine with a real gamepad or is reported as blocked.

## Phase 1 — Core data layer (`ezf-core`)

Files: `db.rs`, `model.rs`, `settings.rs`, `paths.rs`, `lib.rs`.

1. `paths.rs`: user data folder `%APPDATA%/EZF/` with `ezf.db`, `art/`,
   `themes/`. Make one place that returns these paths; tests can point it at a
   temp folder.
2. `model.rs`: `Source` (Steam, Epic, GOG, Loose, Manual), `Game`, `Metadata`,
   `UserPrefs`, `SortKey`, `Layout`, `BrowsingMode`.
3. `db.rs`: open SQLite, run schema migrations (version table). Tables from
   design 8.2: `games`, `metadata`, `user_prefs`, `settings`, plus
   `dismissed_paths`. Foreign keys on.
4. Repository functions: upsert game by identity (source + source_id, or path
   hash), list games with metadata and prefs joined, set prefs, hide/unhide,
   mark missing, settings get/set.
5. Unit tests: identity is stable across rescans; rescan never drops prefs;
   missing games are marked, not deleted; dismissed paths are remembered.

Done when: `cargo test -p ezf-core` passes.

## Phase 2 — Library scanner (`ezf-core::scan`)

Files: `scan/mod.rs`, `scan/steam.rs`, `scan/epic.rs`, `scan/gog.rs`,
`scan/loose.rs`, `scan/launch.rs` (or `launch.rs` at the crate root).

1. `scan/mod.rs`: one `scan_all(settings, progress_cb)` that runs each enabled
   scanner, collects results, and writes them to the database. Emits progress
   messages (store, count, current item).
2. `steam.rs`: parse `libraryfolders.vdf` and `appmanifest_*.acf` (small VDF
   text parser; do not add a heavy dependency for this). Store app ID, name,
   install folder, size. Launch target: `steam://rungameid/<appid>`.
3. `epic.rs`: read `*.item` JSON manifests from the Epic launcher data folder.
   Store app name, display name, install path, size. Launch target: the Epic
   launcher URI.
4. `gog.rs`: find `goggame-*.info` JSON files in GOG install folders and in
   scanned drives. Read game ID, name, and the first play task (exe + args).
   Launch target: exe + args.
5. `loose.rs`: walk chosen roots for `.exe`. Skip ignored names and folders
   (system folders, uninstallers, redists, installers, store launchers), and
   paths already known from store scans, dismissed paths, and already
   confirmed picks. New candidates go to a review list; confirmed games become
   Loose games. Confirmation is stored so the next scan keeps them.
6. `launch.rs`: start a game by source. Record `last_launched_at` and
   `launch_count`. Return a clear error when the start fails.
7. Fixtures: small sample files for each store format under
   `crates/ezf-core/tests/fixtures/`. Tests for each scanner against the
   fixtures and a temp folder tree. No live store data in tests.

Done when: `cargo test -p ezf-core` passes, and a manual run on this PC finds
the real Steam, Epic, and GOG games and writes them to the database.

## Phase 3 — Metadata scraping (`ezf-core::meta`)

Files: `meta/mod.rs`, `meta/igdb.rs`, `meta/steam.rs`, `meta/steamspy.rs`,
`meta/match.rs`, `meta/cache.rs`.

1. `match.rs`: normalize titles (case, punctuation, articles) and score
   candidates. Tests with tricky pairs (sequels, remasters, subtitles).
2. `igdb.rs`: get a Twitch token from client ID + secret; search games by
   title; fetch a game's fields (summary, genres, publishers, developers,
   release date, cover, artworks, rating count). Respect 4 requests/second.
3. `steam.rs`: appdetails by app ID (fills empty fields, header image) and
   current player count. `steamspy.rs`: peak/estimate by app ID or title.
4. `cache.rs`: download cover, header, and background images into `art/`,
   skip files that already exist, cap file size and validate the image.
5. `meta/mod.rs`: worker that processes games marked "needs metadata" or
   "refresh asked". Order: IGDB match, then Steam fill for Steam games, then
   player counts. Retry with backoff; mark failures; never block. Callbacks
   for progress. User actions: refresh one, refresh all, fix match by hand.
6. Allow injecting a fake HTTP layer in tests so tests never touch the
   network. Recorded JSON fixtures for IGDB and Steam responses.

Done when: `cargo test -p ezf-core` passes. Then a manual run with real IGDB
credentials fills metadata for the real library, and browsing works with the
network off after that.

## Phase 4 — UI shell (`ezf`)

Files: `main.rs`, `app.rs`, `input.rs`, `theme.rs`, `widgets/`.

1. `main.rs`: eframe window, starts fullscreen, window mode remembered.
   Load settings and database; show a simple loading state while the first
   scan runs.
2. `input.rs`: map egui-pad actions and keyboard keys to app actions (Move,
   Accept, Back, Menu, Previous view, Next view). Mouse clicks move focus.
   Track the last device used for button hints.
3. `theme.rs`: load a theme TOML into a `Theme` struct; built-in default theme
   embedded in the binary; fall back to default on a bad file with a warning.
4. `widgets/`: focusable tile, list row, carousel item, button, and hint bar.
   The focused item is scaled and uses the focus color. Theme values only;
   no hard-coded colors in screens.
5. `app.rs`: screen state machine and a simple command queue between UI and
   core workers (scan, scrape) so the UI never blocks.

Done when: `cargo build -p ezf` passes, the window opens fullscreen, and
focus, Accept, and Back work with gamepad and keyboard on a placeholder screen.

## Phase 5 — Library screen

Files: `screens/library.rs`, `screens/sort_filter.rs`.

1. Sidebar views: All, Steam, Epic, GOG, Loose, Hidden. Focus group for the
   sidebar so arrows move inside it first (egui-pad groups).
2. Top bar: search (title, publisher, genre) and sort/filter button. Sort
   overlay: title, release date, publisher, genre, interest, last played,
   recently added. Filter overlay: source, genre, publisher. Interest sort:
   rated first, high to low, unrated last.
3. Layouts per view, saved in settings: tile grid, list, carousel. Carousel
   shows the focused game's background and info. Layout switch with the
   Menu action or from Settings.
4. Info strip: title, genres, top publisher, year, player count, stars.
   Background: the focused game's custom background, else scraped artwork,
   else header, else theme background, dimmed by the theme.
5. Smooth scrolling that follows focus; image loading off the UI thread.

Done when: the real library browses with gamepad and keyboard in all three
layouts, search and sort return correct results, and the carousel updates
art and info as focus moves.

## Phase 6 — Game details and user data

Files: `screens/details.rs`, `screens/review.rs`.

1. Details screen: cover, summary, genres, publishers, developer, release
   date, player counts with source and fetch date, launch count/last launch.
2. Interest stars (0–5) set with left/right; saved on change.
3. Custom cover and custom background: file picker, preview, clear button.
   Missing file falls back with a warning.
4. Actions: Launch (minimize window after start), Refresh metadata, Fix
   match (search IGDB, pick entry), Hide (and Unhide from Hidden view),
   Back.
5. Review screen for loose candidates: list with folder and exe name.
   Accept, pick a different exe in the folder, or Dismiss.

Done when: every action on this screen works with gamepad only, and data
survives an app restart and a rescan.

## Phase 7 — Settings and scraping controls

Files: `screens/settings.rs`.

1. Scan roots list (add/remove folder, choose drives), Rescan button with
   progress and summary.
2. IGDB credentials form with short setup steps; save, test connection, show
   clear pass/fail.
3. Metadata: "needs metadata" count, Refresh all, per-game refresh is on the
   details screen.
4. Dismissed candidates list with Undo.
5. Layout and browsing mode per view; active theme; window mode.

Done when: a fresh user can go from empty database to a full library using
only this screen and the gamepad (credentials typed on keyboard).

## Phase 8 — Theme editor

Files: `screens/theme_editor.rs`, `theme.rs` (save/load).

1. List user themes and the default. Duplicate, rename, delete.
2. Live editing of color, font size, and layout values from the theme file;
   changes redraw at once. Save to the theme folder as TOML.
3. Background image picker and dim slider; "Open themes folder" action.
4. Reset to default.

Done when: a user can change focus color, tile size, and background in the
editor, save, restart the app, and see the same theme.

## Phase 9 — Packaging and checks

1. Image cache handling: skip corrupt files, limit memory for decoded images,
   keep the UI responsive with 1,000+ games.
2. Error report surface: short non-blocking messages for failed launches,
   scans, and scrapes.
3. Manual test checklist (gamepad only, keyboard/mouse only, offline after
   scrape, rescan after moving a game, theme with missing image).
4. Release build: `cargo build --release -p ezf`. Write a short README with
   run steps, IGDB credential steps, and the data folder location.

Done when: `cargo test -p ezf-core`, `cargo check --workspace`, and
`cargo build --release -p ezf` pass, and the manual checklist passes on this
PC.

## Phase order and checks

| Phase | Check |
|-------|-------|
| 0 | `cargo check --workspace`, gamepad spike works |
| 1–3 | `cargo test -p ezf-core`; manual scan and scrape on this PC |
| 4 | `cargo build -p ezf`; gamepad focus on placeholder screen |
| 5–6 | gamepad-only browse, launch, and data persistence |
| 7–8 | full flow from empty database; theme survives restart |
| 9 | tests, workspace check, release build, manual checklist |

## Risks to watch

- egui-pad gaps show up in Phase 0 and Phase 5. The fallback is a small focus
  layer on gilrs.
- Store formats may differ from the fixtures. Keep each store parser in its
  own file, and check the real machine in Phase 2.
- IGDB field names or rate limits may differ from notes. Confirm in Phase 3
  with real credentials.
- A slow loose scan on full drives. Report progress and allow cancel.
