//! The Testbed projection (docs/rulesets/TESTBED.md, "Scene projection"). **The only file of this
//! ruleset that calls the `engine::scene` writers**, so the scene cannot drift from the state.
//!
//! | Layer     | z   | Per entity |
//! |-----------|-----|------------|
//! | `terrain` | 10  | `entity` = terrain id: a Rectangle (centre of the rect, fill, opacity), a name Text |
//! | `units`   | 30  | `entity` = unit id: a hittable Circle (owner colour; opacity 0.45 once activated), a Text `A1 3`, a white ring while it is the `active_unit` |
//! | `ui`      | 100 | `ui_shape` only: the drag preview (`entity` = unit id) and the attack preview (`entity` = `ATTACK_ENTITY`) |

use spacetimedb::{Identity, ReducerContext};

use super::judge::{self, centre, World};
use super::rules::{self, Pt};
use super::tables::*;
use super::SCALE;
use crate::engine::scene::{self, ShapeSpec};
use crate::engine::tables::Game;
use crate::engine::types::{Point2, ShapeKind, TextAlign, TextBaseline, Verdict};

pub const TERRAIN: &str = "terrain";
pub const UNITS: &str = "units";
pub const UI: &str = "ui";

const LAYERS: [(&str, &str, i32); 3] = [(TERRAIN, "Terrain", 10), (UNITS, "Units", 30), (UI, "UI", 100)];

/// The `ui_shape` entity of a viewer's attack preview (attacker ring + LOS line). Unit ids never
/// get this high.
pub const ATTACK_ENTITY: u64 = u64::MAX;

pub const ALLOW_COLOR: &str = "#2ecc71";
pub const WARN_COLOR: &str = "#f39c12";
pub const DENY_COLOR: &str = "#e74c3c";
const ACTIVE_RING: &str = "#ffffff";
const ACTIVE_OUTLINE: &str = "#222222";
const ATTACKER_RING: &str = "#8e44ad";
const RANGE_RING: &str = "#34495e";
/// Dash (and gap) of the range rings, in board units.
const RANGE_DASH: f32 = 4.0;
const LABEL_SIZE: f32 = 11.0;
/// Unit labels are smaller so `A1 3` fits inside a 12-unit-radius base.
const UNIT_LABEL_SIZE: f32 = 9.0;

pub fn verdict_color(v: &Verdict) -> &'static str {
    match v {
        Verdict::Allow => ALLOW_COLOR,
        Verdict::Warn(_) => WARN_COLOR,
        Verdict::Deny(_) => DENY_COLOR,
    }
}

fn verdict_text(v: &Verdict) -> &str {
    match v {
        Verdict::Allow => "",
        Verdict::Warn(r) | Verdict::Deny(r) => r,
    }
}

/// The layer id for `key`, creating the three layers if they are missing.
fn layer(ctx: &ReducerContext, game_id: u64, key: &str) -> u64 {
    if let Some(id) = scene::layer_id(ctx, game_id, key) {
        return id;
    }
    let mut found = 0;
    for (k, label, z) in LAYERS {
        let id = scene::ensure_layer(ctx, game_id, k, label, z);
        if k == key {
            found = id;
        }
    }
    found
}

// ---------------------------------------------------------------------------
// Shape builders
// ---------------------------------------------------------------------------

/// Text centred on (x, y), horizontally and vertically.
fn centred_text(text: &str, x: f32, y: f32, size: f32, fill: &str) -> ShapeSpec {
    let mut s = text_at(text, x, y, size, fill);
    s.align = TextAlign::Center;
    s.baseline = TextBaseline::Middle;
    s
}

/// Text beside a circle (centre `c`, radius `r`), vertically centred on `y`: to the right of the
/// circle, or, when the circle is in the right half of the board, right-aligned to its left, so
/// the text runs towards the middle of the board and stays on it without measuring.
fn text_beside(text: &str, c: Pt, r: f32, y: f32, size: f32, fill: &str, board_w: f32) -> ShapeSpec {
    let right_half = c.x > board_w / 2.0;
    let x = if right_half { c.x - r - 4.0 } else { c.x + r + 4.0 };
    let mut s = text_at(text, x, y, size, fill);
    s.align = if right_half { TextAlign::Right } else { TextAlign::Left };
    s.baseline = TextBaseline::Middle;
    s
}

fn text_at(text: &str, x: f32, y: f32, size: f32, fill: &str) -> ShapeSpec {
    let mut s = ShapeSpec::new(ShapeKind::Text, x, y);
    s.text = text.to_string();
    s.h = size;
    s.fill = fill.to_string();
    s
}

