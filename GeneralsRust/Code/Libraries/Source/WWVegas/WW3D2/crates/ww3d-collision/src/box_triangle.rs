//! Box and triangle tests used by mesh casts and polygon selection.
//!
//! The aligned tests follow WWMath's `colmathaabtri.cpp` axis order. The
//! oriented sweep preserves the Rust WWMath path through box-local space.

use crate::{AABoxClass, OBBoxClass, intersection::CastResult, segment_cast::triangle_normal};
use glam::{Mat3, Vec3};

const EPSILON: f32 = 0.0001;
const EPSILON2: f32 = EPSILON * EPSILON;
const COLLISION_EPSILON: f32 = 0.001;

fn rotate(basis: &Mat3, vector: Vec3) -> Vec3 {
    basis.x_axis * vector.x + basis.y_axis * vector.y + basis.z_axis * vector.z
}

/// Sweep an axis-aligned box against a stationary triangle.
pub fn cast_aabox(
    box_ref: &AABoxClass,
    movement: &Vec3,
    vertices: &[Vec3; 3],
    normal: Vec3,
    result: &mut CastResult,
) -> bool {
    let mut context = AABTriCollisionContext::new(box_ref, *movement, vertices, normal);

    // Test triangle normal
    if context.check_normal_axis() {
        return finalize_aabtri_collision(context, result);
    }

    // Test box axes
    for axis in 0..3 {
        if context.check_basis_axis(axis) {
            return finalize_aabtri_collision(context, result);
        }
    }

    // Test cross product axes
    for box_axis in 0..3 {
        for edge_idx in 0..3 {
            if context.check_cross_axis(box_axis, edge_idx) {
                return finalize_aabtri_collision(context, result);
            }
        }
    }

    // Test axes based on movement vector
    if !context.start_bad {
        for axis in 0..3 {
            if context.check_move_axis(axis) {
                return finalize_aabtri_collision(context, result);
            }
        }
    }

    finalize_aabtri_collision(context, result)
}

/// Sweep an oriented box against a moving triangle in the box basis.
pub fn cast_obbox(
    box_ref: &OBBoxClass,
    movement: &Vec3,
    vertices: &[Vec3; 3],
    tri_move: &Vec3,
    result: &mut CastResult,
) -> bool {
    let basis = Mat3::from_cols_array_2d(&box_ref.basis.map(|axis| axis.to_array()));
    let inverse = basis.transpose();
    let local_move = rotate(&inverse, *movement - *tri_move);
    let local_vertices = vertices.map(|vertex| rotate(&inverse, vertex - box_ref.center));
    let local_box = AABoxClass::from_center_extent(Vec3::ZERO, box_ref.extent);
    let local_normal = triangle_normal(&local_vertices);
    let mut local_result = CastResult {
        start_bad: false,
        fraction: result.fraction,
        normal: Vec3::ZERO,
        surface_type: result.surface_type,
        compute_contact_point: result.compute_contact_point,
        contact_point: Vec3::ZERO,
    };
    if cast_aabox(
        &local_box,
        &local_move,
        &local_vertices,
        local_normal,
        &mut local_result,
    ) {
        result.start_bad = local_result.start_bad;
        result.fraction = local_result.fraction;
        result.normal = rotate(&basis, local_result.normal);
        result.surface_type = local_result.surface_type;
        if result.compute_contact_point {
            result.contact_point = box_ref.center + rotate(&basis, local_result.contact_point);
        }
        true
    } else {
        false
    }
}

/// Test strict overlap between an aligned box and the triangle.
pub fn intersects_aabox(box_ref: &AABoxClass, vertices: &[Vec3; 3]) -> bool {
    // Use separating axis theorem with 13 potential separating axes
    let context = AABTriIntersectContext::new(box_ref, vertices);

    // Test triangle normal
    if context.check_normal_axis() {
        return false;
    }

    // Test box axes (3 tests)
    if context.check_basis_axis(0, box_ref.extent.x) {
        return false;
    }
    if context.check_basis_axis(1, box_ref.extent.y) {
        return false;
    }
    if context.check_basis_axis(2, box_ref.extent.z) {
        return false;
    }

    // Test cross product axes (9 tests)
    for box_axis in 0..3 {
        for edge_idx in 0..3 {
            if context.check_cross_axis(box_axis, edge_idx) {
                return false;
            }
        }
    }

    true
}

