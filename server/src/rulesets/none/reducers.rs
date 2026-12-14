//! The None ruleset's actions (`on_invoke`: `none.add`, `none.tool`, `none.clear`, `none.roll`,
//! `none.delete`) and, until step 5 phase C, its typed reducers (canonical names and behaviour
//! unchanged from step 2), which share the same helpers.
//!
//! Each typed reducer also checks `game.ruleset == RulesetKind::None`. Single-object deletes
//! pass through the enforcement gate as a `none.delete` proposal.

use serde::{Deserialize, Serialize};
use spacetimedb::rand::Rng;
use spacetimedb::{ConnectionId, ReducerContext};

use super::drag::release_unit;
use super::project;
use super::shapes::{is_border_wall, validate_shape};
use super::tables::*;
use crate::engine::auth::{require_finite, require_owner, require_player};
use crate::engine::chat::log_action_with_snapshot;
use crate::engine::enforce::gate;
use crate::engine::geometry::find_item_at_point;
use crate::engine::scene::{clear_ui, take_snapshot};
use crate::engine::tables::*;
use crate::engine::types::{Gate, Proposal, RulesetKind};
use crate::engine::ui::reset_tools;

/// The action id of a single-object delete.
pub const DELETE_ACTION: &str = "none.delete";

/// `args_json` of a `none.delete` proposal: `{"layer": "unit|terrain|underlay|overlay", "id": N}`.
#[derive(Serialize, Deserialize)]
pub struct DeleteArgs {
    pub layer: String,
    pub id: u64,
}

fn require_none_game(game: &Game) -> Result<(), String> {
    if game.ruleset != RulesetKind::None {
        return Err(format!("Game {} does not use the None ruleset", game.id));
    }
    Ok(())
}

/// `require_player` plus the ruleset check.
fn require_none_player(ctx: &ReducerContext, game_id: u64) -> Result<(Game, Player), String> {
    let (game, player) = require_player(ctx, game_id)?;
    require_none_game(&game)?;
    Ok((game, player))
}

fn not_found(layer: &str, id: u64, game_id: u64) -> String {
    let mut label = layer.to_string();
    if let Some(first) = label.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    format!("{} {} not found in game {}", label, id, game_id)
}

/// Whether the row exists in this game.
fn delete_target_exists(ctx: &ReducerContext, game_id: u64, layer: &str, id: u64) -> bool {
    match layer {
        "unit" => ctx.db.unit().id().find(id).is_some_and(|r| r.game_id == game_id),
        "terrain" => ctx.db.terrain().id().find(id).is_some_and(|r| r.game_id == game_id),
        "underlay" => ctx.db.underlay().id().find(id).is_some_and(|r| r.game_id == game_id),
        "overlay" => ctx.db.overlay().id().find(id).is_some_and(|r| r.game_id == game_id),
        _ => false,
    }
}

/// Deletes one row (`on_invoke("none.delete")`). Err if it no longer exists in this game.
/// Deleting a unit also releases any drag on it.
pub fn apply_delete(ctx: &ReducerContext, game_id: u64, layer: &str, id: u64) -> Result<(), String> {
    if !delete_target_exists(ctx, game_id, layer, id) {
        return Err(match layer {
            "unit" | "terrain" | "underlay" | "overlay" => not_found(layer, id, game_id),
            other => format!("Unknown layer {:?}", other),
        });
    }
    match layer {
        "unit" => {
            release_unit(ctx, id);
            project::delete_unit(ctx, game_id, id);
        }
        "terrain" => project::delete_terrain(ctx, game_id, id),
        "underlay" => project::delete_underlay(ctx, game_id, id),
        _ => project::delete_overlay(ctx, game_id, id),
    }
    Ok(())
}

