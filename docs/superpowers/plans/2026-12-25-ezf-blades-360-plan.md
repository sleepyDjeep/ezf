# EZF — 360 Blades Look and Feel Plan

Date: 2026-12-25
Builds on: `docs/superpowers/plans/2026-12-24-ezf-followup-plan.md` and the
Ember Blade theme and motion pass.

Goal: make the library look and feel closer to the Xbox 360 blades menu. The
current library has the colors, fonts, blade plates, and motion, but the blades
are only a lit row in a sidebar. This plan turns them into a real blade stack
and adds the depth, surface detail, and feedback that the 360 dashboard had.

Do the steps in order. Each step ends in a build that works. Steps 1, 2, and 3
form one release, **Blade Stack**. Steps 4 to 12 are separate releases.

Timings stay in the optional `[motion]` theme table: `enabled`, `slide_ms`,
`streak_ms`, `hero_fade_ms`, `hero_drift`, `bloom_ms`, `sheen_ms`. Old theme
files keep loading with the built-in defaults.

## Value order at a glance

| Step | Change | Value | Cost | Release |
|------|--------|-------|------|---------|
| 1 | Slide the whole blade stack, not just the lit row | High | High | Blade Stack |
| 2 | 3D tilt and depth layers (parallax) | High | Medium | Blade Stack |
| 3 | Real blade surface: gloss, glass gauze, bright bevel | High | Medium | Blade Stack |
| 4 | Stage game art as a blade cover, not a wallpaper | High | Medium | Separate |
| 5 | Ambient sparkle or slow light wave in the background | Medium | Low | Separate |
| 6 | Stagger content in after a blade change | Medium | Low | Separate |
| 7 | Animated focus growth and cover reflections | Medium | Medium | Separate |
| 8 | Short UI sounds: blade whoosh, move tick, accept, back | Medium | Medium | Separate |
| 9 | Per-blade accent tint and edge labels | Low | Low | Separate |
| 10 | Use blade transitions on every screen | Low | Medium | Separate |
| 11 | Animated loading and launch moment | Low | Low | Separate |
| 12 | Motion comfort preset ("reduce motion") | Low | Low | Separate |

---

## Step 1 — Slide the whole blade stack, not just the lit row

**Goal:** each sidebar view is a full-height blade panel beside the content, not
a row in a list. The active blade fills the deck and holds the content. Thin
slanted edges of the other blades stay visible on the left and right. LB/RB and
a click on an edge switch blades, and the whole stack slides sideways with
easing: the old blade leaves, the new one arrives.

**Why:** This is the core of the 360 blades look. A lit row sliding inside a
static sidebar reads as a menu highlight, not a stack of blades.

**Scope:**
- Under the top bar, a blade deck fills the screen. The active view or
  collection is the wide active blade. Two neighbors peek on each side in
  circular order. A Settings edge stays pinned at the far right.
- Neighbor edges stack their title letters vertically. Clicking an edge opens
  that blade. LB/RB cycle through all blades, collections included.
- The brand emblem moves to the left end of the top bar.
- Content keeps its widgets and focus rules inside the active blade.
- Kiosk mode shows the active blade content only, with no edges or Settings.

**Done when:** view and collection changes slide the lit blade across the deck
with an ease-out curve, all views, collections, and Settings stay reachable,
and the tests pass.

## Step 2 — 3D tilt and depth layers (parallax)

**Goal:** blades skew and narrow as they enter or leave. The background art
moves slowest, the blade panel moves at a middle speed, and text and buttons
move fastest.

**Why:** The 360 blades feel like physical slats with depth. A flat slide has
no volume. This makes the motion feel like the dashboard.

**Scope:**
- During `slide_ms`, the incoming panel is a little narrower and sheared. The
  outgoing panel shears the other way as it leaves.
- The hero art drifts by a small amount in the same direction as the slide,
  with extra zoom so no edge shows. The panel moves more, and content moves
  most.
- The streak (`streak_ms`) sweeps over the moving panel.
- With motion off, or `slide_ms = 0`, the layout changes in one frame.

**Done when:** a blade change shows visible depth order (art, then panel, then
content) and still ends exactly on the final layout.

## Step 3 — Real blade surface: gloss, glass gauze, bright bevel

**Goal:** stop the plates being three flat gradient strips. Add a strong top
gloss, a soft vertical gradient with faint diagonal gauze lines, a bright inner
bevel on the lit edge, and a darker back edge on the inactive blades.

**Why:** Our plates are flat compared with the lit glass of the 360 blades.
This adds the most richness per line of code and works even when nothing moves.

**Scope:**
- Active blade face: translucent dark glass panel so the hero art shows
  through softly. Top gloss, faint gauze streaks, bright left bar, top sheen,
  right bevel line, and the slow sheen sweep.
- Hero band and other lit plates share the gloss and bevel.
- Inactive edges: darker gradient, thin lit edge on the side that faces the
  active blade, and a dark back edge. Far edges are narrower and dimmer than
  near ones.
- All colors come from the theme. No images or new crates.

**Done when:** active blade, neighbor edges, and hero band all read as lit
glass plates, and the theme editor preview and tests still pass.

## Step 4 — Stage game art as a blade cover, not a wallpaper

