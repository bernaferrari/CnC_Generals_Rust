//! Collision Geometry Types and Utilities
//!
//! This module provides geometric primitives and collision detection algorithms
//! for unit-to-unit, unit-to-terrain, and projectile collision detection.
//!
//! Matches C++ PartitionManager.cpp collision geometry handling

pub use generals_game_domain::primitives::Coord3D;
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

/// Geometry type for collision shapes
/// Matches C++ GeometryType enum
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeometryType {
    /// Box/Rectangle collision shape
    Box,
    /// Spherical collision shape
    Sphere,
    /// Cylindrical collision shape
    Cylinder,
}

impl GeometryType {
    /// C++ enum index for dispatch table: Sphere=0, Cylinder=1, Box=2
    pub fn to_cpp_index(self) -> usize {
        match self {
            GeometryType::Sphere => 0,
            GeometryType::Cylinder => 1,
            GeometryType::Box => 2,
        }
    }
}

/// Geometry information for collision detection
/// Matches C++ GeometryInfo struct in PartitionManager.cpp
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GeometryInfo {
    geom_type: GeometryType,
    /// Major radius (width/2 for box, radius for sphere/cylinder)
    major_radius: f32,
    /// Horizontal side radius (box minor). Not height. Sphere ignores it.
    /// Cylinder bounding circle uses major only.
    minor_radius: f32,
    /// Whether this is a small object (affects collision priority)
    is_small: bool,
    /// Z-axis height for box/cylinder geometries; equals major_radius for sphere.
    /// Matches C++ GeometryInfo::m_height.
    #[serde(default)]
    height: f32,
}

impl GeometryInfo {
    /// Copy the canonical definition without conflating horizontal extents
    /// with Z height or changing authored numeric values.
    pub fn from_engine_geometry(shape: &game_engine::common::system::GeometryInfo) -> Self {
        use game_engine::common::system::GeometryType as EngineGeometryType;
        Self {
            geom_type: match shape.geometry_type {
                EngineGeometryType::Sphere => GeometryType::Sphere,
                EngineGeometryType::Cylinder => GeometryType::Cylinder,
                EngineGeometryType::Box => GeometryType::Box,
            },
            major_radius: shape.width,
            minor_radius: shape.depth,
            is_small: shape.is_small,
            height: shape.height,
        }
    }
    /// Create a new box geometry
    pub fn new_box(width: f32, height: f32, is_small: bool) -> Self {
        Self {
            geom_type: GeometryType::Box,
            major_radius: width / 2.0,
            minor_radius: height / 2.0,
            is_small,
            height,
        }
    }

    /// C++ `m_height` is Z, not the horizontal minor radius.
    pub fn with_z_height(mut self, z: f32) -> Self {
        self.height = z.max(0.0);
        self
    }

    /// Create a new sphere geometry
    pub fn new_sphere(radius: f32, is_small: bool) -> Self {
        Self {
            geom_type: GeometryType::Sphere,
            major_radius: radius,
            minor_radius: radius,
            is_small,
            height: radius,
        }
    }

    /// Create a new cylinder geometry
    pub fn new_cylinder(radius: f32, height: f32, is_small: bool) -> Self {
        Self {
            geom_type: GeometryType::Cylinder,
            major_radius: radius,
            minor_radius: radius,
            is_small,
            height,
        }
    }

    pub fn get_geom_type(&self) -> GeometryType {
        self.geom_type
    }

    pub fn get_major_radius(&self) -> f32 {
        self.major_radius
    }

    pub fn get_minor_radius(&self) -> f32 {
        self.minor_radius
    }

    pub fn is_small(&self) -> bool {
        self.is_small
    }

    pub fn set_major_radius(&mut self, radius: f32) {
        self.major_radius = radius;
    }

    pub fn set_minor_radius(&mut self, radius: f32) {
        self.minor_radius = radius;
    }

    pub fn get_height(&self) -> f32 {
        self.height
    }

    pub fn set_height(&mut self, h: f32) {
        self.height = h;
    }

    /// Matches C++ GeometryInfo::getMaxHeightAbovePosition
    pub fn get_max_height_above_position(&self) -> f32 {
        match self.geom_type {
            GeometryType::Sphere => self.major_radius,
            GeometryType::Box | GeometryType::Cylinder => self.height,
        }
    }

    /// Matches C++ GeometryInfo::getMaxHeightBelowPosition
    pub fn get_max_height_below_position(&self) -> f32 {
        match self.geom_type {
            GeometryType::Sphere => self.major_radius,
            GeometryType::Box | GeometryType::Cylinder => 0.0,
        }
    }

