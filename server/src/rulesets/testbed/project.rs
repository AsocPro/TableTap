//! The Testbed projection (docs/rulesets/TESTBED.md, "Scene projection"). **The only file of this
//! ruleset that calls the `engine::scene` writers**, so the scene cannot drift from the state.
//!
//! | Layer     | z   | Per entity |
//! |-----------|-----|------------|
//! | `terrain` | 10  | `entity` = terrain id: a Rectangle (centre of the rect, fill, opacity), a name Text |
//! | `units`   | 30  | `entity` = unit id: a hittable Circle (owner colour; opacity 0.45 once activated), a Text `A1 3`, a white ring while it is the `active_unit` |
//! | `ui`      | 100 | `ui_shape` only: the drag preview (`entity` = unit id; labelled move rings) and the attack preview (`entity` = `ATTACK_ENTITY`: attacker ring, labelled range ring, legal-target rings, LOS line) |

use spacetimedb::{Identity, ReducerContext};

use super::judge::{self, centre, World};
use super::tables::*;
use super::SCALE;
use crate::engine::scene::{self, ShapeSpec};
use crate::engine::tables::Game;
use crate::engine::types::{ShapeKind, TextAlign, TextBaseline, Verdict};
use crate::rules::preview::{centred_text, ghost, labels_beside_leg, los_line, range_ring, ring, ring_label, ruler, text_at, verdict_color, verdict_reason, ALLOW_COLOR};
use crate::rules::{fmt_inches, fmt_limit, Pt};

pub const TERRAIN: &str = "terrain";
pub const UNITS: &str = "units";
pub const UI: &str = "ui";

const LAYERS: [(&str, &str, i32); 3] = [(TERRAIN, "Terrain", 10), (UNITS, "Units", 30), (UI, "UI", 100)];

/// The `ui_shape` entity of a viewer's attack preview (attacker ring + LOS line). Unit ids never
/// get this high.
pub const ATTACK_ENTITY: u64 = u64::MAX;

const ACTIVE_RING: &str = "#ffffff";
const ACTIVE_OUTLINE: &str = "#222222";
const ATTACKER_RING: &str = "#8e44ad";
const RANGE_RING: &str = "#34495e";
/// Dash (and gap) of the range rings, in board units.
const RANGE_DASH: f32 = 4.0;
/// The attack range ring (R8): orange, long dashes, so it never reads as a movement ring.
const ATTACK_RANGE_RING: &str = "#e67e22";
const ATTACK_RANGE_DASH: f32 = 12.0;
/// Size of the ring labels (`move 6"`, `rush 12"`, `range 24"`).
const RING_LABEL_SIZE: f32 = 10.0;
const LABEL_SIZE: f32 = 11.0;
/// Unit labels are smaller so `A1 3` fits inside a 12-unit-radius base.
const UNIT_LABEL_SIZE: f32 = 9.0;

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

