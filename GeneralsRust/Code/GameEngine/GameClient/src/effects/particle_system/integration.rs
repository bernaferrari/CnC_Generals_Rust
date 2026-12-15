//! One-particle integration and owned removal continuation.
use super::{Particle, ParticleShaderType, ParticleSystem, Vec3, WindMotion};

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
}

pub(crate) enum ParticleIntegrationStep {
    Alive,
    Removed(Particle),
    Complete,
}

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
        self.is_impact_grit() || (matches!(info.shader_type,
            ParticleShaderType::Alpha | ParticleShaderType::AlphaTest)
            && [
                "EXDirtDebris.tga", "EXDirtDebrisBig.tga", "EXSmallDirtDebris.tga",
                "EXDirtDebrisSnow.tga", "EXDirtDebrisBigSnow.tga", "EXSnowChunks.tga",
            ].iter().any(|image| info.particle_type_name.eq_ignore_ascii_case(image)))
    }

    /// C++ particle loop + lifetime tick after createParticle.
    pub(crate) fn finish_frame_integrate(&mut self, current_frame: u32) {
        let mut cursor = self.begin_particle_integration(current_frame);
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
    ) -> ParticleIntegrationCursor {
        ParticleIntegrationCursor {
            index: 0,
            current_frame,
            gravity: self.info().gravity,
            drift_velocity: self.info().drift_velocity,
            wind_angle: self.wind_angle(),
            wind_motion: self.info().wind_motion,
            shader_type: self.info().shader_type,
            system_pos: Vec3::from(self.position + self.local_translation),
        }
    }

    pub(in crate::effects) fn step_particle_integration(
        &mut self,
        cursor: &mut ParticleIntegrationCursor,
        ground: Option<&dyn Fn(Vec3) -> Option<f32>>,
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
        if let Some(sample) = ground {
            particle.resolve_grit_contact(cursor.drift_velocity, sample);
        }
        cursor.index += 1;
        ParticleIntegrationStep::Alive
    }
}

impl Particle {
    // Source particle coordinates are Z-up. Resolve after gravity, drift and
    // wind, before the manager publishes the new position to child emitters.
    fn resolve_grit_contact(&mut self, drift: Vec3, sample: &dyn Fn(Vec3) -> Option<f32>) {
        let start = self.last_position;
        let travel = self.position - start;
        // Subdivide long horizontal moves so a fast clump cannot skip a crest.
        let steps = (travel.truncate().length() / 2.5).ceil().clamp(1.0, 32.0) as usize;
        let height = |p| sample(p).filter(|h| h.is_finite());
        let mut low = start;
        for step in 1..=steps {
            let mut hit = start + travel * (step as f32 / steps as f32);
            let Some(mut z) = height(hit) else { return };
            if hit.z > z {
                low = hit;
                continue;
            }
            // A burst can be born fractionally below an uneven surface.
            // Lift rising dirt clear without reversing its launch velocity.
            if travel.z > 0.0 && height(start).is_some_and(|h| start.z < h) {
                self.position.z = self.position.z.max(z);
                return;
            }
            // A resting clump only needs the single height lookup above.
            // Settling also removes drift from the next step.
            if travel.truncate().length_squared() < 1e-6 {
                self.land_grit(hit.with_z(z), travel, drift);
                return;
            }
            for _ in 0..5 {
                let mid = low.lerp(hit, 0.5);
                let Some(h) = height(mid) else { return };
                if mid.z > h {
                    low = mid;
                } else {
                    hit = mid;
                    z = h;
                }
            }
            self.land_grit(hit.with_z(z), travel, drift);
            return;
        }

        // The dirt sprite represents a cluster of grains. Its authored
        // undamped launch and smoke-like expansion can otherwise carry one
        // expanding sheet across the beach. Apply drag only in free flight
        // over sampled terrain, after the swept contact test. Vary the drag
        // with the existing seed so adjacent clumps separate without RNG.
        let fine = (self.personality.wrapping_mul(0x9e37_79b9) >> 16) as f32 / 65536.;
        self.velocity /= 1.0 + (0.009 + 0.012 * fine) * self.velocity.length();
        if self.size_rate > 0.0 {
            self.size_rate *= if self.velocity.z > 0.0 { 0.89 } else { 0.58 };
        }
    }

    fn land_grit(&mut self, hit: Vec3, travel: Vec3, drift: Vec3) {
        self.position = hit;
        self.size_rate = 0.0;
        self.angular_rate_z *= 0.35;
        // Shrink the visible spray into the soil. Editing simulation alpha
        // would trigger Particle::is_invisible and release its budget early.
        let rebound = -travel.z * 0.22;
        if rebound > 0.25 {
            self.velocity = (travel * 0.32).with_z(rebound) - drift;
            self.size *= 0.85;
        } else {
            self.velocity = -drift;
            self.size *= 0.86;
        }
    }
}

#[cfg(test)]
#[path = "integration_tests.rs"]
mod tests;
