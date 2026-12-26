# EZF (EZFrontend)

EZF is a desktop game hub for one Windows PC. It finds games from Steam, Epic,
GOG, and loose installs. It shows them in one place with art and metadata, and
it starts them. Gamepad, keyboard, and mouse all work.

## Requirements

- 64-bit Windows 10 or later. Windows N editions need the Media Feature
  Pack (Media Foundation).
- Rust toolchain (rustc / cargo) with the MSVC build tools and Windows SDK.
  Built and tested with rustc 1.97.1. The build embeds the icon and version
  into `ezf.exe`. The release exe needs no Rust install and no Visual C++
  Redistributable, because it links the C runtime into the exe.
- Inno Setup 6.3 or later (only to build the installer).

## Build and run

```bash
# Run the app (debug build)
cargo run -p ezf

# Release build
cargo build --release -p ezf
./target/release/ezf.exe
```

The app starts fullscreen. Change to windowed in Settings; EZF remembers the
choice.

Optional command line tool for scans and metadata:

```bash
./target/release/ezf-cli.exe scan
./target/release/ezf-cli.exe meta
./target/release/ezf-cli.exe list
```

## Installer

`installer/EZF.iss` is the Inno Setup script. Build the release exe, then
compile the script:

```bash
cargo build --release -p ezf
"$LOCALAPPDATA/Programs/Inno Setup 6/ISCC.exe" installer/EZF.iss
```

Inno Setup 6.3 or later is needed (`winget install --id JRSoftware.InnoSetup -e
--scope user`). On a machine-wide Inno Setup install, use
`C:\Program Files (x86)\Inno Setup 6\ISCC.exe`. In PowerShell, run
`& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\EZF.iss`.
The setup program is written to `dist\EZF-Setup-0.1.0.exe`; the version comes
from the release `ezf.exe`, which gets it from `Cargo.toml`.

The installer is per user and needs no administrator rights. It:

- installs `ezf.exe` to `%LOCALAPPDATA%\Programs\EZF`,
- adds a Start Menu shortcut and an optional desktop shortcut (off by default),
- registers an uninstaller in **Settings > Apps**.

If EZF is running, Setup and the uninstaller close it first. Uninstall removes
EZF, its shortcuts, and the
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\EZF` startup value. It
keeps user data in `%APPDATA%\EZF\`. For a silent install or uninstall, pass
`/VERYSILENT` to `EZF-Setup-0.1.0.exe` or to `unins000.exe`. An unsigned
build makes Windows SmartScreen show "Windows protected your PC" when the
file comes from the internet. See **Release and signing** below to make
signed builds.

## Release and signing

`installer/build-release.ps1` builds the release exe, compiles the installer,
and writes `dist\EZF-Setup-<version>.exe.sha256`. Run it from PowerShell:

```powershell
# Unsigned build
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build-release.ps1

# Signed build with a code-signing certificate in the CurrentUser "My" store
$env:EZF_SIGN_CERT_THUMBPRINT = "<SHA-1 thumbprint>"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build-release.ps1 -Sign

# Signed build with a PFX file
$env:EZF_SIGN_PFX = "C:\path\ezf-codesign.pfx"
$env:EZF_SIGN_PFX_PASSWORD = "<password>"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build-release.ps1 -Sign
```

A signed build needs `signtool.exe` from the Windows SDK and an Authenticode
code-signing certificate in the CurrentUser "My" certificate store or in a
PFX file. Get the certificate from a public certificate authority (for
example DigiCert or Sectigo). EZF is open source under the MIT License (see
`LICENSE`), so open-source signing offers from certificate authorities (for
example Certum Open Source Code Signing, if accepted) are also an option.
`installer/sign.ps1` signs with SHA-256 and an RFC 3161 timestamp
(`http://timestamp.digicert.com` by default; change it with `-TimestampUrl`). A PFX path wins over a thumbprint; an explicit `-Thumbprint`
overrides a PFX that comes from the environment. The PFX password is passed to
`signtool` with `/p`, so other processes can see it while `signtool` runs; a
certificate in the CurrentUser store keeps the key in the store. With `-Sign`,
the script signs `target\release\ezf.exe` first, then compiles the installer
with Inno Setup's `SignTool` (`/DSignedBuild`), so Setup, the uninstaller, and
Setup's temporary copies are signed too. The script fails unless both exe files
have a valid, timestamped signature. Never commit a certificate or PFX file;
`.gitignore` excludes them. After a signed build, use the new `dist` file,
`.sha256` file, and hash in the release notes.

