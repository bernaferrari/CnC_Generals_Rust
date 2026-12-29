//! Host pair-loop helpers: GeometryInfo+angle collide test and
//! `CollideModule::onCollide` dispatch (`PartitionContactList::processContactList`).

use crate::game_logic::partition_coi::HostPartitionFootprint;
use crate::game_logic::{KindOf, Object, ObjectId};

/// Direction in the partition's (X, Z) plane. A positive host yaw turns
/// from +X toward -Z, while the rectangle routines rotate toward +Z.
#[inline]
fn planar_angle(obj: &Object) -> f32 {
    -obj.get_orientation()
}

/// Convert a host object into C++ `CollideInfo` inputs (XY = host XZ, Z = host Y).
pub fn host_object_collide_geom(obj: &Object) -> (generals_sim::object::collision_geometry::GeometryInfo, f32) {
    use crate::game_logic::HostGeometryType;
    use generals_sim::object::collision_geometry::GeometryInfo;
    let angle = planar_angle(obj);
    let authored = obj.geometry_info();
    if authored.authored || obj.thing().template.modules.receiving_object_definition.is_some() {
        let geom = match authored.geom_type {
            HostGeometryType::Sphere => {
                GeometryInfo::new_sphere(authored.major_radius, authored.is_small)
            }
            HostGeometryType::Cylinder => GeometryInfo::new_cylinder(
                authored.major_radius,
                authored.height,
                authored.is_small,
            ),
            HostGeometryType::Box => {
                // C++ major/minor are already half-extents; crate `new_box`
                // takes full XY extents and stores height in the 2nd arg.
                let mut geom = GeometryInfo::new_box(
                    authored.major_radius * 2.0,
                    authored.minor_radius * 2.0,
                    authored.is_small,
                );
                geom.set_height(authored.height);
                geom
            }
        };
        return (geom, angle);
    }
    let g = &obj.thing().geometry;
    let half_x = ((g.bounds_max.x - g.bounds_min.x).abs() * 0.5).max(0.0);
    let half_z = ((g.bounds_max.z - g.bounds_min.z).abs() * 0.5).max(0.0);
    let height = (g.bounds_max.y - g.bounds_min.y).abs().max(g.radius);
    let major = g.radius.max(obj.display.selection_radius).max(half_x).max(1.0);
    let minor = half_z.max(g.radius).max(1.0);
    let is_structure = obj.is_kind_of(KindOf::Structure);
    let geom = if is_structure && half_x > 0.0 && half_z > 0.0 {
        GeometryInfo::new_box(major * 2.0, minor * 2.0, false)
    } else {
        let small = major <= 20.0;
        GeometryInfo::new_cylinder(major, height.max(1.0), small)
    };
    (geom, angle)
}

#[inline]
pub fn host_object_footprint(obj: &Object) -> HostPartitionFootprint {
    use crate::game_logic::HostGeometryType;
    let authored = obj.geometry_info();
    if authored.authored || obj.thing().template.modules.receiving_object_definition.is_some() {
        let (major, minor, is_box) = match authored.geom_type {
            HostGeometryType::Sphere | HostGeometryType::Cylinder => {
                (authored.major_radius, authored.major_radius, false)
            }
            HostGeometryType::Box => (authored.major_radius, authored.minor_radius, true),
        };
        return HostPartitionFootprint {
            major_radius: major,
            minor_radius: minor,
            angle: planar_angle(obj),
            is_small: authored.is_small,
            is_box,
        };
    }
    let g = &obj.thing().geometry;
    let half_x = ((g.bounds_max.x - g.bounds_min.x).abs() * 0.5).max(0.0);
    let half_z = ((g.bounds_max.z - g.bounds_min.z).abs() * 0.5).max(0.0);
    let major = g.radius.max(obj.display.selection_radius).max(half_x).max(1.0);
    let minor = half_z.max(g.radius).max(1.0);
    let is_structure = obj.is_kind_of(KindOf::Structure);
    HostPartitionFootprint {
        major_radius: major,
        minor_radius: minor,
        angle: planar_angle(obj),
        is_small: major <= 20.0 && !is_structure,
        is_box: is_structure && half_x > 0.0 && half_z > 0.0,
    }
}

/// C++ `PartitionData::collidesWith` using host pose (Y-up → collide Z-up).
pub fn host_geom_collides(a: &Object, b: &Object) -> Option<(glam::Vec3, glam::Vec3)> {
    // C++ PartitionData::collidesWith (PartitionManager.cpp:1932-1933).
    if a.is_kind_of(KindOf::NoCollide) || b.is_kind_of(KindOf::NoCollide) {
        return None;
    }

    let (geom_a, angle_a) = host_object_collide_geom(a);
    host_geom_collides_at_pos(a.get_position(), geom_a, angle_a, b)
}