/// Checks the row, builds the `none.delete` proposal, passes it through the gate, and deletes on
/// Proceed. On Stopped (Strict, denied) nothing is deleted and the Draft commits.
pub fn gated_delete(ctx: &ReducerContext, game: &Game, player: &Player, layer: &str, id: u64) -> Result<(), String> {
    if !delete_target_exists(ctx, game.id, layer, id) {
        return Err(not_found(layer, id, game.id));
    }
    let args = DeleteArgs { layer: layer.to_string(), id };
    let proposal = Proposal {
        action_id: DELETE_ACTION.to_string(),
        args_json: serde_json::to_string(&args).map_err(|e| e.to_string())?,
        summary: format!("Delete {} {}", layer, id),
    };
    match gate(ctx, game, player, proposal)? {
        Gate::Proceed => apply_delete(ctx, game.id, layer, id),
        Gate::Stopped => Ok(()),
    }
}

/// Validates and inserts one shape into a None layer (`unit`, `terrain`, `underlay`, `overlay`).
/// `traversable` is used for terrain only.
pub fn add_shape(
    ctx: &ReducerContext,
    game_id: u64,
    layer: &str,
    shape_type: ShapeType,
    size: Vec<u32>,
    color: String,
    position: Vec<Position>,
    traversable: bool,
) -> Result<(), String> {
    validate_shape(&shape_type, &size, &position)?;
    match layer {
        "unit" => project::insert_unit(ctx, Unit { id: 0, game_id, shape_type, size, color, position }).map(|_| ()),
        "terrain" => project::insert_terrain(ctx, Terrain { id: 0, game_id, shape_type, size, color, position, traversable }).map(|_| ()),
        "underlay" => project::insert_underlay(ctx, Underlay { id: 0, game_id, shape_type, size, color, position }).map(|_| ()),
        "overlay" => project::insert_overlay(ctx, Overlay { id: 0, game_id, shape_type, size, color, position }).map(|_| ()),
        other => Err(format!("Unknown layer {:?}", other)),
    }
}

#[spacetimedb::reducer]
pub fn add_unit(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>) -> Result<(), String> {
    require_none_player(ctx, game_id)?;
    add_shape(ctx, game_id, "unit", shape_type, size, color, position, false)
}

#[spacetimedb::reducer]
pub fn add_terrain(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>, traversable: bool) -> Result<(), String> {
    require_none_player(ctx, game_id)?;
    add_shape(ctx, game_id, "terrain", shape_type, size, color, position, traversable)
}

#[spacetimedb::reducer]
pub fn add_underlay(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>) -> Result<(), String> {
    require_none_player(ctx, game_id)?;
    add_shape(ctx, game_id, "underlay", shape_type, size, color, position, false)
}

#[spacetimedb::reducer]
pub fn add_overlay(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>) -> Result<(), String> {
    require_none_player(ctx, game_id)?;
    add_shape(ctx, game_id, "overlay", shape_type, size, color, position, false)
}

#[spacetimedb::reducer]
pub fn delete_unit(ctx: &ReducerContext, game_id: u64, unit_id: u64) -> Result<(), String> {
    let (game, player) = require_none_player(ctx, game_id)?;
    gated_delete(ctx, &game, &player, "unit", unit_id)
}

/// Deletes any terrain by id, border walls included (an explicit escape hatch; the client
/// never calls this). `delete_all` and `delete_at_coordinates` keep the walls.
#[spacetimedb::reducer]
pub fn delete_terrain(ctx: &ReducerContext, game_id: u64, terrain_id: u64) -> Result<(), String> {
    let (game, player) = require_none_player(ctx, game_id)?;
    gated_delete(ctx, &game, &player, "terrain", terrain_id)
}

#[spacetimedb::reducer]
pub fn delete_underlay(ctx: &ReducerContext, game_id: u64, underlay_id: u64) -> Result<(), String> {
    let (game, player) = require_none_player(ctx, game_id)?;
    gated_delete(ctx, &game, &player, "underlay", underlay_id)
}

#[spacetimedb::reducer]
pub fn delete_overlay(ctx: &ReducerContext, game_id: u64, overlay_id: u64) -> Result<(), String> {
    let (game, player) = require_none_player(ctx, game_id)?;
    gated_delete(ctx, &game, &player, "overlay", overlay_id)
}

