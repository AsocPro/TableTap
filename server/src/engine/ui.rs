//! Server-described UI (step 5, docs/STEP5_UI_CONTRACT.md): panels and widgets written by a
//! ruleset's `rebuild_ui`, the per-sender views `my_panel`/`my_widget`, and the `invoke` reducer
//! that runs a widget's action.

use serde_json::{Map, Value};
use spacetimedb::{Identity, ReducerContext, SpacetimeType, Table, ViewContext};

use super::auth::require_player;
use super::enforce::gate;
use super::form::{parse_schema, validate_args};
use super::ruleset::ruleset;
use super::tables::*;
use super::types::*;

/// Largest `invoke` args payload accepted, in bytes.
pub const MAX_ARGS_BYTES: usize = 4096;

// ---------------------------------------------------------------------------
// Visibility
// ---------------------------------------------------------------------------

/// Whether a panel or widget with this audience is visible to `sender`.
/// `All`: the sender plays the game. `Owner`: the sender is `games.owner`. `One`: `viewer`.
pub fn visible_to(audience: Audience, viewer: Option<Identity>, sender: Identity, owner: Identity, is_player: bool) -> bool {
    match audience {
        Audience::All => is_player,
        Audience::Owner => sender == owner,
        Audience::One => viewer == Some(sender),
    }
}

// ---------------------------------------------------------------------------
// Writing panels and widgets (rulesets call these from `rebuild_ui`)
// ---------------------------------------------------------------------------

/// The ruleset-chosen columns of a widget. Start with a constructor, then adjust with the
/// builder methods.
#[derive(Clone, Debug)]
pub struct WidgetSpec {
    pub kind: WidgetKind,
    pub label: String,
    pub action_id: String,
    pub args_json: String,
    pub fields_json: String,
    pub text: String,
    pub enabled: bool,
    pub confirm: String,
    pub style: WidgetStyle,
    pub tool: String,
    pub audience: Audience,
    pub viewer: Option<Identity>,
}

impl WidgetSpec {
    fn new(kind: WidgetKind, label: &str, action_id: &str) -> Self {
        WidgetSpec {
            kind,
            label: label.to_string(),
            action_id: action_id.to_string(),
            args_json: "{}".to_string(),
            fields_json: String::new(),
            text: String::new(),
            enabled: true,
            confirm: String::new(),
            style: WidgetStyle::Default,
            tool: String::new(),
            audience: Audience::All,
            viewer: None,
        }
    }
    pub fn button(label: &str, action_id: &str, args: Value) -> Self {
        WidgetSpec { args_json: args.to_string(), ..Self::new(WidgetKind::Button, label, action_id) }
    }
    /// A toggle that is active while the viewer's `player.tool == tool`.
    pub fn toggle(label: &str, action_id: &str, args: Value, tool: &str) -> Self {
        WidgetSpec { args_json: args.to_string(), tool: tool.to_string(), ..Self::new(WidgetKind::Toggle, label, action_id) }
    }
    pub fn form(label: &str, action_id: &str, fields: Value) -> Self {
        WidgetSpec { fields_json: fields.to_string(), ..Self::new(WidgetKind::Form, label, action_id) }
    }
    /// A Text widget. `\n` in `text` is a line break on the client.
    pub fn text(text: &str) -> Self {
        WidgetSpec { text: text.to_string(), ..Self::new(WidgetKind::Text, "", "") }
    }
    /// A Text widget with a label: the client shows it as a collapsible section, closed at first,
    /// whose summary is `label` and whose body is `text` (STEP5 contract, addendum).
    pub fn section(label: &str, text: &str) -> Self {
        WidgetSpec { text: text.to_string(), ..Self::new(WidgetKind::Text, label, "") }
    }
    pub fn style(self, style: WidgetStyle) -> Self {
        WidgetSpec { style, ..self }
    }
    pub fn confirm(self, prompt: &str) -> Self {
        WidgetSpec { confirm: prompt.to_string(), ..self }
    }
    pub fn audience(self, audience: Audience) -> Self {
        WidgetSpec { audience, ..self }
    }
    pub fn help(self, text: &str) -> Self {
        WidgetSpec { text: text.to_string(), ..self }
    }
}

