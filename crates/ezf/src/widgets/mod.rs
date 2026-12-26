//! Focusable widgets drawn from theme values only.
//!
//! Every widget uses `Sense::click()` so egui-pad can focus it. The focused
//! widget grows or gets a pale-gold edge with a soft amber bloom. A mouse
//! click moves focus to the clicked widget. `is_accepted` reports a click,
//! Enter / Space, or gamepad A (which egui-pad turns into Enter) on the
//! focused widget.
//!
//! Lit "blade" plates (the active sidebar view, the hero band, and the brand
//! emblem) are painted here so every screen shares the same look.
//!
//! Widgets that the app moves focus to take a stable [`egui::Id`]. Focus is
//! read from egui memory (`has_focus`), not from the window's OS focus, so
//! the ring is right for gamepad input too.

use crate::motion;
use crate::theme::{BladeMotif, Theme};
use eframe::egui::epaint::{Mesh, Vertex, WHITE_UV};
use eframe::egui::text::LayoutJob;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, TextureHandle, Ui, Vec2, pos2, vec2,
};

/// Full texture rectangle for drawing whole images.
pub fn full_uv() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}

/// The same color with a new alpha value.
pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// Mix two colors: `t` = 0.0 gives `a`, `t` = 1.0 gives `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
    )
}

/// True when the widget holds keyboard / gamepad focus in egui.
/// Unlike `Response::has_focus`, this does not drop when the OS window is
/// not the active window.
pub fn has_focus(ui: &Ui, response: &Response) -> bool {
    ui.ctx().memory(|m| m.has_focus(response.id))
}

/// True when the widget was clicked, or accepted with Enter / Space while
/// focused (gamepad A arrives as Enter through egui-pad).
pub fn is_accepted(ui: &Ui, response: &Response) -> bool {
    let accepted = response.clicked()
        || (has_focus(ui, response)
            && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)));
    if accepted {
        crate::sound::play(crate::sound::Sound::Accept);
    }
    accepted
}

/// Size of the lit focus plate around an item, in pixels: a small share of
/// the item height from `layout.focus_scale`, capped so it stays a frame.
pub fn focus_grow(theme: &Theme, base_height: f32) -> f32 {
    ((theme.layout.focus_scale - 1.0).max(0.0) * base_height).min(24.0) * 0.5
}

/// Per-widget focus animation value (0..1) and the time of the last update.
#[derive(Clone, Copy)]
struct FocusAnim {
    value: f32,
    last: f64,
}

/// Focus amount 0..1 for a widget with id `id`: eases toward 1 while focused
/// and back to 0 when not, over `motion.focus_ms`. With motion off, or
/// `focus_ms = 0`, the change is instant. Asks for the next ambient frame
/// while it still moves.
fn focus_amount(ui: &Ui, id: Id, focused: bool, theme: &Theme) -> f32 {
    let now = ui.input(|i| i.time);
    let target = if focused { 1.0 } else { 0.0 };
    let motion_cfg = &theme.motion;
    let animated = motion_cfg.enabled && motion_cfg.focus_ms > 0.0;
    let (value, moving) = {
        let mut anim = ui.ctx().data_mut(|d| {
            *d.get_temp_mut_or_insert_with(id, || FocusAnim {
                value: target,
                last: now,
            })
        });
        let elapsed = (now - anim.last).max(0.0);
        anim.last = now;
        if !animated {
            anim.value = target;
        } else if anim.value != target {
            anim.value = motion::focus_step(anim.value, target, elapsed, motion_cfg.focus_ms);
        }
        (anim.value, anim.value != target)
    };
    if moving {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(motion::AMBIENT_FRAME_MS));
    }
    motion::blade_curve(value)
}

/// Thin border for panels, buttons, and fields that do not have focus.
pub fn subtle_stroke(theme: &Theme) -> Stroke {
    Stroke::new(1.0, with_alpha(theme.colors.focus_ring, 46))
}

fn dim_stroke(theme: &Theme) -> Stroke {
    subtle_stroke(theme)
}

fn focus_stroke(theme: &Theme) -> Stroke {
    Stroke::new(2.0, theme.colors.focus_ring)
}

/// Soft amber bloom around a focused widget. Makes the selected item easy to
/// find from across the room. When `motion.bloom_ms` is above zero the bloom
/// breathes slowly; at 30 frames per second at most, and only while visible.
fn focus_glow(painter: &egui::Painter, rect: Rect, radius: CornerRadius, theme: &Theme) {
    let motion = &theme.motion;
    let pulsing = motion.enabled && motion.bloom_ms > 0.0;
    let (outer, inner, grow) = if pulsing {
        let time = painter.ctx().input(|i| i.time) as f32;
        let pulse = motion::bloom_pulse(time, motion.bloom_ms);
        (
            (20.0 * (0.62 + 0.58 * pulse)).round() as u8,
            (48.0 * (0.68 + 0.52 * pulse)).round() as u8,
            1.5 + pulse * 1.5,
        )
    } else {
        (20, 48, 2.0)
    };
    painter.rect_stroke(
        rect.expand(grow),
        radius,
        Stroke::new(10.0, with_alpha(theme.colors.accent, outer)),
        StrokeKind::Outside,
    );
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(5.0, with_alpha(theme.colors.accent, inner)),
        StrokeKind::Outside,
    );
    if pulsing {
        painter.ctx().request_repaint_after(std::time::Duration::from_millis(
            motion::AMBIENT_FRAME_MS,
        ));
    }
}

/// One quad with a color per corner (top-left, top-right, bottom-right,
/// bottom-left). Used for soft gradients and glow lines.
fn gradient_quad(painter: &egui::Painter, points: [Pos2; 4], colors: [Color32; 4]) {
    let mut mesh = Mesh::default();
    for (pos, color) in points.into_iter().zip(colors) {
        mesh.vertices.push(Vertex {
            pos,
            uv: WHITE_UV,
            color,
        });
    }
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    painter.add(egui::Shape::mesh(mesh));
}

/// Vertical two-color gradient over `rect`.
fn gradient_rect(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    gradient_quad(
        painter,
        [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ],
        [top, top, bottom, bottom],
    );
}

/// Horizontal fade from `left` at the left edge to `right` at the right edge.
pub fn horizontal_fade(painter: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    gradient_quad(
        painter,
        [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ],
        [left, right, right, left],
    );
}

/// Text layout with extra letter spacing (tracked capitals).
pub fn tracked_job(
    theme: &Theme,
    text: &str,
    size: f32,
    color: Color32,
    spacing_em: f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut format = egui::TextFormat::simple(FontId::new(size, theme.font_family()), color);
    format.extra_letter_spacing = size * spacing_em;
    job.append(text, 0.0, format);
    job
}

/// A small label in spaced capitals.
pub fn tracked_label(
    ui: &mut Ui,
    theme: &Theme,
    text: &str,
    size: f32,
    color: Color32,
) -> Response {
    ui.label(tracked_job(theme, text, size, color, 0.18))
}

/// A section label with tracked capitals and a fading accent rule: used for
/// "Collections" in the sidebar and similar headings.
#[allow(dead_code)]
pub fn section_label(ui: &mut Ui, theme: &Theme, text: &str, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::hover());
    let painter = ui.painter();
    let color = with_alpha(theme.colors.muted_text, 235);
    let size = (theme.fonts.small_size - 1.0).max(8.0);
    let job = tracked_job(theme, &text.to_uppercase(), size, color, 0.2);
    let galley = painter.layout_job(job);
    let text_pos = pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5);
    let text_w = galley.size().x;
    painter.galley(text_pos, galley, color);
    let line_x = text_pos.x + text_w + 10.0;
    if line_x < rect.right() - 10.0 {
        horizontal_fade(
            painter,
            Rect::from_min_max(
                pos2(line_x, rect.center().y),
                pos2(rect.right(), rect.center().y + 1.0),
            ),
            with_alpha(theme.colors.accent, 96),
            with_alpha(theme.colors.accent, 0),
        );
    }
}

