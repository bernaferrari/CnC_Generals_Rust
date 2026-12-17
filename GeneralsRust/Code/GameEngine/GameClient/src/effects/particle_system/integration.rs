//! One-particle integration and owned removal continuation.
use generals_sim::material::Material;

use super::{ParticleTerrain, ParticleSurface, ParticleSurfaceQuery, Particle, ParticleShaderType, ParticleSystem, Vec3, WindMotion};

/// Operation-local particle integration; cached values match the original loop.
pub(crate) struct ParticleIntegrationCursor {
    index: usize,
    current_frame: u32,
    gravity: f32,
    drift_velocity: Vec3,
    wind_angle: f32,
    wind_motion: WindMotion,
    shader_type: ParticleShaderType,
    system_pos: Vec3,
    contact_material: Option<Material>,
}

pub(crate) enum ParticleIntegrationStep {
    Alive,
    Removed(Particle),
    Complete,
}

const METAL_FRAGMENT_SYSTEMS: &[&str] = &[
    "TankStruckDebris",
    "JetDebris",
    "JetExplosionGroundDebris",
    "airCarrierJetDebris1",
    "airCarrierJetDebris2",
    "airCarrierJetDebris3",
    "HumveeExplosionDebris",
    "CarCrushDebris",
    "BarrelExplosionDebris",
    "BattleMasterTransitionDebris",
    "BattleMasterTankExplosionDebris",
    "DragonTransitionDebris",
    "DragonTankExplosionDebris",
    "MammothTankExplosionDebris",
    "NukeCannonTransitionDebris",
    "OverlordExplosionDebris",
    "OverlordTankExplosionDebris",
    "OverlordTransitionDebris",
    "ScudLauncherTransitionDebris",
    "BuggyExplosionDebris",
    "BuggyMissileDebris",
    "BuggyNewExplosionDebris",
    "BuggyNewExplosionDebris2",
];

/// Broken construction material. Every retail building shares these three
/// emitters, so the name is the only evidence separating a masonry fragment
/// from the soil clumps a mortar throws; wood and concrete buildings cannot
/// be told apart at this boundary.
const STRUCTURE_FRAGMENT_SYSTEMS: &[&str] = &[
    "StructureDamagedDebris",
    "StructureExplosionDebris",
    "StructureExplosionSmallDebris",
];

impl ParticleSystem {
    // The dirt atlas is also used by gas, waves and leaflets. Only these
    // impact emitters describe clumps that should come to rest.
    pub(in crate::effects) fn is_impact_grit(&self) -> bool {
        let info = self.info();
        info.particle_type == super::ParticleType::Particle
            && info.shader_type == ParticleShaderType::Alpha
            && !info.is_ground_aligned
            && info.particle_type_name.eq_ignore_ascii_case("EXDrtExp01.tga")
            && [
                "MortarDebris",
                "InfantryMortarDebris",
                "ArtilleryBarrageDebris",
                "StrategyCenterBarrageDebris",
                "SpectreHowitzerDebris",
            ]
            .iter()
            .any(|name| self.template().name().eq_ignore_ascii_case(name))
    }

    /// Authored vehicle and hard-metal debris using the shared dirt atlas.
    /// `FX_DamageTankStruck` pairs `TankStruckDebris` with its spark and lens
    /// flare; vehicle death FX reuse the same debris vocabulary. The atlas is
    /// shared with soil, so the system name is the only authored material
    /// evidence available at this boundary.
    fn is_metal_fragment(&self) -> bool {
        self.is_fragment_emitter(METAL_FRAGMENT_SYSTEMS)
    }

    /// Retail reuses one dirt atlas for the debris of every building, so a
    /// concrete tower and a steel factory throw the same brown clumps as a
    /// mortar strike. The system names are the authored evidence that these
    /// fragments are broken construction material — masonry, not soil — just
    /// as the vehicle names above are evidence of steel.
    fn is_structure_fragment(&self) -> bool {
        self.is_fragment_emitter(STRUCTURE_FRAGMENT_SYSTEMS)
    }