Releases use Git tags (`v0.1.0`) and GitHub Releases. Attach
`dist\EZF-Setup-<version>.exe` and its `.sha256` file, and use
`docs/releases/v0.1.0.md` as the release notes. A new version builds a new
setup file with the same AppId. Installing it over an old version replaces the
program and keeps `%APPDATA%\EZF\`. There is no built-in updater.

## First steps in the app

1. EZF scans all fixed drives on first start. Steam, Epic, GOG, and clear loose
   games appear in the library.
2. Loose exes that are not clear games wait in the review list. Open
   **Loose** on a blade edge in the library and press **Review loose
   installs** to accept, pick another exe, or dismiss them.
3. Open **Settings** (the pinned edge on the far right of the library) to add
   or remove scan roots, set IGDB credentials, choose layouts, pick a theme,
   and open the theme editor.

Only one copy of EZF runs at a time. Starting EZF again brings the open window
to the front instead of opening a second copy.

## IGDB credentials

IGDB gives summaries, genres, publishers, release dates, and art. Steam games
still get store data without it.

1. Sign in at https://dev.twitch.tv/console.
2. Register a new application (any category).
3. Copy the **Client ID** and create a **Client Secret**.
4. In EZF open **Settings > IGDB credentials**, paste both values, press
   **Save credentials**, then **Test connection**.

Credentials are stored in plain text in the local EZF database.

## Data folder

EZF keeps all user data in `%APPDATA%\EZF\`:

- `ezf.db` — SQLite database: games, metadata, user ratings, custom art
  paths, settings, and dismissed loose paths.
- `art\` — downloaded cover, header, and background images, plus local GIF loops or MP4 clips you add as backgrounds or previews.
- `themes\` — theme files, one TOML file per theme.
- `logs\` — `startup.log` with the last startup failures and panics, for
  example when the window cannot open.

A rescan never deletes ratings, custom art, or themes. Games that disappear
are marked missing, not deleted.

## Themes

The built-in default theme is **Ember Blade**: warm umber background, dark
bronze panels, ivory text, amber accent, pale gold focus with a soft bloom,
and a teal "live" signal color. The library uses a blade deck: the active
view or collection is a wide translucent glass blade holding the content.
The neighbor blades sit behind it in a fan: they are narrower, lean outward,
and get dimmer with distance, and each shows an upright stacked title on the
strip beside the active blade. The whole fan slides as one piece on a view
change, and a soft shadow falls from the active blade onto the blades behind
it. Settings sits on a pinned edge at the far right. Lit plates (the active
blade, neighbor edges, the hero band, and the brand emblem) have a slanted
right edge, a bright lit bevel, top gloss, faint glass gauze, and a thin top
sheen. The logo is the text-free amber play emblem in
`crates/ezf/assets/logo.svg` and `logo.png`.

Every main screen sits between two strips. The top status strip is a dark band
with a slanted tinted plate on the left: the emblem, the current blade name,
and a short detail (for example the game count in the library). A muted status
text sits on the right. The bottom button-hint strip holds the key or pad
hints for the current screen, centered on a dark band with a lit top edge.
Both strips take layout space, so screen content never sits under them. Kiosk
mode hides the top strip; attract mode, the boot splash, and the loading
screen hide both.

To make your own theme, open **Settings > Appearance > Open theme editor...**.
Pick a theme, edit colors (including the live signal color), fonts, layout
sizes (including the blade slant), the background image and top wash, the
media switches, the motion timings, and the sound switches, then press **Save**. Saving the built-in default makes a new
user theme. Themes are plain TOML files in `%APPDATA%\EZF\themes\` and can
also be edited in a text editor.

Theme font choices: `fonts.family` takes `proportional`, `monospace`, or one
of 20 built-in fonts: Rajdhani (`rajdhani`), Chakra Petch (`chakra-petch`),
Orbitron (`orbitron`), Exo 2 (`exo-2`), Oxanium (`oxanium`), Russo One
(`russo-one`), Audiowide (`audiowide`), Michroma (`michroma`), Quantico
(`quantico`), Electrolize (`electrolize`), Press Start 2P (`press-start-2p`),
VT323 (`vt323`), Silkscreen (`silkscreen`), Pixelify Sans (`pixelify-sans`),
Zen Dots (`zen-dots`), Share Tech Mono (`share-tech-mono`), Space Mono
(`space-mono`), Syne Mono (`syne-mono`), Jersey 10 (`jersey-10`), and
Aldrich (`aldrich`). The theme editor lists them under **Fonts > Font**. All
are open license (SIL OFL 1.1) and embedded in the app; see
`crates/ezf/assets/fonts/README.md`.

Motion timings live in an optional `[motion]` table: `enabled` (master switch),
`slide_ms` (blade slide on a view change), `streak_ms` (light streak sweep
after a view change), `hero_fade_ms` (hero art crossfade on a focus change),
`hero_drift` (slow hero art zoom and pan, 0.0 to 0.1), `bloom_ms` (focus bloom
pulse period), `sheen_ms` (slow sheen sweep over lit blades and the hero
band), `sparkle_ms` (ambient background sparkle period), `focus_ms`
(glide time of the single lit focus plate between focused items, with a soft
mirrored cover reflection under a focused tile), `motif_ms` (slow drift
period of the blade background motif; 0 keeps the motif still), and `boot_ms`
(boot splash time at startup; 0 turns it off). A zero value turns that motion
off; `enabled = false` turns all motion off. The blade slide, the screen push,
focus glide, and the launch wipe share one 360-style curve: a short wind-up, a
fast middle, and a long soft settle, with no overshoot. Event motion (slide,
streak, crossfade, content stagger, focus glide) repaints only while it runs.
Ambient motion (bloom, sheen, drift, sparkle) runs at about 30 frames per
second and stops asking for repaints when it is off.

The library adds one lit focus plate as a moving cursor over the focused item.
It glides from the old item to the new item across the gap over `focus_ms`,
using the shared motion curve, while tiles, shelf items, and list rows keep a
fixed size. With motion off or
`focus_ms = 0`, the plate moves to the new item at once. The plate follows the
focused item while the list scrolls, and it hides when focus leaves the games.

Screen switches (details, Settings, sort and filter, the theme and bridge
editors, and the other screens and overlays) use a shared short push and fade
timed by `slide_ms`; with motion off or `slide_ms = 0` the new screen shows at
once. The loading screen shines the emblem with a short repeating sweep. At
startup, a short boot splash shows the emblem with a shine and plays the
startup chime, then fades out to the library (or to the loading screen while
the library is still loading); `boot_ms = 0` or motion off skips it. The
splash covers the strips and takes no input while it shows. A launch shows a
short wipe with the game title until the game starts. A
failed launch cancels the wipe and shows the error message. The theme editor
Motion section has a **Reduce motion preset** button. It writes a calm set of
values: `enabled = true`, `slide_ms = 100`, `streak_ms = 0`,
`hero_fade_ms = 120`, `hero_drift = 0`, `bloom_ms = 0`, `sheen_ms = 0`,
`sparkle_ms = 0`, `focus_ms = 0`, `motif_ms = 0`, and `boot_ms = 0` (no boot
splash; the blade motif stays, but still). With motion off, blade tilt and
hero parallax are also off.
Old themes keep full motion.

Blade tints live in an optional `[blade_tints]` table: one color per view
(`all`, `favorites`, `recent`, `playing`, `backlog`, `steam`, `epic`, `gog`,
`loose`, `hidden`). Each blade edge, the active blade, its hero band, and its
edge label use that view's tint. A view with no entry uses `colors.accent`, and
user collections always use the accent, so old theme files keep their single
accent color.

Blade background motifs live in an optional `[blade_motifs]` table: one motif
per view, drawn in that blade's tint behind the library content. The choices
are `glow` (two slow soft glows), `bands` (slanted light bands that sweep
slowly across), `dots` (a fine dot grid with a slow wave of brightness),
`rings` (soft concentric rings that breathe slowly), and `none`. Each blade
also gets its own spacing and phase, so two blades with the same motif still
look different. A view with no entry draws no motif, and old theme files
without the table keep their plain background. The motif fades in during a
blade slide, and it drifts only while `motion.enabled` is true and
`motif_ms` is above zero (at about 30 frames per second).

Short UI sounds live in an optional `[sound]` table: `enabled` (master switch),
`volume` (0.0 to 1.0), and the event switches `whoosh` (blade change), `tick`
(focus move), `accept` (Accept), `back` (Back), `startup` (chime with the
boot splash, or when the library first shows when there is no splash),
`launch` (a launch sound with a longer soft tail), and
`error` (a short low tone for errors and failed launches). The sounds are seven
tiny WAV files embedded in the app and played with the Windows `winmm` call,
with no extra crate. With no audio device the app still starts and runs,
without sound. The theme editor has a **Sound** section for the same values.

Old theme files still load. The new fields are optional:

- `colors.live`: defaults to `#2FBFB3`.
- `background.wash`: defaults to 0.0 (no top wash).
- `layout.blade_slant`: defaults to 16.
- `fonts.family`: the old values `proportional` and `monospace` still work.
- `[motion]`: when missing, motion uses the built-in timings (`enabled = true`,
  `slide_ms = 180`, `streak_ms = 380`, `hero_fade_ms = 280`, `hero_drift = 0.03`,
  `bloom_ms = 1600`, `sheen_ms = 6500`, `sparkle_ms = 9000`, `focus_ms = 140`,
  `motif_ms = 12000`, `boot_ms = 1500`).
