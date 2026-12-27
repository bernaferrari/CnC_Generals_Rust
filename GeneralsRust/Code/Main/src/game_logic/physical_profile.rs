//! Builds the shared [`PhysicalProfile`] for a live object, per query.
//!
//! Every Enhanced consequence (a crash landing on a tank, a hull pushing a
//! rock, a tree snapping) asks for the two profiles and reads
//! [`PhysicalProfile::strike`] instead of matching template names. The
//! profile is derived from saved fields (KindOf, mass, health, velocity, fire
//! state) and the saved [`GroundSurface`](super::ground_surface::GroundSurface),
//! so it is never serialized and cannot drift from the state it summarizes.
use super::{KindOf, Object};
use generals_sim::material::{
    Material, Mobility, PhysicalProfile, SizeClass, Support, scenery_mass, scenery_mobility,
};
use generals_sim::pathfinding::PathfindLayerEnum;
use generals_sim::surface_motion::Coupling;

impl Object {
    pub(crate) fn emits_surface_heat(&self) -> bool {
        use super::host_enum_table_residual::{aflame_model_bit, smoldering_model_bit};
        self.model_condition_bits & ((1u128 << aflame_model_bit()) | (1u128 << smoldering_model_bit())) != 0
    }

    /// Surface locomotors may carry the model origin above the waterline.
    pub(crate) fn surface_ride_height(&self) -> f32 {
        if self.is_kind_of(KindOf::Aircraft) || self.is_kind_of(KindOf::Structure) {
            0.
        } else {
            self.loco_preferred_height.max(0.)
        }
    }

    pub(crate) fn travel_kind(has: impl Fn(KindOf) -> bool) -> Option<Coupling> {
        if has(KindOf::Aircraft) || has(KindOf::Structure) {
            None
        } else if has(KindOf::Vehicle) || has(KindOf::Boat) {
            Some(Coupling::Hull)
        } else if has(KindOf::Infantry) {
            Some(Coupling::Foot)
        } else {
            None
        }
    }

    /// Both spray and tracks use this sample. Test the same world speed
    /// that we pass to the surface, even while a motor is stunned.
    pub(crate) fn moving_contact(&self) -> Option<(Coupling, glam::Vec3)> {
        let v = self.physical_velocity();
        if v.x * v.x + v.z * v.z <= 1. || self.health.current <= 0.01
            || self.status.destroyed || self.status.airborne_target
            || self.status.disabled_held || self.contained_by.is_some()
        {
            return None;
        }
        Self::travel_kind(|k| self.is_kind_of(k)).map(|kind| (kind, v))
    }

    /// Air displacement belongs to an operating aircraft. A wreck can
    /// still disturb the ground, but no longer supplies powered airflow.
    pub(crate) fn aircraft_coupling(&self) -> Option<generals_sim::surface_motion::Coupling> {
        use super::LocomotorAppearance;
        if !self.is_kind_of(KindOf::Aircraft)
            || !self.is_alive()
            || self.is_physics_held()
            || self.status.disabled_held
            || self.contained_by.is_some()
            || self.crash_skid.is_some()
        {
            return None;
        }
        match self.loco_appearance {
            LocomotorAppearance::Hover => Some(Coupling::Rotor),
            LocomotorAppearance::Wings => Some(Coupling::Wing),
            _ => None,
        }
    }

    /// Material released on the lethal transition, independent of sight.
    pub(crate) fn surface_release(&self) -> Option<generals_sim::environment::transport::Release> {
        use generals_sim::environment::transport::Release;
        if self.contained_by.is_some() || self.is_kind_of(KindOf::Projectile) {
            return None;
        }
        let structure = self.is_kind_of(KindOf::Structure);
        let boat = self.is_kind_of(KindOf::Boat);
        let bridge = self.is_kind_of(KindOf::Bridge) || self.is_kind_of(KindOf::LandmarkBridge);
        let tree = self.is_kind_of(KindOf::Shrubbery);
        let motor = self.road_chassis() || boat;
        if !structure && !bridge && !motor && !tree {
            return None;
        }
        let storage = structure && {
            let name = self.template_name.to_ascii_lowercase();
            [
                "oilderrick",
                "oilrefinery",
                "oiltank",
                "fueldepot",
                "fueltank",
                "gasstation",
            ]
            .iter()
            .any(|word| name.contains(word))
        };
        let material = if tree {
            Material::Wood
        } else {
            self.body_material()
        };
        let motion = self.movement.velocity;
        let direction = self
            .broken_side()
            .map(glam::Vec2::from)
            .unwrap_or_else(|| glam::Vec2::new(motion.x, motion.z).normalize_or_zero());
        Some(Release {
            at: self.get_position(),
            radius: self
                .geometry_info()
                .bounding_circle_radius()
                .max(self.selection_radius),
            material,
            direction,
            fuel: if storage {
                1.
            } else if motor {
                0.36
            } else {
                0.
            },
        })
    }

