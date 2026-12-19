//! Continuous swept time-of-impact (TOI) solvers, ray/segment queries, and
//! deterministic first-hit resolution over [`UnifiedSpatialIndex`].

use glam::{Vec3, Vec3Swizzles};

use super::grid::UnifiedSpatialIndex;
use super::shapes::{
    CollisionShape, EPS, ObbBasis2d, SlabHit, capsule_xz_obb, clip_slab_1d, normalize_2d_f64,
    sanitize_non_neg,
};
use super::{QueryFilter, SpatialBody, SweepHit};

/// Removes the inward component of `vel` along unit surface `hit_normal`,
/// preserving tangential velocity for crisp wall and hull sliding.
///
/// Returns `vel` unchanged when moving away from or parallel to the surface, or
/// when `hit_normal` is zero-length or non-finite.
pub fn slide_velocity(vel: Vec3, hit_normal: Vec3) -> Vec3 {
    let Some(n) = hit_normal.try_normalize() else {
        return vel;
    };
    let into = vel.dot(n);
    if into < 0.0 { vel - n * into } else { vel }
}

/// Exact continuous quadratic TOI solver for two moving circles in the XZ plane
/// over `[0.0, dt]`.
///
/// Handles already-overlapping circles (`time = 0.0`, `initial_overlap = true`,
/// outward separation normal), tangent misses, parallel/stationary relative
/// motion, and zero-length concentric centers with zero NaNs.
#[allow(clippy::too_many_arguments)]
pub fn sweep_circle_circle(
    a_pos: Vec3,
    a_vel: Vec3,
    a_r: f32,
    b_pos: Vec3,
    b_vel: Vec3,
    b_r: f32,
    dt: f32,
) -> Option<SweepHit> {
    if !a_pos.is_finite()
        || !a_vel.is_finite()
        || !b_pos.is_finite()
        || !b_vel.is_finite()
        || !a_r.is_finite()
        || !b_r.is_finite()
        || !dt.is_finite()
        || dt < 0.0
    {
        return None;
    }

    let r_sum = a_r.max(0.0) as f64 + b_r.max(0.0) as f64;
    let rb = b_r.max(0.0) as f64;
    let px = a_pos.x as f64 - b_pos.x as f64;
    let pz = a_pos.z as f64 - b_pos.z as f64;
    let vx = a_vel.x as f64 - b_vel.x as f64;
    let vz = a_vel.z as f64 - b_vel.z as f64;
    let c = px * px + pz * pz - r_sum * r_sum;
    let half_b = px * vx + pz * vz;
    let a = vx * vx + vz * vz;

    let make_hit = |t: f64, rel_x: f64, rel_z: f64, initial_overlap: bool| {
        let (nx, nz) = normalize_2d_f64(rel_x, rel_z, (-vx, -vz));
        let bx = b_pos.x as f64 + b_vel.x as f64 * t;
        let bz = b_pos.z as f64 + b_vel.z as f64 * t;
        let mid_y = if t == 0.0 {
            0.5 * (a_pos.y + b_pos.y)
        } else {
            (0.5 * ((a_pos.y as f64 + a_vel.y as f64 * t) + (b_pos.y as f64 + b_vel.y as f64 * t)))
                as f32
        };
        SweepHit {
            target_id: 0,
            time: t as f32,
            point: Vec3::new((bx + nx * rb) as f32, mid_y, (bz + nz * rb) as f32),
            normal: Vec3::new(nx as f32, 0.0, nz as f32),
            initial_overlap,
        }
    };

    if c < 0.0 {
        return Some(make_hit(0.0, px, pz, true));
    }
    if c == 0.0 {
        return (half_b < 0.0).then(|| make_hit(0.0, px, pz, false));
    }
    let t = solve_citardauq_entry(a, half_b, c, dt as f64)?;
    Some(make_hit(t, px + vx * t, pz + vz * t, false))
}

