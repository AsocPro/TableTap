//! The Testbed ruleset's private tables (docs/rulesets/TESTBED.md, "State"). All are keyed by
//! `game_id`, except the transient input rows, which are keyed by `connection_id`. None is public:
//! clients see only what `project.rs` and `ui.rs` write into the scene and the panels.

use spacetimedb::{ConnectionId, Identity};

/// Per-game rule settings, edited through the owner's Settings form. Lengths are in inches.
#[derive(Clone, Debug, PartialEq)]
#[spacetimedb::table(accessor = testbed_settings)]
pub struct TestbedSettings {
    #[primary_key]
    pub game_id: u64,
    pub move_in: f32,
    pub range_in: f32,
    /// A die hits on a d6 roll >= quality.
    pub quality: u8,
    /// Dice rolled per attack.
    pub attacks: u8,
    /// Wounds a unit starts with.
    pub wounds: u8,
}

/// One row per seated player (seat 0 or 1). Spectators have no row. The row stays when the
/// player leaves, so a rejoin keeps the seat.
#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = testbed_seat)]
pub struct TestbedSeat {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub identity: Identity,
    pub seat: u8,
}

/// A unit. `id` is the scene `entity` of its shapes. `x`, `y` are the centre in board units.
#[derive(Clone, Debug, PartialEq)]
#[spacetimedb::table(accessor = testbed_unit)]
pub struct TestbedUnit {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub owner: Identity,
    pub seat: u8,
    /// `A1`..`A3` (seat 0), `B1`..`B3` (seat 1).
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub wounds_left: u8,
    pub activated: bool,
    pub rushed: bool,
    /// The owner's `player.color` when the unit was handed out (or the owner last joined), so the
    /// projection does not depend on the owner still being in the game.
    pub color: String,
    /// Inches moved in the current activation (the sum of its legs). Zero outside an activation:
    /// reset when the activation ends and on reset. Appended (`rules-lib`).
    #[default(0.0)]
    pub moved_in: f32,
}

/// An axis-aligned terrain rectangle. `x`, `y` are the top-left corner. The two flags are the
/// `core.blocks_movement` / `core.blocks_los` properties (RULESET_GUIDE §3.12).
#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = testbed_terrain)]
pub struct TestbedTerrain {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub blocks_movement: bool,
    pub blocks_los: bool,
    pub fill: String,
    pub opacity: f32,
}

/// Whose turn it is.
#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = testbed_turn)]
pub struct TestbedTurn {
    #[primary_key]
    pub game_id: u64,
    /// Starts at 1.
    pub round: u32,
    pub active_seat: u8,
    /// The unit mid-activation (it has moved and may move again or attack).
    pub active_unit: Option<u64>,
    /// The Rush button: the active seat declared a rush (2× Move, no attack). It applies to
    /// `active_unit`, or, with no activation in progress, to the next unit the seat moves.
    /// Cleared when an activation ends and on reset. Appended (`rules-lib`).
    #[default(false)]
    pub rush_declared: bool,
}

/// A drag in progress (one per connection; a unit can be held by one pointer only). The unit
/// does not move while dragging: `to_x`, `to_y` is the previewed destination.
#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = testbed_drag)]
pub struct TestbedDrag {
    #[primary_key]
    pub connection_id: ConnectionId,
    #[index(btree)]
    pub game_id: u64,
    pub identity: Identity,
    #[unique]
    pub unit_id: u64,
    pub grab_dx: f32,
    pub grab_dy: f32,
    pub to_x: f32,
    pub to_y: f32,
}

/// The attacker a connection chose with the Attack tool.
#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = testbed_attacker)]
pub struct TestbedAttacker {
    #[primary_key]
    pub connection_id: ConnectionId,
    #[index(btree)]
    pub game_id: u64,
    pub identity: Identity,
    pub unit_id: u64,
}
