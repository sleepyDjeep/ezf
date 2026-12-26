# EZF — Organizing a Large Library: Find, Group, and Track

Date: 2026-12-24
Status: Draft for review
Builds on: `docs/superpowers/specs/2026-12-23-ezf-design.md`

## 1. Intent and why

The user has about 160 games in EZF and wants the library to be easier to
organize as it grows. Three jobs matter:

- **Find**: get to a game fast when you roughly know what it is (genre, source,
  rating, year, played or not) without scrolling a long grid.
- **Group**: see related games together (a series, or a rule that fills a
  collection by itself) and act on several games at once.
- **Track**: record where you are with a game (status, tags, notes) and see
  your play history for it.

The user chose all three directions (A, B, and C from the brainstorm) and
asked for the order that makes the most sense.

## 2. Goals

- Search covers title, genre, publisher, developer, and (after Phase C) tags.
- Filters combine across categories and allow several values in one category.
- A fast jump to a letter when the grid is sorted by title.
- Each game has a status, optional notes, and any number of tags.
- The details screen shows a game's recent play sessions.
- The library can group games by series from IGDB.
- Users can make smart collections that fill themselves from rules.
- Bulk actions: change status, add to a collection, add a tag, or hide many
  games at once.
- Everything new works with the gamepad, the keyboard, and the mouse.
- Rescans, metadata refreshes, and migrations never delete status, tags,
  notes, collections, or history.

## 3. Non-goals

- Renaming or merging tags (delete and make again for now).
- Duplicate detection or merging the same game from two stores.
- Completion dates, play goals, or time-to-beat.
- Editing or deleting individual play sessions.
- Smart shelves driven by rules; smart shelves stay fixed.
- Reordering Play next (already exists as an ordered queue).
- Achievements, store sync, cloud sync, or platforms other than Windows.

## 4. Anti-goals (failure even if it works)

- Any new control that needs a mouse.
- Old export files that no longer import.
- Status, tags, or notes lost on rescan, metadata refresh, or migration.
- Filtering or grouping that makes the grid slow to draw at about 1,000 games.
- Smart collections that silently drop a game or show a wrong count.

## 5. Constraints

- Rust, egui + egui-pad, SQLite via rusqlite, no new dependencies.
- Migrations are append-only. Current schema is v9. This work adds v10 (C)
  and v11 (B). The existing pre-migration backup in `db::open` covers both.
- Core logic stays in `ezf-core` and is testable without a window. Sorting,
  filtering, grouping, and rule matching are pure functions in the app.
- The OSK handles every new text field (tag name, notes, smart collection
  name).
- Metadata comes from IGDB only; series names need a metadata refresh.
- Export format stays `version: 1`; new fields are optional so old files still
  import and old EZF ignores new fields.

## 6. Order of work and why

The three phases build on each other, so they ship in this order:

1. **Phase A — Find faster.** No schema change. The largest gain per unit of
   work, and it helps right away.
2. **Phase C — Track progress.** Adds status, tags, notes, and play history.
   Phase B's smart rules filter on status and tags, so C must come first.
3. **Phase B — Group and automate.** Adds series grouping, smart collections,
   and bulk select. It needs C's data, and it needs one IGDB metadata refresh
   to fill series names.

Alternatives considered:

- **B first**: smart collections would have no status or tags to filter on,
  so the most useful rules would be missing.
- **All three as one release**: one very large change with two migrations and
  no early relief. Harder to test and to review.
- **A → B → C** (chosen order differs): bulk status changes and status rules
  in B would have to be stubbed until C lands.

## 7. Design

### 7.1 Shared filter model (built in A, reused in C and B)

One filter type serves the library filter overlay and smart collection rules.

```
struct GameFilter {
    sources: Vec<Source>,        // empty = any
    genres: Vec<String>,         // match ANY chosen genre
    publishers: Vec<String>,     // match ANY chosen publisher
    statuses: Vec<GameStatus>,   // added in C; empty = any
    tags: Vec<String>,           // added in C; match ANY chosen tag
    played: PlayedFilter,        // Any | Played | Unplayed
    rating: RatingFilter,        // Any | AtLeast(1..=5) | Unrated
    decade: Option<u32>,         // 1990, 2000, ... shown as "1990s"
    missing_only: bool,
}
```

- Rules combine with AND across categories; within a multi-value category any
  match passes (OR). An empty category adds no restriction.
- `played` uses `launch_count > 0`. `missing_only` keeps games marked missing.
- `decade` matches the release year from metadata (existing `year_of` helper):
  year / 10 * 10 equals the chosen start year. Missing dates fail the filter.
