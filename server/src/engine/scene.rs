//! The generic scene (docs/STEP4_SCENE_CONTRACT.md): layers, shapes, per-viewer ui shapes,
//! hit testing and snapshots. Rulesets project their private state into these tables; the
//! client renders only them.
//!
//! All writes to `layer`, `scene_shape`, `ui_shape`, `snapshot` and `snapshot_shape` go through
//! this module. Rows are updated in place and written only when a value changed.

use spacetimedb::{Identity, ReducerContext, Table, ViewContext};

use super::tables::*;
use super::types::{Point2, SceneRef, ShapeKind, TextAlign, TextBaseline};

/// Most local points of one shape.
pub const MAX_POINTS: usize = 64;
/// Longest `fill`, `stroke` and `font`, in characters.
pub const MAX_STYLE_CHARS: usize = 64;
/// Longest `text`, in characters.
pub const MAX_TEXT_CHARS: usize = 500;
/// Snapshots kept per game; taking one more deletes the oldest.
pub const MAX_SNAPSHOTS: usize = 100;
/// Minimum reach of a line hit, in board units (before dividing by `scale`).
const LINE_HIT_SLOP: f32 = 3.0;

/// The visual columns of a shape (everything except id, game, viewer, layer and entity).
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeSpec {
    pub z: i32,
    pub kind: ShapeKind,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale: f32,
    pub points: Vec<Point2>,
    pub w: f32,
    pub h: f32,
    pub fill: String,
    pub stroke: String,
    pub stroke_width: f32,
    pub opacity: f32,
    pub text: String,
    pub font: String,
    pub hittable: bool,
    /// Text: horizontal alignment at (x, y); `Left` by default.
    pub align: TextAlign,
    /// Text: vertical anchor at (x, y); `Alphabetic` (baseline) by default.
    pub baseline: TextBaseline,
    /// Stroke dash length (and gap) in local units; 0 = solid.
    pub stroke_dash: f32,
}

impl ShapeSpec {
    /// A shape of `kind` at (x, y): z 0, no rotation, scale 1, opacity 1, no points, size 0, no
    /// fill or stroke, not hittable, left/alphabetic text, solid stroke.
    pub fn new(kind: ShapeKind, x: f32, y: f32) -> Self {
        ShapeSpec {
            z: 0,
            kind,
            x,
            y,
            rotation: 0.0,
            scale: 1.0,
            points: Vec::new(),
            w: 0.0,
            h: 0.0,
            fill: String::new(),
            stroke: String::new(),
            stroke_width: 0.0,
            opacity: 1.0,
            text: String::new(),
            font: String::new(),
            hittable: false,
            align: TextAlign::Left,
            baseline: TextBaseline::Alphabetic,
            stroke_dash: 0.0,
        }
    }

    /// Checks every number is finite and every length within bounds.
    pub fn validate(&self) -> Result<(), String> {
        let nums = [self.x, self.y, self.rotation, self.scale, self.w, self.h, self.stroke_width, self.opacity, self.stroke_dash];
        if nums.iter().any(|v| !v.is_finite()) || self.points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return Err("Shape numbers must be finite".to_string());
        }
        if self.scale <= 0.0 {
            return Err(format!("Shape scale must be positive, got {}", self.scale));
        }
        if self.w < 0.0 || self.h < 0.0 || self.stroke_width < 0.0 || self.stroke_dash < 0.0 {
            return Err("Shape size, stroke width and stroke dash must not be negative".to_string());
        }
        if !(0.0..=1.0).contains(&self.opacity) {
            return Err(format!("Shape opacity must be 0..1, got {}", self.opacity));
        }
        let n = self.points.len();
        let points_ok = match self.kind {
            ShapeKind::Line => n == 2,
            ShapeKind::Polygon => (3..=MAX_POINTS).contains(&n),
            ShapeKind::Circle | ShapeKind::Rectangle | ShapeKind::Text => n == 0,
        };
        if !points_ok {
            return Err(format!("{:?} cannot have {} points", self.kind, n));
        }
        for (what, value, max) in [
            ("fill", &self.fill, MAX_STYLE_CHARS),
            ("stroke", &self.stroke, MAX_STYLE_CHARS),
            ("font", &self.font, MAX_STYLE_CHARS),
            ("text", &self.text, MAX_TEXT_CHARS),
        ] {
            let chars = value.chars().count();
            if chars > max {
                return Err(format!("Shape {} is too long ({} characters, max {})", what, chars, max));
            }
        }
        Ok(())
    }
}