/// A small fact chip for the hero band. `hot` chips use the amber fill.
pub fn chip(ui: &mut Ui, theme: &Theme, text: &str, hot: bool) -> Response {
    let font = FontId::new((theme.fonts.small_size + 0.5).max(10.0), theme.font_family());
    let text_size = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), theme.colors.text)
        .size();
    let size = Vec2::new(text_size.x + 18.0, (text_size.y + 8.0).max(22.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    if hot {
        painter.rect(
            rect,
            CornerRadius::same(4),
            theme.colors.accent,
            Stroke::NONE,
            StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            font,
            theme.colors.app_background,
        );
    } else {
        painter.rect(
            rect,
            CornerRadius::same(4),
            mix(theme.colors.app_background, theme.colors.panel, 0.35),
            Stroke::new(1.0, with_alpha(theme.colors.accent, 70)),
            StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            font,
            theme.colors.text,
        );
    }
    response
}

/// Position inside a blade plate with a top-edge shear of `tilt` pixels:
/// the bottom edge stays fixed, the top edge moves sideways by `tilt`.
fn blade_point(rect: Rect, tilt: f32, x: f32, y: f32) -> Pos2 {
    let h = rect.height().max(1.0);
    let shear = tilt * ((rect.bottom() - y) / h);
    pos2(x + shear, y)
}

/// One gradient column of a blade plate. `a`/`b` are the left/right x on the
/// top edge, and `a_bottom`/`b_bottom` the same on the bottom edge.
fn plate_column(
    painter: &egui::Painter,
    rect: Rect,
    tilt: f32,
    a: f32,
    b: f32,
    a_bottom: f32,
    b_bottom: f32,
    left: Color32,
    right: Color32,
) {
    let t = rect.top();
    let bottom = rect.bottom();
    gradient_quad(
        painter,
        [
            blade_point(rect, tilt, a, t),
            blade_point(rect, tilt, b, t),
            blade_point(rect, tilt, b_bottom, bottom),
            blade_point(rect, tilt, a_bottom, bottom),
        ],
        [left, right, right, left],
    );
}

/// Faint diagonal gauze lines across a plate. Low alpha, theme text color.
fn paint_gauze(painter: &egui::Painter, rect: Rect, sl: f32, theme: &Theme, tilt: f32, alpha: u8) {
    if alpha == 0 || rect.height() < 12.0 {
        return;
    }
    let t = rect.top();
    let b = rect.bottom();
    let safe = (rect.width() - sl).max(0.0);
    let color = with_alpha(theme.colors.text, alpha);
    for step in 1..=5 {
        let f = step as f32 / 6.0;
        let x_top = rect.left() + 8.0 + (safe - 16.0).max(0.0) * f;
        let x_bottom = (x_top - 16.0 - sl * 0.35)
            .max(rect.left() + 4.0)
            .min(rect.right() - sl - 2.0);
        painter.line_segment(
            [
                blade_point(rect, tilt, x_top, t + 2.0),
                blade_point(rect, tilt, x_bottom, b - 2.0),
            ],
            Stroke::new(1.2, color),
        );
    }
}

/// Top gloss: a bright band across the top of a plate that fades down.
fn paint_top_gloss(painter: &egui::Painter, rect: Rect, sl: f32, theme: &Theme, tilt: f32, alpha: u8) {
    if alpha == 0 {
        return;
    }
    let h = rect.height().max(1.0);
    let t = rect.top();
    let gloss_h = (h * 0.22).clamp(6.0, 26.0).min(h);
    let right_bottom = rect.right() - sl * (gloss_h / h);
    let left = rect.left();
    let color = theme.colors.text;
    gradient_quad(
        painter,
        [
            blade_point(rect, tilt, left, t),
            blade_point(rect, tilt, rect.right(), t),
            blade_point(rect, tilt, right_bottom, t + gloss_h),
            blade_point(rect, tilt, left, t + gloss_h),
        ],
        [
            with_alpha(color, alpha),
            with_alpha(color, alpha / 2),
            with_alpha(color, 0),
            with_alpha(color, 0),
        ],
    );
}

/// Bright left edge bar with a soft warm bloom, following the plate tilt.
/// `scale` (0..1) fades the bar for an outgoing panel. `tint` colors the
/// bar and its glow.
fn paint_left_bevel(
    painter: &egui::Painter,
    rect: Rect,
    theme: &Theme,
    tilt: f32,
    width: f32,
    glow: bool,
    scale: f32,
    tint: Color32,
) {
    let t = rect.top() + 8.0;
    let b = rect.bottom() - 8.0;
    if b <= t || scale <= 0.0 {
        return;
    }
    let left = rect.left();
    let c = &theme.colors;
    let scaled = |alpha: u8| ((alpha as f32) * scale.clamp(0.0, 1.0)).round() as u8;
    let bar_quad = |inset: f32, alpha: u8| {
        let color = with_alpha(tint, scaled(alpha));
        gradient_quad(
            painter,
            [
                blade_point(rect, tilt, left - inset, t - inset),
                blade_point(rect, tilt, left + width + inset, t - inset),
                blade_point(rect, tilt, left + width + inset, b + inset),
                blade_point(rect, tilt, left - inset, b + inset),
            ],
            [color, color, color, color],
        );
    };
    if glow {
        bar_quad(6.0, 14);
        bar_quad(3.0, 32);
    }
    gradient_quad(
        painter,
        [
            blade_point(rect, tilt, left, t),
            blade_point(rect, tilt, left + width, t),
            blade_point(rect, tilt, left + width, b),
            blade_point(rect, tilt, left, b),
        ],
        [
            with_alpha(c.focus_ring, scaled(255)),
            with_alpha(c.focus_ring, scaled(255)),
            with_alpha(tint, scaled(255)),
            with_alpha(tint, scaled(255)),
        ],
    );
}

/// Top sheen line and bottom accent line of a plate.
fn paint_edge_lines(
    painter: &egui::Painter,
    rect: Rect,
    sl: f32,
    theme: &Theme,
    tilt: f32,
    top_alpha: u8,
    bottom_alpha: u8,
    tint: Color32,
) {
    let t = rect.top();
    let b = rect.bottom();
    let c = &theme.colors;
    if top_alpha > 0 {
        gradient_quad(
            painter,
            [
                blade_point(rect, tilt, rect.left(), t),
                blade_point(rect, tilt, rect.right(), t),
                blade_point(rect, tilt, rect.right(), t + 1.5),
                blade_point(rect, tilt, rect.left(), t + 1.5),
            ],
            [
                with_alpha(c.text, top_alpha),
                with_alpha(c.text, 0),
                with_alpha(c.text, 0),
                with_alpha(c.text, top_alpha),
            ],
        );
    }
    if bottom_alpha > 0 {
        gradient_quad(
            painter,
            [
                blade_point(rect, tilt, rect.left(), b - 1.0),
                blade_point(rect, tilt, rect.right() - sl, b - 1.0),
                blade_point(rect, tilt, rect.right() - sl, b),
                blade_point(rect, tilt, rect.left(), b),
            ],
            [
                with_alpha(tint, bottom_alpha),
                with_alpha(tint, 0),
                with_alpha(tint, 0),
                with_alpha(tint, bottom_alpha),
            ],
        );
    }
}

/// Draw the lit blade plate with the global accent color.
/// [`paint_blade_tinted`] draws the same plate with another accent tint.
pub fn paint_blade(painter: &egui::Painter, rect: Rect, slant: f32, theme: &Theme, glow: bool) {
    paint_blade_tinted(painter, rect, slant, theme, glow, theme.colors.accent);
}

/// Draw the lit blade plate: bronze gradient, slanted right edge, top gloss,
/// faint gauze, bright left bevel, top sheen, and an optional warm bloom.
/// Colours, the accent `tint`, and the slant come from the theme.
pub fn paint_blade_tinted(
    painter: &egui::Painter,
    rect: Rect,
    slant: f32,
    theme: &Theme,
    glow: bool,
    tint: Color32,
) {
    if rect.width() < 4.0 || rect.height() < 4.0 {
        return;
    }
    let w = rect.width();
    let sl = slant.clamp(0.0, w * 0.45);
    let xs = [rect.left(), rect.left() + w * 0.14, rect.left() + w * 0.46, rect.right()];
    let c = &theme.colors;
    let cols = [
        mix(tint, c.app_background, 0.52),
        mix(tint, c.selection_fill, 0.58),
        mix(c.selection_fill, c.panel, 0.25),
        c.panel,
    ];
    if glow {
        for (grow, alpha) in [(9.0, 14u8), (4.0, 24u8)] {
            painter.add(egui::Shape::convex_polygon(
                blade_outline(rect, sl, grow),
                with_alpha(tint, alpha),
                Stroke::NONE,
            ));
        }
    }
    plate_column(painter, rect, 0.0, xs[0], xs[1], xs[0], xs[1], cols[0], cols[1]);
    plate_column(painter, rect, 0.0, xs[1], xs[2], xs[1], xs[2], cols[1], cols[2]);
    plate_column(painter, rect, 0.0, xs[2], xs[3], xs[2], xs[3] - sl, cols[2], cols[3]);
    paint_gauze(painter, rect, sl, theme, 0.0, 7);
    paint_top_gloss(painter, rect, sl, theme, 0.0, 54);
    paint_edge_lines(painter, rect, sl, theme, 0.0, 175, 135, tint);
    painter.line_segment(
        [
            blade_point(rect, 0.0, rect.right(), rect.top() + 1.0),
            blade_point(rect, 0.0, rect.right() - sl, rect.bottom() - 1.0),
        ],
        Stroke::new(1.6, with_alpha(c.focus_ring, 105)),
    );
    paint_left_bevel(painter, rect, theme, 0.0, 5.0, true, 1.0, tint);
    paint_ambient_sheen(painter, rect, sl, theme, 36, 0.24);
}

/// Translucent dark glass blade panel behind the active library content:
/// gradient face, top gloss, faint gauze, bright left bevel, right bevel line,
/// and a gentle slow sheen. `tilt` shears the top edge. `fade` (0..1) scales
/// the opacity for the outgoing panel during a slide.
#[allow(dead_code)]
pub fn paint_glass_blade(
    painter: &egui::Painter,
    rect: Rect,
    slant: f32,
    theme: &Theme,
    tilt: f32,
    fade: f32,
) {
    paint_glass_blade_tinted(painter, rect, slant, theme, tilt, fade, theme.colors.accent);
}

/// Like [`paint_glass_blade`], with an accent `tint` for the active blade.
pub fn paint_glass_blade_tinted(
    painter: &egui::Painter,
    rect: Rect,
    slant: f32,
    theme: &Theme,
    tilt: f32,
    fade: f32,
    tint: Color32,
) {
    if rect.width() < 8.0 || rect.height() < 8.0 || fade <= 0.0 {
        return;
    }
    let fade = fade.clamp(0.0, 1.0);
    let w = rect.width();
    let sl = slant.clamp(0.0, w * 0.45);
    let xs = [rect.left(), rect.left() + w * 0.16, rect.left() + w * 0.52, rect.right()];
    let c = &theme.colors;
    let alpha = |base: u8| ((base as f32) * fade).round() as u8;
    let left_col = with_alpha(mix(tint, c.app_background, 0.74), alpha(176));
    let mid_col = with_alpha(mix(c.selection_fill, c.panel, 0.22), alpha(186));
    let later_col = with_alpha(c.panel, alpha(192));
    let right_col = with_alpha(c.app_background, alpha(198));
    if fade > 0.6 {
        for (grow, a) in [(8.0, 10u8), (3.0, 16u8)] {
            let mut pts = blade_outline(rect, sl, grow);
            let h = rect.height().max(1.0);
            for p in pts.iter_mut() {
                p.x += tilt * ((rect.bottom() - p.y) / h);
            }
            painter.add(egui::Shape::convex_polygon(
                pts,
                with_alpha(tint, alpha(a)),
                Stroke::NONE,
            ));
        }
    }
    plate_column(painter, rect, tilt, xs[0], xs[1], xs[0], xs[1], left_col, mid_col);
    plate_column(painter, rect, tilt, xs[1], xs[2], xs[1], xs[2], mid_col, later_col);
    plate_column(painter, rect, tilt, xs[2], xs[3], xs[2], xs[3] - sl, later_col, right_col);
    paint_gauze(painter, rect, sl, theme, tilt, alpha(8));
    paint_top_gloss(painter, rect, sl, theme, tilt, alpha(40));
    paint_edge_lines(painter, rect, sl, theme, tilt, alpha(155), alpha(100), tint);
    painter.line_segment(
        [
            blade_point(rect, tilt, rect.right(), rect.top() + 1.0),
            blade_point(rect, tilt, rect.right() - sl, rect.bottom() - 1.0),
        ],
        Stroke::new(1.6, with_alpha(c.focus_ring, alpha(115))),
    );
    paint_left_bevel(painter, rect, theme, tilt, 4.5, true, fade, tint);
    if fade > 0.9 {
        paint_ambient_sheen(painter, rect, sl, theme, 15, 0.24);
    }
}

/// One inactive blade edge: a dark upright plate with a slanted right edge.
/// `near` edges are wider and brighter than far ones. `lit_right` is true
/// when the active blade sits to the right of this edge. The side that faces
/// the active blade gets a thin lit edge; the other side gets a dark back
/// edge. `tilt` shears the top edge during a slide.
pub fn paint_blade_sliver(
    painter: &egui::Painter,
    rect: Rect,
    slant: f32,
    theme: &Theme,
    near: bool,
    lit_right: bool,
    tilt: f32,
    highlight: bool,
) {
    paint_blade_sliver_tinted(
        painter,
        rect,
        slant,
        theme,
        near,
        lit_right,
        tilt,
        highlight,
        theme.colors.accent,
    );
}

/// Like [`paint_blade_sliver`], with the blade's accent `tint`.
#[allow(clippy::too_many_arguments)]
pub fn paint_blade_sliver_tinted(
    painter: &egui::Painter,
    rect: Rect,
    slant: f32,
    theme: &Theme,
    near: bool,
    lit_right: bool,
    tilt: f32,
    highlight: bool,
    tint: Color32,
) {
    if rect.width() < 8.0 || rect.height() < 12.0 {
        return;
    }
    let w = rect.width();
    let sl = slant.clamp(0.0, w * 0.55);
    let c = &theme.colors;
    let base = if near {
        mix(c.panel, c.selection_fill, 0.35)
    } else {
        mix(c.panel, c.app_background, 0.35)
    };
    let left_col = with_alpha(
        mix(base, tint, if near { 0.14 } else { 0.06 }),
        if near { 226 } else { 232 },
    );
    let mid_col = with_alpha(base, 232);
    let right_col = with_alpha(mix(c.panel, c.app_background, 0.72), 238);
    let xs = [
        rect.left(),
        rect.left() + w * 0.42,
        rect.left() + w * 0.78,
        rect.right(),
    ];
    plate_column(painter, rect, tilt, xs[0], xs[1], xs[0], xs[1], left_col, mid_col);
    plate_column(painter, rect, tilt, xs[1], xs[2], xs[1], xs[2], mid_col, mid_col);
    plate_column(painter, rect, tilt, xs[2], xs[3], xs[2], xs[3] - sl, mid_col, right_col);
    paint_gauze(painter, rect, sl, theme, tilt, if near { 5 } else { 3 });
    paint_top_gloss(painter, rect, sl, theme, tilt, if near { 34 } else { 20 });
    let t = rect.top();
    let b = rect.bottom();
    let top_alpha = if near { 95 } else { 50 };
    gradient_quad(
        painter,
        [
            blade_point(rect, tilt, rect.left(), t),
            blade_point(rect, tilt, rect.right(), t),
            blade_point(rect, tilt, rect.right(), t + 1.2),
            blade_point(rect, tilt, rect.left(), t + 1.2),
        ],
        [
            with_alpha(c.text, top_alpha),
            with_alpha(c.text, 0),
            with_alpha(c.text, 0),
            with_alpha(c.text, top_alpha),
        ],
    );
    let lit_alpha = if highlight {
        225
    } else if near {
        125
    } else {
        60
    };
    let lit_color = with_alpha(c.focus_ring, lit_alpha);
    let back_color = Color32::from_black_alpha(if near { 170 } else { 140 });
    let right_edge = [
        blade_point(rect, tilt, rect.right(), t + 1.0),
        blade_point(rect, tilt, rect.right() - sl, b - 1.0),
    ];
    let left_edge = [
        blade_point(rect, tilt, rect.left(), t + 2.0),
        blade_point(rect, tilt, rect.left(), b - 2.0),
    ];
    let lit_width = if near { 2.4 } else { 1.6 };
    if lit_right {
        painter.line_segment(right_edge, Stroke::new(lit_width, lit_color));
        painter.line_segment(left_edge, Stroke::new(2.0, back_color));
        if near {
            painter.line_segment(
                [
                    blade_point(rect, tilt, rect.right() - 3.0, t + 4.0),
                    blade_point(rect, tilt, rect.right() - sl - 3.0, b - 4.0),
                ],
                Stroke::new(5.0, with_alpha(tint, if highlight { 60 } else { 28 })),
            );
        }
    } else {
        painter.line_segment(left_edge, Stroke::new(lit_width, lit_color));
        painter.line_segment(right_edge, Stroke::new(2.0, back_color));
        if near {
            painter.line_segment(
                [
                    blade_point(rect, tilt, rect.left() + 3.0, t + 4.0),
                    blade_point(rect, tilt, rect.left() + 3.0, b - 4.0),
                ],
                Stroke::new(5.0, with_alpha(tint, if highlight { 60 } else { 28 })),
            );
        }
    }
}

/// Draw capitals stacked one per line, centered in `rect` (blade edges).
pub fn paint_vertical_label(
    painter: &egui::Painter,
    theme: &Theme,
    rect: Rect,
    text: &str,
    size: f32,
    color: Color32,
) {
    let chars: Vec<char> = text.chars().flat_map(|c| c.to_uppercase()).collect();
    if chars.is_empty() || rect.height() < 24.0 {
        return;
    }
    let step = (size + 5.0).max(10.0);
    let max_chars = (((rect.height() - 16.0) / step).floor() as usize).max(1);
    let shown: Vec<char> = if chars.len() > max_chars {
        let mut v: Vec<char> = chars[..max_chars.saturating_sub(1)].to_vec();
        v.push('…');
        v
    } else {
        chars
    };
    let total = step * shown.len() as f32;
    let start = rect.center().y - total * 0.5 + step * 0.5;
    let font = FontId::new(size, theme.font_family());
    for (i, ch) in shown.iter().enumerate() {
        painter.text(
            pos2(rect.center().x, start + i as f32 * step),
            Align2::CENTER_CENTER,
            ch.to_string(),
            font.clone(),
            color,
        );
    }
}

/// One soft slanted light band inside a blade plate. `t` moves the band from
/// the left (0.0) to the right (1.0). `band_fraction` is the band width as a
/// share of the plate width, and `peak_alpha` is its top opacity. The band
/// stays inside the slanted right edge for every value of `t`.
pub fn paint_sheen_band(
    painter: &egui::Painter,
    plate: Rect,
    slant: f32,
    theme: &Theme,
    t: f32,
    peak_alpha: u8,
    band_fraction: f32,
) {
    if plate.width() < 8.0 || plate.height() < 4.0 || peak_alpha == 0 {
        return;
    }
    let sl = slant.clamp(0.0, plate.width() * 0.45);
    let safe = plate.width() - sl;
    let band = (safe * band_fraction).clamp(18.0, 260.0);
    let travel = safe - band;
    if travel <= 1.0 {
        return;
    }
    let x0 = plate.left() + t.clamp(0.0, 1.0) * travel;
    let peak = (band * 0.42).max(4.0);
    let color = mix(theme.colors.text, theme.colors.focus_ring, 0.5);
    let clear = with_alpha(color, 0);
    let bright = with_alpha(color, peak_alpha);
    let top = plate.top();
    let bottom = plate.bottom();
    let quad = |a: f32, b: f32, left: Color32, right: Color32| {
        gradient_quad(
            painter,
            [
                pos2(a + sl, top),
                pos2(b + sl, top),
                pos2(b, bottom),
                pos2(a, bottom),
            ],
            [left, right, right, left],
        );
    };
    quad(x0, x0 + peak, clear, bright);
    quad(x0 + peak, x0 + band, bright, clear);
}

/// Slow sheen that crosses a blade plate once per `motion.sheen_ms` period.
/// Schedules the next ambient frame (about 30 per second).
fn paint_ambient_sheen(
    painter: &egui::Painter,
    plate: Rect,
    slant: f32,
    theme: &Theme,
    peak_alpha: u8,
    band_fraction: f32,
) {
    let motion = &theme.motion;
    if !motion.enabled || motion.sheen_ms <= 0.0 {
        return;
    }
    let time = painter.ctx().input(|i| i.time) as f32;
    if let Some(t) = motion::sweep_phase(time, motion.sheen_ms) {
        paint_sheen_band(painter, plate, slant, theme, t, peak_alpha, band_fraction);
    }
    painter.ctx().request_repaint_after(std::time::Duration::from_millis(
        motion::AMBIENT_FRAME_MS,
    ));
}

/// One textured quad with per-corner UVs and colors (for tilted images and
/// their reflections).
fn textured_quad(
    painter: &egui::Painter,
    texture: &TextureHandle,
    points: [Pos2; 4],
    uvs: [Pos2; 4],
    colors: [Color32; 4],
) {
    let mut mesh = Mesh::default();
    for i in 0..4 {
        mesh.vertices.push(Vertex {
            pos: points[i],
            uv: uvs[i],
            color: colors[i],
        });
    }
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    mesh.texture_id = texture.id();
    painter.add(egui::Shape::mesh(mesh));
}

/// Cover-fit UV corners (top-left, top-right, bottom-right, bottom-left) for
/// an image in a box, so the art fills the box without stretching.
fn cover_uv(texture: &TextureHandle, box_w: f32, box_h: f32) -> [Pos2; 4] {
    let size = texture.resolution_vec2();
    let (u0, u1, v0, v1) = if size.x <= 0.0 || size.y <= 0.0 || box_w <= 0.0 || box_h <= 0.0 {
        (0.0, 1.0, 0.0, 1.0)
    } else {
        let img_aspect = size.x / size.y;
        let box_aspect = box_w / box_h;
        if img_aspect > box_aspect {
            let keep = (box_aspect / img_aspect).clamp(0.0, 1.0);
            let margin = (1.0 - keep) * 0.5;
            (margin, 1.0 - margin, 0.0, 1.0)
        } else {
            let keep = (img_aspect / box_aspect).clamp(0.0, 1.0);
            let margin = (1.0 - keep) * 0.5;
            (0.0, 1.0, margin, 1.0 - margin)
        }
    };
    [
        pos2(u0, v0),
        pos2(u1, v0),
        pos2(u1, v1),
        pos2(u0, v1),
    ]
}

/// Stage a game cover inside the hero blade: a soft glow behind, the cover
/// tilted a little, and a mirrored reflection that fades below it. `previous`
/// is the old cover fading out under `current` by `fade` (0..1). `opacity`
/// scales the whole group for a staggered entrance. `time_s` gives a slow
/// small float so the cover feels alive.
pub fn paint_hero_cover(
    painter: &egui::Painter,
    theme: &Theme,
    rect: Rect,
    previous: Option<&TextureHandle>,
    current: Option<&TextureHandle>,
    fade: f32,
    opacity: f32,
    time_s: f32,
) {
    if rect.width() < 8.0 || rect.height() < 8.0 || opacity <= 0.0 {
        return;
    }
    if previous.is_none() && current.is_none() {
        return;
    }
    let opacity = opacity.clamp(0.0, 1.0);
    let c = &theme.colors;
    let drift = (time_s * 0.6).sin() * 2.0;
    let base = rect.translate(vec2(0.0, drift));
    let tilt = 5.0;
    let pinch = 0.96;
    let alpha = |p: f32, a: u8| ((a as f32) * p * opacity).round().clamp(0.0, 255.0) as u8;
    // Soft amber glow behind the cover.
    for (grow, a) in [(5.0, 26u8), (11.0, 12u8)] {
        let g = base.expand(grow);
        let inset = (g.width() * (1.0 - pinch) * 0.5).max(0.0);
        let pts = vec![
            pos2(g.left() + inset + tilt, g.top()),
            pos2(g.right() - inset + tilt, g.top()),
            pos2(g.right(), g.bottom()),
            pos2(g.left(), g.bottom()),
        ];
        painter.add(egui::Shape::convex_polygon(
            pts,
            with_alpha(c.accent, alpha(1.0, a)),
            Stroke::NONE,
        ));
    }
    let uvs = |tex: &TextureHandle| cover_uv(tex, base.width(), base.height());
    let draw_cover = |tex: &TextureHandle, p: f32| {
        let inset = (base.width() * (1.0 - pinch) * 0.5).max(0.0);
        let pts = [
            pos2(base.left() + inset + tilt, base.top()),
            pos2(base.right() - inset + tilt, base.top()),
            pos2(base.right(), base.bottom()),
            pos2(base.left(), base.bottom()),
        ];
        let tint = Color32::from_rgba_unmultiplied(255, 255, 255, alpha(p, 255));
        textured_quad(painter, tex, pts, uvs(tex), [tint; 4]);
    };
    if let Some(tex) = previous {
        draw_cover(tex, 1.0);
    }
    if let Some(tex) = current {
        let p = if previous.is_some() { fade.clamp(0.0, 1.0) } else { 1.0 };
        draw_cover(tex, p);
    }
    // Mirrored reflection below the cover, fading out toward the bottom.
    if let Some(tex) = current {
        let p = if previous.is_some() { fade.clamp(0.0, 1.0) } else { 1.0 };
        let refl_h = (rect.height() * 0.24).max(8.0);
        let top = base.bottom() + 3.0;
        let bottom = top + refl_h;
        let left = base.left() + 2.0;
        let right = base.right() - 2.0;
        let full = uvs(tex);
        // Flip vertically: the top of the reflection shows the cover bottom.
        let refl_uvs = [
            pos2(full[3].x, full[3].y),
            pos2(full[2].x, full[2].y),
            pos2(full[1].x, full[1].y),
            pos2(full[0].x, full[0].y),
        ];
        let top_col = Color32::from_rgba_unmultiplied(255, 255, 255, alpha(p, 72));
        let bot_col = Color32::from_rgba_unmultiplied(255, 255, 255, 0);
        textured_quad(
            painter,
            tex,
            [pos2(left, top), pos2(right, top), pos2(right, bottom), pos2(left, bottom)],
            refl_uvs,
            [top_col, top_col, bot_col, bot_col],
        );
    }
}

/// Ambient background sparkle: a sparse field of soft dots that rise slowly,
/// at very low opacity. The field is seeded per game so it stays steady for
/// the same game. Off when motion is off or `sparkle_ms` is zero, with no
/// repaint request in that case.
pub fn paint_sparkles(ui: &Ui, theme: &Theme, seed: u64, time_s: f32) {
    let motion = &theme.motion;
    if !motion.enabled || motion.sparkle_ms <= 0.0 {
        return;
    }
    let area = ui.max_rect();
    if area.width() < 40.0 || area.height() < 40.0 {
        return;
    }
    let painter = ui.painter();
    let color = mix(theme.colors.text, theme.colors.focus_ring, 0.5);
    let cycle_s = (motion.sparkle_ms / 1000.0).max(0.1);
    for i in 0..motion::SPARKLE_COUNT {
        let sp = motion::sparkle(seed, i);
        let p = motion::sparkle_pos(&sp, time_s);
        let pos = pos2(
            area.left() + p.x * area.width(),
            area.top() + p.y * area.height(),
        );
        // Fade near the top and bottom edges so dots never pop in or out.
        let edge = (p.y * 8.0).min((1.0 - p.y) * 8.0).clamp(0.0, 1.0);
        let twinkle = 0.6
            + 0.4 * (std::f32::consts::TAU * (time_s / cycle_s) + sp.phase).sin();
        let a = (sp.alpha * 0.22 * edge * twinkle).clamp(0.0, 1.0);
        if a <= 0.01 {
            continue;
        }
        let peak = (a * 255.0).round() as u8;
        painter.circle_filled(pos, sp.radius * 2.2, with_alpha(color, peak / 3));
        painter.circle_filled(pos, sp.radius, with_alpha(theme.colors.focus_ring, peak));
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(
        motion::AMBIENT_FRAME_MS,
    ));
}

/// Stable 0..1 seed for a view key, so every blade gets its own motif
/// spacing, phase, and center.
fn motif_seed(key: &str) -> f32 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.bytes() {
        h ^= byte as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    ((h >> 40) & 0x00ff_ffff) as f32 / 16_777_216.0
}

fn motif_alpha(tint: Color32, alpha: f32) -> Color32 {
    with_alpha(tint, alpha.round().clamp(0.0, 255.0) as u8)
}

/// Soft background motif for the active blade, drawn in the blade tint behind
/// the library widgets. `None` draws nothing. `time_s` drives slow drift while
/// `motion.enabled` is true and `motion.motif_ms` is above zero; with motion
/// off or `motif_ms = 0` the motif is still and asks for no extra frames.
/// `reveal` (0..1) fades the motif in during a blade slide.
pub fn paint_blade_motif(
    ui: &Ui,
    theme: &Theme,
    motif: Option<BladeMotif>,
    tint: Color32,
    key: &str,
    time_s: f32,
    reveal: f32,
) {
    let Some(motif) = motif else {
        return;
    };
    let reveal = reveal.clamp(0.0, 1.0);
    let area = ui.max_rect();
    if reveal <= 0.0 || area.width() < 80.0 || area.height() < 80.0 {
        return;
    }
    let motion = &theme.motion;
    let anim = motion.enabled && motion.motif_ms > 0.0;
    let period = if anim {
        motion.motif_ms.max(1000.0) / 1000.0
    } else {
        0.0
    };
    let t = if anim { time_s } else { 0.0 };
    let seed = motif_seed(key);
    let painter = ui.painter().with_clip_rect(area);
    match motif {
        BladeMotif::Glow => paint_motif_glow(&painter, area, tint, seed, t, period, reveal),
        BladeMotif::Bands => paint_motif_bands(&painter, area, tint, seed, t, period, reveal),
        BladeMotif::Dots => paint_motif_dots(&painter, area, tint, seed, t, period, reveal),
        BladeMotif::Rings => paint_motif_rings(&painter, area, tint, seed, t, period, reveal),
    }
    if anim {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(
            motion::AMBIENT_FRAME_MS,
        ));
    }
}

