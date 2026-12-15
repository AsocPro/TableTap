//! Rules R1–R10 (docs/rulesets/TESTBED.md, "Rules"). `verdict` is a pure function of a loaded
//! `World` and a parsed `Act`; `Ruleset::judge`, the drag preview and the attack LOS preview all
//! call it, so what a player sees while dragging is what the gate decides on drop.

use serde::{Deserialize, Serialize};
use spacetimedb::{Identity, ReducerContext};

use super::tables::*;
use super::{ATTACK_ACTION, END_ACTION, MOVE_ACTION, RUSH_ACTION, SCALE};
use crate::engine::tables::Game;
use crate::engine::types::{Proposal, Verdict};
use crate::rules::terrain::{check_leg, los_blocker, Base, Obstacle, Shape, TerrainProps};
use crate::rules::movement::{Allowance, Band, LegCheck, EPSILON};
use crate::rules::{fmt_inches, fmt_limit, pt, Pt, Rect};

/// `testbed.move` args.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MoveArgs {
    pub unit: u64,
    pub from_x: f32,
    pub from_y: f32,
    pub to_x: f32,
    pub to_y: f32,
    /// The unit's `moved_in` when proposed. A replay is stale if it changed (the unit moved and
    /// came back), so an old approval cannot push the total past what was approved.
    #[serde(default)]
    pub used_in: f32,
}

/// `testbed.attack` args.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttackArgs {
    pub attacker: u64,
    pub target: u64,
}

/// `testbed.rush` args: what pressing the Rush button does (`on`: declare, `!on`: cancel).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RushArgs {
    pub on: bool,
}

/// The state the rules read, loaded once per judgement.
pub struct World {
    pub settings: TestbedSettings,
    pub turn: TestbedTurn,
    pub units: Vec<TestbedUnit>,
    pub terrain: Vec<TestbedTerrain>,
    pub board_w: f32,
    pub board_h: f32,
}

/// The default settings (TESTBED.md "State").
pub fn default_settings(game_id: u64) -> TestbedSettings {
    TestbedSettings { game_id, move_in: 6.0, range_in: 24.0, quality: 4, attacks: 2, wounds: 3 }
}

impl World {
    pub fn load(ctx: &ReducerContext, game: &Game) -> World {
        let settings = ctx.db.testbed_settings().game_id().find(game.id).unwrap_or_else(|| default_settings(game.id));
        let turn = ctx
            .db
            .testbed_turn()
            .game_id()
            .find(game.id)
            .unwrap_or(TestbedTurn { game_id: game.id, round: 1, active_seat: 0, active_unit: None, rush_declared: false });
        let mut units: Vec<TestbedUnit> = ctx.db.testbed_unit().game_id().filter(&game.id).collect();
        units.sort_by_key(|u| u.id);
        let mut terrain: Vec<TestbedTerrain> = ctx.db.testbed_terrain().game_id().filter(&game.id).collect();
        terrain.sort_by_key(|t| t.id);
        World { settings, turn, units, terrain, board_w: game.board_w, board_h: game.board_h }
    }

    pub fn unit(&self, id: u64) -> Option<&TestbedUnit> {
        self.units.iter().find(|u| u.id == id)
    }

    fn unit_name(&self, id: u64) -> String {
        self.unit(id).map_or_else(|| format!("unit {}", id), |u| u.name.clone())
    }
}

pub fn centre(u: &TestbedUnit) -> Pt {
    pt(u.x, u.y)
}

/// Testbed terrain rows as library obstacles (axis-aligned rects with the `core.*` columns).
impl Obstacle for TestbedTerrain {
    fn name(&self) -> &str {
        &self.name
    }
    fn shape(&self) -> Shape {
        Shape::Rect(Rect::new(self.x, self.y, self.w, self.h))
    }
    fn props(&self) -> TerrainProps {
        TerrainProps { blocks_movement: self.blocks_movement, blocks_los: self.blocks_los, difficult: false }
    }
}

/// A move's length in inches from the unit's current centre.
pub fn move_inches(u: &TestbedUnit, to: Pt) -> f32 {
    SCALE.inches_between(centre(u), to)
}