// Row <-> spec conversions. `scene_shape`, `ui_shape` and `snapshot_shape` share the visual
// columns, so one macro keeps the three in step.
macro_rules! spec_of {
    ($r:expr) => {
        ShapeSpec {
            z: $r.z,
            kind: $r.kind,
            x: $r.x,
            y: $r.y,
            rotation: $r.rotation,
            scale: $r.scale,
            points: $r.points.clone(),
            w: $r.w,
            h: $r.h,
            fill: $r.fill.clone(),
            stroke: $r.stroke.clone(),
            stroke_width: $r.stroke_width,
            opacity: $r.opacity,
            text: $r.text.clone(),
            font: $r.font.clone(),
            hittable: $r.hittable,
            align: $r.align,
            baseline: $r.baseline,
            stroke_dash: $r.stroke_dash,
        }
    };
}

macro_rules! row_of {
    ($ty:ident { $($extra:tt)* }, $s:expr) => {
        $ty {
            $($extra)*
            z: $s.z,
            kind: $s.kind,
            x: $s.x,
            y: $s.y,
            rotation: $s.rotation,
            scale: $s.scale,
            points: $s.points,
            w: $s.w,
            h: $s.h,
            fill: $s.fill,
            stroke: $s.stroke,
            stroke_width: $s.stroke_width,
            opacity: $s.opacity,
            text: $s.text,
            font: $s.font,
            hittable: $s.hittable,
            align: $s.align,
            baseline: $s.baseline,
            stroke_dash: $s.stroke_dash,
        }
    };
}

// ---------------------------------------------------------------------------
// Layers
// ---------------------------------------------------------------------------

/// The id of the game's layer `key`, creating it (or updating its label and z) as needed.
pub fn ensure_layer(ctx: &ReducerContext, game_id: u64, key: &str, label: &str, z: i32) -> u64 {
    match ctx.db.layer().game_id().filter(&game_id).find(|l| l.key == key) {
        Some(l) => {
            if l.label != label || l.z != z {
                ctx.db.layer().id().update(Layer { label: label.to_string(), z, ..l.clone() });
            }
            l.id
        }
        None => {
            ctx.db
                .layer()
                .insert(Layer { id: 0, game_id, key: key.to_string(), label: label.to_string(), z })
                .id
        }
    }
}

pub fn layer_id(ctx: &ReducerContext, game_id: u64, key: &str) -> Option<u64> {
    ctx.db.layer().game_id().filter(&game_id).find(|l| l.key == key).map(|l| l.id)
}

/// Whether the game has any `layer` row (a step-3 database has none until `rebuild_scene`).
pub fn has_layers(ctx: &ReducerContext, game_id: u64) -> bool {
    ctx.db.layer().game_id().filter(&game_id).next().is_some()
}

/// Deletes the game's `layer`, `scene_shape` and `ui_shape` rows (snapshots stay). Used by
/// `Ruleset::rebuild_scene` before it re-projects.
pub fn clear_scene(ctx: &ReducerContext, game_id: u64) {
    let shapes: Vec<u64> = ctx.db.scene_shape().game_id().filter(&game_id).map(|s| s.id).collect();
    for id in shapes {
        ctx.db.scene_shape().id().delete(id);
    }
    clear_ui(ctx, game_id, None);
    let layers: Vec<u64> = ctx.db.layer().game_id().filter(&game_id).map(|l| l.id).collect();
    for id in layers {
        ctx.db.layer().id().delete(id);
    }
}

