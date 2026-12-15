//! Feedback shapes for previews (RULESET_GUIDE §3.7): verdict colours, range rings, rulers,
//! ring labels, ghosts and LOS lines. Builders only: each returns `engine::scene::ShapeSpec` values and writes
//! nothing; the ruleset's `project.rs` passes them to the `engine::scene` writers. Positions are
//! board units; label text comes from the caller.

use super::geom::{midpoint, Pt};
use crate::engine::scene::ShapeSpec;
use crate::engine::types::{Point2, ShapeKind, TextAlign, TextBaseline, Verdict};

pub const ALLOW_COLOR: &str = "#2ecc71";
pub const WARN_COLOR: &str = "#f39c12";
pub const DENY_COLOR: &str = "#e74c3c";

/// Green / amber / red for Allow / Warn / Deny.
pub fn verdict_color(v: &Verdict) -> &'static str {
    match v {
        Verdict::Allow => ALLOW_COLOR,
        Verdict::Warn(_) => WARN_COLOR,
        Verdict::Deny(_) => DENY_COLOR,
    }
}

/// The verdict's reason ("" for Allow).
pub fn verdict_reason(v: &Verdict) -> &str {
    match v {
        Verdict::Allow => "",
        Verdict::Warn(r) | Verdict::Deny(r) => r,
    }
}

/// Text at (x, y), left/alphabetic; `size` is the font height.
pub fn text_at(text: &str, x: f32, y: f32, size: f32, fill: &str) -> ShapeSpec {
    let mut s = ShapeSpec::new(ShapeKind::Text, x, y);
    s.text = text.to_string();
    s.h = size;
    s.fill = fill.to_string();
    s
}

/// Text centred on (x, y), horizontally and vertically.
pub fn centred_text(text: &str, x: f32, y: f32, size: f32, fill: &str) -> ShapeSpec {
    let mut s = text_at(text, x, y, size, fill);
    s.align = TextAlign::Center;
    s.baseline = TextBaseline::Middle;
    s
}

/// Text beside a circle (centre `c`, radius `r`), vertically centred on `y`: to the right of the
/// circle, or, when the circle is in the right half of the board, right-aligned to its left, so
/// the text runs towards the middle of the board and stays on it without measuring.
pub fn text_beside(text: &str, c: Pt, r: f32, y: f32, size: f32, fill: &str, board_w: f32) -> ShapeSpec {
    let right_half = c.x > board_w / 2.0;
    let x = if right_half { c.x - r - 4.0 } else { c.x + r + 4.0 };
    let mut s = text_at(text, x, y, size, fill);
    s.align = if right_half { TextAlign::Right } else { TextAlign::Left };
    s.baseline = TextBaseline::Middle;
    s
}

/// Lines of text (`(text, size)`, top to bottom) stacked beside the end of a move leg: next to the
/// circle at `to` (radius `r`), offset perpendicular to the leg `from`→`to`, on the side facing the
/// middle of the board, so they clear the ruler line, the start and whatever the leg ran into. An
/// offset that is mostly sideways gives left/right-aligned lines centred on the circle; mostly up
/// or down gives centred lines above or below it, kept on the board (`w`×`h`) by an estimated width
/// (0.6 × size per character). A zero-length leg offsets sideways.
pub fn labels_beside_leg(from: Pt, to: Pt, r: f32, lines: &[(&str, f32)], fill: &str, board: (f32, f32)) -> Vec<ShapeSpec> {
    const GAP: f32 = 6.0;
    const LEADING: f32 = 3.0;
    let (w, h) = board;
    let mid = Pt { x: w / 2.0, y: h / 2.0 };
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let len = (dx * dx + dy * dy).sqrt();
    let mut n = if len < 1e-3 { Pt { x: 1.0, y: 0.0 } } else { Pt { x: -dy / len, y: dx / len } };
    if n.x * (mid.x - to.x) + n.y * (mid.y - to.y) < 0.0 {
        n = Pt { x: -n.x, y: -n.y };
    }
    let total: f32 = lines.iter().map(|(_, size)| size).sum::<f32>() + LEADING * lines.len().saturating_sub(1) as f32;
    let anchor = Pt { x: to.x + n.x * (r + GAP), y: to.y + n.y * (r + GAP) };
    let sideways = n.x.abs() >= n.y.abs();
    let (align, x, mut y) = if sideways {
        // Beside the circle, the block centred on its centre height.
        let x = to.x + n.x.signum() * (r + GAP);
        (if n.x >= 0.0 { TextAlign::Left } else { TextAlign::Right }, x, to.y - total / 2.0)
    } else {
        let half = lines.iter().map(|(t, size)| 0.3 * size * t.chars().count() as f32).fold(0.0, f32::max);
        let x = anchor.x.clamp(half.min(w / 2.0), (w - half).max(w / 2.0));
        (TextAlign::Center, x, if n.y < 0.0 { to.y - r - GAP - total } else { to.y + r + GAP })
    };
    let mut out = Vec::with_capacity(lines.len());
    for (text, size) in lines {
        let mut s = text_at(text, x, y + size / 2.0, *size, fill);
        s.align = align;
        s.baseline = TextBaseline::Middle;
        out.push(s);
        y += size + LEADING;
    }
    out
}

