/*
 * Collision/Sweep Tests
 *
 * Moving collision detection for swept volumes.
 * These functions test for collision between moving geometric primitives.
 */

use super::*;
use crate::EPSILON;
use ww3d_collision::segment_cast::{self, AlignedBoxHit};

impl CollisionMath {
    // ========================================================================================
    // Line Segment Collision Tests
    // ========================================================================================

    /// Collide line segment with AAPlane
    pub fn collide_line_aaplane(
        line: &LineSegment,
        plane: &AAPlane,
        result: &mut CastResult,
    ) -> bool {
        let (start_val, end_val) = match plane.normal {
            AxisEnum::XNormal => (line.start().x, line.end().x),
            AxisEnum::YNormal => (line.start().y, line.end().y),
            AxisEnum::ZNormal => (line.start().z, line.end().z),
        };

        let den = end_val - start_val;

        // Check if line is parallel to plane
        if den.abs() < EPSILON {
            return false;
        }

        let num = plane.dist - start_val;
        let t = num / den;

        // Check if intersection is within line segment
        if !(0.0..=1.0).contains(&t) {
            return false;
        }

        if t < result.fraction {
            result.fraction = t;
            result.normal = match plane.normal {
                AxisEnum::XNormal => Vector3::new(1.0, 0.0, 0.0),
                AxisEnum::YNormal => Vector3::new(0.0, 1.0, 0.0),
                AxisEnum::ZNormal => Vector3::new(0.0, 0.0, 1.0),
            };

            if result.compute_contact_point {
                result.contact_point = line.start() + t * (line.end() - line.start());
            }
            return true;
        }

        false
    }

    /// Collide line segment with plane
    pub fn collide_line_plane(line: &LineSegment, plane: &Plane, result: &mut CastResult) -> bool {
        let dir = line.end() - line.start();
        let den = plane.normal.dot(dir);

        // Check if line is parallel to plane
        if den.abs() < EPSILON {
            return false;
        }

        let num = plane.distance - plane.normal.dot(line.start());
        let t = num / den;

        // Check if intersection is within line segment
        if !(0.0..=1.0).contains(&t) {
            return false;
        }

        if t < result.fraction {
            result.fraction = t;
            result.normal = plane.normal;

            if result.compute_contact_point {
                result.contact_point = line.start() + t * dir;
            }
            return true;
        }

        false
    }

    /// Collide line segment with triangle
    pub fn collide_line_triangle(
        line: &LineSegment,
        tri: &Triangle,
        result: &mut CastResult,
    ) -> bool {
        segment_cast::cast_triangle(
            line.get_p0(),
            line.get_dp(),
            &tri.vertices,
            tri.normal,
            result,
        )
    }

    /// Collide line segment with sphere
    pub fn collide_line_sphere(
        line: &LineSegment,
        sphere: &Sphere,
        result: &mut CastResult,
    ) -> bool {
        // Based on Graphics Gems ray-sphere intersection
        let dc = sphere.center - line.start();
        let dir = line.end() - line.start();
        let length = dir.length();
        let dir_normalized = dir / length;

        let c_len = dc.dot(dir_normalized);
        let disc = sphere.radius * sphere.radius - (dc.length_squared() - c_len * c_len);

        if disc < 0.0 {
            return false;
        }

        let d = disc.sqrt();
        let mut frac = (c_len - d) / length;

        if frac < 0.0 {
            frac = (c_len + d) / length;
        }

        if frac < 0.0 || frac >= result.fraction {
            return false;
        }

        result.fraction = frac;

        let contact_point = line.start() + (c_len - d) * dir_normalized;
        let norm = (contact_point - sphere.center).normalize();
        result.normal = norm;

        if result.compute_contact_point {
            result.contact_point = line.start() + result.fraction * dir;
        }

        true
    }

    // ========================================================================================
    // AABox Collision Tests
    // ========================================================================================

    /// Collide moving AABox with plane
    pub fn collide_aabox_plane(
        box_ref: &AABox,
        movement: &Vector3,
        plane: &Plane,
        result: &mut CastResult,
    ) -> bool {
        let extent = box_ref.project_to_axis(plane.normal);
        let dist = plane.normal.dot(box_ref.center) - plane.distance;
        let move_dist = plane.normal.dot(*movement);

        let frac = if dist > extent {
            if dist + move_dist > extent {
                1.0 // Entire move OK
            } else {
                (extent - dist) / move_dist // Partial move allowed
            }
        } else if dist < -extent {
            if dist + move_dist < -extent {
                1.0 // Entire move OK
            } else {
                (-extent - dist) / move_dist // Partial move allowed
            }
        } else {
            result.start_bad = true;
            result.normal = plane.normal;
            return true;
        };

        if frac < result.fraction {
            result.fraction = frac;
            result.normal = plane.normal;

            if result.compute_contact_point {
                let move_dir = movement.normalize();
                let move_extent = box_ref.extent.dot(move_dir);
                result.contact_point =
                    box_ref.center + *movement * result.fraction + move_dir * move_extent;
            }
            return true;
        }

        false
    }