fn finalize_aabtri_collision(mut context: AABTriCollisionContext, result: &mut CastResult) -> bool {
    if context.max_frac < 0.0 {
        context.max_frac = 0.0;
    }

    if context.start_bad {
        result.start_bad = true;
        result.fraction = 0.0;
        result.normal = context.triangle_normal;
        return true;
    }

    if context.max_frac <= result.fraction && context.max_frac < 1.0 {
        let normal = context.compute_contact_normal();

        if (context.max_frac - result.fraction).abs() > EPSILON
            || normal.dot(context.box_move) < result.normal.dot(context.box_move)
        {
            result.normal = normal;
        }

        result.fraction = context.max_frac;

        if result.compute_contact_point {
            result.contact_point = context.compute_contact_point();
        }

        return true;
    }

    false
}

const AXIS_INTERSECTION: i32 = 0;
const AXIS_N: i32 = 1;
const AXIS_A0: i32 = 2;
const AXIS_A1: i32 = 3;
const AXIS_A2: i32 = 4;
const AXIS_A0E0: i32 = 5;

/// C++ colmathaabtri.cpp BTCollisionStruct + axis tests.
struct AABTriCollisionContext {
    box_ref: AABoxClass,
    triangle_normal: Vec3,
    box_move: Vec3,
    start_bad: bool,
    max_frac: f32,
    axis_id: i32,
    point: i32,
    side: i32,
    test_axis_id: i32,
    test_side: i32,
    test_point: i32,
    test_axis: Vec3,
    d: Vec3,
    movement: Vec3,
    edges: [Vec3; 3],
    normal: Vec3,
    ae: [[f32; 3]; 3],
    an: [f32; 3],
    axe: [[Vec3; 3]; 3],
}

impl AABTriCollisionContext {
    fn new(
        box_ref: &AABoxClass,
        box_move: Vec3,
        vertices: &[Vec3; 3],
        triangle_normal: Vec3,
    ) -> Self {
        let d = vertices[0] - box_ref.center;
        let edges = [
            vertices[1] - vertices[0],
            vertices[2] - vertices[0],
            (vertices[2] - vertices[0]) - (vertices[1] - vertices[0]),
        ];
        let normal = edges[0].cross(edges[1]);
        let ae = [
            [edges[0].x, edges[1].x, edges[2].x],
            [edges[0].y, edges[1].y, edges[2].y],
            [edges[0].z, edges[1].z, edges[2].z],
        ];
        let an = [normal.x, normal.y, normal.z];
        Self {
            box_ref: *box_ref,
            triangle_normal,
            box_move,
            start_bad: true,
            max_frac: -0.01,
            axis_id: AXIS_INTERSECTION,
            point: 0,
            side: 0,
            test_axis_id: AXIS_INTERSECTION,
            test_side: 1,
            test_point: 0,
            test_axis: Vec3::ZERO,
            d,
            movement: box_move - Vec3::ZERO,
            edges,
            normal,
            ae,
            an,
            axe: [[Vec3::ZERO; 3]; 3],
        }
    }

    /// C++ aabtri_separation_test
    fn separation_test(&mut self, lp: f32, leb0: f32, leb1: f32) -> bool {
        let mut eps = 0.0;
        if lp - leb0 <= 0.0 {
            eps = COLLISION_EPSILON * self.test_axis.length();
        }
        if lp - leb0 > -eps {
            self.start_bad = false;
            if leb1 - leb0 > 0.0 {
                let frac = (lp - leb0) / (leb1 - leb0);
                if frac >= 1.0 {
                    self.axis_id = self.test_axis_id;
                    self.max_frac = 1.0;
                    return true;
                } else if frac > self.max_frac {
                    self.max_frac = frac;
                    self.axis_id = self.test_axis_id;
                    self.side = self.test_side;
                    self.point = self.test_point;
                }
            } else {
                self.axis_id = self.test_axis_id;
                self.max_frac = 1.0;
                return true;
            }
        }
        false
    }

    /// C++ aabtri_check_normal_axis
    fn check_normal_axis(&mut self) -> bool {
        self.test_axis = self.normal;
        self.test_axis_id = AXIS_N;
        let mut dist = self.d.dot(self.test_axis);
        let mut axismove = self.movement.dot(self.test_axis);
        if dist < 0.0 {
            dist = -dist;
            axismove = -axismove;
            self.test_axis = -self.test_axis;
            self.test_side = -1;
        } else {
            self.test_side = 1;
        }
        let leb0 = self.box_ref.extent.x * self.an[0].abs()
            + self.box_ref.extent.y * self.an[1].abs()
            + self.box_ref.extent.z * self.an[2].abs();
        let leb1 = leb0 + axismove;
        self.test_point = 0;
        self.separation_test(dist, leb0, leb1)
    }