/// The drag preview, from the unit's current centre: dashed range rings at the *remaining*
/// normal and rush allowance (a ring that is used up is not drawn; a declared rush has one), a ruler to `to` labelled
/// with the leg and the activation's total (`3.0" (total 6.0" / 6")`), and a ghost at `to`,
/// coloured by the verdict; the ruler label, the reason and `note` (Strict clamp) are stacked beside
/// the ghost, offset perpendicular to the leg (`labels_beside_leg`).
pub fn show_drag_preview(
    ctx: &ReducerContext,
    viewer: Identity,
    w: &World,
    u: &TestbedUnit,
    to: Pt,
    v: &Verdict,
    note: Option<&str>,
) -> Result<(), String> {
    let l = layer(ctx, u.game_id, UI);
    let color = verdict_color(v);
    let from = centre(u);
    let allowance = judge::allowance(w, u);
    let mut specs = Vec::new();
    // With a declared rush the two are the same ring (2× Move left), drawn once.
    // Labelled `move 6"` / `rush 12"` (what is left), so they don't read as the attack range.
    let (normal, max) = (allowance.remaining(), allowance.remaining_max());
    let board = (w.board_w, w.board_h);
    let normal_word = if allowance.extended.is_none() && allowance.limit > w.settings.move_in { "rush" } else { "move" };
    if normal > 0.0 {
        let r = SCALE.to_board(normal);
        specs.push(range_ring(from, r, RANGE_RING, 1.5, 0.6, RANGE_DASH));
        specs.push(ring_label(from, r, &format!("{} {}", normal_word, fmt_limit(normal)), RING_LABEL_SIZE, RANGE_RING, board));
    }
    if max > normal {
        let r = SCALE.to_board(max);
        specs.push(range_ring(from, r, RANGE_RING, 1.0, 0.35, RANGE_DASH));
        specs.push(ring_label(from, r, &format!("rush {}", fmt_limit(max)), RING_LABEL_SIZE, RANGE_RING, board));
    }
    let leg = allowance.check(judge::move_inches(u, to));
    let [ruler_line, ruler_label] = ruler(from, to, &judge::leg_label(&leg), color, LABEL_SIZE + 1.0);
    specs.extend([ruler_line, ghost(to, u.radius, color)]);
    // Ruler label, reason and Strict note stacked beside the ghost, off the ruler line.
    let mut lines = vec![(ruler_label.text.as_str(), LABEL_SIZE + 1.0)];
    let reason = verdict_reason(v);
    if !reason.is_empty() {
        lines.push((reason, LABEL_SIZE + 1.0));
    }
    if let Some(note) = note {
        lines.push((note, LABEL_SIZE));
    }
    specs.extend(labels_beside_leg(from, to, u.radius, &lines, color, (w.board_w, w.board_h)));
    scene::ui_set_entity_shapes(ctx, u.game_id, viewer, l, u.id, specs)
}

pub fn hide_drag_preview(ctx: &ReducerContext, game_id: u64, viewer: Identity, unit_id: u64) {
    if let Some(l) = scene::layer_id(ctx, game_id, UI) {
        scene::ui_delete_entity(ctx, viewer, l, unit_id);
    }
}

/// The attack preview: a ring around the chosen attacker, its attack range (R8, centre to centre)
/// as a labelled orange ring, a green ring on every enemy unit `judge_attack` would allow right now
/// (in range, line of sight, attacker may act), and, while hovering a target, the LOS line
/// coloured by the verdict, labelled with the distance and the reason.
pub fn show_attack_preview(
    ctx: &ReducerContext,
    viewer: Identity,
    w: &World,
    attacker: &TestbedUnit,
    target: Option<(&TestbedUnit, &Verdict)>,
) -> Result<(), String> {
    let l = layer(ctx, attacker.game_id, UI);
    let a = centre(attacker);
    let range = SCALE.to_board(w.settings.range_in);
    let mut specs = vec![
        ring(a, attacker.radius + 6.0, ATTACKER_RING, 3.0, 1.0),
        range_ring(a, range, ATTACK_RANGE_RING, 1.5, 0.85, ATTACK_RANGE_DASH),
        ring_label(a, range, &format!("range {}", fmt_limit(w.settings.range_in)), RING_LABEL_SIZE, ATTACK_RANGE_RING, (w.board_w, w.board_h)),
    ];
    for t in w.units.iter().filter(|t| t.owner != attacker.owner) {
        if matches!(judge::judge_attack(w, viewer, attacker, t), Verdict::Allow) {
            specs.push(ring(centre(t), t.radius + 5.0, ALLOW_COLOR, 2.0, 0.9));
        }
    }
    if let Some((t, v)) = target {
        let b = centre(t);
        let inches = fmt_inches(SCALE.inches_between(a, b));
        let reason = verdict_reason(v);
        let label = if reason.is_empty() { inches } else { format!("{} {}", inches, reason) };
        specs.extend(los_line(a, b, t.radius, &label, verdict_color(v), LABEL_SIZE + 1.0, w.board_w));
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
            show_drag_preview(ctx, d.identity, &w, u, to, &judge::judge_move(&w, d.identity, u, to), None)?;
        }
    }
    let mut attackers: Vec<TestbedAttacker> = ctx.db.testbed_attacker().game_id().filter(&game.id).collect();
    attackers.sort_by_key(|a| a.unit_id);
    for a in attackers {
        if let Some(u) = w.unit(a.unit_id) {
            show_attack_preview(ctx, a.identity, &w, u, None)?;
        }
    }
    Ok(())
}
