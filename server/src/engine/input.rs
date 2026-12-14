//! Raw pointer input: cursor rows plus dispatch to the game's ruleset.

use spacetimedb::{ReducerContext, Table};

use super::auth::*;
use super::ruleset::ruleset;
use super::tables::*;
use super::scene::hit_test;
use super::types::{PointerEvent, PointerKind};

/// Raw pointer input in absolute board coordinates (may lie outside the board while dragging).
/// A call without a connection is rejected (drag state is per connection).
///
/// 1. Step-2 auth and finite-number checks.
/// 2. `hit = scene::hit_test(raw point)`, then `ruleset.on_pointer(.., hit)` (None: Down grabs
///    the hit piece, Move drags, Up/Cancel release). A `Cancel` also calls `on_release`. The
///    ruleset gets the raw coordinates.
/// 3. Upserts this connection's `cursor` row (x, y, pressed, `hover_shape` = a second
///    `hit_test` after the ruleset ran, `hover_unit = None`), writing it only when a value
///    changed. The ruleset runs first so that hover sees a dragged piece where it now is, and
///    so that an `Err` from it rolls the cursor update back too (step-2 behaviour).
///
/// Cursor x/y are clamped to `games.board_w`/`board_h` (FOLLOWUPS #11): the client sends idle
/// moves from anywhere on the page, and an off-board cursor is shown at the nearest edge. Hover
/// uses the raw point, so a cursor clamped to the edge never hovers what lies under the edge.
#[spacetimedb::reducer]
pub fn pointer(ctx: &ReducerContext, game_id: u64, kind: PointerKind, x: f32, y: f32) -> Result<(), String> {
    let (game, player) = require_player(ctx, game_id)?;
    require_finite(x, y)?;
    let connection_id = require_connection(ctx)?;
    let rules = ruleset(game.ruleset);
    let previous = ctx.db.cursor().connection_id().find(connection_id);
    let pressed = match kind {
        PointerKind::Down => true,
        PointerKind::Up | PointerKind::Cancel => false,
        PointerKind::Move => previous.as_ref().map_or(false, |c| c.game_id == game_id && c.pressed),
    };
    let hit = hit_test(ctx, game_id, x, y);
    rules.on_pointer(ctx, &game, &player, &PointerEvent { kind, x, y }, hit)?;
    if kind == PointerKind::Cancel {
        rules.on_release(ctx, &game, connection_id);
    }
    let hover_shape = hit_test(ctx, game_id, x, y).map(|h| h.shape_id);
    let cursor = Cursor {
        connection_id,
        game_id,
        identity: player.identity,
        x: x.clamp(0.0, game.board_w.max(0.0)),
        y: y.clamp(0.0, game.board_h.max(0.0)),
        pressed,
        hover_unit: None,
        updated_at: ctx.timestamp,
        hover_shape,
    };
    match previous {
        None => {
            ctx.db.cursor().insert(cursor);
        }
        Some(prev) => {
            let unchanged = prev.game_id == cursor.game_id
                && prev.x == cursor.x
                && prev.y == cursor.y
                && prev.pressed == cursor.pressed
                && prev.hover_unit == cursor.hover_unit
                && prev.hover_shape == cursor.hover_shape;
            if !unchanged {
                ctx.db.cursor().connection_id().update(cursor);
            }
        }
    }
    Ok(())
}
