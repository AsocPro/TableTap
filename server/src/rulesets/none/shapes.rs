//! Shape helpers for the None ruleset: validation, border walls, collision shapes, hover.

use rapier2d::prelude::{Isometry, Point, Real, SharedShape};
use spacetimedb::ReducerContext;

use super::tables::*;
use crate::engine::geometry::{point_in_polygon, polygon_shape, segment_dist_sq};

/// The None board is 600×400: the border walls, shape validation and drag clamping use this
/// size (games created by this ruleset always have `board_w`/`board_h` = 600/400).
pub const BOARD_WIDTH: u32 = 600;
pub const BOARD_HEIGHT: u32 = 400;

/// Most vertices accepted for one shape (polygons are triangulated on every collision check).
const MAX_VERTICES: usize = 64;
/// Most entries accepted in a shape's `size` vector.
const MAX_SIZE_VALUES: usize = 4;
/// How far from a line (beyond half its width) a pointer still hovers it, in board units.
const LINE_HOVER_SLOP: f32 = 3.0;

pub fn border_terrain_lines(game_id: u64) -> Vec<Terrain> {
    let corners = [
        (0, 0, BOARD_WIDTH, 0),
        (BOARD_WIDTH, 0, BOARD_WIDTH, BOARD_HEIGHT),
        (BOARD_WIDTH, BOARD_HEIGHT, 0, BOARD_HEIGHT),
        (0, BOARD_HEIGHT, 0, 0),
    ];
    corners
        .iter()
        .map(|&(x1, y1, x2, y2)| Terrain {
            id: 0,
            game_id,
            shape_type: ShapeType::Line,
            size: vec![1],
            color: "rgba(0,0,0,1)".to_string(),
            position: vec![Position { x: x1, y: y1 }, Position { x: x2, y: y2 }],
            traversable: false,
        })
        .collect()
}

/// Whether a terrain row is one of the border walls seeded by `border_terrain_lines()`.
/// Walls are recognized by geometry (a blocking line along a board edge), because `Terrain`
/// is also stored inside `GameState` snapshots and so can never gain a marker column.
pub fn is_border_wall(terrain: &Terrain) -> bool {
    if !matches!(terrain.shape_type, ShapeType::Line) || terrain.traversable || terrain.position.len() != 2 {
        return false;
    }
    let (a, b) = (&terrain.position[0], &terrain.position[1]);
    border_terrain_lines(terrain.game_id).iter().any(|wall| {
        let (wa, wb) = (&wall.position[0], &wall.position[1]);
        (a == wa && b == wb) || (a == wb && b == wa)
    })
}

/// Checks client-supplied shape data so that nothing downstream indexes an empty vector.
pub fn validate_shape(shape_type: &ShapeType, size: &[u32], position: &[Position]) -> Result<(), String> {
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

fn to_point(p: &Position) -> Point<Real> {
    Point::new(p.x as f32, p.y as f32)
}

/// The collision shape for a row plus where it sits on the board.
///
/// Circle and Rectangle shapes are built around the origin and placed at `position[0]`
/// (their center). Line and Polygon shapes are built from their absolute vertices and placed at
/// the identity, so they must not be translated again.
pub fn shape_with_iso(shape_type: &ShapeType, positions: &[Position], sizes: &[u32]) -> Option<(SharedShape, Isometry<Real>)> {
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
        ShapeType::Polygon => polygon_shape(positions.iter().map(to_point).collect()).map(|shape| (shape, Isometry::identity())),
        ShapeType::Text => None, // Text shapes don't have collisions
    }
}

/// Cheap geometric hit test used for hover (no rapier, runs on every pointer call).
/// Matches the collision shapes: Circle/Rectangle centered on `position[0]`, Line within half
/// its width plus `LINE_HOVER_SLOP`, Polygon by even-odd rule. Text is never hit.
fn shape_contains_point(shape_type: &ShapeType, position: &[Position], size: &[u32], x: f32, y: f32) -> bool {
    match shape_type {
        ShapeType::Circle => match (position.first(), size.first()) {
            (Some(c), Some(&d)) => {
                let (dx, dy) = (x - c.x as f32, y - c.y as f32);
                let r = d as f32 / 2.0;
                dx * dx + dy * dy <= r * r
            }
            _ => false,
        },
        ShapeType::Rectangle => match (position.first(), size.get(0), size.get(1)) {
            (Some(c), Some(&w), Some(&h)) => {
                (x - c.x as f32).abs() <= w as f32 / 2.0 && (y - c.y as f32).abs() <= h as f32 / 2.0
            }
            _ => false,
        },
        ShapeType::Line => {
            if position.len() < 2 {
                return false;
            }
            let reach = size.first().map_or(0.0, |&w| w as f32 / 2.0) + LINE_HOVER_SLOP;
            segment_dist_sq(Point::new(x, y), to_point(&position[0]), to_point(&position[1])) <= reach * reach
        }
        ShapeType::Polygon => {
            position.len() >= 3 && point_in_polygon(Point::new(x, y), &position.iter().map(to_point).collect::<Vec<_>>())
        }
        ShapeType::Text => false,
    }
}

/// The unit under the pointer for `cursor.hover_unit`: the topmost hit, taken as the highest id
/// (newest row, drawn last).
pub fn hover_unit_at(ctx: &ReducerContext, game_id: u64, x: f32, y: f32) -> Option<u64> {
    ctx.db
        .unit()
        .game_id()
        .filter(&game_id)
        .filter(|u| shape_contains_point(&u.shape_type, &u.position, &u.size, x, y))
        .map(|u| u.id)
        .max()
}