fn ring(c: Pt, radius: f32, stroke: &str, width: f32, opacity: f32) -> ShapeSpec {
    let mut s = ShapeSpec::new(ShapeKind::Circle, c.x, c.y);
    s.w = 2.0 * radius;
    s.h = 2.0 * radius;
    s.stroke = stroke.to_string();
    s.stroke_width = width;
    s.opacity = opacity;
    s
}

fn line(a: Pt, b: Pt, stroke: &str, width: f32) -> ShapeSpec {
    let mut s = ShapeSpec::new(ShapeKind::Line, a.x, a.y);
    s.points = vec![Point2 { x: 0.0, y: 0.0 }, Point2 { x: b.x - a.x, y: b.y - a.y }];
    s.stroke = stroke.to_string();
    s.stroke_width = width;
    s
}

// ---------------------------------------------------------------------------
// Scene (everyone)
// ---------------------------------------------------------------------------

pub fn project_terrain(ctx: &ReducerContext, t: &TestbedTerrain) -> Result<(), String> {
    let l = layer(ctx, t.game_id, TERRAIN);
    let mut body = ShapeSpec::new(ShapeKind::Rectangle, t.x + t.w / 2.0, t.y + t.h / 2.0);
    body.w = t.w;
    body.h = t.h;
    body.fill = t.fill.clone();
    body.opacity = t.opacity.clamp(0.0, 1.0);
    if t.blocks_movement {
        body.stroke = "#222222".to_string();
        body.stroke_width = 2.0;
    }
    // Name centred at the top edge, inside the rect (it may spill sideways off narrow walls)
    let mut label = text_at(&t.name, t.x + t.w / 2.0, t.y + 2.0, LABEL_SIZE, "#000000");
    label.align = TextAlign::Center;
    label.baseline = TextBaseline::Top;
    scene::set_entity_shapes(ctx, t.game_id, l, t.id, vec![body, label])
}

pub fn project_unit(ctx: &ReducerContext, u: &TestbedUnit, active: bool) -> Result<(), String> {
    let l = layer(ctx, u.game_id, UNITS);
    let c = centre(u);
    let mut body = ShapeSpec::new(ShapeKind::Circle, c.x, c.y);
    body.w = 2.0 * u.radius;
    body.h = 2.0 * u.radius;
    body.fill = u.color.clone();
    body.stroke = "#222222".to_string();
    body.stroke_width = 1.5;
    body.opacity = if u.activated { 0.45 } else { 1.0 };
    body.hittable = true;
    let mut specs = vec![body, centred_text(&format!("{} {}", u.name, u.wounds_left), c.x, c.y, UNIT_LABEL_SIZE, "#000000")];
    if active {
        // White ring with a thin dark edge, so it shows on a light board too
        specs.push(ring(c, u.radius + 4.0, ACTIVE_OUTLINE, 5.0, 1.0));
        specs.push(ring(c, u.radius + 4.0, ACTIVE_RING, 3.0, 1.0));
    }
    scene::set_entity_shapes(ctx, u.game_id, l, u.id, specs)
}

/// Re-projects every unit of the game (only changed rows are written). Called after any state
/// change that can touch units or the active unit.
pub fn refresh_units(ctx: &ReducerContext, game_id: u64) -> Result<(), String> {
    let active = ctx.db.testbed_turn().game_id().find(game_id).and_then(|t| t.active_unit);
    let mut units: Vec<TestbedUnit> = ctx.db.testbed_unit().game_id().filter(&game_id).collect();
    units.sort_by_key(|u| u.id);
    for u in &units {
        project_unit(ctx, u, active == Some(u.id))?;
    }
    Ok(())
}

pub fn delete_unit_shapes(ctx: &ReducerContext, game_id: u64, unit_id: u64) {
    if let Some(l) = scene::layer_id(ctx, game_id, UNITS) {
        scene::delete_entity(ctx, l, unit_id);
    }
}

// ---------------------------------------------------------------------------
// Previews (ui_shape, one viewer)
// ---------------------------------------------------------------------------