    pub(crate) fn road_chassis(&self) -> bool {
        use super::LocomotorAppearance::{Motorcycle, Treads, WheelsFour};
        matches!(self.loco_appearance, Motorcycle | Treads | WheelsFour)
    }

    /// What this body is made of. Gameplay categories decide first; names
    /// only refine scenery and structures.
    pub(crate) fn body_material(&self) -> Material {
        if let Some(material) = self.debris_draw.as_ref().and_then(|chunk| chunk.material) {
            return material;
        }
        let (named, _) = self.get_template().physical_class();
        if self.is_kind_of(KindOf::Infantry) {
            Material::Flesh
        } else if self.is_kind_of(KindOf::Vehicle) || self.is_kind_of(KindOf::Aircraft)
            || self.is_kind_of(KindOf::Hulk) || self.is_kind_of(KindOf::Boat)
        {
            Material::Metal
        } else if self.is_kind_of(KindOf::Shrubbery) {
            Material::Foliage
        } else if self.is_kind_of(KindOf::Structure) {
            match named {
                Material::Wood | Material::Metal | Material::Stone | Material::Foliage => named,
                _ => Material::Concrete,
            }
        } else {
            named
        }
    }

    /// Wrecks and torn off parts never stand in the way of a building. The
    /// builders clear them off the site.
    pub(crate) fn cleared_by_builders(&self) -> bool {
        self.is_kind_of(KindOf::Hulk) || self.debris_draw.is_some()
    }

    pub(crate) fn fallen_trunk(&self) -> bool {
        self.topple_data.as_ref().is_some_and(|t| {
            !t.kill_when_toppled && t.state == super::host_topple::HostToppleState::Down
        })
    }

    pub(crate) fn loose_remnant(&self) -> bool {
        self.is_kind_of(KindOf::Hulk) || self.fallen_trunk()
    }

    fn body_mobility(&self, material: Material, size: SizeClass) -> Mobility {
        if self.loose.is_some() || self.loose_remnant() {
            return if self.get_position().y > self.ground_height + 1. {
                Mobility::Ballistic
            } else {
                Mobility::Loose
            };
        }
        if self.is_kind_of(KindOf::Structure) {
            return Mobility::Fixed;
        }
        // Ground height follows the current support. A deck is a floor.
        let airborne = self.get_position().y - self.ground_height > 1.;
        if self.is_kind_of(KindOf::Aircraft) && airborne {
            return if self.is_alive() { Mobility::Flying } else { Mobility::Ballistic };
        }
        if self.is_kind_of(KindOf::Immobile) || self.is_kind_of(KindOf::Shrubbery) {
            return scenery_mobility(material, size).unwrap_or(Mobility::Fixed);
        }
        if self.is_kind_of(KindOf::Infantry) {
            Mobility::Walker
        } else if self.debris_draw.is_some() || airborne {
            Mobility::Ballistic
        } else {
            Mobility::Chassis
        }
    }

    /// A skid or slow death has already taken velocity from the engine,
    /// even though the object still names its former locomotor.
    pub(in crate::game_logic) fn stores_thrust_velocity(&self) -> bool {
        self.loco_appearance == super::LocomotorAppearance::Thrust
            && self.crash_skid.is_none()
            && self.slow_death.is_none()
            && self.debris_draw.is_none()
    }

