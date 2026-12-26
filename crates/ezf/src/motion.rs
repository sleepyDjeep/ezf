//! Motion timing helpers and small transition records.
//!
//! All timing math lives here as pure functions so it can be tested without a
//! window. Theme values in `[motion]` control the durations and periods; a
//! zero duration turns that motion off.

use eframe::egui::{Rect, Vec2, vec2};

/// Frame gap for ambient motion (focus bloom, sheen, hero drift): about
/// 30 frames per second. Event motion (slide, streak, crossfade) repaints
/// every frame while it runs and stops when done.
pub const AMBIENT_FRAME_MS: u64 = 33;

/// Split point of the shared 360-style curve: the wind-up takes the first
/// 18% of the time and covers about a quarter of the distance.
const BLADE_CURVE_SPLIT: f32 = 0.18;

/// Shared 360-style motion curve for the blade slide, screen push, focus
/// growth, and launch wipe. A short wind-up leads into a fast middle and a
/// long soft settle. Monotonic on 0..1 with no overshoot: 0 gives 0, 1 gives
/// 1, and values outside 0..1 are clamped.
pub fn blade_curve(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let s = BLADE_CURVE_SPLIT;
    let tail = 1.0 - s;
    // Phase two is `1 - b * (1 - t)^3`; phase one is `a * t^2`. Pick `a` and
    // `b` so value and slope meet at the split, which gives one smooth curve.
    let b = 1.0 / (tail * tail * (1.0 + 0.5 * s));
    let a = 3.0 * b * tail * tail / (2.0 * s);
    if t < s {
        a * t * t
    } else {
        1.0 - b * (1.0 - t).powi(3)
    }
}

/// Progress in 0..1 from elapsed seconds and a duration in milliseconds.
/// A zero or negative duration counts as finished (1.0).
pub fn progress(elapsed_s: f64, duration_ms: f32) -> f32 {
    if duration_ms <= 0.0 {
        return 1.0;
    }
    ((elapsed_s as f32) / (duration_ms / 1000.0)).clamp(0.0, 1.0)
}

