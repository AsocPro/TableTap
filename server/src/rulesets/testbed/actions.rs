//! `on_invoke` (docs/rulesets/TESTBED.md, "Actions"). Reached through the gate, or directly when
//! an override is approved, so every arm re-validates its replayed args against the current
//! state (RULESET_GUIDE §3.6) and returns `Err` if they no longer hold.

use serde::Deserialize;
use spacetimedb::rand::Rng;
use spacetimedb::{ReducerContext, Table};

use super::judge::{default_settings, AttackArgs, MoveArgs};
use super::rules::{self, pt};
use super::state;
use super::tables::*;
use super::{project, ui};
use super::{ATTACK_ACTION, END_ACTION, MOVE_ACTION, RESET_ACTION, SCALE, SETTINGS_ACTION, TOOL_ACTION, TOOL_ATTACK};
use crate::engine::log::log;
use crate::engine::tables::{Game, Player};
use crate::engine::types::{LogKind, Proposal};
use crate::engine::ui::set_tool;

/// How far (board units) a unit may be from a replayed move's `from` and still be "where it was".
pub const FROM_TOLERANCE: f32 = 0.5;

#[derive(Deserialize)]
struct ToolArgs {
    tool: String,
}

#[derive(Deserialize)]
struct SettingsArgs {
    move_in: f64,
    range_in: f64,
    quality: f64,
    attacks: f64,
    wounds: f64,
}

fn bad_args(action: &str, e: serde_json::Error) -> String {
    format!("Bad {} arguments: {}", action, e)
}

fn unit_in_game(ctx: &ReducerContext, game: &Game, id: u64) -> Option<TestbedUnit> {
    ctx.db.testbed_unit().id().find(id).filter(|u| u.game_id == game.id)
}

/// Re-validates a whole number setting in `min..=max`.
fn whole(name: &str, v: f64, min: u8, max: u8) -> Result<u8, String> {
    if v.is_finite() && v.fract() == 0.0 && v >= min as f64 && v <= max as f64 {
        Ok(v as u8)
    } else {
        Err(format!("{} must be a whole number {}-{}", name, min, max))
    }
}

pub fn move_summary(name: &str, inches: f32, move_in: f32) -> String {
    format!("Move {} {} (max {})", name, rules::fmt_inches(inches), rules::fmt_limit(move_in))
}

pub fn attack_summary(attacker: &str, target: &str, inches: f32) -> String {
    format!("{} attacks {} ({})", attacker, target, rules::fmt_inches(inches))
}

/// `Ruleset::summarize` for the widget actions.
pub fn summarize(ctx: &ReducerContext, game: &Game, action_id: &str, args_json: &str) -> Option<String> {
    match action_id {
        END_ACTION => {
            let active = state::turn(ctx, game.id).active_unit.and_then(|id| unit_in_game(ctx, game, id));
            Some(match active {
                Some(u) => format!("End {}'s activation", u.name),
                None => "End activation".to_string(),
            })
        }
        SETTINGS_ACTION => serde_json::from_str::<SettingsArgs>(args_json).ok().map(|a| {
            format!(
                "Settings: move {}\", range {}\", quality {}+, attacks {}, wounds {}",
                a.move_in, a.range_in, a.quality, a.attacks, a.wounds
            )
        }),
        RESET_ACTION => Some("Reset the game".to_string()),
        _ => None,
    }
}

pub fn on_invoke(ctx: &ReducerContext, game: &Game, p: &Player, pr: &Proposal) -> Result<(), String> {
    match pr.action_id.as_str() {
        MOVE_ACTION => apply_move(ctx, game, p, pr),
        ATTACK_ACTION => apply_attack(ctx, game, p, pr),
        END_ACTION => {
            let active = state::turn(ctx, game.id).active_unit.ok_or_else(|| "No activation in progress".to_string())?;
            log(ctx, game.id, Some(p.identity), LogKind::Action, pr.summary.clone(), None);
            state::end_activation(ctx, game, active)
        }
        TOOL_ACTION => {
            let args: ToolArgs = serde_json::from_str(&pr.args_json).map_err(|e| bad_args(TOOL_ACTION, e))?;
            if args.tool != TOOL_ATTACK {
                return Err(format!("Unknown tool {:?}", args.tool));
            }
            set_tool(ctx, p, if p.tool == args.tool { "" } else { TOOL_ATTACK });
            if let Some(conn) = ctx.connection_id() {
                state::release_connection(ctx, game.id, conn);
            }
            Ok(())
        }
        SETTINGS_ACTION => {
            if p.identity != game.owner {
                return Err("Only the game owner can do this".to_string());
            }
            let a: SettingsArgs = serde_json::from_str(&pr.args_json).map_err(|e| bad_args(SETTINGS_ACTION, e))?;
            let s = TestbedSettings {
                game_id: game.id,
                move_in: whole("move_in", a.move_in, 1, 12)? as f32,
                range_in: whole("range_in", a.range_in, 6, 36)? as f32,
                quality: whole("quality", a.quality, 2, 6)?,
                attacks: whole("attacks", a.attacks, 1, 6)?,
                wounds: whole("wounds", a.wounds, 1, 5)?,
            };
            if ctx.db.testbed_settings().game_id().find(game.id).is_some() {
                ctx.db.testbed_settings().game_id().update(s.clone());
            } else {
                ctx.db.testbed_settings().insert(s.clone());
            }
            // Fewer wounds: no unit keeps more than the new maximum.
            let over: Vec<TestbedUnit> = ctx.db.testbed_unit().game_id().filter(&game.id).filter(|u| u.wounds_left > s.wounds).collect();
            for u in over {
                ctx.db.testbed_unit().id().update(TestbedUnit { wounds_left: s.wounds, ..u });
            }
            project::refresh_units(ctx, game.id)?;
            ui::rebuild(ctx, game)?; // the form shows the new values
            log(ctx, game.id, Some(p.identity), LogKind::System, pr.summary.clone(), None);
            Ok(())
        }
        RESET_ACTION => {
            if p.identity != game.owner {
                return Err("Only the game owner can do this".to_string());
            }
            state::reset(ctx, game);
            project::rebuild(ctx, game)?;
            ui::rebuild(ctx, game)?;
            log(ctx, game.id, Some(p.identity), LogKind::System, "Game reset".to_string(), None);
            Ok(())
        }
        other => Err(format!("Unknown action {}", other)),
    }
}