/// Deletes all panels and widgets of the game. Used by `Ruleset::rebuild_ui` before it
/// recreates them.
pub fn clear_panels(ctx: &ReducerContext, game_id: u64) {
    let widgets: Vec<u64> = ctx.db.widget().game_id().filter(&game_id).map(|w| w.id).collect();
    for id in widgets {
        ctx.db.widget().id().delete(id);
    }
    let panels: Vec<u64> = ctx.db.panel().game_id().filter(&game_id).map(|p| p.id).collect();
    for id in panels {
        ctx.db.panel().id().delete(id);
    }
}

/// Whether the game has any `panel` row (a step-4 database has none until `rebuild_ui`).
pub fn has_panels(ctx: &ReducerContext, game_id: u64) -> bool {
    ctx.db.panel().game_id().filter(&game_id).next().is_some()
}

/// Adds a panel. `key` must be unique within the game. Returns the panel id.
pub fn add_panel(ctx: &ReducerContext, game_id: u64, key: &str, label: &str, order: i32, audience: Audience, viewer: Option<Identity>) -> Result<u64, String> {
    if ctx.db.panel().game_id().filter(&game_id).any(|p| p.key == key) {
        return Err(format!("Panel key {:?} is already used in game {}", key, game_id));
    }
    let panel = ctx.db.panel().insert(Panel { id: 0, game_id, key: key.to_string(), label: label.to_string(), order, audience, viewer });
    Ok(panel.id)
}

/// Adds a widget to a panel after checking it: `args_json` is a JSON object, a Form's
/// `fields_json` parses as form schema v1, a Toggle names a tool.
pub fn add_widget(ctx: &ReducerContext, panel_id: u64, order: i32, spec: WidgetSpec) -> Result<(), String> {
    let panel = ctx.db.panel().id().find(panel_id).ok_or_else(|| format!("Panel {} not found", panel_id))?;
    if !matches!(serde_json::from_str::<Value>(&spec.args_json), Ok(Value::Object(_))) {
        return Err(format!("Widget {:?}: args_json must be a JSON object", spec.label));
    }
    match spec.kind {
        WidgetKind::Form => {
            parse_schema(&spec.fields_json).map_err(|e| format!("Widget {:?}: {}", spec.label, e))?;
        }
        WidgetKind::Toggle if spec.tool.is_empty() => return Err(format!("Toggle {:?} needs a tool", spec.label)),
        _ => {}
    }
    ctx.db.widget().insert(Widget {
        id: 0,
        game_id: panel.game_id,
        panel_id,
        order,
        kind: spec.kind,
        label: spec.label,
        action_id: spec.action_id,
        args_json: spec.args_json,
        fields_json: spec.fields_json,
        text: spec.text,
        enabled: spec.enabled,
        confirm: spec.confirm,
        style: spec.style,
        tool: spec.tool,
        audience: spec.audience,
        viewer: spec.viewer,
    });
    Ok(())
}

/// Updates the `text` of one widget in place, found by its panel's `key` and its `order`
/// (writes only on change). Returns whether such a widget exists. Unlike `rebuild_ui`, this keeps
/// the widget's id, so a client keeps its DOM (and any half-typed form input) for the panel.
pub fn set_widget_text(ctx: &ReducerContext, game_id: u64, panel_key: &str, order: i32, text: &str) -> bool {
    let Some(panel) = ctx.db.panel().game_id().filter(&game_id).find(|p| p.key == panel_key) else {
        return false;
    };
    let Some(w) = ctx.db.widget().game_id().filter(&game_id).find(|w| w.panel_id == panel.id && w.order == order) else {
        return false;
    };
    if w.text != text {
        ctx.db.widget().id().update(Widget { text: text.to_string(), ..w });
    }
    true
}