/// An unfilled circle outline.
pub fn ring(c: Pt, radius: f32, stroke: &str, width: f32, opacity: f32) -> ShapeSpec {
    let mut s = ShapeSpec::new(ShapeKind::Circle, c.x, c.y);
    s.w = 2.0 * radius;
    s.h = 2.0 * radius;
    s.stroke = stroke.to_string();
    s.stroke_width = width;
    s.opacity = opacity;
    s
}

/// A dashed ring at a range (`dash` = dash and gap length in board units).
pub fn range_ring(c: Pt, radius: f32, stroke: &str, width: f32, opacity: f32, dash: f32) -> ShapeSpec {
    let mut s = ring(c, radius, stroke, width, opacity);
    s.stroke_dash = dash;
    s
}

/// A label for a ring of `radius` around `c`: centred just above its top when that fits on the
/// board (`w`×`h`), else just below its bottom, else beside its right or left edge, else inside the
/// ring at its top. `size` is the text height; the width is estimated (0.6 × size per character).
pub fn ring_label(c: Pt, radius: f32, text: &str, size: f32, fill: &str, board: (f32, f32)) -> ShapeSpec {
    const GAP: f32 = 2.0;
    let (w, h) = board;
    let half = 0.3 * size * text.chars().count() as f32;
    let fits_x = c.x - half >= 0.0 && c.x + half <= w;
    let (x, y, align, baseline) = if fits_x && c.y - radius - GAP - size >= 0.0 {
        (c.x, c.y - radius - GAP, TextAlign::Center, TextBaseline::Bottom)
    } else if fits_x && c.y + radius + GAP + size <= h {
        (c.x, c.y + radius + GAP, TextAlign::Center, TextBaseline::Top)
    } else if c.x + radius + GAP + 2.0 * half <= w {
        (c.x + radius + GAP, c.y, TextAlign::Left, TextBaseline::Middle)
    } else if c.x - radius - GAP - 2.0 * half >= 0.0 {
        (c.x - radius - GAP, c.y, TextAlign::Right, TextBaseline::Middle)
    } else {
        (c.x, (c.y - radius + GAP).max(GAP), TextAlign::Center, TextBaseline::Top)
    };
    let mut s = text_at(text, x, y, size, fill);
    s.align = align;
    s.baseline = baseline;
    s
}

/// A straight line from `a` to `b`.
pub fn line(a: Pt, b: Pt, stroke: &str, width: f32) -> ShapeSpec {
    let mut s = ShapeSpec::new(ShapeKind::Line, a.x, a.y);
    s.points = vec![Point2 { x: 0.0, y: 0.0 }, Point2 { x: b.x - a.x, y: b.y - a.y }];
    s.stroke = stroke.to_string();
    s.stroke_width = width;
    s
}