/// Next value of an animated focus amount that moves from `current` toward
/// `target` (both 0..1). `elapsed_s` is the time since the last frame and
/// `duration_ms` the full travel time from 0 to 1. A zero duration jumps to
/// the target at once.
pub fn focus_step(current: f32, target: f32, elapsed_s: f64, duration_ms: f32) -> f32 {
    let current = current.clamp(0.0, 1.0);
    let target = target.clamp(0.0, 1.0);
    if duration_ms <= 0.0 || elapsed_s <= 0.0 {
        return target;
    }
    let step = (elapsed_s as f32) / (duration_ms / 1000.0);
    if current < target {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

/// Linear blend between two rects, for the gliding focus plate.
pub fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: f32, y: f32| x + (y - x) * t;
    Rect::from_min_max(
        eframe::egui::pos2(mix(a.left(), b.left()), mix(a.top(), b.top())),
        eframe::egui::pos2(mix(a.right(), b.right()), mix(a.bottom(), b.bottom())),
    )
}

/// One lit focus plate that glides from the old focused item to the new one.
/// The plate is keyed by the focused widget, so a scroll that moves the same
/// item makes the plate follow, and a focus change glides across the gap.
#[derive(Debug, Clone)]
pub struct FocusGlide {
    key: Option<u64>,
    from: Rect,
    to: Rect,
    start: f64,
    duration_ms: f32,
    active: bool,
    shown: bool,
}

impl Default for FocusGlide {
    fn default() -> Self {
        Self {
            key: None,
            from: Rect::NOTHING,
            to: Rect::NOTHING,
            start: 0.0,
            duration_ms: 0.0,
            active: false,
            shown: false,
        }
    }
}

impl FocusGlide {
    /// Point the plate at the focused widget `key` with rect `rect` in screen
    /// space. A new key glides from the plate's current position to `rect`
    /// over `duration_ms`. `animate = false` or a zero duration jumps at once.
    pub fn retarget(&mut self, now: f64, key: u64, rect: Rect, animate: bool, duration_ms: f32) {
        let anim = animate && duration_ms > 0.0;
        if !self.shown {
            self.shown = true;
            self.key = Some(key);
            self.from = rect;
            self.to = rect;
            self.active = false;
            return;
        }
        if self.key != Some(key) {
            let current = self.current(now);
            self.key = Some(key);
            self.to = rect;
            if anim && current != rect {
                self.from = current;
                self.start = now;
                self.duration_ms = duration_ms;
                self.active = true;
            } else {
                self.from = rect;
                self.active = false;
            }
        } else if self.to != rect {
            // The same item moved (a scroll or a layout change): follow it.
            // While a glide runs, only the target moves; the plate eases to it.
            self.to = rect;
            if !self.active {
                self.from = rect;
            }
        }
    }

    fn current(&self, now: f64) -> Rect {
        if !self.active {
            return self.to;
        }
        let p = progress(now - self.start, self.duration_ms);
        lerp_rect(self.from, self.to, blade_curve(p))
    }

    /// Plate rect in screen space and glide progress (0..1), or `None` when no
    /// plate is shown. Clears the active glide when the duration has run out.
    pub fn sample(&mut self, now: f64) -> Option<(Rect, f32)> {
        if !self.shown {
            return None;
        }
        if !self.active {
            return Some((self.to, 1.0));
        }
        let p = progress(now - self.start, self.duration_ms);
        if p >= 1.0 {
            self.active = false;
            self.from = self.to;
            return Some((self.to, 1.0));
        }
        let eased = blade_curve(p);
        Some((lerp_rect(self.from, self.to, eased), eased))
    }

    /// True while the plate is gliding toward its target.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Hide the plate when focus leaves the games.
    pub fn clear(&mut self) {
        self.shown = false;
        self.active = false;
        self.key = None;
    }
}

/// One sampled frame of the startup boot splash: progress 0..1, the opacity
/// of the emblem and text, and the opacity of the full-screen cover. The
/// cover stays opaque while the content holds and fades out at the end to
/// reveal the library.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplashState {
    pub progress: f32,
    pub alpha: f32,
    pub cover: f32,
}

/// Short boot splash shown once at startup: the emblem and text fade in
/// fast, hold, and fade out with the cover to the library. A zero duration
/// or motion off skips it.
#[derive(Debug, Clone, Default)]
pub struct BootSplash {
    pub active: bool,
    pub start: f64,
    pub duration_ms: f32,
}

impl BootSplash {
    /// Start the splash. A zero duration does nothing.
    pub fn start(&mut self, now: f64, duration_ms: f32) {
        if duration_ms <= 0.0 {
            self.active = false;
            return;
        }
        self.active = true;
        self.start = now;
        self.duration_ms = duration_ms;
    }

    /// Current splash frame while it runs, or `None` when idle or done.
    /// Clears `active` when the duration has run out.
    pub fn sample(&mut self, now: f64) -> Option<SplashState> {
        if !self.active {
            return None;
        }
        let p = progress(now - self.start, self.duration_ms);
        if p >= 1.0 {
            self.active = false;
            return None;
        }
        let fade_in = (p / 0.12).min(1.0);
        let fade_out = ((1.0 - p) / 0.35).min(1.0);
        Some(SplashState {
            progress: p,
            alpha: fade_in.min(fade_out).clamp(0.0, 1.0),
            cover: fade_out.clamp(0.0, 1.0),
        })
    }
}

/// Position of a one-way sweep in 0..1, or `None` during the rest part of
/// the cycle. The sweep takes `SWEEP_FRACTION` of the period.
pub const SWEEP_FRACTION: f32 = 0.55;

pub fn sweep_phase(time_s: f32, period_ms: f32) -> Option<f32> {
    if period_ms <= 0.0 {
        return None;
    }
    let cycle = period_ms / 1000.0;
    let phase = (time_s.rem_euclid(cycle)) / cycle;
    if phase < SWEEP_FRACTION {
        Some(phase / SWEEP_FRACTION)
    } else {
        None
    }
}