/// Glow motif: two large soft blobs that drift on slow orbits.
fn paint_motif_glow(
    painter: &egui::Painter,
    area: Rect,
    tint: Color32,
    seed: f32,
    time_s: f32,
    period_s: f32,
    reveal: f32,
) {
    let phase = if period_s > 0.0 {
        std::f32::consts::TAU * time_s / period_s
    } else {
        0.0
    };
    let size = area.width().max(area.height());
    for (index, (fx, fy, spread, peak)) in [
        (0.78_f32, 0.24_f32, 0.62_f32, 9.0_f32),
        (0.16_f32, 0.80_f32, 0.52_f32, 6.0_f32),
    ]
    .into_iter()
    .enumerate()
    {
        let i = index as f32;
        let dx = 0.04 * (phase + seed * 6.3 + i * 2.1).sin();
        let dy = 0.035 * (phase * 0.8 + seed * 9.7 + i * 1.3).cos();
        let cx = area.left() + (fx + (seed - 0.5) * 0.08 + dx) * area.width();
        let cy = area.top() + (fy + dy) * area.height();
        let radius = size * spread * 0.55;
        // Stacked circles give a soft falloff without a texture.
        let layers = 6;
        for layer in 0..layers {
            let r = radius * (1.0 - layer as f32 / layers as f32);
            if r < 4.0 {
                continue;
            }
            painter.circle_filled(pos2(cx, cy), r, motif_alpha(tint, peak * reveal));
        }
    }
}