    /// Collide moving AABox with triangle
    pub fn collide_aabox_triangle(
        box_ref: &AABox,
        movement: &Vector3,
        tri: &Triangle,
        result: &mut CastResult,
    ) -> bool {
        ww3d_collision::box_triangle::cast_aabox(
            &ww3d_collision::AABoxClass::from_center_extent(box_ref.center, box_ref.extent),
            movement,
            &tri.vertices,
            tri.normal,
            result,
        )
    }

    /// Collide two moving AABoxes
    pub fn collide_aabox_aabox(
        box1: &AABox,
        move1: &Vector3,
        box2: &AABox,
        move2: &Vector3,
        result: &mut CastResult,
    ) -> bool {
        let relative_move = *move2 - *move1;
        let mut context = AABCollisionContext::new(box1, move1, box2, &relative_move);

        // Test separation on each axis
        for axis in 0..3 {
            if context.separation_test(axis) {
                return Self::finalize_aab_collision(context, result);
            }
        }

        Self::finalize_aab_collision(context, result)
    }

    // ========================================================================================
    // Line-box (colmathline.cpp Test_Aligned_Box) and OBBox collide
    // ========================================================================================

    /// Collide line segment with AABox — C++ CollisionMath::Collide(LineSeg, AABox)
    pub fn collide_line_aabox(
        line: &LineSegment,
        box_ref: &AABox,
        result: &mut CastResult,
    ) -> bool {
        segment_cast::cast_aabox(
            line.get_p0(),
            line.get_dp(),
            box_ref.center,
            box_ref.extent,
            result,
        )
    }

    /// Collide line with OBBox — C++ CollisionMath::Collide(LineSeg, OBBox)
    /// Transforms the ray by Basis.Transpose() then runs the aligned slab test.
    pub fn collide_line_obbox(
        line: &LineSegment,
        box_ref: &OBBox,
        result: &mut CastResult,
    ) -> bool {
        let local_p0 = box_ref
            .basis
            .transpose_rotate_vector(line.get_p0() - box_ref.center)
            + box_ref.center;
        let local_dp = box_ref.basis.transpose_rotate_vector(line.get_dp());
        match segment_cast::aligned_box_hit(local_p0, local_dp, box_ref.center, box_ref.extent) {
            Some(AlignedBoxHit::StartsInside) => {
                result.start_bad = true;
                true
            }
            Some(AlignedBoxHit::Face { fraction, axis, negative }) if fraction < result.fraction => {
                let normal = Vector3::new(
                    box_ref.basis.row[0][axis],
                    box_ref.basis.row[1][axis],
                    box_ref.basis.row[2][axis],
                );
                result.fraction = fraction;
                result.normal = if negative { -normal } else { normal };
                if result.compute_contact_point {
                    result.contact_point = line.get_p0() + fraction * line.get_dp();
                }
                true
            }
            _ => false,
        }
    }

    /// Collide moving AABox into OBBox — C++ CollisionMath::Collide(AABox, move, OBBox, move2)
    pub fn collide_aabox_obbox(
        box1: &AABox,
        move1: &Vector3,
        box2: &OBBox,
        move2: &Vector3,
        result: &mut CastResult,
    ) -> bool {
        let a = OBBox::from_center_extent(box1.center, box1.extent);
        Self::collide_obbox_obbox(&a, move1, box2, move2, result)
    }

    /// Collide moving OBBox into plane — C++ CollisionMath::Collide(OBBox, move, Plane)
    pub fn collide_obbox_plane(
        box_ref: &OBBox,
        movement: &Vector3,
        plane: &Plane,
        result: &mut CastResult,
    ) -> bool {
        let a0 = basis_column(&box_ref.basis, 0);
        let a1 = basis_column(&box_ref.basis, 1);
        let a2 = basis_column(&box_ref.basis, 2);
        let extent = box_ref.extent.x * plane.normal.dot(a0).abs()
            + box_ref.extent.y * plane.normal.dot(a1).abs()
            + box_ref.extent.z * plane.normal.dot(a2).abs();
        let dist = plane.normal.dot(box_ref.center) - plane.distance;
        let move_dist = plane.normal.dot(*movement);

        let frac = if dist > extent {
            if dist + move_dist > extent {
                1.0
            } else {
                (extent - dist) / move_dist
            }
        } else if dist < -extent {
            if dist + move_dist < -extent {
                1.0
            } else {
                (-extent - dist) / move_dist
            }
        } else {
            result.start_bad = true;
            result.normal = plane.normal;
            result.fraction = 0.0;
            return true;
        };

        if frac < result.fraction {
            result.fraction = frac;
            result.normal = plane.normal;
            if result.compute_contact_point {
                result.contact_point = box_ref.center + *movement * result.fraction;
            }
            return true;
        }
        false
    }