    /// C++ `GeometryInfo::getBoundingCircleRadius` (XY).
    pub fn get_bounding_circle_radius(&self) -> f32 {
        match self.geom_type {
            GeometryType::Sphere | GeometryType::Cylinder => self.major_radius,
            GeometryType::Box => (self.major_radius * self.major_radius
                + self.minor_radius * self.minor_radius)
                .sqrt(),
        }
    }

    /// C++ `GeometryInfo::getBoundingSphereRadius`.
    pub fn get_bounding_sphere_radius(&self) -> f32 {
        match self.geom_type {
            GeometryType::Sphere => self.major_radius,
            GeometryType::Cylinder => self.major_radius.max(self.height * 0.5),
            GeometryType::Box => {
                let hz = self.height * 0.5;
                (self.major_radius * self.major_radius
                    + self.minor_radius * self.minor_radius
                    + hz * hz)
                    .sqrt()
            }
        }
    }

    /// C++ `GeometryInfo::getZDeltaToCenterPosition`.
    pub fn get_z_delta_to_center_position(&self) -> f32 {
        match self.geom_type {
            GeometryType::Sphere => 0.0,
            GeometryType::Box | GeometryType::Cylinder => self.height * 0.5,
        }
    }

    /// C++ `GeometryInfo::isIntersectedByLineSegment` (Geometry.cpp:139).
    /// Every type is a bounding sphere. There is no box or cylinder test.
    pub fn is_intersected_by_line_segment(
        &self,
        loc: &Coord3D,
        from: &Coord3D,
        to: &Coord3D,
    ) -> bool {
        let r = self.get_bounding_sphere_radius();
        point_to_line_dist_squared(loc, from, to) <= r * r
    }

    /// C++ enum index for dispatch table: Sphere=0, Cylinder=1, Box=2
    pub fn to_cpp_index(&self) -> usize {
        match self.geom_type {
            GeometryType::Sphere => 0,
            GeometryType::Cylinder => 1,
            GeometryType::Box => 2,
        }
    }
}

fn point_to_line_dist_squared(pt: &Coord3D, line_start: &Coord3D, line_end: &Coord3D) -> f32 {
    let line_x = line_end.x - line_start.x;
    let line_y = line_end.y - line_start.y;
    let line_z = line_end.z - line_start.z;
    let to_x = pt.x - line_start.x;
    let to_y = pt.y - line_start.y;
    let to_z = pt.z - line_start.z;
    let dot = to_x * line_x + to_y * line_y + to_z * line_z;
    let dist_sq = |x: f32, y: f32, z: f32| x * x + y * y + z * z;
    if dot <= 0.0 {
        return dist_sq(to_x, to_y, to_z);
    }
    let line_len_sq = dist_sq(line_x, line_y, line_z);
    if line_len_sq <= dot {
        return dist_sq(pt.x - line_end.x, pt.y - line_end.y, pt.z - line_end.z);
    }
    let tmp = dot / line_len_sq;
    dist_sq(
        pt.x - (line_start.x + tmp * line_x),
        pt.y - (line_start.y + tmp * line_y),
        pt.z - (line_start.z + tmp * line_z),
    )
}

/// Collision information structure
/// Matches C++ CollideInfo struct in PartitionManager.cpp:103
#[derive(Debug, Clone, Copy)]
pub struct CollideInfo {
    pub position: Coord3D,
    pub geom: GeometryInfo,
    pub angle: f32,
}

impl CollideInfo {
    pub fn new(position: Coord3D, geom: GeometryInfo, angle: f32) -> Self {
        Self {
            position,
            geom,
            angle,
        }
    }
}

/// Collision location and normal information
/// Matches C++ CollideLocAndNormal struct in PartitionManager.cpp
#[derive(Debug, Clone, Copy)]
pub struct CollideLocAndNormal {
    /// Location of collision point
    pub loc: Coord3D,
    /// Normal vector at collision point (unit vector)
    pub normal: Coord3D,
}

impl CollideLocAndNormal {
    pub fn new(loc: Coord3D, normal: Coord3D) -> Self {
        Self { loc, normal }
    }
}

/// 2D coordinate for XY plane operations
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coord2D {
    pub x: f32,
    pub y: f32,
}

impl Coord2D {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn zero() -> Self {
        Self { x: 0.0, y: 0.0 }
    }
}

/// Vector difference in 2D (XY plane only)
/// Matches C++ vecDiff_2D in PartitionManager.cpp:244
#[inline]
pub fn vec_diff_2d(pos_a: &Coord3D, pos_b: &Coord3D) -> Coord3D {
    Coord3D::new(pos_a.x - pos_b.x, pos_a.y - pos_b.y, 0.0)
}