    fn is_fragment_emitter(&self, systems: &[&str]) -> bool {
        let info = self.info();
        info.particle_type == super::ParticleType::Particle
            && matches!(info.shader_type, ParticleShaderType::Alpha | ParticleShaderType::AlphaTest)
            && !info.is_ground_aligned
            && info.particle_type_name.eq_ignore_ascii_case(&self.template().info().particle_type_name)
            && ["EXDrtExp01.tga", "EXDirtDebris.tga"]
                .iter()
                .any(|image| info.particle_type_name.eq_ignore_ascii_case(image))
            && systems
                .iter()
                .any(|name| self.template().name().eq_ignore_ascii_case(name))
    }

    /// Material of a hard debris fragment emitter, classified once at the
    /// artwork boundary. Soil impact grit remains separate because it takes
    /// its material from the terrain it strikes.
    pub(in crate::effects) fn fragment_material(&self) -> Option<Material> {
        if self.is_metal_fragment() {
            Some(Material::Metal)
        } else if self.is_structure_fragment() {
            Some(Material::Concrete)
        } else {
            None
        }
    }

    /// Most of these emitters come from impacts or explosions. A crush or a
    /// shedding damaged wall is mechanical damage, so its fragments keep cold
    /// material rather than glowing as if the pressure itself had ignited them.
    pub(in crate::effects) fn emits_hot_fragments(&self) -> bool {
        self.fragment_material().is_some()
            && !["CarCrushDebris", "StructureDamagedDebris"]
                .iter()
                .any(|name| self.template().name().eq_ignore_ascii_case(name))
    }

    // Keep ambient sprites and mod replacements on their authored paths.
    pub(in crate::effects) fn uses_debris_contact(&self) -> bool {
        let info = self.info();
        if info.gravity >= 0.0 || info.is_ground_aligned
            || info.particle_type != super::ParticleType::Particle
        {
            return false;
        }
        // Material determines collision across emitters (including excavation,
        // collapse and winter variants). EXDrtExp01 also depicts gases and spray.
        self.is_impact_grit()
            || self.fragment_material() == Some(Material::Metal)
            || (matches!(info.shader_type, ParticleShaderType::Alpha | ParticleShaderType::AlphaTest)
                && [
                    "EXDirtDebris.tga", "EXDirtDebrisBig.tga", "EXSmallDirtDebris.tga",
                    "EXDirtDebrisSnow.tga", "EXDirtDebrisBigSnow.tga", "EXSnowChunks.tga",
                ].iter().any(|image| info.particle_type_name.eq_ignore_ascii_case(image)))
    }

    /// C++ particle loop + lifetime tick after createParticle.
    pub(crate) fn finish_frame_integrate(&mut self, current_frame: u32) {
        let mut cursor = self.begin_particle_integration(current_frame, false);
        while !matches!(
            self.step_particle_integration(&mut cursor, None),
            ParticleIntegrationStep::Complete
        ) {}
        self.finish_system_lifetime();
    }

    pub(in crate::effects) fn finish_system_lifetime(&mut self) {
        // C++2057 returns after the final destroyed particle dies, before
        // the finite system-lifetime phase at2064.
        if self.is_destroyed && self.particles.is_empty() {
            return;
        }
        if !self.is_forever && self.system_lifetime_left > 0 {
            self.system_lifetime_left -= 1;
        }
    }

    pub(in crate::effects) fn begin_particle_integration(
        &self,
        current_frame: u32,
        terrain_contact: bool,
    ) -> ParticleIntegrationCursor {
        // Some retail dirt emitters use the lift and weak gravity of a dust
        // cloud. With terrain contact they represent solids. Keep the launch
        // and lateral drift, but give all of them the same downward force.
        let mut gravity = self.info().gravity;
        let mut drift_velocity = self.info().drift_velocity;
        if terrain_contact && self.is_impact_grit() {
            gravity = gravity.min(-0.15);
            drift_velocity.z = 0.;
        }
        ParticleIntegrationCursor {
            index: 0,
            current_frame,
            gravity,
            drift_velocity,
            wind_angle: self.wind_angle(),
            wind_motion: self.info().wind_motion,
            shader_type: self.info().shader_type,
            system_pos: Vec3::from(self.position + self.local_translation),
            contact_material: self.fragment_material(),
        }
    }

