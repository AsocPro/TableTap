//! The None ruleset's projection into the generic scene (docs/STEP4_SCENE_CONTRACT.md,
//! "None projection").
//!
//! **Every write to `unit`, `terrain`, `underlay` and `overlay` goes through this file**, which
//! writes the legacy row and its `scene_shape` row in the same reducer. One scene row per legacy
//! row, `entity` = the row id, `z` = 0. Only `pieces` (units) are hittable.
//!
//! Mapping (keeps the step-3 client's rendered pixels):
//!
//! | Legacy    | Scene |
//! |-----------|-------|
//! | Circle    | `x,y = position[0]`; `w = h = size[0]` |
//! | Rectangle | `x,y = position[0]` (center); `w,h = size[0], size[1]` |
//! | Line      | `x,y = position[0]`; `points = [0, position[1] − position[0]]` (the old renderer drew only the first two) |
//! | Polygon   | `x,y = position[0]`; `points = position[i] − position[0]` |
//! | Text      | `x,y = position[0]`; `h = size[0]`; `text = color`; `fill = color`; `stroke = ""` |
//!
//! Style: `fill = stroke = color`, `stroke_width = 2`; blocking terrain (`traversable = false`)
//! gets `stroke = "#000000"`, `stroke_width = 3`; `opacity = 1`, `scale = 1`, `rotation = 0`,
//! `font = ""`. A missing size value is 0. Legacy colors are not length-checked, so a color
//! longer than the scene limit (64 characters, never a valid CSS color) becomes `""`, and Text
//! longer than 500 characters is cut to 500.

use spacetimedb::{Identity, ReducerContext, Table};

use super::tables::*;
use crate::engine::scene::{self, ShapeSpec, MAX_STYLE_CHARS, MAX_TEXT_CHARS};
use crate::engine::tables::Game;
use crate::engine::types::{Point2, ShapeKind};

pub const TERRAIN: &str = "terrain";
pub const UNDERLAY: &str = "underlay";
pub const PIECES: &str = "pieces";
pub const OVERLAY: &str = "overlay";
pub const UI: &str = "ui";

/// (key, label, z), drawn in ascending z: the order of the step-3 canvases.
const LAYERS: [(&str, &str, i32); 5] = [
    (TERRAIN, "Terrain", 10),
    (UNDERLAY, "Underlay", 20),
    (PIECES, "Pieces", 30),
    (OVERLAY, "Overlay", 40),
    (UI, "UI", 100),
];

/// Drag box: padding around the unit's bounding box, and its stroke colors.
const DRAG_BOX_PAD: f32 = 4.0;
const DRAG_BOX_OK: &str = "#2196f3";
const DRAG_BOX_BLOCKED: &str = "#e53935";