/// Slow 0..1 pulse for the focus bloom. A zero period gives 0.
pub fn bloom_pulse(time_s: f32, period_ms: f32) -> f32 {
    if period_ms <= 0.0 {
        return 0.0;
    }
    let phase = std::f32::consts::TAU * time_s / (period_ms / 1000.0);
    0.5 - 0.5 * phase.cos()
}

/// Cover-fit rect for an image in `area`, zoomed by `zoom` (a fraction, for
/// example 0.03 = 3% bigger) and panned by `pan` (-1..1 on each axis) inside
/// the extra margin. With zoom 0 and pan 0 this is the plain cover rect.
pub fn drift_rect(area: Rect, image_size: Vec2, zoom: f32, pan: Vec2) -> Rect {
    if image_size.x <= 0.0 || image_size.y <= 0.0 {
        return area;
    }
    let zoom = zoom.clamp(0.0, 0.5);
    let scale = (area.width() / image_size.x).max(area.height() / image_size.y);
    let size = image_size * scale * (1.0 + zoom);
    let extra_x = ((size.x - area.width()) * 0.5).max(0.0);
    let extra_y = ((size.y - area.height()) * 0.5).max(0.0);
    let offset = vec2(
        pan.x.clamp(-1.0, 1.0) * extra_x,
        pan.y.clamp(-1.0, 1.0) * extra_y,
    );
    Rect::from_center_size(area.center() + offset, size)
}

/// Slow pan for hero art drift, -1..1 on each axis. The two axes use
/// different periods so the motion does not repeat in a short loop.
pub fn drift_pan(time_s: f32) -> Vec2 {
    const PERIOD_X: f32 = 23.0;
    const PERIOD_Y: f32 = 31.0;
    vec2(
        (std::f32::consts::TAU * time_s / PERIOD_X).sin(),
        (std::f32::consts::TAU * time_s / PERIOD_Y + 0.7).sin(),
    )
}

/// Blade deck transition: which blade is active, which blade was active
/// before, and when the slide and streak started.
#[derive(Debug, Clone, Default)]
pub struct BladeSlide {
    pub last_key: Option<egui::Id>,
    pub last_index: Option<usize>,
    pub last_label: String,
    pub last_count: Option<usize>,
    pub moving: bool,
    /// +1 when moving to the next blade (content flows left), -1 for previous.
    pub dir: f32,
    pub from_index: Option<usize>,
    pub prev_label: String,
    pub prev_count: Option<usize>,
    pub slide_start: f64,
    pub streak_start: f64,
}

/// Hero background crossfade: the path on screen, the previous path still
/// fading out, and when the fade started.
#[derive(Debug, Clone, Default)]
pub struct HeroFade {
    pub shown: Option<String>,
    pub previous: Option<String>,
    pub start: f64,
    pub started: bool,
}

/// Share of `slide_ms` used to spread the start delays of staggered content.
pub const STAGGER_SPREAD: f32 = 0.40;
/// Share of `slide_ms` that one staggered item takes to fade and slide in.
pub const STAGGER_ITEM: f32 = 0.50;
/// Number of stagger slots counted for start delays. Items after this share
/// the last delay, so the whole entrance always ends before `slide_ms`.
pub const STAGGER_SLOTS: usize = 10;

/// Entrance progress in 0..1 for content item `index` of `count` after a
/// blade change. Item delays spread over the first part of `slide_ms`; every
/// item finishes before `slide_ms` runs out. A zero slide gives 1.0.
pub fn stagger_progress(elapsed_s: f64, slide_ms: f32, index: usize, count: usize) -> f32 {
    if slide_ms <= 0.0 {
        return 1.0;
    }
    let count = count.clamp(1, STAGGER_SLOTS);
    let idx = index.min(count - 1) as f32;
    let delay_s = ((slide_ms * STAGGER_SPREAD) * (idx / count as f32) / 1000.0) as f64;
    progress(elapsed_s - delay_s, slide_ms * STAGGER_ITEM)
}

/// Staggered content entrance after a blade change: whether it runs, when it
/// started, the slide length, and how many slots it counts.
#[derive(Debug, Clone, Default)]
pub struct Stagger {
    pub active: bool,
    pub start: f64,
    pub slide_ms: f32,
    pub count: usize,
}