    /// C++ aabtri_check_basis_axis
    fn check_basis_axis(&mut self, axis: usize) -> bool {
        self.test_axis = match axis {
            0 => Vec3::X,
            1 => Vec3::Y,
            _ => Vec3::Z,
        };
        self.test_axis_id = AXIS_A0 + axis as i32;
        let mut dist = self.d.dot(self.test_axis);
        let mut axismove = self.movement.dot(self.test_axis);
        let mut dp1 = self.ae[axis][0];
        let mut dp2 = self.ae[axis][1];
        if dist < 0.0 {
            dist = -dist;
            axismove = -axismove;
            dp1 = -dp1;
            dp2 = -dp2;
            self.test_axis = -self.test_axis;
            self.test_side = -1;
        } else {
            self.test_side = 1;
        }
        let leb0 = match axis {
            0 => self.box_ref.extent.x,
            1 => self.box_ref.extent.y,
            _ => self.box_ref.extent.z,
        };
        let leb1 = leb0 + axismove;
        let mut lp = 0.0;
        self.test_point = 0;
        if dp1 < lp {
            lp = dp1;
            self.test_point = 1;
        }
        if dp2 < lp {
            lp = dp2;
            self.test_point = 2;
        }
        self.separation_test(dist + lp, leb0, leb1)
    }

    /// C++ aabtri_check_cross_axis
    fn check_cross_axis(&mut self, box_axis: usize, edge_idx: usize) -> bool {
        let e = self.edges[edge_idx];
        let axis = match box_axis {
            0 => Vec3::new(0.0, -e.z, e.y),
            1 => Vec3::new(e.z, 0.0, -e.x),
            _ => Vec3::new(-e.y, e.x, 0.0),
        };
        self.axe[box_axis][edge_idx] = axis;
        if axis.length_squared() <= EPSILON2 {
            return false;
        }
        self.test_axis = axis;
        self.test_axis_id = AXIS_A0E0 + (edge_idx as i32) * 3 + box_axis as i32;
        let mut dp = if edge_idx == 0 {
            self.an[box_axis]
        } else {
            -self.an[box_axis]
        };
        let dpi = if edge_idx == 0 { 2 } else { 1 };
        let leb0 = match box_axis {
            0 => {
                self.box_ref.extent.y * self.ae[2][edge_idx].abs()
                    + self.box_ref.extent.z * self.ae[1][edge_idx].abs()
            }
            1 => {
                self.box_ref.extent.x * self.ae[2][edge_idx].abs()
                    + self.box_ref.extent.z * self.ae[0][edge_idx].abs()
            }
            _ => {
                self.box_ref.extent.x * self.ae[1][edge_idx].abs()
                    + self.box_ref.extent.y * self.ae[0][edge_idx].abs()
            }
        };
        let mut p0 = self.d.dot(self.test_axis);
        let mut axismove = self.movement.dot(self.test_axis);
        if p0 < 0.0 {
            p0 = -p0;
            axismove = -axismove;
            dp = -dp;
            self.test_axis = -self.test_axis;
            self.test_side = -1;
        } else {
            self.test_side = 1;
        }
        let leb1 = leb0 + axismove;
        let mut lp = 0.0;
        self.test_point = 0;
        if dp < 0.0 {
            lp = dp;
            self.test_point = dpi;
        }
        self.separation_test(p0 + lp, leb0, leb1)
    }

    /// C++ last-ditch A0/A1/A2 × Move axes
    fn check_move_axis(&mut self, axis: usize) -> bool {
        self.test_point = self.point;
        self.test_axis_id = self.axis_id;
        self.test_axis = match axis {
            0 => Vec3::new(0.0, -self.movement.z, self.movement.y),
            1 => Vec3::new(self.movement.z, 0.0, -self.movement.x),
            _ => Vec3::new(-self.movement.y, self.movement.x, 0.0),
        };
        if self.test_axis.length_squared() <= EPSILON2 {
            return false;
        }
        let mut dist = self.d.dot(self.test_axis);
        let mut axismove = self.movement.dot(self.test_axis);
        if dist < 0.0 {
            dist = -dist;
            axismove = -axismove;
            self.test_axis = -self.test_axis;
            self.test_side = -1;
        } else {
            self.test_side = 1;
        }
        let leb0 = self.box_ref.extent.x * self.test_axis.x.abs()
            + self.box_ref.extent.y * self.test_axis.y.abs()
            + self.box_ref.extent.z * self.test_axis.z.abs();
        let leb1 = leb0 + axismove;
        let mut lp = 0.0;
        let tmp0 = self.edges[0].dot(self.test_axis);
        if tmp0 < lp {
            lp = tmp0;
        }
        let tmp1 = self.edges[1].dot(self.test_axis);
        if tmp1 < lp {
            lp = tmp1;
        }
        self.separation_test(dist + lp, leb0, leb1)
    }

