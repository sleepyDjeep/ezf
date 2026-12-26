# EZF — Full User Test Plan

Date: 2026-12-24
Build: `target/release/ezf.exe`
Data safety: copy `%APPDATA%\EZF\ezf.db` before the run and restore it after.
Use a harmless manual test target (`ping.exe`) for launch and playtime tests.

Status legend: `[x]` passed, `[!]` failed, `[ ]` not run or blocked.

## 1. Start, migration and first screen

- [x] Back up the live database, start the release app, and confirm the main window stays open.
- [x] Confirm the database migrated to schema 9 and EZF made one automatic backup in `%APPDATA%\EZF\backups`.
- [x] Confirm the library shows games, the sidebar shows views and Collections, and the status line is readable.

## 2. Library browsing, search and filters

- [x] Search by title narrows the list; clearing the search restores it.
- [x] Open the on-screen keyboard from Search with Alt+M, type text, press Done, and see filtered results. Cancel restores the old text.
- [x] Change sort order with Alt+V; confirm the result order changes.
- [x] Change layout with Alt+M; confirm tiles, list, and carousel modes change the library.
- [ ] Change sidebar view with Alt+Left/Right; confirm All, Steam, Epic, GOG, Loose, Hidden, and Collections open.
      Partial: Alt+Left/Right moved All -> Favorites -> All. Steam, Epic,
      GOG, Loose, and Hidden were not opened with Alt+Left/Right.
      Collections opened by click.
- [x] Open a collection and confirm adding/removing a game updates its count.
- [x] Apply a source/genre/publisher filter and confirm removable filter chips appear above the grid and clear the filter.
      Source (Steam) and genre (Shooter) filters tested. Publisher filter not
      separately tried.
- [x] Confirm smart shelves show on All with no search and hide during search.

## 3. Details screen and user data

- [x] Open a game's details from the library and go back with Esc.
- [x] Change interest stars with Left/Right and confirm the value stays after reopening.
- [x] Toggle favorite and play next; confirm the favorite marker and Play next state change.
- [ ] Confirm the details screen shows playtime, scores when present, gallery when art exists, More like this, bridge controls, and launch options.
      Partial: playtime, rating count, More like this, bridge controls, and
      launch options seen. Gallery not viewed live because every game in this
      database has `artworks='[]'`. No numeric rating was present to check.
- [x] Open a More like this tile if present and confirm its details replace the current game; Back returns to the library.

## 4. Manual add and launch options

- [x] Settings > Add game by hand: pick `C:\Windows\System32\ping.exe`, type a test title, and add it.
      Added. Bug: the section status still said `Adding game...` after success.
- [x] Confirm the new Manual game appears in the library and stays after a rescan.
- [x] In the test game's details, set launch arguments `-n 4 127.0.0.1`, set working folder to `C:\Windows\System32`, and save.
- [x] Confirm the saved launch options stay after reopening details and after a restart.
- [x] Add the test game to Play next, then launch it from details.
- [!] Confirm EZF minimizes, the game runs, playtime is added when it exits, and the Play next prompt shows the queued title. Test Launch and Not now.
      EZF minimized, ping ran, and three sessions of 5 s gave 15 s playtime.
      Both Launch and Not now worked. Bug: EZF stayed minimized after ping
      exited, so the Play next prompt was seen only after restoring the window.
- [x] Confirm the log has launch and session lines without the game arguments or secrets.
      Copied log had 18 lines with start/scan/launch/bridge/export/import/backup
      entries. Ping arguments, test title, and IGDB secret/client ID were absent.
      A separate session line was not named in the copied excerpt.

## 5. Backups, export/import and diagnostics

- [x] Settings > Backups: press Back up now and confirm a new backup file appears in the list and on disk.
- [x] Settings > Export and import: export user data to a temp JSON path and confirm the file exists.
      Exported to the default `%APPDATA%\EZF\ezf-export-2026-12-24-17-31-24.json`
      (58,306 bytes, 163 games, 1 profile).
- [x] Change a user value (for example a favorite), import the export, and confirm the value merges back without deleting other data.
- [x] Settings > Diagnostics shows the ring log and a Copy button. Copy does not expose secrets.
- [x] Settings > Backups: Restore a test backup with the confirm row, see the restart notice, restart EZF, and confirm the restored data appears.

## 6. Settings screens and Windows-only sections