/// Evaluate exact C++ `PartitionData::collidesWith` geometry for an actor `a`
/// placed at an arbitrary swept sample position `pa` against registered `b`.
pub fn host_geom_collides_at_pos(
    pa: glam::Vec3,
    geom_a: generals_sim::object::collision_geometry::GeometryInfo,
    angle_a: f32,
    b: &Object,
) -> Option<(glam::Vec3, glam::Vec3)> {
    use generals_sim::object::collision_geometry::{
        CollideInfo, CollideLocAndNormal, Coord3D, collide_test_dispatch,
    };
    if b.is_kind_of(KindOf::NoCollide) {
        return None;
    }

    let (geom_b, angle_b) = host_object_collide_geom(b);
    let pb = b.get_position();
    let info_a = CollideInfo::new(Coord3D::new(pa.x, pa.z, pa.y), geom_a, angle_a);
    let info_b = CollideInfo::new(Coord3D::new(pb.x, pb.z, pb.y), geom_b, angle_b);
    let this_top = info_a.position.z + info_a.geom.get_max_height_above_position();
    let this_bot = info_a.position.z - info_a.geom.get_max_height_below_position();
    let that_top = info_b.position.z + info_b.geom.get_max_height_above_position();
    let that_bot = info_b.position.z - info_b.geom.get_max_height_below_position();
    if this_top < that_bot || this_bot > that_top {
        return None;
    }
    // Corner-in-rectangle misses crossing hulls and approximates a round
    // foot with a rotating square. Sweeps and stationary contacts must agree.
    use super::contact_geometry::Hull;
    use generals_sim::object::collision_geometry::GeometryType::{Box, Cylinder};
    if matches!((geom_a.get_geom_type(), geom_b.get_geom_type()),
        (Box, Box | Cylinder) | (Cylinder, Box))
    {
        let height = (this_bot.max(that_bot) + this_top.min(that_top)) * 0.5;
        return Hull::from_partition(pa, &geom_a, angle_a)
            .planar_contact(Hull::from_partition(pb, &geom_b, angle_b), height);
    }
    let mut cinfo =
        CollideLocAndNormal::new(Coord3D::new(0.0, 0.0, 0.0), Coord3D::new(0.0, 0.0, 0.0));
    if !collide_test_dispatch(
        geom_a.get_geom_type(),
        geom_b.get_geom_type(),
        &info_a,
        &info_b,
        Some(&mut cinfo),
    ) {
        return None;
    }
    Some((
        glam::Vec3::new(cinfo.loc.x, cinfo.loc.z, cinfo.loc.y),
        glam::Vec3::new(cinfo.normal.x, cinfo.normal.z, cinfo.normal.y),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_ini_geometry_drives_collide_not_kind_radii() {
        // C++ Geometry.cpp:26-58 / ThingTemplate.cpp:201-205.
        // Pre-fix construct.rs used Vehicle=15; live collide must use INI BOX 13/9/10.
        use crate::game_logic::{
            HostGeometryInfo, HostGeometryType, KindOf, Object, ObjectId, Team, ThingTemplate,
        };
        use generals_sim::object::collision_geometry::GeometryType;

        let mut template = ThingTemplate::new("AmericaTankBattleMaster");
        template.add_kind_of(KindOf::Vehicle);
        template.geometry.geometry_info = HostGeometryInfo {
            geom_type: HostGeometryType::Box,
            is_small: true,
            height: 10.0,
            major_radius: 13.0,
            minor_radius: 9.0,
            authored: true,
        };
        let obj = Object::new(template, ObjectId(1), Team::USA);
        let (geom, _) = host_object_collide_geom(&obj);
        assert_eq!(geom.get_geom_type(), GeometryType::Box);
        assert!((geom.get_major_radius() - 13.0).abs() < 1e-4);
        assert!((geom.get_minor_radius() - 9.0).abs() < 1e-4);
        assert!((geom.get_height() - 10.0).abs() < 1e-4);
        assert!(geom.is_small());
        assert!(
            (obj.display.selection_radius - 15.0).abs() > 0.5,
            "must not fall back to hardcoded Vehicle radius 15"
        );

        let fp = host_object_footprint(&obj);
        assert!((fp.major_radius - 13.0).abs() < 1e-4);
        assert!((fp.minor_radius - 9.0).abs() < 1e-4);
        assert!(fp.is_box);
        assert!(fp.is_small);
    }

    #[test]
    fn diagonal_contact_and_partition_follow_the_same_nose_as_the_sweep() {
        use crate::game_logic::{HostGeometryInfo, HostGeometryType, Team, ThingTemplate};
        use super::super::contact_geometry::Hull;
        let make = |id, extent| {
            let mut template = ThingTemplate::new("Probe");
            template.add_kind_of(KindOf::Vehicle);
            template.geometry.geometry_info = HostGeometryInfo {
                geom_type: HostGeometryType::Box,
                is_small: false,
                height: 5.,
                major_radius: extent,
                minor_radius: 1.,
                authored: true,
            };
            Object::new(template, ObjectId(id), Team::USA)
        };
        let mut tank = make(1, 15.);
        let mut target = make(2, 1.);
        for yaw in [-std::f32::consts::FRAC_PI_4, std::f32::consts::FRAC_PI_4] {
            tank.set_orientation(yaw);
            let forward = tank.unit_direction_vector_2d();
            let footprint = host_object_footprint(&tank);
            assert!(glam::Vec2::from_angle(footprint.angle).abs_diff_eq(forward, 1e-5));
            for (dir, hits) in [(forward, true), (forward.perp(), false)] {
                let delta = glam::Vec3::new(dir.x, 0., dir.y) * 12.;
                target.set_position(tank.get_position() + delta);
                let separation = Hull::of(&tank).separation(Hull::of(&target), delta);
                assert_eq!(separation != glam::Vec3::ZERO, hits);
                assert_eq!(host_geom_collides(&tank, &target).is_some(), hits);
                assert_eq!(host_geom_collides(&target, &tank).is_some(), hits);
            }
        }
    }

    #[test]
    fn crossed_hulls_touch_without_containing_corners_and_round_feet_stay_round() {
        use crate::game_logic::{HostGeometryInfo, HostGeometryType, Team, ThingTemplate};
        let make = |id, shape, major| {
            let mut template = ThingTemplate::new("ContactProbe");
            template.add_kind_of(KindOf::Vehicle);
            template.geometry.geometry_info = HostGeometryInfo {
                geom_type: shape,
                is_small: false,
                height: 6.,
                major_radius: major,
                minor_radius: 2.,
                authored: true,
            };
            Object::new(template, ObjectId(id), Team::USA)
        };
        let horizontal = make(1, HostGeometryType::Box, 12.);
        let mut vertical = make(2, HostGeometryType::Box, 12.);
        vertical.set_orientation(std::f32::consts::FRAC_PI_2);
        assert!(host_geom_collides(&horizontal, &vertical).is_some());
        let mut disc = make(3, HostGeometryType::Cylinder, 2.);
        for angle in [0., 0.4, 1.1] {
            disc.set_orientation(angle);
            disc.set_position(glam::Vec3::new(13.8, 0., 3.8));
            assert!(host_geom_collides(&horizontal, &disc).is_none());
            disc.set_position(glam::Vec3::new(13., 0., 3.));
            let (a, n) = host_geom_collides(&horizontal, &disc).unwrap();
            let (b, m) = host_geom_collides(&disc, &horizontal).unwrap();
            assert!(a.abs_diff_eq(b, 1e-4));
            assert!(n.abs_diff_eq(-m, 1e-4));
        }
    }

    #[test]
    fn kindof_no_collide_skips_partition_collides_with() {
        // C++ PartitionData::collidesWith (PartitionManager.cpp:1932-1933).
        use crate::game_logic::{
            HostGeometryInfo, HostGeometryType, KindOf, Object, ObjectId, Team, ThingTemplate,
        };

        let mut tank = ThingTemplate::new("AmericaTankBattleMaster");
        tank.add_kind_of(KindOf::Vehicle);
        tank.geometry.geometry_info = HostGeometryInfo {
            geom_type: HostGeometryType::Box,
            is_small: true,
            height: 10.0,
            major_radius: 13.0,
            minor_radius: 9.0,
            authored: true,
        };
        let mut remnant = ThingTemplate::new("ParticleUplinkCannonTrailRemnant");
        remnant.add_kind_of(KindOf::NoCollide);
        remnant.geometry.geometry_info = HostGeometryInfo {
            geom_type: HostGeometryType::Cylinder,
            is_small: true,
            height: 8.0,
            major_radius: 8.0,
            minor_radius: 8.0,
            authored: true,
        };
        let a = Object::new(tank, ObjectId(1), Team::USA);
        let b = Object::new(remnant, ObjectId(2), Team::USA);
        assert!(host_geom_collides(&a, &b).is_none());
        assert!(host_geom_collides(&b, &a).is_none());
    }
}