impl Stagger {
    /// Progress in 0..1 for element `index`. Gives 1.0 when no stagger runs.
    pub fn progress(&self, now: f64, index: usize) -> f32 {
        if !self.active {
            return 1.0;
        }
        stagger_progress(now - self.start, self.slide_ms, index, self.count)
    }
}

/// Period of the short repeating shine over the loading emblem, in ms.
pub const LOADING_SHINE_MS: f32 = 1200.0;

/// One sampled frame of the shared screen push: remaining offset as a
/// fraction of the push distance (1 at start, 0 at end), opacity in 0..1,
/// and direction (+1 forward into a screen, -1 back to the library).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PushState {
    pub offset: f32,
    pub alpha: f32,
    pub dir: f32,
}

/// Shared screen transition used when the active screen or overlay changes.
/// A zero duration turns the push off, so the new screen shows at once.
#[derive(Debug, Clone, Default)]
pub struct ScreenPush {
    pub active: bool,
    pub start: f64,
    pub duration_ms: f32,
    pub dir: f32,
}

impl ScreenPush {
    /// Start a push with `duration_ms` and direction `dir`. A zero duration
    /// does nothing.
    pub fn start(&mut self, now: f64, duration_ms: f32, dir: f32) {
        if duration_ms <= 0.0 {
            self.active = false;
            return;
        }
        self.active = true;
        self.start = now;
        self.duration_ms = duration_ms;
        self.dir = dir;
    }

    /// Current push state while it runs, or `None` when idle or done. Clears
    /// `active` when the duration has run out.
    pub fn sample(&mut self, now: f64) -> Option<PushState> {
        if !self.active {
            return None;
        }
        let p = progress(now - self.start, self.duration_ms);
        if p >= 1.0 {
            self.active = false;
            return None;
        }
        let eased = blade_curve(p);
        Some(PushState {
            offset: 1.0 - eased,
            alpha: 0.2 + 0.8 * eased,
            dir: self.dir,
        })
    }
}

/// Duration of the short launch wipe, in milliseconds.
pub const LAUNCH_WIPE_MS: f32 = 520.0;

/// One sampled frame of the launch wipe: progress 0..1 and opacity 0..1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WipeState {
    pub progress: f32,
    pub alpha: f32,
}

/// Short reveal shown while a game starts. `cancel` stops it at once, so a
/// failed launch only shows its error message.
#[derive(Debug, Clone, Default)]
pub struct LaunchWipe {
    pub active: bool,
    pub start: f64,
    pub duration_ms: f32,
}

impl LaunchWipe {
    /// Start the wipe. A zero duration does nothing.
    pub fn start(&mut self, now: f64, duration_ms: f32) {
        if duration_ms <= 0.0 {
            self.active = false;
            return;
        }
        self.active = true;
        self.start = now;
        self.duration_ms = duration_ms;
    }

    /// Stop the wipe at once.
    pub fn cancel(&mut self) {
        self.active = false;
    }

    /// Current wipe state while it runs, or `None` when idle or done.
    pub fn sample(&mut self, now: f64) -> Option<WipeState> {
        if !self.active {
            return None;
        }
        let p = progress(now - self.start, self.duration_ms);
        if p >= 1.0 {
            self.active = false;
            return None;
        }
        // Fade in over the first 15% and out over the last 25%.
        let fade_in = (p / 0.15).min(1.0);
        let fade_out = ((1.0 - p) / 0.25).min(1.0);
        Some(WipeState {
            progress: p,
            alpha: fade_in.min(fade_out).clamp(0.0, 1.0),
        })
    }
}

/// Number of ambient sparkle dots in the background field.
pub const SPARKLE_COUNT: usize = 24;

/// One ambient sparkle: deterministic base position, rise speed, sway, size,
/// and alpha, all from the seed. Positions are fractions of the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sparkle {
    pub x: f32,
    pub y: f32,
    /// Rise speed in screen heights per second.
    pub rise: f32,
    /// Side sway in screen widths.
    pub sway: f32,
    pub phase: f32,
    pub radius: f32,
    pub alpha: f32,
}