/// Exact continuous TOI solver for a circle sweeping against a stationary
/// oriented bounding box in the XZ plane over `[0.0, dt]`.
///
/// Solves against the exact Minkowski rounded rectangle (two face slabs plus
/// four corner disks of radius `r`) so corner approaches produce smooth radial
/// normals and points starting inside the expanded box's empty corner squares
/// never produce false `t = 0.0` overlaps.
#[allow(clippy::too_many_arguments)]
pub fn sweep_circle_obb(
    circle_pos: Vec3,
    circle_vel: Vec3,
    r: f32,
    obb_center: Vec3,
    obb_half: Vec3,
    obb_yaw: f32,
    dt: f32,
) -> Option<SweepHit> {
    if !circle_pos.is_finite()
        || !circle_vel.is_finite()
        || !r.is_finite()
        || !obb_center.is_finite()
        || !obb_half.is_finite()
        || !obb_yaw.is_finite()
        || !dt.is_finite()
        || dt < 0.0
    {
        return None;
    }

    let rad = r.max(0.0) as f64;
    let hx = obb_half.x.max(0.0) as f64;
    let hy = obb_half.y.max(0.0) as f64;
    let hz = obb_half.z.max(0.0) as f64;
    let dt64 = dt as f64;

    let basis = ObbBasis2d::from_yaw(obb_yaw);
    let (lo_x, lo_z) = basis.world_to_local_xz(
        circle_pos.x as f64 - obb_center.x as f64,
        circle_pos.z as f64 - obb_center.z as f64,
    );
    let (lv_x, lv_z) = basis.world_to_local_xz(circle_vel.x as f64, circle_vel.z as f64);

    // Closest point on the unexpanded box in local space.
    let cx = lo_x.clamp(-hx, hx);
    let cz = lo_z.clamp(-hz, hz);
    let diff_x = lo_x - cx;
    let diff_z = lo_z - cz;
    let dist_sq = diff_x * diff_x + diff_z * diff_z;
    let rad_sq = rad * rad;

    let make_hit = |t: f64, hit_lx: f64, hit_lz: f64, lnx: f64, lnz: f64, initial_overlap| {
        let (wnx, wnz) = basis.local_to_world_xz(lnx, lnz);
        let (wnx, wnz) = normalize_2d_f64(wnx, wnz, (-circle_vel.x as f64, -circle_vel.z as f64));
        let (wcx, wcz) = basis.local_to_world_xz(hit_lx.clamp(-hx, hx), hit_lz.clamp(-hz, hz));
        let hit_y = (circle_pos.y as f64 + circle_vel.y as f64 * t)
            .clamp(obb_center.y as f64 - hy, obb_center.y as f64 + hy);
        SweepHit {
            target_id: 0,
            time: t as f32,
            point: Vec3::new(
                (obb_center.x as f64 + wcx) as f32,
                hit_y as f32,
                (obb_center.z as f64 + wcz) as f32,
            ),
            normal: Vec3::new(wnx as f32, 0.0, wnz as f32),
            initial_overlap,
        }
    };

    if dist_sq == 0.0 {
        let pen_x = hx - lo_x.abs();
        let pen_z = hz - lo_z.abs();
        let strictly_inside = rad > 0.0 || (pen_x > 0.0 && pen_z > 0.0);
        let (lnx, lnz, contact_lx, contact_lz) = if pen_x <= pen_z {
            let s = if lo_x >= 0.0 { 1.0 } else { -1.0 };
            (s, 0.0, s * hx, lo_z)
        } else {
            let s = if lo_z >= 0.0 { 1.0 } else { -1.0 };
            (0.0, s, lo_x, s * hz)
        };
        if strictly_inside {
            return Some(make_hit(0.0, contact_lx, contact_lz, lnx, lnz, true));
        }
        return (lv_x * lnx + lv_z * lnz < 0.0)
            .then(|| make_hit(0.0, contact_lx, contact_lz, lnx, lnz, false));
    }
    if dist_sq < rad_sq {
        let (lnx, lnz) = normalize_2d_f64(diff_x, diff_z, (-lv_x, -lv_z));
        return Some(make_hit(0.0, cx, cz, lnx, lnz, true));
    }
    if dist_sq == rad_sq {
        let (lnx, lnz) = normalize_2d_f64(diff_x, diff_z, (-lv_x, -lv_z));
        return (lv_x * lnx + lv_z * lnz < 0.0).then(|| make_hit(0.0, cx, cz, lnx, lnz, false));
    }

    // Fast reject against outer bounding box before testing the rounded rectangle.
    sweep_point_aabb_2d(
        lo_x,
        lo_z,
        lv_x,
        lv_z,
        -(hx + rad),
        hx + rad,
        -(hz + rad),
        hz + rad,
        dt64,
    )?;

    let mut best: Option<(f64, f64, f64)> = None;
    let mut consider = |t: f64, lnx: f64, lnz: f64| {
        if t >= 0.0 && t <= dt64 && best.is_none_or(|(bt, _, _)| t < bt) {
            best = Some((t, lnx, lnz));
        }
    };

    // Horizontal and vertical Minkowski face slabs.
    if let Some((t, (lnx, lnz))) =
        sweep_point_aabb_2d(lo_x, lo_z, lv_x, lv_z, -hx, hx, -(hz + rad), hz + rad, dt64)
    {
        consider(t, lnx, lnz);
    }
    if let Some((t, (lnx, lnz))) =
        sweep_point_aabb_2d(lo_x, lo_z, lv_x, lv_z, -(hx + rad), hx + rad, -hz, hz, dt64)
    {
        consider(t, lnx, lnz);
    }
    // Exact corner disks of radius `rad`.
    if rad > 0.0 {
        for (sx, sz) in [(hx, hz), (hx, -hz), (-hx, hz), (-hx, -hz)] {
            if let Some(t) = ray_vs_disk_2d(lo_x - sx, lo_z - sz, lv_x, lv_z, rad, dt64) {
                let (lnx, lnz) =
                    normalize_2d_f64(lo_x + lv_x * t - sx, lo_z + lv_z * t - sz, (-lv_x, -lv_z));
                consider(t, lnx, lnz);
            }
        }
    }

    let (t, fallback_lnx, fallback_lnz) = best?;
    let hit_lx = lo_x + lv_x * t;
    let hit_lz = lo_z + lv_z * t;
    let hcx = hit_lx.clamp(-hx, hx);
    let hcz = hit_lz.clamp(-hz, hz);
    let (lnx, lnz) = normalize_2d_f64(hit_lx - hcx, hit_lz - hcz, (fallback_lnx, fallback_lnz));
    Some(make_hit(t, hcx, hcz, lnx, lnz, false))
}