/// Deletes the topmost unit at the point, or else a terrain piece there (gated like the
/// single deletes once the target is resolved). Border walls are skipped. Nothing at the point
/// is not an error.
#[spacetimedb::reducer]
pub fn delete_at_coordinates(ctx: &ReducerContext, game_id: u64, x: f32, y: f32) -> Result<(), String> {
    let (game, player) = require_none_player(ctx, game_id)?;
    require_finite(x, y)?;
    delete_at(ctx, &game, &player, x, y)
}

/// The delete tools' and `delete_at_coordinates`' target: the topmost unit at the point (rapier
/// point query, highest id), or else non-wall terrain there, deleted through `gated_delete`.
pub fn delete_at(ctx: &ReducerContext, game: &Game, player: &Player, x: f32, y: f32) -> Result<(), String> {
    let game_id = game.id;
    let units: Vec<Unit> = ctx.db.unit().game_id().filter(&game_id).collect();
    if let Some(unit_id) = find_item_at_point(&units, x, y) {
        return gated_delete(ctx, game, player, "unit", unit_id);
    }
    let terrains: Vec<Terrain> = ctx
        .db
        .terrain()
        .game_id()
        .filter(&game_id)
        .filter(|t| !is_border_wall(t))
        .collect();
    if let Some(terrain_id) = find_item_at_point(&terrains, x, y) {
        return gated_delete(ctx, game, player, "terrain", terrain_id);
    }
    Ok(())
}

/// Clears the board of one game. Game owner only; not gated.
#[spacetimedb::reducer]
pub fn delete_all(ctx: &ReducerContext, game_id: u64) -> Result<(), String> {
    let game = require_owner(ctx, game_id)?;
    require_none_game(&game)?;
    clear_board(ctx, game_id);
    Ok(())
}

/// Clears the board: units, terrain, underlays, overlays, drag state, drag boxes (all of the
/// game's ui shapes) and every player's tool. The border walls, the log and snapshots stay.
pub fn clear_board(ctx: &ReducerContext, game_id: u64) {
    reset_tools(ctx, game_id);
    let drags: Vec<ConnectionId> = ctx.db.pointer_drag().game_id().filter(&game_id).map(|d| d.connection_id).collect();
    for connection_id in drags {
        ctx.db.pointer_drag().connection_id().delete(connection_id);
    }
    clear_ui(ctx, game_id, None);
    let units: Vec<u64> = ctx.db.unit().game_id().filter(&game_id).map(|u| u.id).collect();
    for id in units {
        project::delete_unit(ctx, game_id, id);
    }
    let terrains: Vec<u64> = ctx
        .db
        .terrain()
        .game_id()
        .filter(&game_id)
        .filter(|t| !is_border_wall(t))
        .map(|t| t.id)
        .collect();
    for id in terrains {
        project::delete_terrain(ctx, game_id, id);
    }
    let underlays: Vec<u64> = ctx.db.underlay().game_id().filter(&game_id).map(|u| u.id).collect();
    for id in underlays {
        project::delete_underlay(ctx, game_id, id);
    }
    let overlays: Vec<u64> = ctx.db.overlay().game_id().filter(&game_id).map(|o| o.id).collect();
    for id in overlays {
        project::delete_overlay(ctx, game_id, id);
    }
}

/// Rolls a d6 and logs it with a scene snapshot (`take_snapshot`, at most 100 per game) for
/// history replay, as a `log_entry` (Roll) plus the legacy `action` row (until phase C).
#[spacetimedb::reducer]
pub fn roll_dice(ctx: &ReducerContext, game_id: u64) -> Result<(), String> {
    require_none_player(ctx, game_id)?;
    roll(ctx, game_id);
    Ok(())
}

/// Rolls a d6 and logs it as Roll with a fresh snapshot (shared by `roll_dice` and `none.roll`).
pub fn roll(ctx: &ReducerContext, game_id: u64) {
    let dice_value = ctx.rng().gen_range(1..=6);
    let snapshot_id = take_snapshot(ctx, game_id);
    log_action_with_snapshot(ctx, game_id, "DICE_ROLL", format!("🎲 Dice Roll: {}", dice_value), snapshot_id);
}
