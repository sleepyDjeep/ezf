# EZF — Library Organizing Plan

Date: 2026-12-24
Design: `docs/superpowers/specs/2026-12-24-ezf-library-organizing-design.md`
Builds on: `docs/superpowers/plans/2026-12-24-ezf-followup-plan.md`

This plan builds the approved library organizing design in three phases:

| Phase | Feature | Release | Schema |
|-------|---------|---------|--------|
| A | Find faster: search, multi-select filters, jump to letter | A | none |
| C | Track progress: status, tags, notes, play history | C | v10 |
| B | Group and automate: series, smart collections, bulk select | B | v11 |

Do the phases in order. Do not start the next phase until the phase check
passes. Each phase ends in a build that works.

Current schema is v9. New migrations are new batches at the end of `MIGRATIONS`
in `crates/ezf-core/src/db.rs`. Never edit a shipped batch. The existing
backup-before-migration code in `db::open` protects v10 and v11.

Rules for every phase:

- No new crate dependencies.
- Core logic goes in `ezf-core` or in pure functions at the top of a screen
  module, so it can be tested without a window.
- Every new control works with gamepad, keyboard, and mouse. New text fields
  open the on-screen keyboard (Start).
- Each phase updates `README.md` and the manual checklist in
  `docs/superpowers/checklists/` in the same phase.
- Tests follow the current style: inline `#[cfg(test)] mod tests` for pure
  functions and repo functions, and `crates/ezf-core/tests/followup.rs` (or a
  new `tests/library_org.rs`) for core flow tests.
- Do not test against the real `%APPDATA%/EZF/ezf.db`. For live checks, copy
  it to a temp folder, run against the copy, and delete the copy.

---

## Phase A — Find faster

Goal: find a game fast with combined filters and a letter jump. No schema
change.

### Filter model (`crates/ezf/src/screens/library.rs`)

1. Replace `LibraryFilter` with `GameFilter` (keep `pub type LibraryFilter =
   GameFilter;` so existing call sites and tests compile). Derive `Clone,
   Default, Debug, PartialEq, Serialize, Deserialize`.
   - Fields: `sources: Vec<Source>`, `genres: Vec<String>`, `publishers:
     Vec<String>`, `played: PlayedFilter`, `rating: RatingFilter`, `decade:
     Option<u32>`, `missing_only: bool`. Leave room comments for `statuses`
     and `tags`, added in Phase C.
   - `PlayedFilter { Any, Played, Unplayed }` and `RatingFilter { Any,
     AtLeast(u8), Unrated }`, both `Default = Any`.
   - Helpers: `toggle_source`, `toggle_genre`, `toggle_publisher` (add when
     missing, remove when present), `is_active`, `clear`, `summary`.
   - `FilterChip` enum: `Source(Source)`, `Genre(String)`, `Publisher(String)`,
     `Played`, `Rating`, `Decade`, `Missing`. `chips()` returns one chip per
     active value in a stable order; `remove_chip(chip)` clears only that
     value. Status and tag chip kinds arrive in Phase C.
   - Tests: toggles add and remove, `chips` lists each value, `remove_chip`
     leaves other values in the same category, `summary` text.
2. `matches_filter`: apply the new semantics:
   - AND across categories; OR inside `sources`, `genres`, `publishers`.
   - `played` uses `launch_count > 0`.
   - `rating` reads `entry.prefs.interest`: `AtLeast(n)` passes when
     `interest >= n`; `Unrated` passes when `interest == 0`.
   - `decade` compares `year_of(meta.release_date)` divided by 10. A game with
     no date fails an active decade filter.
   - `missing_only` requires `game.missing`.
   - An entry without metadata still passes source, played, rating, and
     missing filters; it fails an active genre, publisher, or decade filter.
   - Tests for each rule and for AND/OR mixes.
3. `matches_search`: also check `metadata.developers`, case-insensitive
   substring. Update the doc comment. Test a developer-only match.
4. Add `all_decades(entries) -> Vec<u32>` (sorted, from metadata dates) and
   `all_publishers`/`all_genres` stay as they are.

### Filter overlay (`crates/ezf/src/screens/sort_filter.rs`)