- `[blade_tints]`: when missing, every blade uses `colors.accent`.
- `[blade_motifs]`: when missing, no blade draws a background motif.
- `[sound]`: when missing, sounds use the built-in defaults (`enabled = true`,
  `volume = 0.6`, all seven events on). Old files with only the first four
  switches keep `startup`, `launch`, and `error` on.

## Library views and favorites

Each blade edge shows the view name and its live count:

- **All**, **Favorites**, **Recent**, **Playing**, **Backlog**, **Steam**,
  **Epic**, **GOG**, **Loose**, and **Hidden**.
- **Favorites** holds games you pin. Open a game and press **Add favorite**.
- **Recent** lists games you have launched, newest launch first.
- **Playing** lists games with status Playing. **Backlog** lists only games
  with status Backlog; it does not list every unplayed game. Both skip
  hidden games.
- **Surprise me** in the top bar opens a random game from the current view.
- Favorites show a small amber heart on the cover and in the info strip.
- The sort menu has **Playtime**. It lists the most played games first.
- The details screen shows **Playtime** and a **Playing now** line while a
  launched game runs.

### Search, filters, and jump to letter

- Search covers title, genre, publisher, developer, and tag names. It
  ignores letter case and updates the library as you type.
- **Sort & Filter** holds multi-select filters for source, genre, publisher,
  status, tags, played state, my rating, release decade, and missing games.