/// Exact 3D slab test of ray `origin + dir * t` (`t in [0.0, max_t]`) against
/// an oriented bounding box rotated by `obb_yaw` around world Y.
///
/// Suitable for line-of-sight checks, blast exposure, airflow sheltering, and
/// fast projectile hit detection.
pub fn ray_vs_obb(
    origin: Vec3,
    dir: Vec3,
    max_t: f32,
    obb_center: Vec3,
    obb_half: Vec3,
    obb_yaw: f32,
) -> Option<SweepHit> {
    if !origin.is_finite()
        || !dir.is_finite()
        || !max_t.is_finite()
        || max_t < 0.0
        || !obb_center.is_finite()
        || !obb_half.is_finite()
        || !obb_yaw.is_finite()
    {
        return None;
    }

    let hx = obb_half.x.max(0.0) as f64;
    let hy = obb_half.y.max(0.0) as f64;
    let hz = obb_half.z.max(0.0) as f64;
    let basis = ObbBasis2d::from_yaw(obb_yaw);
    let (lo_x, lo_z) = basis.world_to_local_xz(
        origin.x as f64 - obb_center.x as f64,
        origin.z as f64 - obb_center.z as f64,
    );
    let lo_y = origin.y as f64 - obb_center.y as f64;
    let (ld_x, ld_z) = basis.world_to_local_xz(dir.x as f64, dir.z as f64);
    let ld_y = dir.y as f64;

    if lo_x.abs() <= hx && lo_y.abs() <= hy && lo_z.abs() <= hz {
        let px = hx - lo_x.abs();
        let py = hy - lo_y.abs();
        let pz = hz - lo_z.abs();
        let (lnx, lny, lnz) = if px <= py && px <= pz {
            (if lo_x >= 0.0 { 1.0 } else { -1.0 }, 0.0, 0.0)
        } else if py <= pz {
            (0.0, if lo_y >= 0.0 { 1.0 } else { -1.0 }, 0.0)
        } else {
            (0.0, 0.0, if lo_z >= 0.0 { 1.0 } else { -1.0 })
        };
        let (wnx, wnz) = basis.local_to_world_xz(lnx, lnz);
        return Some(SweepHit {
            target_id: 0,
            time: 0.0,
            point: origin,
            normal: Vec3::new(wnx as f32, lny as f32, wnz as f32),
            initial_overlap: true,
        });
    }

    let max_t64 = max_t as f64;
    let mut t_enter = 0.0_f64;
    let mut t_exit = max_t64;
    let mut enter_n = (0.0_f64, 0.0_f64, 0.0_f64);
    for (o, d, h, axis_n) in [
        (lo_x, ld_x, hx, (1.0, 0.0, 0.0)),
        (lo_y, ld_y, hy, (0.0, 1.0, 0.0)),
        (lo_z, ld_z, hz, (0.0, 0.0, 1.0)),
    ] {
        if let SlabHit::Entered(sign) = clip_slab_1d(o, d, -h, h, &mut t_enter, &mut t_exit)? {
            enter_n = (axis_n.0 * sign, axis_n.1 * sign, axis_n.2 * sign);
        }
    }
    if t_enter < 0.0 || t_enter > max_t64 {
        return None;
    }

    let (wnx, wnz) = basis.local_to_world_xz(enter_n.0, enter_n.2);
    Some(SweepHit {
        target_id: 0,
        time: t_enter as f32,
        point: Vec3::new(
            (origin.x as f64 + dir.x as f64 * t_enter) as f32,
            (origin.y as f64 + dir.y as f64 * t_enter) as f32,
            (origin.z as f64 + dir.z as f64 * t_enter) as f32,
        ),
        normal: Vec3::new(wnx as f32, enter_n.1 as f32, wnz as f32),
        initial_overlap: false,
    })
}

