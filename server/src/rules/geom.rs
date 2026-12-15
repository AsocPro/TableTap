//! Plane geometry in board units: points, axis-aligned rects, distances, segment and swept-circle
//! tests, base overlap and board bounds. Everything is a pure function of plain numbers.

/// A point in board units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
}

pub const fn pt(x: f32, y: f32) -> Pt {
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
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn max_x(&self) -> f32 {
        self.x + self.w
    }
    pub fn max_y(&self) -> f32 {
        self.y + self.h
    }
    pub fn centre(&self) -> Pt {
        pt(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn corners(&self) -> [Pt; 4] {
        [pt(self.x, self.y), pt(self.max_x(), self.y), pt(self.max_x(), self.max_y()), pt(self.x, self.max_y())]
    }
    /// Whether `p` is inside or on the edge.
    pub fn contains(&self, p: Pt) -> bool {
        p.x >= self.x && p.x <= self.max_x() && p.y >= self.y && p.y <= self.max_y()
    }
}

pub fn distance(a: Pt, b: Pt) -> f32 {
    ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
}

pub fn midpoint(a: Pt, b: Pt) -> Pt {
    pt((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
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

/// Edge-to-edge distance between two circular bases (0 when they touch or overlap).
pub fn base_gap(a: Pt, ra: f32, b: Pt, rb: f32) -> f32 {
    (distance(a, b) - ra - rb).max(0.0)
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

#[cfg(test)]
mod tests {
    use super::*;

    const WALL: Rect = Rect::new(290.0, 120.0, 20.0, 160.0);

    #[test]
    fn distances() {
        assert_eq!(distance(pt(0.0, 0.0), pt(3.0, 4.0)), 5.0);
        assert_eq!(midpoint(pt(0.0, 0.0), pt(10.0, 4.0)), pt(5.0, 2.0));
        assert_eq!(point_segment_distance(pt(5.0, 5.0), pt(0.0, 0.0), pt(10.0, 0.0)), 5.0);
        // Beyond an end: distance to that end.
        assert_eq!(point_segment_distance(pt(13.0, 4.0), pt(0.0, 0.0), pt(10.0, 0.0)), 5.0);
        // Degenerate segment.
        assert_eq!(point_segment_distance(pt(3.0, 4.0), pt(0.0, 0.0), pt(0.0, 0.0)), 5.0);
        assert_eq!(point_rect_distance(pt(300.0, 200.0), WALL), 0.0);
        assert_eq!(point_rect_distance(pt(280.0, 200.0), WALL), 10.0);
        assert_eq!(point_rect_distance(pt(287.0, 116.0), WALL), 5.0); // corner
        assert_eq!(base_gap(pt(0.0, 0.0), 12.0, pt(30.0, 0.0), 12.0), 6.0);
        assert_eq!(base_gap(pt(0.0, 0.0), 12.0, pt(20.0, 0.0), 12.0), 0.0);
    }

    #[test]
    fn swept_path_through_thin_wall_is_blocked() {
        // Both ends are clear of the wall; only the path crosses it.
        assert!(swept_circle_hits_rect(pt(250.0, 200.0), pt(350.0, 200.0), 12.0, WALL));
        assert!(!swept_circle_hits_rect(pt(250.0, 50.0), pt(350.0, 50.0), 12.0, WALL));
        // Passing just above the wall: the centre clears it but the base does not.
        assert!(swept_circle_hits_rect(pt(250.0, 110.0), pt(350.0, 110.0), 12.0, WALL));
        assert!(!swept_circle_hits_rect(pt(250.0, 100.0), pt(350.0, 100.0), 12.0, WALL));
        // Touching exactly is allowed.
        assert!(!swept_circle_hits_rect(pt(278.0, 150.0), pt(278.0, 250.0), 12.0, WALL));
        // A diagonal that clips only the corner.
        assert!(swept_circle_hits_rect(pt(270.0, 105.0), pt(330.0, 115.0), 12.0, WALL));
    }

    #[test]
    fn los_segment() {
        assert!(segment_hits_rect(pt(60.0, 200.0), pt(540.0, 200.0), WALL));
        assert!(!segment_hits_rect(pt(60.0, 100.0), pt(540.0, 100.0), WALL));
        assert!(segment_hits_rect(pt(300.0, 200.0), pt(300.0, 201.0), WALL)); // inside
        assert!(!segment_hits_rect(pt(280.0, 0.0), pt(280.0, 400.0), WALL)); // parallel, outside
        assert!(segment_hits_rect(pt(290.0, 0.0), pt(290.0, 400.0), WALL)); // along an edge
        assert!(!segment_hits_rect(pt(250.0, 100.0), pt(280.0, 119.0), WALL)); // stops short
    }

    #[test]
    fn overlap_and_board() {
        assert!(circles_overlap(pt(0.0, 0.0), 12.0, pt(23.0, 0.0), 12.0));
        assert!(!circles_overlap(pt(0.0, 0.0), 12.0, pt(24.0, 0.0), 12.0)); // touching
        assert!(circle_on_board(pt(12.0, 12.0), 12.0, 600.0, 400.0));
        assert!(!circle_on_board(pt(5.0, 200.0), 12.0, 600.0, 400.0));
        assert_eq!(clamp_circle_to_board(pt(5.0, 399.0), 12.0, 600.0, 400.0), pt(12.0, 388.0));
        assert_eq!(clamp_circle_to_board(pt(5.0, 5.0), 30.0, 50.0, 400.0), pt(25.0, 30.0));
        assert_eq!(clamp_to_board(pt(-3.0, 401.0), 600.0, 400.0), pt(0.0, 400.0));
        assert!(WALL.contains(pt(290.0, 280.0)) && !WALL.contains(pt(289.9, 200.0)));
    }
}