/// Bands motif: slanted soft light bands that sweep slowly across the area.
fn paint_motif_bands(
    painter: &egui::Painter,
    area: Rect,
    tint: Color32,
    seed: f32,
    time_s: f32,
    period_s: f32,
    reveal: f32,
) {
    let slant = area.height() * 0.55;
    let pitch = area.width() * 0.42;
    let half_w = (area.width() * 0.075).max(36.0);
    let span = area.width() + pitch;
    let travel = if period_s > 0.0 {
        time_s / (period_s * 1.6)
    } else {
        0.0
    };
    let fade_zone = half_w * 2.0 + slant * 0.5;
    let top = area.top();
    let bottom = area.bottom();
    for i in 0..3 {
        let base = (seed * 0.6 + i as f32 / 3.0 + travel).rem_euclid(1.0);
        let cx = area.left() - pitch * 0.5 + base * span;
        let edge = ((cx - area.left()) / fade_zone)
            .min((area.right() - cx) / fade_zone)
            .clamp(0.0, 1.0);
        let peak = 26.0 * reveal * edge;
        if peak < 1.0 {
            continue;
        }
        let bright = motif_alpha(tint, peak);
        let clear = motif_alpha(tint, 0.0);
        let left_top = pos2(cx - half_w - slant * 0.5, top);
        let left_bottom = pos2(cx - half_w + slant * 0.5, bottom);
        let mid_top = pos2(cx - slant * 0.5, top);
        let mid_bottom = pos2(cx + slant * 0.5, bottom);
        let right_top = pos2(cx + half_w - slant * 0.5, top);
        let right_bottom = pos2(cx + half_w + slant * 0.5, bottom);
        gradient_quad(
            painter,
            [left_top, mid_top, mid_bottom, left_bottom],
            [clear, bright, bright, clear],
        );
        gradient_quad(
            painter,
            [mid_top, right_top, right_bottom, mid_bottom],
            [bright, clear, clear, bright],
        );
    }
}

/// Dots motif: a fine dot grid with a slow wave of brightness.
fn paint_motif_dots(
    painter: &egui::Painter,
    area: Rect,
    tint: Color32,
    seed: f32,
    time_s: f32,
    period_s: f32,
    reveal: f32,
) {
    let step = (area.height() / 22.0).clamp(22.0, 34.0);
    let radius = (step * 0.075).clamp(1.3, 2.4);
    let wave = if period_s > 0.0 {
        std::f32::consts::TAU * time_s / period_s
    } else {
        0.0
    };
    // One cell of diagonal drift per period keeps the loop seamless.
    let shift = if period_s > 0.0 {
        (time_s / period_s).rem_euclid(1.0) * step
    } else {
        0.0
    };
    let cols = (area.width() / step).ceil() as i32 + 2;
    let rows = (area.height() / step).ceil() as i32 + 2;
    let width = area.width().max(1.0);
    let height = area.height().max(1.0);
    for row in 0..rows {
        let y = area.top() - step + shift + row as f32 * step;
        let fy = (y - area.top()) / height;
        for col in 0..cols {
            let x = area.left() - step + shift + col as f32 * step;
            let fx = (x - area.left()) / width;
            let breathe = 0.35
                + 0.65
                    * (0.5
                        + 0.5
                            * (wave + fx * 7.0 + fy * 9.0 + seed * std::f32::consts::TAU)
                                .sin());
            let edge = (fx * 9.0)
                .min((1.0 - fx) * 9.0)
                .min(fy * 9.0)
                .min((1.0 - fy) * 9.0)
                .clamp(0.0, 1.0);
            let alpha = 78.0 * reveal * breathe * edge;
            if alpha < 3.0 {
                continue;
            }
            painter.circle_filled(pos2(x, y), radius, motif_alpha(tint, alpha));
        }
    }
}

/// Rings motif: soft concentric rings that breathe slowly.
fn paint_motif_rings(
    painter: &egui::Painter,
    area: Rect,
    tint: Color32,
    seed: f32,
    time_s: f32,
    period_s: f32,
    reveal: f32,
) {
    let wave = if period_s > 0.0 {
        std::f32::consts::TAU * time_s / period_s
    } else {
        0.0
    };
    let center = pos2(
        area.left() + area.width() * (0.68 + 0.18 * seed),
        area.top() + area.height() * (0.20 + 0.30 * seed),
    );
    let max_r = area.width().max(area.height()) * 0.62;
    let spacing = (area.height() / 14.0).clamp(34.0, 60.0);
    let mut r = spacing * 0.8;
    let mut index = 0;
    while r < max_r {
        let falloff = (1.0 - r / max_r).powf(1.4);
        let breathe = 0.5 + 0.5 * (wave - index as f32 * 0.55 + seed * std::f32::consts::TAU).sin();
        let alpha = 52.0 * reveal * falloff * (0.45 + 0.55 * breathe);
        if alpha > 2.0 {
            painter.circle_stroke(
                center,
                r,
                Stroke::new((1.2 + 1.4 * falloff).max(1.2), motif_alpha(tint, alpha)),
            );
        }
        r += spacing;
        index += 1;
    }
}

/// Paint the library hero background art: the previous art, then the current
/// art faded in over it by `fade` (0.0 to 1.0), with slow drift. The dim
/// overlay and warm wash go on once, after both images.
/// `parallax` is the signed amount of blade slide still running (about -1
/// to 1, 0 at rest). It adds a small slow shift and a little zoom to the
/// art, so the background moves less than the blade panel in front of it.
/// `staged` is true when the focused game's cover shows in the hero blade:
/// the full-screen art then gets a little dimmer and drifts a little slower.
pub fn paint_hero_background(
    ui: &Ui,
    theme: &Theme,
    previous: Option<&TextureHandle>,
    current: Option<&TextureHandle>,
    fade: f32,
    time_s: f32,
    parallax: f32,
    staged: bool,
) {
    let area = ui.max_rect();
    let painter = ui.painter();
    painter.rect_filled(area, CornerRadius::ZERO, theme.colors.app_background);
    let motion = &theme.motion;
    // With motion off there is no drift and no parallax, and the art stays
    // on the plain cover rect.
    let parallax = if motion.enabled {
        parallax.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let base_drift = if motion.enabled { motion.hero_drift } else { 0.0 };
    let slow = if staged { 0.75 } else { 1.0 };
    let drift = base_drift * slow + 0.05 * parallax.abs();
    let mut pan = if motion.enabled {
        motion::drift_pan(time_s)
    } else {
        Vec2::ZERO
    };
    pan.x = (pan.x - parallax * 0.6).clamp(-1.0, 1.0);
    let cover = |texture: &TextureHandle, tint: Color32| {
        let target = motion::drift_rect(area, texture.resolution_vec2(), drift, pan);
        painter
            .with_clip_rect(area)
            .image(texture.id(), target, full_uv(), tint);
    };
    if let Some(texture) = previous {
        cover(texture, Color32::WHITE);
    }
    if let Some(texture) = current {
        let alpha = if previous.is_some() {
            (fade.clamp(0.0, 1.0) * 255.0).round() as u8
        } else {
            255
        };
        cover(
            texture,
            Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
        );
    }
    let dim_alpha = (dim_overlay(theme).a() as f32 + if staged { 26.0 } else { 0.0 })
        .clamp(0.0, 255.0) as u8;
    painter.rect_filled(area, CornerRadius::ZERO, Color32::from_black_alpha(dim_alpha));
    paint_wash(ui, theme);
    if motion.enabled && motion.hero_drift > 0.0 {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(
            motion::AMBIENT_FRAME_MS,
        ));
    }
}

fn blade_outline(rect: Rect, slant: f32, grow: f32) -> Vec<Pos2> {
    let sl = slant.clamp(0.0, rect.width() * 0.45);
    vec![
        pos2(rect.left() - grow, rect.top() - grow),
        pos2(rect.right() + grow, rect.top() - grow),
        pos2(rect.right() + grow - sl, rect.bottom() + grow),
        pos2(rect.left() - grow, rect.bottom() + grow),
    ]
}

