//! Terrain as obstacles. A ruleset adapts its own terrain rows by implementing `Obstacle` (a name,
//! a shape and the generic `core.*` properties, RULESET_GUIDE §3.12); the checks here never see
//! the ruleset's tables.
//!
//! Extension point: `Shape` has only axis-aligned rects (all Testbed uses). Polygons and circles
//! go here when a ruleset needs them; the checks below dispatch on the shape.

use super::geom::{circle_on_board, circles_overlap, segment_hits_rect, swept_circle_hits_rect, Pt, Rect};

/// The footprint of a piece of terrain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Rect(Rect),
}

impl Shape {
    /// Whether a circle of `radius` moved straight from `a` to `b` passes through the shape
    /// (touching is allowed).
    pub fn swept_circle_hits(&self, a: Pt, b: Pt, radius: f32) -> bool {
        match self {
            Shape::Rect(r) => swept_circle_hits_rect(a, b, radius, *r),
        }
    }

    /// Whether the segment `a`–`b` touches the shape (an end inside counts).
    pub fn segment_hits(&self, a: Pt, b: Pt) -> bool {
        match self {
            Shape::Rect(r) => segment_hits_rect(a, b, *r),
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

/// Anything a ruleset wants treated as terrain.
pub trait Obstacle {
    /// The name players see in reasons ("Path blocked by Wall").
    fn name(&self) -> &str;
    fn shape(&self) -> Shape;
    fn props(&self) -> TerrainProps;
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

/// The first (in slice order) movement-blocking obstacle that a base of `radius` would pass
/// through moving straight from `from` to `to`.
pub fn path_blocker<'a, O: Obstacle>(obstacles: &'a [O], from: Pt, to: Pt, radius: f32) -> Option<&'a O> {
    obstacles.iter().find(|o| o.props().blocks_movement && o.shape().swept_circle_hits(from, to, radius))
}

/// The first LOS-blocking obstacle the sight line `from`–`to` touches.
pub fn los_blocker<'a, O: Obstacle>(obstacles: &'a [O], from: Pt, to: Pt) -> Option<&'a O> {
    obstacles.iter().find(|o| o.props().blocks_los && o.shape().segment_hits(from, to))
}

/// Another base a moving piece must not end on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Base<'a> {
    pub name: &'a str,
    pub centre: Pt,
    pub radius: f32,
}

/// Why a move leg is blocked, with the name of what blocks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked<'a> {
    /// The swept path crosses movement-blocking terrain.
    Terrain(&'a str),
    /// The destination overlaps another base.
    Base(&'a str),
    /// The destination leaves the board.
    BoardEdge,
}

impl<'a> Blocked<'a> {
    /// The blocker's name; `board_edge` is the caller's wording for the edge ("the board edge").
    pub fn name(&self, board_edge: &'a str) -> &'a str {
        match self {
            Blocked::Terrain(n) | Blocked::Base(n) => n,
            Blocked::BoardEdge => board_edge,
        }
    }
}

/// One straight leg of a move: the swept path against movement-blocking terrain, then the
/// destination against other bases (`others` must not include the mover), then the board
/// (`w`×`h`, corner at 0, 0). The first failure wins, in that order.
pub fn check_leg<'a, O: Obstacle>(
    obstacles: &'a [O],
    others: &[Base<'a>],
    board: (f32, f32),
    from: Pt,
    to: Pt,
    radius: f32,
) -> Result<(), Blocked<'a>> {
    if let Some(o) = path_blocker(obstacles, from, to, radius) {
        return Err(Blocked::Terrain(o.name()));
    }
    if let Some(b) = others.iter().find(|b| circles_overlap(to, radius, b.centre, b.radius)) {
        return Err(Blocked::Base(b.name));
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
        let b = board();
        let others = [Base { name: "B1", centre: pt(400.0, 200.0), radius: 12.0 }];
        let leg = |from, to| check_leg(&b, &others, (600.0, 400.0), from, to, 12.0);
        assert_eq!(leg(pt(250.0, 200.0), pt(350.0, 200.0)), Err(Blocked::Terrain("Wall")));
        assert_eq!(leg(pt(350.0, 200.0), pt(380.0, 200.0)), Err(Blocked::Base("B1")));
        assert_eq!(leg(pt(350.0, 200.0), pt(376.0, 200.0)), Ok(())); // touching
        assert_eq!(leg(pt(60.0, 200.0), pt(5.0, 200.0)), Err(Blocked::BoardEdge));
        assert_eq!(Blocked::BoardEdge.name("the board edge"), "the board edge");
        assert_eq!(Blocked::Base("B1").name("the board edge"), "B1");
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
    }
}
