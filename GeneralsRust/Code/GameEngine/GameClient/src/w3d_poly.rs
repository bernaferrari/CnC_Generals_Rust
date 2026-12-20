//! Generic polygon clipping utility against a plane.
//!
//! C++ source:
//! - `GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/GameClient/W3DPoly.h` (lines 28-36)
//! - `GeneralsMD/Code/GameEngineDevice/Source/W3DDevice/GameClient/W3DPoly.cpp` (lines 1-85)
//! - Plane & lerp helpers match `WWMath/plane.h` (lines 18-33, 88-98, 119-150) and
//!   `WWMath/vector3.h` (lines 470-476).

use glam::Vec3;

/// Plane in WW3D `PlaneClass` normal-distance form: `normal.dot(p) == distance`.
///
/// Mirrors `GeneralsMD/Code/Libraries/Source/WWVegas/WWMath/plane.h:18-33,88-98`.
/// The normal is stored as provided without automatic normalization.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipPlane {
    /// Plane normal vector (`PlaneClass::N`).
    pub normal: Vec3,
    /// Distance along the normal from the origin (`PlaneClass::D`).
    pub distance: f32,
}

impl Default for ClipPlane {
    /// Defaults to `N = (0, 0, 1), D = 0` (`plane.h:33`).
    fn default() -> Self {
        Self {
            normal: Vec3::Z,
            distance: 0.0,
        }
    }
}

impl ClipPlane {
    /// Create a plane from explicit normal and distance coefficients (`plane.h:88-92`).
    #[inline]
    pub fn new(normal: Vec3, distance: f32) -> Self {
        Self { normal, distance }
    }

    /// Create a plane from a normal vector and a point on the plane (`plane.h:94-98`).
    #[inline]
    pub fn from_normal_and_point(normal: Vec3, point: Vec3) -> Self {
        Self {
            normal,
            distance: normal.dot(point),
        }
    }

    /// Test if a point is strictly in front of the plane (`plane.h:146-150`).
    ///
    /// Points lying on the plane (`point.dot(normal) == distance`) return `false`.
    #[inline]
    pub fn in_front(&self, point: Vec3) -> bool {
        let dist = point.dot(self.normal);
        dist > self.distance
    }

    /// Compute the intersection parameter `t` along segment `p0 + t * (p1 - p0)`.
    ///
    /// Mirrors `PlaneClass::Compute_Intersection` (`plane.h:119-144`) and the sealed
    /// WWMath port: an exactly parallel segment (`den == 0.0`) returns `(false, 0.0)`
    /// because C++ leaves `*set_t` unwritten; other misses return `(false, t)`.
    #[inline]
    pub fn compute_intersection(&self, p0: Vec3, p1: Vec3) -> (bool, f32) {
        let den = self.normal.dot(p1 - p0);
        if den == 0.0 {
            return (false, 0.0);
        }

        let num = -(self.normal.dot(p0) - self.distance);
        let t = num / den;
        if t < 0.0 || t > 1.0 {
            (false, t)
        } else {
            (true, t)
        }
    }
}

/// WW3D `Vector3::Lerp` (`WWMath/vector3.h:470-476`).
#[inline]
fn vector3_lerp(a: Vec3, b: Vec3, alpha: f32) -> Vec3 {
    Vec3::new(
        a.x + (b.x - a.x) * alpha,
        a.y + (b.y - a.y) * alpha,
        a.z + (b.z - a.z) * alpha,
    )
}

/// Polygon clipped against planes using Sutherland-Hodgman edge traversal.
///
/// Mirrors C++ `ClipPolyClass` (`W3DPoly.h:28-36`, `W3DPoly.cpp:7-85`).
/// Plane normals are treated as **outward**, so vertices with `!plane.in_front(v)`
/// (i.e., `v.dot(plane.normal) <= plane.distance`) are kept.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClipPolyClass {
    /// Polygon vertices in winding order (`SimpleDynVecClass<Vector3> Verts`, `W3DPoly.h:35`).
    pub verts: Vec<Vec3>,
}