/// Deterministic pseudo-random value in 0..1 from a seed and a salt.
fn hash01(seed: u64, salt: u64) -> f32 {
    let mut z = seed
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(salt.wrapping_mul(0xBF58_476D_1CE4_E5B9));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / 16_777_216.0
}

/// The `index`-th sparkle for a seed. The field is the same every time for
/// the same seed, so it never flickers or changes on redraw.
pub fn sparkle(seed: u64, index: usize) -> Sparkle {
    let s = seed.wrapping_add((index as u64 + 1).wrapping_mul(0x1000_0000_1B3));
    let h = |salt: u64| hash01(s, salt);
    Sparkle {
        x: h(1),
        y: h(2),
        rise: 0.012 + 0.028 * h(3),
        sway: 0.006 + 0.014 * h(4),
        phase: h(5) * std::f32::consts::TAU,
        radius: 1.2 + 2.0 * h(6),
        alpha: 0.25 + 0.55 * h(7),
    }
}

/// Position of a sparkle at `time_s`, as fractions of the screen (0..1).
/// Dots rise slowly and wrap from the top back to the bottom.
pub fn sparkle_pos(sp: &Sparkle, time_s: f32) -> Vec2 {
    let y = (sp.y - time_s * sp.rise).rem_euclid(1.0);
    let sway = (std::f32::consts::TAU * time_s / 7.0 + sp.phase).sin() * sp.sway;
    let x = (sp.x + sway).clamp(0.0, 1.0);
    vec2(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    #[test]
    fn shared_blade_curve_is_smooth_monotonic_and_settles() {
        assert_eq!(blade_curve(0.0), 0.0);
        assert_eq!(blade_curve(1.0), 1.0);
        assert_eq!(blade_curve(-2.0), 0.0, "clamped at the start");
        assert_eq!(blade_curve(2.0), 1.0, "clamped at the end");
        assert!(blade_curve(0.10) < 0.10, "short wind-up starts slower than linear");
        assert!(blade_curve(0.5) > 0.5, "fast middle");
        let h = 0.001;
        let slope = |t: f32| (blade_curve(t + h) - blade_curve(t)) / h;
        assert!(slope(0.30) > slope(0.10), "accelerates into the middle");
        assert!(slope(0.60) > slope(0.95) * 10.0, "long soft settle at the end");
        let mut prev = 0.0;
        for i in 0..=200 {
            let v = blade_curve(i as f32 / 200.0);
            assert!(v >= prev && v <= 1.0, "monotonic with no overshoot");
            prev = v;
        }
        // Value and slope meet at the split, so the curve has no kink.
        let left_slope =
            (blade_curve(BLADE_CURVE_SPLIT) - blade_curve(BLADE_CURVE_SPLIT - h)) / h;
        let right_slope =
            (blade_curve(BLADE_CURVE_SPLIT + h) - blade_curve(BLADE_CURVE_SPLIT)) / h;
        assert!(
            (left_slope - right_slope).abs() < 0.05,
            "slope stays continuous at the split"
        );
        assert_eq!(progress(0.0, 200.0), 0.0);
        assert_eq!(progress(0.1, 200.0), 0.5);
        assert_eq!(progress(5.0, 200.0), 1.0);
        assert_eq!(progress(0.0, 0.0), 1.0, "zero duration is done at once");
        assert_eq!(progress(0.0, -5.0), 1.0);
    }

    #[test]
    fn bloom_pulse_moves_between_zero_and_one() {
        let period = 1600.0;
        assert!((bloom_pulse(0.0, period) - 0.0).abs() < 1e-6);
        assert!((bloom_pulse(0.8, period) - 1.0).abs() < 1e-6);
        assert!((bloom_pulse(0.4, period) - 0.5).abs() < 1e-4);
        assert_eq!(bloom_pulse(3.3, 0.0), 0.0, "zero period turns the pulse off");
    }

    #[test]
    fn sweep_has_a_moving_part_and_a_rest() {
        let period = 6000.0;
        assert_eq!(sweep_phase(0.0, period), Some(0.0));
        let mid = sweep_phase(1.65, period).unwrap();
        assert!((mid - 0.5).abs() < 1e-4);
        assert_eq!(sweep_phase(4.0, period), None, "rest part of the cycle");
        assert!(sweep_phase(6.03, period).unwrap() < 0.01, "loops");
        assert_eq!(sweep_phase(1.0, 0.0), None);
    }

    #[test]
    fn drift_rect_covers_the_area_and_stays_centered_without_zoom() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0));
        let plain = drift_rect(area, vec2(400.0, 200.0), 0.0, Vec2::ZERO);
        assert!((plain.width() - 400.0).abs() < 1e-4);
        assert!((plain.height() - 200.0).abs() < 1e-4);
        assert_eq!(plain.center(), area.center());
        let wide = drift_rect(area, vec2(800.0, 200.0), 0.0, Vec2::ZERO);
        assert!((wide.height() - 200.0).abs() < 1e-4);
        assert!((wide.width() - 800.0).abs() < 1e-4);
        for zoom in [0.01, 0.03, 0.1] {
            for pan in [
                vec2(-1.0, -1.0),
                vec2(0.0, 0.0),
                vec2(1.0, 1.0),
                drift_pan(2.0),
                drift_pan(17.0),
            ] {
                let rect = drift_rect(area, vec2(800.0, 400.0), zoom, pan);
                assert!(rect.left() <= area.left() + 1e-3);
                assert!(rect.right() >= area.right() - 1e-3);
                assert!(rect.top() <= area.top() + 1e-3);
                assert!(rect.bottom() >= area.bottom() - 1e-3);
            }
        }
        assert_eq!(drift_rect(area, vec2(0.0, 0.0), 0.03, Vec2::ZERO), area);
    }

    #[test]
    fn stagger_delays_follow_the_item_index_and_finish_in_time() {
        let slide = 400.0;
        assert_eq!(stagger_progress(0.0, 0.0, 0, 10), 1.0, "zero slide is instant");
        assert_eq!(stagger_progress(0.0, slide, 0, 10), 0.0, "first item starts at once");
        assert_eq!(stagger_progress(0.0, slide, 5, 10), 0.0, "later items wait");
        assert!(
            stagger_progress(0.1, slide, 0, 10) > stagger_progress(0.1, slide, 5, 10),
            "earlier items are further along"
        );
        for i in 0..20 {
            assert_eq!(stagger_progress(0.4, slide, i, 10), 1.0, "done by slide end");
            let a = stagger_progress(0.05, slide, i, 10);
            let b = stagger_progress(0.15, slide, i, 10);
            assert!(a <= b, "monotonic");
        }
        let mut st = Stagger { active: true, start: 10.0, slide_ms: slide, count: 10 };
        assert!(st.progress(10.1, 9) < 1.0);
        st.active = false;
        assert_eq!(st.progress(10.1, 9), 1.0, "inactive stagger is done");
    }

    #[test]
    fn sparkles_are_deterministic_and_bounded() {
        let a = sparkle(7, 3);
        let b = sparkle(7, 3);
        assert_eq!(a, b, "same seed and index gives the same dot");
        assert_ne!(sparkle(7, 3), sparkle(8, 3), "seed changes the field");
        assert_ne!(sparkle(7, 3), sparkle(7, 4));
        for i in 0..SPARKLE_COUNT {
            let sp = sparkle(42, i);
            assert!(sp.x >= 0.0 && sp.x <= 1.0);
            assert!(sp.y >= 0.0 && sp.y <= 1.0);
            assert!(sp.rise > 0.0 && sp.radius > 0.0 && sp.alpha > 0.0);
            for t in [0.0, 0.5, 3.0, 17.25, 100.0] {
                let p = sparkle_pos(&sp, t);
                assert!(p.x >= 0.0 && p.x <= 1.0);
                assert!(p.y >= 0.0 && p.y < 1.0, "wraps inside the screen");
            }
            let p0 = sparkle_pos(&sp, 0.0);
            let wrap = sparkle_pos(&sp, 1.0 / sp.rise);
            assert!((p0.y - wrap.y).abs() < 1e-3, "one full rise wraps back");
        }
    }

    #[test]
    fn focus_step_glides_and_jumps_when_instant() {
        assert_eq!(focus_step(0.0, 1.0, 0.1, 0.0), 1.0, "zero time is instant");
        assert_eq!(focus_step(0.5, 0.0, 0.0, 200.0), 0.0, "no elapsed time stays");
        assert!((focus_step(0.0, 1.0, 0.05, 200.0) - 0.25).abs() < 1e-4);
        assert!((focus_step(0.5, 0.0, 0.05, 200.0) - 0.25).abs() < 1e-4);
        assert_eq!(focus_step(0.0, 1.0, 5.0, 200.0), 1.0, "stops at the target");
        assert_eq!(focus_step(0.4, 0.4, 0.05, 200.0), 0.4, "stays when equal");
        let mut v = 0.0;
        for _ in 0..20 {
            v = focus_step(v, 1.0, 1.0 / 60.0, 140.0);
            assert!((0.0..=1.0).contains(&v));
        }
        assert_eq!(v, 1.0, "finishes in about 140 ms");
    }

    #[test]
    fn focus_glide_travels_between_items_and_settles() {
        let a = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 120.0));
        let b = Rect::from_min_size(pos2(310.0, 20.0), vec2(100.0, 120.0));
        let mut g = FocusGlide::default();
        assert!(g.sample(1.0).is_none(), "hidden before the first item");
        g.retarget(1.0, 1, a, true, 200.0);
        assert_eq!(g.sample(1.0), Some((a, 1.0)), "first item shows at once");
        assert!(!g.is_active());
        g.retarget(2.0, 2, b, true, 200.0);
        assert!(g.is_active());
        assert_eq!(g.sample(2.0).unwrap().0, a, "starts on the old item");
        let (mid, p_mid) = g.sample(2.1).unwrap();
        assert!(
            mid.left() > a.left() && mid.left() < b.left(),
            "travels across the gap"
        );
        assert!(p_mid > 0.0 && p_mid < 1.0);
        let (later, _) = g.sample(2.15).unwrap();
        assert!(later.left() > mid.left(), "moves in one direction");
        assert_eq!(g.sample(2.5).unwrap().0, b, "ends exactly on the new item");
        assert!(!g.is_active());
        // A new focus while gliding starts from the shown spot, with no jump.
        g.retarget(3.0, 3, a, true, 200.0);
        let before = g.sample(3.1).unwrap().0;
        g.retarget(3.1, 4, b, true, 200.0);
        let after = g.sample(3.1).unwrap().0;
        assert_eq!(before, after, "a new target starts from the shown position");
        g.sample(4.0);
        // The same item moved by a scroll follows at once when idle.
        let moved = b.translate(vec2(0.0, -15.0));
        g.retarget(4.0, 4, moved, true, 200.0);
        assert_eq!(g.sample(4.0).unwrap().0, moved);
        g.clear();
        assert!(g.sample(4.1).is_none(), "cleared plate is hidden");
    }

    #[test]
    fn focus_glide_is_instant_without_motion_or_time() {
        let a = Rect::from_min_size(pos2(0.0, 0.0), vec2(50.0, 50.0));
        let b = Rect::from_min_size(pos2(200.0, 0.0), vec2(50.0, 50.0));
        let mut g = FocusGlide::default();
        g.retarget(1.0, 1, a, true, 140.0);
        g.retarget(1.05, 2, b, false, 140.0);
        assert!(!g.is_active());
        assert_eq!(g.sample(1.05).unwrap().0, b, "motion off jumps at once");
        let mut g = FocusGlide::default();
        g.retarget(1.0, 1, a, true, 0.0);
        g.retarget(1.05, 2, b, true, 0.0);
        assert!(!g.is_active());
        assert_eq!(g.sample(1.05).unwrap().0, b, "zero time jumps at once");
        assert_eq!(lerp_rect(a, b, 0.0), a);
        assert_eq!(lerp_rect(a, b, 1.0), b);
        assert_eq!(lerp_rect(a, b, 2.0), b, "clamped at the end");
        assert_eq!(
            lerp_rect(a, b, 0.5),
            Rect::from_min_size(pos2(100.0, 0.0), vec2(50.0, 50.0))
        );
    }

    #[test]
    fn boot_splash_fades_in_holds_and_fades_out() {
        let mut splash = BootSplash::default();
        assert!(splash.sample(0.0).is_none(), "idle gives nothing");
        splash.start(1.0, 0.0);
        assert!(splash.sample(1.0).is_none(), "zero duration is off");
        let secs = 1500.0f64 / 1000.0;
        splash.start(1.0, 1500.0);
        let first = splash.sample(1.0).unwrap();
        assert_eq!(first.progress, 0.0);
        assert_eq!(first.alpha, 0.0, "content fades in from transparent");
        assert_eq!(first.cover, 1.0, "cover hides the screen from the first frame");
        let early = splash.sample(1.0 + secs * 0.06).unwrap();
        assert!(early.alpha > 0.0 && early.alpha < 1.0, "fades in");
        let middle = splash.sample(1.0 + secs * 0.5).unwrap();
        assert!((middle.alpha - 1.0).abs() < 1e-4, "holds fully visible");
        assert_eq!(middle.cover, 1.0, "cover stays opaque while it holds");
        let easing = splash.sample(1.0 + secs * 0.85).unwrap();
        assert!(easing.alpha > 0.0 && easing.alpha < 1.0, "fades out");
        assert!(easing.cover > 0.0 && easing.cover < 1.0, "cover fades out");
        assert!(splash.sample(1.0 + secs).is_none(), "done at the end");
        assert!(!splash.active);
    }

    #[test]
    fn screen_push_fades_and_settles_in_time() {
        let mut push = ScreenPush::default();
        assert!(push.sample(10.0).is_none(), "idle gives nothing");
        push.start(10.0, 0.0, 1.0);
        assert!(push.sample(10.0).is_none(), "zero duration is off");
        push.start(10.0, 200.0, -1.0);
        let first = push.sample(10.0).unwrap();
        assert_eq!(first.offset, 1.0);
        assert_eq!(first.dir, -1.0);
        assert!(first.alpha < 0.3);
        let mid = push.sample(10.1).unwrap();
        assert!(mid.offset > 0.0 && mid.offset < 1.0);
        assert!(mid.alpha > first.alpha);
        assert!(push.sample(10.5).is_none(), "done after the duration");
        assert!(!push.active);
    }

    #[test]
    fn launch_wipe_reveals_cancels_and_finishes() {
        let mut wipe = LaunchWipe::default();
        assert!(wipe.sample(1.0).is_none());
        wipe.start(1.0, 0.0);
        assert!(wipe.sample(1.0).is_none(), "zero duration does nothing");
        let secs = LAUNCH_WIPE_MS as f64 / 1000.0;
        wipe.start(1.0, LAUNCH_WIPE_MS);
        let start = wipe.sample(1.0).unwrap();
        assert_eq!(start.progress, 0.0);
        assert_eq!(start.alpha, 0.0);
        let mid = wipe.sample(1.0 + secs * 0.5).unwrap();
        assert!((mid.progress - 0.5).abs() < 1e-4);
        assert!((mid.alpha - 1.0).abs() < 1e-4);
        let end = wipe.sample(1.0 + secs * 0.95).unwrap();
        assert!(end.alpha < 0.5, "fades out");
        assert!(wipe.sample(2.0).is_none(), "done after the duration");
        wipe.start(3.0, LAUNCH_WIPE_MS);
        wipe.cancel();
        assert!(wipe.sample(3.05).is_none(), "cancel stops it at once");
    }

    #[test]
    fn drift_pan_stays_in_range() {
        for step in 0..500 {
            let pan = drift_pan(step as f32 * 0.37);
            assert!(pan.x >= -1.0 && pan.x <= 1.0);
            assert!(pan.y >= -1.0 && pan.y <= 1.0);
        }
    }
}