/// Whether a declared rush applies to `u`: it is the active unit, or no activation is in
/// progress (the declaration waits for the next unit the seat moves).
pub fn rush_declared(w: &World, u: &TestbedUnit) -> bool {
    w.turn.rush_declared && w.turn.active_unit.map_or(true, |id| id == u.id)
}

/// The unit's allowance this activation (R4/R5), minus what it already moved: with a declared
/// rush, 2×`move_in` and nothing more; otherwise `move_in`, extendable to 2×`move_in` as an
/// undeclared rush (R4's Warn).
pub fn allowance(w: &World, u: &TestbedUnit) -> Allowance {
    let m = w.settings.move_in;
    if rush_declared(w, u) {
        Allowance::new(2.0 * m, None, u.moved_in)
    } else {
        Allowance::new(m, Some(2.0 * m), u.moved_in)
    }
}

/// Whether a total counts as rushed (past `move_in`, whatever was declared).
pub fn past_move(w: &World, total: f32) -> bool {
    total > w.settings.move_in + EPSILON
}

/// The ruler label and the leg part of summaries: `3.0" (total 6.0" / 6")`.
pub fn leg_label(c: &LegCheck) -> String {
    format!("{} (total {} / {})", fmt_inches(c.leg), fmt_inches(c.total), fmt_limit(c.limit))
}

/// Every unit's base except the mover's, both seats: units block movement like walls (R6),
/// not line of sight.
pub fn other_bases(w: &World, mover: u64) -> Vec<Base<'_>> {
    w.units.iter().filter(|o| o.id != mover).map(|o| Base { name: &o.name, centre: centre(o), radius: o.radius }).collect()
}

/// Terrain and other units in one slice, for `check_leg` and `clamp_move`.
pub fn movement_obstacles<'a>(terrain: &'a [TestbedTerrain], bases: &'a [Base<'a>]) -> Vec<&'a dyn Obstacle> {
    terrain.iter().map(|t| t as &dyn Obstacle).chain(bases.iter().map(|b| b as &dyn Obstacle)).collect()
}

/// What the R6 reason calls the board edge.
const BOARD_EDGE: &str = "the board edge";

/// What a proposal asks for, parsed. `Other` covers actions with no rules (tool, settings,
/// reset) and malformed args (which `on_invoke` rejects).
pub enum Act {
    Move { unit: u64, to: Pt },
    Attack { attacker: u64, target: u64 },
    End,
    Rush { on: bool },
    Other,
}

pub fn parse(pr: &Proposal) -> Act {
    match pr.action_id.as_str() {
        MOVE_ACTION => match serde_json::from_str::<MoveArgs>(&pr.args_json) {
            Ok(a) => Act::Move { unit: a.unit, to: pt(a.to_x, a.to_y) },
            Err(_) => Act::Other,
        },
        ATTACK_ACTION => match serde_json::from_str::<AttackArgs>(&pr.args_json) {
            Ok(a) => Act::Attack { attacker: a.attacker, target: a.target },
            Err(_) => Act::Other,
        },
        END_ACTION => Act::End,
        RUSH_ACTION => match serde_json::from_str::<RushArgs>(&pr.args_json) {
            Ok(a) => Act::Rush { on: a.on },
            Err(_) => Act::Other,
        },
        _ => Act::Other,
    }
}

/// R1–R3: may `actor` start or continue an activation with `u`?
fn may_activate(w: &World, actor: Identity, u: &TestbedUnit) -> Result<(), String> {
    if u.owner != actor {
        return Err("Not your unit".to_string()); // R1
    }
    if u.seat != w.turn.active_seat {
        return Err("Not your turn".to_string()); // R2
    }
    if u.activated {
        return Err(format!("{} has already activated", u.name)); // R3
    }
    match w.turn.active_unit {
        Some(active) if active != u.id => Err(format!("Finish {}'s activation first", w.unit_name(active))), // R3
        _ => Ok(()),
    }
}

