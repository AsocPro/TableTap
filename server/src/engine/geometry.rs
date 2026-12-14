//! Ruleset-independent geometry: polygon triangulation, rapier helpers and cheap hit tests.
//!
//! Everything here works on rapier points and shapes. A ruleset turns its own rows into those
//! by implementing `Collidable` (the None ruleset does it for `Unit` and `Terrain`).

use rapier2d::prelude::*;
use std::collections::HashMap;

/// A row that can take part in collision and hit tests.
pub trait Collidable {
    fn id(&self) -> u64;
    /// The collision shape and where it sits on the board, or `None` if it never collides.
    fn shape_with_iso(&self) -> Option<(SharedShape, Isometry<Real>)>;
    fn traversable(&self) -> bool;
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
pub fn triangulate(pts: &[Point<Real>]) -> Vec<[Point<Real>; 3]> {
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
                Some(i) => {
                    idx.remove(i);
                }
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
pub fn polygon_shape(mut pts: Vec<Point<Real>>) -> Option<SharedShape> {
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

fn build_colliders<T: Collidable>(
    items: &[T],
    skip_traversable: bool,
    skip_id: Option<u64>,
) -> (RigidBodySet, ColliderSet, HashMap<ColliderHandle, u64>) {
    let mut bodies = RigidBodySet::new();
    let mut colliders = ColliderSet::new();
    let mut handle_to_id = HashMap::new();
    for item in items {
        if skip_id == Some(item.id()) {
            continue;
        }
        if skip_traversable && item.traversable() {
            continue;
        }
        if let Some((shape, iso)) = item.shape_with_iso() {
            let body_handle = bodies.insert(RigidBodyBuilder::fixed().position(iso).build());
            let col_handle = colliders.insert_with_parent(ColliderBuilder::new(shape).build(), body_handle, &mut bodies);
            handle_to_id.insert(col_handle, item.id());
        }
    }
    (bodies, colliders, handle_to_id)
}

/// Whether `shape` placed at `iso` intersects any non-traversable item (except `skip_id`).
pub fn collides_with_any<T: Collidable>(shape: &SharedShape, iso: &Isometry<Real>, items: &[T], skip_id: Option<u64>) -> bool {
    let (bodies, colliders, _) = build_colliders(items, true, skip_id);
    let mut pipeline = QueryPipeline::new();
    pipeline.update(&bodies, &colliders);
    let mut colliding = false;
    pipeline.intersections_with_shape(&bodies, &colliders, iso, &**shape, QueryFilter::default(), |_| {
        colliding = true;
        false
    });
    colliding
}

/// The id of an item containing the point (rapier point query), if any.
pub fn find_item_at_point<T: Collidable>(items: &[T], x: f32, y: f32) -> Option<u64> {
    let (bodies, colliders, handle_to_id) = build_colliders(items, false, None);
    let mut pipeline = QueryPipeline::new();
    pipeline.update(&bodies, &colliders);
    let click_point = Point::new(x, y);
    let mut found_item_id = None;
    pipeline.intersections_with_point(&bodies, &colliders, &click_point, QueryFilter::default(), |handle| {
        if let Some(&item_id) = handle_to_id.get(&handle) {
            found_item_id = Some(item_id);
            false
        } else {
            true
        }
    });
    found_item_id
}

/// Squared distance from `p` to segment `ab`.
pub fn segment_dist_sq(p: Point<Real>, a: Point<Real>, b: Point<Real>) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / len_sq).clamp(0.0, 1.0) } else { 0.0 };
    let (cx, cy) = (a.x + t * dx - p.x, a.y + t * dy - p.y);
    cx * cx + cy * cy
}

/// Even-odd point-in-polygon test (convex or concave).
pub fn point_in_polygon(p: Point<Real>, pts: &[Point<Real>]) -> bool {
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