5. Change the filter part from single choice to toggle lists:
   - Source: one toggle per `Source::ALL`. No "Any" button needed; empty means
     any.
   - Genre and Publisher: one toggle per value; empty list keeps the current
     "No genres yet" note.
   - Played: Any / Played / Unplayed.
   - Rating: Any / 1★+ / 2★+ / 3★+ / 4★+ / 5★+ / Unrated.
   - Release: Any plus each decade from `all_decades`, shown as "1990s".
   - Missing: Off / Missing only.
   - Accept on a filter option toggles it and keeps the overlay open (remove
     the `CloseOverlay` effect there). Sort options still close the overlay as
     today.
   - Chosen options show `✓` instead of `●`. Header line shows the count of
     active choices.
   - "Clear all filters" stays at the top and in the actions row; it stays in
     the overlay so the user sees the cleared state. "Back to library" closes.
   - Hint line: "Accept toggles a filter. Back closes this panel."

### Chips and jump (`crates/ezf/src/screens/library.rs`)

6. Change the chip row above the grid to draw one removable chip per
   `state.filter.chips()` entry plus `Clear all filters` when any exists.
   Accept on a chip sends the matching `remove_chip`.
7. Add the jump helpers (pure):
   - `jump_available(sort: SortKey, visible_len: usize) -> bool`: true when
     sort is Title and `visible_len >= 40`.
   - `letter_of(title: &str) -> char`: first alphabetic character in upper
     case, else `'#'`.
   - `first_visible_for_letter(entries, state, letter: char) -> Option<i64>`:
     first visible game (in sort order) whose `letter_of` matches; `'#'`
     matches titles that start with a digit or symbol.
   - Tests: title case, leading space, leading digit, empty result for a
     missing letter, and threshold at 39/40.
8. UI for jump:
   - Top bar shows a `Jump to letter...` button only when `jump_available` is
     true.
   - Accept opens a modal (egui `Area`, like the quick menu) with a wrapped
     grid of `A`..`Z` and `#`. Letters with no game are muted and do nothing.
   - Accept on an available letter closes the modal, sets
     `state.pending_game_focus` to the found game id, and clears any other
     pending focus so the grid scrolls to it.
   - Back or Enter on a Cancel button closes the modal with no change.
   - Modal state lives in `LibraryState` (`jump_open: bool`,
     `jump_pending_focus: bool`); no app command needed.
9. README: update the search line (title, genre, publisher, developer), the
   filter and chip text, and add `Jump to letter...` to Shortcuts.

### Check for Phase A

- `cargo test -p ezf-core -p ezf` passes.
- `cargo check --workspace` passes.
- Manual on a copy of the database or the real app: pick GOG, Unplayed, and
  4★+, see each value as its own chip, remove one chip, clear all, and jump to
  letter M with the gamepad.

---

## Phase C — Track progress

Goal: each game has a status, tags, notes, and a play history. Adds sidebar
views Playing and Backlog. Schema v10.

### Core model and migration (`crates/ezf-core`)

1. `model.rs`:
   - `GameStatus { None, Backlog, Playing, Finished, OnHold, Dropped }` with
     `ALL`, `as_str` (`none`, `backlog`, `playing`, `finished`, `on_hold`,
     `dropped`), `parse`, and `label` (`No status`, `Backlog`, `Playing`,
     `Finished`, `On hold`, `Dropped`).
   - `Tag { id: i64, name: String, game_count: i64 }`.
   - `PlaySession { id: i64, game_id: i64, started_at: i64, ended_at:
     Option<i64>, duration_secs: i64 }`.
   - `UserPrefs` gains `status: GameStatus` and `notes: String`; update
     `default_for` and the enum round-trip tests.
2. `db.rs`: append migration **v10** exactly as in design section 7.3
   (`user_prefs.status`, `user_prefs.notes`, `tags`, `game_tags`, index). Add
   a migration test: `open_in_memory` has schema version 10, a fresh game
   prefs row reads `status = none` and empty notes.
