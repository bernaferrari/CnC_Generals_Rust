use glam::{Mat3, Vec3};

use super::rigid_body::RigidBody;

#[derive(Debug, Clone, Copy)]
pub(super) struct TriangleAabbHit {
    pub(super) normal: Vec3,
    pub(super) contact_point: Vec3,
    pub(super) penetration: f32,
}

pub(super) fn mesh_world_triangles(
    body: &RigidBody,
    vertices: &[Vec3],
    indices: &[u32],
) -> Vec<(Vec3, Vec3, Vec3)> {
    let rot = Mat3::from_quat(body.rotation);
    indices
        .as_chunks::<3>().0.iter()
        .filter_map(|tri| {
            let v0 = vertices.get(tri[0] as usize).copied()?;
            let v1 = vertices.get(tri[1] as usize).copied()?;
            let v2 = vertices.get(tri[2] as usize).copied()?;
            Some((
                body.position + rot * v0,
                body.position + rot * v1,
                body.position + rot * v2,
            ))
        })
        .collect()
}

pub(super) fn triangle_normal(v0: Vec3, v1: Vec3, v2: Vec3) -> Vec3 {
    (v1 - v0).cross(v2 - v0).normalize_or_zero()
}

pub(super) fn orient_normal(normal: Vec3, toward: Vec3) -> Option<Vec3> {
    let normal = normal.try_normalize()?;
    if normal.dot(toward) < 0.0 {
        Some(-normal)
    } else {
        Some(normal)
    }
}

pub(super) fn closest_point_on_triangle(point: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let ap = point - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }

    let bp = point - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return a + ab * v;
    }

    let cp = point - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return a + ac * w;
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return b + (c - b) * w;
    }

    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    a + ab * v + ac * w
}

fn project_triangle(axis: Vec3, v0: Vec3, v1: Vec3, v2: Vec3) -> (f32, f32) {
    let p0 = axis.dot(v0);
    let p1 = axis.dot(v1);
    let p2 = axis.dot(v2);
    (p0.min(p1).min(p2), p0.max(p1).max(p2))
}

fn test_triangle_aabb_axis(
    axis: Vec3,
    v0: Vec3,
    v1: Vec3,
    v2: Vec3,
    half_extents: Vec3,
    best_axis: &mut Vec3,
    best_penetration: &mut f32,
) -> bool {
    let Some(axis) = axis.try_normalize() else {
        return true;
    };

    let (tri_min, tri_max) = project_triangle(axis, v0, v1, v2);
    let box_radius = half_extents.x * axis.x.abs()
        + half_extents.y * axis.y.abs()
        + half_extents.z * axis.z.abs();

    if tri_min > box_radius || tri_max < -box_radius {
        return false;
    }

    let penetration = (box_radius - tri_min).min(tri_max + box_radius);
    if penetration < *best_penetration {
        let tri_center = (v0 + v1 + v2) / 3.0;
        *best_axis = if axis.dot(tri_center) < 0.0 {
            -axis
        } else {
            axis
        };
        *best_penetration = penetration;
    }

    true
}

pub(super) fn triangle_aabb_intersection(
    v0: Vec3,
    v1: Vec3,
    v2: Vec3,
    half_extents: Vec3,
) -> Option<TriangleAabbHit> {
    let edges = [v1 - v0, v2 - v1, v0 - v2];
    let mut best_axis = Vec3::Y;
    let mut best_penetration = f32::MAX;

    for axis in [Vec3::X, Vec3::Y, Vec3::Z, triangle_normal(v0, v1, v2)] {
        if !test_triangle_aabb_axis(
            axis,
            v0,
            v1,
            v2,
            half_extents,
            &mut best_axis,
            &mut best_penetration,
        ) {
            return None;
        }
    }

    for edge in edges {
        for axis in [
            Vec3::X.cross(edge),
            Vec3::Y.cross(edge),
            Vec3::Z.cross(edge),
        ] {
            if !test_triangle_aabb_axis(
                axis,
                v0,
                v1,
                v2,
                half_extents,
                &mut best_axis,
                &mut best_penetration,
            ) {
                return None;
            }
        }
    }

    let centroid = (v0 + v1 + v2) / 3.0;
    Some(TriangleAabbHit {
        normal: best_axis,
        contact_point: closest_point_on_aabb(centroid, half_extents),
        penetration: best_penetration.max(0.001),
    })
}