- `rating` reads the user's stars (`prefs.interest`), not the IGDB score.
  `AtLeast(n)` means `interest >= n`; `Unrated` means `interest == 0`.
- Hidden games are excluded as today, except in the Hidden view.
- The existing `LibraryFilter` becomes a thin alias of `GameFilter`. Its
  `is_active`, `clear`, and `summary` helpers cover the new fields. The chip
  row shows one chip per chosen value, each removes only that value, plus a
  `Clear filters` chip when anything is active.

### 7.2 Phase A — Find faster

**Search.** `matches_search` also checks `metadata.developers`. When Phase C
lands, it also checks the game's tag names. Matching stays case-insensitive
substring, as today. The README "Search covers..." lines and the search placeholder are updated.

**Filter overlay.** Each category in the existing sort/filter overlay becomes
a multi-select list (source, genre, publisher) or a small single-choice group
(played: Any / Played / Unplayed; rating: Any / 1★+ .. 5★+ / Unrated; release:
Any plus the decades present in the data; missing: Off / Missing only):

- Accept toggles the focused choice and keeps focus in the overlay.
- Chosen choices show a check mark; the header line shows the active count.
- A `Clear filters` button sits at the top of the overlay.
- B closes the overlay, as today.

**Jump to letter.** When the sort key is Title and the current view shows 40 or
more games, the top bar shows `Jump to letter...`:

- Accept opens a modal grid: `A`..`Z` then `#` (titles starting with a digit
  or symbol).
- Accept on a letter closes the modal, moves focus to the first visible game
  whose title starts with that letter, and scrolls it into view. Letters with
  no game are shown dim and do nothing.
- B or Cancel closes the modal with no change.
- The button is hidden for other sort keys and for shorter lists.

**Data.** No schema change. Filter state stays in memory for the session, as
today.

### 7.3 Phase C — Track progress

**Migration v10.**

```sql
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
```

**Model.**

- `GameStatus { None, Backlog, Playing, Finished, OnHold, Dropped }` with
  labels `No status`, `Backlog`, `Playing`, `Finished`, `On hold`, `Dropped`.
- `UserPrefs` gains `status: GameStatus` and `notes: String`.
- `Tag { id, name, game_count }`; `GameEntry` is unchanged (tag ids are loaded
  with collections as a `HashMap<i64, Vec<i64>>` map or an equivalent lookup
  sent to the UI with `CollectionData`).

**Repo.** New functions: `set_status`, `set_notes`, `list_tags`,
`create_tag`, `delete_tag`, `add_tag_to_game` (creates the tag if the name is
new, case-insensitive), `remove_tag_from_game`, `tag_ids_for_game`,
`all_game_tags`, `list_play_sessions(conn, game_id, limit)`. Name rules for tags:
trimmed, 1..=32 characters, unique ignoring case.

**Details screen.** New sections in this order near the interest stars:

- **Status**: buttons for the five statuses plus `No status`; the current one
  is highlighted. Accept sets it and saves at once.
- **Tags**: one toggle button per existing tag (`✓ name` on the game,
  `+ name` off it) and a `+ New tag...` button that opens the OSK. Saving adds
  the tag to this game. Empty or too-long names show an error line under the
  buttons; a duplicate name reuses the existing tag.
- **Notes**: a single-line text field (up to 500 characters), edited with the
  real keyboard or the OSK (Start). Done or Enter saves; Cancel restores.
- **Play history**: under Playtime. The last 10 sessions for this game, newest
  first, each as `YYYY-MM-DD · 1h 12m` using `playtime_text`. Text when there
  are none: `No sessions yet.` When more exist: `Showing 10 of N sessions.`

**Status on launch (my call, see section 8).** When a tracked game starts and
its status is `None` or `Backlog`, EZF sets the status to `Playing` in the
same worker update that marks the session running. When the game exits, the
status stays as it is. EZF never sets `Finished` or `Dropped` by itself;
finishing a game is the user's call.

**Sidebar views.** Add `Playing` and `Backlog` fixed views after Recent, with
live counts like the other views. `LibraryView::ALL` order becomes All,
Favorites, Recent, Playing, Backlog, Steam, Epic, GOG, Loose, Hidden; so
`VIEW_COUNT` is 10. `layout.playing` and `layout.backlog` settings use the
existing per-view defaults. Hidden games are excluded, as in other views.
The Playing view lists games with status `Playing`. The Backlog view lists
only games with status `Backlog`; it does not list every unplayed game.
Migration v10 writes no status to existing rows, so both views start empty.
The Unplayed filter and shelf still cover unplayed games, and the user can
bulk-set Backlog from a filter or search.