/// Sets one widget's `label` and fixed `args_json` in place (the widget at `order` in the panel
/// `panel_key`), writing only on change; `false` if there is no such widget. For a Button whose
/// label shows a state ("Rush: off") and whose args say what pressing it does (`{"on":true}`):
/// the widget keeps its id, so the client updates the button instead of rebuilding the panel.
pub fn set_widget_label(ctx: &ReducerContext, game_id: u64, panel_key: &str, order: i32, label: &str, args_json: &str) -> bool {
    let Some(panel) = ctx.db.panel().game_id().filter(&game_id).find(|p| p.key == panel_key) else {
        return false;
    };
    let Some(w) = ctx.db.widget().game_id().filter(&game_id).find(|w| w.panel_id == panel.id && w.order == order) else {
        return false;
    };
    if w.label != label || w.args_json != args_json {
        ctx.db.widget().id().update(Widget { label: label.to_string(), args_json: args_json.to_string(), ..w });
    }
    true
}

/// Sets a player's tool (writes only on change).
pub fn set_tool(ctx: &ReducerContext, player: &Player, tool: &str) {
    if player.tool != tool {
        ctx.db.player().id().update(Player { tool: tool.to_string(), ..player.clone() });
    }
}

/// Resets the tool of every player in the game.
pub fn reset_tools(ctx: &ReducerContext, game_id: u64) {
    let players: Vec<Player> = ctx.db.player().game_id().filter(&game_id).filter(|p| !p.tool.is_empty()).collect();
    for p in players {
        ctx.db.player().id().update(Player { tool: String::new(), ..p });
    }
}

// ---------------------------------------------------------------------------
// Views
// ---------------------------------------------------------------------------

/// A `widget` row as one viewer sees it: every widget column plus `active` (a Toggle whose
/// `tool` equals the viewer's `player.tool` in that game).
#[derive(SpacetimeType, Clone, Debug)]
pub struct MyWidget {
    pub id: u64,
    pub game_id: u64,
    pub panel_id: u64,
    pub order: i32,
    pub kind: WidgetKind,
    pub label: String,
    pub action_id: String,
    pub args_json: String,
    pub fields_json: String,
    pub text: String,
    pub enabled: bool,
    pub confirm: String,
    pub style: WidgetStyle,
    pub tool: String,
    pub audience: Audience,
    pub viewer: Option<Identity>,
    pub active: bool,
}

/// The panels visible to the caller, in every game the caller plays (clients subscribe with
/// `WHERE game_id = N`).
#[spacetimedb::view(accessor = my_panel, public, primary_key = id)]
fn my_panel(ctx: &ViewContext) -> Vec<Panel> {
    let me = ctx.sender();
    let mut out = Vec::new();
    for p in ctx.db.player().identity().filter(me) {
        let Some(game) = ctx.db.games().id().find(p.game_id) else { continue };
        out.extend(ctx.db.panel().game_id().filter(p.game_id).filter(|panel| visible_to(panel.audience, panel.viewer, me, game.owner, true)));
    }
    out
}

