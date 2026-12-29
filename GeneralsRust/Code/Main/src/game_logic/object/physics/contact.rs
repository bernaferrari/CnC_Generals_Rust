use super::*;

impl Object {
    // GeometryInfo::getCenterPosition. Spheres are centered on their pose,
    // while boxes and cylinders are placed at the base.
    fn contact_lift(&self) -> f32 {
        use crate::game_logic::thing::HostGeometryType;
        let g = self.geometry_info();
        match g.geom_type {
            HostGeometryType::Sphere => 0.,
            HostGeometryType::Box | HostGeometryType::Cylinder => g.height * 0.5,
        }
    }

    pub(in crate::game_logic) fn contact_center(&self) -> glam::Vec3 {
        self.get_position() + glam::Vec3::Y * self.contact_lift()
    }

    pub(in crate::game_logic) fn contact_vertical_span(&self) -> (glam::Vec3, f32) {
        let lift = self.contact_lift();
        let half = if lift > 0. {
            lift
        } else {
            self.physics_collide_sphere_radius()
        };
        (self.get_position() + glam::Vec3::Y * lift, half)
    }

    // PhysicsUpdate.cpp:1278. The actor determines whether to measure
    // horizontal clearance or full 3D distance, even for a mixed pair.
    pub(in crate::game_logic) fn contact_delta(&self, other_center: glam::Vec3) -> glam::Vec3 {
        let delta = other_center - self.contact_center();
        if self.is_above_terrain() {
            delta
        } else {
            delta.with_y(0.)
        }
    }

    /// C++ `GeometryInfo::getBoundingSphereRadius`, or pick radius when unauthored.
    pub fn physics_collide_sphere_radius(&self) -> f32 {
        let g = self.geometry_info();
        if g.authored {
            g.bounding_sphere_radius()
        } else {
            self.display.selection_radius.max(1.0)
        }
    }

    /// C++ `GeometryInfo::getBoundingCircleRadius`, or pick radius when unauthored.
    pub fn physics_collide_circle_radius(&self) -> f32 {
        let g = self.geometry_info();
        if g.authored {
            g.bounding_circle_radius()
        } else {
            self.display.selection_radius.max(1.0)
        }
    }

    /// C++ onCollide radius: 3D sphere if above terrain, else 2D circle.
    pub fn physics_on_collide_radius(&self) -> f32 {
        if self.is_above_terrain() {
            self.physics_collide_sphere_radius()
        } else {
            self.physics_collide_circle_radius()
        }
    }

    /// C++ mobile collide force: -min(overlap, 5) * delta/dist via applyForce.
    /// Airborne (`isAboveTerrain`) uses full 3D delta including host Y.
    pub fn apply_overlap_collide_force(
        &mut self,
        other_center: glam::Vec3,
        overlap: f32,
        frame: u32,
    ) {
        if !self.motion.collision.allow_collide_force {
            return;
        }
        let glam::Vec3 {
            x: dx,
            y: dy,
            z: dz,
        } = self.contact_delta(other_center);
        let mut dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist < 1.0 {
            dist = 1.0;
        }
        let overlap = overlap.min(5.0);
        let factor = -overlap;
        self.apply_physics_force(
            glam::Vec3::new(factor * dx / dist, factor * dy / dist, factor * dz / dist),
            frame,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{HostGeometryType, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn contact_span_and_force_use_the_same_center() {
        for (kind, lift, half) in [
            (HostGeometryType::Sphere, 0., 3.),
            (HostGeometryType::Cylinder, 5., 5.),
            (HostGeometryType::Box, 5., 5.),
        ] {
            let mut t = ThingTemplate::new("ContactShape");
            t.geometry.geometry_info.authored = true;
            t.geometry.geometry_info.geom_type = kind;
            t.geometry.geometry_info.major_radius = 3.;
            t.geometry.geometry_info.height = 10.;
            let mut o = Object::new(t, ObjectId(1), Team::USA);
            let base = Vec3::new(10., 7., 20.);
            o.set_position(base);
            let center = base + Vec3::Y * lift;
            assert_eq!(o.contact_vertical_span(), (center, half));
            assert_eq!(o.contact_center(), center);
            let other = center + Vec3::new(2., 8., -3.);
            o.motion.surface.ground_height = base.y;
            assert_eq!(o.contact_delta(other), Vec3::new(2., 0., -3.));
            o.motion.surface.ground_height -= 1.;
            assert_eq!(o.contact_delta(other), other - center);
        }
    }
}
