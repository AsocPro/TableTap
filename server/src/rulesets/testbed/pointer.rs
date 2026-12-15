//! `on_pointer` (docs/rulesets/TESTBED.md, "Pointer handling").
//!
//! - No tool: drag to move. Down on a unit starts a drag; Move previews the destination (the
//!   unit stays put) coloured by `judge` (in Strict the destination is clamped to the remaining
//!   allowance, terrain and board); Up proposes `testbed.move` through the gate; Cancel
//!   drops the drag.
//! - Attack tool (switching it on preselects your active unit): Down on your own unit picks the
//!   attacker; Down on any other unit with an attacker picked proposes `testbed.attack` through the
//!   gate; Down on the attacker again does nothing; Down on empty board clears it; Move over a
//!   unit shows the LOS line coloured by `judge`. (No Escape: keys don't reach the server.)
//!
//! Idle moves (no drag, no attacker) do nothing here; the engine still updates the cursor.

use spacetimedb::{ConnectionId, ReducerContext, Table};

use super::actions::{attack_summary, move_summary, on_invoke};
use super::judge::{self, centre, AttackArgs, MoveArgs, World};
use super::project::{self, UNITS};
use super::state::{release_attacker, release_drag, release_connection};
use super::tables::*;
use super::{ATTACK_ACTION, MOVE_ACTION, SCALE, TOOL_ATTACK};
use crate::engine::enforce::gate;
use crate::engine::log::log;
use crate::engine::tables::{Game, Player};
use crate::engine::types::{EnforcementMode, Gate, LogKind, PointerEvent, PointerKind, Proposal, SceneRef};
use crate::rules::geom::clamp_to_board;
use crate::rules::movement::{clamp_move, Stop};
use crate::rules::{distance, fmt_limit, pt, Pt};

/// A drop closer than this (board units) to the unit's centre is a click, not a move.
const CLICK_SLOP: f32 = 0.5;

fn hit_unit(ctx: &ReducerContext, game: &Game, hit: &Option<SceneRef>) -> Option<TestbedUnit> {
    let h = hit.as_ref().filter(|h| h.layer_key == UNITS)?;
    ctx.db.testbed_unit().id().find(h.entity).filter(|u| u.game_id == game.id)
}

pub fn on_pointer(ctx: &ReducerContext, game: &Game, p: &Player, ev: &PointerEvent, hit: Option<SceneRef>) -> Result<(), String> {
    let conn = ctx.connection_id().ok_or_else(|| "This reducer needs a client connection".to_string())?;
    if p.tool == TOOL_ATTACK {
        attack_pointer(ctx, game, p, conn, ev, hit)
    } else {
        drag_pointer(ctx, game, p, conn, ev, hit)
    }
}

// ---------------------------------------------------------------------------
// Drag to move
// ---------------------------------------------------------------------------

/// Where the dragged unit would go for a pointer at (x, y): `pointer − grab`, clamped to the
/// board; in **Strict** also clamped along the drag by `rules::movement::clamp_move` to the
/// remaining allowance (of the declared mode), just before blocking terrain or another unit (base
/// contact) and inside the
/// board. Returns the point and, when Strict cut the drag short, a note for the preview
/// (`max 6"`, `stopped at Wall`, `stopped at B2`). Assisted and Off leave the drag open.
fn destination(game: &Game, w: &World, d: &TestbedDrag, u: &TestbedUnit, x: f32, y: f32) -> (Pt, Option<String>) {
    let raw = clamp_to_board(pt(x - d.grab_dx, y - d.grab_dy), game.board_w, game.board_h);
    if game.enforcement != EnforcementMode::Strict {
        return (raw, None);
    }
    let allowance = judge::allowance(w, u);
    let bases = judge::other_bases(w, u.id);
    let obstacles = judge::movement_obstacles(&w.terrain, &bases);
    let c = clamp_move(centre(u), raw, SCALE.to_board(allowance.remaining()), u.radius, &obstacles, (w.board_w, w.board_h));
    let note = match c.stop {
        Stop::Reached => None,
        Stop::Allowance => Some(format!("max {}", fmt_limit(allowance.limit))),
        Stop::Obstacle(name) => Some(format!("stopped at {}", name)),
        Stop::Edge => Some("stopped at the board edge".to_string()),
    };
    (c.to, note)
}