**Filter overlay additions.** Status (multi-select) and tag (multi-select)
categories. Search also checks tags. The info strip and list rows show the
status label when a status is set. Tiles do not change.

**Settings > Tags.** A plain list of every tag with its game count and a
`Delete` button. Delete asks with `Confirm delete` / `Cancel`, then removes the
tag from all games and removes that tag name from every smart collection
rule. The message line reports how many smart collections changed. If a rule
is left with no criteria, the collection matches no games and its view shows
`No rules. Edit rules to choose games.` Rename is not in this phase. Rules
store tag names, not tag ids, so exported rules stay readable and stable.

**Export and import.** Each exported game gains optional `status`, `notes`,
and `tags: [names]`. Import rules (merge, never overwrite or delete):

- `status` is applied only when the local status is `none`.
- `notes` is applied only when local notes are empty.
- Every exported tag name is added to the game, creating the tag if needed.

**OSK.** New text targets: `NewTagName` and `GameNotes`.

### 7.4 Phase B — Group and automate

**Migration v11.**

```sql
ALTER TABLE metadata ADD COLUMN series TEXT;
ALTER TABLE collections ADD COLUMN rules TEXT; -- NULL = manual collection
```

**Series from IGDB.**

- The IGDB field list adds `franchises.name,collections.name`.
- `IgdbGame` and `Metadata` gain `series: Option<String>`: the first
  `collections[].name`, else the first `franchises[].name`, else none. One
  column is enough for grouping; the broader franchise is only a fallback.
- Existing games fill `series` on the next metadata refresh. Refresh all in
  Settings refreshes at the IGDB rate limit (about 40 seconds for 160 games)
  and keeps all user data. The grouping UI shows one hint line when no game in
  the current view has a series: `Series names come from IGDB. Use Refresh all in Settings to fill them.`

**Group by series.**

- The sort/filter overlay gets a `Group by series` row (Off / On), saved as the
  setting `group_series` (`on` / `off`, default off).
- When on and the layout is Tiles or List (not Carousel), the grid is split
  into sections with a header line: series name and count, for example
  `Mass Effect (4)`.
- Groups are ordered A..Z ignoring case. Inside every group, games are ordered
  by release date, oldest first, no date last, then by title A..Z. The sort
  key is paused while grouping is on; the overlay shows the line `Sort is paused while Group by series is on.`
- Games with no series form the last group, `No series`, with the same
  ordering inside it. Empty groups are not drawn.
- Search and filters apply first; only matching games show in groups. Headers
  are not focusable; focus moves through the games in their drawn order.
- A smart or manual collection can be grouped the same way.

**Smart collections.**

- A collection whose `rules` column holds JSON for a `GameFilter` is a smart
  collection. Manual collections keep `rules = NULL` and behave as today.
- Membership is computed when the view is drawn: non-hidden games that pass
  the rules. Nothing is stored, so rescans, refreshes, and status or tag
  changes update the collection by themselves.
- A rule needs at least one criterion; Save shows `Pick at least one rule.`
  when all categories are empty.
- Sidebar: under Collections, a `+ New smart collection` button sits below
  `+ New collection`. Smart collections show a small `auto` label after the
  name and a live count.
- The smart collection editor is a screen like the filter overlay: a name field
  (OSK), the same category toggles as the overlay, and `Save`, `Cancel`, and
  (when editing) `Delete`. Delete asks with `Confirm delete` / `Cancel`.
- A smart collection view shows a single summary line under the top bar, for
  example `Auto · GOG · Unplayed · 4★+`. Search and sort still work on top of
  the rules. The filter button is hidden in a smart collection view, because
  the rules define the view. The top bar has an `Edit rules` button.
- The details screen's `Add to collection` list shows manual collections only.
  When smart collections exist, one muted line says `Smart collections add games by their rules.`
- Export gains a top-level `smart_collections: [{ name, rules }]` list. Import
  creates any smart collection whose name is missing (ignoring case) and
  leaves existing names unchanged. Manual memberships export and import as
  today.

**Bulk select.**

- The tile quick menu gains `Select multiple` (hidden in Carousel). Accept
  enters select mode with the focused game marked.
- In select mode, Accept on a tile marks or unmarks it. Marked tiles draw a
  theme-colored check mark. B leaves select mode and clears marks. Launch,
  quick menu, and details are off while selecting.
