//! Collision shapes, XZ OBB basis transforms, slab clipping, and overlap helpers.

use glam::{Vec2, Vec3};

use super::SpatialBody;

pub(super) const EPS: f64 = 1e-12;
pub(super) const NORMAL_EPS: f64 = 1e-12;

/// Geometric shape attached to a [`SpatialBody`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CollisionShape {
    /// Upright cylinder centered at `SpatialBody::center`.
    Circle { radius: f32, half_height: f32 },
    /// Oriented bounding box centered at `SpatialBody::center` with vertical
    /// half-height `half_extents.y` and horizontal rotation `yaw` (radians).
    Obb { half_extents: Vec3, yaw: f32 },
    /// Capsule whose endpoints `p0` and `p1` are local offsets relative to
    /// `SpatialBody::center` (toppling trees, bridge spans, elongated hulls).
    Capsule { p0: Vec3, p1: Vec3, radius: f32 },
}

impl CollisionShape {
    pub(super) fn aabb_at(self, center: Vec3) -> (Vec3, Vec3) {
        match self {
            Self::Circle {
                radius,
                half_height,
            } => {
                let r = sanitize_non_neg(radius);
                let hh = sanitize_non_neg(half_height);
                let ext = Vec3::new(r, hh, r);
                (center - ext, center + ext)
            }
            Self::Obb { half_extents, yaw } => {
                let hx = sanitize_non_neg(half_extents.x);
                let hy = sanitize_non_neg(half_extents.y);
                let hz = sanitize_non_neg(half_extents.z);
                let (s, c) = yaw.sin_cos();
                let ac = c.abs();
                let as_ = s.abs();
                let ext = Vec3::new(hx * ac + hz * as_, hy, hx * as_ + hz * ac);
                (center - ext, center + ext)
            }
            Self::Capsule { p0, p1, radius } => {
                let r = sanitize_non_neg(radius);
                let w0 = center + p0;
                let w1 = center + p1;
                let pad = Vec3::splat(r);
                (w0.min(w1) - pad, w0.max(w1) + pad)
            }
        }
    }

    pub(super) fn capsule_world_endpoints(self, center: Vec3) -> Option<(Vec3, Vec3, f32)> {
        match self {
            Self::Capsule { p0, p1, radius } => {
                Some((center + p0, center + p1, sanitize_non_neg(radius)))
            }
            Self::Circle { .. } | Self::Obb { .. } => None,
        }
    }
}

/// Orthonormal XZ basis for an OBB rotated by `yaw` radians around world Y:
/// `axis_x = (cos, sin)`, `axis_z = (-sin, cos)`.
#[derive(Clone, Copy, Debug)]
pub(super) struct ObbBasis2d {
    cos: f64,
    sin: f64,
}

impl ObbBasis2d {
    #[inline]
    pub(super) fn from_yaw(yaw: f32) -> Self {
        let (sin, cos) = (yaw as f64).sin_cos();
        Self { cos, sin }
    }

    #[inline]
    pub(super) fn axes(self) -> [(f64, f64); 2] {
        [(self.cos, self.sin), (-self.sin, self.cos)]
    }

    #[inline]
    pub(super) fn world_to_local_xz(self, dx: f64, dz: f64) -> (f64, f64) {
        (
            dx * self.cos + dz * self.sin,
            -dx * self.sin + dz * self.cos,
        )
    }

    #[inline]
    pub(super) fn local_to_world_xz(self, lx: f64, lz: f64) -> (f64, f64) {
        (lx * self.cos - lz * self.sin, lx * self.sin + lz * self.cos)
    }

    #[inline]
    pub(super) fn projected_half_extent(self, hx: f64, hz: f64, axis: (f64, f64)) -> f64 {
        let [ax, az] = self.axes();
        hx * (ax.0 * axis.0 + ax.1 * axis.1).abs() + hz * (az.0 * axis.0 + az.1 * axis.1).abs()
    }
}

/// Outcome of clipping an interval against a single 1D slab.
#[derive(Clone, Copy, Debug)]
pub(super) enum SlabHit {
    /// Interval remained valid without advancing `t_enter`.
    Kept,
    /// `t_enter` advanced; carries the entry normal sign (`-1.0` if `dir > 0.0`, else `+1.0`).
    Entered(f64),
}

/// Clips `[t_enter, t_exit]` against `min <= origin + dir * t <= max`.
#[inline]
pub(super) fn clip_slab_1d(
    origin: f64,
    dir: f64,
    min: f64,
    max: f64,
    t_enter: &mut f64,
    t_exit: &mut f64,
) -> Option<SlabHit> {
    if dir.abs() <= EPS {
        return (origin >= min && origin <= max).then_some(SlabHit::Kept);
    }
    let inv = 1.0 / dir;
    let mut t0 = (min - origin) * inv;
    let mut t1 = (max - origin) * inv;
    let sign = if dir > 0.0 { -1.0 } else { 1.0 };
    if t0 > t1 {
        core::mem::swap(&mut t0, &mut t1);
    }
    let hit = if t0 > *t_enter {
        *t_enter = t0;
        SlabHit::Entered(sign)
    } else {
        SlabHit::Kept
    };
    *t_exit = (*t_exit).min(t1);
    (*t_enter <= *t_exit).then_some(hit)
}