- Filters combine with AND between categories. Several values in one
  category combine with OR. For example: GOG or Steam, genre Puzzle or
  Adventure, unplayed, and 4 stars or more.
- Accept toggles a filter and keeps the panel open. Each chosen value shows a
  **✓**. **Clear all filters** clears them all; Back closes the panel.
- Every active choice shows as its own removable chip above the grid. Accept
  on a chip removes only that choice; **Clear all filters** clears them all.
- When the sort is **Title** and the list has 40 or more games, the top bar
  shows **Jump to letter...**. It opens an A to Z picker plus **#** for titles
  that start with a digit or symbol. Accept on a letter moves focus to the
  first game in that group and scrolls to it. Letters with no game are dim
  and cannot take focus. Back closes the picker.

### Group by series

- **Sort & Filter > Group by series** (Off / On) splits the grid and list
  into series sections with a header like `Mass Effect (4)`. The setting is
  saved as `group_series` and is off by default.
- Groups sort A to Z ignoring case. Inside a group, games sort by release
  date, oldest first, with no date last, then by title. Games without a
  series form one last group, **No series**.
- The sort key is paused while grouping is on; the overlay shows a note.
  The carousel ignores grouping. Search, filters, and collections still
  apply before grouping.
- Series names come from IGDB: the first collection name, else the first
  franchise name. Existing games fill their series on the next metadata
  refresh. Until then, a hint line above the grid says: `Series names come
  from IGDB. Use Refresh all in Settings to fill them.`