3. `repo.rs` prefs:
   - Update `get_prefs` and `set_prefs` for the two new columns. Check every
     other partial `user_prefs` writer (`set_interest`, `set_favorite`,
     `set_custom_cover`, `set_game_bridge`) so none clears status or notes.
   - `set_status(conn, game_id, status)` and `set_notes(conn, game_id, notes)`.
     Notes are trimmed at the ends; more than 500 characters is
     `Error::Invalid("notes are limited to 500 characters")`.
   - `promote_status_on_launch(conn, game_id)`: ensure a prefs row exists,
     then set `status = 'playing'` only when it is `none` or `backlog`. One
     SQL statement with `WHERE status IN ('none','backlog')` after
     `INSERT OR IGNORE INTO user_prefs (game_id) VALUES (?1)`.
   - Tests: status round trip; notes limit and trim; promote changes none and
     backlog to playing, leaves finished, dropped, and on_hold alone; partial
     writers keep status and notes.
4. `repo.rs` tags and sessions:
   - `list_tags(conn) -> Vec<Tag>` with counts, name order ignoring case.
   - `add_tag_to_game(conn, game_id, name, at) -> Result<i64>`: trim name,
     reject empty or more than 32 characters, find a tag by name ignoring
     case or create it, insert into `game_tags` with `INSERT OR IGNORE`,
     return the tag id.
   - `remove_tag_from_game(conn, game_id, tag_id) -> Result<bool>`.
   - `delete_tag(conn, tag_id) -> Result<usize>`: delete the tag (cascade
     removes links); return 0 for now. Phase B extends it to return the
     number of smart collections changed.
   - `tag_ids_for_game(conn, game_id) -> Vec<i64>`;
     `all_game_tags(conn) -> HashMap<i64, Vec<i64>>`.
   - `list_play_sessions(conn, game_id, limit) -> Vec<PlaySession>`, newest
     `started_at` first, only rows with `ended_at IS NOT NULL`.
   - Tests: create and reuse ignoring case, reject empty and over-long names,
     add and remove link, delete tag removes links and leaves games, rescan
     keeps tags and status, done sessions listed in order and limited.

### App commands and OSK (`crates/ezf/src`)

5. `screens/osk.rs`: add `TextTarget::NewTagName` and `TextTarget::GameNotes`
   (ids `new_tag_name`, `game_notes`, labels `New tag name`, `Game notes`) and
   add both to the OSK test list.
6. `app.rs`:
   - Extend `CollectionData` with `tags: Vec<Tag>` and `game_tags:
     HashMap<i64, Vec<i64>>`; `Command::LoadCollections` fills them.
   - New commands: `SetStatus { game_id, status }`, `SetNotes { game_id,
     notes }`, `AddTag { game_id, name }`, `RemoveTag { game_id, tag_id }`,
     `DeleteTag { tag_id }`, `LoadSessions(i64)`.
   - Worker arms call the repo functions, send `Event::Message` for errors and
     short confirmations, and reload the library and collections when a change
     affects the view (status, tags, delete tag). `LoadSessions` sends a new
     `Event::Sessions(Result<Vec<PlaySession>, String>)`.
   - Launch-time status: in `mark_session_running` (the worker update when the
     game process is first seen), call `repo::promote_status_on_launch`.
     Exiting a game sends nothing and changes no status.
   - `TextTarget::NewTagName` and `GameNotes` in `target_text`,
     `set_target_text`, and `finish_osk`: NewTagName Done sends `AddTag` for
     the details game and clears the draft; GameNotes Done sends `SetNotes`.
   - Details state fields: `new_tag_pending: bool`, `tag_error:
     Option<String>`, `notes_draft: String`, `loaded_notes_for: Option<i64>`,
     `sessions: Vec<PlaySession>`, `sessions_for: Option<i64>`.
