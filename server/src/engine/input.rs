//! Raw pointer input: cursor rows plus dispatch to the game's ruleset.

use spacetimedb::{ReducerContext, Table};

use super::auth::*;
use super::ruleset::ruleset;
use super::tables::*;
use super::types::{PointerEvent, PointerKind};
use super::{BOARD_HEIGHT, BOARD_WIDTH};

/// Raw pointer input in absolute board coordinates (may lie outside the board while dragging).
/// A call without a connection is rejected (drag state is per connection).
///
/// 1. Step-2 auth and finite-number checks.
/// 2. `ruleset.on_pointer` (None: Down grabs, Move drags, Up/Cancel release). A `Cancel` also
///    calls `on_release`. The ruleset gets the raw coordinates.
/// 3. Upserts this connection's `cursor` row (x, y, pressed, `hover_unit = ruleset.hover(..)`),
///    writing it only when a value changed. The ruleset runs first so that hover sees a dragged
///    unit where it now is, and so that an `Err` from it rolls the cursor update back too
///    (step-2 behaviour).
///
/// Cursor x/y are clamped to the board (FOLLOWUPS #11): the client sends idle moves from
/// anywhere on the page, and an off-board cursor is shown at the nearest edge. Hover uses the
/// raw point, so a cursor clamped to the edge never hovers what lies under the edge.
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
    rules.on_pointer(ctx, &game, &player, &PointerEvent { kind, x, y })?;
    if kind == PointerKind::Cancel {
        rules.on_release(ctx, &game, connection_id);
    }
    let hover_unit = rules.hover(ctx, &game, x, y);
    let cursor = Cursor {
        connection_id,
        game_id,
        identity: player.identity,
        x: x.clamp(0.0, BOARD_WIDTH as f32),
        y: y.clamp(0.0, BOARD_HEIGHT as f32),
        pressed,
        hover_unit,
        updated_at: ctx.timestamp,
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
                && prev.hover_unit == cursor.hover_unit;
            if !unchanged {
                ctx.db.cursor().connection_id().update(cursor);
            }
        }
    }
    Ok(())
}