    /// C++ aabtri_compute_contact_normal
    fn compute_contact_normal(&self) -> Vec3 {
        let side = -(self.side as f32);
        let n = match self.axis_id {
            AXIS_N => side * self.normal,
            AXIS_A0 => side * Vec3::X,
            AXIS_A1 => side * Vec3::Y,
            AXIS_A2 => side * Vec3::Z,
            id if (AXIS_A0E0..=AXIS_A0E0 + 8).contains(&id) => {
                let idx = (id - AXIS_A0E0) as usize;
                let box_axis = idx % 3;
                let edge_idx = idx / 3;
                side * self.axe[box_axis][edge_idx]
            }
            _ => self.normal,
        };
        let len = n.length();
        if len > EPSILON {
            n / len
        } else {
            let fallback = self.normal;
            let fl = fallback.length();
            if fl > EPSILON { fallback / fl } else { Vec3::Z }
        }
    }

    fn compute_contact_point(&self) -> Vec3 {
        self.box_ref.center + self.box_move * self.max_frac
    }
}

/// Context structure for AABoxClass-Triangle intersection tests
struct AABTriIntersectContext {
    box_ref: AABoxClass,
    d: Vec3,           // Vector from box center to triangle vertex 0
    edges: [Vec3; 3],  // Triangle edge vectors
    normal: Vec3,      // Triangle normal (not normalized)
    ae: [[f32; 3]; 3], // Dot products of box axes and triangle edges
    an: [f32; 3],      // Dot products of box axes and triangle normal
}

impl AABTriIntersectContext {
    fn new(box_ref: &AABoxClass, vertices: &[Vec3; 3]) -> Self {
        let d = vertices[0] - box_ref.center;
        let edges = [
            vertices[1] - vertices[0],
            vertices[2] - vertices[0],
            (vertices[2] - vertices[0]) - (vertices[1] - vertices[0]),
        ];
        let normal = edges[0].cross(edges[1]);

        let ae = [
            [edges[0].x, edges[1].x, edges[2].x],
            [edges[0].y, edges[1].y, edges[2].y],
            [edges[0].z, edges[1].z, edges[2].z],
        ];

        let an = [normal.x, normal.y, normal.z];

        Self {
            box_ref: *box_ref,
            d,
            edges,
            normal,
            ae,
            an,
        }
    }

    fn check_normal_axis(&self) -> bool {
        let dist = self.d.dot(self.normal);
        let leb0 = self.box_ref.extent.x * self.an[0].abs()
            + self.box_ref.extent.y * self.an[1].abs()
            + self.box_ref.extent.z * self.an[2].abs();

        let lp = if dist < 0.0 { -dist } else { dist };
        lp - leb0 > -EPSILON
    }

    fn check_basis_axis(&self, axis: usize, extent: f32) -> bool {
        let dist = match axis {
            0 => self.d.x,
            1 => self.d.y,
            2 => self.d.z,
            _ => unreachable!(),
        };

        let dp1 = self.ae[axis][0];
        let dp2 = self.ae[axis][1];

        let (dist, dp1, dp2) = if dist < 0.0 {
            (-dist, -dp1, -dp2)
        } else {
            (dist, dp1, dp2)
        };

        let lp = dist + dp1.min(0.0).min(dp2.min(0.0));
        lp - extent > -EPSILON
    }

    fn check_cross_axis(&self, box_axis: usize, edge_idx: usize) -> bool {
        let axis = match (box_axis, edge_idx) {
            (0, _) => Vec3::new(0.0, -self.edges[edge_idx].z, self.edges[edge_idx].y),
            (1, _) => Vec3::new(self.edges[edge_idx].z, 0.0, -self.edges[edge_idx].x),
            (2, _) => Vec3::new(-self.edges[edge_idx].y, self.edges[edge_idx].x, 0.0),
            _ => unreachable!(),
        };

        if axis.length_squared() <= EPSILON * EPSILON {
            return false;
        }

        let p0 = self.d.dot(axis);
        let dp = if edge_idx < 2 {
            if edge_idx == 0 {
                self.an[box_axis]
            } else {
                -self.an[box_axis]
            }
        } else {
            -self.an[box_axis]
        };

        let (p0, dp) = if p0 < 0.0 { (-p0, -dp) } else { (p0, dp) };

        let leb0 = match box_axis {
            0 => {
                self.box_ref.extent.y * self.ae[2][edge_idx].abs()
                    + self.box_ref.extent.z * self.ae[1][edge_idx].abs()
            }
            1 => {
                self.box_ref.extent.x * self.ae[2][edge_idx].abs()
                    + self.box_ref.extent.z * self.ae[0][edge_idx].abs()
            }
            2 => {
                self.box_ref.extent.x * self.ae[1][edge_idx].abs()
                    + self.box_ref.extent.y * self.ae[0][edge_idx].abs()
            }
            _ => unreachable!(),
        };

        let lp = p0 + if dp < 0.0 { dp } else { 0.0 };
        lp - leb0 > -EPSILON
    }
}
