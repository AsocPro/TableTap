use spacetimedb::{Identity, ReducerContext, Table};
use spacetimedb::rand::Rng;
use spacetimedb::Timestamp;
use spacetimedb::SpacetimeType;
use spacetimedb::CaseConversionPolicy;
use rapier2d::prelude::*;

// SpacetimeDB 2.x converts canonical names by default (snake_case tables and
// columns, camelCase enum variants). Keep the 1.x names verbatim so existing
// databases auto-migrate and SQL/subscription queries keep working unchanged.
#[spacetimedb::settings]
const CASE_CONVERSION_POLICY: CaseConversionPolicy = CaseConversionPolicy::None;

const BOARD_WIDTH: u32 = 600;
const BOARD_HEIGHT: u32 = 400;

/// Longest chat message accepted, in characters. Bounds the growth of `action`.
const MAX_CHAT_CHARS: usize = 500;
/// Most vertices accepted for one shape (polygons are triangulated on every collision check).
const MAX_VERTICES: usize = 64;
/// Most entries accepted in a shape's `size` vector.
const MAX_SIZE_VALUES: usize = 4;

fn border_terrain_lines(game_id: u64) -> Vec<Terrain> {
    vec![
        Terrain {
            id: 0,
            game_id,
            shape_type: ShapeType::Line,
            size: vec![1],
            color: "rgba(0,0,0,1)".to_string(),
            position: vec![Position { x: 0, y: 0 }, Position { x: BOARD_WIDTH, y: 0 }],
            traversable: false,
        },
        Terrain {
            id: 0,
            game_id,
            shape_type: ShapeType::Line,
            size: vec![1],
            color: "rgba(0,0,0,1)".to_string(),
            position: vec![Position { x: BOARD_WIDTH, y: 0 }, Position { x: BOARD_WIDTH, y: BOARD_HEIGHT }],
            traversable: false,
        },
        Terrain {
            id: 0,
            game_id,
            shape_type: ShapeType::Line,
            size: vec![1],
            color: "rgba(0,0,0,1)".to_string(),
            position: vec![Position { x: BOARD_WIDTH, y: BOARD_HEIGHT }, Position { x: 0, y: BOARD_HEIGHT }],
            traversable: false,
        },
        Terrain {
            id: 0,
            game_id,
            shape_type: ShapeType::Line,
            size: vec![1],
            color: "rgba(0,0,0,1)".to_string(),
            position: vec![Position { x: 0, y: BOARD_HEIGHT }, Position { x: 0, y: 0 }],
            traversable: false,
        },
    ]
}

/// Whether a terrain row is one of the border walls seeded by `border_terrain_lines()`.
/// Walls are recognized by geometry (a blocking line along a board edge), because `Terrain`
/// is also stored inside `GameState` snapshots and so can never gain a marker column.
fn is_border_wall(terrain: &Terrain) -> bool {
    if !matches!(terrain.shape_type, ShapeType::Line) || terrain.traversable || terrain.position.len() != 2 {
        return false;
    }
    let (a, b) = (&terrain.position[0], &terrain.position[1]);
    border_terrain_lines(terrain.game_id).iter().any(|wall| {
        let (wa, wb) = (&wall.position[0], &wall.position[1]);
        (a == wa && b == wb) || (a == wb && b == wa)
    })
}

trait Collidable {
    fn id(&self) -> u64;
    fn shape_type(&self) -> &ShapeType;
    fn position(&self) -> &Vec<Position>;
    fn size(&self) -> &Vec<u32>;
    fn traversable(&self) -> bool;
}

#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = unit, public)]
pub struct Unit {
    #[auto_inc]
    #[primary_key]
    id: u64,
    #[index(btree)]
    game_id: u64,
    shape_type: ShapeType,
    size: Vec<u32>,
    color: String,
    position: Vec<Position>,
}

impl Collidable for Unit {
    fn id(&self) -> u64 { self.id }
    fn shape_type(&self) -> &ShapeType { &self.shape_type }
    fn position(&self) -> &Vec<Position> { &self.position }
    fn size(&self) -> &Vec<u32> { &self.size }
    fn traversable(&self) -> bool { false }
}

#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = terrain, public)]
pub struct Terrain {
    #[auto_inc]
    #[primary_key]
    id: u64,
    #[index(btree)]
    game_id: u64,
    shape_type: ShapeType,
    size: Vec<u32>,
    color: String,
    position: Vec<Position>,
    traversable: bool,
}