**Goal:** put the focused game's art inside the blade beside the title, tilted a
little, with a soft reflection below and a glow behind it. Keep the full-screen
art dimmer and slower.

**Why:** Focus changes currently swap one full-screen image. A framed cover in
the blade gives each game a clear hero object and makes crossfade and drift
easy to read.

**Scope:** hero band cover area, reflection blob, glow, and reuse of the hero
crossfade timing. Cover art comes from the existing image cache.

**Done when:** focus moves show the cover crossfading and drifting inside the
hero band, with no extra image decodes.

## Step 5 — Ambient sparkle or slow light wave in the background

**Goal:** add a sparse field of soft dots drifting upward, or a wave that
passes through the blurred art, at very low opacity.

**Why:** The 360 dashboard felt alive when idle. This fills empty dark areas
without distracting from the library.

**Scope:** deterministic pseudo-random dots seeded per game, cheap quads, a
new optional `[motion]` period (default off or slow), and a cap of about 30
frames per second while idle.

**Done when:** the effect is visible at rest, turns off with the motion switch,
and adds no measurable idle cost when off.

## Step 6 — Stagger content in after a blade change

**Goal:** after the blade slides, fade and slide the shelf rows, heading, chips,
and buttons in one after another with short delays.

**Why:** All content appears in one frame today. A short stagger makes the
screen feel assembled instead of swapped.

**Scope:** per-element start delay based on row index, tied to `slide_ms`; off
when motion is off. No change to focus order or hit areas once settled.

**Done when:** a blade change shows a clean top-to-bottom or left-to-right
entrance and the final layout is identical to a static draw.

## Step 7 — Animated focus growth and cover reflections

**Goal:** let the focused tile grow with a short ease instead of jumping, and
add a faint mirrored cover reflection under focused tiles.

**Why:** Focus moves are the most repeated action. Smooth scale feels better,
and reflections are a 360 menu hallmark.

**Scope:** small focus animation state keyed by widget id; reflection drawn from
the existing cover texture with a vertical alpha fade. Motion off keeps the
current instant growth.

**Done when:** D-pad browsing on tiles and rows glides between focus sizes and
the reflection does not change layout sizes.

## Step 8 — Short UI sounds: blade whoosh, move tick, accept, back

**Goal:** one short whoosh on blade change, a soft tick on focus moves, and a
confirm sound on Accept.

**Why:** A large part of the 360 feel was sound tied to motion. This costs more
because it needs an audio dependency and audio files, but it changes perceived
quality a lot.

**Scope:** audio output crate, tiny embedded WAV assets, a new `[sound]` theme
table with `enabled`, `volume`, and per-event switches. Sounds fire from the
same events as the motion.

**Done when:** sounds play on the right events, can be muted in the theme
editor, and the app starts cleanly when no audio device exists.

## Step 9 — Per-blade accent tint and edge labels

**Goal:** let each blade pick a soft tint from the theme accent or a fixed set,
and show the next blade's title on its narrow edge.

**Why:** It helps tell blades apart at a glance and makes the side edges
useful, not just decoration.

**Scope:** optional theme map of view to tint color with a fallback to the
global accent. Keep old themes looking the same. Edge labels already exist from
step 1; this adds tints and polish.

**Done when:** views are easy to tell apart, old themes use the single accent,
and contrast stays readable with all built-in fonts.

## Step 10 — Use blade transitions on every screen

**Goal:** slide or fade the hero band into the details screen and open
settings and sort/filter over the library with a short blade-style push instead
of a hard cut.

**Why:** Hard cuts break the dashboard illusion. One shared transition system
keeps the cost low.

**Scope:** a small shared screen transition in `motion.rs`, applied in the app
screen switch and overlay draws. Respect the motion switch.

**Done when:** opening and closing details, settings, and sort/filter shows the
shared transition, and back navigation keeps its state.

## Step 11 — Animated loading and launch moment

**Goal:** let the emblem do a short shine or sweep on the loading screen, and
add a small launching wipe when a game starts.

**Why:** The 360 boot animation set the tone from the first second. This is
cheap once the sheen exists, but it shows only briefly.

**Scope:** sheen over the emblem badge, a short reveal when launch starts, and
cancellation if the launch fails.

**Done when:** loading and launch show the animation and any launch failure
still shows its message.

## Step 12 — Motion comfort preset ("reduce motion")

**Goal:** add a "reduce motion" option that keeps the blade slide short, drops
drift, bloom, and sheen, and removes tilt and parallax.

**Why:** Motion that looks good to most can bother some users, and slow
machines benefit.

**Scope:** a theme editor button that writes the existing `[motion]` values to
a safe preset (for example `slide_ms = 100`, `streak_ms = 0`, `hero_fade_ms = 120`,
`hero_drift = 0`, `bloom_ms = 0`, `sheen_ms = 0`), plus a check that turns off
tilt and parallax when effects are off.

**Done when:** one button or theme flag makes the whole app calm, and old
themes without it keep full motion.

---

## Checks for every step

- `cargo test --workspace` passes.
- `cargo build --release -p ezf` builds.
- The app starts on a temp copy of the library and a slow-motion test theme.
- The real `%APPDATA%/EZF/ezf.db` is never opened for writing.
- `README.md` and the built-in `theme_default.toml` list any new theme fields.
