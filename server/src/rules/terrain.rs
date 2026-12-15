//! Obstacles: terrain and other bases. A ruleset adapts its own rows by implementing `Obstacle`
//! (a name, a shape and the generic `core.*` properties, RULESET_GUIDE §3.12), or uses the plain
//! `Terrain` / `Base` values; the checks here never see the ruleset's tables. Mixed kinds go in
//! one slice of `&dyn Obstacle` (`Obstacle` is implemented for references).
//!
//! Extension point: `Shape` has axis-aligned rects (terrain) and circles (bases). Polygons go
//! here when a ruleset needs them; the checks below dispatch on the shape.

use super::geom::{circle_on_board, distance, point_rect_distance, point_segment_distance, segment_hits_rect, swept_circle_hits_rect, Pt, Rect};

/// The footprint of an obstacle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Rect(Rect),
    /// A round base: centre and radius.
    Circle { c: Pt, r: f32 },
}

impl Shape {
    /// Whether a circle of `radius` moved straight from `a` to `b` passes through the shape.
    /// Touching is allowed: for a circle, blocked when the centre comes closer than the sum of the
    /// radii.
    pub fn swept_circle_hits(&self, a: Pt, b: Pt, radius: f32) -> bool {
        match self {
            Shape::Rect(r) => swept_circle_hits_rect(a, b, radius, *r),
            Shape::Circle { c, r } => point_segment_distance(*c, a, b) < radius + r,
        }
    }

    /// Whether a circle of `radius` at `p` overlaps the shape (touching is allowed).
    pub fn circle_overlaps(&self, p: Pt, radius: f32) -> bool {
        match self {
            Shape::Rect(r) => point_rect_distance(p, *r) < radius,
            Shape::Circle { c, r } => distance(p, *c) < radius + r,
        }
    }

    /// Whether the segment `a`–`b` touches the shape (an end inside counts).
    pub fn segment_hits(&self, a: Pt, b: Pt) -> bool {
        match self {
            Shape::Rect(r) => segment_hits_rect(a, b, *r),
            Shape::Circle { c, r } => point_segment_distance(*c, a, b) <= *r,
        }
    }
}

/// The generic terrain properties, named after the `core.*` asset properties.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TerrainProps {
    /// `core.blocks_movement`: no base may pass through it.
    pub blocks_movement: bool,
    /// `core.blocks_los`: no line of sight through it.
    pub blocks_los: bool,
    /// `core.difficult`: movement through it is restricted (how is the ruleset's choice; see
    /// `movement`'s extension point).
    pub difficult: bool,
}

/// Anything a ruleset wants treated as an obstacle.
pub trait Obstacle {
    /// The name players see in reasons ("Path blocked by Wall", "stopped at B2").
    fn name(&self) -> &str;
    fn shape(&self) -> Shape;
    fn props(&self) -> TerrainProps;
}

impl<T: Obstacle + ?Sized> Obstacle for &T {
    fn name(&self) -> &str {
        (**self).name()
    }
    fn shape(&self) -> Shape {
        (**self).shape()
    }
    fn props(&self) -> TerrainProps {
        (**self).props()
    }
}

/// A plain obstacle, for rulesets (and tests) that prefer to convert their rows into values.
#[derive(Clone, Debug, PartialEq)]
pub struct Terrain {
    pub name: String,
    pub shape: Shape,
    pub props: TerrainProps,
}

impl Obstacle for Terrain {
    fn name(&self) -> &str {
        &self.name
    }
    fn shape(&self) -> Shape {
        self.shape
    }
    fn props(&self) -> TerrainProps {
        self.props
    }
}

/// Another piece's round base as an obstacle: blocks movement, not line of sight (a ruleset that
/// wants bases to block LOS writes its own `Obstacle`). The caller leaves the mover out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Base<'a> {
    pub name: &'a str,
    pub centre: Pt,
    pub radius: f32,
}

impl Obstacle for Base<'_> {
    fn name(&self) -> &str {
        self.name
    }
    fn shape(&self) -> Shape {
        Shape::Circle { c: self.centre, r: self.radius }
    }
    fn props(&self) -> TerrainProps {
        TerrainProps { blocks_movement: true, blocks_los: false, difficult: false }
    }
}

/// Where a moving base first meets a movement-blocking obstacle.
#[derive(Debug)]
pub struct Contact<'a, O> {
    /// Length (board units) of the clear part of the path from `from`; the base can stop there.
    pub clear: f32,
    pub obstacle: &'a O,
}

/// Bisection steps when searching the contact point (2^-30 of the leg: far below a board unit).
const CONTACT_STEPS: u32 = 30;