// ---------------------------------------------------------------------------
// Scene shapes
// ---------------------------------------------------------------------------

fn entity_shapes(ctx: &ReducerContext, layer_id: u64, entity: u64) -> Vec<SceneShape> {
    let mut rows: Vec<SceneShape> = ctx.db.scene_shape().layer_entity().filter((layer_id, entity)).collect();
    rows.sort_by_key(|r| r.id);
    rows
}

/// Replaces all shapes of `entity` on the layer with `specs`. Existing rows are updated in place
/// (ids stay stable, unchanged rows are not written); extra rows are inserted or deleted.
pub fn set_entity_shapes(ctx: &ReducerContext, game_id: u64, layer_id: u64, entity: u64, specs: Vec<ShapeSpec>) -> Result<(), String> {
    for s in &specs {
        s.validate()?;
    }
    let mut old = entity_shapes(ctx, layer_id, entity).into_iter();
    for spec in specs {
        match old.next() {
            Some(row) => {
                if spec_of!(row) != spec || row.game_id != game_id {
                    ctx.db.scene_shape().id().update(row_of!(SceneShape { id: row.id, game_id, layer_id, entity, }, spec));
                }
            }
            None => {
                ctx.db.scene_shape().insert(row_of!(SceneShape { id: 0, game_id, layer_id, entity, }, spec));
            }
        }
    }
    for row in old {
        ctx.db.scene_shape().id().delete(row.id);
    }
    Ok(())
}

/// Moves the entity's shapes so that its first shape (lowest id) sits at (x, y); the others
/// keep their offsets from it.
pub fn move_entity(ctx: &ReducerContext, layer_id: u64, entity: u64, x: f32, y: f32) -> Result<(), String> {
    if !x.is_finite() || !y.is_finite() {
        return Err("Coordinates must be finite numbers".to_string());
    }
    let rows = entity_shapes(ctx, layer_id, entity);
    let Some(first) = rows.first() else { return Ok(()) };
    let (dx, dy) = (x - first.x, y - first.y);
    if dx == 0.0 && dy == 0.0 {
        return Ok(());
    }
    for row in rows {
        let (nx, ny) = (row.x + dx, row.y + dy);
        ctx.db.scene_shape().id().update(SceneShape { x: nx, y: ny, ..row });
    }
    Ok(())
}

pub fn delete_entity(ctx: &ReducerContext, layer_id: u64, entity: u64) {
    for row in entity_shapes(ctx, layer_id, entity) {
        ctx.db.scene_shape().id().delete(row.id);
    }
}

// ---------------------------------------------------------------------------
// Per-viewer ui shapes
// ---------------------------------------------------------------------------

fn ui_entity_shapes(ctx: &ReducerContext, viewer: Identity, layer_id: u64, entity: u64) -> Vec<UiShape> {
    let mut rows: Vec<UiShape> = ctx
        .db
        .ui_shape()
        .viewer()
        .filter(&viewer)
        .filter(|r| r.layer_id == layer_id && r.entity == entity)
        .collect();
    rows.sort_by_key(|r| r.id);
    rows
}

/// `set_entity_shapes` for the shapes only `viewer` sees.
pub fn ui_set_entity_shapes(
    ctx: &ReducerContext,
    game_id: u64,
    viewer: Identity,
    layer_id: u64,
    entity: u64,
    specs: Vec<ShapeSpec>,
) -> Result<(), String> {
    for s in &specs {
        s.validate()?;
    }
    let mut old = ui_entity_shapes(ctx, viewer, layer_id, entity).into_iter();
    for spec in specs {
        match old.next() {
            Some(row) => {
                if spec_of!(row) != spec || row.game_id != game_id {
                    ctx.db.ui_shape().id().update(row_of!(UiShape { id: row.id, game_id, viewer, layer_id, entity, }, spec));
                }
            }
            None => {
                ctx.db.ui_shape().insert(row_of!(UiShape { id: 0, game_id, viewer, layer_id, entity, }, spec));
            }
        }
    }
    for row in old {
        ctx.db.ui_shape().id().delete(row.id);
    }
    Ok(())
}