/// The drag preview: range rings at `move_in` and 2×`move_in` around the unit, a ruler from the
/// unit to `to` labelled in inches, and a ghost at `to`, coloured by the verdict, with its reason.
pub fn show_drag_preview(ctx: &ReducerContext, viewer: Identity, w: &World, u: &TestbedUnit, to: Pt, v: &Verdict) -> Result<(), String> {
    let l = layer(ctx, u.game_id, UI);
    let color = verdict_color(v);
    let from = centre(u);
    let move_r = rules::to_board(w.settings.move_in, SCALE);
    let mut ghost = ring(to, u.radius, color, 2.0, 0.6);
    ghost.fill = color.to_string();
    let mid = Pt { x: (from.x + to.x) / 2.0, y: (from.y + to.y) / 2.0 };
    let mut move_ring = ring(from, move_r, RANGE_RING, 1.5, 0.6);
    move_ring.stroke_dash = RANGE_DASH;
    let mut rush_ring = ring(from, 2.0 * move_r, RANGE_RING, 1.0, 0.35);
    rush_ring.stroke_dash = RANGE_DASH;
    let mut specs = vec![
        move_ring,
        rush_ring,
        line(from, to, color, 2.0),
        ghost,
        centred_text(&rules::fmt_inches(judge::move_inches(u, to)), mid.x, mid.y - 10.0, LABEL_SIZE + 1.0, color),
    ];
    let reason = verdict_text(v);
    if !reason.is_empty() {
        specs.push(text_beside(reason, to, u.radius, to.y, LABEL_SIZE + 1.0, color, w.board_w));
    }
    scene::ui_set_entity_shapes(ctx, u.game_id, viewer, l, u.id, specs)
}

pub fn hide_drag_preview(ctx: &ReducerContext, game_id: u64, viewer: Identity, unit_id: u64) {
    if let Some(l) = scene::layer_id(ctx, game_id, UI) {
        scene::ui_delete_entity(ctx, viewer, l, unit_id);
    }
}

/// The attack preview: a ring around the chosen attacker and, while hovering a target, the LOS
/// line coloured by the verdict, labelled with the distance and the reason.
pub fn show_attack_preview(
    ctx: &ReducerContext,
    viewer: Identity,
    attacker: &TestbedUnit,
    target: Option<(&TestbedUnit, &Verdict)>,
    board_w: f32,
) -> Result<(), String> {
    let l = layer(ctx, attacker.game_id, UI);
    let a = centre(attacker);
    let mut specs = vec![ring(a, attacker.radius + 6.0, ATTACKER_RING, 3.0, 1.0)];
    if let Some((t, v)) = target {
        let color = verdict_color(v);
        let b = centre(t);
        specs.push(line(a, b, color, 2.0));
        let inches = rules::fmt_inches(rules::to_inches(rules::distance(a, b), SCALE));
        let reason = verdict_text(v);
        let label = if reason.is_empty() { inches } else { format!("{} {}", inches, reason) };
        specs.push(text_beside(&label, b, t.radius, b.y - t.radius, LABEL_SIZE + 1.0, color, board_w));
    }
    scene::ui_set_entity_shapes(ctx, attacker.game_id, viewer, l, ATTACK_ENTITY, specs)
}

pub fn hide_attack_preview(ctx: &ReducerContext, game_id: u64, viewer: Identity) {
    if let Some(l) = scene::layer_id(ctx, game_id, UI) {
        scene::ui_delete_entity(ctx, viewer, l, ATTACK_ENTITY);
    }
}

/// Deletes every ui shape of the game (reset).
pub fn clear_previews(ctx: &ReducerContext, game_id: u64) {
    scene::clear_ui(ctx, game_id, None);
}

// ---------------------------------------------------------------------------
// Rebuild
// ---------------------------------------------------------------------------

/// `Ruleset::rebuild_scene`: deletes the game's layers and shapes, recreates the three layers,
/// projects terrain and units (id order), then redraws the previews of drags and attackers in
/// progress (without a hover target, which only the next pointer move knows).
pub fn rebuild(ctx: &ReducerContext, game: &Game) -> Result<(), String> {
    scene::clear_scene(ctx, game.id);
    layer(ctx, game.id, TERRAIN);
    let w = World::load(ctx, game);
    for t in &w.terrain {
        project_terrain(ctx, t)?;
    }
    for u in &w.units {
        project_unit(ctx, u, w.turn.active_unit == Some(u.id))?;
    }
    let mut drags: Vec<TestbedDrag> = ctx.db.testbed_drag().game_id().filter(&game.id).collect();
    drags.sort_by_key(|d| d.unit_id);
    for d in drags {
        if let Some(u) = w.unit(d.unit_id) {
            let to = Pt { x: d.to_x, y: d.to_y };
            show_drag_preview(ctx, d.identity, &w, u, to, &judge::judge_move(&w, d.identity, u, to))?;
        }
    }
    let mut attackers: Vec<TestbedAttacker> = ctx.db.testbed_attacker().game_id().filter(&game.id).collect();
    attackers.sort_by_key(|a| a.unit_id);
    for a in attackers {
        if let Some(u) = w.unit(a.unit_id) {
            show_attack_preview(ctx, a.identity, u, None, w.board_w)?;
        }
    }
    Ok(())
}
