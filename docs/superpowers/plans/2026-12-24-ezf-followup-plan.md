# EZF — Follow-up Plan

Date: 2026-12-24
Builds on: `docs/superpowers/plans/2026-12-23-ezf-build-plan.md`

EZF now has the Midnight Arcade theme, the logo, Favorites, the Recent view, and
the controller bridge. This plan lists the next features in value order. Each
step ends in a build that works. Do the steps in order unless a release note
says otherwise.

Steps 1 and 2 form one release: **Bridge Profiles and Playtime**. Steps 3 and
later are separate releases. Do not start a step until the check for the step
before it passes.

All new settings live in the `settings` table as plain key/value text. All
schema changes are new batches at the end of `MIGRATIONS` in
`crates/ezf-core/src/db.rs`. Never edit a shipped batch.

## Value order at a glance

| Step | Feature | Value | Cost | Release |
|------|---------|-------|------|---------|
| 1 | Per-game bridge profiles | High | Medium | Profiles + Playtime |
| 2 | Process tracking and playtime | High | Medium | Profiles + Playtime |
| 3 | Controller on-screen keyboard | Medium | Medium | Separate |
| 4 | Attract mode and kiosk mode | Medium | Low | Separate |
| 5 | Collections and smart shelves | Medium | Medium | Separate |
| 6 | Per-game launch options and manual add | Medium | Low | Separate |
| 7 | Richer details page | Medium | Medium | Separate |
| 8 | Virtual gamepad output (ViGEm) | High for some | High | Separate |
| 9 | Data safety and recovery | Medium | Low | Separate |
| 10 | Small shortcuts | Low | Low | Separate |

---

## Step 1 — Per-game bridge profiles

Goal: each game can have its own controller-to-keyboard mapping, and the bridge
can turn on only when that game runs. This closes the biggest limit of the
current bridge: one fixed mapping and one global switch.

### Core (`ezf-core`)

1. Add model types in `crates/ezf-core/src/model.rs`:
   - `PadInput`: the pad side. Fixed list: `A`, `B`, `X`, `Y`, `LB`, `RB`,
     `Back`, `Start`, `LStickUp`, `LStickDown`, `LStickLeft`, `LStickRight`,
     `DpadUp`, `DpadDown`, `DpadLeft`, `DpadRight`, `LT`, `RT`,
     `RStickUp`, `RStickDown`, `RStickLeft`, `RStickRight`.
   - `KeyOutput`: what the bridge sends. `Key(u16)` (virtual-key code),
     `MouseLeft`, `MouseRight`, `MouseLook`, `None`. Add `as_str`/`parse`
     helpers for saved text. Use names such as `"Space"`, `"LShift"`,
     `"E"`, `"left_mouse"`, `"mouse_look"`, `"none"`.
   - `BridgeProfile { id, name, builtin, bindings: Vec<(PadInput, KeyOutput)> }`.
     One binding per `PadInput`. `BridgeMode`: `Default`, `On`, `Off`.
   - Add `bridge_profile_id: Option<i64>` and `bridge_mode: BridgeMode` to
     `UserPrefs`. `BridgeMode::parse`/`as_str` round-trip. Add a unit test in
     `enum_strings_round_trip` or a new test.
2. Migration **v5** in `db.rs`:
   ```sql
   CREATE TABLE bridge_profiles (
       id INTEGER PRIMARY KEY AUTOINCREMENT,
       name TEXT NOT NULL UNIQUE,
       builtin INTEGER NOT NULL DEFAULT 0 CHECK (builtin IN (0, 1)),
       bindings TEXT NOT NULL
   );
   ALTER TABLE user_prefs ADD COLUMN bridge_profile_id INTEGER
       REFERENCES bridge_profiles(id) ON DELETE SET NULL;
   ALTER TABLE user_prefs ADD COLUMN bridge_mode TEXT NOT NULL DEFAULT 'default'
       CHECK (bridge_mode IN ('default', 'on', 'off'));
   ```
