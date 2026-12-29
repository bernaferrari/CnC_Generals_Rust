//! Structure placement footprints, rotated-box collision shapes, and factory exit geometry.
#![allow(unused_imports, non_snake_case)]
use generals_game_domain::math::PortableMath as _;
use super::*;

impl GameLogic {
    /// C++ `ThingTemplate` geometry used by `iteratePotentialCollisions`.
    /// Returns (major, minor, is_box).
    pub(crate) fn structure_place_footprint(&self, template_name: &str) -> (f32, f32, bool) {
        if let Some(tmpl) = self.definitions.templates.get(template_name) {
            // Programmatic templates have no typed admitted definition; retain
            // their own authored geometry before consulting the admitted facts.
            if tmpl.geometry.geometry_info.authored {
                let g = &tmpl.geometry.geometry_info;
                let is_box = matches!(g.geom_type, crate::game_logic::HostGeometryType::Box);
                let major = g.major_radius.max(1.0);
                let minor = if is_box {
                    g.minor_radius.max(1.0)
                } else {
                    major
                };
                return (major, minor, is_box);
            }
            if let Some((_, footprint)) = tmpl.placement_preview_facts() {
                return footprint;
            }
        }
        if let Some(plan) = self
            .definitions.object_content.receiving_module_content
            .as_ref()
            .and_then(|content| content.admitted_template(template_name))
        {
            let geometry = plan.template().get_template_geometry_info();
            let major = geometry.major_radius().max(1.0);
            let is_box = matches!(
                geometry.geometry_type,
                game_engine::common::system::geometry::GeometryType::Box
            );
            let minor = if is_box {
                geometry.minor_radius().max(1.0)
            } else {
                major
            };
            return (major, minor, is_box);
        }
        let r = crate::game_logic::host_production_buildable_command_residual::STRUCTURE_PLACE_CLEARANCE * 0.5;
        (r, r, false)
    }

    /// C++ `GeometryInfo::getMaxHeightAbovePosition` of the template geometry
    /// used by `iteratePotentialCollisions`, following the same resolution
    /// chain as `structure_place_footprint`.
    pub(crate) fn structure_place_max_height_above(&self, template_name: &str) -> f32 {
        if let Some(tmpl) = self.definitions.templates.get(template_name) {
            if tmpl.geometry.geometry_info.authored {
                return tmpl.geometry.geometry_info.max_height_above_position();
            }
        }
        if let Some(plan) = self
            .definitions.object_content.receiving_module_content
            .as_ref()
            .and_then(|content| content.admitted_template(template_name))
        {
            return plan
                .template()
                .get_template_geometry_info()
                .get_max_height_above_position();
        }
        // Residual fallback: the footprint radius doubles as vertical extent.
        let (major, _, _) = self.structure_place_footprint(template_name);
        major
    }

    pub(crate) fn factory_exit_widths(&self, template_name: &str) -> (f32, f32) {
        if let Some(template) = self.definitions.templates.get(template_name) {
            if let Some(widths) = template.factory_exit_widths() {
                return widths;
            }
        }
        self.definitions.object_content.receiving_module_content
            .as_ref()
            .and_then(|content| content.admitted_template(template_name))
            .map(|plan| {
                let template = plan.template();
                (
                    template.get_factory_exit_width(),
                    template.get_factory_extra_bib_width(),
                )
            })
            .unwrap_or((0.0, 0.0))
    }

    pub(crate) fn placement_preview_facts(&self, template_name: &str) -> (f32, (f32, f32)) {
        let Some(template) = self.definitions.templates.get(template_name) else {
            return (0.0, (30.0, 30.0));
        };

        let typed_facts = template.placement_preview_facts();
        let angle = typed_facts.map(|(angle, _)| angle).unwrap_or(0.0);
        if template.geometry.geometry_info.authored {
            let geometry = &template.geometry.geometry_info;
            let major = geometry.major_radius.max(1.0);
            let minor = if matches!(geometry.geom_type, crate::game_logic::HostGeometryType::Box) {
                geometry.minor_radius.max(1.0)
            } else {
                major
            };
            return (angle, (major, minor));
        }

        typed_facts
            .map(|(_, (major, minor, _))| (angle, (major, minor)))
            .unwrap_or((angle, (30.0, 30.0)))
    }