fn drag_pointer(ctx: &ReducerContext, game: &Game, p: &Player, conn: ConnectionId, ev: &PointerEvent, hit: Option<SceneRef>) -> Result<(), String> {
    let drag = ctx.db.testbed_drag().connection_id().find(conn).filter(|d| d.game_id == game.id);
    match ev.kind {
        PointerKind::Down => {
            // A missed Up must not leave an earlier drag (or attacker) behind.
            release_connection(ctx, game.id, conn);
            let Some(u) = hit_unit(ctx, game, &hit) else { return Ok(()) };
            if ctx.db.testbed_drag().unit_id().find(u.id).is_some() {
                return Err(format!("{} is being moved by another player", u.name));
            }
            let d = ctx.db.testbed_drag().insert(TestbedDrag {
                connection_id: conn,
                game_id: game.id,
                identity: p.identity,
                unit_id: u.id,
                grab_dx: ev.x - u.x,
                grab_dy: ev.y - u.y,
                to_x: u.x,
                to_y: u.y,
            });
            preview(ctx, game, &d, &u, None)
        }
        PointerKind::Move => {
            let Some(d) = drag else { return Ok(()) };
            let Some(u) = ctx.db.testbed_unit().id().find(d.unit_id) else {
                release_drag(ctx, &d);
                return Ok(());
            };
            let w = World::load(ctx, game);
            let (to, note) = destination(game, &w, &d, &u, ev.x, ev.y);
            if to.x == d.to_x && to.y == d.to_y && note.is_none() {
                return Ok(()); // unchanged (a clamped drag re-previews: its note may be new; writes are diffed)
            }
            let d = ctx.db.testbed_drag().connection_id().update(TestbedDrag { to_x: to.x, to_y: to.y, ..d });
            preview(ctx, game, &d, &u, note)
        }
        PointerKind::Up => {
            let Some(d) = drag else { return Ok(()) };
            release_drag(ctx, &d);
            let Some(u) = ctx.db.testbed_unit().id().find(d.unit_id) else { return Ok(()) };
            let w = World::load(ctx, game);
            let (to, _) = destination(game, &w, &d, &u, ev.x, ev.y);
            if distance(centre(&u), to) <= CLICK_SLOP {
                return Ok(()); // a click (or a Strict drag clamped to nothing)
            }
            let args = MoveArgs { unit: u.id, from_x: u.x, from_y: u.y, to_x: to.x, to_y: to.y, used_in: u.moved_in };
            let leg = judge::allowance(&w, &u).check(judge::move_inches(&u, to));
            let proposal = Proposal {
                action_id: MOVE_ACTION.to_string(),
                args_json: serde_json::to_string(&args).map_err(|e| e.to_string())?,
                summary: move_summary(&u.name, &leg),
            };
            commit(ctx, game, p, proposal)
        }
        PointerKind::Cancel => {
            if let Some(d) = drag {
                release_drag(ctx, &d);
            }
            Ok(())
        }
    }
}

fn preview(ctx: &ReducerContext, game: &Game, d: &TestbedDrag, u: &TestbedUnit, note: Option<String>) -> Result<(), String> {
    let w = World::load(ctx, game);
    let to = pt(d.to_x, d.to_y);
    let v = judge::judge_move(&w, d.identity, u, to);
    project::show_drag_preview(ctx, d.identity, &w, u, to, &v, note.as_deref())
}

/// Gate, then `on_invoke` on Proceed. A failing `on_invoke` is logged instead of returned, so the
/// released drag stays released (an `Err` would roll the whole pointer call back).
fn commit(ctx: &ReducerContext, game: &Game, p: &Player, proposal: Proposal) -> Result<(), String> {
    match gate(ctx, game, p, proposal.clone())? {
        Gate::Stopped => Ok(()),
        Gate::Proceed => {
            if let Err(e) = on_invoke(ctx, game, p, &proposal) {
                log(ctx, game.id, Some(p.identity), LogKind::Warning, format!("{}: {}", proposal.summary, e), None);
            }
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------
// Attack tool
// ---------------------------------------------------------------------------

fn attack_pointer(ctx: &ReducerContext, game: &Game, p: &Player, conn: ConnectionId, ev: &PointerEvent, hit: Option<SceneRef>) -> Result<(), String> {
    // A drag left over from before the tool was switched on.
    if let Some(d) = ctx.db.testbed_drag().connection_id().find(conn) {
        release_drag(ctx, &d);
    }
    let picked = ctx.db.testbed_attacker().connection_id().find(conn).filter(|a| a.game_id == game.id);
    let attacker = picked.as_ref().and_then(|a| ctx.db.testbed_unit().id().find(a.unit_id));
    let target = hit_unit(ctx, game, &hit);
    match ev.kind {
        PointerKind::Down => match (picked, attacker, target) {
            (Some(a), Some(au), Some(t)) if t.id != au.id => {
                release_attacker(ctx, &a);
                let inches = SCALE.inches_between(centre(&au), centre(&t));
                let args = AttackArgs { attacker: au.id, target: t.id };
                let proposal = Proposal {
                    action_id: ATTACK_ACTION.to_string(),
                    args_json: serde_json::to_string(&args).map_err(|e| e.to_string())?,
                    summary: attack_summary(&au.name, &t.name, inches),
                };
                commit(ctx, game, p, proposal)
            }
            // Clicking the chosen attacker again keeps it (it used to clear it, which undid the
            // preselect for anyone who clicks their unit first out of habit).
            (Some(_), Some(au), Some(t)) if t.id == au.id => Ok(()),
            (picked, _, Some(t)) if t.owner == p.identity && picked.as_ref().map_or(true, |a| a.unit_id != t.id) => {
                if let Some(a) = picked {
                    release_attacker(ctx, &a);
                }
                ctx.db.testbed_attacker().insert(TestbedAttacker { connection_id: conn, game_id: game.id, identity: p.identity, unit_id: t.id });
                project::show_attack_preview(ctx, p.identity, &World::load(ctx, game), &t, None)
            }
            (Some(a), _, _) => {
                release_attacker(ctx, &a); // empty board, or a stale attacker
                Ok(())
            }
            _ => Ok(()),
        },
        PointerKind::Move => match (picked, attacker) {
            (Some(_), Some(au)) => {
                let w = World::load(ctx, game);
                match target.filter(|t| t.id != au.id) {
                    Some(t) => {
                        let v = judge::judge_attack(&w, p.identity, &au, &t);
                        project::show_attack_preview(ctx, p.identity, &w, &au, Some((&t, &v)))
                    }
                    None => project::show_attack_preview(ctx, p.identity, &w, &au, None),
                }
            }
            (Some(a), None) => {
                release_attacker(ctx, &a);
                Ok(())
            }
            _ => Ok(()),
        },
        PointerKind::Up | PointerKind::Cancel => Ok(()),
    }
}