/// Exact 3D segment intersection test `[p0, p1]` against an oriented bounding
/// box rotated by `obb_yaw` around world Y.
///
/// Returned `SweepHit::time` is the fraction in `[0.0, 1.0]` along `p0 -> p1`.
pub fn sweep_segment_obb(
    p0: Vec3,
    p1: Vec3,
    obb_center: Vec3,
    obb_half: Vec3,
    obb_yaw: f32,
) -> Option<SweepHit> {
    ray_vs_obb(p0, p1 - p0, 1.0, obb_center, obb_half, obb_yaw)
}

/// Queries the earliest continuous collision for `body` over `[0.0, dt]`
/// against solid bodies on the same layer matching `mask`.
///
/// Uses `index.query_swept_aabb` over `body`'s swept AABB against indexed `t = 0`
/// bounds (plus the oversized bucket) for broadphase, then resolves exact
/// relative-velocity TOI across candidates with deterministic `(time, id)`
/// tie-breaking and vertical overlap interval intersection.
pub fn query_first_hit(
    index: &mut UnifiedSpatialIndex,
    body: &SpatialBody,
    dt: f32,
    mask: u32,
    scratch: &mut Vec<u32>,
) -> Option<SweepHit> {
    if !dt.is_finite()
        || dt < 0.0
        || mask == 0
        || !body.center.is_finite()
        || !body.velocity.is_finite()
    {
        return None;
    }

    let (min, max) = body.aabb();
    let filter = QueryFilter {
        layer: Some(body.layer),
        category_mask: mask,
        solid_only: true,
        exclude_id: Some(body.id),
        sorted: false,
    };
    index.query_swept_aabb(min.xz(), max.xz(), body.velocity.xz() * dt, filter, scratch);

    let (a_min_y, a_max_y) = body.vertical_span();
    let mut best: Option<SweepHit> = None;

    for &target_id in scratch.iter() {
        let Some(target) = index.get(target_id) else {
            continue;
        };
        if target.layer != body.layer {
            continue;
        }
        let (b_min_y, b_max_y) = target.vertical_span();
        let Some((vy_enter, vy_exit)) = vertical_overlap_interval(
            a_min_y,
            a_max_y,
            body.velocity.y,
            b_min_y,
            b_max_y,
            target.velocity.y,
            dt,
        ) else {
            continue;
        };
        let Some(mut hit) = sweep_bodies_xz(body, target, dt) else {
            continue;
        };
        if (hit.time as f64) > vy_exit + 1e-6 {
            continue;
        }
        if (hit.time as f64) < vy_enter {
            // Only accept a vertical-entry contact if the bodies still overlap horizontally.
            let te = vy_enter as f32;
            let mut a_at = *body;
            let mut b_at = *target;
            a_at.center += a_at.velocity * te;
            b_at.center += b_at.velocity * te;
            if sweep_bodies_xz(&a_at, &b_at, 0.0).is_none() {
                continue;
            }
            let a_mid_y = 0.5 * (a_min_y + a_max_y) + body.velocity.y * te;
            let b_mid_y = 0.5 * (b_min_y + b_max_y) + target.velocity.y * te;
            let ny = if a_mid_y >= b_mid_y { 1.0 } else { -1.0 };
            let contact_y = if ny > 0.0 {
                b_max_y + target.velocity.y * te
            } else {
                b_min_y + target.velocity.y * te
            };
            hit.time = te;
            hit.normal = Vec3::new(0.0, ny, 0.0);
            hit.point = Vec3::new(a_at.center.x, contact_y, a_at.center.z);
            hit.initial_overlap = false;
        }

        hit.target_id = target_id;
        let is_better = best.is_none_or(|prev| {
            hit.time
                .total_cmp(&prev.time)
                .then_with(|| hit.target_id.cmp(&prev.target_id))
                .is_lt()
        });
        if is_better {
            best = Some(hit);
        }
    }
    best
}