    pub(crate) fn structure_place_radius_for_template(&self, template_name: &str) -> f32 {
        let (major, minor, is_box) = self.structure_place_footprint(template_name);
        if is_box {
            (major * major + minor * minor).sqrt()
        } else {
            major
        }
    }

    /// Structure placement radius residual for LBC_OBJECTS_IN_THE_WAY.
    pub(in super::super::super) fn structure_place_radius(obj: &Object) -> f32 {
        if (*obj.geometry_info()).authored {
            return (*obj.geometry_info()).bounding_circle_radius().max(1.0);
        }
        if obj.display.selection_radius > 1.0 {
            obj.display.selection_radius
        } else {
            crate::game_logic::host_production_buildable_command_residual::STRUCTURE_PLACE_CLEARANCE
                * 0.5
        }
    }
}

/// Host rotation about +Y sends local +X toward -Z. The C++ footprint,
/// sample and terrain helpers rotate in the (X, Z) plane toward +Z.
pub(super) fn placement_plane_angle(host_yaw: f32) -> f32 {
    -host_yaw
}

/// One 2-D placement shape for the C++ collision-test math
/// (`PartitionFilterWouldCollide::allow`, PartitionManager.cpp:5149-5172).
pub(super) struct PlacementShape {
    pub(super) x: f32,
    pub(super) z: f32,
    /// Host vertical position (C++ Coord3D z). Drives the
    /// `PartitionFilterWouldCollide` vertical overlap precondition.
    pub(super) y: f32,
    /// C++ `GeometryInfo::getMaxHeightAbovePosition` for this shape: how far
    /// above its canonical position the geometry extends vertically.
    pub(super) height: f32,
    pub(super) angle: f32,
    pub(super) geom_type: crate::game_logic::HostGeometryType,
    pub(super) major: f32,
    pub(super) minor: f32,
}

impl PlacementShape {
    /// C++ `GeometryInfo::getBoundingSphereRadius` coarse bound: the
    /// partition iteration only visits shapes whose bounding circles can
    /// touch; the exact per-shape test decides below.
    pub(super) fn bounding_radius(&self) -> f32 {
        if self.geom_type == crate::game_logic::HostGeometryType::Box {
            (self.major * self.major + self.minor * self.minor).sqrt()
        } else {
            self.major
        }
    }

    /// C++ `rectToFourPoints` (PartitionManager.cpp:787-810): the four
    /// corners of the oriented box (y-axis of the C++ code is the port z).
    fn to_four_points(&self) -> [(f32, f32); 4] {
        let (s, c) = placement_plane_angle(self.angle).p_sin_cos();
        let exc = self.major * c;
        let eyc = self.minor * c;
        let exs = self.major * s;
        let eys = self.minor * s;
        [
            (self.x - exc - eys, self.z + eyc - exs),
            (self.x + exc - eys, self.z + eyc + exs),
            (self.x - exc + eys, self.z - eyc - exs),
            (self.x + exc + eys, self.z - eyc + exs),
        ]
    }

    /// C++ `testRotatedPointsAgainstRect` point core (PartitionManager.cpp
    /// :741-769): inverse-rotate the point into the box frame and compare
    /// against (major, minor); spheres use major for both extents.
    #[cfg(test)]
    fn contains_rotated_point(&self, x: f32, z: f32) -> bool {
        let minor = if self.geom_type == crate::game_logic::HostGeometryType::Sphere {
            self.major
        } else {
            self.minor
        };
        let (s, c) = (-placement_plane_angle(self.angle)).p_sin_cos();
        let px = x - self.x;
        let pz = z - self.z;
        let nx = (px * c - pz * s).abs();
        let nz = (px * s + pz * c).abs();
        nx <= self.major && nz <= minor
    }
}