/// The bold EZF emblem: a dark bronze badge with an amber play mark, a
/// cream chevron, a gold orbit ring, and a small teal signal dot. No text.
pub fn brand_logo_sized(ui: &mut Ui, theme: &Theme, size: f32) {
    brand_logo_paint(ui, theme, size, None);
}

/// The emblem with a short repeating shine over the badge, for the loading
/// screen. It respects the motion switch; with motion off, or `sheen_ms = 0`,
/// the emblem shows without shine and asks for no extra frames.
pub fn brand_logo_shining(ui: &mut Ui, theme: &Theme, size: f32, time_s: f32) {
    brand_logo_paint(ui, theme, size, Some(time_s));
}

fn brand_logo_paint(ui: &mut Ui, theme: &Theme, size: f32, shine_time: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(size, size), Sense::hover());
    paint_brand_logo(ui.painter(), theme, rect, shine_time);
}

/// Paint the EZF emblem inside `rect`. `shine_time` adds the short loading
/// shine over the badge; `None` draws the plain emblem (for strips and bars).
pub fn paint_brand_logo(
    painter: &egui::Painter,
    theme: &Theme,
    rect: Rect,
    shine_time: Option<f32>,
) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let radius = CornerRadius::same((s * 0.25).round().clamp(0.0, 255.0) as u8);
    let badge = rect.shrink(s * 0.05);
    painter.rect_stroke(
        badge.expand(2.0),
        radius,
        Stroke::new((s * 0.10).max(4.0), with_alpha(theme.colors.accent, 24)),
        StrokeKind::Outside,
    );
    let fill = mix(theme.colors.selection_fill, theme.colors.app_background, 0.35);
    painter.rect(
        badge,
        radius,
        fill,
        Stroke::new((s * 0.034).max(1.8), theme.colors.focus_ring),
        StrokeKind::Inside,
    );
    painter.circle_stroke(
        c,
        s * 0.30,
        Stroke::new((s * 0.028).max(1.4), with_alpha(theme.colors.focus_ring, 215)),
    );
    let chevron = Stroke::new((s * 0.060).max(2.6), with_alpha(theme.colors.text, 235));
    painter.line_segment([c + vec2(-s * 0.17, -s * 0.165), c + vec2(s * 0.03, 0.0)], chevron);
    painter.line_segment([c + vec2(s * 0.03, 0.0), c + vec2(-s * 0.17, s * 0.165)], chevron);
    let triangle = vec![
        c + vec2(-s * 0.05, -s * 0.13),
        c + vec2(s * 0.18, 0.0),
        c + vec2(-s * 0.05, s * 0.13),
    ];
    painter.add(egui::Shape::convex_polygon(
        triangle,
        theme.colors.accent,
        Stroke::NONE,
    ));
    painter.circle_filled(
        c + vec2(s * 0.30, -s * 0.30),
        (s * 0.045).max(2.2),
        theme.colors.live,
    );
    if let Some(time) = shine_time {
        let motion = &theme.motion;
        if motion.enabled && motion.sheen_ms > 0.0 {
            if let Some(t) = motion::sweep_phase(time, motion::LOADING_SHINE_MS) {
                let clip = badge.shrink(1.0);
                paint_sheen_band(
                    &painter.with_clip_rect(clip),
                    clip,
                    0.0,
                    theme,
                    t,
                    130,
                    0.40,
                );
            }
            painter.ctx().request_repaint_after(std::time::Duration::from_millis(
                motion::AMBIENT_FRAME_MS,
            ));
        }
    }
}

/// The brand emblem at its default sidebar size. There is no wordmark.
pub fn brand_logo(ui: &mut Ui, theme: &Theme) {
    brand_logo_sized(ui, theme, 68.0);
}

fn paint_wash(ui: &Ui, theme: &Theme) {
    let amount = theme.background.wash.clamp(0.0, 1.0);
    if amount <= 0.0 {
        return;
    }
    let area = ui.max_rect();
    let end = area.top() + area.height() * 0.32;
    let top = with_alpha(theme.colors.accent, (amount * 150.0).round() as u8);
    let bottom = with_alpha(theme.colors.accent, 0);
    gradient_rect(
        ui.painter(),
        Rect::from_min_max(area.min, pos2(area.max.x, end)),
        top,
        bottom,
    );
}

/// Paint the plain app background behind the content of `ui`, then the warm
/// top wash when the theme has one.
pub fn fill_background(ui: &Ui, theme: &Theme) {
    let rect = ui.max_rect();
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, theme.colors.app_background);
    paint_wash(ui, theme);
}

/// Paint a background image over the whole area of `ui`, scaled to fill the
/// screen (cropped, not stretched), then dim it with the theme dim level.
/// The warm top wash goes on top.
pub fn paint_background_image(ui: &Ui, theme: &Theme, texture: &TextureHandle) {
    let area = ui.max_rect();
    let size = texture.resolution_vec2();
    let painter = ui.painter();
    painter.rect_filled(area, CornerRadius::ZERO, theme.colors.app_background);
    if size.x > 0.0 && size.y > 0.0 {
        let scale = (area.width() / size.x).max(area.height() / size.y);
        let draw = Rect::from_center_size(area.center(), size * scale);
        painter
            .with_clip_rect(area)
            .image(texture.id(), draw, full_uv(), Color32::WHITE);
    }
    painter.rect_filled(area, CornerRadius::ZERO, dim_overlay(theme));
    paint_wash(ui, theme);
}

/// Fit an image inside `target`, keeping its aspect ratio (no crop).
fn fit_contain(target: Rect, size: Vec2) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return target;
    }
    let scale = (target.width() / size.x).min(target.height() / size.y);
    Rect::from_center_size(target.center(), size * scale)
}