/// Vector difference in 3D
/// Matches C++ vecDiff_3D in PartitionManager.cpp:253
#[inline]
pub fn vec_diff_3d(pos_a: &Coord3D, pos_b: &Coord3D) -> Coord3D {
    Coord3D::new(pos_a.x - pos_b.x, pos_a.y - pos_b.y, pos_a.z - pos_b.z)
}

/// Calculate squared distance in 2D (faster than full distance)
/// Matches C++ calcSqrDist_2D in PartitionManager.cpp:262
#[inline]
pub fn calc_sqr_dist_2d(dist: &Coord3D) -> f32 {
    dist.x * dist.x + dist.y * dist.y
}

/// Calculate squared distance in 3D (faster than full distance)
/// Matches C++ calcSqrDist_3D in PartitionManager.cpp:268
#[inline]
pub fn calc_sqr_dist_3d(dist: &Coord3D) -> f32 {
    dist.x * dist.x + dist.y * dist.y + dist.z * dist.z
}

/// Project coordinate along a unit direction vector
/// Matches C++ projectCoord3D in PartitionManager.cpp:344
#[inline]
pub fn project_coord_3d(coord: &mut Coord3D, unit_dir: &Coord3D, dist: f32) {
    coord.x += unit_dir.x * dist;
    coord.y += unit_dir.y * dist;
    coord.z += unit_dir.z * dist;
}

/// Flip/negate a coordinate
/// Matches C++ flipCoord3D in PartitionManager.cpp:352
#[inline]
pub fn flip_coord_3d(coord: &mut Coord3D) {
    coord.x = -coord.x;
    coord.y = -coord.y;
    coord.z = -coord.z;
}

/// Normalize a 3D vector to unit length
pub fn normalize_coord_3d(coord: &Coord3D) -> Coord3D {
    let length = (coord.x * coord.x + coord.y * coord.y + coord.z * coord.z).sqrt();
    if length > 0.0 {
        Coord3D::new(coord.x / length, coord.y / length, coord.z / length)
    } else {
        Coord3D::ZERO
    }
}

/// Convert a rectangle to four corner points in 2D
/// Matches C++ rectToFourPoints in PartitionManager.cpp:400
pub fn rect_to_four_points(collide_info: &CollideInfo) -> [Coord2D; 4] {
    let c = collide_info.angle.cos();
    let s = collide_info.angle.sin();

    let exc = collide_info.geom.get_major_radius() * c;
    let eyc = collide_info.geom.get_minor_radius() * c;
    let exs = collide_info.geom.get_major_radius() * s;
    let eys = collide_info.geom.get_minor_radius() * s;

    [
        // top-left
        Coord2D::new(
            collide_info.position.x - exc - eys,
            collide_info.position.y + eyc - exs,
        ),
        // top-right
        Coord2D::new(
            collide_info.position.x + exc - eys,
            collide_info.position.y + eyc + exs,
        ),
        // bottom-left
        Coord2D::new(
            collide_info.position.x - exc + eys,
            collide_info.position.y - eyc - exs,
        ),
        // bottom-right
        Coord2D::new(
            collide_info.position.x + exc + eys,
            collide_info.position.y - eyc + exs,
        ),
    ]
}

/// Test rotated points against a rectangle
/// Matches C++ testRotatedPointsAgainstRect in PartitionManager.cpp:360
pub fn test_rotated_points_against_rect(pts: &[Coord2D; 4], rect: &CollideInfo) -> (Coord2D, i32) {
    let major = rect.geom.get_major_radius();
    let minor = if rect.geom.get_geom_type() == GeometryType::Sphere {
        rect.geom.get_major_radius()
    } else {
        rect.geom.get_minor_radius()
    };

    let c = (-rect.angle).cos();
    let s = (-rect.angle).sin();

    let mut avg = Coord2D::zero();
    let mut avg_tot = 0;

    for pt in pts {
        // Convert to delta relative to rect center
        let ptx = pt.x - rect.position.x;
        let pty = pt.y - rect.position.y;

        // Inverse-rotate to the right coordinate system
        let ptx_new = (ptx * c - pty * s).abs();
        let pty_new = (ptx * s + pty * c).abs();

        if ptx_new <= major && pty_new <= minor {
            avg.x += pt.x;
            avg.y += pt.y;
            avg_tot += 1;
        }
    }

    (avg, avg_tot)
}