3. Seed the built-in profile **"Keyboard and mouse"** in v5 SQL with the
   current fixed mapping (WASD, arrows, mouse look, RT/LT, A Space, B Left
   Shift, X E, Y R, LB Q, RB F, Back Tab, Start Escape). This keeps the
   present behavior for every game with no extra setup.
4. Repo functions in `repo.rs`:
   - `list_bridge_profiles`, `get_bridge_profile`, `save_bridge_profile`
     (insert when id is 0, update plus rename otherwise), `delete_bridge_profile`
     (refuse when `builtin`), `duplicate_bridge_profile`.
   - `set_game_bridge(conn, game_id, profile_id, mode)`.
   - Load `bridge_profile_id` and `bridge_mode` with the other prefs in the
     existing joined game query.
   - Tests: seed profile exists; duplicate copies all bindings; delete refuses
     built-in; per-game fields survive a rescan; `ON DELETE SET NULL` clears
     the per-game profile when a custom profile is deleted.

### Bridge runtime (`crates/ezf/src/bridge.rs`)

5. Split the pure mapping out of `win`:
   - Move `desired_keys`, the deadzone helper, and the axis helper above `mod
     win`, behind `#[cfg(windows)]` only where Win32 is needed. Make them take
     a `&Bindings` built from a `BridgeProfile`.
   - Keep one default `Bindings` built from the built-in mapping so tests can
     run on any host.
   - `desired_keys(pad, &bindings)` now reads the key bindings for each pad
     input. `MouseLeft`/`MouseRight` bindings drive the trigger buttons, and
     `MouseLook` bindings drive the right stick.
6. Replace the single `AtomicBool` with shared state:
   - `BridgeState { enabled: bool, profile: Arc<Bindings>, active: bool }` or an
     `AtomicBool` pair plus a `RwLock<Arc<Bindings>>`. Use
     `set_enabled`, `set_bindings`, and `set_active`.
   - `active` is set by the process watcher (Step 2) only while a tracked game
     runs. The thread injects only when `enabled && active`. If no game is
     tracked, keep the current behavior: on when `enabled` and EZF is not in
     front.
7. Forward the profile to the bridge before each launch in `app.rs`. The
   profile order is: game profile if set, else the default profile saved in
   setting `controller_bridge_default_profile` (a profile id), else the
   built-in profile.
8. Tests: default bindings still map like the old fixed mapping; a custom
   binding (`A -> MouseLeft`) changes the result; a `None` binding sends nothing;
   bindings parse and save round-trip.

### UI

9. Settings > Controller bridge:
   - Add a **Profiles** list with New, Duplicate, Rename, Delete, and Edit.
   - Edit opens a new screen `screens/bridge_editor.rs`. It lists each pad input
     in a focusable row. Select a row with A or Enter, then press a key or a
     mouse button on the keyboard (or choose from a short list: letter keys,
     Space, Shift, Ctrl, Tab, Escape, mouse left/right, mouse look, none).
     Arrow keys move focus; right/left changes the output for stick rows
     (for example `W` -> `Up`). Save and Back buttons.
   - Show the built-in profile as read-only; New or Duplicate makes an editable
     copy.
10. Details screen: add a **Controller bridge** section with two rows:
    - Profile: built-in, default, or a chosen profile (left/right cycles).
    - When to use: Default / Always for this game / Off for this game.
    Save on change through a new `Command::SetGameBridge`.
11. Extend `Screen` with `BridgeEditor` and route input so B/Back returns to
    Settings without losing unsaved changes silently (ask with a small
    confirm row or save on Back).
12. README: update the controller bridge section with profiles and the
    per-game switch.

### Check for Step 1

- `cargo test -p ezf-core -p ezf` passes.
- `cargo check --workspace` passes.
- Manual: make a profile that maps A to left mouse, set it for one game, start
  that game, and confirm the button works there and not in another game.