fn draw_centered_text(
    painter: &egui::Painter,
    center: Pos2,
    width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> f32 {
    let galley = painter.layout(text.to_owned(), font, color, width.max(20.0));
    let height = galley.size().y;
    let pos = center - galley.size() * 0.5;
    painter.galley(pos, galley, color);
    height
}

fn draw_cover(painter: &egui::Painter, area: Rect, cover: Option<&TextureHandle>) {
    if let Some(texture) = cover {
        let fit = fit_contain(area, texture.resolution_vec2());
        painter.image(texture.id(), fit, full_uv(), Color32::WHITE);
    }
}

/// Faint mirrored cover reflection just under the face of a focused tile.
/// `intensity` (0..1) fades it with the focus growth. Painted only; it never
/// changes the layout size of the widget or its neighbors.
fn paint_cover_reflection(
    painter: &egui::Painter,
    face: Rect,
    cover_area: Rect,
    texture: &TextureHandle,
    intensity: f32,
) {
    let intensity = intensity.clamp(0.0, 1.0);
    if intensity <= 0.01 || cover_area.width() < 4.0 {
        return;
    }
    let height = (cover_area.width() * 0.22).clamp(6.0, 64.0);
    let top = pos2(cover_area.left(), face.bottom() + 1.0);
    let bottom = pos2(cover_area.right(), top.y + height);
    let points = [
        top,
        pos2(cover_area.right(), top.y),
        bottom,
        pos2(cover_area.left(), bottom.y),
    ];
    // Mirrored vertically: the top of the reflection samples the cover bottom.
    let uvs = [pos2(0.0, 1.0), pos2(1.0, 1.0), pos2(1.0, 0.0), pos2(0.0, 0.0)];
    let alpha = (intensity * 0.30 * 255.0).round().clamp(0.0, 255.0) as u8;
    let bright = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
    let clear = Color32::from_rgba_unmultiplied(255, 255, 255, 0);
    textured_quad(painter, texture, points, uvs, [bright, bright, clear, clear]);
}

/// One lit focus plate that glides between focused items: soft bloom, pale
/// gold ring, inner accent line, and a thin top sheen. `alpha` (0..1) scales
/// the opacity with a staggered content entrance.
pub fn paint_focus_plate(painter: &egui::Painter, rect: Rect, theme: &Theme, alpha: f32) {
    let alpha = alpha.clamp(0.0, 1.0);
    if alpha <= 0.01 || rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    let corner = theme.layout.corner_radius.clamp(0.0, 40.0);
    let radius = CornerRadius::same((corner + 4.0).round() as u8);
    let a = |base: f32| (base * alpha).round().clamp(0.0, 255.0) as u8;
    if alpha > 0.6 {
        focus_glow(painter, rect, radius, theme);
    }
    painter.rect(
        rect,
        radius,
        with_alpha(theme.colors.selection_fill, a(30.0)),
        Stroke::new(2.0, with_alpha(theme.colors.focus_ring, a(235.0))),
        StrokeKind::Inside,
    );
    painter.rect(
        rect.shrink(3.5),
        radius,
        Color32::TRANSPARENT,
        Stroke::new(1.0, with_alpha(theme.colors.accent, a(105.0))),
        StrokeKind::Inside,
    );
    let inset = corner + 2.0;
    if rect.width() > inset * 2.0 + 2.0 {
        let y = rect.top() + 2.0;
        horizontal_fade(
            painter,
            Rect::from_min_max(
                pos2(rect.left() + inset, y),
                pos2(rect.right() - inset, y + 1.0),
            ),
            with_alpha(theme.colors.text, a(90.0)),
            with_alpha(theme.colors.text, a(20.0)),
        );
    }
}

/// Allocate the space and make it a focusable widget with a stable id.
fn focusable(ui: &mut Ui, size: Vec2, id: Id) -> (Rect, Response) {
    let (_, rect) = ui.allocate_space(size);
    let response = ui.interact(rect, id, Sense::click());
    (rect, response)
}

/// Face of a card or plate: glow and pale-gold edge when focused, subtle
/// border otherwise, plus a thin top sheen.
fn paint_plate_face(
    painter: &egui::Painter,
    rect: Rect,
    theme: &Theme,
    focused: bool,
) {
    let radius = theme.corner_radius();
    if focused {
        focus_glow(painter, rect, radius, theme);
    }
    let fill = if focused {
        mix(theme.colors.selection_fill, theme.colors.panel, 0.22)
    } else {
        theme.colors.panel
    };
    let stroke = if focused {
        focus_stroke(theme)
    } else {
        dim_stroke(theme)
    };
    painter.rect(rect, radius, fill, stroke, StrokeKind::Inside);
    if focused {
        painter.rect(
            rect.shrink(2.5),
            radius,
            Color32::TRANSPARENT,
            Stroke::new(1.0, with_alpha(theme.colors.accent, 70)),
            StrokeKind::Inside,
        );
    }
    let inset = theme.layout.corner_radius.clamp(0.0, 40.0) + 2.0;
    if rect.width() > inset * 2.0 + 2.0 {
        let y = rect.top() + 1.5;
        horizontal_fade(
            painter,
            Rect::from_min_max(
                pos2(rect.left() + inset, y),
                pos2(rect.right() - inset, y + 1.0),
            ),
            with_alpha(theme.colors.text, if focused { 80 } else { 32 }),
            with_alpha(theme.colors.text, if focused { 24 } else { 8 }),
        );
    }
}

/// A focusable cover tile with a title. Returns the response.
pub fn tile(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    title: &str,
    cover: Option<&TextureHandle>,
    favorite: bool,
) -> Response {
    let size = Vec2::new(theme.layout.tile_width, theme.layout.tile_height);
    let (rect, response) = focusable(ui, size, id);
    let focused = has_focus(ui, &response);
    // Tiles keep a fixed size: the single moving focus plate shows focus.
    let focus_p = focus_amount(ui, id, focused, theme);
    let draw_rect = rect;
    let family = theme.font_family();
    let text_size = if focused {
        theme.fonts.title_size
    } else {
        theme.fonts.body_size
    };
    let title_font = FontId::new(text_size, family);
    let title_color = if focused {
        theme.colors.text
    } else {
        mix(theme.colors.text, theme.colors.muted_text, 0.32)
    };
    let painter = ui.painter();
    paint_plate_face(painter, draw_rect, theme, focused);
    if favorite {
        favorite_badge(painter, draw_rect, theme);
    }

    if cover.is_some() {
        let label_height = text_size * 2.6;
        let cover_area = Rect::from_min_max(
            draw_rect.min + vec2(8.0, 8.0),
            pos2(draw_rect.max.x - 8.0, draw_rect.max.y - label_height),
        );
        if let Some(texture) = cover {
            paint_cover_reflection(painter, draw_rect, cover_area, texture, focus_p);
        }
        draw_cover(painter, cover_area, cover);
        let center = pos2(draw_rect.center().x, draw_rect.max.y - label_height * 0.45);
        draw_centered_text(
            painter,
            center,
            draw_rect.width() - 12.0,
            title,
            title_font,
            title_color,
        );
    } else {
        draw_centered_text(
            painter,
            draw_rect.center(),
            draw_rect.width() - 16.0,
            title,
            title_font,
            title_color,
        );
    }

    if response.clicked() {
        response.request_focus();
    }
    response
}

fn favorite_badge(painter: &egui::Painter, rect: Rect, theme: &Theme) {
    let center = pos2(rect.max.x - 18.0, rect.min.y + 18.0);
    painter.circle(
        center,
        13.0,
        theme.colors.focus_ring,
        Stroke::new(2.0, theme.colors.app_background),
    );
    painter.text(
        center,
        Align2::CENTER_CENTER,
        "♥",
        FontId::new(theme.fonts.small_size, theme.font_family()),
        theme.colors.app_background,
    );
}

/// Cover area inside a shelf tile of `rect` (the same layout as
/// [`shelf_tile`]): inset from the face by 6 px and clear of the title.
pub fn shelf_cover_area(theme: &Theme, rect: Rect) -> Rect {
    let text_size = theme.fonts.small_size.max(12.0);
    let label_height = text_size * 2.5;
    Rect::from_min_max(
        rect.min + vec2(6.0, 6.0),
        pos2(rect.max.x - 6.0, rect.max.y - label_height),
    )
}

/// Top opacity of the mirrored floor under a shelf row. `intensity` (0..1)
/// scales it; the mirror fades to zero at the bottom of the floor strip.
pub fn shelf_floor_alpha(intensity: f32) -> u8 {
    (intensity.clamp(0.0, 1.0) * 0.30 * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// Mirrored floor under a shelf row: vertically flipped copies of the row's
/// covers, starting under the tiles and fading to nothing over `floor_h`
/// pixels. `items` gives each shelf tile rect and its cover texture.
/// `intensity` (0..1) is full for the row that holds focus and faint for the
/// other rows. Painted only; it never changes the layout.
pub fn paint_shelf_floor(
    painter: &egui::Painter,
    theme: &Theme,
    top: f32,
    floor_h: f32,
    items: &[(Rect, TextureHandle)],
    intensity: f32,
) {
    if intensity <= 0.01 || floor_h <= 1.0 || items.is_empty() {
        return;
    }
    let bright =
        Color32::from_rgba_unmultiplied(255, 255, 255, shelf_floor_alpha(intensity));
    let clear = Color32::from_rgba_unmultiplied(255, 255, 255, 0);
    // Mirrored vertically: the top of the reflection shows the cover bottom.
    let uvs = [pos2(0.0, 1.0), pos2(1.0, 1.0), pos2(1.0, 0.0), pos2(0.0, 0.0)];
    for (tile, texture) in items {
        let area = shelf_cover_area(theme, *tile);
        if area.width() < 4.0 || area.height() < 4.0 {
            continue;
        }
        let fitted = fit_contain(area, texture.resolution_vec2());
        let width = fitted.width();
        if width < 4.0 {
            continue;
        }
        let y0 = top;
        let y1 = top + floor_h;
        textured_quad(
            painter,
            texture,
            [
                pos2(fitted.left(), y0),
                pos2(fitted.right(), y0),
                pos2(fitted.right(), y1),
                pos2(fitted.left(), y1),
            ],
            uvs,
            [bright, bright, clear, clear],
        );
    }
}

/// A compact focusable cover tile for the library smart shelves. It uses a
/// fixed small size so several rows fit above the main grid.
pub fn shelf_tile(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    title: &str,
    cover: Option<&TextureHandle>,
    favorite: bool,
) -> Response {
    let size = Vec2::new(112.0, 148.0);
    let (rect, response) = focusable(ui, size, id);
    let focused = has_focus(ui, &response);
    let draw_rect = rect;
    let family = theme.font_family();
    let text_size = theme.fonts.small_size.max(12.0);
    let title_font = FontId::new(text_size, family);
    let title_color = if focused {
        theme.colors.text
    } else {
        mix(theme.colors.text, theme.colors.muted_text, 0.25)
    };
    let painter = ui.painter();
    paint_plate_face(painter, draw_rect, theme, focused);
    if favorite {
        favorite_badge(painter, draw_rect, theme);
    }
    if cover.is_some() {
        let label_height = text_size * 2.5;
        let cover_area = shelf_cover_area(theme, draw_rect);
        draw_cover(painter, cover_area, cover);
        let center = pos2(draw_rect.center().x, draw_rect.max.y - label_height * 0.45);
        draw_centered_text(
            painter,
            center,
            draw_rect.width() - 8.0,
            title,
            title_font,
            title_color,
        );
    } else {
        draw_centered_text(
            painter,
            draw_rect.center(),
            draw_rect.width() - 12.0,
            title,
            title_font,
            title_color,
        );
    }
    if response.clicked() {
        response.request_focus();
    }
    response
}

/// A focusable list row: small cover, title on the left, detail text on the
/// right.
pub fn list_row(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    title: &str,
    detail: &str,
    cover: Option<&TextureHandle>,
) -> Response {
    let width = ui.available_width().max(theme.layout.tile_width);
    let size = Vec2::new(width, theme.layout.list_row_height);
    let (rect, response) = focusable(ui, size, id);
    let focused = has_focus(ui, &response);
    let family = theme.font_family();
    let painter = ui.painter();
    paint_plate_face(painter, rect, theme, focused);

    let pad = 12.0;
    let mut text_left = rect.left_center().x + pad;
    if let Some(texture) = cover {
        let thumb_width = (rect.height() - 12.0) * 0.72;
        let area = Rect::from_min_size(
            rect.left_center() + vec2(pad, -(rect.height() - 12.0) * 0.5),
            vec2(thumb_width, rect.height() - 12.0),
        );
        draw_cover(painter, area, Some(texture));
        text_left = area.max.x + pad;
    }

    let title_pos = pos2(text_left, rect.center().y);
    painter.text(
        title_pos,
        Align2::LEFT_CENTER,
        title,
        FontId::new(theme.fonts.title_size, family.clone()),
        theme.colors.text,
    );
    if !detail.is_empty() {
        let detail_pos = rect.right_center() - vec2(pad, 0.0);
        painter.text(
            detail_pos,
            Align2::RIGHT_CENTER,
            detail,
            FontId::new(theme.fonts.small_size, family),
            theme.colors.muted_text,
        );
    }

    if response.clicked() {
        response.request_focus();
    }
    response
}

/// A focusable carousel cover: the focused item is full size and ringed, the
/// others are smaller. Returns the response.
pub fn carousel_item(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    title: &str,
    cover: Option<&TextureHandle>,
    favorite: bool,
) -> Response {
    let size = Vec2::new(
        theme.layout.carousel_cover_size,
        theme.layout.carousel_cover_size,
    );
    let (rect, response) = focusable(ui, size, id);
    let focused = has_focus(ui, &response);
    let focus_p = focus_amount(ui, id, focused, theme);
    let draw_rect = rect;
    let family = theme.font_family();
    let text_size = if focused {
        theme.fonts.title_size
    } else {
        theme.fonts.body_size
    };
    let title_color = if focused {
        theme.colors.text
    } else {
        mix(theme.colors.text, theme.colors.muted_text, 0.32)
    };
    let painter = ui.painter();
    paint_plate_face(painter, draw_rect, theme, focused);
    if favorite {
        favorite_badge(painter, draw_rect, theme);
    }

    if cover.is_some() {
        let label_height = text_size * 2.6;
        let cover_area = Rect::from_min_max(
            draw_rect.min + vec2(12.0, 12.0),
            pos2(draw_rect.max.x - 12.0, draw_rect.max.y - label_height),
        );
        if let Some(texture) = cover {
            paint_cover_reflection(painter, draw_rect, cover_area, texture, focus_p);
        }
        draw_cover(painter, cover_area, cover);
        let center = pos2(draw_rect.center().x, draw_rect.max.y - label_height * 0.45);
        draw_centered_text(
            painter,
            center,
            draw_rect.width() - 20.0,
            title,
            FontId::new(text_size, family),
            title_color,
        );
    } else {
        draw_centered_text(
            painter,
            draw_rect.center(),
            draw_rect.width() - 20.0,
            title,
            FontId::new(text_size, family),
            title_color,
        );
    }

    if response.clicked() {
        response.request_focus();
    }
    response
}

/// A focusable text button. Returns the response.
pub fn button(ui: &mut Ui, theme: &Theme, label: &str) -> Response {
    let family = theme.font_family();
    let font = FontId::new(theme.fonts.body_size, family);
    let text_size = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), theme.colors.text)
        .size();
    let size = Vec2::new(text_size.x + 32.0, text_size.y + 16.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let focused = has_focus(ui, &response);
    let fill = if focused {
        mix(theme.colors.selection_fill, theme.colors.panel, 0.2)
    } else {
        theme.colors.panel
    };
    let stroke = if focused {
        focus_stroke(theme)
    } else {
        dim_stroke(theme)
    };
    let painter = ui.painter();
    if focused {
        focus_glow(painter, rect, theme.corner_radius(), theme);
    }
    painter.rect(rect, theme.corner_radius(), fill, stroke, StrokeKind::Inside);
    let inset = theme.layout.corner_radius.clamp(0.0, 40.0) + 2.0;
    if rect.width() > inset * 2.0 + 2.0 {
        let y = rect.top() + 1.5;
        horizontal_fade(
            painter,
            Rect::from_min_max(
                pos2(rect.left() + inset, y),
                pos2(rect.right() - inset, y + 1.0),
            ),
            with_alpha(theme.colors.text, if focused { 70 } else { 30 }),
            with_alpha(theme.colors.text, if focused { 20 } else { 6 }),
        );
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        theme.colors.text,
    );

    if response.clicked() {
        response.request_focus();
    }
    response
}

/// A filled amber button for the main action (the hero band "Play").
pub fn primary_button(ui: &mut Ui, theme: &Theme, label: &str) -> Response {
    let family = theme.font_family();
    let font = FontId::new(theme.fonts.body_size + 1.0, family);
    let text_size = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), theme.colors.app_background)
        .size();
    let size = Vec2::new(text_size.x + 44.0, text_size.y + 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let focused = has_focus(ui, &response);
    let painter = ui.painter();
    if focused {
        focus_glow(painter, rect, theme.corner_radius(), theme);
    }
    painter.rect(
        rect,
        theme.corner_radius(),
        theme.colors.accent,
        Stroke::new(1.5, theme.colors.focus_ring),
        StrokeKind::Inside,
    );
    horizontal_fade(
        painter,
        Rect::from_min_max(rect.min, pos2(rect.max.x, rect.top() + 1.6)),
        with_alpha(theme.colors.text, 150),
        with_alpha(theme.colors.text, 20),
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        mix(theme.colors.app_background, Color32::BLACK, 0.15),
    );
    if response.clicked() {
        response.request_focus();
    }
    response
}

/// Shorten `label` with `…` until `measure` says it fits in `max_width`.
fn truncate_to_width(label: &str, max_width: f32, measure: impl Fn(&str) -> f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    if measure(label) <= max_width {
        return label.to_string();
    }
    let chars: Vec<char> = label.chars().collect();
    for end in (0..chars.len()).rev() {
        let prefix: String = chars[..end].iter().collect();
        let candidate = format!("{}…", prefix.trim_end());
        if measure(&candidate) <= max_width {
            return candidate;
        }
    }
    String::new()
}

/// Draw the lit plate, optional focus ring, and active label for one sidebar
/// row at `rect` (SIDEBAR_WIDTH wide, 58 high for an active row). The plate
/// bleeds 18 px into the content area. Kept for older themes and tests; the
/// library now uses the blade deck (`paint_glass_blade` and
/// `paint_blade_sliver`).
#[allow(dead_code)]
pub fn paint_active_blade(
    painter: &egui::Painter,
    theme: &Theme,
    rect: Rect,
    label: &str,
    count: Option<usize>,
    width: f32,
    focused: bool,
) {
    let bleed = 18.0;
    let slant = theme.layout.blade_slant.clamp(0.0, 28.0);
    let plate = Rect::from_min_size(rect.min, vec2(width + bleed, rect.height()));
    paint_blade(painter, plate, slant, theme, true);
    if focused {
        painter.add(egui::Shape::closed_line(
            blade_outline(plate, slant, 2.0),
            Stroke::new(2.0, theme.colors.focus_ring),
        ));
    }
    let family = theme.font_family();
    let count_text = count.map(|value| value.to_string());
    let label_font = FontId::new((theme.fonts.title_size + 2.0).max(20.0), family.clone());
    let count_font = FontId::new((theme.fonts.small_size + 3.0).max(12.0), family);
    let measure = |text: &str| {
        painter
            .layout_no_wrap(text.to_owned(), label_font.clone(), theme.colors.text)
            .size()
            .x
    };
    let max_label = match &count_text {
        Some(text) => {
            let count_w = painter
                .layout_no_wrap(text.clone(), count_font.clone(), theme.colors.focus_ring)
                .size()
                .x;
            width - 24.0 - 24.0 - count_w - 12.0
        }
        None => width - 36.0,
    };
    let shown = truncate_to_width(label, max_label, measure);
    painter.text(
        pos2(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        &shown,
        label_font,
        theme.colors.text,
    );
    if let Some(text) = &count_text {
        painter.text(
            pos2(rect.right() - 24.0, rect.center().y),
            Align2::RIGHT_CENTER,
            text,
            count_font,
            theme.colors.focus_ring,
        );
    }
}

/// A focusable sidebar entry. The active entry is a lit blade plate that
/// reaches a little into the content area; the others are slim rows with a
/// small accent tick.
#[allow(dead_code)]
pub fn blade_nav(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    label: &str,
    count: Option<usize>,
    active: bool,
    tick: bool,
    width: f32,
) -> Response {
    blade_nav_styled(ui, theme, id, label, count, active, active, tick, width)
}

/// Like `blade_nav`, but `lit` says whether the active plate and its label
/// are painted now. The library passes `active = true, lit = false` while it
/// draws the sliding plate over the sidebar rows itself.
#[allow(dead_code)]
pub fn blade_nav_styled(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    label: &str,
    count: Option<usize>,
    active: bool,
    lit: bool,
    tick: bool,
    width: f32,
) -> Response {
    let height = if active { 58.0 } else { 34.0 };
    let (rect, response) = focusable(ui, Vec2::new(width, height), id);
    let focused = has_focus(ui, &response);
    let painter = ui.painter();
    let family = theme.font_family();
    let count_text = count.map(|value| value.to_string());
    if active {
        if lit {
            paint_active_blade(painter, theme, rect, label, count, width, focused);
        }
    } else {
        if focused {
            focus_glow(painter, rect, theme.corner_radius(), theme);
            painter.rect(
                rect,
                theme.corner_radius(),
                theme.colors.selection_fill,
                focus_stroke(theme),
                StrokeKind::Inside,
            );
        } else if tick {
            let bar = Rect::from_min_size(
                pos2(rect.left() + 6.0, rect.top() + 11.0),
                vec2(2.0, (rect.height() - 22.0).max(0.0)),
            );
            painter.rect_filled(
                bar,
                CornerRadius::same(1),
                with_alpha(theme.colors.accent, 84),
            );
        }
        let color = if focused {
            theme.colors.text
        } else {
            theme.colors.muted_text
        };
        let label_font = FontId::new(theme.fonts.body_size, family.clone());
        let count_font = FontId::new(theme.fonts.small_size + 0.5, family);
        let measure = |text: &str| {
            painter
                .layout_no_wrap(text.to_owned(), label_font.clone(), color)
                .size()
                .x
        };
        let max_label = match &count_text {
            Some(text) => {
                let count_w = painter
                    .layout_no_wrap(text.clone(), count_font.clone(), color)
                    .size()
                    .x;
                width - 24.0 - 14.0 - count_w - 10.0
            }
            None => width - 38.0,
        };
        let shown = truncate_to_width(label, max_label, measure);
        painter.text(
            pos2(rect.left() + 24.0, rect.center().y),
            Align2::LEFT_CENTER,
            &shown,
            label_font,
            color,
        );
        if let Some(text) = &count_text {
            let count_color = if focused {
                theme.colors.focus_ring
            } else {
                with_alpha(theme.colors.muted_text, 205)
            };
            painter.text(
                pos2(rect.right() - 14.0, rect.center().y),
                Align2::RIGHT_CENTER,
                text,
                count_font,
                count_color,
            );
        }
    }
    if response.clicked() {
        response.request_focus();
    }
    response
}

/// A focusable sidebar / option entry with a stable id. Active entries (the
/// current choice) use the accent fill; the focused one gets the pale ring.
pub fn nav_button(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    label: &str,
    count: Option<usize>,
    active: bool,
) -> Response {
    nav_button_sized(ui, theme, id, label, count, active, 230.0)
}

/// A nav button that never grows past `max_width` and shortens a long label
/// so a count on the right stays visible.
pub fn nav_button_sized(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    label: &str,
    count: Option<usize>,
    active: bool,
    max_width: f32,
) -> Response {
    let family = theme.font_family();
    let font = FontId::new(theme.fonts.title_size, family.clone());
    let count_font = FontId::new(theme.fonts.small_size + 1.0, family);
    let count_text = count.map(|value| value.to_string());
    let color = if active {
        theme.colors.text
    } else {
        theme.colors.muted_text
    };
    let painter = ui.painter();
    let text_size = painter
        .layout_no_wrap(label.to_owned(), font.clone(), theme.colors.text)
        .size();
    let width = (text_size.x + 96.0).clamp(176.0, max_width.max(176.0));
    let count_size = count_text.as_ref().map(|text| {
        painter
            .layout_no_wrap(text.clone(), count_font.clone(), color)
            .size()
    });
    let label_max = match &count_size {
        Some(size) => width - 16.0 - 14.0 - size.x - 8.0,
        None => width - 32.0,
    };
    let shown_label = truncate_to_width(label, label_max, |text| {
        painter
            .layout_no_wrap(text.to_owned(), font.clone(), color)
            .size()
            .x
    });
    let size = Vec2::new(width, text_size.y + 22.0);
    let (rect, response) = focusable(ui, size, id);
    let focused = has_focus(ui, &response);
    let fill = if active {
        mix(theme.colors.accent, theme.colors.selection_fill, 0.58)
    } else if focused {
        mix(theme.colors.selection_fill, theme.colors.panel, 0.2)
    } else {
        theme.colors.panel
    };
    let stroke = if active {
        Stroke::new(2.0, with_alpha(theme.colors.accent, 220))
    } else if focused {
        focus_stroke(theme)
    } else {
        dim_stroke(theme)
    };
    let painter = ui.painter();
    if focused {
        focus_glow(painter, rect, theme.corner_radius(), theme);
    }
    painter.rect(rect, theme.corner_radius(), fill, stroke, StrokeKind::Inside);
    // Accent bar on the active choice.
    if active {
        let bar = Rect::from_min_size(
            rect.left_center() + vec2(-3.0, -rect.height() * 0.28),
            vec2(5.0, rect.height() * 0.56),
        );
        painter.rect_filled(bar, CornerRadius::same(3), theme.colors.accent);
    }
    painter.text(
        rect.left_center() + vec2(16.0, 0.0),
        Align2::LEFT_CENTER,
        &shown_label,
        font,
        color,
    );
    if let Some(text) = &count_text {
        painter.text(
            rect.right_center() - vec2(14.0, 0.0),
            Align2::RIGHT_CENTER,
            text,
            count_font,
            if active {
                theme.colors.focus_ring
            } else {
                theme.colors.muted_text
            },
        );
    }

    if response.clicked() {
        response.request_focus();
    }
    response
}

/// A button hint: key name plus what it does (for example "A" / "Accept").
pub type Hint = (&'static str, &'static str);

/// Pad button labels drawn as round (or pill) glyphs.
pub fn is_pad_glyph(label: &str) -> bool {
    matches!(
        label,
        "A" | "B" | "X" | "Y" | "LB" | "RB" | "Back" | "Start" | "View"
    )
}

/// Draw one small pad glyph: a circle with the button letter, or a pill for
/// the bumpers and menu buttons. Theme colors only, not focusable.
pub fn pad_glyph(ui: &mut Ui, theme: &Theme, label: &str) -> Response {
    let font = FontId::new(theme.fonts.small_size, theme.font_family());
    let text_size = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), theme.colors.text)
        .size();
    let height = (text_size.y + 8.0).max(22.0);
    let width = if label.chars().count() == 1 {
        height
    } else {
        (text_size.x + 14.0).max(height)
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    let shape = if label.chars().count() == 1 {
        CornerRadius::same((height * 0.5) as u8)
    } else {
        CornerRadius::same((height * 0.35) as u8)
    };
    painter.rect(
        rect,
        shape,
        theme.colors.selection_fill,
        Stroke::new(1.5, theme.colors.accent),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        theme.colors.text,
    );
    response
}

/// A small progress ring drawn on a focused tile while Accept is held.
pub fn hold_ring(ui: &Ui, theme: &Theme, rect: Rect, progress: f32) {
    let progress = progress.clamp(0.0, 1.0);
    if progress <= 0.0 {
        return;
    }
    let center = pos2(rect.max.x - 26.0, rect.min.y + 26.0);
    let radius = 16.0;
    let painter = ui.painter();
    painter.circle_filled(
        center,
        radius + 4.0,
        with_alpha(theme.colors.app_background, 210),
    );
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(3.0, with_alpha(theme.colors.muted_text, 128)),
    );
    let steps = ((progress * 40.0).round() as usize).max(1);
    let start = -std::f32::consts::FRAC_PI_2;
    let mut previous = center + vec2(start.cos(), start.sin()) * radius;
    let sweep = std::f32::consts::TAU * progress;
    for n in 1..=steps {
        let angle = start + sweep * (n as f32 / steps as f32);
        let point = center + vec2(angle.cos(), angle.sin()) * radius;
        painter.line_segment([previous, point], Stroke::new(3.5, theme.colors.accent));
        previous = point;
    }
}