/// `move_entity` for the shapes only `viewer` sees.
pub fn ui_move_entity(ctx: &ReducerContext, viewer: Identity, layer_id: u64, entity: u64, x: f32, y: f32) -> Result<(), String> {
    if !x.is_finite() || !y.is_finite() {
        return Err("Coordinates must be finite numbers".to_string());
    }
    let rows = ui_entity_shapes(ctx, viewer, layer_id, entity);
    let Some(first) = rows.first() else { return Ok(()) };
    let (dx, dy) = (x - first.x, y - first.y);
    if dx == 0.0 && dy == 0.0 {
        return Ok(());
    }
    for row in rows {
        let (nx, ny) = (row.x + dx, row.y + dy);
        ctx.db.ui_shape().id().update(UiShape { x: nx, y: ny, ..row });
    }
    Ok(())
}

pub fn ui_delete_entity(ctx: &ReducerContext, viewer: Identity, layer_id: u64, entity: u64) {
    for row in ui_entity_shapes(ctx, viewer, layer_id, entity) {
        ctx.db.ui_shape().id().delete(row.id);
    }
}

/// Deletes the game's ui shapes: all of them, or only those of `viewer`.
pub fn clear_ui(ctx: &ReducerContext, game_id: u64, viewer: Option<Identity>) {
    let ids: Vec<u64> = ctx
        .db
        .ui_shape()
        .game_id()
        .filter(&game_id)
        .filter(|r| viewer.map_or(true, |v| r.viewer == v))
        .map(|r| r.id)
        .collect();
    for id in ids {
        ctx.db.ui_shape().id().delete(id);
    }
}

/// The caller's own ui shapes (all games; clients subscribe with `WHERE game_id = N`).
#[spacetimedb::view(accessor = my_ui_shape, public, primary_key = id)]
fn my_ui_shape(ctx: &ViewContext) -> Vec<UiShape> {
    ctx.db.ui_shape().viewer().filter(ctx.sender()).collect()
}

// ---------------------------------------------------------------------------
// Hit testing
// ---------------------------------------------------------------------------

/// Radius around (x, y), in local units, outside which the shape cannot be hit.
fn local_reach(s: &SceneShape) -> f32 {
    match s.kind {
        ShapeKind::Circle => s.w / 2.0,
        ShapeKind::Rectangle => (s.w * s.w + s.h * s.h).sqrt() / 2.0,
        ShapeKind::Line | ShapeKind::Polygon => {
            let max = s.points.iter().map(|p| (p.x * p.x + p.y * p.y).sqrt()).fold(0.0, f32::max);
            if s.kind == ShapeKind::Line {
                max + line_reach(s)
            } else {
                max
            }
        }
        ShapeKind::Text => 0.0,
    }
}

fn line_reach(s: &SceneShape) -> f32 {
    (s.stroke_width / 2.0).max(LINE_HIT_SLOP) / s.scale
}

fn seg_dist_sq(p: Point2, a: Point2, b: Point2) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / len_sq).clamp(0.0, 1.0) } else { 0.0 };
    let (cx, cy) = (a.x + t * dx - p.x, a.y + t * dy - p.y);
    cx * cx + cy * cy
}

fn in_polygon(p: Point2, pts: &[Point2]) -> bool {
    let mut inside = false;
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
    }
    inside
}

