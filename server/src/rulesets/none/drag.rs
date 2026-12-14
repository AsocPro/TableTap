//! The None ruleset's pointer handling: grab, drag with collision, release (step-2 behaviour),
//! plus the drag box only the dragging identity sees (step 4).

use spacetimedb::{ConnectionId, Identity, ReducerContext, Table};

use super::project::{self, PIECES};
use super::shapes::{shape_with_iso, BOARD_HEIGHT, BOARD_WIDTH};
use super::tables::*;
use crate::engine::geometry::collides_with_any;
use crate::engine::types::{PointerKind, SceneRef};

/// Down grabs the unit the engine hit (layer `pieces`) for this connection (Err if another
/// pointer holds it); Move drags this connection's unit to `pointer - grab_offset`, clamped to
/// the board, unless it would collide; Up/Cancel release this connection's grab in this game.
pub fn on_pointer(
    ctx: &ReducerContext,
    connection_id: ConnectionId,
    identity: Identity,
    game_id: u64,
    kind: PointerKind,
    x: f32,
    y: f32,
    hit: Option<SceneRef>,
) -> Result<(), String> {
    match kind {
        PointerKind::Down => pointer_down(ctx, connection_id, identity, game_id, x, y, hit),
        PointerKind::Move => pointer_move(ctx, connection_id, game_id, x, y),
        PointerKind::Up | PointerKind::Cancel => {
            release_connection(ctx, game_id, connection_id);
            Ok(())
        }
    }
}

/// Deletes a drag row and its drag box.
fn end_drag(ctx: &ReducerContext, drag: &PointerDrag) {
    ctx.db.pointer_drag().connection_id().delete(drag.connection_id);
    project::hide_drag_box(ctx, drag.game_id, drag.identity, drag.unit_id);
}

/// Deletes this connection's drag (and drag box) if it is in this game.
pub fn release_connection(ctx: &ReducerContext, game_id: u64, connection_id: ConnectionId) {
    if let Some(drag) = ctx.db.pointer_drag().connection_id().find(connection_id) {
        if drag.game_id == game_id {
            end_drag(ctx, &drag);
        }
    }
}

/// Deletes whichever drag holds this unit, and its drag box.
pub fn release_unit(ctx: &ReducerContext, unit_id: u64) {
    if let Some(drag) = ctx.db.pointer_drag().unit_id().find(unit_id) {
        end_drag(ctx, &drag);
    }
}

fn pointer_down(
    ctx: &ReducerContext,
    connection_id: ConnectionId,
    identity: Identity,
    game_id: u64,
    x: f32,
    y: f32,
    hit: Option<SceneRef>,
) -> Result<(), String> {
    // A missed Up must not leave an earlier grab behind (in any game).
    if let Some(old) = ctx.db.pointer_drag().connection_id().find(connection_id) {
        end_drag(ctx, &old);
    }
    let Some(hit) = hit.filter(|h| h.layer_key == PIECES) else {
        return Ok(());
    };
    let unit_id = hit.entity;
    let Some(unit) = ctx.db.unit().id().find(unit_id).filter(|u| u.game_id == game_id) else {
        return Ok(()); // stale scene row: nothing to grab
    };
    if ctx.db.pointer_drag().unit_id().find(unit_id).is_some() {
        return Err(format!("Unit {} is already being dragged by another player", unit_id));
    }
    let anchor = unit.position.first().ok_or_else(|| format!("Unit {} has no position", unit_id))?;
    ctx.db.pointer_drag().insert(PointerDrag {
        connection_id,
        unit_id,
        game_id,
        identity,
        grab_offset_x: x - anchor.x as f32,
        grab_offset_y: y - anchor.y as f32,
        updated_at: ctx.timestamp,
    });
    project::show_drag_box(ctx, identity, &unit, false)
}

fn pointer_move(ctx: &ReducerContext, connection_id: ConnectionId, game_id: u64, x: f32, y: f32) -> Result<(), String> {
    let Some(drag) = ctx.db.pointer_drag().connection_id().find(connection_id) else {
        return Ok(()); // idle move: only the cursor changes
    };
    if drag.game_id != game_id {
        return Ok(());
    }
    let Some(unit) = ctx.db.unit().id().find(drag.unit_id) else {
        end_drag(ctx, &drag);
        return Ok(());
    };
    let Some(anchor) = unit.position.first() else {
        return Err(format!("Unit {} has no position", unit.id));
    };
    let dx = (x - drag.grab_offset_x - anchor.x as f32).round() as i64;
    let dy = (y - drag.grab_offset_y - anchor.y as f32).round() as i64;
    let (dx, dy) = clamp_delta(&unit.position, dx, dy);
    if dx == 0 && dy == 0 {
        return Ok(());
    }
    let new_pos = translate(&unit.position, dx, dy);
    if let Some((shape, iso)) = shape_with_iso(&unit.shape_type, &new_pos, &unit.size) {
        // Text has no collision shape: nothing can block it.
        let units: Vec<Unit> = ctx.db.unit().game_id().filter(&game_id).collect();
        let terrains: Vec<Terrain> = ctx.db.terrain().game_id().filter(&game_id).collect();
        if collides_with_any(&shape, &iso, &units, Some(unit.id)) || collides_with_any(&shape, &iso, &terrains, None) {
            // Blocked: the unit stays where it is and the drag box turns red.
            return project::show_drag_box(ctx, drag.identity, &unit, true);
        }
    }
    let identity = drag.identity;
    let moved = project::move_unit(ctx, Unit { position: new_pos, ..unit })?;
    ctx.db.pointer_drag().connection_id().update(PointerDrag { updated_at: ctx.timestamp, ..drag });
    project::show_drag_box(ctx, identity, &moved, false)
}

/// Clamps a whole-unit translation so that every vertex stays on the board.
fn clamp_delta(positions: &[Position], dx: i64, dy: i64) -> (i64, i64) {
    let clamp_axis = |d: i64, min: i64, max: i64, limit: i64| {
        let (lo, hi) = (-min, limit - max);
        if lo > hi { 0 } else { d.clamp(lo, hi) }
    };
    let xs = positions.iter().map(|p| p.x as i64);
    let ys = positions.iter().map(|p| p.y as i64);
    let (min_x, max_x) = (xs.clone().min().unwrap_or(0), xs.max().unwrap_or(0));
    let (min_y, max_y) = (ys.clone().min().unwrap_or(0), ys.max().unwrap_or(0));
    (
        clamp_axis(dx, min_x, max_x, BOARD_WIDTH as i64),
        clamp_axis(dy, min_y, max_y, BOARD_HEIGHT as i64),
    )
}

/// Translates every vertex. Callers clamp first, so the results stay within the board.
fn translate(positions: &[Position], dx: i64, dy: i64) -> Vec<Position> {
    positions
        .iter()
        .map(|p| Position {
            x: (p.x as i64 + dx).clamp(0, BOARD_WIDTH as i64) as u32,
            y: (p.y as i64 + dy).clamp(0, BOARD_HEIGHT as i64) as u32,
        })
        .collect()
}