/// Whether two turned boxes overlap. The original only asked whether a corner
/// of one lies inside the other (PartitionManager.cpp:930-955), so a building
/// turned by 45 degrees could be put right on top of another one.
/// Two boxes are apart exactly if they are apart along one of their sides.
fn xy_rect_rect_collide(a: &PlacementShape, b: &PlacementShape) -> bool {
    let (ours, theirs) = (a.to_four_points(), b.to_four_points());
    let span = |points: &[(f32, f32); 4], (ax, az): (f32, f32)| {
        points.iter().map(|&(x, z)| x * ax + z * az).fold((f32::MAX, f32::MIN), |(low, high), at| (low.min(at), high.max(at)))
    };
    [a, b].into_iter().flat_map(|shape| {
        let (s, c) = placement_plane_angle(shape.angle).p_sin_cos();
        [(c, s), (-s, c)]
    }).all(|side| {
        let (ours, theirs) = (span(&ours, side), span(&theirs, side));
        ours.1 >= theirs.0 && theirs.1 >= ours.0
    })
}

/// C++ `xy_collideTest_Circle_Rect` (PartitionManager.cpp:817-824) squares
/// the round shape (minor := major) and falls through to the rect test.
fn circle_as_square(shape: &PlacementShape) -> PlacementShape {
    PlacementShape {
        x: shape.x,
        z: shape.z,
        y: shape.y,
        height: shape.height,
        angle: shape.angle,
        geom_type: crate::game_logic::HostGeometryType::Box,
        major: shape.major,
        minor: shape.major,
    }
}

/// C++ shape-pair dispatch (`theCollideTestProcs`, PartitionManager.cpp:928
/// ff): circle-circle uses the major radii; any round-vs-box squares the
/// round shape; box-vs-box is the corner test. The vertical interval gate of
/// `PartitionFilterWouldCollide::allow` (PartitionManager.cpp:5154-5156) and
/// `geomCollidesWithGeom` (PartitionManager.cpp:1974-1977) runs first: shapes
/// whose vertical extents do not overlap — an airborne jet or helicopter
/// passing high above the pad — never collide.
pub(super) fn xy_shapes_collide(a: &PlacementShape, b: &PlacementShape) -> bool {
    // C++ invariant vertical precondition:
    // `thisPos.z + thisGeom.maxHeightAbove >= thatPos.z &&
    //  thisPos.z <= thatPos.z + thatGeom.maxHeightAbove`.
    if !(a.y + a.height >= b.y && a.y <= b.y + b.height) {
        return false;
    }
    let dx = b.x - a.x;
    let dz = b.z - a.z;
    let bound = a.bounding_radius() + b.bounding_radius();
    if dx * dx + dz * dz > bound * bound {
        return false;
    }
    match (a.geom_type, b.geom_type) {
        (crate::game_logic::HostGeometryType::Box, crate::game_logic::HostGeometryType::Box) => {
            xy_rect_rect_collide(a, b)
        }
        (crate::game_logic::HostGeometryType::Box, _) => {
            xy_rect_rect_collide(a, &circle_as_square(b))
        }
        (_, crate::game_logic::HostGeometryType::Box) => {
            xy_rect_rect_collide(&circle_as_square(a), b)
        }
        _ => dx * dx + dz * dz <= (a.major + b.major) * (a.major + b.major),
    }
}

/// C++ BuildAssistant.cpp:773-782 / 822-828 expands placement bounds.
pub(super) fn factory_expanded_bounds(
    shape: &PlacementShape,
    major_extra: f32,
    minor_extra: f32,
) -> PlacementShape {
    let major = shape.major + major_extra;
    PlacementShape {
        x: shape.x,
        z: shape.z,
        y: shape.y,
        // C++ BuildAssistant.cpp:773-782 / 822-828: a non-box source is reset
        // with `set(GEOMETRY_BOX, false, 40, …)` — the expanded bounds of a
        // round structure are exactly 40 units tall. A box keeps its authored
        // height.
        height: if shape.geom_type == crate::game_logic::HostGeometryType::Box {
            shape.height
        } else {
            40.0
        },
        angle: shape.angle,
        geom_type: crate::game_logic::HostGeometryType::Box,
        major,
        minor: if shape.geom_type == crate::game_logic::HostGeometryType::Box {
            shape.minor + minor_extra
        } else {
            major
        },
    }
}

