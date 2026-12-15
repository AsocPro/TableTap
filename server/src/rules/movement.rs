//! A movement allowance for one activation, in inches. The caller supplies the normal `limit`,
//! an optional `extended` limit (a rush, a charge) and the distance already `used` this
//! activation; `check` judges one proposed leg against the **total**, so a move may be split into
//! several legs as long as the total stays within the allowance.
//!
//! The allowance holds numbers only. What the bands mean (no attack after a rush, ...) and the
//! wording of reasons belong to the ruleset: `LegCheck::verdict` takes the reasons as closures.
//!
//! `clamp_move` is the drag-side companion: the farthest point towards a target that the
//! allowance, the terrain and the board permit, with why it stopped (Strict-style dragging).
//!
//! Extension point (not implemented: Testbed has no difficult terrain): difficult ground. A
//! ruleset that caps a move crossing difficult terrain (OPR: 6") builds the `Allowance` with
//! `limit`/`extended` lowered to the cap once a leg crosses it (`terrain::TerrainProps::difficult`),
//! or charges such legs at a multiple of their length before calling `check`.

use super::geom::{distance, pt, Pt};
use super::terrain::{first_contact, Obstacle};
use crate::engine::types::Verdict;

/// Slack for float sums, in inches (3.0" + 3.0" must equal a 6" limit).
pub const EPSILON: f32 = 1e-3;

/// The allowance for one activation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Allowance {
    /// The normal limit.
    pub limit: f32,
    /// A larger limit that is allowed with a consequence (Rush), if any.
    pub extended: Option<f32>,
    /// Already moved this activation.
    pub used: f32,
}

/// Where a total falls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    /// Within `limit`.
    Normal,
    /// Over `limit`, within `extended`.
    Extended,
    /// Over every limit.
    Over,
}

/// The judgement of one leg, with the numbers for reasons and labels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegCheck {
    pub leg: f32,
    pub used: f32,
    /// `used + leg`.
    pub total: f32,
    pub limit: f32,
    /// `extended`, or `limit` when there is none.
    pub max: f32,
    pub band: Band,
}

impl Allowance {
    pub fn new(limit: f32, extended: Option<f32>, used: f32) -> Allowance {
        Allowance { limit, extended, used }
    }

    /// The largest total allowed at all.
    pub fn max(&self) -> f32 {
        self.extended.unwrap_or(self.limit).max(self.limit)
    }

    /// What is left of the normal limit (never negative).
    pub fn remaining(&self) -> f32 {
        (self.limit - self.used).max(0.0)
    }

    /// What is left of the largest limit (never negative).
    pub fn remaining_max(&self) -> f32 {
        (self.max() - self.used).max(0.0)
    }

    /// Where a total falls.
    pub fn band(&self, total: f32) -> Band {
        if total <= self.limit + EPSILON {
            Band::Normal
        } else if total <= self.max() + EPSILON {
            Band::Extended
        } else {
            Band::Over
        }
    }

    /// Judges a leg of `leg` inches on top of what was used.
    pub fn check(&self, leg: f32) -> LegCheck {
        let total = self.used + leg;
        LegCheck { leg, used: self.used, total, limit: self.limit, max: self.max(), band: self.band(total) }
    }

    /// Judges several legs at once (the last one is the `leg` of the result).
    pub fn check_legs(&self, legs: &[f32]) -> LegCheck {
        let before: f32 = legs.iter().take(legs.len().saturating_sub(1)).sum();
        self.after(before).check(legs.last().copied().unwrap_or(0.0))
    }

    /// The allowance after moving `leg` more.
    pub fn after(&self, leg: f32) -> Allowance {
        Allowance { used: self.used + leg, ..*self }
    }
}

impl LegCheck {
    /// Whether the total is past the normal limit (the move counts as extended: a rush).
    pub fn past_limit(&self) -> bool {
        self.band != Band::Normal
    }