---

## Step 2 — Process tracking and playtime

Goal: EZF knows when a launched game starts and stops. It can then show
playtime, sort by playtime, and turn the bridge off by itself when the game
ends. This step and Step 1 ship together.

### Core (`ezf-core`)

1. Migration **v6** in `db.rs`:
   ```sql
   CREATE TABLE play_sessions (
       id INTEGER PRIMARY KEY AUTOINCREMENT,
       game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
       started_at INTEGER NOT NULL,
       ended_at INTEGER,
       duration_secs INTEGER NOT NULL DEFAULT 0
   );
   CREATE INDEX idx_play_sessions_game ON play_sessions(game_id);
   ALTER TABLE games ADD COLUMN playtime_secs INTEGER NOT NULL DEFAULT 0;
   ```
2. Add `playtime_secs: i64` to `Game` in `model.rs` and to the game row
   query/mapping in `repo.rs`.
3. Repo functions:
   - `start_session(conn, game_id, at) -> i64` (returns session id).
   - `finish_session(conn, session_id, ended_at, duration_secs)`: set the end
     time, the duration, and add the duration to `games.playtime_secs`.
   - `close_open_sessions(conn, at)`: close sessions with `ended_at IS NULL`
     (a crash or power loss). Duration is `max(0, at - started_at)`, capped at
     a sane limit (for example 24 hours) so a stale row cannot add days.
     Call this on app start and before showing playtime.
   - `playtime_by_game` is not needed if `games.playtime_secs` is kept current.
   - Tests: start/finish adds the right seconds; closing an open session adds
     time once; a second close changes nothing; rescan keeps playtime.
4. Add `SortKey::Playtime` in `model.rs` (append to `ALL`; add `"playtime"` to
   `as_str`/`parse` and the round-trip test). Sort high to low, zero last,
   tie-break by title. Add a library sort test.
5. New module `crates/ezf-core/src/process.rs` with no UI code:
   - `tracked_target(game: &Game) -> TrackTarget`: for `Loose`, `Gog`, and
     `Manual`, the exe path from `launch_target`/`exe_path` (strip quotes and
     args with `launch::parse_direct_target`). For `Steam` and `Epic`, the
     install folder (`install_dir`) and the store app id. Steam and Epic start
     through a URI, so EZF cannot get a process id from `spawn`. The watcher
     looks for a process whose exe path is inside `install_dir` instead.
   - `is_running(target: &TrackTarget, snapshot: &[ProcessInfo]) -> bool`, pure
     and testable. Match on exe path prefix (case-insensitive) and name, skip
     processes named after launchers (`steam.exe`, `steamwebhelper.exe`,
     `EpicGamesLauncher.exe`, `EpicWebHelper.exe`, `gog.exe`, `GalaxyClient.exe`).
   - `ProcessInfo { pid: u32, exe_path: String, name: String }`.
   - `snapshot()` behind `#[cfg(windows)]`, using `CreateToolhelp32Snapshot`,
     `Process32FirstW`/`Process32NextW`, and `OpenProcess` +
     `QueryFullProcessImageNameW` through `extern "system"` declarations, the
     same way `bridge.rs` calls XInput. No new crate. On other hosts, return an
     empty list. Unit tests for the matching rules use hand-built snapshots.
   - `WatchOutcome { state: Idle | Starting | Running | Exited }` with a small
     state machine: after launch, `Starting` for up to N seconds (wait for the
     first process match), then `Running` while the match holds, then `Exited`
     after the match is gone for two polls in a row (avoids a false exit during
     a loading screen or launcher hand-off). A generous start timeout (for
     example 180 seconds) marks the launch as ended with zero playtime if no
     process ever shows up, and reports it to the UI.
   - Tests: start -> running -> exit; short blip does not end the session;
     never-started times out; launcher processes ignored; Steam folder match.
