//! Unified spatial index and continuous swept collision queries.
//!
//! All coordinates are Y-up world space (matching `docs/world-interactions.md`):
//! horizontal footprints lie in the XZ plane (`Vec2::x` = world X, `Vec2::y` =
//! world Z) and vertical spans lie along Y. Yaw is measured in radians in the
//! XZ plane with local axes `axis_x = (cos(yaw), 0, sin(yaw))` and
//! `axis_z = (-sin(yaw), 0, cos(yaw))`, matching `contact_geometry.rs`.
//!
//! # Layout
//!
//! - `shapes`: [`CollisionShape`], OBB basis transforms, slab clipping, and
//!   broadphase shape bounds/intersection predicates.
//! - `grid`: [`UnifiedSpatialIndex`], incremental cell-span diffing, oversized
//!   fallback bucket, wrapping query-stamp deduplication, and broadphase queries.
//! - `sweeps`: continuous swept TOI solvers (circle-circle, Minkowski
//!   rounded-rect circle-OBB, ray/segment-OBB, capsule pairs), [`query_first_hit`],
//!   and [`slide_velocity`].
//!
//! # Determinism & Allocations
//!
//! - Steady-state updates that remain within the same cell span do not touch
//!   grid cell lists or allocate.
//! - Queries deduplicate multi-cell bodies using a wrapping `u32` stamp array
//!   (clearing all stamps on wrap from `u32::MAX` to `0`) with zero `HashSet`
//!   allocations.
//! - Query outputs reuse caller-supplied `&mut Vec<u32>` buffers and can be
//!   sorted by ID for strictly deterministic iteration.
//! - `query_first_hit` breaks ties deterministically by `(time.total_cmp, id)`.
//! - No process statics, TLS, or interior mutability are used; every index
//!   instance is self-contained and `Send + Sync`.

mod grid;
mod shapes;
mod sweeps;

#[cfg(test)]
mod tests;

use glam::{Vec2, Vec3, Vec3Swizzles};

pub use grid::{CellSpan, DEFAULT_MAX_SPAN_CELLS, UnifiedSpatialIndex};
pub use shapes::CollisionShape;
pub use sweeps::{
    query_first_hit, ray_vs_obb, slide_velocity, sweep_circle_circle, sweep_circle_obb,
    sweep_segment_obb,
};

/// Unified spatial representation for infantry, vehicles, buildings, aircraft,
/// trees, and projectiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialBody {
    /// Unique object identifier (matches `ObjectId.0`).
    pub id: u32,
    /// Y-up world-space body center.
    pub center: Vec3,
    /// Y-up world-space linear velocity (units per second).
    pub velocity: Vec3,
    /// Body collision geometry.
    pub shape: CollisionShape,
    /// Floor/stratum index; bodies only collide on matching layers.
    pub layer: u8,
    /// Bitmask of collision categories this body belongs to.
    pub category_mask: u32,
    /// Whether this body blocks swept movement queries.
    pub solid: bool,
}

impl SpatialBody {
    /// Returns the world-space `(min, max)` axis-aligned bounding box.
    pub fn aabb(&self) -> (Vec3, Vec3) {
        self.shape.aabb_at(self.center)
    }

    /// Returns the world-space horizontal `(min_xz, max_xz)` bounds.
    pub fn aabb_xz(&self) -> (Vec2, Vec2) {
        let (min, max) = self.aabb();
        (min.xz(), max.xz())
    }

    /// Returns the world-space vertical span `(min_y, max_y)`.
    pub fn vertical_span(&self) -> (f32, f32) {
        let (min, max) = self.aabb();
        (min.y, max.y)
    }

    /// Returns the world-space capsule endpoints when this body is a capsule.
    pub fn capsule_world_endpoints(&self) -> Option<(Vec3, Vec3, f32)> {
        self.shape.capsule_world_endpoints(self.center)
    }

    /// Returns the swept world-space `(min, max)` AABB over `[0.0, dt]`.
    pub fn swept_aabb(&self, dt: f32) -> (Vec3, Vec3) {
        let (min, max) = self.aabb();
        if !dt.is_finite() || dt <= 0.0 || !self.velocity.is_finite() {
            return (min, max);
        }
        let delta = self.velocity * dt;
        (min.min(min + delta), max.max(max + delta))
    }
}

/// Filter and ordering options shared across spatial queries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryFilter {
    /// Optional exact layer requirement.
    pub layer: Option<u8>,
    /// Required category overlap: `(body.category_mask & category_mask) != 0`.
    pub category_mask: u32,
    /// When true, skips non-solid bodies.
    pub solid_only: bool,
    /// Optional body ID to omit (for self-exclusion).
    pub exclude_id: Option<u32>,
    /// When true, sorts output IDs ascending for strictly deterministic order.
    pub sorted: bool,
}

impl QueryFilter {
    /// Matches every registered body and sorts results deterministically by ID.
    pub const ALL: Self = Self {
        layer: None,
        category_mask: u32::MAX,
        solid_only: false,
        exclude_id: None,
        sorted: true,
    };

    /// Matches bodies whose `category_mask` shares at least one bit with `mask`.
    pub const fn with_mask(mask: u32) -> Self {
        Self {
            layer: None,
            category_mask: mask,
            solid_only: false,
            exclude_id: None,
            sorted: true,
        }
    }

    #[inline]
    pub(super) fn matches(&self, body: &SpatialBody) -> bool {
        if let Some(layer) = self.layer
            && body.layer != layer
        {
            return false;
        }
        if (body.category_mask & self.category_mask) == 0 {
            return false;
        }
        if self.solid_only && !body.solid {
            return false;
        }
        if self.exclude_id == Some(body.id) {
            return false;
        }
        true
    }
}

impl Default for QueryFilter {
    fn default() -> Self {
        Self::ALL
    }
}

/// Result of a continuous swept collision or ray intersection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepHit {
    /// ID of the struck target body (`0` for standalone shape-vs-shape calls).
    pub target_id: u32,
    /// Time of impact in `[0.0, dt]` (or ray parameter in `[0.0, max_t]`).
    pub time: f32,
    /// World-space contact point at impact time.
    pub point: Vec3,
    /// Unit outward surface normal pointing from the target toward the mover.
    pub normal: Vec3,
    /// True when the shapes were already strictly overlapping at `t = 0.0`.
    pub initial_overlap: bool,
}