impl ClipPolyClass {
    /// Create an empty polygon.
    pub fn new() -> Self {
        Self { verts: Vec::new() }
    }

    /// Delete all vertices in the polygon without shrinking capacity.
    ///
    /// Mirrors C++ `ClipPolyClass::Reset` (`W3DPoly.cpp:7-10`, calling
    /// `Verts.Delete_All(false)` from `WWLib/simplevec.h:499-500`).
    pub fn reset(&mut self) {
        self.verts.clear();
    }

    /// Add a new vertex to the polygon (`W3DPoly.cpp:15-18`).
    pub fn add_vertex(&mut self, point: Vec3) {
        self.verts.push(point);
    }

    /// Clip polygon to `plane`, writing the resulting polygon into `dest`.
    ///
    /// Mirrors C++ `ClipPolyClass::Clip` (`W3DPoly.cpp:23-85`).
    /// `dest` is always reset first, including when `self.verts.len() <= 2`.
    /// Winding order is preserved. For straddling edges, `PlaneClass::Compute_Intersection`
    /// is invoked without checking its boolean return value (matching `W3DPoly.cpp:54-56`
    /// and `67-69`); if `den == 0.0` due to extreme float cancellation, `alpha` defaults to
    /// `0.0` rather than reading uninitialized stack storage.
    pub fn clip(&self, plane: &ClipPlane, dest: &mut ClipPolyClass) {
        // W3DPoly.cpp:25
        dest.reset();

        // W3DPoly.cpp:28-36
        let vcount = self.verts.len();
        if vcount <= 2 {
            return;
        }

        let mut i = 0;
        let mut iprev = vcount - 1;

        // W3DPoly.cpp:39: plane normal is outward so we invert this test.
        let mut prev_point_in_front = !plane.in_front(self.verts[iprev]);
        for _j in 0..vcount {
            // W3DPoly.cpp:42
            let cur_point_in_front = !plane.in_front(self.verts[i]);
            if prev_point_in_front {
                if cur_point_in_front {
                    // W3DPoly.cpp:47-49: previous and current are inside; emit current.
                    dest.add_vertex(self.verts[i]);
                } else {
                    // W3DPoly.cpp:53-57: previous inside, current outside; emit intersection.
                    let (_, alpha) = plane.compute_intersection(self.verts[iprev], self.verts[i]);
                    let int_point = vector3_lerp(self.verts[iprev], self.verts[i], alpha);
                    dest.add_vertex(int_point);
                }
            } else if cur_point_in_front {
                // W3DPoly.cpp:64-71: previous outside, current inside; emit intersection then current.
                let (_, alpha) = plane.compute_intersection(self.verts[iprev], self.verts[i]);
                let int_point = vector3_lerp(self.verts[iprev], self.verts[i], alpha);
                dest.add_vertex(int_point);
                dest.add_vertex(self.verts[i]);
            }

            // W3DPoly.cpp:76-83
            prev_point_in_front = cur_point_in_front;
            iprev = i;
            i += 1;
            if i >= vcount {
                i = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_plane_and_reset_retains_capacity() {
        assert_eq!(
            ClipPlane::default(),
            ClipPlane {
                normal: Vec3::Z,
                distance: 0.0,
            }
        );

        let mut poly = ClipPolyClass::new();
        assert!(poly.verts.is_empty());
        poly.add_vertex(Vec3::new(0.0, 0.0, 0.0));
        poly.add_vertex(Vec3::new(1.0, 0.0, 0.0));
        poly.add_vertex(Vec3::new(0.0, 1.0, 0.0));
        let cap = poly.verts.capacity();
        poly.reset();
        assert!(poly.verts.is_empty());
        assert_eq!(poly.verts.capacity(), cap);
    }

    #[test]
    fn from_normal_and_point_uses_dot_product_distance() {
        let plane = ClipPlane::from_normal_and_point(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(2.0, -1.0, 4.0),
        );
        assert_eq!(plane.normal, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(plane.distance, 12.0);
    }

    #[test]
    fn fully_inside_polygon_preserves_vertices_and_winding() {
        let plane = ClipPlane::new(Vec3::Z, 10.0);
        let mut src = ClipPolyClass::new();
        let expected = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 5.0, 2.0),
            Vec3::new(5.0, 5.0, 5.0),
            Vec3::new(5.0, 0.0, 10.0),
        ];
        for &v in &expected {
            src.add_vertex(v);
        }

        let mut dest = ClipPolyClass::new();
        dest.add_vertex(Vec3::new(99.0, 99.0, 99.0));
        src.clip(&plane, &mut dest);
        assert_eq!(dest.verts, expected);
    }

    #[test]
    fn fully_outside_polygon_produces_empty_dest_and_clears_prior_verts() {
        let plane = ClipPlane::new(Vec3::Z, 0.0);
        let mut src = ClipPolyClass::new();
        src.add_vertex(Vec3::new(0.0, 0.0, 1.0));
        src.add_vertex(Vec3::new(1.0, 0.0, 2.0));
        src.add_vertex(Vec3::new(0.0, 1.0, 3.0));

        let mut dest = ClipPolyClass::new();
        dest.add_vertex(Vec3::new(9.0, 9.0, 9.0));
        src.clip(&plane, &mut dest);
        assert!(dest.verts.is_empty());
    }

    #[test]
    fn straddling_quad_clips_and_preserves_winding() {
        let plane = ClipPlane::new(Vec3::X, 0.0);
        let mut src = ClipPolyClass::new();
        src.add_vertex(Vec3::new(-2.0, -2.0, 1.0));
        src.add_vertex(Vec3::new(2.0, -2.0, 3.0));
        src.add_vertex(Vec3::new(2.0, 2.0, 5.0));
        src.add_vertex(Vec3::new(-2.0, 2.0, 7.0));

        let mut dest = ClipPolyClass::new();
        src.clip(&plane, &mut dest);
        assert_eq!(
            dest.verts,
            vec![
                Vec3::new(-2.0, -2.0, 1.0),
                Vec3::new(0.0, -2.0, 2.0),
                Vec3::new(0.0, 2.0, 6.0),
                Vec3::new(-2.0, 2.0, 7.0),
            ]
        );
    }

    #[test]
    fn starting_vertex_outside_clips_wraparound_edge() {
        let plane = ClipPlane::new(Vec3::X, 0.0);
        let mut src = ClipPolyClass::new();
        src.add_vertex(Vec3::new(-2.0, 0.0, 0.0));
        src.add_vertex(Vec3::new(-2.0, 4.0, 0.0));
        src.add_vertex(Vec3::new(2.0, 2.0, 0.0));

        let mut dest = ClipPolyClass::new();
        src.clip(&plane, &mut dest);
        assert_eq!(
            dest.verts,
            vec![
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(-2.0, 0.0, 0.0),
                Vec3::new(-2.0, 4.0, 0.0),
                Vec3::new(0.0, 3.0, 0.0),
            ]
        );
    }

    #[test]
    fn sequential_six_plane_clip_matches_w3dwater_pattern() {
        // Mirrors W3DWater.cpp:1735-1748 ping-ponging across 6 outward planes.
        let mut poly0 = ClipPolyClass::new();
        let mut poly1 = ClipPolyClass::new();
        poly0.add_vertex(Vec3::new(0.0, 0.0, 2.0));
        poly0.add_vertex(Vec3::new(0.0, 8.0, 2.0));
        poly0.add_vertex(Vec3::new(8.0, 8.0, 2.0));
        poly0.add_vertex(Vec3::new(8.0, 0.0, 2.0));

        let planes = [
            ClipPlane::new(Vec3::new(-1.0, 0.0, 0.0), -2.0), // x >= 2
            ClipPlane::new(Vec3::new(1.0, 0.0, 0.0), 5.0),   // x <= 5
            ClipPlane::new(Vec3::new(0.0, -1.0, 0.0), -2.0), // y >= 2
            ClipPlane::new(Vec3::new(0.0, 1.0, 0.0), 5.0),   // y <= 5
            ClipPlane::new(Vec3::new(0.0, 0.0, -1.0), 0.0),  // z >= 0
            ClipPlane::new(Vec3::new(0.0, 0.0, 1.0), 4.0),   // z <= 4
        ];

        poly0.clip(&planes[0], &mut poly1);
        poly1.clip(&planes[1], &mut poly0);
        poly0.clip(&planes[2], &mut poly1);
        poly1.clip(&planes[3], &mut poly0);
        poly0.clip(&planes[4], &mut poly1);
        poly1.clip(&planes[5], &mut poly0);

        assert_eq!(
            poly0.verts,
            vec![
                Vec3::new(5.0, 5.0, 2.0),
                Vec3::new(5.0, 2.0, 2.0),
                Vec3::new(2.0, 2.0, 2.0),
                Vec3::new(2.0, 5.0, 2.0),
            ]
        );
    }

    #[test]
    fn degenerate_and_empty_polygons_clear_dest() {
        let plane = ClipPlane::new(Vec3::Z, 0.0);
        for verts in [
            vec![],
            vec![Vec3::new(0.0, 0.0, -1.0)],
            vec![Vec3::new(0.0, 0.0, -1.0), Vec3::new(1.0, 0.0, -1.0)],
        ] {
            let mut src = ClipPolyClass::new();
            for v in verts {
                src.add_vertex(v);
            }
            let mut dest = ClipPolyClass::new();
            dest.add_vertex(Vec3::new(1.0, 2.0, 3.0));
            src.clip(&plane, &mut dest);
            assert!(dest.verts.is_empty());
        }
    }

    #[test]
    fn vertex_on_plane_preserves_cpp_strict_in_front_behavior() {
        let plane = ClipPlane::new(Vec3::Z, 0.0);
        let v0 = Vec3::new(0.0, 0.0, 0.0);
        let v1 = Vec3::new(2.0, 0.0, 0.0);
        let v2 = Vec3::new(1.0, 0.0, 2.0);
        assert!(!plane.in_front(v0));
        assert!(!plane.in_front(v1));
        assert!(plane.in_front(v2));

        let mut src = ClipPolyClass::new();
        src.add_vertex(v0);
        src.add_vertex(v1);
        src.add_vertex(v2);

        let mut dest = ClipPolyClass::new();
        src.clip(&plane, &mut dest);
        // C++ emits intersection points even when alpha == 0.0 or 1.0 without deduplicating.
        assert_eq!(dest.verts, vec![v0, v0, v1, v1]);
    }

    #[test]
    fn non_unit_normal_plane_preserves_equation_without_normalizing() {
        let plane = ClipPlane::new(Vec3::new(2.0, 0.0, 0.0), 4.0);
        let mut src = ClipPolyClass::new();
        src.add_vertex(Vec3::new(0.0, 0.0, 0.0));
        src.add_vertex(Vec3::new(4.0, 0.0, 0.0));
        src.add_vertex(Vec3::new(4.0, 4.0, 0.0));

        let mut dest = ClipPolyClass::new();
        src.clip(&plane, &mut dest);
        assert_eq!(
            dest.verts,
            vec![
                Vec3::new(2.0, 2.0, 0.0),
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(2.0, 0.0, 0.0),
            ]
        );
    }

    #[test]
    fn compute_intersection_handles_parallel_out_of_range_and_endpoints() {
        let plane = ClipPlane::new(Vec3::Y, 2.0);

        assert_eq!(
            plane.compute_intersection(Vec3::new(0.0, 2.0, 0.0), Vec3::new(5.0, 2.0, 0.0)),
            (false, 0.0)
        );
        assert_eq!(
            plane.compute_intersection(Vec3::new(0.0, 4.0, 0.0), Vec3::new(0.0, 6.0, 0.0)),
            (false, -1.0)
        );
        assert_eq!(
            plane.compute_intersection(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)),
            (false, 2.0)
        );
        let (hit_start, t_start) =
            plane.compute_intersection(Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, 4.0, 0.0));
        assert!(hit_start);
        assert_eq!(t_start, 0.0);
        assert_eq!(
            plane.compute_intersection(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0)),
            (true, 1.0)
        );
    }
}
