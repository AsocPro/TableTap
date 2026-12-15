//! Pure rule helpers: measurement, path and line-of-sight checks against axis-aligned rects,
//! base overlap, and alternating-activation turn order. No `ctx`, no tables: every signature
//! uses plain numbers or the small types below, so these can move to a shared rules kit
//! (RULESET_GUIDE §6) once a second ruleset needs them.

/// A point in board units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
}

pub fn pt(x: f32, y: f32) -> Pt {
    Pt { x, y }
}

/// An axis-aligned rectangle in board units; (`x`, `y`) is the top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn max_x(&self) -> f32 {
        self.x + self.w
    }
    fn max_y(&self) -> f32 {
        self.y + self.h
    }
    fn corners(&self) -> [Pt; 4] {
        [pt(self.x, self.y), pt(self.max_x(), self.y), pt(self.max_x(), self.max_y()), pt(self.x, self.max_y())]
    }
}

// ---------------------------------------------------------------------------
// Units of measure
// ---------------------------------------------------------------------------

/// Board units → inches, with `scale` board units per inch.
pub fn to_inches(board_units: f32, scale: f32) -> f32 {
    board_units / scale
}

/// Inches → board units.
pub fn to_board(inches: f32, scale: f32) -> f32 {
    inches * scale
}

/// A length as players see it: one decimal and an inch mark (`7.2"`).
pub fn fmt_inches(inches: f32) -> String {
    format!("{:.1}\"", inches)
}

/// A setting as players see it: no decimals when whole (`6"`), else one (`6.5"`).
pub fn fmt_limit(inches: f32) -> String {
    if inches.fract() == 0.0 {
        format!("{}\"", inches as i64)
    } else {
        fmt_inches(inches)
    }
}

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

pub fn distance(a: Pt, b: Pt) -> f32 {
    ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
}

/// Distance from `p` to the segment `a`–`b`.
pub fn point_segment_distance(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / len_sq).clamp(0.0, 1.0) } else { 0.0 };
    distance(p, pt(a.x + t * dx, a.y + t * dy))
}

/// Distance from `p` to the rectangle (0 inside it).
pub fn point_rect_distance(p: Pt, r: Rect) -> f32 {
    let dx = (r.x - p.x).max(0.0).max(p.x - r.max_x());
    let dy = (r.y - p.y).max(0.0).max(p.y - r.max_y());
    (dx * dx + dy * dy).sqrt()
}