fn segment_triangle_intersection(a: Vec3, b: Vec3, v0: Vec3, v1: Vec3, v2: Vec3) -> Option<Vec3> {
    let direction = b - a;
    let edge1 = v1 - v0;
    let edge2 = v2 - v0;
    let pvec = direction.cross(edge2);
    let det = edge1.dot(pvec);
    if det.abs() < 0.000001 {
        return None;
    }

    let inv_det = 1.0 / det;
    let tvec = a - v0;
    let u = tvec.dot(pvec) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }

    let qvec = tvec.cross(edge1);
    let v = direction.dot(qvec) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }

    let t = edge2.dot(qvec) * inv_det;
    if !(0.0..=1.0).contains(&t) {
        return None;
    }

    Some(a + direction * t)
}

pub(super) fn closest_segment_triangle_points(
    a: Vec3,
    b: Vec3,
    v0: Vec3,
    v1: Vec3,
    v2: Vec3,
) -> (Vec3, Vec3) {
    if let Some(point) = segment_triangle_intersection(a, b, v0, v1, v2) {
        return (point, point);
    }

    let mut best_segment_point = a;
    let mut best_triangle_point = closest_point_on_triangle(a, v0, v1, v2);
    let mut best_distance = best_segment_point.distance_squared(best_triangle_point);

    {
        let endpoint = b;
        let triangle_point = closest_point_on_triangle(endpoint, v0, v1, v2);
        let distance = endpoint.distance_squared(triangle_point);
        if distance < best_distance {
            best_distance = distance;
            best_segment_point = endpoint;
            best_triangle_point = triangle_point;
        }
    }

    for (edge_a, edge_b) in [(v0, v1), (v1, v2), (v2, v0)] {
        let (segment_point, triangle_point) = closest_points_between_segments(a, b, edge_a, edge_b);
        let distance = segment_point.distance_squared(triangle_point);
        if distance < best_distance {
            best_distance = distance;
            best_segment_point = segment_point;
            best_triangle_point = triangle_point;
        }
    }

    (best_segment_point, best_triangle_point)
}

fn point_in_triangle(point: Vec3, a: Vec3, b: Vec3, c: Vec3) -> bool {
    point.distance_squared(closest_point_on_triangle(point, a, b, c)) <= 0.000001
}

fn project_to_2d(point: Vec3, drop_axis: usize) -> (f32, f32) {
    match drop_axis {
        0 => (point.y, point.z),
        1 => (point.x, point.z),
        _ => (point.x, point.y),
    }
}