/// 2D circle-circle collision test (XY plane only)
/// Matches C++ xy_collideTest_Circle_Circle in PartitionManager.cpp:491
pub fn xy_collide_test_circle_circle(
    pos_a: &Coord3D,
    pos_b: &Coord3D,
    radius_a: f32,
    radius_b: f32,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    let diff = vec_diff_2d(pos_b, pos_a);
    let dist_sqr = calc_sqr_dist_2d(&diff);
    let touching_dist_sqr = (radius_a + radius_b) * (radius_a + radius_b);

    if dist_sqr <= touching_dist_sqr {
        if let Some(info) = cinfo {
            // Calculate approximate location and normal
            let dist = dist_sqr.sqrt();
            if dist > 0.0 {
                // Normalize the difference vector for the normal
                info.normal = Coord3D::new(diff.x / dist, diff.y / dist, 0.0);
            } else {
                // Overlapping at same position - arbitrary normal
                info.normal = Coord3D::new(1.0, 0.0, 0.0);
            }
            // C++: loc = a.position, then project by a.majorRadius. Z stays a.z.
            info.loc = *pos_a;
            project_coord_3d(&mut info.loc, &info.normal, radius_a);
        }
        true
    } else {
        false
    }
}

/// 2D rectangle-circle collision test
/// Matches C++ xy_collideTest_Rect_Circle in PartitionManager.cpp:446
pub fn xy_collide_test_rect_circle(
    rect: &CollideInfo,
    circle: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    // Convert circle to a box for collision testing
    let mut circle_as_box = *circle;
    circle_as_box
        .geom
        .set_minor_radius(circle_as_box.geom.get_major_radius());
    xy_collide_test_rect_rect(rect, &circle_as_box, cinfo)
}

/// 2D circle-rectangle collision test (reversed order)
/// Matches C++ xy_collideTest_Circle_Rect in PartitionManager.cpp:434
pub fn xy_collide_test_circle_rect(
    circle: &CollideInfo,
    rect: &CollideInfo,
    mut cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    // Reborrow cinfo to allow usage after the call
    let result = xy_collide_test_rect_circle(rect, circle, cinfo.as_mut().map(|r| &mut **r));
    if result {
        if let Some(info) = cinfo {
            flip_coord_3d(&mut info.normal);
        }
    }
    result
}

/// 2D rectangle-rectangle collision test
/// Matches C++ xy_collideTest_Rect_Rect in PartitionManager.cpp
pub fn xy_collide_test_rect_rect(
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    // Get four corner points for both rectangles
    let pts_a = rect_to_four_points(a);
    let pts_b = rect_to_four_points(b);

    // Test points of A against rect B
    let (mut avg, mut avg_tot) = test_rotated_points_against_rect(&pts_a, b);

    // Test points of B against rect A
    let (avg_b, avg_tot_b) = test_rotated_points_against_rect(&pts_b, a);
    avg.x += avg_b.x;
    avg.y += avg_b.y;
    avg_tot += avg_tot_b;

    if avg_tot > 0 {
        if let Some(info) = cinfo {
            // Average collision location
            info.loc = Coord3D::new(
                avg.x / avg_tot as f32,
                avg.y / avg_tot as f32,
                (a.position.z + b.position.z) * 0.5,
            );

            // Normal points from A to B
            let diff = vec_diff_2d(&b.position, &a.position);
            let dist = calc_sqr_dist_2d(&diff).sqrt();
            if dist > 0.0 {
                info.normal = Coord3D::new(diff.x / dist, diff.y / dist, 0.0);
            } else {
                info.normal = Coord3D::new(1.0, 0.0, 0.0);
            }
        }
        true
    } else {
        false
    }
}

/// 3D sphere-sphere collision test
/// Matches C++ collideTest_Sphere_Sphere in PartitionManager.cpp:328
pub fn collide_test_sphere_sphere(
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    let diff = vec_diff_3d(&b.position, &a.position);
    let dist_sqr = calc_sqr_dist_3d(&diff);
    let touching_dist_sqr = (a.geom.get_major_radius() + b.geom.get_major_radius())
        * (a.geom.get_major_radius() + b.geom.get_major_radius());

    if dist_sqr <= touching_dist_sqr {
        if let Some(info) = cinfo {
            let dist = dist_sqr.sqrt();
            if dist > 0.0 {
                info.normal = Coord3D::new(diff.x / dist, diff.y / dist, diff.z / dist);
            } else {
                info.normal = Coord3D::new(1.0, 0.0, 0.0);
            }
            info.loc = a.position;
            project_coord_3d(&mut info.loc, &info.normal, a.geom.get_major_radius());
        }
        true
    } else {
        false
    }
}