### Status, tags, notes, and play history

Open a game's details screen to see these near the interest stars.

- **Status**: press one of **No status**, **Backlog**, **Playing**,
  **Finished**, **On hold**, or **Dropped**. The current status shows a dot.
  The change saves at once. The Playing and Backlog sidebar views follow it.
- **Status on launch**: when a game with status **No status** or **Backlog**
  starts, EZF changes its status to **Playing** when the game process is
  seen. Exiting the game never changes the status. EZF never sets **Finished**
  or **Dropped** by itself; those stay the user's choice.
- **Tags**: press a tag to put it on the game or press it again to take it
  off. **+ New tag...** opens the on-screen keyboard. Tag names are trimmed,
  1 to 32 characters long, and unique ignoring case; a new name that matches
  an old tag reuses that tag. An empty or too-long name shows an error line.
- **Notes**: one line of up to 500 characters. Type with the real keyboard or
  focus the field and press **Start** to use the on-screen keyboard. **Save
  notes**, Enter, or Done on the keyboard saves; Cancel restores the old text.
- **Play history**: under **Playtime**, the last 10 finished sessions show
  newest first as `YYYY-MM-DD · <play time>` in local date form. With no
  sessions it says **No sessions yet.** With more than 10 it adds **Showing 10
  of N sessions.**
- The list layout and the info strip add the status label when a status is
  set. Tiles do not change.

### Collections

- Collections appear as blades in the deck after the fixed views. Each
  collection edge and blade header shows its game count.
- Press **+ Collection** in the view line of the active blade, type a name on
  the on-screen keyboard (or the real keyboard), and press **Done** (Start)
  to create it.
- Open a game's details screen and use **Add to collection** to add or remove
  it. Press a collection name to open it. Collections use the All view layout
  and support the same search, sort, and filter controls.
- A rescan does not remove collection membership.
- **Smart collections** fill themselves from rules. Press **+ Smart** in the
  view line of the active blade, type a name, and pick at least one rule
  with the same toggles as Sort & Filter. **Save** stores the rules; an
  empty name or no rules shows an error.
- A smart collection shows **· auto** on its edge and blade header with a
  live count of non-hidden games that pass its rules. Open it to see a summary line
  `Auto · GOG · Unplayed · 4★+` and an **Edit rules** button. Search, sort,
  layout, and grouping still work on top of the rules; the filter button is
  hidden there.
- Rules use AND between categories and OR inside one category, like filters.
  No game list is stored, so rescans, metadata changes, status, tags, and
  notes update the count by themselves. A rule left with no criteria matches
  no games and shows **No rules. Edit rules to choose games.**
- The editor's **Delete** asks **Confirm delete** / **Cancel**. Smart
  collections are not in a game's **Add to collection** list; a note says
  `Smart collections add games by their rules.`
- Collection names (manual and smart) are trimmed and unique ignoring case.

### Bulk select

- In Tiles or List layout (not Carousel), press **Select multiple** in the
  top bar or in the tile quick menu. Select mode starts with the focused game
  marked.
- In select mode, Accept on a game marks or unmarks it; a theme check mark
  shows on marked tiles and list rows. A bar above the grid shows
  `N selected` and **Add to collection**, **Set status**, **Add tag**,
  **Hide** (or **Unhide** in the Hidden view), and **Cancel**.
- Pick an option from the open picker. **Add tag** lists existing tags plus
  **New tag...** which opens the on-screen keyboard. The message line says
  `Updated N games.` Marks stay after an action so you can chain actions.
  After Hide or Unhide, games that left the view are unmarked; select mode
  ends when no marked game remains. Back (B / Escape) leaves select mode and
  clears marks. Launch, the quick menu, and details are off while selecting.
- Each bulk action runs in one database transaction. Existing collection
  links and tag links are skipped, not duplicated.

### Smart shelves

The **All** view shows smart shelves as compact horizontal rows above the
grid when the search is empty and no filter is set:

