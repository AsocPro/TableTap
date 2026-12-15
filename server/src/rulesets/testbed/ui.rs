//! The Testbed panels (docs/rulesets/TESTBED.md, "UI"): Game (everyone) and Settings (owner).
//! The turn line changes after every activation; it is updated in place with
//! `engine::ui::set_widget_text` instead of rebuilding the panels.

use serde_json::json;
use spacetimedb::{Identity, ReducerContext};

use super::judge::default_settings;
use super::tables::*;
use super::{END_ACTION, RESET_ACTION, SETTINGS_ACTION, TOOL_ACTION, TOOL_ATTACK};
use crate::engine::auth::find_player;
use crate::engine::tables::Game;
use crate::engine::types::{Audience, WidgetStyle};
use crate::engine::ui::{add_panel, add_widget, clear_panels, set_widget_text, WidgetSpec};

pub const GAME_PANEL: &str = "game";
pub const SETTINGS_PANEL: &str = "settings";
/// `order` of the turn line in the Game panel.
const TURN_TEXT_ORDER: i32 = 10;

const RULE_LINES: [&str; 10] = [
    "R1 Only your own units act.",
    "R2 Act only on your seat's turn.",
    "R3 One activation per unit per round; finish it before the next.",
    "R4 Move up to Move in total per activation, in one or more legs; up to 2× Move is a Rush (no attack).",
    "R5 Never more than 2× Move in total.",
    "R6 No leg may pass through walls or crates, end on a unit or leave the board.",
    "R7 A unit that rushed can't attack.",
    "R8 Targets must be within Range.",
    "R9 Ruins and walls block line of sight.",
    "R10 You can't attack your own units.",
];

pub fn seat_letter(seat: u8) -> char {
    (b'A' + seat) as char
}

/// `Round 2 · Turn: <player name> (seat A)`. `leaving` is treated as already gone (`on_leave`
/// runs before the engine deletes the player row).
pub fn turn_text(ctx: &ReducerContext, game: &Game, leaving: Option<Identity>) -> String {
    let Some(turn) = ctx.db.testbed_turn().game_id().find(game.id) else {
        return String::new();
    };
    let seat = ctx.db.testbed_seat().game_id().filter(&game.id).find(|s| s.seat == turn.active_seat);
    let who = match seat {
        None => "waiting for players".to_string(),
        Some(s) => match find_player(ctx, game.id, s.identity).filter(|p| Some(p.identity) != leaving) {
            Some(p) => p.name,
            None => "(away)".to_string(),
        },
    };
    format!("Round {} · Turn: {} (seat {})", turn.round, who, seat_letter(turn.active_seat))
}

/// Updates the turn line in place (after an activation, a join or a leave).
pub fn refresh_turn_text(ctx: &ReducerContext, game: &Game, leaving: Option<Identity>) {
    set_widget_text(ctx, game.id, GAME_PANEL, TURN_TEXT_ORDER, &turn_text(ctx, game, leaving));
}

/// `Ruleset::rebuild_ui`. The Settings form's defaults are the current settings.
pub fn rebuild(ctx: &ReducerContext, game: &Game) -> Result<(), String> {
    clear_panels(ctx, game.id);
    let g = add_panel(ctx, game.id, GAME_PANEL, "Game", 10, Audience::All, None)?;
    add_widget(ctx, g, TURN_TEXT_ORDER, WidgetSpec::text(&turn_text(ctx, game, None)))?;
    // One collapsible Text widget, so End activation stays in view on a phone
    add_widget(ctx, g, 20, WidgetSpec::section("Rules (R1–R10)", &RULE_LINES.join("\n")))?;
    add_widget(
        ctx,
        g,
        40,
        WidgetSpec::toggle("Attack", TOOL_ACTION, json!({ "tool": TOOL_ATTACK }), TOOL_ATTACK)
            .help("Click your unit, then the target."),
    )?;
    add_widget(ctx, g, 50, WidgetSpec::button("End activation", END_ACTION, json!({})).style(WidgetStyle::Primary))?;

    let s = ctx.db.testbed_settings().game_id().find(game.id).unwrap_or_else(|| default_settings(game.id));
    let num = |id: &str, label: &str, value: f64, min: u32, max: u32| {
        json!({ "id": id, "type": "number", "label": label, "default": value, "min": min, "max": max, "step": 1, "integer": true })
    };
    let schema = json!({
        "v": 1,
        "submit": "Save settings",
        "fields": [
            num("move_in", "Move (inches)", s.move_in as f64, 1, 12),
            num("range_in", "Range (inches)", s.range_in as f64, 6, 36),
            num("quality", "Quality (hit on d6 ≥)", s.quality as f64, 2, 6),
            num("attacks", "Attacks (dice)", s.attacks as f64, 1, 6),
            num("wounds", "Wounds", s.wounds as f64, 1, 5),
        ]
    });
    let st = add_panel(ctx, game.id, SETTINGS_PANEL, "Settings", 20, Audience::Owner, None)?;
    add_widget(ctx, st, 10, WidgetSpec::form("Settings", SETTINGS_ACTION, schema))?;
    add_widget(
        ctx,
        st,
        20,
        WidgetSpec::button("Reset game", RESET_ACTION, json!({}))
            .style(WidgetStyle::Danger)
            .confirm("Reset the game? Units return to their start positions with full wounds."),
    )?;
    Ok(())
}