/// XY circle plus an explicit Z span. Not the C++ dispatcher path.
/// C++ `collideTest_Cylinder_Cylinder` is `collide_test3d_cylinder_cylinder`.
pub fn collide_test_cylinder_cylinder(
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    if !xy_collide_test_circle_circle(
        &a.position,
        &b.position,
        a.geom.get_major_radius(),
        b.geom.get_major_radius(),
        None,
    ) {
        return false;
    }
    let a_bottom = a.position.z;
    let a_top = a.position.z + a.geom.get_height();
    let b_bottom = b.position.z;
    let b_top = b.position.z + b.geom.get_height();
    if a_top < b_bottom || b_top < a_bottom {
        return false;
    }
    if let Some(info) = cinfo {
        xy_collide_test_circle_circle(
            &a.position,
            &b.position,
            a.geom.get_major_radius(),
            b.geom.get_major_radius(),
            Some(info),
        );
        info.loc.z = (a_top.min(b_top) + a_bottom.max(b_bottom)) * 0.5;
    }
    true
}

/// Master collision test dispatcher
/// Matches C++ collision testing logic in PartitionManager.cpp
pub fn collision_test(
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    let a_top = a.position.z + a.geom.get_max_height_above_position();
    let b_top = b.position.z + b.geom.get_max_height_above_position();
    if a_top < b.position.z || b_top < a.position.z {
        return false;
    }
    match (a.geom.get_geom_type(), b.geom.get_geom_type()) {
        (GeometryType::Sphere, GeometryType::Sphere) => collide_test_sphere_sphere(a, b, cinfo),
        (GeometryType::Cylinder, GeometryType::Cylinder) => {
            collide_test3d_cylinder_cylinder(a, b, cinfo)
        }
        (GeometryType::Box, GeometryType::Box) => xy_collide_test_rect_rect(a, b, cinfo),
        (GeometryType::Sphere, GeometryType::Cylinder)
        | (GeometryType::Cylinder, GeometryType::Sphere) => xy_collide_test_circle_circle(
            &a.position,
            &b.position,
            a.geom.get_major_radius(),
            b.geom.get_major_radius(),
            cinfo,
        ),
        (GeometryType::Box, GeometryType::Sphere) => xy_collide_test_rect_circle(a, b, cinfo),
        (GeometryType::Sphere, GeometryType::Box) => xy_collide_test_circle_rect(a, b, cinfo),
        (GeometryType::Box, GeometryType::Cylinder) => xy_collide_test_rect_circle(a, b, cinfo),
        (GeometryType::Cylinder, GeometryType::Box) => xy_collide_test_circle_rect(a, b, cinfo),
    }
}

// =========================================================================
// C++-exact collision dispatch system (PartitionManager.cpp:559-735)
// =========================================================================

/// Function pointer type for collision test procedures.
/// Matches C++ `typedef Bool (*CollideTestProc)(...)` in PartitionManager.cpp:136
pub type CollideTestFn = fn(&CollideInfo, &CollideInfo, Option<&mut CollideLocAndNormal>) -> bool;

/// 2D circle-circle collision test with CollideInfo signature.
/// Matches C++ xy_collideTest_Circle_Circle (PartitionManager.cpp:491)
fn xy_collide_test_ci_circle_circle(
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    let diff = vec_diff_2d(&b.position, &a.position);
    let dist_sqr = calc_sqr_dist_2d(&diff);
    let touching_dist_sqr = (a.geom.get_major_radius() + b.geom.get_major_radius()).powi(2);
    if dist_sqr <= touching_dist_sqr {
        if let Some(info) = cinfo {
            info.normal = normalize_coord_3d(&diff);
            info.loc = a.position;
            project_coord_3d(&mut info.loc, &info.normal, a.geom.get_major_radius());
        }
        true
    } else {
        false
    }
}

/// Z collision test: sphere vs non-sphere (cylinder or box).
/// Matches C++ z_collideTest_Sphere_Nonsphere (PartitionManager.cpp:560)
fn z_collide_test_sphere_nonsphere(
    xyproc: CollideTestFn,
    a: &CollideInfo,
    b: &CollideInfo,
    mut cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    // case 1: center of sphere is within the nonsphere z-space
    if a.position.z >= b.position.z
        && a.position.z <= b.position.z + b.geom.get_max_height_above_position()
    {
        if xyproc(a, b, cinfo.as_deref_mut()) {
            if let Some(info) = &mut cinfo {
                info.loc.z = a.position.z;
            }
            return true;
        }
        return false;
    }

    // case 2a: sphere is below the nonsphere
    let b_bot = b.position.z;
    if a.position.z < b_bot && a.position.z + a.geom.get_major_radius() >= b_bot {
        let r_diff = b_bot - a.position.z;
        let mut amod = *a;
        amod.position.z = b_bot;
        amod.geom.set_major_radius(
            (a.geom.get_major_radius().powi(2) - r_diff * r_diff)
                .sqrt()
                .max(0.0),
        );
        return xyproc(&amod, b, cinfo.as_deref_mut());
    }

    // case 2b: sphere is above the nonsphere
    let b_top = b.position.z + b.geom.get_max_height_above_position();
    if a.position.z > b_top && a.position.z - a.geom.get_major_radius() <= b_top {
        let r_diff = a.position.z - b_top;
        let mut amod = *a;
        amod.position.z = b_top;
        amod.geom.set_major_radius(
            (a.geom.get_major_radius().powi(2) - r_diff * r_diff)
                .sqrt()
                .max(0.0),
        );
        return xyproc(&amod, b, cinfo.as_deref_mut());
    }

    false
}