fn orient_2d(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

fn on_segment_2d(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> bool {
    p.0 >= a.0.min(b.0) - 0.000001
        && p.0 <= a.0.max(b.0) + 0.000001
        && p.1 >= a.1.min(b.1) - 0.000001
        && p.1 <= a.1.max(b.1) + 0.000001
        && orient_2d(a, b, p).abs() <= 0.000001
}

fn segments_intersect_2d(a0: (f32, f32), a1: (f32, f32), b0: (f32, f32), b1: (f32, f32)) -> bool {
    let o1 = orient_2d(a0, a1, b0);
    let o2 = orient_2d(a0, a1, b1);
    let o3 = orient_2d(b0, b1, a0);
    let o4 = orient_2d(b0, b1, a1);

    if o1.signum() != o2.signum() && o3.signum() != o4.signum() {
        return true;
    }

    on_segment_2d(a0, a1, b0)
        || on_segment_2d(a0, a1, b1)
        || on_segment_2d(b0, b1, a0)
        || on_segment_2d(b0, b1, a1)
}

fn point_in_triangle_2d(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let o1 = orient_2d(a, b, p);
    let o2 = orient_2d(b, c, p);
    let o3 = orient_2d(c, a, p);
    let has_neg = o1 < -0.000001 || o2 < -0.000001 || o3 < -0.000001;
    let has_pos = o1 > 0.000001 || o2 > 0.000001 || o3 > 0.000001;
    !(has_neg && has_pos)
}

fn coplanar_triangles_intersect(
    a0: Vec3,
    a1: Vec3,
    a2: Vec3,
    b0: Vec3,
    b1: Vec3,
    b2: Vec3,
) -> bool {
    let normal = triangle_normal(a0, a1, a2);
    if normal == Vec3::ZERO {
        return false;
    }

    if normal.dot(b0 - a0).abs() > 0.0001
        || normal.dot(b1 - a0).abs() > 0.0001
        || normal.dot(b2 - a0).abs() > 0.0001
    {
        return false;
    }

    let abs_normal = normal.abs();
    let drop_axis = if abs_normal.x > abs_normal.y && abs_normal.x > abs_normal.z {
        0
    } else if abs_normal.y > abs_normal.z {
        1
    } else {
        2
    };

    let a = [
        project_to_2d(a0, drop_axis),
        project_to_2d(a1, drop_axis),
        project_to_2d(a2, drop_axis),
    ];
    let b = [
        project_to_2d(b0, drop_axis),
        project_to_2d(b1, drop_axis),
        project_to_2d(b2, drop_axis),
    ];

    for edge_a in [(a[0], a[1]), (a[1], a[2]), (a[2], a[0])] {
        for edge_b in [(b[0], b[1]), (b[1], b[2]), (b[2], b[0])] {
            if segments_intersect_2d(edge_a.0, edge_a.1, edge_b.0, edge_b.1) {
                return true;
            }
        }
    }

    point_in_triangle_2d(a[0], b[0], b[1], b[2]) || point_in_triangle_2d(b[0], a[0], a[1], a[2])
}

pub(super) fn triangles_intersect(
    a0: Vec3,
    a1: Vec3,
    a2: Vec3,
    b0: Vec3,
    b1: Vec3,
    b2: Vec3,
) -> bool {
    for (p0, p1) in [(a0, a1), (a1, a2), (a2, a0)] {
        if segment_triangle_intersection(p0, p1, b0, b1, b2).is_some() {
            return true;
        }
    }

    for (p0, p1) in [(b0, b1), (b1, b2), (b2, b0)] {
        if segment_triangle_intersection(p0, p1, a0, a1, a2).is_some() {
            return true;
        }
    }

    point_in_triangle(a0, b0, b1, b2)
        || point_in_triangle(b0, a0, a1, a2)
        || coplanar_triangles_intersect(a0, a1, a2, b0, b1, b2)
}

pub(super) fn capsule_segment_endpoints(body: &RigidBody, height: f32) -> (Vec3, Vec3) {
    let axis = body.rotation * Vec3::Y;
    let half_axis = axis * (height * 0.5);
    (body.position - half_axis, body.position + half_axis)
}

pub(super) fn closest_point_on_segment(point: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let ab = b - a;
    let denom = ab.length_squared();
    if denom <= 0.000001 {
        return a;
    }

    let t = ((point - a).dot(ab) / denom).clamp(0.0, 1.0);
    a + ab * t
}

fn closest_point_on_aabb(point: Vec3, half_extents: Vec3) -> Vec3 {
    Vec3::new(
        point.x.clamp(-half_extents.x, half_extents.x),
        point.y.clamp(-half_extents.y, half_extents.y),
        point.z.clamp(-half_extents.z, half_extents.z),
    )
}

fn segment_aabb_distance_at(a: Vec3, b: Vec3, half_extents: Vec3, t: f32) -> (f32, Vec3, Vec3) {
    let segment_point = a + (b - a) * t;
    let box_point = closest_point_on_aabb(segment_point, half_extents);
    (
        segment_point.distance_squared(box_point),
        segment_point,
        box_point,
    )
}

pub(super) fn closest_segment_point_to_aabb(a: Vec3, b: Vec3, half_extents: Vec3) -> (Vec3, Vec3) {
    if a.distance_squared(b) <= 0.000001 {
        let box_point = closest_point_on_aabb(a, half_extents);
        return (a, box_point);
    }

    let mut lo = 0.0;
    let mut hi = 1.0;
    for _ in 0..48 {
        let m1 = lo + (hi - lo) / 3.0;
        let m2 = hi - (hi - lo) / 3.0;
        let d1 = segment_aabb_distance_at(a, b, half_extents, m1).0;
        let d2 = segment_aabb_distance_at(a, b, half_extents, m2).0;

        if d1 < d2 {
            hi = m2;
        } else {
            lo = m1;
        }
    }

    let t = (lo + hi) * 0.5;
    let (_, segment_point, box_point) = segment_aabb_distance_at(a, b, half_extents, t);
    (segment_point, box_point)
}

pub(super) fn closest_points_between_segments(
    p1: Vec3,
    q1: Vec3,
    p2: Vec3,
    q2: Vec3,
) -> (Vec3, Vec3) {
    let d1 = q1 - p1;
    let d2 = q2 - p2;
    let r = p1 - p2;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);

    let (s, t) = if a <= 0.000001 && e <= 0.000001 {
        (0.0, 0.0)
    } else if a <= 0.000001 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = d1.dot(r);
        if e <= 0.000001 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s = if denom != 0.0 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t = (b * s + f) / e;

            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }

            (s, t)
        }
    };

    (p1 + d1 * s, p2 + d2 * t)
}