- An action bar replaces the chip row above the grid: `N selected`, then
  `Add to collection`, `Set status`, `Add tag`, `Hide`, and `Cancel`.
  - Add to collection: picker with the manual collections; adds all marked
    games, skipping ones already there.
  - Set status: picker with the five statuses plus `No status`.
  - Add tag: picker with existing tags plus `New tag...` (OSK, same name
    rules as Phase C).
  - Hide hides all marked games and removes them from the current view. If no
    marked game stays visible, select mode ends. In the Hidden view the action
    reads `Unhide`.
- Marks stay after an action so several actions can be chained. The message
  line reports `Updated N games.` Each action is one database transaction
  (`set_status_many`, `add_to_collection_many`, `add_tag_many`,
  `set_hidden_many`).

## 8. Decisions made (check these)

1. Order is A → C → B (see section 6).
2. One `GameFilter` type powers both the filter overlay and smart collection
   rules, so a rule behaves exactly like a filter.
3. Filters that combine use AND between categories and OR inside a category.
4. `rating` filters on the user's stars; IGDB score stays a details fact.
5. Jump to letter is a `Jump to letter...` button in the top bar, shown only
   for Title sort with 40 or more games. It is not a new pad shortcut.
6. Statuses are None, Backlog, Playing, Finished, On hold, Dropped. Played or
   unplayed still comes from launch count, not status.
7. Two new sidebar views (Playing, Backlog); the other statuses are reachable
   with the status filter.
8. Tags live in two new tables, status and notes are new `user_prefs` columns.
   Tag rename is out; tag delete lives in Settings > Tags.
9. Notes are a single line up to 500 characters, edited through the OSK.
10. Play history shows the last 10 sessions in local date form.
11. Series is one metadata column: first IGDB collection name, else first
    franchise name. A metadata refresh fills it for existing games.
12. Group by series pauses the sort key and orders inside groups by release
    date, oldest first.
13. Smart collections store their rules only; membership is computed on each
    draw. They do not appear in Add to collection.
14. Bulk select lives in the tile quick menu, not Carousel, and marks stay
    after each action.
15. Export stays at version 1 with optional new fields; import merges and
    never overwrites status, notes, or existing collections.
16. Launching a game moves a `None` or `Backlog` status to `Playing`
    automatically. Exit never changes status.
17. The Backlog view lists only games the user marked Backlog. The migration
    fills no statuses. Bulk select is the fast way to fill it.
18. Deleting a tag also removes its name from smart collection rules. A rule
    left empty matches no games and asks the user to edit it.

## 9. What is left to the builder

- Exact wording of labels and help text where this doc gives only the idea.
- Where the new code lives (new modules for tagging, smart collections,
  grouping) and how UI state is split.
- Focus order details inside the new modals and the select action bar.
- Local date formatting for play sessions (no date library; follow the
  existing `format_date` style, converted to local time).
- Exact SQL for the bulk helpers and the import queries.
- Where the launch-time status change lives in the worker (`mark_session_running`
  or the session-start path) and its tests.
- Test names and manual checklist items; extend the existing manual checklist
  with the new controller flows.

## 10. Checks

- Unit tests in `ezf-core`: migration v10/v11 on an old database, status and
  notes round trip, tag create/reuse/delete and cascade, tags untouched by
  rescan, export/import round trip and old export file, smart collection
  create/edit/delete, IGDB parse of `collections` and `franchises`.
- Unit tests in `ezf`: search over developer and tags, multi-select filter
  rules, jump-to-letter lookup, series grouping order, smart rule matching,
  play-next-style bulk helpers where pure.
- `cargo test -p ezf-core -p ezf`, `cargo check --workspace`,
  `cargo build --release -p ezf`.
- Live check on a copy of `%APPDATA%/EZF/ezf.db` with the database backed up
  first and restored after.

## 11. Risks

- **Large grids with grouping**: drawing headers and checks on every frame
  must stay cheap. Grouping is computed once per change of entries, filter, or
  search, not per tile.
- **IGDB rate limit**: filling series for every game takes about a minute and
  can be interrupted; a game keeps its old metadata until the new fetch
  succeeds.
- **Old exports**: optional fields with serde defaults keep old files valid;
  a test with a stored old export file guards this.
- **More sidebar rows**: 10 fixed views plus collections must still fit a
  1080p screen with pad focus; the sidebar already scrolls or will reuse its
  list layout.
- **Smart collection names vs manual names**: both share the unique
  case-insensitive name space, as collections do today; create rejects a
  duplicate name with a clear message.