7. `screens/details.rs`:
   - Extend `draw_details` with `tags: &[Tag]`, `game_tag_ids: &[i64]`, and
     `sessions: &[PlaySession]` (or read them from state and entries passed in
     by app).
   - After the interest stars, draw:
     - **Status**: a wrapped row of buttons for the five statuses plus
       `No status`; the current one uses the active style. Accept pushes
       `LibraryEffect::SetStatus { game_id, status }`.
     - **Tags**: toggle buttons `✓ name` / `+ name` (effect AddTag by name or
       RemoveTag by id), a `+ New tag...` button that pushes
       `LibraryEffect::NewTag`, an error line when `tag_error` is set, and a
       muted `No tags yet.` line when none exist.
     - **Notes**: label, the draft text row (real keyboard editing works as
       with other text fields), `keyboard: Start` hint, and a `Save notes`
       button that pushes `LibraryEffect::SetNotes`. Start opens the OSK with
       `TextTarget::GameNotes`.
     - **Play history** under Playtime: last 10 sessions as
       `YYYY-MM-DD · <playtime_text>`, newest first; `No sessions yet.` when
       empty; `Showing 10 of N sessions.` when more exist. Use a pure helper
       `session_line(session, total) -> String` and test it. Date is local
       date formatted `YYYY-MM-DD` (helper in details.rs, no new crate).
   - New effects in `LibraryEffect`: `SetStatus`, `SetNotes`, `AddTag`,
     `RemoveTag`, `NewTag`. App handles them by sending the commands and, for
     `NewTag`, calling `open_osk(TextTarget::NewTagName)`.
   - When details opens a game, request `<Command::LoadSessions>` once.

### Sidebar views, filters, tags in settings

8. `model.rs` `LibraryView`: add `Playing` and `Backlog` after Recent.
   Update `ALL`, `as_str` (`playing`, `backlog`), and `parse`. `VIEW_COUNT`
   becomes 10. `view_label` gets `Playing` and `Backlog`. Update every match
   on `LibraryView` (app startup arrays, settings keys, tests) until the
   workspace compiles.
   - `in_view`: Playing matches `prefs.status == Playing`; Backlog matches
     `prefs.status == Backlog`; both skip hidden games.
   - Sidebar counts for the two views show the number of matching games
     (hidden excluded).
9. Filters and search (Phase C additions):
   - Add `statuses: Vec<GameStatus>` and `tags: Vec<String>` to `GameFilter`;
     extend `chips()` and `remove_chip` with `FilterChip::Status` and
     `FilterChip::Tag`.
   - `matches_filter`: statuses OR within the category; tags match when the
     game has any chosen tag name (compare ignoring case, names come from the
     `tags` map passed to the filter function or a prepared lookup).
   - `matches_search`: also check the game's tag names.
   - Overlay in `screens/sort_filter.rs`: Status toggles from `GameStatus::ALL`
     except `None`, plus a `No status` toggle that matches `None`; Tag toggles
     from all tags in the library. Both stay open on Accept like other
     filters.
   - Info strip and list rows: append the status label when status is not
     `None`. Tiles do not change.
   - Tests for status and tag matching, search by tag, chips for both.
10. Settings > Tags (`screens/settings.rs`, app worker):
    - Add `tags: Vec<Tag>` to `SettingsInfoData` and load it with the other
      settings data.
    - New section **Tags** under Smart shelves: for each tag, name, game
      count, and `Delete`. First Accept shows `Confirm delete` and `Cancel` in
      that row; Confirm sends `Command::DeleteTag`. When no tags exist, show
      `No tags yet. Add tags on a game's details screen.`
    - After a delete, the worker reloads library and collections so the
      details and filters update. Message: `Tag deleted.` (Phase B adds the
      smart collection count.)

### Export and import

11. `repo.rs` export:
    - `ExportGame` gains `#[serde(default)] pub status: String`,
      `#[serde(default)] pub notes: String`, and `#[serde(default)] pub tags:
      Vec<String>`.
    - Export fills them from prefs and tag names (`status.as_str()`; `none`
      stays `none`).
    - Import: status applies only when the local status is `None` and the
      exported status parses and is not `None`; notes apply only when local
      notes are empty and the exported text is not empty; every tag name is
      added with `add_tag_to_game`.
    - Tests: round trip keeps status, notes, tags; old export JSON without the
      new fields still imports (use a literal old-format JSON string); import
      does not overwrite a local status or notes; adding the same tag twice is
      harmless.

### Docs and check for Phase C

12. README: details screen sections (status, tags, notes, play history), the
    two sidebar views, status and tag filters, Settings > Tags, export/import
    fields, and the launch status rule. Add the new controller flows to the
    manual checklist.

### Check for Phase C

- `cargo test -p ezf-core -p ezf` passes.
- `cargo check --workspace` passes.
- Live on a copy of the database: upgrade from v9 to v10 creates a backup;
  set a status, a tag, and notes; start a Backlog game and see it move to
  Playing; finish a tracked game and see the session in Play history; delete a
  tag in Settings.

