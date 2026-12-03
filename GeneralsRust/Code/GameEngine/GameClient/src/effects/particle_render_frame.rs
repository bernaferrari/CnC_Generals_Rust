//! CPU preparation at the original post-scene particle boundary.
//! Prepared batches own vertices and immutable submission facts, never systems.

use super::*;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct PreparedParticleBatch {
    pub(super) shader_type: ParticleShaderType,
    pub(super) texture_name: String,
    pub(super) vertices: Vec<ParticleVertex>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParticleRenderFrame {
    preloaded_texture_assets: Arc<[String]>,
    pub(super) uniforms: ParticleUniforms,
    pub(super) batches: Vec<PreparedParticleBatch>,
    pub(super) particles_rendered: usize,
    /// C++ W3DParticleSys.cpp:328 — capped source point-group count (not layer instances).
    pub(super) source_particle_count: usize,
    pub(super) preparation_time: std::time::Duration,
    heat_smudges: Vec<crate::effects::heat_haze::HeatHazeSmudge>,
}

impl ParticleRenderFrame {
    /// Native frame preparation owns its SMUD output. No process manager,
    /// TLS, active-client lookup, or ambient random stream is consulted.
    pub fn prepare_owned(
        systems: &[&ParticleSystem],
        uniforms: &ParticleUniforms,
        use_heat: bool,
        random: &mut dyn FnMut(f32, f32) -> f32,
    ) -> Self {
        let started = crate::ClientInstant::now();
        let mut frame = Self {
            preloaded_texture_assets: Arc::default(),
            uniforms: *uniforms,
            batches: Vec::new(),
            particles_rendered: 0,
            source_particle_count: 0,
            preparation_time: std::time::Duration::ZERO,
            heat_smudges: Vec::new(),
        };
        for system in systems {
            if matches!(
                system.info().particle_type,
                ParticleType::Invalid | ParticleType::Drawable
            ) {
                continue;
            }
            if system_is_heat_smudge(system) {
                if use_heat {
                    for particle in system
                        .particles()
                        .iter()
                        .filter(|particle| particle.is_draw_alive())
                    {
                        // Preserve two source draws even for an invisible-size
                        // smudge; collection filters after authored generation.
                        let offset = [random(-0.06, 0.06), random(-0.03, 0.03)];
                        if particle.size > 0. && particle.alpha > 0. {
                            frame
                                .heat_smudges
                                .push(crate::effects::heat_haze::HeatHazeSmudge {
                                    world_pos: [
                                        particle.position.x,
                                        particle.position.y,
                                        particle.position.z,
                                    ],
                                    size: particle.size,
                                    offset,
                                    opacity: particle.alpha,
                                });
                        }
                    }
                }
            } else {
                frame.collect_system_particles(system, uniforms.camera_position, random);
            }
        }
        frame.preparation_time = started.elapsed();
        frame
    }

    /// Call at the existing DoParticles phase after culling, using the
    /// receiving client's explicit smudge owner. SMUD reset and RNG
    /// consumption retain their original order relative to each system.
    pub fn prepare_with_smudge_manager(
        systems: &[&ParticleSystem],
        uniforms: &ParticleUniforms,
        client_random: &mut game_engine::common::random_value::RandomState,
        smudge_manager: &Arc<std::sync::Mutex<crate::system::smudge::SmudgeManager>>,
    ) -> Self {
        let preparation_started = crate::ClientInstant::now();
        begin_particle_heat_smudge_frame_on(smudge_manager);
        let mut frame = Self {
            preloaded_texture_assets: Arc::default(),
            uniforms: *uniforms,
            batches: Vec::new(),
            particles_rendered: 0,
            source_particle_count: 0,
            preparation_time: std::time::Duration::ZERO,
            heat_smudges: Vec::new(),
        };
        for system in systems {
            frame.collect_system_particles_with_smudge_manager(
                system,
                uniforms.camera_position,
                &mut |lo, hi| client_random.next_real(lo, hi),
                smudge_manager,
            );
        }
        frame.heat_smudges = smudge_manager
            .lock()
            .map(|manager| {
                crate::effects::heat_haze::collect_heat_haze_smudges(
                    &manager.collect_used_smudges(),
                )
            })
            .unwrap_or_default();
        frame.preparation_time = preparation_started.elapsed();
        frame
    }

    /// Ownerless harness compatibility for the original ambient manager.
    pub fn prepare(
        systems: &[&ParticleSystem],
        uniforms: &ParticleUniforms,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> Self {
        Self::prepare_with_smudge_manager(
            systems,
            uniforms,
            client_random,
            &get_smudge_manager(),
        )
    }

    pub fn heat_smudges(&self) -> &[crate::effects::heat_haze::HeatHazeSmudge] {
        &self.heat_smudges
    }

    fn collect_system_particles(
        &mut self,
        system: &ParticleSystem,
        camera_position: [f32; 3],
        random: &mut dyn FnMut(f32, f32) -> f32,
    ) {
        self.collect_system_particles_with_smudge_manager(
            system,
            camera_position,
            random,
            &get_smudge_manager(),
        );
    }

    fn collect_system_particles_with_smudge_manager(
        &mut self,
        system: &ParticleSystem,
        camera_position: [f32; 3],
        random: &mut dyn FnMut(f32, f32) -> f32,
        smudge_manager: &Arc<std::sync::Mutex<crate::system::smudge::SmudgeManager>>,
    ) {
        let info = system.info();
        if matches!(
            info.particle_type,
            ParticleType::Invalid | ParticleType::Drawable
        ) {
            return;
        }
        // C++ DWORD "SMUD" prefix: convert visible particles
        // into heat smudges and continue — never submit as sprites
        // (`W3DParticleSys.cpp:142-172`).
        if system_is_heat_smudge(system) {
            let _ = feed_system_heat_smudges_on(system, random, smudge_manager);
            return;
        }
        if info.shader_type == ParticleShaderType::Invalid {
            return;
        }

        let texture_name = if info.particle_type_name.is_empty() {
            "default".to_string()
        } else {
            info.particle_type_name.clone()
        };

        // `W3DParticleSystemManager::doParticles` renders every live system
        // immediately in `m_allParticleSystemList` order.  Keep a separate
        // submission even when adjacent systems share a texture/shader.
        let mut batch = ParticleBatch::new(info.shader_type, texture_name);

        if info.particle_type == ParticleType::Streak {
            let before = batch.vertices.len();
            let source_before = system
                .particles()
                .iter()
                .filter(|p| p.is_draw_alive())
                .count();
            batch.add_streak_polyline(system);
            self.particles_rendered += batch.vertices.len().saturating_sub(before);
            self.source_particle_count += source_before;
        } else if info.particle_type == ParticleType::VolumeParticle {
            // One bounded source group expands layer-major, not one complete
            // stack per particle. The 512-source cap does not cap layer instances.
            let source_count = system
                .particles()
                .iter()
                .filter(|p| p.is_draw_alive())
                .take(MAX_PARTICLES_PER_BATCH)
                .count();
            let before = batch.vertices.len();
            batch.add_volume_system(system, camera_position);
            self.particles_rendered += batch.vertices.len().saturating_sub(before);
            // C++ W3DParticleSys.cpp:328 adds the source `count`, not expanded layers.
            self.source_particle_count += source_count;
        } else {
            for particle in system.particles() {
                if !particle.is_draw_alive() {
                    continue;
                }
                match info.particle_type {
                    ParticleType::Particle => batch.add_particle(particle, system),
                    ParticleType::VolumeParticle
                    | ParticleType::Streak
                    | ParticleType::Invalid
                    | ParticleType::Drawable
                    | ParticleType::Smudge => continue,
                }
                self.particles_rendered += 1;
                self.source_particle_count += 1;
            }
        }

        // C++ skips texture lookup and draw submission for an empty system.
        if !batch.vertices.is_empty() {
            self.batches.push(PreparedParticleBatch {
                shader_type: batch.shader_type,
                texture_name: batch.texture_name,
                vertices: batch.vertices,
            });
        }
    }
}

#[cfg(test)]
mod owned_info_tests {
    use super::*;
    use crate::system::particle_sys::ParticleInfo;
    use game_engine::common::system::xfer_load::XferLoad;
    use game_engine::common::system::xfer_save::XferSave;
    use game_engine::common::system::{Snapshotable, Xfer};
    use std::io::Cursor;

    #[test]
    fn owned_particle_info_load_drives_emission_and_prepared_vertices() {
        crate::test_support::ensure_ambient_host();
        let mut authored = ParticleSystemTemplate::new("OwnedInfo".into());
        authored.info_mut().particle_type = ParticleType::Particle;
        authored.info_mut().shader_type = ParticleShaderType::Alpha;
        authored.info_mut().particle_type_name = "SavedTexture".into();
        authored.info_mut().alpha_keys[0].min_value = 1.0;
        authored.info_mut().alpha_keys[0].max_value = 1.0;
        authored.info_mut().color_keys[0].color = [1.0, 0.5, 0.25];
        authored.info_mut().color_keys[1].color = [1.0, 0.5, 0.25];
        authored.info_mut().color_keys[1].frame = 10;
        let authored = Arc::new(authored);
        let mut saved =
            ParticleSystem::new_with_random(authored.clone(), 7, false, &mut |lo, _| lo);
        saved.set_lifetime_range(99.0, 99.0);
        saved.tint_all_colors([0.25, 0.5, 1.0]);
        let mut bytes = Vec::new();
        let mut save = XferSave::new(Cursor::new(&mut bytes), 1);
        save.open("owned_info").unwrap();
        saved.xfer(&mut save).unwrap();
        save.close().unwrap();
        drop(save);

        let receiving = Arc::new(ParticleSystemTemplate::new("OwnedInfo".into()));
        let sibling = ParticleSystem::new_with_random(receiving.clone(), 8, false, &mut |lo, _| lo);
        let mut loaded =
            ParticleSystem::new_with_random(receiving.clone(), 0, false, &mut |lo, _| lo);
        let mut load = XferLoad::new(Cursor::new(bytes), 1);
        load.open("owned_info").unwrap();
        loaded.xfer(&mut load).unwrap();
        load.close().unwrap();
        assert!(Arc::ptr_eq(loaded.template(), &receiving));
        assert!(Arc::ptr_eq(sibling.template(), &receiving));
        assert_eq!(receiving.info().particle_type_name, "");
        assert_eq!(sibling.info().particle_type_name, "");
        let emitted = loaded.generate_particle_info(0, 1).unwrap();
        assert_eq!(emitted.lifetime, 99);
        assert_eq!(emitted.color_keys[1].color, [0.25, 0.25, 0.25]);
        assert_eq!(emitted.alpha_keys[0].value, 1.0);
        loaded.push_particle(Particle::new(&emitted, 1, 0));
        let mut frame = ParticleRenderFrame {
            preloaded_texture_assets: Arc::default(),
            uniforms: ParticleUniforms::default(),
            batches: Vec::new(),
            particles_rendered: 0,
            source_particle_count: 0,
            preparation_time: std::time::Duration::ZERO,
            heat_smudges: Vec::new(),
        };
        // Exercise the actual CPU collector without unrelated global SMUD
        // reset/collection: this is an ordinary sprite system.
        frame.collect_system_particles(&loaded, [0.0; 3], &mut |lo, _| lo);
        assert_eq!(frame.particles_rendered, 1);
        assert_eq!(frame.source_particle_count, 1);
        assert_eq!(frame.batches.len(), 1);
        assert_eq!(frame.batches[0].shader_type, ParticleShaderType::Alpha);
        assert_eq!(frame.batches[0].texture_name, "SavedTexture");
        assert_eq!(frame.batches[0].vertices.len(), 1);
        assert_eq!(frame.batches[0].vertices[0].color, [1.0, 0.5, 0.25, 1.0]);
        assert!(Arc::ptr_eq(saved.template(), &authored));
    }

    #[test]
    fn volume_source_count_excludes_layer_instances() {
        // hq-twhpt — on-screen diagnostic uses source points, not 6x layers.
        let mut authored = ParticleSystemTemplate::new("VolSrcCount".into());
        authored.info_mut().particle_type = ParticleType::VolumeParticle;
        authored.info_mut().shader_type = ParticleShaderType::Alpha;
        authored.info_mut().particle_type_name = "vol.tga".into();
        let template = Arc::new(authored);
        let mut system =
            ParticleSystem::new_with_random(template, 1, false, &mut |lo, _| lo);
        let base = ParticleInfo::default();
        for i in 0..8 {
            let mut particle = Particle::new(&base, i, 0);
            particle.size = 1.0;
            particle.alpha = 1.0;
            system.push_particle(particle);
        }
        let uniforms = ParticleUniforms::default();
        let frame =
            ParticleRenderFrame::prepare_owned(&[&system], &uniforms, false, &mut |a, _| a);
        assert_eq!(frame.source_particle_count, 8);
        assert_eq!(
            frame.particles_rendered,
            8 * OPTIMUM_VOLUME_PARTICLE_DEPTH as usize
        );
    }
}

#[cfg(test)]
#[path = "particle_render_frame/volume_tests.rs"]
mod volume_tests;

impl ParticleRenderFrame {
    pub fn preloaded_texture_assets(&self) -> &[String] {
        &self.preloaded_texture_assets
    }
    pub(crate) fn with_preloaded_texture_assets(mut self, names: Arc<[String]>) -> Self {
        self.preloaded_texture_assets = names;
        self
    }
}