- **Continue playing**: launched games, newest launch first.
- **Favorites**: favorite games.
- **Top rated**: games with 4 or 5 stars, 5 stars first.
- **Unplayed**: games with no launches yet.

Hidden games never show on a shelf. Every shelf row has a faint mirrored
floor under its covers that fades out below the row. The row that holds
focus shows the strongest mirror. In **Settings > Smart shelves**, use
**Up**, **Down**, **Hide**, and **Show** to set which shelves appear and in
what order. The choice is saved in the `shelves` setting. Smart shelves can
overlap: a favorite can also be top rated.

### Tags in Settings

**Settings > Tags** lists every tag with its game count. **Delete** asks
with **Confirm delete** and **Cancel**. Confirming removes the tag from every
game and removes that tag name from every smart collection rule (ignoring
case); the games stay. A rule left with no criteria matches no games. The
message reports how many smart collections changed, for example
`Tag deleted. 2 smart collection(s) updated.`

## Attract mode and kiosk mode

Both options are in **Settings > Attract mode and kiosk**.

- **Attract mode** starts after the library has had no input for the idle
time (default 120 seconds; the button cycles 15, 30, 60, 120, 300, and 600
seconds). EZF shows a slow full-screen slideshow: Favorites first, then
Recent, then other games with art. The theme and logo stay visible. Any
keyboard, mouse, or gamepad input returns to the library.
- **Kiosk mode** hides the blade edges, the Settings edge, and the brand
  emblem, and keeps Back on the library. A pad cannot quit EZF from kiosk mode. To leave kiosk mode,
hold **Back + Start** on an XInput controller for 2 seconds. Kiosk mode is
saved in the `kiosk_mode` setting.

## Controller bridge (controller input for keyboard-only games)

Many PC games only read the keyboard and mouse. Like the Steam Input
keyboard-and-mouse template, EZF can translate an Xbox controller into
keyboard and mouse input for the game in front.

1. Connect an Xbox controller. Windows has the Xbox driver built in. Other
   pads work when they appear as an XInput device (for example through Steam
   Input or DS4Windows).
2. Open **Settings > Controller bridge** and press the button to turn it on.
   EZF remembers the choice.
3. Start a game from EZF. EZF minimizes, the bridge sends input to the game,
   and it stops by itself when the game exits.

The bridge does nothing while EZF is in front, so the pad still controls EZF.
The default **Keyboard and mouse** output uses XInput for reading and Win32
`SendInput` scan codes for sending, so it needs no extra software or drivers.
A profile can also use **Virtual pad** output; see below.

### Bridge profiles

Each game can use the default profile or a profile of its own.

- **Settings > Controller bridge** lists all profiles. **New profile...**
  makes a custom profile from the built-in mapping. **Duplicate** copies the
  selected profile. **Edit** opens the profile editor. **Delete profile**
  removes a custom profile. The built-in profile is read-only.
- In the profile editor, select a row and press Accept to capture a key or a
  mouse button. Left and right on a row cycle the output list. Enter key names
  with the keyboard. Press **Save profile** to keep it.
- A profile can bind pad buttons, D-pad, left stick, right stick, and triggers
  to a key, the left or right mouse button, mouse look, or nothing.
- Open a game's details screen to pick **Bridge profile** and **Bridge**:
  - **Use the bridge switch** follows the switch in Settings.
  - **On for this game** turns the bridge on when this game starts.
  - **Off for this game** keeps the bridge off for this game.
- In Settings, **Default profile** chooses the profile for games without
  their own. **Games set to Default** chooses whether those games follow the
  bridge switch or always use the bridge.

Built-in mapping:

- Left stick: WASD. D-pad: arrow keys.
- Right stick: mouse look.
- RT: left mouse button. LT: right mouse button.
- A: Space. B: Left Shift. X: E. Y: R.
- LB: Q. RB: F. Back: Tab. Start: Escape.

Each custom profile also has **Output** (Keyboard and mouse, or Virtual pad),
**Deadzone** (0.05 to 0.50), and **Sensitivity** (0.25 to 3.0).

### Virtual pad output

Games that read a gamepad but not the keyboard can receive a virtual Xbox 360
controller from the real pad. This needs **ViGEmBus** installed in Windows.
EZF loads `ViGEmClient.dll` at run time and does not install a driver or
download anything.