    pub(in crate::effects) fn step_particle_integration(
        &mut self,
        cursor: &mut ParticleIntegrationCursor,
        ground: Option<ParticleTerrain<'_>>,
    ) -> ParticleIntegrationStep {
        let Some(particle) = self.particles.get_mut(cursor.index) else {
            return ParticleIntegrationStep::Complete;
        };
        if cursor.gravity != 0.0 {
            particle.apply_force(Vec3::new(0.0, 0.0, cursor.gravity));
        }
        // C++ ParticleSys.cpp:345-371 — wind displaces the position inside the
        // particle update, before the angle/up-towards-emitter orientation.
        let wind = (cursor.wind_motion != WindMotion::NotUsed)
            .then_some((cursor.wind_angle, cursor.system_pos));
        if !particle.update_with_wind(
            cursor.drift_velocity,
            cursor.current_frame,
            cursor.shader_type,
            wind,
        ) {
            return ParticleIntegrationStep::Removed(
                self.particles
                    .remove(cursor.index)
                    .expect("updated particle exists"),
            );
        }
        if let Some(terrain) = ground {
            particle.resolve_terrain_contact(cursor.drift_velocity, terrain, cursor.contact_material);
        }
        cursor.index += 1;
        ParticleIntegrationStep::Alive
    }
}

impl Particle {
    // One stable grain property controls both drag and rolling resistance.
    pub(in crate::effects) fn fineness(&self) -> f32 {
        (self.personality.wrapping_mul(0x9e37_79b9) >> 16) as f32 / 65536.
    }

    fn resolve_terrain_contact(&mut self, drift: Vec3, terrain: ParticleTerrain<'_>, material: Option<Material>) {
        let start = self.last_position;
        let travel = self.position - start;
        if let Some(hit) = (terrain.crossing)(start, self.position) {
            if hit.normal.z < 0. {
                // Keep the grain outside the support probe's 0.05 tolerance.
                // Shed speed into the underside without declaring a landing.
                self.position = hit.point + hit.normal * 0.08;
                let inward = travel.dot(hit.normal).min(0.);
                let along = travel - hit.normal * inward;
                self.velocity = along * 0.46 - hit.normal * (0.16 * inward) - drift;
                self.resting_normal = None;
            } else {
                // Stop the floor sweep at the deck, including a narrow span
                // crossed between two regular ground samples.
                self.position = hit.point;
            }
        }
        self.sweep_grit(drift, terrain.surface, travel, material);
    }

    #[cfg(test)]
    fn resolve_grit_contact(&mut self, drift: Vec3, sample: &ParticleSurfaceQuery<'_>) {
        self.sweep_grit(drift, sample, self.position - self.last_position, None);
    }