---

## Phase B — Group and automate

Goal: group by IGDB series, smart collections with rules, and bulk actions.
Schema v11.

### Core model, migration, and series

1. `model.rs`:
   - Add `series: Option<String>` to `Metadata` (default `None`).
   - Move `GameFilter`, `PlayedFilter`, `RatingFilter`, and `FilterChip` to
     `model.rs` (or a new `crates/ezf-core/src/filter.rs` re-exported from
     `lib.rs`); keep the serde derives. Move the pure matching logic
     (`matches_filter`, `year_of`, the `release_sort_key` date helper) next to
     it as methods or free functions in core. In the app, `library.rs`
     re-exports the names and keeps a thin `matches_filter` wrapper, so the
     overlay and smart rules run the exact same code.
   - Move the filter unit tests with the code; keep the app tests that cover
     chips and search.
2. `db.rs`: append migration **v11**:
   `ALTER TABLE metadata ADD COLUMN series TEXT;`
   `ALTER TABLE collections ADD COLUMN rules TEXT;`
3. `repo.rs` metadata: update `META_COLS`, `META_FIELDS`, `metadata_from_row`,
   and `upsert_metadata` for `series`. Tests: metadata with series round
   trips; metadata without series stays `None`; existing rows from v10 read
   `None`.
4. IGDB (`crates/ezf-core/src/meta/igdb.rs`):
   - `FIELDS` adds `franchises.name,collections.name`.
   - `IgdbGame` gains `series: Option<String>`. `parse_game` picks the first
     non-empty `collections[].name`, else the first `franchises[].name`.
   - Update the fixture tests and add cases: collections present, only
     franchises, neither.
   - `meta/mod.rs`: set `meta.series = pick.series.clone()` in `fix_match`
     and on the normal fetch path where fields are copied from the IGDB
     pick. `fill_from_steam` leaves `series` as it is.
