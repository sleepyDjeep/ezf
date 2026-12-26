# EZF — Manual Test Checklist

Date: 2026-12-24 (run on this PC on 2026-12-24, release build)
Plan: `docs/superpowers/plans/2026-12-23-ezf-build-plan.md` (Phase 9)

Status legend: `[x]` passed, `[!]` failed (fixed during the run, retested),
`[ ]` not run.

Run notes: the GUI was driven with mouse, keyboard, and synthetic gamepad
input on the release build (`target\release\ezf.exe`). The offline pass used
EZF with a dead proxy because the network adapters were not disabled (UAC was
cancelled); test game folders were moved and restored, and the live DB was
backed up and restored after the run. Fixes found during the run are in
sections 3 and 5.

## 1. Theme editor flow (Phase 8 done check)

- [x] Open Settings > Appearance > "Open theme editor...". The editor lists
      the built-in default and every user theme file.
- [x] Edit the theme name and a color hex value (#00ffcc) with the keyboard.
      The swatch, focus ring, and "Unsaved changes" note update at once.
- [x] Minus / plus controls change layout values live (tile width 180 -> 200).
- [x] "Choose image..." opens the image picker, walks folders, and sets the
      background image path. "Open themes folder" opens the themes folder in
      File Explorer.
- [x] Save on the built-in default creates a new user theme file
      (manual-test-theme.toml) and makes it active.
- [x] Duplicate creates a new copy file, selects it, and makes it active.
- [x] Rename with the name field changes the theme name, renames the file
      (manual-test-theme-copy.toml -> renamed-theme.toml), and keeps the
      active theme choice in step.
- [x] Reset to default resets the values but keeps the theme name; Back
      discards the unsaved reset and shows the saved theme again.
- [x] Delete button (double press): first press showed "Press Delete again
      to remove the file for 'default-2'."; second press deleted
      default-2.toml, showed "Theme deleted: default-2", and active_theme
      fell back to default. Delete on the built-in default showed "The
      built-in default theme cannot be deleted."
- [x] "Save as copy" created default-2.toml from the built-in default,
      selected and activated it (active_theme=default-2), and listed it in
      Themes. After deleting it, Save as copy recreated it. Background dim
      minus / plus controls were not exercised.
- [ ] Font family, font sizes, corner radius, row height, carousel cover, and
      focus scale controls were not changed one by one; they use the same
      minus / plus code path as tile width.
- [x] Restart: the saved theme is still active with the same color, tile
      width, and background image (read back from the TOML and seen in the
      app).

## 2. Missing-image and bad-theme fallbacks

- [!] Missing theme background image (file renamed on disk, app restarted):
      the app fell back to the plain theme background and did not crash, but
      it showed NO warning. Fixed: `theme::load_active` now returns a warning
      for a missing background image, and the app shows it in the banner and
      status line. Retest: pass, warning shown.
- [!] Deleted active theme file by hand, app restarted: the app fell back to
      the default theme, but the stored theme warning was never displayed.
      Fixed: the app now shows theme warnings at startup and on theme
      activation. Retest: pass, banner shows "Theme 'renamed-theme' could not
      be loaded ... Using the default theme." and focus colors are the
      defaults; the banner goes away on its own.
- [x] Broken TOML file in the themes folder: the list shows
      "broken-theme (bad file)". Selecting it falls back to the default theme
      with a warning. Note: the warning is the full TOML parse error, not a
      short line.
- [ ] Corrupt cover image in `art\` was not tested in the GUI. The image
      loader unit tests cover corrupt files and oversized images.

## 3. Gamepad only

Gamepad input was sent with a temporary elevated synthetic XInput pad helper.
The pad worked after a fresh app start, but its WGI input stopped after some
minutes or a helper restart, so tests used short app sessions. Two real bugs
were fixed: LB/RB were not bound to PreviousTab/NextTab (egui-pad defaulted
to LT/RT), and injected arrow/Enter keys switched the hint bar to Keyboard
(InputState now needs `physical_key` for key input). Release rebuild passed.

- [x] Start EZF with the gamepad connected. Focus is visible on the first
      game tile (PAWSHOT) in the library.
- [x] D-pad / left stick moved focus in the sidebar and content. After the
      fix, LB/RB switched views All -> Steam -> Epic -> GOG -> Loose ->
      Hidden -> All.
- [x] A opened details for the focused game (BioShock, DeeperStill). B went
      back to the same game.
- [x] In details, A on Launch started DeeperStill and the EZF window became
      minimized. B returned to the library with focus on DeeperStill.
- [x] In details, D-pad right changed interest 0 -> 1 star and it stayed
      after reopening details; D-pad left restored it to 0.
- [x] Start cycled layout Carousel -> Tiles -> List -> Carousel. View opened
      Sort & Filter; A on Title set sort=title; View, D-pad right, A restored
      release_date; B closed the overlay.
- [x] Loose > Review loose installs opened the review list (12 candidates).
      A accepted DiskMark64 as a Loose game; Pick different exe -> dtlite.exe
      accepted the daemon candidate with the chosen exe; A on Dismiss removed
      the blenderkit candidate from the list.
- [x] Settings was reachable from the sidebar. Rescan started with A.
      Layout toggle changed Hidden tiles -> list -> tiles. Theme pick switched
      active_theme default -> default-2 -> default with A. Window mode
      toggled fullscreen -> windowed -> fullscreen. Undo dismissal put
      dxinfo.exe back on the pending list. B returned from details and review.
- [ ] Theme editor: opened with gamepad A from Settings. Delete and Save as
      copy were exercised with keyboard arrows/Enter (section 1), not every
      control with the pad because synthetic pad input dropped. Not a full
      pad-only pass.
- [x] Hint bar showed gamepad hints (Move, Accept, Back, View, Start, LB/RB)
      after pad input and stayed on gamepad hints after D-pad star changes.

## 4. Keyboard and mouse only

- [x] Arrows move focus (right arrow moved from ERegIP to Fallout), Enter
      accepts (opened details), Esc goes back (returned to the library).
- [x] Alt+Right / Alt+Left switch sidebar view (Steam view: 15 games, list
      layout).
- [x] Alt+M changes layout (Carousel -> Tiles).
- [x] Alt+V opens sort and filter; Enter picked the Title sort.
- [x] Mouse click selects sidebar entries, tiles, rows, and buttons. The mouse
      wheel scrolls Settings and the theme editor.
- [x] Search field takes typed text and narrows the list (crocotile,
      Daggerfall). The text covers title, publisher, and genre.
- [x] Typing the theme name and color hex values works.
- [x] Hint bar switches between mouse hints (Click / Wheel) and keyboard hints
      (Arrows / Enter / Esc) when the device changes.
- [ ] Sorting and filtering by every field was not checked one by one. A
      preset filter/sort summary from earlier settings (Steam 15 games) looked
      correct.
- [ ] IGDB credentials typing was not repeated (already set before the run).

## 5. Settings layout display

- [!] Settings > Layouts and browsing showed default values (Tiles / Scroll)
      for every view, not the saved per-view values (All: Carousel, Steam:
      List). A saved value was not loaded into the Settings screen, so a
      toggle there would have saved the wrong value. Fixed: the worker now
      sends the saved layouts and browsing modes to the Settings screen, and
      a unit test covers it. Retest: Settings shows All Browsing Carousel and
      Steam Layout List.

## 6. Offline after scrape

The UAC prompt to disable Wi-Fi and CloudflareWARP was cancelled/timed out, so
the system network was not turned off. Offline was simulated for EZF only by
launching `target\release\ezf.exe` with HTTP_PROXY, HTTPS_PROXY, and ALL_PROXY
set to dead `http://127.0.0.1:9`; reqwest failed all requests while the
adapters stayed Up.

- [ ] With metadata already fetched, turn off the network (or pull the
      cable), close and restart EZF. Not done with the real network off; EZF
      was closed and restarted with the dead proxy instead.
- [x] In that offline run, covers (tiles and details), backgrounds,
      summaries, genres, publishers, developers, release dates, and cached
      player counts still showed from local cache (BioShock: Legacy Edition,
      DeeperStill, System Shock).
- [x] Browsing (All, search filter BioShock 3 games -> DeeperStill 1 game),
      sorting (Title gave 60Parsecs, A.W.O.L., AC4BFSP...), filtering (genre
      Real Time Strategy narrowed to 0 games, Any genre cleared it), details,
      and launch (DeeperStill started, EZF minimized) still worked.
- [x] Refresh metadata in details and the metadata worker ended with the
      short non-blocking banner "Metadata done: 0 ok, 0 skipped, 2 failed.";
      the library stayed usable. Settings > Test connection was not repeated
      offline.

## 7. Rescan after moving a game

- [x] Test prefs noted: loose DiskMark64 (id 2524) interest 4 + custom
      cover/background; loose pcsx2-qt (id 1916) interest 5 + custom
      cover/background; store BioShock: Legacy Edition (id 267) interest 3 +
      custom cover/background. Stars and custom art showed in details.
- [x] Moved `d:\staging\crystaldiskmark9_0_3` to
      `d:\games\_ezf_move_tmp\crystaldiskmark9_0_3` while EZF ran, then used
      Settings > Rescan library (gamepad A). Scan finished and reported
      "Scan done: Steam 15, Epic 8, GOG 37, 0 loose auto-accepted, 0 loose
      candidates, 1 missing."
- [x] Old row id 2524 (DiskMark64, `d:\staging\...\diskmark64.exe`) was
      marked `missing=1`; no duplicate confirmed row for the old path was
      made. The moved folder appeared again in the review list as DiskMarkA64
      (`d:\games\_ezf_move_tmp\crystaldiskmark9_0_3\diskmarka64.exe`) and
      DiskSpdA64 (`...\cdmresource\diskspd\diskspda64.exe`). They stayed
      candidates (not accepted); accepting one would create a new path-id row.
- [x] Unchanged game ratings and custom art survived the rescan: ids 1916 and
      267 still had interest 5/3 and both custom cover and background paths in
      the DB after the rescan. Note: 267's custom cover was cleared by accident
      during the later offline UI pass and then restored from the backup.
- [x] Scan roots: added `C:\Users\ogreb\AAA_EZF_TestRoot` through Add
      folder... > Use this folder; scan_roots became `["C:\\","D:\\",
      "C:\\Users\\ogreb\\AAA_EZF_TestRoot"]` and a rescan finished. Removed it
      with Remove selected root; scan_roots returned to `["C:\\","D:\\"]`
      and a rescan ran again. The empty test folder was deleted afterwards.
      (Remove selected root was also verified by removing D:\ and restoring it
      with the Add D:\ button.)

## 8. Large library and image cache

Not run in the GUI: the library has 161 games, not 1,000+.

- [ ] With 1,000+ games in the library, scroll the tile grid and list quickly.
      The UI stays responsive and images load as they come on screen.
- [ ] Put a corrupt `.png` in `art\` and point a cover at it. EZF skips it and
      does not crash or retry it every frame.

## 9. Error report surface

- [x] Launch a loose game whose exe was temporarily renamed: a short banner
      shows "Launch failed: launch failed: could not start ... The system
      cannot find the file specified. (os error 2)" and goes away after about
      8 seconds. The exe was restored after the test.
      Fixed: the duplicate "launch failed:" prefix is stripped, so the
      banner reads "Launch failed: could not start ..." once.
- [ ] Scan with an unplugged scan root: not run. The startup scan finished and
      showed its summary.
- [ ] Scrape with bad IGDB credentials: not run.

## 10. Bridge profiles and playtime (follow-up plan steps 1-2)

Run after a release build with steps 1 and 2:

- [ ] Start EZF once on the old database copy. Migrations v5 and v6 apply,
      the built-in profile "Keyboard and mouse" appears in Settings >
      Controller bridge, and old favorites, stars, art, and launch counts stay.
- [ ] Settings > Controller bridge > New profile... opens the editor. Change
      the name, select A button, capture a key (for example Left mouse), and
      press Save profile. The profile appears in the list.
- [ ] Duplicate makes "<name> copy". Delete removes the selected custom
      profile. The built-in profile cannot be edited or deleted.
- [ ] Default profile cycles through the profiles. Games set to Default
      cycles between follow the switch and always on.
- [ ] Details > Bridge profile cycles Default / each profile; Details >
      Bridge cycles Use the bridge switch / On for this game / Off for this
      game. Both values stay after Back and reopen, and after a rescan.
- [ ] With a profile set to A = Left mouse: start that game from EZF, confirm
      A clicks with the left mouse button in the game, and confirm another
      game still uses its own mapping.
- [ ] Start a loose exe from EZF. Details shows "Playing now" with the elapsed
      time. Close the game. The status line says "Played for ...", the
      bridge stops, and Details > Playtime shows the new total.
- [ ] The library sort menu has Playtime. It lists the game with the most
      time first.
- [ ] Game set to Off for this game: the bridge does not send input while it
      runs, even with the global switch on.
- [ ] Kill EZF while a game runs and reopen it. The open session closes and
      playtime grows by no more than the real time, capped at 24 hours.
- [ ] Start a store game (Steam or Epic) whose install folder is known.
      "Playing now" appears when the game process starts, and the bridge stops
      when it exits. If the process is never seen, after 3 minutes the status
      line shows "The game did not start."
- [ ] Not tested yet: a real gamepad with the profile editor; move focus,
      left/right cycle, A capture, B back.

## 11. Data after the run

- Settings that were changed during the test (active theme, browsing mode for
  All, sort) were restored to their pre-test values.
- Test theme files, test background images, and the temporary DB copy were
  removed.
- The interest stars, launch counts, and hidden flags were checked against the
  backup and did not change.
- The startup metadata fetch added metadata for 16 games and marked 55 games
  "no IGDB match" (mostly tools, launchers, and some older loose/GOG titles
  such as Fallout and Pool of Radiance). This is the normal worker result and
  was left in place.
- After the gamepad, theme, offline, and rescan passes, the live DB was restored
  from the temporary backup: 162 games, 12 loose candidates, 23 dismissed
  paths, 162 user_prefs (only game id 37 interest 1), layout.all=tiles,
  browsing.all=carousel, sort=release_date, layout.loose=tiles,
  layout.steam=list, scan_roots=["C:\\","D:\\"], no active_theme.
- Temporary theme default-2.toml was removed (themes folder is empty), the
  moved folder was restored to `d:\staging\crystaldiskmark9_0_3`, the test scan
  root folder was deleted, and the temporary gamepad helper, scripts, and logs
  were removed. Network adapters were never changed and stayed Up.

## 12. On-screen keyboard, attract/kiosk, collections and shelves (follow-up plan steps 3-5)

Run after a release build with steps 3-5. Back up `%APPDATA%\EZF\ezf.db`
first (startup migrates it to schema v7) and restore it afterwards.

### Step 3: controller on-screen keyboard

Results from the live release run on 2026-12-24 (no XInput pad was active):

- [ ] Focus the search box and press Start. The modal on-screen keyboard opens
      with the D-pad/stick moving focus, A typing, B deleting, and Start
      confirming. Search results narrow as letters are typed.
      **Not tested with a pad.** The gamepad Start path (`Action::Menu`) was
      not available to press on this PC.
- [ ] Type a game title with only the gamepad (including Shift for an upper
      case letter and Space), press Done, and see the filtered library.
      **Not tested with a pad.**
- [ ] Cancel restores the text that was there before the keyboard opened.
      **Not tested.**
- [x] Real keyboard typing still works while the on-screen keyboard is open.
      Observed: typed `Test` with the real keyboard, clicked the on-screen `a`
      key, and clicked Done to create the collection `Testa`.
- [ ] Start on IGDB Client ID/secret, theme name, color hex fields, profile
      name, Fix match search, and New collection name opens the same keyboard
      and routes text to the focused field.
      Partly observed: `+ New collection` opens the OSK and routes text to the
      new-collection name. The other fields show the `keyboard: Start` hint
      and have field ids, but opening the OSK on them was not live-tested.
- Note: clicking the search box with the mouse and then pressing Alt+M typed
      `m` into the field instead of opening the OSK (egui-pad gives the key to
      the editing text). Fixed after the live test: `take_menu` also checks the
      raw Alt+M key event while editing, and the paired text event is not
      typed into the OSK buffer or the field. Focused tests cover this and
      plain `m` typing. Live retest observed: mouse click on Search, then
      Alt+M opened the OSK with empty text; typing `Test` and pressing Alt+M
      closed the OSK and left `Test` (not `Testm`) in Search. Gamepad Start is
      separate and was not live-tested.

### Step 4: attract mode and kiosk mode

- [x] Settings > Attract mode and kiosk shows Attract mode (off/on), Attract
      idle time, and Kiosk mode buttons. Observed all three buttons and cycled
      the idle presets to 15 s.
- [x] Turn Attract mode on and set a short idle time (15 s). Wait on the
      library. The slideshow starts with Favorites first, then Recent, then
      other games with art, with the theme and logo visible. Observed PAWSHOT
      first with `♥ favorite`, then art games such as Arx Fatalis and A.W.O.L.,
      with the logo, theme, title, and slide counter.
- [x] Press any key, mouse button, or pad button. The library returns and the
      input does not activate a library control. Observed with a mouse click:
      the library returned still on All after clicking over Favorites. A 0.4 s
      exit guard stops the click from reaching the library.
- [ ] Turn Kiosk mode on. The library hides the sidebar and Settings entry.
      Back still works on the library.
      Sidebar and Settings hidden observed. Back on the library was not
      separately verified before attract mode started.
- [ ] Hold Back + Start on an XInput pad for 2 seconds. Kiosk mode turns off,
      the sidebar returns, and the setting is saved as off.
- [ ] Not tested with a real pad: the Back + Start hold exit and gamepad
      attract exit; there was no active XInput pad on this PC.
- Note: the attract caption was changed from `<N> slide` to `Slide X of N`
      after the live run; it was rebuilt and unit-tested, but not re-viewed.

### Step 5: collections and smart shelves

- [x] Sidebar shows Collections with counts and **+ New collection**.
      Observed. Created collection `Testa` through the OSK.
- [x] Open a game's details, use **Add to collection** twice for two games.
      The button shows a check mark for members; the sidebar count is 2.
      Observed with one game (PAWSHOT): button changed to `✓ Testa` and the
      sidebar count became 1. The two-game case was not tried.
- [x] Open the collection from the sidebar. Both games show; search, sort,
      and layout still work. Remove a game from details and the count drops.
      Observed: Testa opened with PAWSHOT; search, sort, layout, and remove
      inside the collection were not tried.
- [ ] Run Settings > Rescan library. Collection membership and count stay the
      same. **Rescan not run live.** Membership and count did survive an app
      restart before the test database was restored.
- [x] All view shows smart shelves above the grid when the search is empty:
      Continue playing, Favorites, Top rated, and Unplayed. Focus moves
      between shelf rows and the grid; A on a shelf game opens details.
      Observed Favorites and Unplayed rows above the grid in Tiles layout;
      empty shelves are hidden. Mouse opened details from a grid tile; pad A
      from a shelf tile was not live-tested.
- [ ] Tiles and list layouts both still work with shelves. Search or a filter
      hides shelves; clearing them shows the shelves again.
      Tiles layout with shelves observed; List layout and search/filter hide
      and show were not tried.
- [ ] Settings > Smart shelves: Up, Down, Hide, and Show change the order and
      visible shelves, and the choice survives an app restart.
      Observed the Smart shelves section and a reorder saved (`Smart shelves
      saved.`). Hide/Show and restart persistence were not separately checked.

### Automated checks for steps 3-5

- `cargo test -p ezf-core -p ezf`: pass (ezf 67, ezf-core 83 + 3 + 12 + 14).
- `cargo check --workspace`: pass.
- `cargo build --release -p ezf`: pass.
- Test database backup was restored after the live run.
- Unit tests cover OSK grid math, focus wrap, text editing/shift/backspace/
  clear, field id round trip, idle timer, slide order, hold timer, collection
  view filtering and deletion fallback, shelf rules/order, and core v7
  collection repo/migration/settings.

## 13. Follow-up steps 6-10

### Automated checks for steps 6-10

- `cargo test -p ezf-core -p ezf`: pass (ezf 72; ezf-core 90 + 6 + 3 + 12
  + 14).
- `cargo check --workspace`: pass.
- `cargo build --release -p ezf`: pass.
- Core tests cover launch option argument parsing/quoting, working folder
  passed to a child process, manual add identity and rescan survival, backup
  once per schema change/prune/restore, export/import merge by
  `(source, source_id)`, and log masking.
- App tests cover gallery index, More like this ranking, play queue cleaning,
  filter matching, startup command string, and virtual pad report mapping
  (deadzone and sensitivity) without the ViGEm driver.

### Live checks performed

- Backed up `%APPDATA%/EZF/ezf.db` to a temp file, started the release app,
  and confirmed the process stayed up with no error output.
- The live database migrated from schema 3. EZF automatically created
  `backups/ezf-3-2026-12-24-16-40-43.db` before migration. Schema inspection
  showed the new `launch_options` table and the new `metadata` and
  `bridge_profiles` columns.
- The original database was restored and the test backup, temp backup, and
  temp logs were deleted after the run.

### Not live-tested on this PC

- Gamepad long-press quick menu, the hold ring, and Play next after a real
  game exit: no XInput gamepad input was sent in a live run.
- Virtual pad output: ViGEmBus was not installed/checked as available on this
  PC; only the pure mapping test ran. Settings shows the unavailable reason
  when the DLL is missing, but that screen was not viewed live.
- Launch options with a real game (`-windowed`), adding a manual game in the
  UI and relaunching after restart, gallery browsing with real artwork, and
  the Backup now/Restore favorites flow: covered by automated tests where
  possible, not walked through in the live GUI.
- IGDB metadata refresh for new rating/artwork fields: not tested against the
  live IGDB service.

## 14. Library organizing — Phase A (Find faster)

Plan: `docs/superpowers/plans/2026-12-24-ezf-library-organizing-plan.md`

### Automated checks for Phase A

- `cargo test -p ezf-core -p ezf`: pass (ezf 74; ezf-core 90 + 6 + 3 + 12
  + 14).
- `cargo check --workspace`: pass.
- App unit tests cover search over developer names, multi-select filters (OR
  inside a category, AND across categories, played, rating, decade, missing,
  no-metadata games), filter chips (per-value list, remove one value, clear),
  release decades, and the jump helpers (button threshold, first letter of a
  title, first game for a letter in the current sort order).

### Live checks (not run)

- [ ] Open Sort & Filter with the gamepad. Accept toggles a filter and keeps
      the panel open; Back closes it.
- [ ] Choose GOG, Unplayed, and 4★+. Each value shows as its own chip above
      the grid. Accept on one chip removes only that value. Clear all filters
      clears the rest.
- [ ] A game found by its developer name shows in search results.
- [ ] With the Title sort and 40 or more games, the top bar shows
      Jump to letter...; pick a letter and focus scrolls to the first game in
      that group. Letters with no game are dim. Back closes the picker.
- [ ] With a shorter list or another sort, the Jump to letter... button is
      hidden.

## 15. Library organizing — Phase C (Track progress)

Plan: `docs/superpowers/plans/2026-12-24-ezf-library-organizing-plan.md`
Schema: v10 (user_prefs status and notes, tags, game_tags).

### Automated checks for Phase C

- `cargo test -p ezf-core -p ezf`: pass (ezf 78; ezf-core 100 + 6 + 3 + 12
  + 14).
- `cargo check --workspace`: pass.
- Core tests cover migration v10 (fresh prefs read no status and empty notes;
  upgrade from v9 keeps old prefs), status and notes round trip, notes trim
  and 500-character limit, launch promotion of No status and Backlog only,
  partial prefs writers keep status and notes, tag create/reuse ignoring
  case, empty and over-long tag names rejected, tag link add/remove, tag
  delete removes links and keeps games, tags and status survive a rescan,
  finished sessions listed newest first with a limit, and export/import of
  status, notes, and tags (old export file without new fields, merge never
  overwrites local status or notes, repeated tag import harmless).
- App tests cover status and tag filters, search over tag names, status and
  tag chips, the Playing and Backlog views, the status label in list rows,
  OSK field ids for new tag name and game notes, play history line and date
  format, settings tag reload, and launch status promotion with the worker
  update (Finished, Dropped, and On hold stay unchanged; exit never changes
  status).

### Live checks (not run)

- [ ] Start EZF on a copy of the v9 database. Migration v10 runs and creates
      `backups/ezf-9-<date>.db` first. Existing games have no status.
- [ ] Open a game's details screen. Set a status, add an existing tag, make a
      new tag through the OSK, and save notes with Enter and with the OSK.
      The tag error line shows for an empty or too-long name.
- [ ] Start a Backlog game and see it move to Playing. Finish a tracked game
      and see the session in Play history (newest first, `YYYY-MM-DD · time`).
      Exit leaves the status as it was.
- [ ] Sidebar Playing and Backlog views show counts and the matching games.
- [ ] Sort & Filter: Status and Tags toggles stay open on Accept; chips show
      each value; search finds a game by its tag name.
- [ ] Settings > Tags: Delete asks Confirm delete / Cancel, then removes the
      tag from every game and says `Tag deleted.`
- [ ] Export, then import into a copy: status, notes, and tags come back;
      an existing local status or notes are not overwritten.

## 16. Library organizing — Phase B (Group and automate)

Plan: `docs/superpowers/plans/2026-12-24-ezf-library-organizing-plan.md`
Schema: v11 (metadata series, collections rules).

### Automated checks for Phase B

- `cargo test -p ezf-core -p ezf`: pass (ezf 82; ezf-core 108 + 6 + 3 + 12
  + 14).
- `cargo check --workspace`: pass, no warnings.
- `cargo build --release -p ezf`: pass.
- Core tests cover migration v11 (old metadata reads no series; old
  collections stay manual), metadata series round trip and None default,
  IGDB series from collections then franchises, smart collection create /
  rename / rule update / delete, empty rule and duplicate names rejected,
  delete tag cleans rules ignoring case and reports the changed count, bulk
  status / collection / tag / hide counts with idempotent second calls and
  unknown ids ignored, and export/import of smart rules (round trip, existing
  name left alone, inactive rule skipped, old export still imports).
- App tests cover filter rules shared in core, series grouping order (groups
  A..Z, oldest release first, missing date last, mixed case merges, No series
  last, empty groups skipped, hint flag), smart membership and live count
  (hidden games out, inactive rule matches nothing), bulk select helpers
  (mark toggle, clear, hide prune, label count), smart editor validation, and
  OSK field ids for the smart collection name and bulk new tag name.

### Live checks (not run)

- [ ] Start EZF on a copy of the v10 database. Migration v11 runs and creates
      `backups/ezf-10-<date>.db` first. Existing games have no series and
      collections stay manual.
- [ ] Run Refresh all in Settings (needs IGDB credentials and network).
      Series names fill in, and Group by series (Sort & Filter > Group by
      series > On) shows group headers with counts in Tiles and List.
      Without series names, the hint line points to Refresh all.
- [ ] Make a smart collection (GOG + Unplayed + 4★+) in the sidebar. Its live
      count matches the games, the view shows `Auto · GOG · Unplayed · 4★+`
      and Edit rules, and the filter button is hidden. Edit and delete work,
      and Add to collection on a game lists manual collections only.
- [ ] Delete a tag used by a smart rule in Settings > Tags. The rule drops
      that tag, and the message gives the smart collection count.
- [ ] Quick menu on a tile (not Carousel) has Select multiple. In select mode,
      Accept marks and unmarks games with a check mark; Add to collection,
      Set status, Add tag (existing and New tag... via the OSK), and Hide work
      on all marked games; the message says `Updated N games.`; Back leaves
      select mode and clears marks; Hide removes hidden games from the view
      and ends select mode when none stay.
- [ ] Export, then import into a copy: smart collection rules come back; an
      existing collection name is not overwritten.
