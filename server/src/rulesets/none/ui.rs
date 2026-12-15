//! The None ruleset's panels and widgets (STEP5 contract, "None ruleset").

use serde_json::{json, Value};
use spacetimedb::ReducerContext;

use crate::engine::tables::Game;
use crate::engine::types::{Audience, WidgetStyle};
use crate::engine::ui::{add_panel, add_widget, clear_panels, WidgetSpec};

pub const ADD_ACTION: &str = "none.add";
pub const TOOL_ACTION: &str = "none.tool";
pub const CLEAR_ACTION: &str = "none.clear";
pub const ROLL_ACTION: &str = "none.roll";

/// `player.tool` values of the two delete toggles.
pub const TOOL_DELETE_ONE: &str = "delete_one";
pub const TOOL_DELETE_MANY: &str = "delete_many";

pub const CLEAR_CONFIRM: &str = "Are you sure you want to delete all objects? This action cannot be undone.";

/// The "Add shape" form (field ids, labels, defaults and bounds as the client's
/// `NONE_ADD_SHAPE_SCHEMA` fixture, sizes 1..=board_w per clarification 7).
pub fn add_shape_schema(game: &Game) -> Value {
    let w = game.board_w.max(1.0) as u32;
    let h = game.board_h.max(1.0) as u32;
    let shape_in = |shapes: &[&str]| json!({ "field": "shape", "in": shapes });
    let num = |id: &str, default: u32, min: u32, max: u32, show: Value| {
        json!({ "id": id, "type": "number", "label": id, "default": default, "min": min, "max": max,
                "step": 1, "integer": true, "show_if": show })
    };
    let circle_rect = shape_in(&["Circle", "Rectangle"]);
    let line_poly = shape_in(&["Line", "Polygon"]);
    let poly = shape_in(&["Polygon"]);
    json!({
        "v": 1,
        "submit": "Add",
        "fields": [
            { "id": "layer", "type": "select", "label": "Add type", "default": "unit", "options": [
                { "value": "unit", "label": "Unit" }, { "value": "terrain", "label": "Terrain" },
                { "value": "underlay", "label": "Underlay" }, { "value": "overlay", "label": "Overlay" } ] },
            { "id": "shape", "type": "select", "label": "Shape Type", "default": "Circle", "options": [
                { "value": "Circle", "label": "Circle" }, { "value": "Rectangle", "label": "Rectangle" },
                { "value": "Line", "label": "Line" }, { "value": "Polygon", "label": "Polygon" } ] },
            num("x", 100, 0, w, circle_rect.clone()),
            num("y", 100, 0, h, circle_rect.clone()),
            num("x1", 100, 0, w, line_poly.clone()),
            num("y1", 100, 0, h, line_poly.clone()),
            num("x2", 200, 0, w, line_poly.clone()),
            num("y2", 200, 0, h, line_poly.clone()),
            num("x3", 300, 0, w, poly.clone()),
            num("y3", 300.min(h), 0, h, poly),
            num("size", 28, 1, w, shape_in(&["Circle"])),
            num("width", 100, 1, w, shape_in(&["Rectangle"])),
            num("height", 50, 1, w, shape_in(&["Rectangle"])),
            num("thickness", 1, 1, w, line_poly),
            { "id": "color", "type": "color", "label": "color", "default": "#3498db" },
            { "id": "traversable", "type": "checkbox", "label": "Traversable", "default": false,
              "show_if": { "field": "layer", "in": ["terrain"] } }
        ]
    })
}

/// Recreates the game's panels: Setup (Add shape, Delete One, Delete Multiple, owner-only
/// Clear All) and Actions (Roll Dice + help text).
pub fn rebuild(ctx: &ReducerContext, game: &Game) -> Result<(), String> {
    clear_panels(ctx, game.id);
    let setup = add_panel(ctx, game.id, "setup", "Setup", 10, Audience::All, None)?;
    add_widget(ctx, setup, 10, WidgetSpec::form("Add shape", ADD_ACTION, add_shape_schema(game)))?;
    add_widget(
        ctx,
        setup,
        20,
        WidgetSpec::toggle("Delete One", TOOL_ACTION, json!({ "tool": TOOL_DELETE_ONE }), TOOL_DELETE_ONE),
    )?;
    add_widget(
        ctx,
        setup,
        30,
        WidgetSpec::toggle("Delete Multiple", TOOL_ACTION, json!({ "tool": TOOL_DELETE_MANY }), TOOL_DELETE_MANY),
    )?;
    add_widget(
        ctx,
        setup,
        40,
        WidgetSpec::button("Clear All", CLEAR_ACTION, json!({}))
            .style(WidgetStyle::Danger)
            .confirm(CLEAR_CONFIRM)
            .audience(Audience::Owner),
    )?;
    let actions = add_panel(ctx, game.id, "actions", "Actions", 20, Audience::All, None)?;
    add_widget(ctx, actions, 10, WidgetSpec::button("Roll Dice", ROLL_ACTION, json!({})).style(WidgetStyle::Primary))?;
    add_widget(ctx, actions, 20, WidgetSpec::text("Roll the dice to see results in the Action Log"))?;
    Ok(())
}
