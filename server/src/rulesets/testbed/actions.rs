//! `on_invoke` (docs/rulesets/TESTBED.md, "Actions"). Reached through the gate, or directly when
//! an override is approved, so every arm re-validates its replayed args against the current
//! state (RULESET_GUIDE §3.6) and returns `Err` if they no longer hold.

use serde::Deserialize;
use spacetimedb::{ConnectionId, ReducerContext, Table};

use super::judge::{self, default_settings, leg_label, AttackArgs, MoveArgs, RushArgs, World};
use super::state;
use super::tables::*;
use super::{project, ui};
use super::{ATTACK_ACTION, END_ACTION, MOVE_ACTION, RESET_ACTION, RUSH_ACTION, SCALE, SETTINGS_ACTION, TOOL_ACTION, TOOL_ATTACK};
use crate::engine::log::log;
use crate::engine::tables::{Game, Player};
use crate::engine::types::{LogKind, Proposal};
use crate::engine::ui::set_tool;
use crate::rules::dice::roll_pool;
use crate::rules::geom::clamp_circle_to_board;
use crate::rules::movement::LegCheck;
use crate::rules::{fmt_inches, pt};

/// How far (board units) a unit may be from a replayed move's `from` and still be "where it was".
pub const FROM_TOLERANCE: f32 = 0.5;
/// How far (inches) a unit's `moved_in` may differ from a replayed move's `used_in`.
pub const USED_TOLERANCE: f32 = 0.01;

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

/// `Move A1 3.0" (total 6.0" / 6")`: the leg, the activation's total and the limit.
pub fn move_summary(name: &str, c: &LegCheck) -> String {
    format!("Move {} {}", name, leg_label(c))
}

/// `Declare a rush (A1)` / `Cancel the rush (A1)`; no name before the seat's next move.
pub fn rush_summary(on: bool, unit: Option<&str>) -> String {
    let what = if on { "Declare a rush" } else { "Cancel the rush" };
    match unit {
        Some(n) => format!("{} ({})", what, n),
        None => what.to_string(),
    }
}

pub fn attack_summary(attacker: &str, target: &str, inches: f32) -> String {
    format!("{} attacks {} ({})", attacker, target, fmt_inches(inches))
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
        RUSH_ACTION => serde_json::from_str::<RushArgs>(args_json).ok().map(|a| {
            let active = state::turn(ctx, game.id).active_unit.and_then(|id| unit_in_game(ctx, game, id));
            rush_summary(a.on, active.as_ref().map(|u| u.name.as_str()))
        }),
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
        RUSH_ACTION => {
            let a: RushArgs = serde_json::from_str(&pr.args_json).map_err(|e| bad_args(RUSH_ACTION, e))?;
            let mut t = state::turn(ctx, game.id);
            if t.rush_declared == a.on {
                return Ok(()); // already so (a replay or a double click)
            }
            t.rush_declared = a.on;
            state::write_turn(ctx, t);
            ui::refresh_rush_button(ctx, game);
            log(ctx, game.id, Some(p.identity), LogKind::Action, pr.summary.clone(), None);
            Ok(())
        }
        TOOL_ACTION => {
            let args: ToolArgs = serde_json::from_str(&pr.args_json).map_err(|e| bad_args(TOOL_ACTION, e))?;
            if args.tool != TOOL_ATTACK {
                return Err(format!("Unknown tool {:?}", args.tool));
            }
            let on = p.tool != args.tool;
            set_tool(ctx, p, if on { TOOL_ATTACK } else { "" });
            if let Some(conn) = ctx.connection_id() {
                state::release_connection(ctx, game.id, conn);
                if on {
                    preselect_attacker(ctx, game, p, conn)?;
                }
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

/// `testbed.move`: the unit must still exist in this game, stand at `from` (±0.5) and have the
/// `moved_in` it had when proposed (else the replay is stale). The destination is clamped so the
/// base stays on the board (Off mode skips the board rule). The leg is added to `moved_in`, read
/// from the stored row, and `rushed` is set once the total passes `move_in` (declared or not).
/// Attack tool switched on: the caller's own `active_unit`, if any, becomes this connection's
/// attacker at once (ring, range and targets shown). Clicks keep their meaning (another own unit
/// re-picks; an enemy proposes the attack, judged as usual).
fn preselect_attacker(ctx: &ReducerContext, game: &Game, p: &Player, conn: ConnectionId) -> Result<(), String> {
    let w = World::load(ctx, game);
    let Some(u) = w.turn.active_unit.and_then(|id| w.unit(id)).filter(|u| u.owner == p.identity) else {
        return Ok(());
    };
    ctx.db.testbed_attacker().insert(TestbedAttacker { connection_id: conn, game_id: game.id, identity: p.identity, unit_id: u.id });
    project::show_attack_preview(ctx, p.identity, &w, u, None)
}

fn apply_move(ctx: &ReducerContext, game: &Game, p: &Player, pr: &Proposal) -> Result<(), String> {
    let a: MoveArgs = serde_json::from_str(&pr.args_json).map_err(|e| bad_args(MOVE_ACTION, e))?;
    if ![a.from_x, a.from_y, a.to_x, a.to_y, a.used_in].iter().all(|v| v.is_finite()) {
        return Err("Coordinates must be finite numbers".to_string());
    }
    let u = unit_in_game(ctx, game, a.unit).ok_or_else(|| format!("Unit {} is gone", a.unit))?;
    if (u.x - a.from_x).abs() > FROM_TOLERANCE || (u.y - a.from_y).abs() > FROM_TOLERANCE || (u.moved_in - a.used_in).abs() > USED_TOLERANCE {
        return Err(format!("{} has moved since this was proposed", u.name));
    }
    let to = clamp_circle_to_board(pt(a.to_x, a.to_y), u.radius, game.board_w, game.board_h);
    let w = World::load(ctx, game);
    let c = judge::allowance(&w, &u).check(SCALE.inches_between(pt(u.x, u.y), to));
    let summary = move_summary(&u.name, &c);
    let id = u.id;
    ctx.db.testbed_unit().id().update(TestbedUnit { x: to.x, y: to.y, rushed: u.rushed || judge::past_move(&w, c.total), moved_in: c.total, ..u });
    let mut t = state::turn(ctx, game.id);
    t.active_unit = Some(id);
    state::write_turn(ctx, t);
    project::refresh_units(ctx, game.id)?;
    log(ctx, game.id, Some(p.identity), LogKind::Action, summary, None);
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
    let pool = roll_pool(&mut ctx.rng(), s.attacks as u32, s.quality);
    let hits = pool.hits().min(u8::MAX as u32) as u8;
    let left = target.wounds_left.saturating_sub(hits);
    log(
        ctx,
        game.id,
        Some(p.identity),
        LogKind::Roll,
        format!("{} attacks {}: {}, {} {}/{}", attacker.name, target.name, pool.summary(), target.name, left, s.wounds),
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