/// A ruler: a line from `a` to `b` and `label` centred 10 units above its midpoint.
pub fn ruler(a: Pt, b: Pt, label: &str, color: &str, size: f32) -> [ShapeSpec; 2] {
    let mid = midpoint(a, b);
    [line(a, b, color, 2.0), centred_text(label, mid.x, mid.y - 10.0, size, color)]
}

/// A translucent filled circle where a piece would end up.
pub fn ghost(c: Pt, radius: f32, color: &str) -> ShapeSpec {
    let mut s = ring(c, radius, color, 2.0, 0.6);
    s.fill = color.to_string();
    s
}

/// A sight line from `a` to a target base (centre `b`, radius `target_r`) with `label` beside the
/// target, level with its top.
pub fn los_line(a: Pt, b: Pt, target_r: f32, label: &str, color: &str, size: f32, board_w: f32) -> [ShapeSpec; 2] {
    [line(a, b, color, 2.0), text_beside(label, b, target_r, b.y - target_r, size, color, board_w)]
}

#[cfg(test)]
mod tests {
    use super::super::geom::pt;
    use super::*;

    #[test]
    fn colours_and_shapes() {
        assert_eq!(verdict_color(&Verdict::Warn("x".into())), WARN_COLOR);
        assert_eq!(verdict_reason(&Verdict::Allow), "");
        let r = range_ring(pt(10.0, 20.0), 60.0, "#000", 1.5, 0.6, 4.0);
        assert_eq!((r.w, r.h, r.stroke_dash, r.fill.as_str()), (120.0, 120.0, 4.0, ""));
        let [l, t] = ruler(pt(0.0, 0.0), pt(40.0, 30.0), "5.0\"", ALLOW_COLOR, 12.0);
        assert_eq!(l.points[1], Point2 { x: 40.0, y: 30.0 });
        assert_eq!((t.x, t.y, t.align, t.baseline), (20.0, 5.0, TextAlign::Center, TextBaseline::Middle));
        assert!(r.validate().is_ok() && l.validate().is_ok() && t.validate().is_ok());
        let g = ghost(pt(5.0, 5.0), 12.0, DENY_COLOR);
        assert_eq!((g.fill.as_str(), g.opacity), (DENY_COLOR, 0.6));
        let [_, label] = los_line(pt(0.0, 0.0), pt(540.0, 100.0), 12.0, "x", DENY_COLOR, 12.0, 600.0);
        assert_eq!((label.x, label.y, label.align), (524.0, 88.0, TextAlign::Right));
        // Leg labels: a vertical leg down the left edge puts them to the right of the ghost,
        // stacked around its centre; a horizontal leg along the top puts them below it.
        let v = labels_beside_leg(pt(60.0, 100.0), pt(60.0, 176.0), 12.0, &[("7.6\"", 12.0), ("stopped at A2", 11.0)], ALLOW_COLOR, (600.0, 400.0));
        assert_eq!((v[0].x, v[0].align, v[1].x), (78.0, TextAlign::Left, 78.0));
        assert!(v[0].y < 176.0 && v[1].y > 176.0 && (v[0].y + v[1].y) / 2.0 - 176.0 < 1.0);
        let hz = labels_beside_leg(pt(100.0, 50.0), pt(200.0, 50.0), 12.0, &[("x", 12.0)], ALLOW_COLOR, (600.0, 400.0));
        assert_eq!((hz[0].x, hz[0].y, hz[0].align), (200.0, 74.0, TextAlign::Center));
        // Ring labels: top when it fits, else bottom, else beside.
        let top = ring_label(pt(300.0, 200.0), 60.0, "6\"", 10.0, "#000", (600.0, 400.0));
        assert_eq!((top.x, top.y, top.baseline), (300.0, 138.0, TextBaseline::Bottom));
        let bottom = ring_label(pt(60.0, 100.0), 240.0, "range 24\"", 10.0, "#000", (600.0, 400.0));
        assert_eq!((bottom.x, bottom.y, bottom.baseline), (60.0, 342.0, TextBaseline::Top));
        let side = ring_label(pt(60.0, 200.0), 240.0, "range 24\"", 10.0, "#000", (600.0, 400.0));
        assert_eq!((side.x, side.align), (302.0, TextAlign::Left));
    }
}
