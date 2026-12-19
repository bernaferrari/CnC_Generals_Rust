//! CPU particle frame preparation and per-system batch collection.

use super::*;

// Flame cools before the smoke disperses. Use initial width, never
// the growing billboard diameter or the number of overlapping hits.
fn weapon_burst_duration(width: f32) -> f32 {
    (12. + 1.6 * width).clamp(18., 90.)
}

#[test]
fn small_shots_cool_before_heavy_shells() {
    assert_eq!(weapon_burst_duration(10.), 28.);
    assert!(weapon_burst_duration(30.) > weapon_burst_duration(10.));
    assert_eq!(weapon_burst_duration(0.), 18.);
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
            scatter: Default::default(),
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
                frame.collect_system_particles(system, uniforms.camera_position);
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
            scatter: Default::default(),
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
        self.collect_system_particles(system, camera_position);
    }

    /// Both callers already dispatched SMUD. Sprite collection requires
    /// neither a smudge manager nor access to the live presentation RNG.
    pub(super) fn collect_system_particles(&mut self, system: &ParticleSystem, camera_position: [f32; 3]) {
        let info = system.info();
        if info.shader_type == ParticleShaderType::Invalid {
            return;
        }

        let field = sprite_shader(system);
        // Weapon exhaust uses the same optical artwork as beacons and jets.
        // Only the enhanced point pipeline interprets a negative phase as
        // motor light. Preserve the original size and tint for texture fallbacks.
        let motor_light = matches!(field, FieldShader::Glow { .. })
            && info.priority == ParticlePriorityType::WeaponTrail
            && system.template().field_shader == FieldShader::Auto
            && !info.is_ground_aligned
            && info.particle_type_name.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("EXLnzFlar"));
        let cooling = if matches!(field, FieldShader::Burst { .. })
            && info.priority == ParticlePriorityType::WeaponExplosion
            && system.template().field_shader == FieldShader::Auto
        {
            weapon_burst_duration(info.start_size.max)
        } else {
            f32::INFINITY
        };
        let afterglow = matches!(field, FieldShader::Glow { .. })
            && system.template().field_shader == FieldShader::Auto
            && info.particle_type_name.eq_ignore_ascii_case("EXLnzFlar2.tga")
            && ["NukeFlare", "NukeGLAFlare", "NukeBaikonurFlare", "NukeCannonFlare"]
                .iter().any(|name| system.template().name().eq_ignore_ascii_case(name));
        let grit = matches!(field, FieldShader::Grit { .. }) && system.is_impact_grit();
        let fragment = if matches!(field, FieldShader::Grit { .. })
            && system.template().field_shader == FieldShader::Auto
        {
            system.fragment_material()
        } else {
            None
        };
        let heated = system.template().field_shader == FieldShader::Auto
            && ((fragment.is_some() && system.emits_hot_fragments())
                || (grit && !system.template().name().eq_ignore_ascii_case("InfantryMortarDebris")));
        let (motion, density) = match field {
            FieldShader::Mist { motion, density }
            | FieldShader::Plume { motion, density }
            | FieldShader::Grit { motion, density }
            | FieldShader::Ripple { motion, density }
            | FieldShader::Cutout { motion, density }
            | FieldShader::Soot { motion, density }
            | FieldShader::Beacon { motion, density }
            | FieldShader::Point { motion, density }
            | FieldShader::Puff { motion, density }
            | FieldShader::Glow { motion, density }
            | FieldShader::Spark { motion, density }
            | FieldShader::Wave { motion, density }
            | FieldShader::Combustion { motion, density }
            | FieldShader::Signal { motion, density }
            | FieldShader::Spray { motion, density }
            | FieldShader::Frost { motion, density }
            | FieldShader::Oil { motion, density }
            | FieldShader::Fragment { motion, density }
            | FieldShader::Foam { motion, density }
            | FieldShader::Burst { motion, density }
            | FieldShader::Flame { motion, density }
            | FieldShader::Radiance { motion, density } => (motion, density),
            _ => (1., 1.),
        };
        // Many luminous lobes are emitted at the same origin. Share the
        // exposure budget across each burst without touching particle state.
        let density = if field == FieldShader::Fireball {
            density / (1. + 0.055 * system.particle_count().saturating_sub(1) as f32).sqrt()
        } else {
            density
        };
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
            append_streak_polyline(&mut batch.vertices, system, field == FieldShader::Trail);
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
                    ParticleType::Particle if field != FieldShader::Classic => {
                        if batch.vertices.len() >= MAX_PARTICLES_PER_BATCH {
                            break;
                        }
                        let mut vertex = particle_billboard_vertex(particle, system);
                        // The field shader uses full UVs. Reuse the atlas
                        // attribute for stable phase and normalized simulation
                        // age. Pauses, save/load and extra presents stay still.
                        let seed = particle.personality.wrapping_mul(0x9e37_79b9)
                            ^ particle.create_timestamp.wrapping_mul(0x85eb_ca6b);
                        let age = particle.lifetime.saturating_sub(particle.lifetime_left);
                        vertex.uv_rect = [
                            (seed & 65535) as f32 / 65536.,
                            (seed >> 16) as f32 / 65536.,
                            motion * age as f32 / particle.lifetime.max(1) as f32,
                            density,
                        ];
                        if cooling.is_finite() {
                            let hot_frames = cooling.min(particle.lifetime.max(1) as f32);
                            vertex.uv_rect[2] = age as f32 / hot_frames;
                            // Keep the first flash, then let the surrounding smoke show through.
                            vertex.uv_rect[3] *= 1. - 0.54 * (vertex.uv_rect[2] * 4.).min(1.);
                        }
                        if motor_light {
                            vertex.uv_rect[0] = -1. - vertex.uv_rect[0];
                        }
                        if afterglow {
                            // Short optical afterglow independent of the long smoke lifetime.
                            vertex.uv_rect[3] *= 0.58 / (1. + (age as f32 / 17.).powi(2));
                        }
                        if matches!(field, FieldShader::Spark { .. }) && vertex.billboard > 0.5 {
                            let local = impact::sprite_travel(&self.uniforms, vertex.rotation, particle.velocity);
                            let trail = (local / particle.size.max(0.01)).clamp_length_max(1.);
                            vertex.uv_rect[..2].copy_from_slice(&trail.to_array());
                        }
                        if grit || fragment.is_some() {
                            vertex.uv_rect[1] = particle.fineness();
                            if heated {
                                if fragment.is_some() {
                                    impact::heat_fragment(&mut vertex, particle, &self.uniforms, age);
                                } else {
                                    impact::heat_grain(&mut vertex, particle, &self.uniforms, age);
                                }
                            }
                            if grit {
                                // The retail MortarDebris alpha ramp ends at 150,
                                // fifty ticks after its entire burst expires. Stagger
                                // the visible tail without changing lifetime or RNG.
                                if particle.lifetime > 1 {
                                    let remaining = particle.lifetime_left.saturating_sub(1) as f32;
                                    let tail = particle.lifetime as f32 * if particle.resting_normal.is_some() {
                                        0.22 + 0.20 * vertex.uv_rect[0]
                                    } else {
                                        0.06 + 0.08 * vertex.uv_rect[0]
                                    };
                                    let t = (remaining / tail).min(1.);
                                    vertex.uv_rect[3] *= t * t * (3. - 2. * t);
                                }
                            }
                            if let Some(n) = particle.resting_normal {
                                // Carry the solver's contact through preparation. A
                                // second bare-heightmap query would lose raised decks.
                                vertex.contact_plane = [n.x, n.y, n.z, 1.];
                            }
                        }
                        batch.vertices.push(vertex);
                    }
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
                heat: HeatSource::from_system(system),
                plume_base: matches!(field, FieldShader::Plume { .. }).then(|| system.position().z),
                emits_heat: matches!(system.template().artwork_shader, FieldShader::Combustion { .. }),
                impact: if matches!(field, FieldShader::Burst { .. }) && system.template().field_shader == FieldShader::Auto {
                    let structure = system.template().name().get(..9).is_some_and(|s| s.eq_ignore_ascii_case("Structure"));
                    Some(Impact::Burst { structure })
                } else if let Some(material) = fragment {
                    let size = system.info().start_size;
                    let max_size = size.max.max(size.min);
                    let origin = system.position();
                    let burst_age = system.particles().front().filter(|_| heated)
                        .map(|p| p.lifetime.saturating_sub(p.lifetime_left));
                    let energy = impact::burst_energy(system.info());
                    Some(Impact::Fragment { max_size, material, origin, burst_age, energy })
                } else if grit && system.template().field_shader == FieldShader::Auto {
                    let origin = system.position();
                    let burst_age = system.particles().front().filter(|_| heated)
                        .map(|p| p.lifetime.saturating_sub(p.lifetime_left));
                    let energy = impact::burst_energy(system.info());
                    Some(Impact::Grains { origin, burst_age, energy })
                } else if matches!(field, FieldShader::Plume { .. }) {
                    impact::ImpactDust::observe(system).map(Impact::Dust)
                } else { None },
                shader_type: batch.shader_type,
                field,
                verify_artwork: field != FieldShader::Classic
                    && system.template().field_shader == FieldShader::Auto,
                texture_name: batch.texture_name,
                vertices: batch.vertices,
            });
        }
    }
}
