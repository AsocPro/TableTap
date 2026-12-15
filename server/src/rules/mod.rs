//! The shared rules library (docs/RULES_LIBRARY.md): a toolbox that rulesets **opt into**.
//!
//! What belongs here: generic, reusable pieces of tabletop rules machinery: geometry,
//! measurement in inches, terrain/LOS checks over a small `Obstacle` trait, movement allowances
//! (multi-leg, normal/extended), alternating-activation turn order, dice pools, and preview shape
//! builders.
//!
//! What does not: any game's actual rules or numbers. Limits, targets, labels and the wording of
//! reasons come from the caller. No signature names a ruleset table: rulesets adapt their rows
//! with plain values or by implementing the small traits here.
//!
//! Conventions: pure functions, except dice (they take an rng, e.g. `&mut ctx.rng()`) and the
//! preview builders (they return `engine::scene::ShapeSpec` values and write nothing). The
//! engine never calls this module, and the None ruleset doesn't use it. A helper moves in when a
//! second ruleset needs it, or when it is obviously generic. Unit tests live next to the code
//! (`make test`).

#![allow(dead_code)] // a toolbox: not every helper has a caller yet

pub mod dice;
pub mod geom;
pub mod measure;
pub mod movement;
pub mod preview;
pub mod terrain;
pub mod turns;

// Re-exports for callers; not every one is used yet.
#[allow(unused_imports)]
pub use dice::{count_hits, fmt_dice, roll_d6, roll_pool, Pool};
#[allow(unused_imports)]
pub use geom::{distance, midpoint, pt, Pt, Rect};
#[allow(unused_imports)]
pub use measure::{fmt_inches, fmt_limit, polyline_length, Scale};
#[allow(unused_imports)]
pub use movement::{clamp_move, Allowance, Band, Clamped, LegCheck, Stop};
#[allow(unused_imports)]
pub use terrain::{check_leg, first_contact, los_blocker, path_blocker, Base, Blocked, Contact, Obstacle, Shape, Terrain, TerrainProps};
#[allow(unused_imports)]
pub use turns::{advance_turn, opening_seat, TurnAdvance};