    /// Allow within `limit`; Warn with `extended_reason` within the extended limit; Deny with
    /// `over_reason` beyond it. The closures get the numbers.
    pub fn verdict(&self, extended_reason: impl FnOnce(&LegCheck) -> String, over_reason: impl FnOnce(&LegCheck) -> String) -> Verdict {
        match self.band {
            Band::Normal => Verdict::Allow,
            Band::Extended => Verdict::Warn(extended_reason(self)),
            Band::Over => Verdict::Deny(over_reason(self)),
        }
    }
}


// ---------------------------------------------------------------------------
// Clamping a drag
// ---------------------------------------------------------------------------

/// Why `clamp_move` stopped short of the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop<'a> {
    /// It didn't: the target is reachable.
    Reached,
    /// The remaining allowance ran out.
    Allowance,
    /// Just before this movement-blocking obstacle.
    Obstacle(&'a str),
    /// The base would leave the board.
    Edge,
}

/// The result of `clamp_move`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clamped<'a> {
    pub to: Pt,
    pub stop: Stop<'a>,
}

/// Board-unit slack kept from the board edge, so the clamped point passes `circle_on_board`.
const EDGE_SLACK: f32 = 1e-3;

/// The farthest point on the straight line from `from` towards `target` that a base of `radius`
/// can reach: (a) within `remaining` board units, (b) with a clear swept path (stopping just
/// before the first movement-blocking obstacle, found by bisection on the same swept test the
/// rules use, so the result always passes it), (c) with the base on the `board` (`w`×`h`).
/// Other bases count when the caller passes them as obstacles (`terrain::Base`): the base stops in
/// contact (touching, not overlapping), and `Stop::Obstacle` names the unit. Pure.
pub fn clamp_move<'a, O: Obstacle>(from: Pt, target: Pt, remaining: f32, radius: f32, obstacles: &'a [O], board: (f32, f32)) -> Clamped<'a> {
    let len = distance(from, target);
    if len <= 0.0 {
        return Clamped { to: from, stop: Stop::Reached };
    }
    let (ux, uy) = ((target.x - from.x) / len, (target.y - from.y) / len);
    let at = |t: f32| pt(from.x + ux * t, from.y + uy * t);
    let mut reach = len;
    let mut stop = Stop::Reached;
    let remaining = remaining.max(0.0);
    if remaining < reach {
        reach = remaining;
        stop = Stop::Allowance;
    }
    // Board: the largest t keeping the centre within [r, w - r] x [r, h - r] on both axes.
    let axis = |p: f32, u: f32, len: f32| -> f32 {
        let (lo, hi) = (radius, len - radius);
        if u > 0.0 {
            ((hi - p) / u).max(0.0)
        } else if u < 0.0 {
            ((lo - p) / u).max(0.0)
        } else {
            f32::INFINITY
        }
    };
    let edge = axis(from.x, ux, board.0).min(axis(from.y, uy, board.1));
    if edge < reach {
        reach = (edge - EDGE_SLACK).max(0.0);
        stop = Stop::Edge;
    }
    // Obstacles (terrain and bases): stop just before the nearest contact.
    if let Some(c) = first_contact(obstacles, from, at(reach), radius) {
        return Clamped { to: if c.clear > 0.0 { at(c.clear) } else { from }, stop: Stop::Obstacle(c.obstacle.name()) };
    }
    Clamped { to: if reach == len { target } else { at(reach) }, stop }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::geom::{circle_on_board, Rect};
    use crate::rules::terrain::{path_blocker, Base, Shape, Terrain, TerrainProps};

    fn rush(used: f32) -> Allowance {
        Allowance::new(6.0, Some(12.0), used)
    }

    #[test]
    fn bands() {
        assert_eq!(rush(0.0).check(6.0).band, Band::Normal);
        assert_eq!(rush(0.0).check(6.01).band, Band::Extended);
        assert_eq!(rush(0.0).check(12.0).band, Band::Extended);
        assert_eq!(rush(0.0).check(12.01).band, Band::Over);
        // No extended limit: anything over the limit is Over.
        assert_eq!(Allowance::new(6.0, None, 0.0).check(7.0).band, Band::Over);
        assert_eq!(Allowance::new(6.0, None, 0.0).max(), 6.0);
    }

    #[test]
    fn multi_leg_totals() {
        let a = rush(0.0);
        let first = a.check(3.0);
        assert_eq!((first.total, first.band), (3.0, Band::Normal));
        let a = a.after(3.0);
        assert_eq!((a.remaining(), a.remaining_max()), (3.0, 9.0));
        let second = a.check(3.0);
        assert_eq!((second.total, second.band), (6.0, Band::Normal));
        let a = a.after(3.0);
        assert_eq!(a.remaining(), 0.0);
        let third = a.check(3.0);
        assert_eq!((third.total, third.band), (9.0, Band::Extended));
        assert!(third.past_limit());
        let a = a.after(3.0);
        let fourth = a.check(4.0);
        assert_eq!((fourth.total, fourth.band), (13.0, Band::Over));
        assert_eq!(rush(0.0).check_legs(&[3.0, 3.0, 3.0]), third);
        // Float slack: 0.1 * 60 sums to slightly over 6 in f32.
        let legs = vec![0.1f32; 60];
        assert_eq!(rush(0.0).check_legs(&legs).band, Band::Normal);
        // Remaining never goes negative.
        assert_eq!(rush(14.0).remaining_max(), 0.0);
    }

    #[test]
    fn verdict_wording_from_caller() {
        let warn = |c: &LegCheck| format!("rush {:.1}", c.total);
        let deny = |c: &LegCheck| format!("Too far: {:.1} total (max {})", c.total, c.max);
        assert_eq!(rush(3.0).check(3.0).verdict(warn, deny), Verdict::Allow);
        assert_eq!(rush(6.0).check(3.0).verdict(warn, deny), Verdict::Warn("rush 9.0".to_string()));
        assert_eq!(rush(9.0).check(4.4).verdict(warn, deny), Verdict::Deny("Too far: 13.4 total (max 12)".to_string()));
    }

    fn wall() -> Vec<Terrain> {
        vec![
            Terrain { name: "Ruin".into(), shape: Shape::Rect(Rect::new(150.0, 60.0, 80.0, 60.0)), props: TerrainProps { blocks_los: true, ..Default::default() } },
            Terrain { name: "Wall".into(), shape: Shape::Rect(Rect::new(290.0, 120.0, 20.0, 160.0)), props: TerrainProps { blocks_movement: true, blocks_los: true, difficult: false } },
        ]
    }
    const BOARD: (f32, f32) = (600.0, 400.0);

    #[test]
    fn clamp_to_allowance_and_reached() {
        let w = wall();
        let c = clamp_move(pt(60.0, 200.0), pt(200.0, 200.0), 60.0, 12.0, &w, BOARD);
        assert_eq!(c, Clamped { to: pt(120.0, 200.0), stop: Stop::Allowance });
        let c = clamp_move(pt(60.0, 200.0), pt(100.0, 200.0), 60.0, 12.0, &w, BOARD);
        assert_eq!(c, Clamped { to: pt(100.0, 200.0), stop: Stop::Reached });
        // Ruins don't block movement.
        let c = clamp_move(pt(100.0, 90.0), pt(260.0, 90.0), 500.0, 12.0, &w, BOARD);
        assert_eq!(c.stop, Stop::Reached);
        // Zero allowance, zero-length drag.
        assert_eq!(clamp_move(pt(60.0, 200.0), pt(90.0, 200.0), 0.0, 12.0, &w, BOARD).to, pt(60.0, 200.0));
        assert_eq!(clamp_move(pt(60.0, 200.0), pt(60.0, 200.0), 10.0, 12.0, &w, BOARD).stop, Stop::Reached);
    }

    #[test]
    fn clamp_before_obstacle() {
        let w = wall();
        let c = clamp_move(pt(200.0, 200.0), pt(400.0, 200.0), 500.0, 12.0, &w, BOARD);
        assert_eq!(c.stop, Stop::Obstacle("Wall"));
        // Just before the wall face at x = 290 (base radius 12), and the path is clear.
        assert!((c.to.x - 278.0).abs() < 0.01 && c.to.y == 200.0, "{:?}", c.to);
        assert!(path_blocker(&w, pt(200.0, 200.0), c.to, 12.0).is_none());
        // The allowance runs out first: allowance wins.
        let c = clamp_move(pt(200.0, 200.0), pt(400.0, 200.0), 50.0, 12.0, &w, BOARD);
        assert_eq!(c, Clamped { to: pt(250.0, 200.0), stop: Stop::Allowance });
        // Already touching the wall and pushing into it: stays put.
        let c = clamp_move(pt(278.0, 200.0), pt(300.0, 200.0), 50.0, 12.0, &w, BOARD);
        assert_eq!(c, Clamped { to: pt(278.0, 200.0), stop: Stop::Obstacle("Wall") });
    }

    #[test]
    fn clamp_at_board_edge() {
        let w: Vec<Terrain> = vec![];
        let c = clamp_move(pt(60.0, 200.0), pt(0.0, 200.0), 500.0, 12.0, &w, BOARD);
        assert_eq!(c.stop, Stop::Edge);
        assert!((c.to.x - 12.0).abs() < 0.01 && circle_on_board(c.to, 12.0, BOARD.0, BOARD.1), "{:?}", c.to);
        // Diagonal: the nearer edge (top) stops it.
        let c = clamp_move(pt(60.0, 40.0), pt(160.0, 0.0), 500.0, 12.0, &w, BOARD);
        assert_eq!(c.stop, Stop::Edge);
        assert!(circle_on_board(c.to, 12.0, BOARD.0, BOARD.1) && (c.to.y - 12.0).abs() < 0.01, "{:?}", c.to);
    }

    #[test]
    fn clamp_at_units() {
        let terrain = wall();
        let a3 = Base { name: "A3", centre: pt(60.0, 300.0), radius: 12.0 };
        let b2 = Base { name: "B2", centre: pt(250.0, 200.0), radius: 12.0 };
        let mut obs: Vec<&dyn Obstacle> = terrain.iter().map(|t| t as &dyn Obstacle).collect();
        obs.push(&a3);
        obs.push(&b2);
        // Head on: stops in base contact (touching), named.
        let c = clamp_move(pt(60.0, 200.0), pt(60.0, 380.0), 500.0, 12.0, &obs, BOARD);
        assert_eq!(c.stop, Stop::Obstacle("A3"));
        assert!((c.to.y - 276.0).abs() < 0.01 && c.to.x == 60.0, "{:?}", c.to);
        assert!(path_blocker(&obs, pt(60.0, 200.0), c.to, 12.0).is_none());
        // Glancing pass clears.
        assert_eq!(clamp_move(pt(60.0, 200.0), pt(88.0, 310.0), 500.0, 12.0, &obs, BOARD).stop, Stop::Reached);
        // A unit in front of the wall: stops at the unit, not the wall.
        let c = clamp_move(pt(150.0, 200.0), pt(400.0, 200.0), 500.0, 12.0, &obs, BOARD);
        assert_eq!(c.stop, Stop::Obstacle("B2"));
        assert!((c.to.x - 226.0).abs() < 0.01, "{:?}", c.to);
        // Already touching and pushing in: stays put; pulling away: free.
        let c = clamp_move(pt(226.0, 200.0), pt(240.0, 200.0), 500.0, 12.0, &obs, BOARD);
        assert_eq!(c, Clamped { to: pt(226.0, 200.0), stop: Stop::Obstacle("B2") });
        assert_eq!(clamp_move(pt(226.0, 200.0), pt(200.0, 200.0), 500.0, 12.0, &obs, BOARD).stop, Stop::Reached);
    }
}