#[inline]
pub(super) fn sanitize_non_neg(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

#[inline]
pub(super) fn normalize_2d_f64(x: f64, z: f64, fallback: (f64, f64)) -> (f64, f64) {
    let len_sq = x * x + z * z;
    if len_sq.is_finite() && len_sq > NORMAL_EPS * NORMAL_EPS {
        let inv = 1.0 / len_sq.sqrt();
        (x * inv, z * inv)
    } else {
        let fb_sq = fallback.0 * fallback.0 + fallback.1 * fallback.1;
        if fb_sq.is_finite() && fb_sq > NORMAL_EPS * NORMAL_EPS {
            let inv = 1.0 / fb_sq.sqrt();
            (fallback.0 * inv, fallback.1 * inv)
        } else {
            (1.0, 0.0)
        }
    }
}

/// Returns `(midpoint, half_len_xz, yaw)` of a capsule's XZ spine as a degenerate OBB.
#[inline]
pub(super) fn capsule_xz_obb(w0: Vec3, w1: Vec3) -> (Vec3, f64, f64) {
    let mid = (w0 + w1) * 0.5;
    let dx = w1.x as f64 - w0.x as f64;
    let dz = w1.z as f64 - w0.z as f64;
    let len = (dx * dx + dz * dz).sqrt();
    let yaw = if len > NORMAL_EPS { dz.atan2(dx) } else { 0.0 };
    (mid, 0.5 * len, yaw)
}

#[inline]
fn closest_point_on_segment_3d(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq <= 1e-12 {
        return a;
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    a + ab * t
}

/// Exact test for whether XZ AABB `a` swept by `delta` over `[0.0, 1.0]` hits XZ AABB `b`.
pub(super) fn swept_aabb_hits_aabb_xz(
    min_a: Vec2,
    max_a: Vec2,
    delta: Vec2,
    min_b: Vec2,
    max_b: Vec2,
) -> bool {
    let mut t_enter = 0.0_f64;
    let mut t_exit = 1.0_f64;
    clip_slab_1d(
        0.0,
        delta.x as f64,
        min_b.x as f64 - max_a.x as f64,
        max_b.x as f64 - min_a.x as f64,
        &mut t_enter,
        &mut t_exit,
    )
    .is_some()
        && clip_slab_1d(
            0.0,
            delta.y as f64,
            min_b.y as f64 - max_a.y as f64,
            max_b.y as f64 - min_a.y as f64,
            &mut t_enter,
            &mut t_exit,
        )
        .is_some()
}

/// Exact 3D test for whether `body`'s shape intersects sphere `(center, radius)`.
pub(super) fn body_intersects_sphere(body: &SpatialBody, center: Vec3, radius: f32) -> bool {
    let r = radius as f64;
    match body.shape {
        CollisionShape::Circle {
            radius: br,
            half_height,
        } => {
            let br = sanitize_non_neg(br) as f64;
            let hh = sanitize_non_neg(half_height) as f64;
            let dx = center.x as f64 - body.center.x as f64;
            let dz = center.z as f64 - body.center.z as f64;
            let gap_xz = ((dx * dx + dz * dz).sqrt() - br).max(0.0);
            let cy = (center.y as f64).clamp(body.center.y as f64 - hh, body.center.y as f64 + hh);
            let dy = center.y as f64 - cy;
            gap_xz * gap_xz + dy * dy <= r * r
        }
        CollisionShape::Obb { half_extents, yaw } => {
            let hx = sanitize_non_neg(half_extents.x) as f64;
            let hy = sanitize_non_neg(half_extents.y) as f64;
            let hz = sanitize_non_neg(half_extents.z) as f64;
            let basis = ObbBasis2d::from_yaw(yaw);
            let (lx, lz) = basis.world_to_local_xz(
                center.x as f64 - body.center.x as f64,
                center.z as f64 - body.center.z as f64,
            );
            let ly = center.y as f64 - body.center.y as f64;
            let dx = lx - lx.clamp(-hx, hx);
            let dy = ly - ly.clamp(-hy, hy);
            let dz = lz - lz.clamp(-hz, hz);
            dx * dx + dy * dy + dz * dz <= r * r
        }
        CollisionShape::Capsule { p0, p1, radius: br } => {
            let br = sanitize_non_neg(br) as f64;
            let closest = closest_point_on_segment_3d(center, body.center + p0, body.center + p1);
            let dx = center.x as f64 - closest.x as f64;
            let dy = center.y as f64 - closest.y as f64;
            let dz = center.z as f64 - closest.z as f64;
            let r_sum = r + br;
            dx * dx + dy * dy + dz * dz <= r_sum * r_sum
        }
    }
}