5. Collections model and repo:
   - `Collection` gains `rules: Option<GameFilter>`.
   - `list_collections` reads `rules` and parses JSON (`None` when NULL or
     bad JSON). `create_collection` keeps `rules = NULL`.
   - `create_smart_collection(conn, name, rules, at) -> Result<i64>`: same
     trimmed, unique-ignoring-case name check as manual collections; rejects
     a filter with `is_active() == false` ("a smart collection needs at least
     one rule").
   - `update_collection_rules(conn, id, rules) -> Result<()>`, same active
     check.
   - `delete_tag`: after removing the tag, load all collections with rules,
     remove that tag name (ignoring case) from `tags` in each rule, save the
     changed rules, and return the number of collections changed. A rule that
     becomes empty is stored as-is; matching treats an inactive rule as
     matching no games.
   - Tests: create and update smart rules round trip; empty rule rejected;
     duplicate name rejected against manual and smart names; delete tag cleans
     rules and reports the count; tag name matching ignores case.

### Group by series

6. Pure grouping in `crates/ezf/src/screens/library.rs`:
   - `SeriesGroup { title: String, indices: Vec<usize> }`.
   - `group_by_series(entries, visible: &[usize]) -> Vec<SeriesGroup>`
     (assumes `visible` already passed view, filters, and search):
     - Group key is the trimmed series name in lower case; display title is
       the first spelling seen.
     - Groups sort A..Z ignoring case. Games inside each group sort by release
       date oldest first, missing date last, then title A..Z ignoring case.
     - Games without a series go in one last group `No series`, same inside
       order.
     - Empty groups are never returned.
   - `any_series(entries, visible) -> bool` for the hint line.
   - Tests: order across groups and inside one, missing dates, mixed case
     series names merge, no rows when visible is empty, hint flag.
7. State and UI:
   - `LibraryState` gets `group_series: bool`; app loads it from setting
     `group_series` (`on`/`off`, default off) at startup and passes it in
     `SettingsInfoData`/effects like other settings.
   - Overlay (`sort_filter.rs`) gets a `Group by series` row (Off / On). On
     change: set `state.group_series`, push `SaveSetting { key:
     "group_series", value: "on"|"off" }`, close the overlay. While on, show
     `Sort is paused while Group by series is on.` under the sort options.
   - Grid drawing: when `state.group_series` is on and the layout is Tiles or
     List (not Carousel), draw a group header line `Title (N)` (not
     focusable) before each group's rows, then the existing tile rows or list
     rows for that group's indices. Keep group computation out of per-tile
     code: compute once per draw from `visible`.
   - Hint line above the grid when `group_series` is on and
     `!any_series(entries, visible)`: `Series names come from IGDB. Use
     Refresh all in Settings to fill them.`
   - Carousel ignores grouping.
   - Tests for any pure section/chunk helper added (for example splitting a
     group into rows for the current column count).

### Smart collections UI

8. App and library state:
   - `LibraryEffect`: `NewSmartCollection`, `EditSmartCollection(i64)`,
     `SaveSmartCollection { id: Option<i64>, name: String, rules: GameFilter }`,
     `DeleteSmartCollection(i64)`.
   - Commands: `CreateSmartCollection { name, rules }`,
     `UpdateSmartCollection { id, name, rules }`, `DeleteCollection { id }`
     (reuse `delete_collection`), each reloading collections and sending
     `Event::Message` on error or success.
   - `LibraryState` gets `smart_draft: Option<SmartDraft { id: Option<i64>,
     name: String, rules: GameFilter, error: Option<String>, delete_confirm:
     bool, pending_focus: bool }>`.
   - Sidebar Collections section: after `+ New collection`, add `+ New smart
     collection` (effect NewSmartCollection). A smart collection row shows
     the name, a small `auto` label, and its count computed from the rules.
     Counts: non-hidden games whose entry passes the rules (an inactive rule
     gives 0).
   - `in_current_view`: when `collection_id` is a collection with rules, the
     game passes when `!hidden && rules.is_active() && matches_filter(...)`;
     manual collections keep the membership map.
   - Top bar in a smart collection view: summary line
     `Auto · <rules.summary()>` (or `No rules. Edit rules to choose games.`
     when inactive), `Edit rules` button (EditSmartCollection), and no filter
     button. Search, sort, layout switch, and grouping still work.
   - New screen `screens/smart_collection.rs` drawn for
     `Screen::SmartCollectionEditor`:
     - Heading `New smart collection` or `Edit smart collection`.
     - Name field: real keyboard edits; Start opens OSK target
       `TextTarget::NewSmartName` (new id `new_smart_name`, label `Smart
       collection name`).
     - The same filter toggle controls as the overlay. Extract the toggle
       drawing from `sort_filter.rs` into a shared helper (for example
       `screens/filter_ui.rs` `draw_filter_toggles`) and call it from both
       screens.
     - `Save`: trims name; empty name shows `A smart collection needs a
       name.`; `!rules.is_active()` shows `Pick at least one rule.`; else
       push SaveSmartCollection and return to Library.
     - `Cancel`: Back to Library, no change.
     - When editing: `Delete` → inline `Confirm delete` / `Cancel` → push
       DeleteSmartCollection and return to Library.
   - Details `Add to collection`: list only collections with `rules == None`;
     when any smart collection exists, add the muted line `Smart collections
     add games by their rules.` Pass the collections slice as today; filter
     inside details.rs.
   - OSK: `NewSmartName` in `TextTarget`, app fields, and the OSK tests.
   - Pure tests: smart membership with rules, inactive rules match nothing,
     audit count helper.

### Bulk select

9. State and input (`library.rs`, `app.rs`):
   - `LibraryState` gets `select_mode: bool`, `selected: BTreeSet<i64>`,
     `bulk_picker: Option<BulkPicker>` where `BulkPicker` is `Collection`
     (manual collections), `Status`, or `Tag`.
   - Quick menu: add `Select multiple` as the last action before Cancel, only
     when the focused layout is not Carousel. Accept closes the quick menu,
     sets `select_mode = true`, and inserts the quick-menu game id.
   - While `select_mode`: Accept on a tile marks or unmarks it (add this check
     at the top of `handle_game_activation`); Launch, quick menu, and details
     are off. Marked tiles and list rows draw a theme accent check mark in a
     corner.
   - App back handling for `Screen::Library`: if `state.select_mode`, B leaves
     select mode and clears marks instead of leaving the screen/collection.
   - Action bar above the grid in select mode (replaces the chip row):
     `N selected`, then `Add to collection`, `Set status`, `Add tag`, `Hide`
     (or `Unhide` in the Hidden view), and `Cancel`. Buttons that open a
     picker set `bulk_picker`.
   - Pickers share one modal helper: title, focusable list from
     `EguiPad::group`, Back/Cancel closes. Tag picker includes `New tag...`
     which opens the OSK with a new text target `NewBulkTagName` (the name is
     remembered in app state and applied to the marked games on Done).
   - Effects: `BulkAddToCollection { collection_id, game_ids }`,
     `BulkSetStatus { status, game_ids }`, `BulkAddTag { name, game_ids }`,
     `BulkSetHidden { game_ids, hidden }`.
   - After Hide, remove hidden ids from `selected`; when `selected` is empty,
     leave select mode. Other actions keep the selection.
   - Pure helpers and tests: toggle mark, exit select clears, hide prune, action
     bar label count.
10. Repo bulk functions (`crates/ezf-core/src/repo.rs`), each one
    transaction, returning the number of changed games:
    - `set_status_many(conn, game_ids: &[i64], status) -> Result<usize>`
      (creates missing prefs rows).
    - `add_to_collection_many(conn, collection_id, game_ids, at) ->
      Result<usize>` (skips existing links; rejects a smart collection).
    - `add_tag_many(conn, game_ids, name, at) -> Result<usize>` (find or
      create the tag, link each game, count new links).
    - `set_hidden_many(conn, game_ids, hidden) -> Result<usize>`.
    - Tests for each: counts, idempotent second call, unknown ids ignored or
      rejected consistently (choose ignore for missing game ids).
11. Worker commands: one arm per bulk command, calls the repo function, sends
    `Event::Message(format!("Updated {n} games."))` and reloads the library;
    collection and tag actions also reload collections. Errors go to
    `report_error`.

### Export and import for smart collections

12. `repo.rs`:
    - `LibraryExport` gains `#[serde(default)] pub smart_collections:
      Vec<ExportSmartCollection>` with `ExportSmartCollection { name: String,
      rules: GameFilter }`.
    - Export lists every collection with rules.
    - Import: for each smart collection, if no collection with that name
      exists (ignoring case), create it with the rules if active; leave an
      existing name alone. Manual collection membership stays as today.
    - Tests: smart rules round trip through export/import; old export JSON
      without `smart_collections` still imports; existing name is not
      overwritten; inactive exported rule is skipped.

### Docs and check for Phase B

13. README: Series grouping (and the metadata refresh note), smart collections
    (create, edit, delete, rules, not in Add to collection), bulk select
    actions, export/import of smart rules, and the tag delete cleanup. Add the
    new controller flows to the manual checklist.

### Check for Phase B

- `cargo test -p ezf-core -p ezf` passes.
- `cargo check --workspace` passes.
- `cargo build --release -p ezf` passes.
- Live on a copy of the database: upgrade v10 → v11 creates a backup; run
  Refresh all (needs IGDB credentials and network) and confirm series names
  appear and games group under headers; make a smart collection
  (GOG + Unplayed + 4★+) and confirm its count and summary; delete a tag used
  by a rule and see the rule update; select several games and set status, add
  to a collection, add a tag, and hide them.

---

## Final checks (all phases)

```bash
cargo test -p ezf-core -p ezf
cargo check --workspace
cargo build --release -p ezf
```

## Risks to watch

- **Prefs writers**: `set_prefs` now writes status and notes. Check every
  writer that touches `user_prefs` so partial updates never reset them.
- **Fixed view count**: `VIEW_COUNT` grows to 10. Anything sized by it (startup
  arrays, layout settings, sidebar counts) must compile with the new views.
- **Grid cost with grouping**: compute groups once per draw, never per tile.
- **Old exports**: optional serde fields keep old files valid; keep a literal
  old-format JSON test.
- **IGDB refresh**: filling series needs a network refresh and can be
  interrupted. Games keep old metadata until their fetch succeeds.
- **Live data**: test migrations on a copy of `%APPDATA%/EZF/ezf.db` first.
  Real IGDB refresh needs the user's credentials; report if it cannot run.
- **Gamepad checks**: every new button, picker, and modal needs a pad pass. If
  no pad is connected on this PC, say so in the phase report instead of
  claiming it works.