    /// Stored velocity units per unit of displacement in one physics tick.
    /// March owns horizontal speed in units/second. Thrust owns all three
    /// axes in units/second. Free physics stores displacement per tick.
    pub(in crate::game_logic) fn physics_velocity_scale(&self) -> glam::Vec3 {
        use generals_sim::time::LOGIC_FRAMES_PER_SECOND as HZ;
        if self.stores_thrust_velocity() {
            glam::Vec3::splat(HZ)
        } else if self.horizontal_stepped_frame.is_some() {
            glam::Vec3::new(HZ, 1., HZ)
        } else {
            glam::Vec3::ONE
        }
    }

    pub(in crate::game_logic) fn velocity_per_tick(&self) -> glam::Vec3 {
        self.movement.velocity / self.physics_velocity_scale()
    }

    /// At the world boundary a live motor can already have its initial
    /// speed before it takes its first step. An interrupted free body can
    /// instead be carrying a per-tick kick before any motor has run.
    fn world_velocity_scale(&self) -> glam::Vec3 {
        use generals_sim::time::LOGIC_FRAMES_PER_SECOND as HZ;
        if self.stores_thrust_velocity() {
            return glam::Vec3::ONE;
        }
        if self.crash_skid.is_some() || self.debris_draw.is_some()
            || (self.horizontal_stepped_frame.is_none()
                && (self.slow_death.is_some() || self.is_shock_stunned()
                    || (!self.is_alive() && !self.loose_remnant())))
        {
            return glam::Vec3::splat(HZ);
        }
        glam::Vec3::new(1., HZ, 1.)
    }

    /// World units per second. A rigid body owns its live momentum.
    pub(crate) fn physical_velocity(&self) -> glam::Vec3 {
        match &self.loose {
            Some(body) => body.velocity,
            None => self.movement.velocity * self.world_velocity_scale(),
        }
    }

    /// Previous force phase's change in world velocity over one logic tick.
    pub(crate) fn previous_velocity_change(&self) -> glam::Vec3 {
        self.previous_acceleration() * self.world_velocity_scale()
    }

    /// The complete physical description of this body right now.
    pub(crate) fn physical_profile(
        &self,
        surface: Option<&super::ground_surface::GroundSurface>,
        frame: u32,
    ) -> PhysicalProfile {
        let material = self.body_material();
        let radius = self.geometry_info().bounding_circle_radius().max(0.5);
        let shape = self.geometry_info();
        // Decorative clusters often carry a unit marker in place of a hull.
        let marker = !shape.authored || (matches!(shape.geom_type, super::HostGeometryType::Sphere)
            && shape.major_radius == 1.);
        let size = if self.is_kind_of(KindOf::Structure) || (self.is_kind_of(KindOf::Immobile) && !marker) {
            SizeClass::from_radius(radius)
        } else {
            self.get_template().physical_class().1
        };
        let mobility = self.body_mobility(material, size);
        // Structures and scenery carry no authored PhysicsBehavior mass.
        let mass = if self.loose.is_some() || self.is_kind_of(KindOf::Hulk) {
            self.physics_get_mass()
        } else if self.is_kind_of(KindOf::Structure) {
            material.props().density * radius * radius
        } else if self.is_kind_of(KindOf::Immobile) || self.is_kind_of(KindOf::Shrubbery) {
            scenery_mass(material, size)
        } else {
            self.physics_get_mass()
        };
        let p = self.get_position();
        let support = match mobility {
            Mobility::Flying | Mobility::Ballistic => Support::Air,
            _ if self.pathfind_layer != PathfindLayerEnum::Ground as u8 => Support::Deck,
            _ => Support::Terrain,
        };
        let moisture = match support {
            Support::Terrain => surface.and_then(|s| s.ground_at(p.x, p.z)).map_or(0., |(_, w)| w),
            _ => 0.,
        };
        let heat = self.fire_spread.as_ref().map_or(0., |fire| fire.heat_at(frame));
        let v = self.physical_velocity();
        PhysicalProfile {
            material,
            size,
            mobility,
            support,
            mass,
            radius,
            height: super::partition_geometry::max_height_above(self.geometry_info()).max(0.5),
            heat,
            velocity: [v.x, v.y, v.z],
            moisture,
            integrity: if self.status.destroyed { 0. } else { self.get_health_percentage().clamp(0., 1.) },
        }
    }
}