/// Height of the top status strip, in logical pixels.
pub const TOP_STRIP_HEIGHT: f32 = 40.0;
/// Height of the bottom button-hint strip, in logical pixels.
pub const HINT_STRIP_HEIGHT: f32 = 34.0;

/// Top status strip in the style of the 360 dashboard top strip: a dark
/// full-width band with a slanted tinted plate on the left that holds the
/// emblem, the blade title, and a short detail, and one muted status text on
/// the right. Not focusable.
pub fn top_strip(
    ui: &mut Ui,
    theme: &Theme,
    tint: Color32,
    title: &str,
    detail: &str,
    status: &str,
) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, TOP_STRIP_HEIGHT), Sense::hover());
    let painter = ui.painter();
    // Dark band with a faint tinted glow on the left and a lit bottom bevel.
    gradient_rect(
        painter,
        rect,
        with_alpha(theme.colors.panel, 240),
        with_alpha(theme.colors.app_background, 150),
    );
    horizontal_fade(
        painter,
        Rect::from_min_max(rect.min, pos2(rect.left() + width * 0.45, rect.bottom())),
        with_alpha(tint, 40),
        with_alpha(tint, 0),
    );
    let bevel = Rect::from_min_max(
        pos2(rect.left(), rect.bottom() - 1.5),
        pos2(rect.right(), rect.bottom()),
    );
    horizontal_fade(
        painter,
        bevel,
        with_alpha(tint, 190),
        with_alpha(tint, 22),
    );

    // Left plate: a slanted blade-like slab with the emblem and the title.
    let title_job = tracked_job(
        theme,
        &title.to_uppercase(),
        (theme.fonts.small_size * 1.20).max(13.0),
        mix(theme.colors.focus_ring, tint, 0.45),
        0.10,
    );
    let title_galley = painter.layout_job(title_job);
    let detail_text = detail.to_uppercase();
    let detail_galley = painter.layout_job(tracked_job(
        theme,
        &detail_text,
        theme.fonts.small_size,
        with_alpha(theme.colors.muted_text, 230),
        0.06,
    ));
    let emblem = (TOP_STRIP_HEIGHT - 12.0).min(26.0);
    let gap = 10.0;
    let left_pad = 14.0;
    let mut content_w = emblem + 8.0 + title_galley.size().x;
    if detail_galley.size().x > 0.0 {
        content_w += gap + detail_galley.size().x;
    }
    let slant = 14.0;
    let plate_w = (left_pad + content_w + 22.0 + slant).min(width * 0.55);
    let sl = slant.min(plate_w * 0.4);
    let plate = Rect::from_min_max(
        rect.left_top(),
        pos2(rect.left() + plate_w, rect.bottom()),
    );
    gradient_quad(
        painter,
        [
            plate.left_top(),
            plate.right_top(),
            pos2(plate.right() - sl, plate.bottom()),
            plate.left_bottom(),
        ],
        [
            with_alpha(tint, 120),
            with_alpha(tint, 78),
            with_alpha(tint, 54),
            with_alpha(tint, 96),
        ],
    );
    // Gloss along the top and a bright bevel on the slanted right edge.
    horizontal_fade(
        painter,
        Rect::from_min_max(
            plate.left_top() + vec2(0.0, 1.0),
            pos2(plate.right() - 2.0, plate.top() + 2.0),
        ),
        with_alpha(theme.colors.text, 46),
        with_alpha(theme.colors.text, 12),
    );
    painter.line_segment(
        [plate.right_top(), pos2(plate.right() - sl, plate.bottom())],
        Stroke::new(2.0, with_alpha(theme.colors.focus_ring, 225)),
    );
    let emblem_rect = Rect::from_min_size(
        pos2(rect.left() + left_pad, rect.center().y - emblem * 0.5),
        Vec2::splat(emblem),
    );
    paint_brand_logo(painter, theme, emblem_rect, None);
    let title_x = rect.left() + left_pad + emblem + 8.0;
    painter.galley(
        pos2(title_x, rect.center().y - title_galley.size().y * 0.5),
        title_galley.clone(),
        theme.colors.text,
    );
    if detail_galley.size().x > 0.0 {
        painter.galley(
            pos2(
                title_x + title_galley.size().x + gap,
                rect.center().y - detail_galley.size().y * 0.5,
            ),
            detail_galley,
            theme.colors.muted_text,
        );
    }

    // Right side: muted status text, cut to fit the free room.
    let status = status.trim();
    let room = width - plate_w - 32.0;
    if !status.is_empty() && room > 60.0 {
        let font = FontId::new(theme.fonts.small_size, theme.font_family());
        let text = truncate_to_width(status, room, |t| {
            painter
                .layout_no_wrap(t.to_owned(), font.clone(), theme.colors.muted_text)
                .size()
                .x
        });
        let galley = painter.layout_no_wrap(text, font, theme.colors.muted_text);
        painter.galley(
            pos2(
                rect.right() - 16.0 - galley.size().x,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            theme.colors.muted_text,
        );
    }
}