6. `launch.rs`: keep `launch()` unchanged in behavior. The caller starts a
   session after a successful start.

### App (`crates/ezf/src/app.rs`)

7. Add a `PlayTracker` worker thread (or a poll in the existing background
   worker with a channel) that wakes every 1 second while a tracked game is
   starting or running:
   - On `Event::Launched(Ok(game_id))`: call `start_session`, set the tracked
     target, set the bridge profile and `active = true` if per-game mode is
     `On` or (mode `Default` and the global switch is on).
   - Each poll: take `snapshot()`, feed the state machine.
   - On `Exited`: call `finish_session`, set bridge `active = false`, send
     `Event::GameExited { game_id, duration_secs }`.
   - On app exit: finish the open session with `now` if the process is still
     running only up to the last poll where it was seen. Do not add time while
     EZF is closed.
8. `Event::GameExited`: show a short non-blocking note ("Played for 42 min")
   and reload the game list. If the bridge was forced on for that game, turn
   it off now. If the global switch is on and no other game runs, the bridge
   goes back to idle.
9. Do not change the window behavior after launch: EZF still minimizes once.
   Tracking does not depend on the window state.

### UI

10. Details screen: show **Playtime** (for example `3 h 12 min`) and **Last
    played** beside the launch count. Show a **Playing now** line with the
    elapsed time while the game runs, updated from a start time the UI holds.
11. Library: add Playtime to the sort overlay in `screens/sort_filter.rs`.
    Cards and list rows show playtime only in the info strip, not on every
    tile, to keep the grid calm.
12. Settings > Controller bridge: add a short line that says the bridge turns
    on when a game starts and off when it exits, plus a **Default mode** choice
    (use global switch / always on for games set to Default).
13. README: document playtime, the Playtime sort, and the automatic bridge
    start and stop.

### Check for Step 2

- `cargo test -p ezf-core -p ezf` and `cargo check --workspace` pass.
- Manual, with a real store game and a loose exe: launch from EZF, see
  "Playing now", close the game, see playtime grow and the bridge stop. Kill
  EZF while a game runs, reopen EZF, and confirm the open session closed with a
  capped time.

---

## Step 3 — Controller on-screen keyboard

Goal: full controller-only use of text fields (search, IGDB credentials, theme
hex values, profile names).

1. New `screens/osk.rs`: a modal grid of characters: a–z, 0–9, common symbols,
   Space, Backspace, Clear, Shift (upper case), Done, Cancel. D-pad/stick moves
   the focus, A types, B removes one character, Start confirms.
2. Used by any text field: add a small "keyboard" hint on text fields. Start
   opens the OSK and routes typed characters into the focused field. The real
   keyboard still works.
3. Works for the search box (updates the library live), IGDB fields, and the
   theme editor hex fields.
4. Tests for the OSK grid index math and text editing. README control update.
5. Check: search a game with only a gamepad after typing a letter on the OSK.

## Step 4 — Attract mode and kiosk mode

Goal: EZF can run as a living-room display.

1. Settings key `attract_mode` (off/on) and `attract_idle_secs` (default 120).
   After no input for that time on the library, start a slow full-screen
   slideshow of Favorites first, then Recent, then all games with art. Any
   input exits.
2. Settings key `kiosk_mode` (off/on): hide the sidebar and Settings entry,
   block Quit from the pad, keep Back on the library. To leave kiosk mode, use
   a held combo (for example Back + Start for 2 seconds) so a guest cannot
   exit by accident.
3. Keep the theme and logo visible on the attract screen. No new dependencies.
4. Tests for the idle timer and the slide order. README section.
5. Check: let the idle timer run, see the slideshow start, press a button, see
   the library return.

## Step 5 — Collections and smart shelves

Goal: the user can group games and the Home view can show shelves.

1. Migration v7: `collections(id, name, created_at)` and
   `collection_games(collection_id, game_id, added_at)` with cascade delete.
   Repo functions plus tests (add, remove, delete collection, rescan keeps
   membership).
