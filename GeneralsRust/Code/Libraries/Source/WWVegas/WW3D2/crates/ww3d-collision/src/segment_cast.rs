//! Ordered finite segment tests from WWMath's `colmathline.cpp` and `tri.cpp`.

use crate::intersection::CastResult;
use glam::Vec3;

const NEGATIVE_FACE: usize = 0;
const POSITIVE_FACE: usize = 1;
const BETWEEN_FACES: usize = 2;

const FACE_NORMALS: [[Vec3; 2]; 3] = [
    [Vec3::NEG_X, Vec3::X],
    [Vec3::NEG_Y, Vec3::Y],
    [Vec3::NEG_Z, Vec3::Z],
];

/// Original box-test outcome, before applying the caller's fraction limit.
pub enum AlignedBoxHit {
    StartsInside,
    Face {
        fraction: f32,
        axis: usize,
        negative: bool,
    },
}

/// Test_Aligned_Box uses the segment displacement and chooses the latest
/// candidate entry plane. Equal fractions keep X before Y before Z.
pub fn aligned_box_hit(
    start: Vec3,
    displacement: Vec3,
    center: Vec3,
    extent: Vec3,
) -> Option<AlignedBoxHit> {
    let min = center - extent;
    let max = center + extent;
    let mut candidate = [0.0; 3];
    let mut faces = [BETWEEN_FACES; 3];

    for axis in 0..3 {
        if start[axis] < min[axis] {
            faces[axis] = NEGATIVE_FACE;
            candidate[axis] = min[axis];
        } else if start[axis] > max[axis] {
            faces[axis] = POSITIVE_FACE;
            candidate[axis] = max[axis];
        }
    }
    if faces == [BETWEEN_FACES; 3] {
        return Some(AlignedBoxHit::StartsInside);
    }

    let mut entry = [-1.0; 3];
    for axis in 0..3 {
        if faces[axis] != BETWEEN_FACES && displacement[axis] != 0.0 {
            entry[axis] = (candidate[axis] - start[axis]) / displacement[axis];
        }
    }
    let mut plane = 0;
    for axis in 1..3 {
        if entry[axis] > entry[plane] {
            plane = axis;
        }
    }
    let fraction = entry[plane];
    if fraction < 0.0 {
        return None;
    }
    for axis in 0..3 {
        if plane != axis {
            let coordinate = start[axis] + fraction * displacement[axis];
            if coordinate < min[axis] || coordinate > max[axis] {
                return None;
            }
        }
    }

    Some(AlignedBoxHit::Face {
        fraction,
        axis: plane,
        negative: faces[plane] == NEGATIVE_FACE,
    })
}

/// Apply a box hit to the running cast. An inside start sets only StartBad.
pub fn cast_aabox(
    start: Vec3,
    displacement: Vec3,
    center: Vec3,
    extent: Vec3,
    result: &mut CastResult,
) -> bool {
    match aligned_box_hit(start, displacement, center, extent) {
        Some(AlignedBoxHit::StartsInside) => {
            result.start_bad = true;
            true
        }
        Some(AlignedBoxHit::Face {
            fraction,
            axis,
            negative,
        }) if fraction < result.fraction => {
            result.fraction = fraction;
            result.normal = FACE_NORMALS[axis][if negative {
                NEGATIVE_FACE
            } else {
                POSITIVE_FACE
            }];
            if result.compute_contact_point {
                result.contact_point = start + fraction * displacement;
            }
            true
        }
        _ => false,
    }
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    (a.x * b.x + a.y * b.y) + a.z * b.z
}

/// Compute the ordered-corner normal using the original zero-length policy.
pub fn triangle_normal(vertices: &[Vec3; 3]) -> Vec3 {
    let normal = (vertices[1] - vertices[0]).cross(vertices[2] - vertices[0]);
    let squared = dot(normal, normal);
    if squared != 0.0 {
        normal * (1.0 / (f64::from(squared).sqrt() as f32))
    } else {
        normal
    }
}

/// Project away the largest normal component, with ties in X, Y, Z order.
pub fn triangle_projection_axes(normal: Vec3) -> (usize, usize) {
    let abs = normal.abs();
    let mut dominant = 0;
    if abs.y > abs.x {
        dominant = 1;
    }
    if abs.z > abs[dominant] {
        dominant = 2;
    }
    match dominant {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    }
}

/// Test a coplanar point against the three ordered projected edges.
pub fn triangle_contains_point(vertices: &[Vec3; 3], normal: Vec3, point: Vec3) -> bool {
    let (x, y) = triangle_projection_axes(normal);
    let mut sides = [false; 3];
    for (i, side) in sides.iter_mut().enumerate() {
        let a = vertices[i];
        let b = vertices[(i + 1) % 3];
        let edge_x = b[x] - a[x];
        let edge_y = b[y] - a[y];
        let dx = point[x] - a[x];
        let dy = point[y] - a[y];
        *side = edge_x * dy - edge_y * dx >= 0.0;
    }
    sides[0] == sides[1] && sides[1] == sides[2]
}

/// Cast on a triangle using its supplied normal and the running fraction limit.
pub fn cast_triangle(
    start: Vec3,
    displacement: Vec3,
    vertices: &[Vec3; 3],
    normal: Vec3,
    result: &mut CastResult,
) -> bool {
    let distance = dot(normal, vertices[0]);
    let denominator = dot(normal, displacement);
    if denominator == 0.0 {
        return false;
    }
    let fraction = -(dot(normal, start) - distance) / denominator;
    if fraction < 0.0 || fraction > 1.0 {
        return false;
    }
    let point = start + fraction * displacement;
    if !triangle_contains_point(vertices, normal, point) {
        return false;
    }
    if fraction < result.fraction {
        result.fraction = fraction;
        result.normal = normal;
        if result.compute_contact_point {
            result.contact_point = point;
        }
        return true;
    }
    false
}
