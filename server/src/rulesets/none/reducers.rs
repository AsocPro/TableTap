//! The None ruleset's typed reducers (canonical names and behaviour unchanged from step 2).
//!
//! Each one also checks `game.ruleset == RulesetKind::None`. Single-object deletes pass through
//! the enforcement gate as a `none.delete` proposal.

use serde::{Deserialize, Serialize};
use spacetimedb::rand::Rng;
use spacetimedb::{ConnectionId, ReducerContext, Table};

use super::drag::release_unit;
use super::shapes::{is_border_wall, validate_shape};
use super::tables::*;
use crate::engine::auth::{require_finite, require_owner, require_player};
use crate::engine::enforce::gate;
use crate::engine::geometry::find_item_at_point;
use crate::engine::tables::*;
use crate::engine::types::{Gate, Proposal, RulesetKind};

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
            ctx.db.unit().id().delete(id);
        }
        "terrain" => {
            ctx.db.terrain().id().delete(id);
        }
        "underlay" => {
            ctx.db.underlay().id().delete(id);
        }
        _ => {
            ctx.db.overlay().id().delete(id);
        }
    }
    Ok(())
}

/// Checks the row, builds the `none.delete` proposal, passes it through the gate, and deletes on
/// Proceed. On Stopped (Strict, denied) nothing is deleted and the Draft commits.
fn gated_delete(ctx: &ReducerContext, game: &Game, player: &Player, layer: &str, id: u64) -> Result<(), String> {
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

#[spacetimedb::reducer]
pub fn add_unit(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>) -> Result<(), String> {
    require_none_player(ctx, game_id)?;
    validate_shape(&shape_type, &size, &position)?;
    ctx.db.unit().insert(Unit { id: 0, game_id, shape_type, size, color, position });
    Ok(())
}

#[spacetimedb::reducer]
pub fn add_terrain(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>, traversable: bool) -> Result<(), String> {
    require_none_player(ctx, game_id)?;
    validate_shape(&shape_type, &size, &position)?;
    ctx.db.terrain().insert(Terrain { id: 0, game_id, shape_type, size, color, position, traversable });
    Ok(())
}

#[spacetimedb::reducer]
pub fn add_underlay(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>) -> Result<(), String> {
    require_none_player(ctx, game_id)?;
    validate_shape(&shape_type, &size, &position)?;
    ctx.db.underlay().insert(Underlay { id: 0, game_id, shape_type, size, color, position });
    Ok(())
}

#[spacetimedb::reducer]
pub fn add_overlay(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>) -> Result<(), String> {
    require_none_player(ctx, game_id)?;
    validate_shape(&shape_type, &size, &position)?;
    ctx.db.overlay().insert(Overlay { id: 0, game_id, shape_type, size, color, position });
    Ok(())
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
    let units: Vec<Unit> = ctx.db.unit().game_id().filter(&game_id).collect();
    if let Some(unit_id) = find_item_at_point(&units, x, y) {
        return gated_delete(ctx, &game, &player, "unit", unit_id);
    }
    let terrains: Vec<Terrain> = ctx
        .db
        .terrain()
        .game_id()
        .filter(&game_id)
        .filter(|t| !is_border_wall(t))
        .collect();
    if let Some(terrain_id) = find_item_at_point(&terrains, x, y) {
        return gated_delete(ctx, &game, &player, "terrain", terrain_id);
    }
    Ok(())
}

/// Clears the board of one game: units, terrain, underlays, overlays and drag state.
/// The border walls and the action log stay. Game owner only; not gated.
#[spacetimedb::reducer]
pub fn delete_all(ctx: &ReducerContext, game_id: u64) -> Result<(), String> {
    let game = require_owner(ctx, game_id)?;
    require_none_game(&game)?;
    let drags: Vec<ConnectionId> = ctx.db.pointer_drag().game_id().filter(&game_id).map(|d| d.connection_id).collect();
    for connection_id in drags {
        ctx.db.pointer_drag().connection_id().delete(connection_id);
    }
    let units: Vec<u64> = ctx.db.unit().game_id().filter(&game_id).map(|u| u.id).collect();
    for id in units {
        ctx.db.unit().id().delete(id);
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
        ctx.db.terrain().id().delete(id);
    }
    let underlays: Vec<u64> = ctx.db.underlay().game_id().filter(&game_id).map(|u| u.id).collect();
    for id in underlays {
        ctx.db.underlay().id().delete(id);
    }
    let overlays: Vec<u64> = ctx.db.overlay().game_id().filter(&game_id).map(|o| o.id).collect();
    for id in overlays {
        ctx.db.overlay().id().delete(id);
    }
    Ok(())
}

#[spacetimedb::reducer]
pub fn roll_dice(ctx: &ReducerContext, game_id: u64) -> Result<(), String> {
    require_none_player(ctx, game_id)?;
    let dice_value = ctx.rng().gen_range(1..=6);
    // The snapshot is what history replay shows; it makes each roll as large as the board.
    ctx.db.action().insert(Action {
        id: 0,
        game_id,
        timestamp: ctx.timestamp,
        action_type: "DICE_ROLL".to_string(),
        description: format!("🎲 Dice Roll: {}", dice_value),
        actor: Some(ctx.sender()),
        game_state: Some(GameState {
            terrains: ctx.db.terrain().game_id().filter(&game_id).collect(),
            units: ctx.db.unit().game_id().filter(&game_id).collect(),
            underlays: ctx.db.underlay().game_id().filter(&game_id).collect(),
            overlays: ctx.db.overlay().game_id().filter(&game_id).collect(),
            game_id,
        }),
        snapshot_id: 0,
    });
    Ok(())
}