/// The **nearest** movement-blocking obstacle a base of `radius` meets moving straight from `from`
/// to `to`, and how far it gets before touching it (bisection on the swept test, so a point at
/// `clear` always passes it). An obstacle the base already overlaps at `from` (left over from an
/// unchecked move) only blocks if the destination overlaps it too, so a base can always move out.
pub fn first_contact<'a, O: Obstacle>(obstacles: &'a [O], from: Pt, to: Pt, radius: f32) -> Option<Contact<'a, O>> {
    let len = distance(from, to);
    let (stuck, free): (Vec<&O>, Vec<&O>) =
        obstacles.iter().filter(|o| o.props().blocks_movement).partition(|o| o.shape().circle_overlaps(from, radius));
    let at = |t: f32| if len > 0.0 { Pt { x: from.x + (to.x - from.x) * t / len, y: from.y + (to.y - from.y) * t / len } } else { from };
    let hit = |t: f32| free.iter().copied().find(|o| o.shape().swept_circle_hits(from, at(t), radius));
    if let Some(mut nearest) = hit(len) {
        let (mut lo, mut hi) = (0.0f32, len);
        for _ in 0..CONTACT_STEPS {
            if hi - lo <= 1e-4 {
                break;
            }
            let mid = (lo + hi) / 2.0;
            match hit(mid) {
                Some(o) => {
                    hi = mid;
                    nearest = o;
                }
                None => lo = mid,
            }
        }
        return Some(Contact { clear: lo, obstacle: nearest });
    }
    stuck.into_iter().find(|o| o.shape().circle_overlaps(to, radius)).map(|o| Contact { clear: 0.0, obstacle: o })
}

/// The nearest movement-blocking obstacle along the swept path from `from` to `to`.
pub fn path_blocker<'a, O: Obstacle>(obstacles: &'a [O], from: Pt, to: Pt, radius: f32) -> Option<&'a O> {
    first_contact(obstacles, from, to, radius).map(|c| c.obstacle)
}

/// The first LOS-blocking obstacle the sight line `from`–`to` touches.
pub fn los_blocker<'a, O: Obstacle>(obstacles: &'a [O], from: Pt, to: Pt) -> Option<&'a O> {
    obstacles.iter().find(|o| o.props().blocks_los && o.shape().segment_hits(from, to))
}

/// Why a move leg is blocked, with the name of what blocks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked<'a> {
    /// The swept path (destination included) meets a movement-blocking obstacle: terrain or a base.
    Obstacle(&'a str),
    /// The destination leaves the board.
    BoardEdge,
}