    /// Swept OBBox vs triangle — C++ CollisionMath::Collide(OBBox, move, Tri, move2)
    /// Transforms the triangle into the box basis and runs the AABox-tri swept SAT.
    pub fn collide_obbox_triangle(
        box_ref: &OBBox,
        movement: &Vector3,
        tri: &Triangle,
        tri_move: &Vector3,
        result: &mut CastResult,
    ) -> bool {
        let basis = [
            basis_column(&box_ref.basis, 0),
            basis_column(&box_ref.basis, 1),
            basis_column(&box_ref.basis, 2),
        ];
        ww3d_collision::box_triangle::cast_obbox(
            &ww3d_collision::OBBoxClass::new(box_ref.center, box_ref.extent, basis),
            movement,
            &tri.vertices,
            tri_move,
            result,
        )
    }

    /// Collide moving OBBox into AABox — C++ CollisionMath::Collide(OBBox, move, AABox, move2)
    pub fn collide_obbox_aabox(
        box1: &OBBox,
        move1: &Vector3,
        box2: &AABox,
        move2: &Vector3,
        result: &mut CastResult,
    ) -> bool {
        let b = OBBox::from_center_extent(box2.center, box2.extent);
        Self::collide_obbox_obbox(box1, move1, &b, move2, result)
    }

    /// Swept OBBox-OBBox SAT — C++ CollisionMath::Collide(OBBox, move, OBBox, move2)
    pub fn collide_obbox_obbox(
        box1: &OBBox,
        move1: &Vector3,
        box2: &OBBox,
        move2: &Vector3,
        result: &mut CastResult,
    ) -> bool {
        let mut ctx = ObbObbSweepContext::new(box1, move1, box2, move2);
        let a_axes = [
            basis_column(&box1.basis, 0),
            basis_column(&box1.basis, 1),
            basis_column(&box1.basis, 2),
        ];
        let b_axes = [
            basis_column(&box2.basis, 0),
            basis_column(&box2.basis, 1),
            basis_column(&box2.basis, 2),
        ];
        for axis in a_axes {
            if ctx.check_axis(axis, box1, box2) {
                return finalize_obb_obb(&ctx, result);
            }
        }
        for axis in b_axes {
            if ctx.check_axis(axis, box1, box2) {
                return finalize_obb_obb(&ctx, result);
            }
        }
        for &a_axis in &a_axes {
            for &b_axis in &b_axes {
                let axis = a_axis.cross(b_axis);
                if axis.length_squared() > crate::EPSILON2 && ctx.check_axis(axis, box1, box2) {
                    return finalize_obb_obb(&ctx, result);
                }
            }
        }
        finalize_obb_obb(&ctx, result)
    }

    // ========================================================================================
    // Helper Functions
    // ========================================================================================

    fn finalize_aab_collision(context: AABCollisionContext, result: &mut CastResult) -> bool {
        if context.start_bad {
            result.start_bad = true;
            result.fraction = 0.0;
            return true;
        }

        if context.max_frac < result.fraction {
            result.fraction = context.max_frac;
            result.normal = Vector3::ZERO;
            result.normal[context.axis_id] = -context.side;

            if result.compute_contact_point {
                // Contact point computation for AABox-AABox not currently supported
            }

            return true;
        }

        false
    }
}

// ========================================================================================
// Context Structures for Complex Collision Tests
// ========================================================================================

#[allow(dead_code)] // C++ parity
struct AABCollisionContext {
    box1: AABox,
    box2: AABox,
    _move1: Vector3,
    relative_move: Vector3,
    start_bad: bool,
    max_frac: f32,
    axis_id: usize,
    side: f32,
}

impl AABCollisionContext {
    fn new(box1: &AABox, move1: &Vector3, box2: &AABox, relative_move: &Vector3) -> Self {
        Self {
            box1: *box1,
            box2: *box2,
            _move1: *move1,
            relative_move: *relative_move,
            start_bad: true,
            max_frac: 0.0,
            axis_id: 0,
            side: 0.0,
        }
    }