/// The widgets visible to the caller (the widget's and its panel's audience), with `active`.
#[spacetimedb::view(accessor = my_widget, public, primary_key = id)]
fn my_widget(ctx: &ViewContext) -> Vec<MyWidget> {
    let me = ctx.sender();
    let mut out = Vec::new();
    for p in ctx.db.player().identity().filter(me) {
        let Some(game) = ctx.db.games().id().find(p.game_id) else { continue };
        let panels: Vec<u64> = ctx
            .db
            .panel()
            .game_id()
            .filter(p.game_id)
            .filter(|panel| visible_to(panel.audience, panel.viewer, me, game.owner, true))
            .map(|panel| panel.id)
            .collect();
        for w in ctx.db.widget().game_id().filter(p.game_id) {
            if !panels.contains(&w.panel_id) || !visible_to(w.audience, w.viewer, me, game.owner, true) {
                continue;
            }
            let active = w.kind == WidgetKind::Toggle && !w.tool.is_empty() && w.tool == p.tool;
            out.push(MyWidget {
                id: w.id,
                game_id: w.game_id,
                panel_id: w.panel_id,
                order: w.order,
                kind: w.kind,
                label: w.label,
                action_id: w.action_id,
                args_json: w.args_json,
                fields_json: w.fields_json,
                text: w.text,
                enabled: w.enabled,
                confirm: w.confirm,
                style: w.style,
                tool: w.tool,
                audience: w.audience,
                viewer: w.viewer,
                active,
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// invoke
// ---------------------------------------------------------------------------

/// Runs a widget action (STEP5 contract, "Reducers"):
/// 1. the caller must play the game;
/// 2. `args_json` ≤ 4096 bytes and a JSON object (`""` = `{}`);
/// 3. an enabled widget visible to the caller (widget and panel audience) with this
///    `action_id`; a Button/Toggle's `args_json` must equal the sent args (JSON equality),
///    a Form's args must pass its schema (visible fields only, all present, typed, in bounds);
///    otherwise `Err("Action not available")` (or the form's validation error);
/// 4. the widget's fixed args override the form values;
/// 5. `Proposal{action_id, merged args, summary}` → `gate` → `on_invoke`. The summary is
///    `Ruleset::summarize` if it returns one (e.g. "End A1's activation"), else the widget label.
#[spacetimedb::reducer]
pub fn invoke(ctx: &ReducerContext, game_id: u64, action_id: String, args_json: String) -> Result<(), String> {
    let (game, player) = require_player(ctx, game_id)?;
    if args_json.len() > MAX_ARGS_BYTES {
        return Err(format!("Arguments are too long ({} bytes, max {})", args_json.len(), MAX_ARGS_BYTES));
    }
    let args: Map<String, Value> = if args_json.is_empty() {
        Map::new()
    } else {
        match serde_json::from_str::<Value>(&args_json) {
            Ok(Value::Object(m)) => m,
            _ => return Err("Arguments must be a JSON object".to_string()),
        }
    };
    let me = player.identity;
    let visible_panels: Vec<u64> = ctx
        .db
        .panel()
        .game_id()
        .filter(&game_id)
        .filter(|p| visible_to(p.audience, p.viewer, me, game.owner, true))
        .map(|p| p.id)
        .collect();
    let mut candidates: Vec<Widget> = ctx
        .db
        .widget()
        .game_id()
        .filter(&game_id)
        .filter(|w| {
            w.action_id == action_id
                && w.enabled
                && w.kind != WidgetKind::Text
                && visible_panels.contains(&w.panel_id)
                && visible_to(w.audience, w.viewer, me, game.owner, true)
        })
        .collect();
    candidates.sort_by_key(|w| w.id);
    let mut form_error: Option<String> = None;
    let mut chosen: Option<(Widget, Map<String, Value>)> = None;
    for w in candidates {
        let fixed = match serde_json::from_str::<Value>(&w.args_json) {
            Ok(Value::Object(m)) => m,
            _ => continue,
        };
        match w.kind {
            WidgetKind::Button | WidgetKind::Toggle => {
                if fixed == args {
                    chosen = Some((w, fixed));
                    break;
                }
            }
            WidgetKind::Form => {
                let validated = parse_schema(&w.fields_json).and_then(|schema| validate_args(&schema, &args));
                match validated {
                    Ok(mut merged) => {
                        for (k, v) in fixed {
                            merged.insert(k, v);
                        }
                        chosen = Some((w, merged));
                        break;
                    }
                    Err(e) => {
                        form_error.get_or_insert(e);
                    }
                }
            }
            WidgetKind::Text => {}
        }
    }
    let Some((widget, merged)) = chosen else {
        return Err(form_error.unwrap_or_else(|| "Action not available".to_string()));
    };
    let args_json = Value::Object(merged).to_string();
    let summary = ruleset(game.ruleset)
        .summarize(ctx, &game, &player, &widget.action_id, &args_json)
        .unwrap_or_else(|| widget.label.clone());
    let proposal = Proposal { action_id: widget.action_id.clone(), args_json, summary };
    match gate(ctx, &game, &player, proposal.clone())? {
        Gate::Proceed => ruleset(game.ruleset).on_invoke(ctx, &game, &player, &proposal),
        Gate::Stopped => Ok(()),
    }
}