/// Exact XZ ray/segment intersection predicate used by `UnifiedSpatialIndex::query_ray_xz`.
pub(super) fn body_intersects_ray_xz(
    body: &SpatialBody,
    ox: f64,
    oz: f64,
    dx: f64,
    dz: f64,
    max_t: f64,
) -> bool {
    match body.shape {
        CollisionShape::Circle { radius, .. } => {
            let r = sanitize_non_neg(radius) as f64;
            let px = ox - body.center.x as f64;
            let pz = oz - body.center.z as f64;
            px * px + pz * pz <= r * r || ray_vs_disk_2d(px, pz, dx, dz, r, max_t).is_some()
        }
        CollisionShape::Obb { half_extents, yaw } => {
            let basis = ObbBasis2d::from_yaw(yaw);
            let (lo_x, lo_z) =
                basis.world_to_local_xz(ox - body.center.x as f64, oz - body.center.z as f64);
            let (ld_x, ld_z) = basis.world_to_local_xz(dx, dz);
            let hx = sanitize_non_neg(half_extents.x) as f64;
            let hz = sanitize_non_neg(half_extents.z) as f64;
            sweep_point_aabb_2d(lo_x, lo_z, ld_x, ld_z, -hx, hx, -hz, hz, max_t).is_some()
        }
        CollisionShape::Capsule { p0, p1, radius } => {
            let r = sanitize_non_neg(radius);
            let (center, half_len, yaw) = capsule_xz_obb(body.center + p0, body.center + p1);
            sweep_circle_obb(
                Vec3::new(ox as f32, center.y, oz as f32),
                Vec3::new(dx as f32, 0.0, dz as f32),
                r,
                center,
                Vec3::new(half_len as f32, 1.0, 0.0),
                yaw as f32,
                max_t as f32,
            )
            .is_some()
        }
    }
}

/// Solves `a * t^2 + 2 * half_b * t + c = 0` for the smallest entry root in `[0.0, max_t]`
/// using the Citardauq formula to avoid catastrophic cancellation when `a * c << half_b^2`.
#[inline]
fn solve_citardauq_entry(a: f64, half_b: f64, c: f64, max_t: f64) -> Option<f64> {
    if a <= EPS || half_b >= 0.0 {
        return None;
    }
    let disc = half_b * half_b - a * c;
    if disc < 0.0 {
        return None;
    }
    let q = -half_b + disc.sqrt();
    if q <= EPS {
        return None;
    }
    let t = c / q;
    (t >= 0.0 && t <= max_t).then_some(t)
}