/// Whether the segment `a`–`b` touches the rectangle (Liang–Barsky clipping; a segment that
/// starts or ends inside counts).
pub fn segment_hits_rect(a: Pt, b: Pt, r: Rect) -> bool {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let mut t0: f32 = 0.0;
    let mut t1: f32 = 1.0;
    for (p, q) in [(-dx, a.x - r.x), (dx, r.max_x() - a.x), (-dy, a.y - r.y), (dy, r.max_y() - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return false; // parallel to this edge and outside it
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

/// Shortest distance between the segment `a`–`b` and the rectangle (0 if they touch). Exact:
/// for a segment and a convex polygon that do not intersect, the closest pair involves an
/// endpoint of the segment or a corner of the polygon.
pub fn segment_rect_distance(a: Pt, b: Pt, r: Rect) -> f32 {
    if segment_hits_rect(a, b, r) {
        return 0.0;
    }
    let ends = point_rect_distance(a, r).min(point_rect_distance(b, r));
    r.corners().iter().map(|&c| point_segment_distance(c, a, b)).fold(ends, f32::min)
}

/// Whether a circle of `radius` moved in a straight line from `a` to `b` passes through the
/// rectangle at any point (the swept path, so a fast move cannot tunnel through a thin wall).
/// Touching the edge is allowed.
pub fn swept_circle_hits_rect(a: Pt, b: Pt, radius: f32, r: Rect) -> bool {
    segment_rect_distance(a, b, r) < radius
}

/// Whether two circles overlap (touching is allowed).
pub fn circles_overlap(a: Pt, ra: f32, b: Pt, rb: f32) -> bool {
    distance(a, b) < ra + rb
}

/// Whether a circle lies entirely within a `w`×`h` board whose corner is (0, 0).
pub fn circle_on_board(c: Pt, radius: f32, w: f32, h: f32) -> bool {
    c.x - radius >= 0.0 && c.y - radius >= 0.0 && c.x + radius <= w && c.y + radius <= h
}

/// The nearest centre that keeps the circle on the board (the centre of the board on an axis
/// shorter than the circle).
pub fn clamp_circle_to_board(c: Pt, radius: f32, w: f32, h: f32) -> Pt {
    let axis = |v: f32, len: f32| if 2.0 * radius > len { len / 2.0 } else { v.clamp(radius, len - radius) };
    pt(axis(c.x, w), axis(c.y, h))
}

/// Clamps a point onto the board.
pub fn clamp_to_board(p: Pt, w: f32, h: f32) -> Pt {
    pt(p.x.clamp(0.0, w.max(0.0)), p.y.clamp(0.0, h.max(0.0)))
}

// ---------------------------------------------------------------------------
// Turn order (alternating activations)
// ---------------------------------------------------------------------------

/// What happens after the seat `current` finishes an activation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnAdvance {
    /// The turn passes to this seat.
    Pass(usize),
    /// The same seat acts again (the others have nothing left to activate).
    Stay,
    /// Nothing is left unactivated: start a new round.
    NewRound,
}

/// Alternating activations. `unactivated[s]` is how many units seat `s` can still activate.
/// The next seat in order (wrapping) with something left gets the turn; else `current` keeps it
/// if it has something left; else a new round starts.
pub fn advance_turn(current: usize, unactivated: &[u32]) -> TurnAdvance {
    let n = unactivated.len();
    for step in 1..n {
        let seat = (current + step) % n;
        if unactivated[seat] > 0 {
            return TurnAdvance::Pass(seat);
        }
    }
    if unactivated.get(current).copied().unwrap_or(0) > 0 {
        TurnAdvance::Stay
    } else {
        TurnAdvance::NewRound
    }
}

/// The seat that opens a round: the first seat with any units (`units[s]`), or 0 if none has.
pub fn opening_seat(units: &[u32]) -> usize {
    units.iter().position(|&n| n > 0).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WALL: Rect = Rect { x: 290.0, y: 120.0, w: 20.0, h: 160.0 };

    #[test]
    fn swept_path_through_thin_wall_is_blocked() {
        // Both ends are clear of the wall; only the path crosses it.
        assert!(swept_circle_hits_rect(pt(250.0, 200.0), pt(350.0, 200.0), 12.0, WALL));
        assert!(!swept_circle_hits_rect(pt(250.0, 50.0), pt(350.0, 50.0), 12.0, WALL));
        // Passing just above the wall: the centre clears it but the base does not.
        assert!(swept_circle_hits_rect(pt(250.0, 110.0), pt(350.0, 110.0), 12.0, WALL));
        assert!(!swept_circle_hits_rect(pt(250.0, 100.0), pt(350.0, 100.0), 12.0, WALL));
    }

    #[test]
    fn los_segment() {
        assert!(segment_hits_rect(pt(60.0, 200.0), pt(540.0, 200.0), WALL));
        assert!(!segment_hits_rect(pt(60.0, 100.0), pt(540.0, 100.0), WALL));
        assert!(segment_hits_rect(pt(300.0, 200.0), pt(300.0, 201.0), WALL)); // inside
        assert!(!segment_hits_rect(pt(280.0, 0.0), pt(280.0, 400.0), WALL)); // parallel, outside
    }

    #[test]
    fn turns() {
        assert_eq!(advance_turn(0, &[2, 3]), TurnAdvance::Pass(1));
        assert_eq!(advance_turn(1, &[0, 2]), TurnAdvance::Stay);
        assert_eq!(advance_turn(0, &[2, 0]), TurnAdvance::Stay); // solo player
        assert_eq!(advance_turn(0, &[0, 0]), TurnAdvance::NewRound);
        assert_eq!(opening_seat(&[0, 3]), 1);
    }

    #[test]
    fn inches() {
        assert_eq!(fmt_inches(to_inches(72.0, 10.0)), "7.2\"");
        assert_eq!(fmt_limit(12.0), "12\"");
        assert_eq!(fmt_limit(6.5), "6.5\"");
    }

    #[test]
    fn board() {
        assert!(circle_on_board(pt(12.0, 12.0), 12.0, 600.0, 400.0));
        assert!(!circle_on_board(pt(5.0, 200.0), 12.0, 600.0, 400.0));
        assert_eq!(clamp_circle_to_board(pt(5.0, 399.0), 12.0, 600.0, 400.0), pt(12.0, 388.0));
    }
}
