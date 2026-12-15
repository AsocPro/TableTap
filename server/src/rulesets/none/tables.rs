//! The None ruleset's shape tables and types (the free sandbox board).
//!
//! Canonical names and column orders are unchanged from step 2. Since step 4 the four shape
//! tables are private: clients see them only through the scene (`rulesets/none/project.rs`).

use rapier2d::prelude::{Isometry, Real, SharedShape};
use spacetimedb::{ConnectionId, Identity, SpacetimeType, Timestamp};

use super::shapes::shape_with_iso;
use crate::engine::geometry::Collidable;

#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = unit)]
pub struct Unit {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub shape_type: ShapeType,
    pub size: Vec<u32>,
    pub color: String,
    pub position: Vec<Position>,
}

#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = terrain)]
pub struct Terrain {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub shape_type: ShapeType,
    pub size: Vec<u32>,
    pub color: String,
    pub position: Vec<Position>,
    pub traversable: bool,
}

#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = underlay)]
pub struct Underlay {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub shape_type: ShapeType,
    pub size: Vec<u32>,
    pub color: String,
    pub position: Vec<Position>,
}

#[derive(Clone, Debug)]
#[spacetimedb::table(accessor = overlay)]
pub struct Overlay {
    #[auto_inc]
    #[primary_key]
    pub id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub shape_type: ShapeType,
    pub size: Vec<u32>,
    pub color: String,
    pub position: Vec<Position>,
}

/// Per-connection drag state: which unit a connection is dragging and where on it it grabbed.
///
/// Keyed by `ConnectionId`, like `cursor`: two tabs of the same browser share one identity but
/// have separate pointers, and `on_release` can release exactly the drag of one connection.
/// `unit_id` is unique, so a unit can be held by only one pointer at a time. Private: the
/// client does not render it.
#[spacetimedb::table(accessor = pointer_drag)]
pub struct PointerDrag {
    #[primary_key]
    pub connection_id: ConnectionId,
    #[unique]
    pub unit_id: u64,
    #[index(btree)]
    pub game_id: u64,
    pub identity: Identity,
    /// Pointer position minus the unit's anchor (`position[0]`) at Down, in board units.
    pub grab_offset_x: f32,
    pub grab_offset_y: f32,
    pub updated_at: Timestamp,
}

/// A full board copy stored in `action.game_state` (history replay). Can never change shape.
#[derive(SpacetimeType, Clone, Debug)]
pub struct GameState {
    pub terrains: Vec<Terrain>,
    pub units: Vec<Unit>,
    pub underlays: Vec<Underlay>,
    pub overlays: Vec<Overlay>,
    pub game_id: u64,
}

#[derive(SpacetimeType, Clone, Debug, PartialEq)]
pub struct Position {
    pub x: u32,
    pub y: u32,
}

#[derive(SpacetimeType, Copy, Clone, Debug)]
pub enum ShapeType {
    Circle,
    Rectangle,
    Line,
    Polygon,
    Text,
}

impl Collidable for Unit {
    fn id(&self) -> u64 {
        self.id
    }
    fn shape_with_iso(&self) -> Option<(SharedShape, Isometry<Real>)> {
        shape_with_iso(&self.shape_type, &self.position, &self.size)
    }
    fn traversable(&self) -> bool {
        false
    }
}

impl Collidable for Terrain {
    fn id(&self) -> u64 {
        self.id
    }
    fn shape_with_iso(&self) -> Option<(SharedShape, Isometry<Real>)> {
        shape_with_iso(&self.shape_type, &self.position, &self.size)
    }
    fn traversable(&self) -> bool {
        self.traversable
    }
}
