//! Writes to the Testbed state: board setup, seating, ending activations and resets. Every
//! function here re-projects what it changed through `project.rs` and refreshes the turn line.

use spacetimedb::{ConnectionId, Identity, ReducerContext, Table};

use super::judge::default_settings;
use super::project;
use super::tables::*;
use super::ui;
use crate::engine::log::log;
use crate::engine::tables::{Game, Player};
use crate::engine::types::LogKind;
use crate::rules::turns::{advance_turn, opening_seat, TurnAdvance};

/// Seats in a game.
pub const SEATS: u8 = 2;
/// Unit base radius in board units.
pub const UNIT_RADIUS: f32 = 12.0;
/// Colour of a unit whose owner never had a player row (should not happen).
const FALLBACK_COLOR: &str = "#888888";

/// (name, x, y, w, h, blocks_movement, blocks_los, fill, opacity), TESTBED.md "Scale and board".
const TERRAIN: [(&str, f32, f32, f32, f32, bool, bool, &str, f32); 5] = [
    ("Wall", 290.0, 120.0, 20.0, 160.0, true, true, "#555555", 1.0),
    ("Ruin", 150.0, 60.0, 80.0, 60.0, false, true, "#8b5a2b", 0.6),
    ("Ruin", 370.0, 280.0, 80.0, 60.0, false, true, "#8b5a2b", 0.6),
    ("Crates", 150.0, 280.0, 50.0, 40.0, true, false, "#c2a26b", 1.0),
    ("Crates", 400.0, 80.0, 50.0, 40.0, true, false, "#c2a26b", 1.0),
];

/// Start positions of seat 0's units; seat 1 mirrors them at x = 540.
const START_Y: [f32; 3] = [100.0, 200.0, 300.0];

fn start_x(seat: u8) -> f32 {
    if seat == 0 {
        60.0
    } else {
        540.0
    }
}

/// Settings, terrain and turn rows of a new game (the scene and UI are built by the caller).
pub fn create_board(ctx: &ReducerContext, game_id: u64) {
    if ctx.db.testbed_settings().game_id().find(game_id).is_none() {
        ctx.db.testbed_settings().insert(default_settings(game_id));
    }
    if ctx.db.testbed_turn().game_id().find(game_id).is_none() {
        ctx.db.testbed_turn().insert(TestbedTurn { game_id, round: 1, active_seat: 0, active_unit: None, rush_declared: false });
    }
    if ctx.db.testbed_terrain().game_id().filter(&game_id).next().is_none() {
        for (name, x, y, w, h, blocks_movement, blocks_los, fill, opacity) in TERRAIN {
            ctx.db.testbed_terrain().insert(TestbedTerrain {
                id: 0,
                game_id,
                name: name.to_string(),
                x,
                y,
                w,
                h,
                blocks_movement,
                blocks_los,
                fill: fill.to_string(),
                opacity,
            });
        }
    }
}

fn settings(ctx: &ReducerContext, game_id: u64) -> TestbedSettings {
    ctx.db.testbed_settings().game_id().find(game_id).unwrap_or_else(|| default_settings(game_id))
}

pub fn turn(ctx: &ReducerContext, game_id: u64) -> TestbedTurn {
    ctx.db
        .testbed_turn()
        .game_id()
        .find(game_id)
        .unwrap_or(TestbedTurn { game_id, round: 1, active_seat: 0, active_unit: None, rush_declared: false })
}

pub fn write_turn(ctx: &ReducerContext, t: TestbedTurn) {
    if ctx.db.testbed_turn().game_id().find(t.game_id).is_some() {
        ctx.db.testbed_turn().game_id().update(t);
    } else {
        ctx.db.testbed_turn().insert(t);
    }
}

fn hand_out_units(ctx: &ReducerContext, game_id: u64, owner: Identity, seat: u8, color: &str) {
    let wounds = settings(ctx, game_id).wounds;
    for (i, y) in START_Y.iter().enumerate() {
        ctx.db.testbed_unit().insert(TestbedUnit {
            id: 0,
            game_id,
            owner,
            seat,
            name: format!("{}{}", ui::seat_letter(seat), i + 1),
            x: start_x(seat),
            y: *y,
            radius: UNIT_RADIUS,
            wounds_left: wounds,
            activated: false,
            rushed: false,
            color: color.to_string(),
            moved_in: 0.0,
        });
    }
}

/// `on_join`: a returning player keeps their seat (their units take their current colour); a new
/// player gets the next free seat and three units while seats are left; later joiners spectate.
pub fn seat_player(ctx: &ReducerContext, game: &Game, p: &Player) -> Result<(), String> {
    let seats: Vec<TestbedSeat> = ctx.db.testbed_seat().game_id().filter(&game.id).collect();
    if seats.iter().any(|s| s.identity == p.identity) {
        let mine: Vec<TestbedUnit> = ctx.db.testbed_unit().game_id().filter(&game.id).filter(|u| u.owner == p.identity && u.color != p.color).collect();
        for u in mine {
            ctx.db.testbed_unit().id().update(TestbedUnit { color: p.color.clone(), ..u });
        }
    } else if let Some(seat) = (0..SEATS).find(|n| !seats.iter().any(|s| s.seat == *n)) {
        ctx.db.testbed_seat().insert(TestbedSeat { id: 0, game_id: game.id, identity: p.identity, seat });
        hand_out_units(ctx, game.id, p.identity, seat, &p.color);
        log(ctx, game.id, Some(p.identity), LogKind::System, format!("{} takes seat {}", p.name, ui::seat_letter(seat)), None);
    }
    project::refresh_units(ctx, game.id)?;
    ui::refresh_turn_text(ctx, game, None);
    Ok(())
}