    fn separation_test(&mut self, axis: usize) -> bool {
        let extents1 = [self.box1.extent.x, self.box1.extent.y, self.box1.extent.z];
        let extents2 = [self.box2.extent.x, self.box2.extent.y, self.box2.extent.z];
        let centers1 = [self.box1.center.x, self.box1.center.y, self.box1.center.z];
        let centers2 = [self.box2.center.x, self.box2.center.y, self.box2.center.z];
        let move_vals = [
            self.relative_move.x,
            self.relative_move.y,
            self.relative_move.z,
        ];

        let ra = extents1[axis];
        let rb = extents2[axis];
        let u0 = centers2[axis] - centers1[axis];
        let u1 = u0 + move_vals[axis];

        let rsum = ra + rb;

        if u0 + EPSILON > rsum {
            self.start_bad = false;
            if u1 > rsum {
                self.max_frac = 1.0;
                return true;
            } else {
                let tmp = (rsum - u0) / (u1 - u0);
                if tmp > self.max_frac {
                    self.max_frac = tmp;
                    self.axis_id = axis;
                    self.side = 1.0;
                }
            }
        } else if u0 - EPSILON < -rsum {
            self.start_bad = false;
            if u1 < -rsum {
                self.max_frac = 1.0;
                return true;
            } else {
                let tmp = (-rsum - u0) / (u1 - u0);
                if tmp > self.max_frac {
                    self.max_frac = tmp;
                    self.axis_id = axis;
                    self.side = -1.0;
                }
            }
        }

        false
    }
}

fn basis_column(basis: &crate::Matrix3, i: usize) -> Vector3 {
    Vector3::new(basis.row[0][i], basis.row[1][i], basis.row[2][i])
}

fn project_obb_extent(box_ref: &OBBox, axis: Vector3) -> f32 {
    box_ref.extent.x * axis.dot(basis_column(&box_ref.basis, 0)).abs()
        + box_ref.extent.y * axis.dot(basis_column(&box_ref.basis, 1)).abs()
        + box_ref.extent.z * axis.dot(basis_column(&box_ref.basis, 2)).abs()
}

/// Swept SAT scratch for C++ collide_obb_obb (colmathobbobb.cpp)
struct ObbObbSweepContext {
    d: Vector3,
    move_rel: Vector3,
    start_bad: bool,
    max_frac: f32,
    test_axis: Vector3,
    side: f32,
}

impl ObbObbSweepContext {
    fn new(box1: &OBBox, move1: &Vector3, box2: &OBBox, move2: &Vector3) -> Self {
        Self {
            d: box2.center - box1.center,
            move_rel: *move1 - *move2,
            start_bad: true,
            max_frac: -0.01,
            test_axis: Vector3::ZERO,
            side: 1.0,
        }
    }

    fn check_axis(&mut self, mut axis: Vector3, box1: &OBBox, box2: &OBBox) -> bool {
        let len2 = axis.length_squared();
        if len2 <= crate::EPSILON2 {
            return false;
        }
        axis /= len2.sqrt();
        let mut dist = self.d.dot(axis);
        let mut axismove = self.move_rel.dot(axis);
        if dist < 0.0 {
            dist = -dist;
            axismove = -axismove;
            axis = -axis;
            self.side = -1.0;
        } else {
            self.side = 1.0;
        }
        self.test_axis = axis;
        let leb0 = project_obb_extent(box1, axis) + project_obb_extent(box2, axis);
        let leb1 = leb0 + axismove;
        let mut eps = 0.0;
        if dist - leb0 <= 0.0 {
            eps = COLLISION_EPSILON;
        }
        if dist - leb0 > -eps {
            self.start_bad = false;
            if leb1 - leb0 > 0.0 {
                let frac = (dist - leb0) / (leb1 - leb0);
                if frac >= 1.0 {
                    self.max_frac = 1.0;
                    return true;
                } else if frac > self.max_frac {
                    self.max_frac = frac;
                }
            } else {
                self.max_frac = 1.0;
                return true;
            }
        }
        false
    }
}

fn finalize_obb_obb(ctx: &ObbObbSweepContext, result: &mut CastResult) -> bool {
    let mut max_frac = ctx.max_frac;
    if max_frac < 0.0 {
        max_frac = 0.0;
    }
    if ctx.start_bad {
        result.start_bad = true;
        result.fraction = 0.0;
        return true;
    }
    if max_frac <= result.fraction && max_frac < 1.0 {
        result.fraction = max_frac;
        result.normal = -ctx.side * ctx.test_axis;
        return true;
    }
    false
}