2. Model: `Collection` and a `LibraryView::Collection(i64)` path or a
   separate sidebar section below the fixed views. Sidebar lists collections
   with counts, plus a "+ New collection" row. Details screen gets **Add to
   collection**.
3. Smart shelves: fixed rules only at first: **Continue playing** (Recent,
   with playtime from Step 2), **Favorites**, **Top rated** (interest 5 then
   4), **Unplayed**. A `shelves` setting stores which shelves show on the All
   view and in what order.
4. Library All view draws shelves as horizontal rows above the grid; focus
   moves between shelves and the grid. Tiles and list layouts still work.
5. Tests for membership, shelf queries, and order. README update.
6. Check: make a collection, add two games, open it, and confirm a rescan does
   not lose the games.

## Step 6 — Per-game launch options and manual add

Goal: start games the way the user needs, and add games that no scan finds.

1. Migration v8: `launch_options(game_id PRIMARY KEY, args TEXT, work_dir TEXT,
   run_as_admin INTEGER DEFAULT 0)`. Repo get/set, tests.
2. Launch changes: `launch::resolve` accepts extra args and a working
   directory; `run_as_admin` starts through the Windows `runas` verb
   (`ShellExecuteW` with `"runas"` through `extern "system"`). A refused UAC
   prompt returns a clear error.
3. Details screen: **Launch options** section with arguments text field (OSK
   or keyboard), working folder picker (reuse the folder picker in
   `settings.rs`), and a Run as administrator toggle.
4. Manual add: Settings or Library gets **Add game by hand**: pick an exe,
   type a title, preview the exe icon if easy (else skip icons), and store a
   `Source::Manual` row with a stable `source_id` (`manual:<path hash>`).
   Loose review already accepts exes; this path covers games the user wants
   without a review step. Rescan must not remove manual rows.
5. Tests: args parsing and quoting; manual identity survives rescan; work dir
   is passed to the child process.
6. Check: start a game with `-windowed`, and add one manual game, restart EZF,
   and launch it.

## Step 7 — Richer details page

Goal: the details page answers "what is this game" and "what should I play
next".

1. Gallery: the metadata row already stores up to a few artworks (IGDB
   `artworks`). Add a small screenshot/art strip with left/right browsing and a
   larger preview.
2. **More like this**: same genre or publisher, ranked by interest then title,
   shown as a short row of tiles that open their details page.
3. Scores: show IGDB rating and rating count when present, next to the player
   counts. Extend `meta/igdb.rs` only if the field is not stored yet.
4. Pad glyph hints: the hint bar shows A/B/LB/RB text. Add small drawn pad
   glyphs (circles with letters) in the theme colors, used in the hint bar and
   the details action row.
5. Tests for the "more like this" query and the gallery index. README update.
6. Check: open a game with metadata, browse the gallery, and open a "More like
   this" tile.

## Step 8 — Virtual gamepad output (ViGEm)

Goal: games that read a gamepad but not the keyboard can get a real virtual
Xbox controller from the pad. This is the closest match to the Steam Input
route for games with full analog needs.

1. Decide the dependency first: there is no maintained pure-Rust ViGEm client.
   Either call `ViGEmClient.dll` through `extern "system"` (`vigem_alloc`,
   `vigem_connect`, `vigem_target_add`, `vigem_target_x360_update`,
   `vigem_target_remove`) when the user has installed ViGEmBus, or ship a
   small helper. Do not bundle a driver without the user's choice.
2. Make this an output mode in the bridge profile: `keyboard_mouse` or
   `virtual_pad`. The virtual pad path sends the XInput state read from the
   real pad, with per-game deadzone and sensitivity from the profile.