/// Z collision test: non-sphere vs non-sphere (cylinder/box pairs).
/// Matches C++ z_collideTest_Nonsphere_Nonsphere (PartitionManager.cpp:621)
fn z_collide_test_nonsphere_nonsphere(
    xyproc: CollideTestFn,
    a: &CollideInfo,
    b: &CollideInfo,
    mut cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    let d_sqr = (a.position.x - b.position.x).powi(2) + (a.position.y - b.position.y).powi(2);
    let mut min_radius = a.geom.get_major_radius();
    let mut r = a.geom.get_minor_radius();
    if min_radius > r {
        min_radius = r;
    }
    r = b.geom.get_major_radius();
    if min_radius > r {
        min_radius = r;
    }
    r = b.geom.get_minor_radius();
    if min_radius > r {
        min_radius = r;
    }
    let close_enough = min_radius * min_radius > d_sqr;

    if close_enough || xyproc(a, b, cinfo.as_deref_mut()) {
        if let Some(info) = &mut cinfo {
            if b.position.z > a.position.z {
                info.loc.z =
                    (b.position.z + a.position.z + a.geom.get_max_height_above_position()) * 0.5;
            } else {
                info.loc.z =
                    (a.position.z + b.position.z + b.geom.get_max_height_above_position()) * 0.5;
            }
        }
        return true;
    }
    false
}

// -- 9 collide test functions matching C++ PartitionManager.cpp:662-735 --

/// Matches C++ collideTest_Sphere_Sphere (PartitionManager.cpp:662)
pub fn collide_test3d_sphere_sphere(
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    let diff = vec_diff_3d(&b.position, &a.position);
    let dist_sqr = calc_sqr_dist_3d(&diff);
    let touching_dist_sqr = (a.geom.get_major_radius() + b.geom.get_major_radius()).powi(2);
    if dist_sqr <= touching_dist_sqr {
        if let Some(info) = cinfo {
            info.normal = normalize_coord_3d(&diff);
            info.loc = a.position;
            project_coord_3d(&mut info.loc, &info.normal, a.geom.get_major_radius());
        }
        true
    } else {
        false
    }
}

/// Matches C++ collideTest_Sphere_Cylinder (PartitionManager.cpp:684)
pub fn collide_test3d_sphere_cylinder(
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    z_collide_test_sphere_nonsphere(xy_collide_test_ci_circle_circle, a, b, cinfo)
}

/// Matches C++ collideTest_Sphere_Box (PartitionManager.cpp:690)
pub fn collide_test3d_sphere_box(
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    z_collide_test_sphere_nonsphere(xy_collide_test_circle_rect, a, b, cinfo)
}

/// Matches C++ collideTest_Cylinder_Sphere (PartitionManager.cpp:696)
pub fn collide_test3d_cylinder_sphere(
    a: &CollideInfo,
    b: &CollideInfo,
    mut cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    let result = z_collide_test_sphere_nonsphere(
        xy_collide_test_ci_circle_circle,
        b,
        a,
        cinfo.as_deref_mut(),
    );
    if result {
        if let Some(info) = cinfo {
            flip_coord_3d(&mut info.normal);
        }
    }
    result
}

/// Matches C++ collideTest_Cylinder_Cylinder (PartitionManager.cpp:705)
pub fn collide_test3d_cylinder_cylinder(
    a: &CollideInfo,
    b: &CollideInfo,
    mut cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    z_collide_test_nonsphere_nonsphere(xy_collide_test_ci_circle_circle, a, b, cinfo.as_deref_mut())
}

/// Matches C++ collideTest_Cylinder_Box (PartitionManager.cpp:711)
pub fn collide_test3d_cylinder_box(
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    z_collide_test_nonsphere_nonsphere(xy_collide_test_circle_rect, a, b, cinfo)
}

/// Matches C++ collideTest_Box_Sphere (PartitionManager.cpp:717)
pub fn collide_test3d_box_sphere(
    a: &CollideInfo,
    b: &CollideInfo,
    mut cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    let result =
        z_collide_test_sphere_nonsphere(xy_collide_test_circle_rect, b, a, cinfo.as_deref_mut());
    if result {
        if let Some(info) = cinfo {
            flip_coord_3d(&mut info.normal);
        }
    }
    result
}