#[inline]
fn ray_vs_disk_2d(px: f64, pz: f64, vx: f64, vz: f64, r: f64, dt: f64) -> Option<f64> {
    let a = vx * vx + vz * vz;
    if a <= EPS {
        return None;
    }
    let half_b = px * vx + pz * vz;
    let c = px * px + pz * pz - r * r;
    if c <= 0.0 {
        return (half_b < 0.0).then_some(0.0);
    }
    solve_citardauq_entry(a, half_b, c, dt)
}

#[allow(clippy::too_many_arguments)]
fn sweep_point_aabb_2d(
    ox: f64,
    oz: f64,
    vx: f64,
    vz: f64,
    min_x: f64,
    max_x: f64,
    min_z: f64,
    max_z: f64,
    dt: f64,
) -> Option<(f64, (f64, f64))> {
    let mut t_enter = 0.0_f64;
    let mut t_exit = dt;
    let mut enter_n = (0.0_f64, 0.0_f64);
    if let SlabHit::Entered(s) = clip_slab_1d(ox, vx, min_x, max_x, &mut t_enter, &mut t_exit)? {
        enter_n = (s, 0.0);
    }
    if let SlabHit::Entered(s) = clip_slab_1d(oz, vz, min_z, max_z, &mut t_enter, &mut t_exit)? {
        enter_n = (0.0, s);
    }
    (t_enter >= 0.0 && t_enter <= dt).then_some((t_enter, enter_n))
}

fn vertical_overlap_interval(
    a_min: f32,
    a_max: f32,
    a_vy: f32,
    b_min: f32,
    b_max: f32,
    b_vy: f32,
    dt: f32,
) -> Option<(f64, f64)> {
    let mut enter = 0.0_f64;
    let mut exit = dt as f64;
    clip_slab_1d(
        0.0,
        a_vy as f64 - b_vy as f64,
        b_min as f64 - a_max as f64,
        b_max as f64 - a_min as f64,
        &mut enter,
        &mut exit,
    )?;
    Some((enter, exit))
}

#[derive(Clone, Copy)]
struct ObbMotion2d {
    pos: Vec3,
    vel: Vec3,
    half: Vec3,
    yaw: f32,
}

impl ObbMotion2d {
    #[inline]
    fn new(pos: Vec3, vel: Vec3, half: Vec3, yaw: f32) -> Self {
        Self {
            pos,
            vel,
            half,
            yaw,
        }
    }

    #[inline]
    fn spine(pos: Vec3, vel: Vec3, half_len: f64, yaw: f64, half_z: f32) -> Self {
        Self::new(
            pos,
            vel,
            Vec3::new(half_len as f32, 0.0, half_z),
            yaw as f32,
        )
    }
}

