//! WWMath collision operations that use the original math types.
//! Mesh casts and shared aligned-box tests live in `ww3d_collision`.

use crate::{AABox, EPSILON, LineSegment, OBBox, Plane, Sphere, Vector3};
use ww3d_collision::segment_cast::{AlignedBoxHit, aligned_box_hit};

/// Collision detection epsilon for floating point comparisons
pub const COLLISION_EPSILON: f32 = 0.001;

/// Very small epsilon for coincidence tests
pub const COINCIDENCE_EPSILON: f32 = 0.000001;

pub use ww3d_collision::intersection::CastResult;

/// Optional statistics tracking for collision detection performance
#[derive(Debug, Default, Clone)]
pub struct CollisionStats {
    pub total_collision_count: i32,
    pub total_collision_hit_count: i32,
    pub ray_triangle_count: i32,
    pub ray_triangle_hit_count: i32,
    pub aabox_triangle_count: i32,
    pub aabox_triangle_hit_count: i32,
    pub aabox_aabox_count: i32,
    pub aabox_aabox_hit_count: i32,
    pub obbox_triangle_count: i32,
    pub obbox_triangle_hit_count: i32,
    pub obbox_aabox_count: i32,
    pub obbox_aabox_hit_count: i32,
    pub obbox_obbox_count: i32,
    pub obbox_obbox_hit_count: i32,
}

impl CollisionStats {
    pub fn reset(&mut self) {
        *self = Default::default();
    }
}

/// Main collision detection system providing intersection, overlap, and collision tests
#[derive(Default)]
pub struct CollisionMath {
    #[cfg(feature = "collision-stats")]
    stats: CollisionStats,
}

impl CollisionMath {
    pub fn new() -> Self {
        Default::default()
    }

    #[cfg(feature = "collision-stats")]
    pub fn get_stats(&self) -> &CollisionStats {
        &self.stats
    }

    #[cfg(feature = "collision-stats")]
    pub fn reset_stats(&mut self) {
        self.stats.reset();
    }

    /// Original colmathsphere.cpp:25 comparison, including its inverted early
    /// exits. For a geometric closest-point test use SphereClass::intersects_aabox.
    pub fn intersection_test_sphere_aabox(sphere: &Sphere, bounds: &AABox) -> bool {
        let distance = (bounds.center - sphere.center).abs();
        !distance
            .cmplt(bounds.extent + Vector3::splat(sphere.radius))
            .any()
    }

    /// colmathline.cpp:114 only installs an intersection closer than the
    /// running hit. Plane::compute_intersection itself accepts both endpoints.
    pub fn collide_line_plane(line: &LineSegment, plane: &Plane, result: &mut CastResult) -> bool {
        let (hit, fraction) = plane.compute_intersection(line.start(), line.end());
        if hit && fraction < result.fraction {
            result.fraction = fraction;
            result.normal = plane.normal;
            if result.compute_contact_point {
                result.contact_point = line.compute_point(fraction);
            }
            return true;
        }
        false
    }

    /// colmathline.cpp:209 uses the normalized segment direction. An inside
    /// start selects the exit fraction but retains the near root's normal.
    pub fn collide_line_sphere(
        line: &LineSegment,
        sphere: &Sphere,
        result: &mut CastResult,
    ) -> bool {
        let delta = sphere.center - line.start();
        let projection = delta.dot(line.get_direction());
        let discriminant =
            sphere.radius * sphere.radius - (delta.length_squared() - projection * projection);
        if discriminant < 0.0 || line.get_length() == 0.0 {
            return false;
        }
        let distance = discriminant.sqrt();
        let near = projection - distance;
        let fraction = if near < 0.0 {
            projection + distance
        } else {
            near
        } / line.get_length();
        if fraction >= 0.0 && fraction < result.fraction {
            result.fraction = fraction;
            let point = line.start() + near * line.get_direction();
            result.normal = (point - sphere.center) / sphere.radius;
            if result.compute_contact_point {
                result.contact_point = line.compute_point(fraction);
            }
            return true;
        }
        false
    }

    /// colmathline.cpp:276 rotates the segment into the box basis, then writes
    /// the hit normal and optional contact back in world coordinates.
    pub fn collide_line_obbox(line: &LineSegment, bounds: &OBBox, result: &mut CastResult) -> bool {
        let inverse = bounds.basis.transpose();
        let start = inverse * (line.start() - bounds.center) + bounds.center;
        match aligned_box_hit(start, inverse * line.get_dp(), bounds.center, bounds.extent) {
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
                let axis = inverse.row[axis];
                result.normal = if negative { -axis } else { axis };
                if result.compute_contact_point {
                    result.contact_point = line.compute_point(fraction);
                }
                true
            }
            _ => false,
        }
    }

    /// colmathaabox.cpp's moving-box query uses +D, unlike the segment
    /// query. A box already touching the plane preserves the caller's fraction.
    pub fn collide_aabox_plane(
        bounds: &AABox,
        movement: &Vector3,
        plane: &Plane,
        result: &mut CastResult,
    ) -> bool {
        let extent = bounds.project_to_axis(plane.normal);
        let distance = plane.normal.dot(bounds.center) + plane.distance;
        let travel = plane.normal.dot(*movement);
        let fraction = if distance > extent {
            if distance + travel > extent {
                1.0
            } else {
                (extent - distance) / travel
            }
        } else if distance < -extent {
            if distance + travel < -extent {
                1.0
            } else {
                (-extent - distance) / travel
            }
        } else {
            result.start_bad = true;
            result.normal = plane.normal;
            return true;
        };
        if fraction >= result.fraction {
            return false;
        }
        result.fraction = fraction;
        result.normal = plane.normal;
        if result.compute_contact_point {
            let direction = movement.normalize_or_zero();
            result.contact_point =
                bounds.center + fraction * *movement + bounds.extent.dot(direction) * direction;
        }
        true
    }

    /// colmathaabox.cpp aab_separation_test, in X/Y/Z order. The original
    /// operates in relative motion and leaves the contact point untouched.
    pub fn collide_aabox_aabox(
        a: &AABox,
        move_a: &Vector3,
        b: &AABox,
        move_b: &Vector3,
        result: &mut CastResult,
    ) -> bool {
        let delta = b.center - a.center;
        let movement = *move_b - *move_a;
        let extent = a.extent + b.extent;
        let mut longest = 0.0;
        let mut side = None;
        for axis in 0..3 {
            let start = delta[axis];
            let end = start + movement[axis];
            let radius = extent[axis];
            let sign = if start + EPSILON > radius {
                1.0
            } else if start - EPSILON < -radius {
                -1.0
            } else {
                continue;
            };
            if sign * end > radius {
                return false;
            }
            // An exactly touching start can have zero travel. Here C++ can
            // leave AxisId at -1. Use the first separating axis on a tie.
            let entry = if start == end {
                0.0
            } else {
                (sign * radius - start) / (end - start)
            };
            if side.is_none() || entry > longest {
                side = Some((axis, sign));
                longest = entry.max(0.0);
            }
        }
        let Some((axis, sign)) = side else {
            result.start_bad = true;
            result.fraction = 0.0;
            return true;
        };
        if longest >= result.fraction {
            return false;
        }
        result.fraction = longest;
        result.normal = Vector3::ZERO;
        result.normal[axis] = -sign;
        true
    }
}

#[cfg(test)]
mod source_line_tests;
#[cfg(test)]
mod test_sweep;
#[cfg(test)]
mod tests;