impl Collidable for Terrain {
    fn id(&self) -> u64 { self.id }
    fn shape_type(&self) -> &ShapeType { &self.shape_type }
    fn position(&self) -> &Vec<Position> { &self.position }
    fn size(&self) -> &Vec<u32> { &self.size }
    fn traversable(&self) -> bool { self.traversable }
}

#[derive(SpacetimeType, Clone, Debug)]
pub struct GameState {
    pub terrains: Vec<Terrain>,
    pub units: Vec<Unit>,
    pub underlays: Vec<Underlay>,
    pub overlays: Vec<Overlay>,
    pub game_id: u64,
}

#[spacetimedb::table(accessor = action, public)]
pub struct Action {
    #[auto_inc]
    #[primary_key]
    id: u64,
    #[index(btree)]
    game_id: u64,
    timestamp: Timestamp,
    action_type: String,
    description: String,
    game_state: Option<GameState>,
}

#[spacetimedb::table(accessor = games, public)]
pub struct Game {
    #[auto_inc]
    #[primary_key]
    id: u64,
    name: String,
    description: String,
}

#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = underlay, public)]
pub struct Underlay {
    #[auto_inc]
    #[primary_key]
    id: u64,
    #[index(btree)]
    game_id: u64,
    shape_type: ShapeType,
    size: Vec<u32>,
    color: String,
    position: Vec<Position>,
}

#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = overlay, public)]
pub struct Overlay {
    #[auto_inc]
    #[primary_key]
    id: u64,
    #[index(btree)]
    game_id: u64,
    shape_type: ShapeType,
    size: Vec<u32>,
    color: String,
    position: Vec<Position>,
}

#[derive(SpacetimeType, Clone, Debug, PartialEq)]
pub struct Position {
    x: u32,
    y: u32,
}

#[derive(SpacetimeType, Copy, Clone, Debug)]
pub enum ShapeType {
    Circle,
    Rectangle,
    Line,
    Polygon,
    Text,
}

/// Per-player drag state: which unit the caller is dragging and where on it they grabbed it.
///
/// Keyed by the caller's `Identity` (one drag per player). Identity rather than connection id
/// because it is what a player *is* (the planned `player` table is keyed by it too), it is
/// stable across reconnects, and it is also present on HTTP reducer calls. `unit_id` is unique,
/// so a unit can be held by only one player at a time. Private: the client does not render it.
#[spacetimedb::table(accessor = unit_drag)]
pub struct UnitDrag {
    #[primary_key]
    player: Identity,
    #[unique]
    unit_id: u64,
    #[index(btree)]
    game_id: u64,
    /// Pointer position minus the unit's anchor (`position[0]`) at mousedown, in board units.
    grab_offset_x: f32,
    grab_offset_y: f32,
    updated_at: Timestamp,
}

// ---------------------------------------------------------------------------
// Validation helpers
// ---------------------------------------------------------------------------

fn require_game(ctx: &ReducerContext, game_id: u64) -> Result<(), String> {
    if ctx.db.games().id().find(game_id).is_some() {
        Ok(())
    } else {
        Err(format!("Game {} does not exist", game_id))
    }
}

/// Checks client-supplied shape data so that nothing downstream indexes an empty vector.
fn validate_shape(shape_type: &ShapeType, size: &[u32], position: &[Position]) -> Result<(), String> {
    let (min_points, min_sizes) = match shape_type {
        ShapeType::Circle => (1, 1),
        ShapeType::Rectangle => (1, 2),
        ShapeType::Line => (2, 0),
        ShapeType::Polygon => (3, 0),
        ShapeType::Text => (1, 0),
    };
    if position.len() < min_points {
        return Err(format!("{:?} needs at least {} position(s), got {}", shape_type, min_points, position.len()));
    }
    if position.len() > MAX_VERTICES {
        return Err(format!("Too many positions ({}), max {}", position.len(), MAX_VERTICES));
    }
    if size.len() < min_sizes {
        return Err(format!("{:?} needs at least {} size value(s), got {}", shape_type, min_sizes, size.len()));
    }
    if size.len() > MAX_SIZE_VALUES {
        return Err(format!("Too many size values ({}), max {}", size.len(), MAX_SIZE_VALUES));
    }
    if let Some(p) = position.iter().find(|p| p.x > BOARD_WIDTH || p.y > BOARD_HEIGHT) {
        return Err(format!("Position ({}, {}) is outside the {}x{} board", p.x, p.y, BOARD_WIDTH, BOARD_HEIGHT));
    }
    Ok(())
}