/// Bottom button-hint strip: a full-width dark band with a lit top bevel and
/// centered key badges with their actions. Pad buttons use drawn glyphs in
/// the theme colors. Not focusable.
pub fn hint_strip(ui: &mut Ui, theme: &Theme, hints: &[Hint], width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, HINT_STRIP_HEIGHT), Sense::hover());
    let painter = ui.painter();
    gradient_rect(
        painter,
        rect,
        with_alpha(theme.colors.app_background, 70),
        with_alpha(theme.colors.panel, 235),
    );
    let half = rect.width() * 0.5;
    let top = rect.top();
    let bevel_left = Rect::from_min_max(rect.left_top(), pos2(rect.left() + half, top + 1.5));
    let bevel_right = Rect::from_min_max(pos2(rect.left() + half, top), pos2(rect.right(), top + 1.5));
    horizontal_fade(painter, bevel_left, with_alpha(theme.colors.accent, 20), with_alpha(theme.colors.accent, 120));
    horizontal_fade(painter, bevel_right, with_alpha(theme.colors.accent, 120), with_alpha(theme.colors.accent, 20));

    let font = FontId::new(theme.fonts.small_size, theme.font_family());
    let badge_h = (painter.layout_no_wrap("A".into(), font.clone(), theme.colors.text).size().y + 8.0).max(22.0);
    let gap_key = 4.0;
    let gap_item = 16.0;
    let mut total = 0.0;
    let mut items: Vec<(f32, f32)> = Vec::new();
    for (key, action) in hints {
        let key_w = if is_pad_glyph(key) {
            let text_w = painter
                .layout_no_wrap((*key).to_owned(), font.clone(), theme.colors.text)
                .size()
                .x;
            if key.chars().count() == 1 {
                badge_h
            } else {
                (text_w + 14.0).max(badge_h)
            }
        } else {
            painter
                .layout_no_wrap((*key).to_owned(), font.clone(), theme.colors.text)
                .size()
                .x
                + 14.0
        };
        let action_w = painter
            .layout_no_wrap((*action).to_owned(), font.clone(), theme.colors.muted_text)
            .size()
            .x;
        items.push((key_w, action_w));
        total += key_w + gap_key + action_w;
    }
    total += gap_item * hints.len().saturating_sub(1) as f32;
    let mut x = (rect.left() + (rect.width() - total) * 0.5).max(rect.left() + 10.0);
    let cy = rect.center().y;
    for ((key, action), (key_w, _action_w)) in hints.iter().zip(items) {
        let key_rect = Rect::from_min_size(pos2(x, cy - badge_h * 0.5), vec2(key_w, badge_h));
        if is_pad_glyph(key) {
            let radius = if key.chars().count() == 1 {
                CornerRadius::same((badge_h * 0.5) as u8)
            } else {
                CornerRadius::same((badge_h * 0.35) as u8)
            };
            painter.rect(
                key_rect,
                radius,
                theme.colors.selection_fill,
                Stroke::new(1.5, theme.colors.accent),
                StrokeKind::Inside,
            );
            painter.text(
                key_rect.center(),
                Align2::CENTER_CENTER,
                *key,
                font.clone(),
                theme.colors.text,
            );
        } else {
            painter.rect(
                key_rect,
                CornerRadius::same(4),
                with_alpha(theme.colors.app_background, 170),
                dim_stroke(theme),
                StrokeKind::Inside,
            );
            painter.text(
                key_rect.center(),
                Align2::CENTER_CENTER,
                *key,
                font.clone(),
                theme.colors.text,
            );
        }
        x += key_w + gap_key;
        painter.text(
            pos2(x, cy),
            Align2::LEFT_CENTER,
            *action,
            font.clone(),
            theme.colors.muted_text,
        );
        x += _action_w + gap_item;
    }
}

/// Dark overlay color for dimming a background image.
pub fn dim_overlay(theme: &Theme) -> Color32 {
    Color32::from_black_alpha((theme.background.dim.clamp(0.0, 1.0) * 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motif_seed_varies_by_view_and_stays_in_range() {
        let all = motif_seed("all");
        assert!((0.0..1.0).contains(&all));
        assert_eq!(all, motif_seed("all"), "same view gives the same seed");
        assert_ne!(all, motif_seed("favorites"));
        assert_ne!(motif_seed("recent"), motif_seed("steam"));
    }

    #[test]
    fn focus_grow_is_small_and_bounded() {
        let theme = Theme::default_theme();
        let grow = focus_grow(&theme, theme.layout.tile_height);
        assert!(grow > 0.0 && grow <= 12.0);
    }

    #[test]
    fn shelf_floor_uses_the_cover_area_and_fades_down() {
        let theme = Theme::default_theme();
        let tile = Rect::from_min_size(pos2(20.0, 30.0), vec2(112.0, 148.0));
        let area = shelf_cover_area(&theme, tile);
        assert!(area.left() > tile.left() && area.right() < tile.right());
        assert!(area.top() > tile.top() && area.bottom() < tile.bottom());
        assert!(area.width() > 80.0 && area.height() > 80.0);
        let full = shelf_floor_alpha(1.0);
        assert_eq!(full, 77, "full-intensity mirror starts at 30% opacity");
        assert_eq!(shelf_floor_alpha(0.0), 0);
        let faint = shelf_floor_alpha(0.28);
        assert!(faint > 0 && faint < full, "other rows show a fainter mirror");
        assert_eq!(shelf_floor_alpha(5.0), full, "intensity is clamped");
    }

    #[test]
    fn dim_overlay_follows_theme() {
        let mut theme = Theme::default_theme();
        theme.background.dim = 0.0;
        assert_eq!(dim_overlay(&theme).a(), 0);
        theme.background.dim = 1.0;
        assert_eq!(dim_overlay(&theme).a(), 255);
    }

    #[test]
    fn mix_and_alpha_helpers() {
        let a = Color32::from_rgb(255, 176, 33);
        let b = Color32::from_rgb(30, 20, 13);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(143, 98, 23));
        assert_eq!(mix(a, b, 5.0), b);
        let faded = with_alpha(a, 40);
        assert_eq!(faded.a(), 40);
        assert_ne!(faded, a, "alpha changed the color");
        let (r, g, b) = (faded.r(), faded.g(), faded.b());
        assert!(r > 0 && g < 176 && b < 33, "premultiplied channels stay in range");
    }

    #[test]
    fn blade_outline_has_the_slanted_right_edge() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 60.0));
        let points = blade_outline(rect, 16.0, 0.0);
        assert_eq!(points[0], pos2(10.0, 20.0));
        assert_eq!(points[1], pos2(110.0, 20.0));
        assert_eq!(points[2], pos2(94.0, 80.0));
        assert_eq!(points[3], pos2(10.0, 80.0));
        let centered = blade_outline(rect, 500.0, 0.0);
        assert_eq!(centered[2].x, 110.0 - 45.0, "slant is capped at 45% of the width");
    }

    #[test]
    fn blade_point_tilts_the_top_and_keeps_the_bottom_fixed() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 60.0));
        assert_eq!(blade_point(rect, 12.0, 50.0, 20.0), pos2(62.0, 20.0));
        assert_eq!(blade_point(rect, 12.0, 50.0, 50.0), pos2(56.0, 50.0));
        assert_eq!(blade_point(rect, 12.0, 50.0, 80.0), pos2(50.0, 80.0));
    }

    #[test]
    fn long_labels_shorten_before_the_count() {
        let measure = |text: &str| text.chars().count() as f32 * 10.0;
        assert_eq!(truncate_to_width("Short", 100.0, measure), "Short");
        let fitted = truncate_to_width("A very long smart collection", 100.0, measure);
        assert!(measure(&fitted) <= 100.0);
        assert!(fitted.ends_with('…'));
        assert_eq!(truncate_to_width("Long name", 0.0, measure), "");
    }

    #[test]
    fn fit_contain_keeps_aspect_ratio() {
        let target = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 200.0));
        let wide = fit_contain(target, vec2(400.0, 200.0));
        assert_eq!(wide.width(), 200.0);
        assert_eq!(wide.height(), 100.0);
        let tall = fit_contain(target, vec2(100.0, 400.0));
        assert_eq!(tall.width(), 50.0);
        assert_eq!(tall.height(), 200.0);
        assert_eq!(fit_contain(target, vec2(0.0, 0.0)), target);
    }
}