    // Source particle coordinates are Z-up. Resolve after gravity, drift and
    // wind, before the manager publishes the new position to child emitters.
    fn sweep_grit(&mut self, drift: Vec3, sample: &ParticleSurfaceQuery<'_>, incoming: Vec3, material: Option<Material>) {
        let start = self.last_position;
        let travel = self.position - start;
        // Subdivide long horizontal moves so a fast clump cannot skip a crest.
        let steps = (travel.truncate().length() / 2.5).ceil().clamp(1.0, 32.0) as usize;
        // Query from the upper end of the step. A fast descent can end
        // underneath a deck, but a grain already below it must stay below.
        let surface = |p: Vec3| {
            sample(p.with_z(start.z.max(p.z))).filter(|s| s.height.is_finite())
        };
        let mut low = start;
        for step in 1..=steps {
            let mut hit = start + travel * (step as f32 / steps as f32);
            let Some(mut floor) = surface(hit) else { return };
            if let Some(water) = floor.exposed_water().filter(|&w| hit.z < w) {
                // Submerged grains lose lateral energy and sink to the bed.
                // Limit the first immersed step too, even on a fast descent.
                let top = start.z.min(water);
                self.position = hit.with_z(hit.z.max(top - 0.38));
                self.velocity = (travel * 0.38).with_z((travel.z * 0.45).clamp(-0.38, 0.12)) - drift;
                self.size_rate = 0.;
                if self.position.z > floor.height {
                    return;
                }
                self.position.z = floor.height;
                self.velocity = -drift;
                self.angular_rate_z = 0.;
                if material != Some(Material::Metal) {
                    self.size *= 0.86;
                }
                return;
            }
            if hit.z > floor.height {
                low = hit;
                continue;
            }
            // A burst can be born fractionally below an uneven surface.
            // Lift rising dirt clear without reversing its launch velocity.
            if travel.z > 0.0 && surface(start).is_some_and(|s| start.z < s.height) {
                self.position.z = self.position.z.max(floor.height);
                return;
            }
            // For a sliding contact, use the full tangential step. Bisecting
            // from a point already on the plane would lock it in place.
            if travel.truncate().length_squared() < 1e-6
                || (steps == 1 && floor.height - hit.z < 0.32
                    && surface(start).is_some_and(|s| (start.z - s.height).abs() < 0.01))
            {
                self.land_grit(hit, floor, incoming, drift, material);
                return;
            }
            for _ in 0..5 {
                let mid = low.lerp(hit, 0.5);
                let Some(s) = surface(mid) else { return };
                if mid.z > s.height {
                    low = mid;
                } else {
                    hit = mid;
                    floor = s;
                }
            }
            self.land_grit(hit, floor, incoming, drift, material);
            return;
        }

        // The dirt sprite represents a cluster of grains. Its authored
        // undamped launch and smoke-like expansion can otherwise carry one
        // expanding sheet across the beach. Apply drag only in free flight
        // over sampled terrain, after the swept contact test. Vary the drag
        // with the existing seed so adjacent clumps separate without RNG.
        let fine = self.fineness();
        self.velocity /= 1.0 + (0.009 + 0.012 * fine) * self.velocity.length();
        if self.size_rate > 0.0 {
            self.size_rate *= if self.velocity.z > 0.0 { 0.89 } else { 0.58 };
        }
    }

    fn land_grit(&mut self, hit: Vec3, floor: ParticleSurface, travel: Vec3, drift: Vec3, material: Option<Material>) {
        self.position = hit.with_z(floor.height);
        self.size_rate = 0.;
        let normal = floor.normal.try_normalize().filter(|n| n.z > 0.).unwrap_or(Vec3::Z);
        // Gravity has already been integrated. Removing its inward component
        // leaves the downhill acceleration, including for a clump at rest.
        let inward = (-travel.dot(normal)).max(0.);
        let along = travel + normal * inward;
        let body_rebound = material.map_or(1., |m| m.body_rebound());
        let rigid = material == Some(Material::Metal);
        let rebound = inward * 0.22 * body_rebound;
        if rebound > 0.25 {
            self.velocity = along * 0.32 + normal * rebound - drift;
            self.angular_rate_z *= 0.35;
            if !rigid {
                self.size *= 0.85;
            }
            return;
        }
        // Static friction holds shallow slopes. Coarse clumps roll farther
        // than fines, without consuming a draw from the simulation RNG.
        let fine = self.fineness();
        let friction_scale = material.map_or(1., |m| {
            m.props().friction / Material::Soil.props().friction
        });
        let friction = (0.28 + 0.36 * fine) * inward * friction_scale;
        let speed = along.length();
        if speed > friction + 0.012 {
            let rolling = along * ((speed - friction) * 0.88 / speed);
            self.velocity = rolling - drift;
            let radius = 1. + (1. - fine) * 1.4;
            if !rigid && self.size > 2. * radius {
                self.size += (2. * radius - self.size) * 0.16;
            }
            self.angular_rate_z = rolling.length() / radius;
            return;
        }
        self.velocity = -drift;
        self.angular_rate_z = 0.;
        self.resting_normal = Some(normal);
        // Preserve the original soft-clump contraction. Rigid fragments keep
        // their size; the enhanced renderer keeps a ground imprint under this
        // same particle's clock.
        if !rigid {
            self.size *= 0.86;
        }
    }
}

#[cfg(test)]
#[path = "integration_tests.rs"]
mod tests;