impl<'a> Blocked<'a> {
    /// The blocker's name; `board_edge` is the caller's wording for the edge ("the board edge").
    pub fn name(&self, board_edge: &'a str) -> &'a str {
        match self {
            Blocked::Obstacle(n) => n,
            Blocked::BoardEdge => board_edge,
        }
    }
}

/// One straight leg of a move: the swept path against every movement-blocking obstacle (terrain
/// and other bases; the nearest one is named; a base ending on another base is caught because the
/// path includes the destination), then the board (`w`×`h`, corner at 0, 0).
pub fn check_leg<'a, O: Obstacle>(obstacles: &'a [O], board: (f32, f32), from: Pt, to: Pt, radius: f32) -> Result<(), Blocked<'a>> {
    if let Some(o) = path_blocker(obstacles, from, to, radius) {
        return Err(Blocked::Obstacle(o.name()));
    }
    if !circle_on_board(to, radius, board.0, board.1) {
        return Err(Blocked::BoardEdge);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::geom::pt;
    use super::*;

    fn t(name: &str, r: Rect, blocks_movement: bool, blocks_los: bool) -> Terrain {
        Terrain { name: name.to_string(), shape: Shape::Rect(r), props: TerrainProps { blocks_movement, blocks_los, difficult: false } }
    }

    fn board() -> Vec<Terrain> {
        vec![
            t("Wall", Rect::new(290.0, 120.0, 20.0, 160.0), true, true),
            t("Ruin", Rect::new(150.0, 60.0, 80.0, 60.0), false, true),
            t("Crates", Rect::new(150.0, 280.0, 50.0, 40.0), true, false),
        ]
    }

    #[test]
    fn blockers_by_property() {
        let b = board();
        assert_eq!(path_blocker(&b, pt(250.0, 200.0), pt(350.0, 200.0), 12.0).map(|o| o.name()), Some("Wall"));
        // Ruins don't block movement.
        assert_eq!(path_blocker(&b, pt(100.0, 90.0), pt(260.0, 90.0), 12.0), None);
        // ...but do block LOS; crates don't.
        assert_eq!(los_blocker(&b, pt(100.0, 90.0), pt(260.0, 90.0)).map(|o| o.name()), Some("Ruin"));
        assert_eq!(los_blocker(&b, pt(100.0, 300.0), pt(260.0, 300.0)), None);
        assert_eq!(path_blocker(&b, pt(100.0, 300.0), pt(260.0, 300.0), 12.0).map(|o| o.name()), Some("Crates"));
    }

    #[test]
    fn leg_checks_in_order() {
        let terrain = board();
        let b1 = Base { name: "B1", centre: pt(400.0, 200.0), radius: 12.0 };
        let mut obs: Vec<&dyn Obstacle> = terrain.iter().map(|t| t as &dyn Obstacle).collect();
        obs.push(&b1);
        let leg = |from, to| check_leg(&obs, (600.0, 400.0), from, to, 12.0);
        assert_eq!(leg(pt(250.0, 200.0), pt(350.0, 200.0)), Err(Blocked::Obstacle("Wall")));
        assert_eq!(leg(pt(350.0, 200.0), pt(380.0, 200.0)), Err(Blocked::Obstacle("B1"))); // ends on B1
        assert_eq!(leg(pt(350.0, 200.0), pt(376.0, 200.0)), Ok(())); // touching
        assert_eq!(leg(pt(350.0, 200.0), pt(450.0, 200.0)), Err(Blocked::Obstacle("B1"))); // through B1
        assert_eq!(leg(pt(60.0, 200.0), pt(5.0, 200.0)), Err(Blocked::BoardEdge));
        assert_eq!(Blocked::BoardEdge.name("the board edge"), "the board edge");
        assert_eq!(Blocked::Obstacle("B1").name("the board edge"), "B1");
        // Bases don't block LOS.
        assert!(los_blocker(&obs, pt(330.0, 100.0), pt(470.0, 200.0)).is_none());
    }

    #[test]
    fn nearest_blocker_is_named() {
        // A unit in front of the wall: the unit is met first, whatever the slice order.
        let terrain = board();
        let b2 = Base { name: "B2", centre: pt(250.0, 200.0), radius: 12.0 };
        let mut obs: Vec<&dyn Obstacle> = terrain.iter().map(|t| t as &dyn Obstacle).collect();
        obs.push(&b2);
        let c = first_contact(&obs, pt(150.0, 200.0), pt(400.0, 200.0), 12.0).unwrap();
        assert_eq!(c.obstacle.name(), "B2");
        assert!((c.clear - 76.0).abs() < 0.01, "{}", c.clear); // centres 24 apart at x = 226
    }

    #[test]
    fn circles_head_on_glancing_and_touching() {
        let a3 = [Base { name: "A3", centre: pt(60.0, 300.0), radius: 12.0 }];
        // Head on: stops in base contact.
        let c = first_contact(&a3, pt(60.0, 200.0), pt(60.0, 380.0), 12.0).unwrap();
        assert!((c.clear - 76.0).abs() < 0.01);
        // Glancing: closest approach 24.7 > 24 clears; 23.0 doesn't.
        assert!(path_blocker(&a3, pt(60.0, 200.0), pt(88.0, 310.0), 12.0).is_none());
        assert!(path_blocker(&a3, pt(60.0, 200.0), pt(86.0, 310.0), 12.0).is_some());
        // Already touching: moving away or along is fine, moving in is blocked at once.
        assert!(path_blocker(&a3, pt(60.0, 276.0), pt(60.0, 200.0), 12.0).is_none());
        let c = first_contact(&a3, pt(60.0, 276.0), pt(60.0, 290.0), 12.0).unwrap();
        assert!(c.clear < 0.001);
        // Overlapping at the start (an unchecked move): can move out, can't stay overlapping.
        assert!(path_blocker(&a3, pt(60.0, 290.0), pt(60.0, 200.0), 12.0).is_none());
        assert!(path_blocker(&a3, pt(60.0, 290.0), pt(65.0, 290.0), 12.0).is_some());
    }

    #[test]
    fn two_legs_around_a_corner() {
        // Straight through the wall is blocked; two legs around its top end are each clear (the
        // Testbed server check uses the same points).
        let b = board();
        let (a, corner, end) = (pt(265.0, 150.0), pt(270.0, 100.0), pt(330.0, 100.0));
        assert!(path_blocker(&b, a, end, 12.0).is_some());
        assert!(path_blocker(&b, a, corner, 12.0).is_none());
        assert!(path_blocker(&b, corner, end, 12.0).is_none());
        // Same around a unit.
        let a3 = [Base { name: "A3", centre: pt(60.0, 300.0), radius: 12.0 }];
        assert!(path_blocker(&a3, pt(60.0, 200.0), pt(60.0, 350.0), 12.0).is_some());
        assert!(path_blocker(&a3, pt(60.0, 200.0), pt(95.0, 300.0), 12.0).is_none());
        assert!(path_blocker(&a3, pt(95.0, 300.0), pt(60.0, 350.0), 12.0).is_none());
    }
}