- Without ViGEmBus, **Keyboard and mouse** output still works. Settings >
  Controller bridge shows **Virtual pad** as unavailable with the reason:
  "Install ViGEmBus from its project page and restart EZF."
- With ViGEmBus, select **Virtual pad** in the profile. EZF sends the real pad
  state with the profile deadzone and sensitivity only while a tracked game
  runs and EZF is not in front.
- EZF releases the virtual pad when the game exits and when EZF closes.
- The virtual pad still cannot bypass anti-cheat. Some games ignore or block
  virtual and injected controllers. For those, use the game's own controller
  support or Steam Input.

### Play time

EZF starts a play session when a game starts and ends it when the game
process exits. The bridge turns on when the game process is seen and turns off
when it exits. Store games are matched by their install folder; GOG, Loose,
and Manual games are matched by their exe path.

- **Playtime** on the details screen shows the total time.
- The library sort menu has **Playtime**.
- If no game process is seen within 3 minutes after a launch, the session
  ends with zero time and the status line says "The game did not start."
- If EZF closes while a game runs (a crash or a power loss), the open session
  closes on the next start and adds no more than 24 hours.

Turn the bridge off for games that already support controllers, and use the
in-game control settings to adjust sensitivity or rebind keys. Some games with
kernel anti-cheat ignore injected input. For those, use the game's own
controller support or Steam Input. The same limit applies to **Virtual pad**
output.

## Launch options and manual add

- Open a game's details screen and find **Launch options**. Enter extra command
  arguments (for example `-windowed`), pick a working folder, and set **Run as
  administrator**. Press **Save launch options**. EZF splits and quotes the
  arguments for the command line.
- **Run as administrator** uses the Windows `runas` prompt. If the prompt is
  refused or cancelled, EZF shows a clear launch error.
- Add a game that no scan finds in **Settings > Add game by hand**: pick an
  exe, type a title, and press **Add game**. Manual games have the `Manual`
  source and stay after a rescan. If an exe is missing, EZF marks the game
  missing and keeps it.

## Details, art, and discovery

- **Gallery**: when a game has extra artwork, the details screen shows a
  preview and a strip of art. Use the arrow buttons to browse the art.
- **Scores**: the details screen shows the IGDB rating and rating count when
  present, next to the player counts. A metadata refresh fetches these values.
- **More like this**: the details screen shows a short row of games with the
  same genre or publisher, ranked by interest then title. Select a tile to open
  its details page.
- **GIF and MP4 loops**: covers, gallery art, backgrounds, and the details
  preview accept `.gif`, `.mp4`, `.m4v`, and `.mov` files as well as still
  images. A focused cover loops; a background loops while it is shown. A small
  **GIF** or **MP4** badge marks animated art.
- **Gameplay preview**: when the game has an animated background or artwork,
  or a loop video or GIF in its install folder (or a `media`, `movies`,
  `videos`, `trailer`, or `preview` subfolder), the details screen shows a
  small **Gameplay preview** window. Press **Hide preview window** to hide it;
  press **Show preview window** to bring it back. The width is set in the
  theme (`preview_width`, 160 to 520).
- **Bad files**: a file that cannot be decoded shows **Could not load this
  file.** and is not decoded again.
- **Trailers**: when IGDB lists a trailer, the details screen shows **Watch
  trailer**. It opens the YouTube link in the default browser.
- **Theme media switches**: theme files have a `[media]` table with
  `animate_cover`, `background_loop`, `preview_window`, and `preview_width`.
  The theme editor has a **Media loops** section for the same values. Old
  theme files without `[media]` use the defaults: all on, width 260.
- **Paused playback**: loops pause while the window is minimized and when
  they are off screen. A paused loop keeps its place. Long clips stop after
  20 seconds and start again.

## Data safety and recovery

- **Backups**: before a database migration, EZF copies the old database to
  `%APPDATA%\EZF\backups\ezf-<schema>-<date>.db` and keeps the last 5 copies.
  **Settings > Backups** has **Back up now**, a list of backups, and
  **Restore**. Restore asks for confirmation, closes the database, copies the
  backup back, and asks you to restart EZF.