/// The rules for a move of `u` to `to` (R1–R6). Deny rules first, then the Rush warning.
pub fn judge_move(w: &World, actor: Identity, u: &TestbedUnit, to: Pt) -> Verdict {
    if let Err(reason) = may_activate(w, actor, u) {
        return Verdict::Deny(reason);
    }
    // R4/R5 on the total of this activation's legs (multi-leg moves, TESTBED.md R4).
    let c = allowance(w, u).check(move_inches(u, to));
    let too_far = |c: &LegCheck| format!("Too far: {} total (max {})", fmt_inches(c.total), fmt_limit(c.max));
    if c.band == Band::Over {
        return Verdict::Deny(too_far(&c)); // R5
    }
    // R6, per leg: the swept path against blocking terrain and every other unit, then the board.
    let bases = other_bases(w, u.id);
    if let Err(b) = check_leg(&movement_obstacles(&w.terrain, &bases), (w.board_w, w.board_h), centre(u), to, u.radius) {
        return Verdict::Deny(format!("Path blocked by {}", b.name(BOARD_EDGE)));
    }
    c.verdict(|_| format!("Rush: {} can't attack this activation", u.name), too_far) // R4
}

/// The rules for an attack (R1–R3, R7–R10).
pub fn judge_attack(w: &World, actor: Identity, a: &TestbedUnit, t: &TestbedUnit) -> Verdict {
    if let Err(reason) = may_activate(w, actor, a) {
        return Verdict::Deny(reason);
    }
    if a.rushed || rush_declared(w, a) {
        return Verdict::Deny(format!("{} rushed this activation", a.name)); // R7
    }
    if t.owner == a.owner || t.id == a.id {
        return Verdict::Deny("Can't attack your own unit".to_string()); // R10
    }
    let d = SCALE.inches_between(centre(a), centre(t));
    if d > w.settings.range_in {
        return Verdict::Deny(format!("Out of range: {} (max {})", fmt_inches(d), fmt_limit(w.settings.range_in))); // R8
    }
    if let Some(block) = los_blocker(&w.terrain, centre(a), centre(t)) {
        return Verdict::Deny(format!("No line of sight ({})", block.name)); // R9
    }
    Verdict::Allow
}

/// The Rush button. It targets the active unit (its owner only); with no activation in
/// progress, a player of the active seat declares for their next move. Cancelling is refused
/// once the total is past `move_in`: the unit has already rushed.
fn judge_rush(w: &World, actor: Identity, on: bool) -> Verdict {
    match w.turn.active_unit.and_then(|id| w.unit(id)) {
        Some(u) if u.owner != actor => Verdict::Deny("Not your unit".to_string()),
        Some(u) if !on && past_move(w, u.moved_in) => {
            Verdict::Deny(format!("{} has already moved more than {}", u.name, fmt_limit(w.settings.move_in)))
        }
        Some(_) => Verdict::Allow,
        None if !w.units.iter().any(|u| u.owner == actor) => Verdict::Deny("Not your unit".to_string()),
        None if !w.units.iter().any(|u| u.owner == actor && u.seat == w.turn.active_seat) => Verdict::Deny("Not your turn".to_string()),
        None => Verdict::Allow,
    }
}

/// `Ruleset::judge` on a loaded world. Missing units and malformed args are allowed here and
/// rejected by `on_invoke` (deny only when sure).
pub fn verdict(w: &World, actor: Identity, act: &Act) -> Verdict {
    match act {
        Act::Move { unit, to } => match w.unit(*unit) {
            Some(u) => judge_move(w, actor, u, *to),
            None => Verdict::Allow,
        },
        Act::Attack { attacker, target } => match (w.unit(*attacker), w.unit(*target)) {
            (Some(a), Some(t)) => judge_attack(w, actor, a, t),
            _ => Verdict::Allow,
        },
        Act::End => match w.turn.active_unit.and_then(|id| w.unit(id)) {
            Some(u) if u.owner != actor => Verdict::Deny("Not your unit".to_string()),
            Some(_) => Verdict::Allow,
            // No activation: spectators are refused as for any other action; a seated player
            // gets on_invoke's error.
            None if !w.units.iter().any(|u| u.owner == actor) => Verdict::Deny("Not your unit".to_string()),
            None => Verdict::Allow,
        },
        Act::Rush { on } => judge_rush(w, actor, *on),
        Act::Other => Verdict::Allow,
    }
}