/// Deletes a unit, its shapes and any drag or attacker choice that refers to it.
pub fn remove_unit(ctx: &ReducerContext, game_id: u64, unit_id: u64) {
    if let Some(d) = ctx.db.testbed_drag().unit_id().find(unit_id) {
        release_drag(ctx, &d);
    }
    let pickers: Vec<TestbedAttacker> = ctx.db.testbed_attacker().game_id().filter(&game_id).filter(|a| a.unit_id == unit_id).collect();
    for a in pickers {
        release_attacker(ctx, &a);
    }
    ctx.db.testbed_unit().id().delete(unit_id);
    project::delete_unit_shapes(ctx, game_id, unit_id);
    let mut t = turn(ctx, game_id);
    if t.active_unit == Some(unit_id) {
        t.active_unit = None;
        t.rush_declared = false;
        write_turn(ctx, t);
    }
}

/// Ends `unit_id`'s activation (TESTBED.md "Ending an activation"): mark it activated, clear
/// `rushed`, `moved_in`, `active_unit` and the declared rush; pass the turn on, or keep it, or start a new round.
pub fn end_activation(ctx: &ReducerContext, game: &Game, unit_id: u64) -> Result<(), String> {
    let mut t = turn(ctx, game.id);
    let mut this_seat = t.active_seat;
    if let Some(u) = ctx.db.testbed_unit().id().find(unit_id).filter(|u| u.game_id == game.id) {
        this_seat = u.seat;
        ctx.db.testbed_unit().id().update(TestbedUnit { activated: true, rushed: false, moved_in: 0.0, ..u });
    }
    if t.active_unit == Some(unit_id) {
        t.active_unit = None;
    }
    t.rush_declared = false;
    let units: Vec<TestbedUnit> = ctx.db.testbed_unit().game_id().filter(&game.id).collect();
    let mut unactivated = vec![0u32; SEATS as usize];
    let mut alive = vec![0u32; SEATS as usize];
    for u in &units {
        if let Some(slot) = alive.get_mut(u.seat as usize) {
            *slot += 1;
            if !u.activated {
                unactivated[u.seat as usize] += 1;
            }
        }
    }
    match advance_turn(this_seat as usize, &unactivated) {
        TurnAdvance::Pass(seat) => t.active_seat = seat as u8,
        TurnAdvance::Stay => t.active_seat = this_seat,
        TurnAdvance::NewRound if units.is_empty() => {}
        TurnAdvance::NewRound => {
            t.round += 1;
            t.active_seat = opening_seat(&alive) as u8;
            for u in units.into_iter().filter(|u| u.activated || u.rushed || u.moved_in != 0.0) {
                ctx.db.testbed_unit().id().update(TestbedUnit { activated: false, rushed: false, moved_in: 0.0, ..u });
            }
            log(ctx, game.id, None, LogKind::System, format!("Round {}", t.round), None);
        }
    }
    write_turn(ctx, t);
    project::refresh_units(ctx, game.id)?;
    ui::refresh_turn_text(ctx, game, None);
    Ok(())
}

/// `testbed.reset`: every seated player's three units back at their start positions with full
/// wounds (destroyed units come back), round 1, seat 0 to act, drags, attackers, previews and
/// tools cleared. Then the scene and the UI are rebuilt.
pub fn reset(ctx: &ReducerContext, game: &Game) {
    let drags: Vec<ConnectionId> = ctx.db.testbed_drag().game_id().filter(&game.id).map(|d| d.connection_id).collect();
    for c in drags {
        ctx.db.testbed_drag().connection_id().delete(c);
    }
    let attackers: Vec<ConnectionId> = ctx.db.testbed_attacker().game_id().filter(&game.id).map(|a| a.connection_id).collect();
    for c in attackers {
        ctx.db.testbed_attacker().connection_id().delete(c);
    }
    project::clear_previews(ctx, game.id);
    crate::engine::ui::reset_tools(ctx, game.id);
    let old: Vec<TestbedUnit> = ctx.db.testbed_unit().game_id().filter(&game.id).collect();
    let mut seats: Vec<TestbedSeat> = ctx.db.testbed_seat().game_id().filter(&game.id).collect();
    seats.sort_by_key(|s| s.seat);
    for u in &old {
        ctx.db.testbed_unit().id().delete(u.id);
    }
    for s in seats {
        let color = crate::engine::auth::find_player(ctx, game.id, s.identity)
            .map(|p| p.color)
            .or_else(|| old.iter().find(|u| u.owner == s.identity).map(|u| u.color.clone()))
            .unwrap_or_else(|| FALLBACK_COLOR.to_string());
        hand_out_units(ctx, game.id, s.identity, s.seat, &color);
    }
    write_turn(ctx, TestbedTurn { game_id: game.id, round: 1, active_seat: 0, active_unit: None, rush_declared: false });
}

pub fn release_drag(ctx: &ReducerContext, d: &TestbedDrag) {
    ctx.db.testbed_drag().connection_id().delete(d.connection_id);
    project::hide_drag_preview(ctx, d.game_id, d.identity, d.unit_id);
}

pub fn release_attacker(ctx: &ReducerContext, a: &TestbedAttacker) {
    ctx.db.testbed_attacker().connection_id().delete(a.connection_id);
    project::hide_attack_preview(ctx, a.game_id, a.identity);
}

/// `on_release`: this connection's drag and attacker choice in this game, with their previews.
pub fn release_connection(ctx: &ReducerContext, game_id: u64, conn: ConnectionId) {
    if let Some(d) = ctx.db.testbed_drag().connection_id().find(conn).filter(|d| d.game_id == game_id) {
        release_drag(ctx, &d);
    }
    if let Some(a) = ctx.db.testbed_attacker().connection_id().find(conn).filter(|a| a.game_id == game_id) {
        release_attacker(ctx, &a);
    }
}