/// The layer id for `key`, creating the game's None layers if they are missing.
pub fn layer(ctx: &ReducerContext, game_id: u64, key: &str) -> u64 {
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

fn style_color(color: &str) -> String {
    if color.chars().count() <= MAX_STYLE_CHARS {
        color.to_string()
    } else {
        String::new()
    }
}

/// The scene shape for one legacy row.
fn spec(shape_type: &ShapeType, size: &[u32], color: &str, position: &[Position], blocking: bool, hittable: bool) -> Result<ShapeSpec, String> {
    let first = position.first().ok_or_else(|| "Shape has no position".to_string())?;
    let (ox, oy) = (first.x as f32, first.y as f32);
    let size_at = |i: usize| size.get(i).copied().unwrap_or(0) as f32;
    let rel = |p: &Position| Point2 { x: p.x as f32 - ox, y: p.y as f32 - oy };
    let kind = match shape_type {
        ShapeType::Circle => ShapeKind::Circle,
        ShapeType::Rectangle => ShapeKind::Rectangle,
        ShapeType::Line => ShapeKind::Line,
        ShapeType::Polygon => ShapeKind::Polygon,
        ShapeType::Text => ShapeKind::Text,
    };
    let mut s = ShapeSpec::new(kind, ox, oy);
    s.fill = style_color(color);
    s.stroke = style_color(color);
    s.stroke_width = 2.0;
    if blocking {
        s.stroke = "#000000".to_string();
        s.stroke_width = 3.0;
    }
    s.hittable = hittable;
    match shape_type {
        ShapeType::Circle => {
            s.w = size_at(0);
            s.h = size_at(0);
        }
        ShapeType::Rectangle => {
            s.w = size_at(0);
            s.h = size_at(1);
        }
        ShapeType::Line => s.points = position.iter().take(2).map(rel).collect(),
        ShapeType::Polygon => s.points = position.iter().map(rel).collect(),
        ShapeType::Text => {
            s.h = size_at(0);
            s.text = color.chars().take(MAX_TEXT_CHARS).collect();
            s.stroke = String::new();
        }
    }
    Ok(s)
}

fn project_unit(ctx: &ReducerContext, u: &Unit) -> Result<(), String> {
    let l = layer(ctx, u.game_id, PIECES);
    scene::set_entity_shapes(ctx, u.game_id, l, u.id, vec![spec(&u.shape_type, &u.size, &u.color, &u.position, false, true)?])
}

fn project_terrain(ctx: &ReducerContext, t: &Terrain) -> Result<(), String> {
    let l = layer(ctx, t.game_id, TERRAIN);
    scene::set_entity_shapes(ctx, t.game_id, l, t.id, vec![spec(&t.shape_type, &t.size, &t.color, &t.position, !t.traversable, false)?])
}

fn project_underlay(ctx: &ReducerContext, u: &Underlay) -> Result<(), String> {
    let l = layer(ctx, u.game_id, UNDERLAY);
    scene::set_entity_shapes(ctx, u.game_id, l, u.id, vec![spec(&u.shape_type, &u.size, &u.color, &u.position, false, false)?])
}

fn project_overlay(ctx: &ReducerContext, o: &Overlay) -> Result<(), String> {
    let l = layer(ctx, o.game_id, OVERLAY);
    scene::set_entity_shapes(ctx, o.game_id, l, o.id, vec![spec(&o.shape_type, &o.size, &o.color, &o.position, false, false)?])
}

// ---------------------------------------------------------------------------
// Writes to the legacy tables
// ---------------------------------------------------------------------------

pub fn insert_unit(ctx: &ReducerContext, row: Unit) -> Result<Unit, String> {
    let u = ctx.db.unit().insert(row);
    project_unit(ctx, &u)?;
    Ok(u)
}

pub fn insert_terrain(ctx: &ReducerContext, row: Terrain) -> Result<Terrain, String> {
    let t = ctx.db.terrain().insert(row);
    project_terrain(ctx, &t)?;
    Ok(t)
}

pub fn insert_underlay(ctx: &ReducerContext, row: Underlay) -> Result<Underlay, String> {
    let u = ctx.db.underlay().insert(row);
    project_underlay(ctx, &u)?;
    Ok(u)
}

pub fn insert_overlay(ctx: &ReducerContext, row: Overlay) -> Result<Overlay, String> {
    let o = ctx.db.overlay().insert(row);
    project_overlay(ctx, &o)?;
    Ok(o)
}

/// Stores a moved unit and moves its scene row to the new `position[0]`.
pub fn move_unit(ctx: &ReducerContext, unit: Unit) -> Result<Unit, String> {
    let u = ctx.db.unit().id().update(unit);
    let first = u.position.first().ok_or_else(|| format!("Unit {} has no position", u.id))?;
    let l = layer(ctx, u.game_id, PIECES);
    scene::move_entity(ctx, l, u.id, first.x as f32, first.y as f32)?;
    Ok(u)
}

pub fn delete_unit(ctx: &ReducerContext, game_id: u64, id: u64) {
    ctx.db.unit().id().delete(id);
    if let Some(l) = scene::layer_id(ctx, game_id, PIECES) {
        scene::delete_entity(ctx, l, id);
    }
}

pub fn delete_terrain(ctx: &ReducerContext, game_id: u64, id: u64) {
    ctx.db.terrain().id().delete(id);
    if let Some(l) = scene::layer_id(ctx, game_id, TERRAIN) {
        scene::delete_entity(ctx, l, id);
    }
}

pub fn delete_underlay(ctx: &ReducerContext, game_id: u64, id: u64) {
    ctx.db.underlay().id().delete(id);
    if let Some(l) = scene::layer_id(ctx, game_id, UNDERLAY) {
        scene::delete_entity(ctx, l, id);
    }
}

pub fn delete_overlay(ctx: &ReducerContext, game_id: u64, id: u64) {
    ctx.db.overlay().id().delete(id);
    if let Some(l) = scene::layer_id(ctx, game_id, OVERLAY) {
        scene::delete_entity(ctx, l, id);
    }
}

// ---------------------------------------------------------------------------
// Drag feedback (ui layer, seen only by the dragging identity)
// ---------------------------------------------------------------------------

/// Axis-aligned bounds (min_x, min_y, max_x, max_y) of a unit as the old renderer drew it.
fn unit_bounds(u: &Unit) -> Option<(f32, f32, f32, f32)> {
    let first = u.position.first()?;
    let (cx, cy) = (first.x as f32, first.y as f32);
    let size_at = |i: usize| u.size.get(i).copied().unwrap_or(0) as f32;
    Some(match u.shape_type {
        ShapeType::Circle => {
            let r = size_at(0) / 2.0;
            (cx - r, cy - r, cx + r, cy + r)
        }
        ShapeType::Rectangle => {
            let (hw, hh) = (size_at(0) / 2.0, size_at(1) / 2.0);
            (cx - hw, cy - hh, cx + hw, cy + hh)
        }
        ShapeType::Line | ShapeType::Polygon => {
            let pts: Vec<&Position> = if matches!(u.shape_type, ShapeType::Line) { u.position.iter().take(2).collect() } else { u.position.iter().collect() };
            let xs = pts.iter().map(|p| p.x as f32);
            let ys = pts.iter().map(|p| p.y as f32);
            (
                xs.clone().fold(f32::INFINITY, f32::min),
                ys.clone().fold(f32::INFINITY, f32::min),
                xs.fold(f32::NEG_INFINITY, f32::max),
                ys.fold(f32::NEG_INFINITY, f32::max),
            )
        }
        ShapeType::Text => (cx, cy, cx, cy),
    })
}

/// Shows (or updates) `viewer`'s drag box around the unit: a Rectangle around its bounding box
/// padded by 4, no fill, stroke 2, blue, or red when `blocked`.
pub fn show_drag_box(ctx: &ReducerContext, viewer: Identity, unit: &Unit, blocked: bool) -> Result<(), String> {
    let Some((x0, y0, x1, y1)) = unit_bounds(unit) else { return Ok(()) };
    let mut s = ShapeSpec::new(ShapeKind::Rectangle, (x0 + x1) / 2.0, (y0 + y1) / 2.0);
    s.w = x1 - x0 + 2.0 * DRAG_BOX_PAD;
    s.h = y1 - y0 + 2.0 * DRAG_BOX_PAD;
    s.stroke = if blocked { DRAG_BOX_BLOCKED } else { DRAG_BOX_OK }.to_string();
    s.stroke_width = 2.0;
    let l = layer(ctx, unit.game_id, UI);
    scene::ui_set_entity_shapes(ctx, unit.game_id, viewer, l, unit.id, vec![s])
}

pub fn hide_drag_box(ctx: &ReducerContext, game_id: u64, viewer: Identity, unit_id: u64) {
    if let Some(l) = scene::layer_id(ctx, game_id, UI) {
        scene::ui_delete_entity(ctx, viewer, l, unit_id);
    }
}

// ---------------------------------------------------------------------------
// Rebuild
// ---------------------------------------------------------------------------

/// `Ruleset::rebuild_scene`: deletes the game's layer, scene_shape and ui_shape rows, recreates
/// the five layers, projects every legacy row (each table in id order) and re-draws the drag
/// box of every drag in progress.
pub fn rebuild(ctx: &ReducerContext, game: &Game) -> Result<(), String> {
    let game_id = game.id;
    scene::clear_scene(ctx, game_id);
    layer(ctx, game_id, TERRAIN);
    let mut terrains: Vec<Terrain> = ctx.db.terrain().game_id().filter(&game_id).collect();
    terrains.sort_by_key(|r| r.id);
    for t in &terrains {
        project_terrain(ctx, t)?;
    }
    let mut underlays: Vec<Underlay> = ctx.db.underlay().game_id().filter(&game_id).collect();
    underlays.sort_by_key(|r| r.id);
    for u in &underlays {
        project_underlay(ctx, u)?;
    }
    let mut units: Vec<Unit> = ctx.db.unit().game_id().filter(&game_id).collect();
    units.sort_by_key(|r| r.id);
    for u in &units {
        project_unit(ctx, u)?;
    }
    let mut overlays: Vec<Overlay> = ctx.db.overlay().game_id().filter(&game_id).collect();
    overlays.sort_by_key(|r| r.id);
    for o in &overlays {
        project_overlay(ctx, o)?;
    }
    let drags: Vec<PointerDrag> = ctx.db.pointer_drag().game_id().filter(&game_id).collect();
    for d in drags {
        if let Some(u) = units.iter().find(|u| u.id == d.unit_id) {
            show_drag_box(ctx, d.identity, u, false)?;
        }
    }
    Ok(())
}