/// Whether the board point lies on the shape (contract: local = R(-rotation)·(p − (x, y)) / scale).
fn shape_contains(s: &SceneShape, x: f32, y: f32) -> bool {
    if s.kind == ShapeKind::Text || s.scale <= 0.0 {
        return false;
    }
    let (px, py) = (x - s.x, y - s.y);
    let reach = local_reach(s) * s.scale;
    if px * px + py * py > reach * reach {
        return false; // bounding prefilter
    }
    let (sin, cos) = (-s.rotation).sin_cos();
    let local = Point2 { x: (px * cos - py * sin) / s.scale, y: (px * sin + py * cos) / s.scale };
    match s.kind {
        ShapeKind::Circle => local.x * local.x + local.y * local.y <= (s.w / 2.0) * (s.w / 2.0),
        ShapeKind::Rectangle => local.x.abs() <= s.w / 2.0 && local.y.abs() <= s.h / 2.0,
        ShapeKind::Polygon => s.points.len() >= 3 && in_polygon(local, &s.points),
        ShapeKind::Line => {
            s.points.len() >= 2 && {
                let r = line_reach(s);
                seg_dist_sq(local, s.points[0], s.points[1]) <= r * r
            }
        }
        ShapeKind::Text => false,
    }
}

/// The topmost hittable `scene_shape` of the game at board point (x, y): highest layer z,
/// then highest z, then highest id.
pub fn hit_test(ctx: &ReducerContext, game_id: u64, x: f32, y: f32) -> Option<SceneRef> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let layers: Vec<Layer> = ctx.db.layer().game_id().filter(&game_id).collect();
    let layer_z = |id: u64| layers.iter().find(|l| l.id == id).map_or(i32::MIN, |l| l.z);
    let best = ctx
        .db
        .scene_shape()
        .game_id()
        .filter(&game_id)
        .filter(|s| s.hittable && shape_contains(s, x, y))
        .max_by_key(|s| (layer_z(s.layer_id), s.z, s.id))?;
    let layer_key = layers.iter().find(|l| l.id == best.layer_id).map_or_else(String::new, |l| l.key.clone());
    Some(SceneRef { shape_id: best.id, layer_id: best.layer_id, layer_key, entity: best.entity })
}

// ---------------------------------------------------------------------------
// Snapshots
// ---------------------------------------------------------------------------

/// Copies the game's `scene_shape` rows into a new snapshot (never `ui_shape`), then keeps only
/// the newest `MAX_SNAPSHOTS` snapshots of the game. Returns the new snapshot id.
pub fn take_snapshot(ctx: &ReducerContext, game_id: u64) -> u64 {
    let snapshot_id = ctx.db.snapshot().insert(Snapshot { id: 0, game_id, taken_at: ctx.timestamp }).id;
    let rows: Vec<SceneShape> = ctx.db.scene_shape().game_id().filter(&game_id).collect();
    for r in rows {
        let layer_id = r.layer_id;
        let entity = r.entity;
        let spec = spec_of!(r);
        ctx.db
            .snapshot_shape()
            .insert(row_of!(SnapshotShape { id: 0, snapshot_id, game_id, layer_id, entity, }, spec));
    }
    let mut ids: Vec<u64> = ctx.db.snapshot().game_id().filter(&game_id).map(|s| s.id).collect();
    if ids.len() > MAX_SNAPSHOTS {
        ids.sort_unstable(); // auto_inc: oldest first
        let excess = ids.len() - MAX_SNAPSHOTS;
        for old in ids.into_iter().take(excess) {
            delete_snapshot(ctx, old);
        }
    }
    snapshot_id
}

fn delete_snapshot(ctx: &ReducerContext, snapshot_id: u64) {
    let shapes: Vec<u64> = ctx.db.snapshot_shape().snapshot_id().filter(&snapshot_id).map(|s| s.id).collect();
    for id in shapes {
        ctx.db.snapshot_shape().id().delete(id);
    }
    ctx.db.snapshot().id().delete(snapshot_id);
}