fn sweep_obb_obb(a: ObbMotion2d, b: ObbMotion2d, dt: f32) -> Option<SweepHit> {
    let a_basis = ObbBasis2d::from_yaw(a.yaw);
    let b_basis = ObbBasis2d::from_yaw(b.yaw);
    let ahx = a.half.x.max(0.0) as f64;
    let ahz = a.half.z.max(0.0) as f64;
    let bhx = b.half.x.max(0.0) as f64;
    let bhz = b.half.z.max(0.0) as f64;

    let rx = a.pos.x as f64 - b.pos.x as f64;
    let rz = a.pos.z as f64 - b.pos.z as f64;
    let vx = a.vel.x as f64 - b.vel.x as f64;
    let vz = a.vel.z as f64 - b.vel.z as f64;
    let dt64 = dt as f64;

    let mut t_enter = f64::NEG_INFINITY;
    let mut t_exit = dt64;
    let mut enter_n = (1.0_f64, 0.0_f64);
    let mut all_overlap_t0 = true;
    let mut mtv_pen = f64::INFINITY;
    let mut mtv_n = (1.0_f64, 0.0_f64);

    let [ax, az] = a_basis.axes();
    let [bx, bz] = b_basis.axes();
    for axis in [ax, az, bx, bz] {
        let r_sum = a_basis.projected_half_extent(ahx, ahz, axis)
            + b_basis.projected_half_extent(bhx, bhz, axis);
        let d = rx * axis.0 + rz * axis.1;
        let v = vx * axis.0 + vz * axis.1;
        if d.abs() <= r_sum {
            let pen = r_sum - d.abs();
            if pen < mtv_pen {
                mtv_pen = pen;
                let s = if d >= 0.0 { 1.0 } else { -1.0 };
                mtv_n = (axis.0 * s, axis.1 * s);
            }
        } else {
            all_overlap_t0 = false;
        }
        if let SlabHit::Entered(sign) =
            clip_slab_1d(d, v, -r_sum, r_sum, &mut t_enter, &mut t_exit)?
        {
            enter_n = (axis.0 * sign, axis.1 * sign);
        }
    }

    let make_hit = |t: f64, n: (f64, f64), initial_overlap: bool| {
        let (nx, nz) = normalize_2d_f64(n.0, n.1, (-vx, -vz));
        let bx_t = b.pos.x as f64 + b.vel.x as f64 * t;
        let bz_t = b.pos.z as f64 + b.vel.z as f64 * t;
        let (la_x, la_z) = b_basis.world_to_local_xz(
            (a.pos.x as f64 + a.vel.x as f64 * t) - bx_t,
            (a.pos.z as f64 + a.vel.z as f64 * t) - bz_t,
        );
        let (wcx, wcz) = b_basis.local_to_world_xz(la_x.clamp(-bhx, bhx), la_z.clamp(-bhz, bhz));
        let mid_y =
            0.5 * ((a.pos.y as f64 + a.vel.y as f64 * t) + (b.pos.y as f64 + b.vel.y as f64 * t));
        SweepHit {
            target_id: 0,
            time: t as f32,
            point: Vec3::new((bx_t + wcx) as f32, mid_y as f32, (bz_t + wcz) as f32),
            normal: Vec3::new(nx as f32, 0.0, nz as f32),
            initial_overlap,
        }
    };

    if all_overlap_t0 {
        if mtv_pen > 0.0 {
            return Some(make_hit(0.0, mtv_n, true));
        }
        return (vx * mtv_n.0 + vz * mtv_n.1 < 0.0).then(|| make_hit(0.0, mtv_n, false));
    }
    (t_enter >= 0.0 && t_enter <= dt64).then(|| make_hit(t_enter, enter_n, false))
}

#[inline]
fn sweep_circle_obb_moving(
    circle_pos: Vec3,
    circle_vel: Vec3,
    r: f32,
    obb: ObbMotion2d,
    dt: f32,
) -> Option<SweepHit> {
    let mut hit = sweep_circle_obb(
        circle_pos,
        circle_vel - obb.vel,
        r,
        obb.pos,
        obb.half,
        obb.yaw,
        dt,
    )?;
    hit.point += obb.vel * hit.time;
    Some(hit)
}

#[inline]
fn flip_normal(mut hit: SweepHit) -> SweepHit {
    hit.normal = -hit.normal;
    hit
}

#[inline]
fn keep_earliest(best: &mut Option<SweepHit>, hit: SweepHit) {
    if best.is_none_or(|prev| hit.time < prev.time) {
        *best = Some(hit);
    }
}

fn sweep_capsule_obb_moving(
    w0: Vec3,
    w1: Vec3,
    cap_vel: Vec3,
    cap_r: f32,
    obb: ObbMotion2d,
    dt: f32,
) -> Option<SweepHit> {
    let (cap_center, half_len, cap_yaw) = capsule_xz_obb(w0, w1);
    let cap_obb = ObbMotion2d {
        pos: cap_center,
        vel: cap_vel,
        half: Vec3::new(half_len as f32, 0.0, cap_r.max(0.0)),
        yaw: cap_yaw as f32,
    };
    let mut best = sweep_obb_obb(cap_obb, obb, dt);
    for end in [w0, w1] {
        if let Some(hit) = sweep_circle_obb_moving(end, cap_vel, cap_r, obb, dt) {
            keep_earliest(&mut best, hit);
        }
    }
    best
}