fn require_finite(x: f32, y: f32) -> Result<(), String> {
    if x.is_finite() && y.is_finite() {
        Ok(())
    } else {
        Err("Coordinates must be finite numbers".to_string())
    }
}

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

fn to_point(p: &Position) -> Point<Real> {
    Point::new(p.x as f32, p.y as f32)
}

/// Twice the signed area of triangle (a, b, c); positive when the turn a→b→c is counter-clockwise
/// in a y-up frame. Only the sign relative to the polygon's own winding matters here.
fn cross(a: Point<Real>, b: Point<Real>, c: Point<Real>) -> f32 {
    (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x)
}

fn point_in_triangle(p: Point<Real>, a: Point<Real>, b: Point<Real>, c: Point<Real>) -> bool {
    // Inclusive of edges: a vertex lying on a candidate ear's edge rejects that ear.
    cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
}

/// Ear-clipping triangulation of a simple polygon whose vertices have positive winding.
/// Works for convex and concave polygons. Self-intersecting input is triangulated on a
/// best-effort basis (whatever ears can be found).
fn triangulate(pts: &[Point<Real>]) -> Vec<[Point<Real>; 3]> {
    const EPS: f32 = 1e-6;
    let mut idx: Vec<usize> = (0..pts.len()).collect();
    let mut triangles = Vec::with_capacity(pts.len().saturating_sub(2));
    while idx.len() > 3 {
        let n = idx.len();
        let mut clipped = false;
        for i in 0..n {
            let (ia, ib, ic) = (idx[(i + n - 1) % n], idx[i], idx[(i + 1) % n]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if cross(a, b, c) <= EPS {
                continue; // reflex or collinear vertex: not an ear
            }
            let blocked = idx
                .iter()
                .any(|&j| j != ia && j != ib && j != ic && point_in_triangle(pts[j], a, b, c));
            if blocked {
                continue;
            }
            triangles.push([a, b, c]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            // No ear: drop a collinear vertex if there is one, otherwise give up (degenerate input).
            let collinear = (0..n).find(|&i| {
                cross(pts[idx[(i + n - 1) % n]], pts[idx[i]], pts[idx[(i + 1) % n]]).abs() <= EPS
            });
            match collinear {
                Some(i) => { idx.remove(i); }
                None => break,
            }
        }
    }
    if idx.len() == 3 {
        let (a, b, c) = (pts[idx[0]], pts[idx[1]], pts[idx[2]]);
        if cross(a, b, c).abs() > EPS {
            triangles.push([a, b, c]);
        }
    }
    triangles
}

/// A polygon (convex or concave) as a compound of triangles, in absolute board coordinates.
fn polygon_shape(positions: &[Position]) -> Option<SharedShape> {
    let mut pts: Vec<Point<Real>> = positions.iter().map(to_point).collect();
    pts.dedup();
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    if pts.len() < 3 {
        return None;
    }
    let area2: f32 = (0..pts.len())
        .map(|i| {
            let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
            p.x * q.y - q.x * p.y
        })
        .sum();
    if area2.abs() <= f32::EPSILON {
        return None;
    }
    if area2 < 0.0 {
        pts.reverse();
    }
    let parts: Vec<(Isometry<Real>, SharedShape)> = triangulate(&pts)
        .into_iter()
        .map(|[a, b, c]| (Isometry::identity(), SharedShape::triangle(a, b, c)))
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(SharedShape::compound(parts))
    }
}

/// The collision shape for a row plus where it sits on the board.
///
/// Circle and Rectangle shapes are built around the origin and placed at `position[0]`
/// (their center). Line and Polygon shapes are built from their absolute vertices and placed at
/// the identity, so they must not be translated again.
fn shape_with_iso(shape_type: &ShapeType, positions: &[Position], sizes: &[u32]) -> Option<(SharedShape, Isometry<Real>)> {
    let first = positions.first()?;
    let center = Isometry::translation(first.x as f32, first.y as f32);
    match shape_type {
        ShapeType::Circle => {
            let diameter = *sizes.first()?;
            Some((SharedShape::ball(diameter as f32 / 2.0), center))
        }
        ShapeType::Rectangle => {
            if sizes.len() < 2 {
                return None;
            }
            Some((SharedShape::cuboid(sizes[0] as f32 / 2.0, sizes[1] as f32 / 2.0), center))
        }
        ShapeType::Line => {
            if positions.len() < 2 {
                return None;
            }
            Some((SharedShape::segment(to_point(&positions[0]), to_point(&positions[1])), Isometry::identity()))
        }
        ShapeType::Polygon => polygon_shape(positions).map(|shape| (shape, Isometry::identity())),
        ShapeType::Text => None, // Text shapes don't have collisions
    }
}

fn create_collider(shape_type: &ShapeType, positions: &[Position], sizes: &[u32]) -> Option<(RigidBody, Collider)> {
    let (shape, iso) = shape_with_iso(shape_type, positions, sizes)?;
    let rigid_body = RigidBodyBuilder::fixed().position(iso).build();
    let collider = ColliderBuilder::new(shape).build();
    Some((rigid_body, collider))
}

fn check_shape_collision_items<T: Collidable>(
    moving_shape_type: &ShapeType,
    moving_pos: &[Position],
    moving_size: &[u32],
    items: &[T],
    skip_id: Option<u64>, // Optionally skip a unit (e.g. the moving one itself)
) -> bool {
    let (moving_shape, moving_iso) = match shape_with_iso(moving_shape_type, moving_pos, moving_size) {
        Some(s) => s,
        None => return false,
    };
    let (bodies, colliders, _) = build_colliders(items, true, skip_id);
    let mut pipeline = QueryPipeline::new();
    pipeline.update(&bodies, &colliders);
    let mut colliding = false;
    pipeline.intersections_with_shape(
        &bodies,
        &colliders,
        &moving_iso,
        &*moving_shape,
        QueryFilter::default(),
        |_| {
            colliding = true;
            false
        },
    );
    colliding
}

fn build_colliders<T: Collidable>(items: &[T], traversable_check: bool, skip_id: Option<u64>) -> (RigidBodySet, ColliderSet, std::collections::HashMap<rapier2d::prelude::ColliderHandle, u64>) {
    let mut bodies = RigidBodySet::new();
    let mut colliders = ColliderSet::new();
    let mut handle_to_id = std::collections::HashMap::new();
    for item in items {
        if let Some(skip_id) = skip_id {
            if item.id() == skip_id { continue; }
        }
        if traversable_check && item.traversable() {
            continue;
        }
        if let Some((rb, col)) = create_collider(&item.shape_type(), &item.position(), &item.size()) {
            let body_handle = bodies.insert(rb);
            let col_handle = colliders.insert_with_parent(col, body_handle, &mut bodies);
            handle_to_id.insert(col_handle, item.id());
        }
    }
    (bodies, colliders, handle_to_id)
}

fn find_item_at_point<T: Collidable>(items: &[T], x: f32, y: f32) -> Option<u64> {
    let (bodies, colliders, handle_to_id) = build_colliders(items, false, None);
    let mut pipeline = QueryPipeline::new();
    pipeline.update(&bodies, &colliders);
    let click_point = Point::new(x, y);
    let mut found_item_id = None;
    pipeline.intersections_with_point(
        &bodies,
        &colliders,
        &click_point,
        QueryFilter::default(),
        |handle| {
            if let Some(&item_id) = handle_to_id.get(&handle) {
                found_item_id = Some(item_id);
                false
            } else {
                true
            }
        },
    );
    found_item_id
}

/// Clamps a whole-unit translation so that every vertex stays on the board.
fn clamp_delta(positions: &[Position], dx: i64, dy: i64) -> (i64, i64) {
    let clamp_axis = |d: i64, min: i64, max: i64, limit: i64| {
        let (lo, hi) = (-min, limit - max);
        if lo > hi { 0 } else { d.clamp(lo, hi) }
    };
    let xs = positions.iter().map(|p| p.x as i64);
    let ys = positions.iter().map(|p| p.y as i64);
    let (min_x, max_x) = (xs.clone().min().unwrap_or(0), xs.max().unwrap_or(0));
    let (min_y, max_y) = (ys.clone().min().unwrap_or(0), ys.max().unwrap_or(0));
    (
        clamp_axis(dx, min_x, max_x, BOARD_WIDTH as i64),
        clamp_axis(dy, min_y, max_y, BOARD_HEIGHT as i64),
    )
}

/// Translates every vertex. Callers clamp first, so the results stay within the board.
fn translate(positions: &[Position], dx: i64, dy: i64) -> Vec<Position> {
    positions
        .iter()
        .map(|p| Position {
            x: (p.x as i64 + dx).clamp(0, BOARD_WIDTH as i64) as u32,
            y: (p.y as i64 + dy).clamp(0, BOARD_HEIGHT as i64) as u32,
        })
        .collect()
}

fn release_unit(ctx: &ReducerContext, unit_id: u64) {
    ctx.db.unit_drag().unit_id().delete(unit_id);
}

// ---------------------------------------------------------------------------
// Lifecycle
// ---------------------------------------------------------------------------

fn seed_game(ctx: &ReducerContext, game_id: u64) {
    ctx.db.unit().insert(Unit {
        id: 0,
        game_id,
        shape_type: ShapeType::Circle,
        size: vec![28],
        color: "blue".to_string(),
        position: vec![Position { x: 50, y: 50 }],
    });

    ctx.db.unit().insert(Unit {
        id: 0,
        game_id,
        shape_type: ShapeType::Circle,
        size: vec![28],
        color: "red".to_string(),
        position: vec![Position { x: 150, y: 50 }],
    });
    ctx.db.unit().insert(Unit {
        id: 0,
        game_id,
        shape_type: ShapeType::Rectangle,
        size: vec![30, 30],
        color: "yellow".to_string(),
        position: vec![Position { x: 100, y: 100 }],
    });

    ctx.db.terrain().insert(Terrain {
        id: 0,
        game_id,
        shape_type: ShapeType::Rectangle,
        size: vec![150, 100],
        color: "#8fbc8f".to_string(),
        position: vec![Position { x: 200, y: 250 }, Position { x: 350, y: 350 }],
        traversable: true,
    });

    ctx.db.terrain().insert(Terrain {
        id: 0,
        game_id,
        shape_type: ShapeType::Rectangle,
        size: vec![80, 80],
        color: "#8fbc8f".to_string(),
        position: vec![Position { x: 50, y: 100 }, Position { x: 130, y: 180 }],
        traversable: true,
    });

    ctx.db.terrain().insert(Terrain {
        id: 0,
        game_id,
        shape_type: ShapeType::Rectangle,
        size: vec![120, 60],
        color: "#8b4513".to_string(),
        position: vec![Position { x: 400, y: 150 }, Position { x: 520, y: 210 }],
        traversable: false,
    });

    ctx.db.terrain().insert(Terrain {
        id: 0,
        game_id,
        shape_type: ShapeType::Circle,
        size: vec![50],
        color: "#8b4513".to_string(),
        position: vec![Position { x: 100, y: 300 }],
        traversable: false,
    });

    ctx.db.terrain().insert(Terrain {
        id: 0,
        game_id,
        shape_type: ShapeType::Line,
        size: vec![3],
        color: "rgba(255, 0, 0, 0.8)".to_string(),
        position: vec![Position { x: 50, y: 50 }, Position { x: 550, y: 350 }],
        traversable: false,
    });

    ctx.db.underlay().insert(Underlay {
        id: 0,
        game_id,
        shape_type: ShapeType::Circle,
        size: vec![100],
        color: "rgba(0, 255, 0, 0.2)".to_string(),
        position: vec![Position { x: 300, y: 300 }],
    });

    ctx.db.underlay().insert(Underlay {
        id: 0,
        game_id,
        shape_type: ShapeType::Rectangle,
        size: vec![100, 100],
        color: "rgba(255, 165, 0, 0.2)".to_string(),
        position: vec![Position { x: 100, y: 100 }, Position { x: 200, y: 200 }],
    });

    ctx.db.overlay().insert(Overlay {
        id: 0,
        game_id,
        shape_type: ShapeType::Line,
        size: vec![3],
        color: "rgba(255, 0, 0, 0.8)".to_string(),
        position: vec![Position { x: 50, y: 50 }, Position { x: 550, y: 350 }],
    });

    ctx.db.overlay().insert(Overlay {
        id: 0,
        game_id,
        shape_type: ShapeType::Polygon,
        size: vec![0],
        color: "rgba(0, 0, 255, 0.3)".to_string(),
        position: vec![
            Position { x: 400, y: 100 },
            Position { x: 500, y: 100 },
            Position { x: 500, y: 200 },
            Position { x: 400, y: 200 }
        ],
    });

    ctx.db.overlay().insert(Overlay {
        id: 0,
        game_id,
        shape_type: ShapeType::Text,
        size: vec![24],
        color: "rgba(0, 0, 0, 1.0)".to_string(),
        position: vec![Position { x: 250, y: 50 }],
    });

    for t in border_terrain_lines(game_id) {
        ctx.db.terrain().insert(t);
    }
}

#[spacetimedb::reducer(init)]
pub fn init(ctx: &ReducerContext) {
    // Seed each game under the id the auto_inc column actually assigned (1 and 2).
    for (name, description) in [("Game 1", "Description 1"), ("Game 2", "Description 2")] {
        let game = ctx.db.games().insert(Game {
            id: 0,
            name: name.to_string(),
            description: description.to_string(),
        });
        seed_game(ctx, game.id);
    }
}

#[spacetimedb::reducer(client_connected)]
pub fn identity_connected(ctx: &ReducerContext) {
    // A drag left over from an earlier session whose disconnect never fired (host crash)
    // would otherwise keep the unit locked until this player's next mouseup.
    ctx.db.unit_drag().player().delete(ctx.sender());
}

#[spacetimedb::reducer(client_disconnected)]
pub fn identity_disconnected(ctx: &ReducerContext) {
    ctx.db.unit_drag().player().delete(ctx.sender());
}

// ---------------------------------------------------------------------------
// Editing
// ---------------------------------------------------------------------------

#[spacetimedb::reducer]
pub fn add_unit(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>) -> Result<(), String> {
    require_game(ctx, game_id)?;
    validate_shape(&shape_type, &size, &position)?;
    ctx.db.unit().insert(Unit {
        id: 0,
        game_id,
        shape_type,
        size,
        color,
        position,
    });
    Ok(())
}

#[spacetimedb::reducer]
pub fn add_terrain(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>, traversable: bool) -> Result<(), String> {
    require_game(ctx, game_id)?;
    validate_shape(&shape_type, &size, &position)?;
    ctx.db.terrain().insert(Terrain {
        id: 0,
        game_id,
        shape_type,
        size,
        color,
        position,
        traversable,
    });
    Ok(())
}

#[spacetimedb::reducer]
pub fn add_underlay(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>) -> Result<(), String> {
    require_game(ctx, game_id)?;
    validate_shape(&shape_type, &size, &position)?;
    ctx.db.underlay().insert(Underlay {
        id: 0,
        game_id,
        shape_type,
        size,
        color,
        position,
    });
    Ok(())
}

#[spacetimedb::reducer]
pub fn add_overlay(ctx: &ReducerContext, game_id: u64, shape_type: ShapeType, size: Vec<u32>, color: String, position: Vec<Position>) -> Result<(), String> {
    require_game(ctx, game_id)?;
    validate_shape(&shape_type, &size, &position)?;
    ctx.db.overlay().insert(Overlay {
        id: 0,
        game_id,
        shape_type,
        size,
        color,
        position,
    });
    Ok(())
}

#[spacetimedb::reducer]
pub fn delete_unit(ctx: &ReducerContext, game_id: u64, unit_id: u64) -> Result<(), String> {
    require_game(ctx, game_id)?;
    match ctx.db.unit().id().find(unit_id) {
        Some(unit) if unit.game_id == game_id => {
            release_unit(ctx, unit_id);
            ctx.db.unit().id().delete(unit_id);
            Ok(())
        }
        _ => Err(format!("Unit {} not found in game {}", unit_id, game_id)),
    }
}

/// Deletes any terrain by id, border walls included (an explicit escape hatch; the client
/// never calls this). `delete_all` and `delete_at_coordinates` keep the walls.
#[spacetimedb::reducer]
pub fn delete_terrain(ctx: &ReducerContext, game_id: u64, terrain_id: u64) -> Result<(), String> {
    require_game(ctx, game_id)?;
    match ctx.db.terrain().id().find(terrain_id) {
        Some(terrain) if terrain.game_id == game_id => {
            ctx.db.terrain().id().delete(terrain_id);
            Ok(())
        }
        _ => Err(format!("Terrain {} not found in game {}", terrain_id, game_id)),
    }
}

#[spacetimedb::reducer]
pub fn delete_underlay(ctx: &ReducerContext, game_id: u64, underlay_id: u64) -> Result<(), String> {
    require_game(ctx, game_id)?;
    match ctx.db.underlay().id().find(underlay_id) {
        Some(underlay) if underlay.game_id == game_id => {
            ctx.db.underlay().id().delete(underlay_id);
            Ok(())
        }
        _ => Err(format!("Underlay {} not found in game {}", underlay_id, game_id)),
    }
}

#[spacetimedb::reducer]
pub fn delete_overlay(ctx: &ReducerContext, game_id: u64, overlay_id: u64) -> Result<(), String> {
    require_game(ctx, game_id)?;
    match ctx.db.overlay().id().find(overlay_id) {
        Some(overlay) if overlay.game_id == game_id => {
            ctx.db.overlay().id().delete(overlay_id);
            Ok(())
        }
        _ => Err(format!("Overlay {} not found in game {}", overlay_id, game_id)),
    }
}

/// Deletes the topmost unit at the point, or else a terrain piece there. Border walls are skipped.
/// Nothing at the point is not an error.
#[spacetimedb::reducer]
pub fn delete_at_coordinates(ctx: &ReducerContext, game_id: u64, x: f32, y: f32) -> Result<(), String> {
    require_game(ctx, game_id)?;
    require_finite(x, y)?;
    let units: Vec<Unit> = ctx.db.unit().game_id().filter(&game_id).collect();
    if let Some(unit_id) = find_item_at_point(&units, x, y) {
        release_unit(ctx, unit_id);
        ctx.db.unit().id().delete(unit_id);
        return Ok(());
    }
    let terrains: Vec<Terrain> = ctx
        .db
        .terrain()
        .game_id()
        .filter(&game_id)
        .filter(|t| !is_border_wall(t))
        .collect();
    if let Some(terrain_id) = find_item_at_point(&terrains, x, y) {
        ctx.db.terrain().id().delete(terrain_id);
    }
    Ok(())
}

/// Clears the board of one game: units, terrain, underlays, overlays and drag state.
/// The border walls and the action log stay.
#[spacetimedb::reducer]
pub fn delete_all(ctx: &ReducerContext, game_id: u64) -> Result<(), String> {
    require_game(ctx, game_id)?;
    let drags: Vec<Identity> = ctx.db.unit_drag().game_id().filter(&game_id).map(|d| d.player).collect();
    for player in drags {
        ctx.db.unit_drag().player().delete(player);
    }
    let units: Vec<u64> = ctx.db.unit().game_id().filter(&game_id).map(|u| u.id).collect();
    for id in units {
        ctx.db.unit().id().delete(id);
    }
    let terrains: Vec<u64> = ctx
        .db
        .terrain()
        .game_id()
        .filter(&game_id)
        .filter(|t| !is_border_wall(t))
        .map(|t| t.id)
        .collect();
    for id in terrains {
        ctx.db.terrain().id().delete(id);
    }
    let underlays: Vec<u64> = ctx.db.underlay().game_id().filter(&game_id).map(|u| u.id).collect();
    for id in underlays {
        ctx.db.underlay().id().delete(id);
    }
    let overlays: Vec<u64> = ctx.db.overlay().game_id().filter(&game_id).map(|o| o.id).collect();
    for id in overlays {
        ctx.db.overlay().id().delete(id);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Log
// ---------------------------------------------------------------------------

#[spacetimedb::reducer]
pub fn roll_dice(ctx: &ReducerContext, game_id: u64) -> Result<(), String> {
    require_game(ctx, game_id)?;
    let mut rng = ctx.rng();
    let dice_value = rng.gen_range(1..=6);

    let description = format!("🎲 Dice Roll: {}", dice_value);

    // The snapshot is what history replay shows; it makes each roll as large as the board.
    ctx.db.action().insert(Action {
        id: 0,
        game_id,
        timestamp: ctx.timestamp,
        action_type: "DICE_ROLL".to_string(),
        description,
        game_state: Some(GameState {
            terrains: ctx.db.terrain().game_id().filter(&game_id).collect(),
            units: ctx.db.unit().game_id().filter(&game_id).collect(),
            underlays: ctx.db.underlay().game_id().filter(&game_id).collect(),
            overlays: ctx.db.overlay().game_id().filter(&game_id).collect(),
            game_id,
        }),
    });
    Ok(())
}

#[spacetimedb::reducer]
pub fn chat_message(ctx: &ReducerContext, game_id: u64, message: String) -> Result<(), String> {
    require_game(ctx, game_id)?;
    if message.trim().is_empty() {
        return Err("Chat message is empty".to_string());
    }
    let chars = message.chars().count();
    if chars > MAX_CHAT_CHARS {
        return Err(format!("Chat message is too long ({} characters, max {})", chars, MAX_CHAT_CHARS));
    }
    ctx.db.action().insert(Action {
        id: 0,
        game_id,
        timestamp: ctx.timestamp,
        action_type: "CHAT_MESSAGE".to_string(),
        description: message,
        game_state: None,
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// Input
// ---------------------------------------------------------------------------

/// Raw pointer input in absolute board coordinates (may lie outside the board while dragging).
///
/// - `mousedown`: grabs the unit under the pointer for the caller, recording the grab offset.
///   Fails if another player already holds that unit.
/// - `mousemove`: moves only the caller's grabbed unit to `pointer - grab_offset`, clamped to the
///   board, unless it would collide. Without a grab it does nothing (moves are still sent so the
///   server can drive cursors and hover later).
/// - `mouseup`: releases only the caller's grab.
#[spacetimedb::reducer]
pub fn handle_mouse_event(ctx: &ReducerContext, game_id: u64, event_type: String, x: f32, y: f32) -> Result<(), String> {
    require_game(ctx, game_id)?;
    require_finite(x, y)?;
    let caller = ctx.sender();
    match event_type.as_str() {
        "mousedown" => {
            // A missed mouseup must not leave an earlier grab behind.
            ctx.db.unit_drag().player().delete(caller);
            let units: Vec<Unit> = ctx.db.unit().game_id().filter(&game_id).collect();
            let Some(unit_id) = find_item_at_point(&units, x, y) else {
                return Ok(());
            };
            if ctx.db.unit_drag().unit_id().find(unit_id).is_some() {
                return Err(format!("Unit {} is already being dragged by another player", unit_id));
            }
            let anchor = units
                .iter()
                .find(|u| u.id == unit_id)
                .and_then(|u| u.position.first())
                .ok_or_else(|| format!("Unit {} has no position", unit_id))?;
            ctx.db.unit_drag().insert(UnitDrag {
                player: caller,
                unit_id,
                game_id,
                grab_offset_x: x - anchor.x as f32,
                grab_offset_y: y - anchor.y as f32,
                updated_at: ctx.timestamp,
            });
            Ok(())
        }
        "mousemove" => {
            let Some(drag) = ctx.db.unit_drag().player().find(caller) else {
                return Ok(());
            };
            if drag.game_id != game_id {
                return Ok(()); // the caller is dragging in another game (another tab)
            }
            let Some(unit) = ctx.db.unit().id().find(drag.unit_id) else {
                ctx.db.unit_drag().player().delete(caller);
                return Ok(());
            };
            let Some(anchor) = unit.position.first() else {
                return Err(format!("Unit {} has no position", unit.id));
            };
            let dx = (x - drag.grab_offset_x - anchor.x as f32).round() as i64;
            let dy = (y - drag.grab_offset_y - anchor.y as f32).round() as i64;
            let (dx, dy) = clamp_delta(&unit.position, dx, dy);
            if dx == 0 && dy == 0 {
                return Ok(());
            }
            let new_pos = translate(&unit.position, dx, dy);

            let units: Vec<Unit> = ctx.db.unit().game_id().filter(&game_id).collect();
            if check_shape_collision_items(&unit.shape_type, &new_pos, &unit.size, &units, Some(unit.id)) {
                return Ok(()); // blocked: the unit stays where it is
            }
            let terrains: Vec<Terrain> = ctx.db.terrain().game_id().filter(&game_id).collect();
            if check_shape_collision_items(&unit.shape_type, &new_pos, &unit.size, &terrains, None) {
                return Ok(());
            }
            ctx.db.unit().id().update(Unit { position: new_pos, ..unit });
            ctx.db.unit_drag().player().update(UnitDrag { updated_at: ctx.timestamp, ..drag });
            Ok(())
        }
        "mouseup" => {
            if let Some(drag) = ctx.db.unit_drag().player().find(caller) {
                if drag.game_id == game_id {
                    ctx.db.unit_drag().player().delete(caller);
                }
            }
            Ok(())
        }
        other => Err(format!("Unknown mouse event type: {}", other)),
    }
}