/// `testbed.move`: the unit must still exist in this game and stand at `from` (±0.5). The
/// destination is clamped so the base stays on the board (Off mode skips the board rule).
fn apply_move(ctx: &ReducerContext, game: &Game, p: &Player, pr: &Proposal) -> Result<(), String> {
    let a: MoveArgs = serde_json::from_str(&pr.args_json).map_err(|e| bad_args(MOVE_ACTION, e))?;
    if ![a.from_x, a.from_y, a.to_x, a.to_y].iter().all(|v| v.is_finite()) {
        return Err("Coordinates must be finite numbers".to_string());
    }
    let u = unit_in_game(ctx, game, a.unit).ok_or_else(|| format!("Unit {} is gone", a.unit))?;
    if (u.x - a.from_x).abs() > FROM_TOLERANCE || (u.y - a.from_y).abs() > FROM_TOLERANCE {
        return Err(format!("{} has moved since this was proposed", u.name));
    }
    let to = rules::clamp_circle_to_board(pt(a.to_x, a.to_y), u.radius, game.board_w, game.board_h);
    let inches = rules::to_inches(rules::distance(pt(u.x, u.y), to), SCALE);
    let move_in = ctx.db.testbed_settings().game_id().find(game.id).unwrap_or_else(|| default_settings(game.id)).move_in;
    let name = u.name.clone();
    let id = u.id;
    ctx.db.testbed_unit().id().update(TestbedUnit { x: to.x, y: to.y, rushed: u.rushed || inches > move_in, ..u });
    let mut t = state::turn(ctx, game.id);
    t.active_unit = Some(id);
    state::write_turn(ctx, t);
    project::refresh_units(ctx, game.id)?;
    log(ctx, game.id, Some(p.identity), LogKind::Action, move_summary(&name, inches, move_in), None);
    Ok(())
}

/// `testbed.attack`: both units must still exist in this game. Rolls `attacks` d6; each die >=
/// `quality` takes a wound. A unit at 0 wounds is removed. Ends the attacker's activation and
/// turns the Attack tool off.
fn apply_attack(ctx: &ReducerContext, game: &Game, p: &Player, pr: &Proposal) -> Result<(), String> {
    let a: AttackArgs = serde_json::from_str(&pr.args_json).map_err(|e| bad_args(ATTACK_ACTION, e))?;
    if a.attacker == a.target {
        return Err("A unit can't attack itself".to_string());
    }
    let attacker = unit_in_game(ctx, game, a.attacker).ok_or_else(|| format!("Unit {} is gone", a.attacker))?;
    let target = unit_in_game(ctx, game, a.target).ok_or_else(|| format!("Unit {} is gone", a.target))?;
    let s = ctx.db.testbed_settings().game_id().find(game.id).unwrap_or_else(|| default_settings(game.id));
    let dice: Vec<u8> = (0..s.attacks).map(|_| ctx.rng().gen_range(1..=6u8)).collect();
    let hits = dice.iter().filter(|&&d| d >= s.quality).count() as u8;
    let left = target.wounds_left.saturating_sub(hits);
    let dice_text = dice.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(", ");
    log(
        ctx,
        game.id,
        Some(p.identity),
        LogKind::Roll,
        format!(
            "{} attacks {}: [{}] → {} hit{}, {} {}/{}",
            attacker.name,
            target.name,
            dice_text,
            hits,
            if hits == 1 { "" } else { "s" },
            target.name,
            left,
            s.wounds
        ),
        None,
    );
    let target_name = target.name.clone();
    if left == 0 {
        state::remove_unit(ctx, game.id, target.id);
        log(ctx, game.id, Some(p.identity), LogKind::Action, format!("{} is destroyed", target_name), None);
    } else {
        ctx.db.testbed_unit().id().update(TestbedUnit { wounds_left: left, ..target });
    }
    state::end_activation(ctx, game, attacker.id)?;
    set_tool(ctx, p, "");
    Ok(())
}
