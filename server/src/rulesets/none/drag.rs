//! The None ruleset's pointer handling: grab, drag with collision, release (step-2 behaviour).

use spacetimedb::{ConnectionId, Identity, ReducerContext, Table};

use super::shapes::shape_with_iso;
use super::tables::*;
use crate::engine::geometry::{collides_with_any, find_item_at_point};
use crate::engine::types::PointerKind;
use crate::engine::{BOARD_HEIGHT, BOARD_WIDTH};

/// Down grabs the unit under the pointer for this connection (Err if another pointer holds it);
/// Move drags this connection's unit to `pointer - grab_offset`, clamped to the board, unless it
/// would collide; Up/Cancel release this connection's grab in this game.
pub fn on_pointer(ctx: &ReducerContext, connection_id: ConnectionId, identity: Identity, game_id: u64, kind: PointerKind, x: f32, y: f32) -> Result<(), String> {
    match kind {
        PointerKind::Down => pointer_down(ctx, connection_id, identity, game_id, x, y),
        PointerKind::Move => pointer_move(ctx, connection_id, game_id, x, y),
        PointerKind::Up | PointerKind::Cancel => {
            release_connection(ctx, game_id, connection_id);
            Ok(())
        }
    }
}

/// Deletes this connection's drag if it is in this game.
pub fn release_connection(ctx: &ReducerContext, game_id: u64, connection_id: ConnectionId) {
    if let Some(drag) = ctx.db.pointer_drag().connection_id().find(connection_id) {
        if drag.game_id == game_id {
            ctx.db.pointer_drag().connection_id().delete(connection_id);
        }
    }
}

/// Deletes whichever drag holds this unit.
pub fn release_unit(ctx: &ReducerContext, unit_id: u64) {
    ctx.db.pointer_drag().unit_id().delete(unit_id);
}

fn pointer_down(ctx: &ReducerContext, connection_id: ConnectionId, identity: Identity, game_id: u64, x: f32, y: f32) -> Result<(), String> {
    // A missed Up must not leave an earlier grab behind.
    ctx.db.pointer_drag().connection_id().delete(connection_id);
    let units: Vec<Unit> = ctx.db.unit().game_id().filter(&game_id).collect();
    let Some(unit_id) = find_item_at_point(&units, x, y) else {
        return Ok(());
    };
    if ctx.db.pointer_drag().unit_id().find(unit_id).is_some() {
        return Err(format!("Unit {} is already being dragged by another player", unit_id));
    }
    let anchor = units
        .iter()
        .find(|u| u.id == unit_id)
        .and_then(|u| u.position.first())
        .ok_or_else(|| format!("Unit {} has no position", unit_id))?;
    ctx.db.pointer_drag().insert(PointerDrag {
        connection_id,
        unit_id,
        game_id,
        identity,
        grab_offset_x: x - anchor.x as f32,
        grab_offset_y: y - anchor.y as f32,
        updated_at: ctx.timestamp,
    });
    Ok(())
}

fn pointer_move(ctx: &ReducerContext, connection_id: ConnectionId, game_id: u64, x: f32, y: f32) -> Result<(), String> {
    let Some(drag) = ctx.db.pointer_drag().connection_id().find(connection_id) else {
        return Ok(()); // idle move: only the cursor changes
    };
    if drag.game_id != game_id {
        return Ok(());
    }
    let Some(unit) = ctx.db.unit().id().find(drag.unit_id) else {
        ctx.db.pointer_drag().connection_id().delete(connection_id);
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
    let Some((shape, iso)) = shape_with_iso(&unit.shape_type, &new_pos, &unit.size) else {
        // No collision shape (Text): nothing can block it.
        ctx.db.unit().id().update(Unit { position: new_pos, ..unit });
        ctx.db.pointer_drag().connection_id().update(PointerDrag { updated_at: ctx.timestamp, ..drag });
        return Ok(());
    };
    let units: Vec<Unit> = ctx.db.unit().game_id().filter(&game_id).collect();
    if collides_with_any(&shape, &iso, &units, Some(unit.id)) {
        return Ok(()); // blocked: the unit stays where it is
    }
    let terrains: Vec<Terrain> = ctx.db.terrain().game_id().filter(&game_id).collect();
    if collides_with_any(&shape, &iso, &terrains, None) {
        return Ok(());
    }
    ctx.db.unit().id().update(Unit { position: new_pos, ..unit });
    ctx.db.pointer_drag().connection_id().update(PointerDrag { updated_at: ctx.timestamp, ..drag });
    Ok(())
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