/// BuildAssistant.cpp:783-795 / 829-843 places each factory's exit
/// using that structure's own facing, width, and geometry.
pub(super) fn factory_exit_shape(shape: &PlacementShape, width: f32) -> Option<PlacementShape> {
    if width <= 0.0 {
        return None;
    }
    let half = width / 2.0;
    let offset = shape.major + half;
    let (s, c) = placement_plane_angle(shape.angle).p_sin_cos();
    Some(PlacementShape {
        x: shape.x + c * offset,
        z: shape.z + s * offset,
        // C++ keeps the source geometry type for the exit rectangle, so its
        // vertical position and max-height-above carry over unchanged.
        y: shape.y,
        height: shape.height,
        angle: shape.angle,
        geom_type: shape.geom_type,
        major: half,
        minor: if shape.geom_type == crate::game_logic::HostGeometryType::Box {
            shape.minor
        } else {
            shape.major
        },
    })
}

#[test]
fn placement_corners_and_factory_clearance_follow_the_rendered_yaw() {
    use crate::game_logic::HostGeometryType;
    use glam::{Mat4, Vec3};

    let center = Vec3::new(110.0, 0.0, 90.0);
    for angle in [0.63_f32, -0.63, std::f32::consts::FRAC_PI_2] {
        let transform = Mat4::from_translation(center) * Mat4::from_rotation_y(angle);
        let shape = PlacementShape {
            x: center.x,
            z: center.z,
            y: center.y,
            height: 10.0,
            angle,
            geom_type: HostGeometryType::Box,
            major: 30.0,
            minor: 5.0,
        };
        let corners = shape.to_four_points();
        for x in [-shape.major, shape.major] {
            for z in [-shape.minor, shape.minor] {
                let p = transform.transform_point3(Vec3::new(x, 0.0, z));
                assert!(corners.iter().any(|&(cx, cz)| {
                    (cx - p.x).abs() < 0.0001 && (cz - p.z).abs() < 0.0001
                }));
            }
        }
        let inside = transform.transform_point3(Vec3::X * 25.0);
        let outside = transform.transform_point3(Vec3::Z * 10.0);
        assert!(shape.contains_rotated_point(inside.x, inside.z));
        assert!(!shape.contains_rotated_point(outside.x, outside.z));

        let exit = factory_exit_shape(&shape, 20.0).unwrap();
        let front = transform.transform_point3(Vec3::X * 40.0);
        let back = transform.transform_point3(Vec3::NEG_X * 40.0);
        assert!(exit.contains_rotated_point(front.x, front.z));
        assert!(!exit.contains_rotated_point(back.x, back.z));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(x: f32, z: f32, angle: f32) -> PlacementShape {
        PlacementShape {
            x, z, y: 10., height: 30., angle, geom_type: crate::game_logic::HostGeometryType::Box, major: 52., minor: 47.,
        }
    }

    #[test]
    fn a_turned_building_does_not_fit_on_top_of_another() {
        let quarter = std::f32::consts::FRAC_PI_4;
        let stands = block(785., 2227., quarter);
        // No corner of either lies inside the other here.
        assert!(xy_shapes_collide(&block(785., 2227., 0.), &stands));
        assert!(xy_shapes_collide(&block(792., 2229., 0.), &stands));
        assert!(xy_shapes_collide(&block(860., 2227., quarter), &stands));
        // Side by side, turned alike and turned differently.
        assert!(!xy_shapes_collide(&block(785. + 80., 2227. + 80., quarter), &stands));
        assert!(!xy_shapes_collide(&block(785. + 125., 2227., 0.), &stands));
    }
}