/// Matches C++ collideTest_Box_Cylinder (PartitionManager.cpp:726)
pub fn collide_test3d_box_cylinder(
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    z_collide_test_nonsphere_nonsphere(xy_collide_test_rect_circle, a, b, cinfo)
}

/// Matches C++ collideTest_Box_Box (PartitionManager.cpp:732)
pub fn collide_test3d_box_box(
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    z_collide_test_nonsphere_nonsphere(xy_collide_test_rect_rect, a, b, cinfo)
}

/// Dispatch table of 9 collision test function pointers.
/// Indexed by `(geomA_cpp_index * 3 + geomB_cpp_index)` where
/// Sphere=0, Cylinder=1, Box=2.
/// Matches C++ theCollideTestProcs[] in PartitionManager.cpp.
pub static THE_COLLIDE_TEST_PROCS: [CollideTestFn; 9] = [
    collide_test3d_sphere_sphere,
    collide_test3d_sphere_cylinder,
    collide_test3d_sphere_box,
    collide_test3d_cylinder_sphere,
    collide_test3d_cylinder_cylinder,
    collide_test3d_cylinder_box,
    collide_test3d_box_sphere,
    collide_test3d_box_cylinder,
    collide_test3d_box_box,
];

/// Dispatch collision test using the C++ dispatch table.
/// Matches C++ dispatch logic in geomCollidesWithGeom and collidesWith.
#[inline]
pub fn collide_test_dispatch(
    this_geom: GeometryType,
    that_geom: GeometryType,
    a: &CollideInfo,
    b: &CollideInfo,
    cinfo: Option<&mut CollideLocAndNormal>,
) -> bool {
    let idx = this_geom.to_cpp_index() * 3 + that_geom.to_cpp_index();
    THE_COLLIDE_TEST_PROCS[idx](a, b, cinfo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_definition_conversion_keeps_distinct_extents_and_authored_height() {
        use game_engine::common::system::{
            GeometryInfo as EngineGeometryInfo, GeometryType as EngineGeometryType,
        };
        for kind in [
            EngineGeometryType::Sphere,
            EngineGeometryType::Cylinder,
            EngineGeometryType::Box,
        ] {
            for height in [8.0, -2.5] {
                let input = EngineGeometryInfo::new(kind, true, height, 12.0, 3.0);
                let converted = GeometryInfo::from_engine_geometry(&input);
                assert_eq!(converted.major_radius, input.width);
                assert_eq!(converted.minor_radius, input.depth);
                assert_eq!(converted.height, input.height);
                assert_eq!(converted.is_small, input.is_small);
                assert_eq!(
                    converted.to_cpp_index(),
                    match kind {
                        EngineGeometryType::Sphere => 0,
                        EngineGeometryType::Cylinder => 1,
                        EngineGeometryType::Box => 2,
                    }
                );
            }
        }
    }

    #[test]
    fn test_geometry_info_creation() {
        let box_geom = GeometryInfo::new_box(10.0, 20.0, false);
        assert_eq!(box_geom.get_geom_type(), GeometryType::Box);
        assert_eq!(box_geom.get_major_radius(), 5.0);
        assert_eq!(box_geom.get_minor_radius(), 10.0);

        let sphere_geom = GeometryInfo::new_sphere(5.0, true);
        assert_eq!(sphere_geom.get_geom_type(), GeometryType::Sphere);
        assert_eq!(sphere_geom.get_major_radius(), 5.0);
        assert!(sphere_geom.is_small());
    }

    #[test]
    fn test_circle_circle_collision() {
        let pos_a = Coord3D::new(0.0, 0.0, 0.0);
        let pos_b = Coord3D::new(3.0, 0.0, 0.0);

        // Touching circles
        assert!(xy_collide_test_circle_circle(
            &pos_a, &pos_b, 2.0, 1.0, None
        ));

        // Non-touching circles
        assert!(!xy_collide_test_circle_circle(
            &pos_a, &pos_b, 1.0, 1.0, None
        ));

        // Overlapping circles with collision info
        let mut cinfo = CollideLocAndNormal::new(Coord3D::ZERO, Coord3D::ZERO);
        assert!(xy_collide_test_circle_circle(
            &pos_a,
            &pos_b,
            2.0,
            2.0,
            Some(&mut cinfo)
        ));
        assert!(cinfo.normal.x > 0.0); // Normal points in +X direction
    }

    #[test]
    fn test_sphere_sphere_collision_3d() {
        let geom_a = GeometryInfo::new_sphere(2.0, false);
        let geom_b = GeometryInfo::new_sphere(2.0, false);

        let info_a = CollideInfo::new(Coord3D::new(0.0, 0.0, 0.0), geom_a, 0.0);
        let info_b = CollideInfo::new(Coord3D::new(3.0, 0.0, 1.0), geom_b, 0.0);

        // Should collide (distance = sqrt(9+1) = 3.16, radii sum = 4.0)
        assert!(collide_test_sphere_sphere(&info_a, &info_b, None));

        let info_c = CollideInfo::new(Coord3D::new(5.0, 0.0, 0.0), geom_b, 0.0);
        // Should not collide (distance = 5.0, radii sum = 4.0)
        assert!(!collide_test_sphere_sphere(&info_a, &info_c, None));
    }

    #[test]
    fn test_cylinder_cylinder_collision() {
        let geom_a = GeometryInfo::new_cylinder(1.0, 2.0, false);
        let geom_b = GeometryInfo::new_cylinder(1.0, 2.0, false);

        let info_a = CollideInfo::new(Coord3D::new(0.0, 0.0, 0.0), geom_a, 0.0);
        let info_b = CollideInfo::new(Coord3D::new(1.5, 0.0, 0.5), geom_b, 0.0);

        // Should collide (XY overlaps, Z overlaps)
        assert!(collision_test(&info_a, &info_b, None));

        let info_c = CollideInfo::new(Coord3D::new(1.5, 0.0, 5.0), geom_b, 0.0);
        // Should not collide (XY overlaps but Z doesn't)
        assert!(!collision_test(&info_a, &info_c, None));
    }

    #[test]
    fn test_rect_to_four_points() {
        let geom = GeometryInfo::new_box(4.0, 2.0, false);
        let info = CollideInfo::new(Coord3D::new(0.0, 0.0, 0.0), geom, 0.0);

        let points = rect_to_four_points(&info);
        assert_eq!(points.len(), 4);

        // With no rotation, points should form axis-aligned rectangle
        assert!((points[0].x - (-2.0)).abs() < 0.01); // top-left X
        assert!((points[1].x - 2.0).abs() < 0.01); // top-right X
    }

    #[test]
    fn test_vector_utilities() {
        let pos_a = Coord3D::new(5.0, 3.0, 1.0);
        let pos_b = Coord3D::new(2.0, 1.0, 0.0);

        let diff_2d = vec_diff_2d(&pos_a, &pos_b);
        assert_eq!(diff_2d.x, 3.0);
        assert_eq!(diff_2d.y, 2.0);
        assert_eq!(diff_2d.z, 0.0);

        let diff_3d = vec_diff_3d(&pos_a, &pos_b);
        assert_eq!(diff_3d.z, 1.0);

        let dist_sqr_2d = calc_sqr_dist_2d(&diff_2d);
        assert_eq!(dist_sqr_2d, 13.0);
    }

    #[test]
    fn test_collision_dispatcher() {
        let sphere_a = CollideInfo::new(
            Coord3D::new(0.0, 0.0, 0.0),
            GeometryInfo::new_sphere(2.0, false),
            0.0,
        );
        let sphere_b = CollideInfo::new(
            Coord3D::new(3.0, 0.0, 0.0),
            GeometryInfo::new_sphere(2.0, false),
            0.0,
        );

        assert!(collision_test(&sphere_a, &sphere_b, None));

        let box_a = CollideInfo::new(
            Coord3D::new(0.0, 0.0, 0.0),
            GeometryInfo::new_box(4.0, 4.0, false),
            0.0,
        );
        let box_b = CollideInfo::new(
            Coord3D::new(3.0, 0.0, 0.0),
            GeometryInfo::new_box(4.0, 4.0, false),
            0.0,
        );

        assert!(collision_test(&box_a, &box_b, None));
    }

    #[test]
    fn box_bounding_circle_is_hypot_of_radii() {
        // C++ GeometryInfo::calcBoundingStuff / FROM_BOUNDINGSPHERE_2D.
        let box_geom = GeometryInfo::new_box(40.0, 20.0, false);
        let expected = (box_geom.get_major_radius() * box_geom.get_major_radius()
            + box_geom.get_minor_radius() * box_geom.get_minor_radius())
        .sqrt();
        assert!((box_geom.get_bounding_circle_radius() - expected).abs() < 1e-4);
        assert!(box_geom.get_bounding_circle_radius() > box_geom.get_major_radius());
        let cyl = GeometryInfo::new_cylinder(7.0, 12.0, false);
        assert!((cyl.get_bounding_circle_radius() - 7.0).abs() < 1e-4);
    }
}
