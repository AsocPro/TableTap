//! The None ruleset's widget actions (`on_invoke`) and its delete tools (`on_pointer` while
//! `player.tool != ""`), STEP5 contract "None ruleset".

use serde::Deserialize;
use spacetimedb::ReducerContext;

use super::drag;
use super::reducers::{add_shape, apply_delete, clear_board, delete_at, roll, DeleteArgs, DELETE_ACTION};
use super::tables::{Position, ShapeType};
use super::ui::{ADD_ACTION, CLEAR_ACTION, ROLL_ACTION, TOOL_ACTION, TOOL_DELETE_MANY, TOOL_DELETE_ONE};
use crate::engine::tables::{Game, Player};
use crate::engine::types::{PointerEvent, PointerKind, Proposal};
use crate::engine::ui::set_tool;

/// `none.add` args after form validation (the schema guarantees which fields are present).
#[derive(Deserialize)]
struct AddArgs {
    layer: String,
    shape: String,
    color: String,
    #[serde(default)]
    traversable: bool,
    x: Option<f64>,
    y: Option<f64>,
    x1: Option<f64>,
    y1: Option<f64>,
    x2: Option<f64>,
    y2: Option<f64>,
    x3: Option<f64>,
    y3: Option<f64>,
    size: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
    thickness: Option<f64>,
}

#[derive(Deserialize)]
struct ToolArgs {
    tool: String,
}

/// A validated whole number (the form schema bounds it to 0..=board size; `100.0` is accepted).
fn need(v: Option<f64>, name: &str) -> Result<u32, String> {
    match v {
        Some(n) if n.is_finite() && n >= 0.0 && n.fract() == 0.0 && n <= u32::MAX as f64 => Ok(n as u32),
        Some(_) => Err(format!("{} must be a whole number >= 0", name)),
        None => Err(format!("Missing {}", name)),
    }
}

fn pos(x: Option<f64>, y: Option<f64>, xn: &str, yn: &str) -> Result<Position, String> {
    Ok(Position { x: need(x, xn)?, y: need(y, yn)? })
}

fn add(ctx: &ReducerContext, game: &Game, args_json: &str) -> Result<(), String> {
    let a: AddArgs = serde_json::from_str(args_json).map_err(|e| format!("Bad {} arguments: {}", ADD_ACTION, e))?;
    let (shape_type, size, position) = match a.shape.as_str() {
        "Circle" => (ShapeType::Circle, vec![need(a.size, "size")?], vec![pos(a.x, a.y, "x", "y")?]),
        "Rectangle" => (
            ShapeType::Rectangle,
            vec![need(a.width, "width")?, need(a.height, "height")?],
            vec![pos(a.x, a.y, "x", "y")?],
        ),
        "Line" => (
            ShapeType::Line,
            vec![need(a.thickness, "thickness")?],
            vec![pos(a.x1, a.y1, "x1", "y1")?, pos(a.x2, a.y2, "x2", "y2")?],
        ),
        "Polygon" => (
            ShapeType::Polygon,
            vec![need(a.thickness, "thickness")?],
            vec![pos(a.x1, a.y1, "x1", "y1")?, pos(a.x2, a.y2, "x2", "y2")?, pos(a.x3, a.y3, "x3", "y3")?],
        ),
        other => return Err(format!("Unknown shape {:?}", other)),
    };
    add_shape(ctx, game.id, &a.layer, shape_type, size, a.color, position, a.traversable)
}

/// Runs a None action. Reached from `invoke` (through the gate) and from override approval.
pub fn on_invoke(ctx: &ReducerContext, game: &Game, p: &Player, pr: &Proposal) -> Result<(), String> {
    match pr.action_id.as_str() {
        DELETE_ACTION => {
            let args: DeleteArgs = serde_json::from_str(&pr.args_json).map_err(|e| format!("Bad {} arguments: {}", DELETE_ACTION, e))?;
            apply_delete(ctx, game.id, &args.layer, args.id)
        }
        ADD_ACTION => add(ctx, game, &pr.args_json),
        TOOL_ACTION => {
            let args: ToolArgs = serde_json::from_str(&pr.args_json).map_err(|e| format!("Bad {} arguments: {}", TOOL_ACTION, e))?;
            if args.tool != TOOL_DELETE_ONE && args.tool != TOOL_DELETE_MANY {
                return Err(format!("Unknown tool {:?}", args.tool));
            }
            let next = if p.tool == args.tool { "" } else { args.tool.as_str() };
            set_tool(ctx, p, next);
            Ok(())
        }
        CLEAR_ACTION => {
            if p.identity != game.owner {
                return Err("Only the game owner can do this".to_string());
            }
            clear_board(ctx, game.id);
            Ok(())
        }
        ROLL_ACTION => {
            roll(ctx, game.id);
            Ok(())
        }
        other => Err(format!("Unknown action {}", other)),
    }
}

/// Pointer input while a delete tool is on: Down deletes the topmost unit (or else non-wall
/// terrain) at the point through the gate, and `delete_one` turns itself off. No drag starts;
/// Move is ignored, Up/Cancel only drop a leftover drag of this connection.
pub fn on_tool_pointer(ctx: &ReducerContext, game: &Game, p: &Player, ev: &PointerEvent) -> Result<(), String> {
    let connection_id = ctx.connection_id().ok_or_else(|| "This reducer needs a client connection".to_string())?;
    match ev.kind {
        PointerKind::Down => {
            drag::release_connection(ctx, game.id, connection_id);
            if p.tool == TOOL_DELETE_ONE {
                set_tool(ctx, p, "");
            }
            delete_at(ctx, game, p, ev.x, ev.y)
        }
        PointerKind::Move => Ok(()),
        PointerKind::Up | PointerKind::Cancel => {
            drag::release_connection(ctx, game.id, connection_id);
            Ok(())
        }
    }
}