- [x] Start with Windows section is visible as its own section near the Windows-only area and shows its saved state. Do not toggle it (it changes a Windows registry setting).
- [x] Controller bridge section shows the bridge switch, profiles, default profile, games-set-to-default, and virtual pad availability with a clear reason if ViGEmBus is missing.
- [x] Create a new bridge profile, change its name and output mode, save it, duplicate it, and delete the copies.
- [x] Layouts and browsing values match the library, and a change saves.
- [ ] Smart shelves Up/Down/Hide/Show changes the order and survives reopening Settings.
      Partial: Up/Down, Hide, and Show worked and saved. Settings was not
      reopened before the backup restore to check the saved UI state.
- [x] Appearance shows themes and the theme editor opens and goes back.
      Minor: page says `Active theme: default` while the theme button says
      `Midnight Arcade (active)`.
- [x] Attract mode and kiosk buttons exist and reflect their settings.
- [x] Window mode toggle returns to the same mode after a second toggle.

## 7. Attract mode, kiosk mode and OSK

- [x] Turn Attract mode on with 15 s idle. Wait; confirm the slideshow starts and any input returns to the library without activating a control.
- [x] Turn Attract mode off.
- [ ] Turn Kiosk mode on; confirm the sidebar and Settings entry hide. Turn it off again from the library/Settings path available.
      Partial/blocked: Kiosk mode turned on, and the sidebar, Collections, and
      Settings entry hid. Kiosk mode says to hold Back + Start for 2 s to leave;
      no XInput pad is available here, so kiosk off was not tested live. The
      original database restore cleared the kiosk setting.
- [x] OSK typing with the real keyboard and on-screen clicks works; Done saves and Cancel restores.

## 8. Cleanup and data restore

- [x] Close EZF, restore the original database, remove test manual game, test settings, test backups/exports, and temp files.
- [x] Confirm the restored database matches the pre-test counts and no test artifacts remain.

## 9. Automated check baseline

- [x] `cargo test -p ezf-core -p ezf` passes.
- [x] `cargo check --workspace` passes.
- [x] `cargo build --release -p ezf` passes.

## Results

Executed 2026-12-24 on the release build `target/release/ezf.exe` with the
desktop app driven as a user. No source code changed during this test pass.

### Passes

- Live database backed up, migrated from schema 3 to 9, and one automatic
  backup (`ezf-3-2026-12-24-17-14-45.db`) was created.
- Search, OSK search, sort, layout, All/Favorites switching, filters and chips,
  collections create/add/remove, and smart shelf visibility all behaved as
  expected.
- Details, interest stars, favorite, Play next, More like this, manual add,
  launch options with working folder, three `ping.exe` launches, playtime
  totals, Play next prompt actions (Launch and Not now), backup, export,
  merge import, diagnostics log copy, backup restore, restart, and restored
  data display all passed except for the bugs below.
- Controller bridge profile create/edit/duplicate/delete worked. ViGEmBus was
  absent and the unavailable message was clear.
- Layouts, appearance/theme editor, window mode toggle, attract mode slideshow
  and exit guard, and kiosk mode hide behavior passed.
- Final cleanup restored the original database: schema 3, 162 games, 162
  user_prefs, the original 8 tables, `integrity_check` = `ok`, empty backups
  folder, no test export, no temp files, clipboard restored, and no `ezf.exe`
  process running.
- Automated baseline passed earlier with no code changes since: `cargo test -p
  ezf-core -p ezf` (ezf 72; ezf-core 90 + 6 + 3 + 12 + 14),
  `cargo check --workspace`, and `cargo build --release -p ezf`.

### Failures and bugs

1. **Manual add status stays "Adding game..."** in Settings after the game is
   added successfully and the status line reports `Added game by hand.`.
2. **EZF stays minimized after a launched game exits.** The Play next prompt
   exists, but is visible only after the user restores the window.
3. Minor: a game with a player count but no score shows
   `IGDB rating: 19 IGDB ratings`, with no numeric rating value.
4. Minor: Appearance shows `Active theme: default` while the theme button
   shows `Midnight Arcade (active)`.

### Blocked or not tested

- **Physical XInput controller:** no pad input was sent. Gamepad quick menu,
  hold ring, pad OSK use, and Back + Start 2 s kiosk exit were not tested live.
  Kiosk turn-off is blocked by this; the test database restore reverted kiosk.
- **Gallery:** not viewed live because the database has no artworks; only
  automated gallery index tests cover this.
- **Virtual pad output:** unavailable because ViGEmBus is not installed; only
  mapping unit tests cover it.
- **IGDB network refresh:** live scraper/new rating/artwork fetch not tested.
- **Start with Windows:** not toggled on purpose because it writes the Windows
  registry. Visibility and saved state were checked.
- Partial items noted in sections 2, 3, 4, 5, and 6 above: sidebar keyboard
  cycling beyond Favorites, publisher filter, gallery, numeric rating,
  separate session log line, non-default export path, and shelf state after
  reopening Settings were not fully exercised.