- **Export and import**: **Settings > Export and import** writes a JSON file
  with ratings, favorites, custom art paths, collections, launch options,
  bridge profiles, playtime, status, notes, and tag names. Leave the path
  empty to use the default file in `%APPDATA%\EZF`. Import merges by
  `(source, source_id)` and never deletes existing data. Import applies a
  status only when the local status is **No status**, applies notes only when
  local notes are empty, and adds every exported tag name. Old export files
  without status, notes, or tags still import. The file also stores smart
  collection rules as `smart_collections`. Import creates any smart
  collection whose name is missing (ignoring case) and never overwrites an
  existing name; an inactive exported rule is skipped. Old export files
  without `smart_collections` still import.
- **Diagnostics**: the log keeps the last 500 lines of scan, launch, metadata,
  bridge, backup, and data messages with times. Show **Settings > Diagnostics**
  and press **Copy** to copy the log. The log does not include game details or
  secrets; the IGDB secret is masked. Failures before the window opens, and
  panics, are written to `%APPDATA%\EZF\logs\startup.log`.

## Shortcuts

- **Long-press A** on a library tile for about 500 ms opens a quick menu:
  Launch, Add/Remove favorite, Hide/Unhide, Add/Remove from Play next, Open
  details, Select multiple (not in Carousel), and Cancel. A small ring shows
  the hold time on the focused tile.
- **Play next** queue: add or remove a game from its details screen or the
  quick menu. When a tracked game exits, EZF shows **Play next: <title>** with
  **Launch** and **Not now**. The queue is stored in settings as a JSON list of
  game ids, and missing games are removed from it.
- **Start EZF with Windows**: the toggle in **Settings > Start with Windows**
  adds or removes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\EZF`
  with `reg.exe`. EZF changes it only when you press the toggle. The startup
  launch adds `--startup`. That launch skips the boot splash, opens EZF
  minimized in the taskbar, and plays the startup chime when the library
  first shows, so it does not chime or cover the screen at sign-in; kiosk
  mode still opens fullscreen. A second launch while EZF runs only brings the
  open window to the front.
- **Filter chips**: every active filter choice shows as a small removable
  chip above the library grid, plus **Clear all filters**, in addition to the
  sort/filter overlay. Accept on a chip removes only that choice.
- **Jump to letter...**: shown in the top bar when the sort is Title and the
  list has 40 or more games. Opens an A to Z (plus #) picker that jumps focus
  to the first matching game.

## Controls

- Gamepad: D-pad or left stick moves focus, A selects, hold A on a tile for
  the quick menu, B goes back, LB / RB switch blade (views and collections),
  Start changes
  layout (or opens the on-screen keyboard on a text field), View opens sort
  and filter.
- Keyboard: arrows move focus, Enter selects, Escape goes back, Alt+Left/Right
  switch view, Alt+M changes layout (or opens the on-screen keyboard on a
  text field), Alt+V opens sort and filter.
- Mouse: click selects, wheel scrolls.
- In kiosk mode, hold Back + Start for 2 seconds to leave kiosk mode.

Text fields show a small **keyboard: Start** hint. They work with the real
keyboard and with the controller on-screen keyboard. The fields are search,
IGDB client ID and secret, fix-match search, theme name, theme color hex
values, bridge profile name, launch arguments, manual game title, data file
path, new tag name, game notes, smart collection name, and the bulk new tag
name. Focus a field and press Start to open the
modal keyboard: D-pad or stick moves, A types, B deletes one character,
Start confirms (Done), and Cancel restores the old text. Search updates the
library as you type. Shift makes the next letter upper case; Space, Clear,
Backspace, letters, digits, and common symbols are on the grid. The real
keyboard still works while the on-screen keyboard is open.

## Checks

```bash
cargo test -p ezf-core -p ezf
cargo check --workspace
cargo build --release -p ezf
```

Unit tests for the app crate run with `cargo test -p ezf` (theme, settings,
images, widgets, library sorting, and theme editor helpers).

The manual test checklist is in
`docs/superpowers/checklists/2026-12-24-ezf-manual-test-checklist.md`.

## License

EZF is open source under the MIT License. See `LICENSE`.
