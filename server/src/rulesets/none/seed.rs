//! Demo content for the seeded games 1 and 2 (walls come from `NoneRuleset::setup`).

use spacetimedb::ReducerContext;

use super::project;
use super::tables::*;

/// Writes through `project`, so the scene rows exist immediately (`setup` rebuilds them anyway).
pub fn seed_demo(ctx: &ReducerContext, game_id: u64) -> Result<(), String> {
    project::insert_unit(ctx, Unit {
        id: 0,
        game_id,
        shape_type: ShapeType::Circle,
        size: vec![28],
        color: "blue".to_string(),
        position: vec![Position { x: 50, y: 50 }],
    })?;

    project::insert_unit(ctx, Unit {
        id: 0,
        game_id,
        shape_type: ShapeType::Circle,
        size: vec![28],
        color: "red".to_string(),
        position: vec![Position { x: 150, y: 50 }],
    })?;
    project::insert_unit(ctx, Unit {
        id: 0,
        game_id,
        shape_type: ShapeType::Rectangle,
        size: vec![30, 30],
        color: "yellow".to_string(),
        position: vec![Position { x: 100, y: 100 }],
    })?;

    project::insert_terrain(ctx, Terrain {
        id: 0,
        game_id,
        shape_type: ShapeType::Rectangle,
        size: vec![150, 100],
        color: "#8fbc8f".to_string(),
        position: vec![Position { x: 200, y: 250 }, Position { x: 350, y: 350 }],
        traversable: true,
    })?;

    project::insert_terrain(ctx, Terrain {
        id: 0,
        game_id,
        shape_type: ShapeType::Rectangle,
        size: vec![80, 80],
        color: "#8fbc8f".to_string(),
        position: vec![Position { x: 50, y: 100 }, Position { x: 130, y: 180 }],
        traversable: true,
    })?;

    project::insert_terrain(ctx, Terrain {
        id: 0,
        game_id,
        shape_type: ShapeType::Rectangle,
        size: vec![120, 60],
        color: "#8b4513".to_string(),
        position: vec![Position { x: 400, y: 150 }, Position { x: 520, y: 210 }],
        traversable: false,
    })?;

    project::insert_terrain(ctx, Terrain {
        id: 0,
        game_id,
        shape_type: ShapeType::Circle,
        size: vec![50],
        color: "#8b4513".to_string(),
        position: vec![Position { x: 100, y: 300 }],
        traversable: false,
    })?;

    project::insert_terrain(ctx, Terrain {
        id: 0,
        game_id,
        shape_type: ShapeType::Line,
        size: vec![3],
        color: "rgba(255, 0, 0, 0.8)".to_string(),
        position: vec![Position { x: 50, y: 50 }, Position { x: 550, y: 350 }],
        traversable: false,
    })?;

    project::insert_underlay(ctx, Underlay {
        id: 0,
        game_id,
        shape_type: ShapeType::Circle,
        size: vec![100],
        color: "rgba(0, 255, 0, 0.2)".to_string(),
        position: vec![Position { x: 300, y: 300 }],
    })?;

    project::insert_underlay(ctx, Underlay {
        id: 0,
        game_id,
        shape_type: ShapeType::Rectangle,
        size: vec![100, 100],
        color: "rgba(255, 165, 0, 0.2)".to_string(),
        position: vec![Position { x: 100, y: 100 }, Position { x: 200, y: 200 }],
    })?;

    project::insert_overlay(ctx, Overlay {
        id: 0,
        game_id,
        shape_type: ShapeType::Line,
        size: vec![3],
        color: "rgba(255, 0, 0, 0.8)".to_string(),
        position: vec![Position { x: 50, y: 50 }, Position { x: 550, y: 350 }],
    })?;

    project::insert_overlay(ctx, Overlay {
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
    })?;

    project::insert_overlay(ctx, Overlay {
        id: 0,
        game_id,
        shape_type: ShapeType::Text,
        size: vec![24],
        color: "rgba(0, 0, 0, 1.0)".to_string(),
        position: vec![Position { x: 250, y: 50 }],
    })?;
    Ok(())
}