pub(super) fn update_closest_ray_hit(
    closest: &mut Option<(f32, Vec3)>,
    distance: f32,
    normal: Vec3,
) {
    if normal == Vec3::ZERO {
        return;
    }

    if closest
        .as_ref()
        .map(|(closest_distance, _)| distance < *closest_distance)
        .unwrap_or(true)
    {
        *closest = Some((distance, normal));
    }
}

pub(super) fn ray_sphere_intersection_local(
    origin: Vec3,
    direction: Vec3,
    center: Vec3,
    radius: f32,
    max_distance: f32,
) -> Option<(f32, Vec3)> {
    let oc = origin - center;
    let a = direction.dot(direction);
    let b = 2.0 * oc.dot(direction);
    let c = oc.dot(oc) - radius * radius;
    let discriminant = b * b - 4.0 * a * c;

    if discriminant < 0.0 {
        return None;
    }

    let sqrt_disc = discriminant.sqrt();
    let t1 = (-b - sqrt_disc) / (2.0 * a);
    let t2 = (-b + sqrt_disc) / (2.0 * a);
    let t = if t1 >= 0.0 { t1 } else { t2 };
    if t < 0.0 || t > max_distance {
        return None;
    }

    let point = origin + direction * t;
    Some((t, (point - center).normalize_or_zero()))
}

pub(super) fn ray_triangle_intersection(
    origin: Vec3,
    direction: Vec3,
    v0: Vec3,
    v1: Vec3,
    v2: Vec3,
) -> Option<(f32, Vec3)> {
    let edge1 = v1 - v0;
    let edge2 = v2 - v0;
    let normal = edge1.cross(edge2).normalize_or_zero();
    if normal == Vec3::ZERO {
        return None;
    }

    let pvec = direction.cross(edge2);
    let det = edge1.dot(pvec);
    if det.abs() < 0.000001 {
        return None;
    }

    let inv_det = 1.0 / det;
    let tvec = origin - v0;
    let u = tvec.dot(pvec) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }

    let qvec = tvec.cross(edge1);
    let v = direction.dot(qvec) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }

    let distance = edge2.dot(qvec) * inv_det;
    if distance < 0.0 {
        return None;
    }

    Some((distance, normal))
}