3. Settings > Controller bridge shows **Virtual pad** as unavailable with a
   clear reason and a link-free note ("Install ViGEmBus from its project page
   and restart EZF") when the DLL is missing. No installer download in EZF.
4. Keep the current rule: no injection while EZF is in front, and only while
   a tracked game runs. Release the pad on exit and on app close.
5. Test the pure mapping (real pad state -> virtual report) without the
   driver. Manual check needs ViGEmBus installed; report it if it cannot be
   tested on this PC.
6. README: state the ViGEmBus requirement, what works without it, and the
   anti-cheat limit that still applies.

## Step 9 — Data safety and recovery

Goal: a user can undo damage and see why something failed.

1. Backup: before each migration run, copy `ezf.db` to
   `%APPDATA%\EZF\backups\ezf-<schema>-<date>.db`, keep the last 5. Add
   `repo::backup_database(conn, dir)`. Settings button **Back up now** and a
   list of backups with **Restore** (confirm row, close DB, copy files, ask
   for restart).
2. Export/import library user data: JSON file with ratings, favorites,
   custom art paths, collections, launch options, bridge profiles, and
   playtime. Import merges by `(source, source_id)` and never deletes.
3. Log viewer: keep a short ring log (last 500 lines) of scan, launch, scrape,
   and bridge messages with times. Show it in Settings > Diagnostics with a
   **Copy** action. Do not write game details or secrets to the log (mask
   IGDB secret).
4. Tests: backup file created once per schema change, restore copies back,
   export/import round-trip and merge, log masking.
5. Check: back up, change favorites, restore, restart, and see the old
   favorites return.

## Step 10 — Small shortcuts

Goal: fewer steps for common actions.

1. Long-press A on a tile: quick menu (Launch, Add/Remove favorite, Hide,
   Open details). Use a short hold time (about 500 ms) and a small ring on the
   focused tile.
2. **Play next** queue: add or remove a game from the queue from details or
   the long-press menu; when a tracked game exits, show "Play next: <title>"
   with a confirm. Store the queue in settings as a JSON list of game ids.
3. **Start EZF with Windows**: write or remove a shortcut in the user Startup
   folder through a small file write (`.lnk` needs COM; a simple `.cmd` or
   registry `HKCU\...\Run` value with `reg add` is enough). Only on user
   request, never automatic. Show the state in Settings.
4. Filter chips: show active filters as small removable chips above the grid
   (source, genre, publisher) in addition to the sort/filter overlay.
5. Tests for queue order, removal of missing games from the queue, and the
   Startup command string. README update.
6. Check: long-press a tile, toggle favorite, and confirm the queue plays the
   next game after an exit.

---

## Order and release notes

- Release A: Step 1 + Step 2 (one migration set: v5, v6). Start here.
- Release B: Step 3, then Step 4 (both small and independent).
- Release C: Step 5.
- Release D: Step 6, then Step 7.
- Release E: Step 8 (needs a driver decision from the user).
- Release F: Step 9, then Step 10.

Each release ends with the same checks the project uses now:

```bash
cargo test -p ezf-core -p ezf
cargo check --workspace
cargo build --release -p ezf
```

Update `README.md` and the manual checklist in
`docs/superpowers/checklists/` in the same release as the feature.

## Risks to watch

- **Process matching for store games.** Steam and Epic start through a URI and
  may show a launcher first. Use the install-folder match, skip launcher
  processes, and wait through the `Starting` state. If a store game never
  matches on this PC, report it and keep the session open until the user closes
  EZF or a manual "Game ended" action is pressed.
- **Anti-cheat.** Some games ignore injected input and may block virtual pads.
  Say this in the UI and README; do not try to bypass it.
- **ViGEm driver.** This needs a kernel driver. Do not install it silently.
- **Live data.** Test migrations on a temp copy of `%APPDATA%\EZF\ezf.db`
  first, then run the real app.
- **Real gamepad testing.** The bridge and playtime checks need a connected
  Xbox pad and a real game. If that is not possible on this PC, say so in the
  release note instead of claiming it works.