fn sweep_bodies_xz(a: &SpatialBody, b: &SpatialBody, dt: f32) -> Option<SweepHit> {
    match (a.shape, b.shape) {
        (CollisionShape::Circle { radius: ar, .. }, CollisionShape::Circle { radius: br, .. }) => {
            sweep_circle_circle(a.center, a.velocity, ar, b.center, b.velocity, br, dt)
        }
        (CollisionShape::Circle { radius: ar, .. }, CollisionShape::Obb { half_extents, yaw }) => {
            let obb = ObbMotion2d::new(b.center, b.velocity, half_extents, yaw);
            sweep_circle_obb_moving(a.center, a.velocity, ar, obb, dt)
        }
        (CollisionShape::Obb { .. }, CollisionShape::Circle { .. }) => {
            sweep_bodies_xz(b, a, dt).map(flip_normal)
        }
        (
            CollisionShape::Obb {
                half_extents: ah,
                yaw: ay,
            },
            CollisionShape::Obb {
                half_extents: bh,
                yaw: by,
            },
        ) => sweep_obb_obb(
            ObbMotion2d::new(a.center, a.velocity, ah, ay),
            ObbMotion2d::new(b.center, b.velocity, bh, by),
            dt,
        ),
        (
            CollisionShape::Circle { radius: ar, .. },
            CollisionShape::Capsule { p0, p1, radius: br },
        ) => {
            let (cc, half_len, yaw) = capsule_xz_obb(b.center + p0, b.center + p1);
            let spine = ObbMotion2d::spine(cc, b.velocity, half_len, yaw, 0.0);
            sweep_circle_obb_moving(a.center, a.velocity, ar.max(0.0) + br.max(0.0), spine, dt)
        }
        (CollisionShape::Capsule { .. }, CollisionShape::Circle { .. }) => {
            sweep_bodies_xz(b, a, dt).map(flip_normal)
        }
        (
            CollisionShape::Capsule { p0, p1, radius: ar },
            CollisionShape::Obb { half_extents, yaw },
        ) => {
            let obb = ObbMotion2d::new(b.center, b.velocity, half_extents, yaw);
            sweep_capsule_obb_moving(a.center + p0, a.center + p1, a.velocity, ar, obb, dt)
        }
        (CollisionShape::Obb { .. }, CollisionShape::Capsule { .. }) => {
            sweep_bodies_xz(b, a, dt).map(flip_normal)
        }
        (
            CollisionShape::Capsule {
                p0: a0,
                p1: a1,
                radius: ar,
            },
            CollisionShape::Capsule {
                p0: b0,
                p1: b1,
                radius: br,
            },
        ) => {
            let r_sum = ar.max(0.0) + br.max(0.0);
            let (ac, ah, ay) = capsule_xz_obb(a.center + a0, a.center + a1);
            let (bc, bh, by) = capsule_xz_obb(b.center + b0, b.center + b1);
            // Core oriented boxes catch interior X-crossings where neither endpoint is near the other segment.
            let mut best = sweep_obb_obb(
                ObbMotion2d::spine(ac, a.velocity, ah, ay, ar.max(0.0)),
                ObbMotion2d::spine(bc, b.velocity, bh, by, br.max(0.0)),
                dt,
            );
            let a_spine = ObbMotion2d::spine(ac, a.velocity, ah, ay, 0.0);
            let b_spine = ObbMotion2d::spine(bc, b.velocity, bh, by, 0.0);
            for end_a in [a.center + a0, a.center + a1] {
                if let Some(hit) = sweep_circle_obb_moving(end_a, a.velocity, r_sum, b_spine, dt) {
                    keep_earliest(&mut best, hit);
                }
            }
            for end_b in [b.center + b0, b.center + b1] {
                if let Some(hit) = sweep_circle_obb_moving(end_b, b.velocity, r_sum, a_spine, dt) {
                    keep_earliest(&mut best, flip_normal(hit));
                }
            }
            best
        }
    }
}
