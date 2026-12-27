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

#[inline]
fn is_nuke_flare_name(name: &str) -> bool {
    match name.len() {
        9 => name.eq_ignore_ascii_case("NukeFlare"),
        12 => name.eq_ignore_ascii_case("NukeGLAFlare"),
        15 => name.eq_ignore_ascii_case("NukeCannonFlare"),
        17 => name.eq_ignore_ascii_case("NukeBaikonurFlare"),
        _ => false,
    }
}

#[inline]
fn build_billboard_vertex(particle: &Particle, billboard: f32) -> ParticleVertex {
    ParticleVertex {
        position: [
            particle.position.x,
            particle.position.y,
            particle.position.z,
        ],
        size: [particle.size, particle.size],
        color: [particle.color[0], particle.color[1], particle.color[2], 1.0],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
        rotation: particle.angle_z,
        alpha: particle.alpha,
        billboard,
        contact_plane: [0., 0., 0., 1.],
        ceiling_plane: [0., 0., 0., 1.],
    }
}

#[inline]
fn build_field_vertex(
    particle: &Particle,
    billboard: f32,
    motion: f32,
    density: f32,
) -> ParticleVertex {
    let seed = particle.personality.wrapping_mul(0x9e37_79b9)
        ^ particle.create_timestamp.wrapping_mul(0x85eb_ca6b);
    let age = particle.lifetime.saturating_sub(particle.lifetime_left);
    ParticleVertex {
        position: [
            particle.position.x,
            particle.position.y,
            particle.position.z,
        ],
        size: [particle.size, particle.size],
        color: [particle.color[0], particle.color[1], particle.color[2], 1.0],
        // 65536 is an exact power of two, so multiplying by its reciprocal matches `/ 65536.` bit-for-bit.
        uv_rect: [
            (seed & 65535) as f32 * (1.0 / 65536.0),
            (seed >> 16) as f32 * (1.0 / 65536.0),
            motion * age as f32 / particle.lifetime.max(1) as f32,
            density,
        ],
        rotation: particle.angle_z,
        alpha: particle.alpha,
        billboard,
        contact_plane: [0., 0., 0., 1.],
        ceiling_plane: [0., 0., 0., 1.],
    }
}

#[inline]
fn build_streak_segment_vertex(
    from: &Particle,
    to: &Particle,
    billboard: f32,
    index: usize,
    ribbon: bool,
    ribbon_additive: bool,
) -> ParticleVertex {
    let delta = to.position - from.position;
    let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z)
        .sqrt()
        .max(0.001);
    let midpoint = from.position + delta * 0.5;
    let uv_rect = if ribbon {
        // The ribbon vertex shader needs the actual 3D segment, including
        // altitude. Classic and mod fallback restore the full atlas rect.
        [delta.x, delta.y, delta.z, from.size.max(0.001)]
    } else {
        [0.0, 0.0, 1.0, 1.0]
    };
    let contact_plane = if ribbon_additive {
        // A luminous ribbon has no ground plane. Carry the previous
        // endpoint RGB in xyz so color is continuous across joints;
        // w is reserved for the hot-trail exposure multiplier.
        let start = if index > 1 { from.color } else { [0.; 3] };
        [start[0], start[1], start[2], 1.]
    } else {
        [0., 0., 0., 1.]
    };
    let (color, alpha) = if index == 0 {
        // C++ zeros RGBA[0] to kill the trailing scissor edge.
        ([0.0, 0.0, 0.0, 0.0], 0.0)
    } else {
        ([to.color[0], to.color[1], to.color[2], 1.0], to.alpha)
    };
    ParticleVertex {
        position: [midpoint.x, midpoint.y, midpoint.z],
        size: [length, to.size.max(0.001)],
        color,
        uv_rect,
        rotation: delta.y.atan2(delta.x),
        alpha,
        billboard,
        contact_plane,
        ceiling_plane: [0., 0., 0., 1.],
    }
}

#[inline]
fn sprite_travel_with_view(view: &Mat4, angle: f32, travel: Vec3) -> glam::Vec2 {
    let v = view.transform_vector3(travel).truncate();
    let (s, c) = angle.sin_cos();
    glam::Vec2::new(c * v.x + s * v.y, s * v.x - c * v.y)
}

#[inline]
fn heat_solid_with_view(
    v: &mut ParticleVertex,
    p: &Particle,
    view: &Mat4,
    age: u32,
    rising_only: bool,
) {
    let seed = v.uv_rect[0];
    if seed < 0.68
        || p.resting_normal.is_some()
        || age >= 15
        || (rising_only && p.velocity.z <= 0.)
    {
        return;
    }
    let travel = sprite_travel_with_view(view, v.rotation, p.position - p.last_position);
    let cooling = (1. - age as f32 / (8. + 7. * seed)).max(0.);
    let speed = if rising_only {
        p.velocity.z
    } else {
        p.velocity.length()
    };
    let heat = cooling * (speed * 0.8).min(1.) * travel.length().min(1.);
    if heat > 0. {
        v.uv_rect[2] = travel.y.atan2(travel.x);
        // Alpha above one encodes transient emission. Cold grains still
        // have normal coverage in the legacy untextured-map fallback.
        v.color[3] = 1. + heat;
    }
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
            batches: Vec::with_capacity(systems.len()),
            particles_rendered: 0,
            source_particle_count: 0,
            preparation_time: std::time::Duration::ZERO,
            scatter: Default::default(),
            heat_smudges: Vec::new(),
            gas: None,
            bursts: Vec::new(),
            fields: Vec::new(),
            nodes: Vec::new(),
        };
        for system in systems {
            let info = system.info();
            if matches!(
                info.particle_type,
                ParticleType::Invalid | ParticleType::Drawable
            ) {
                continue;
            }
            let particles = system.particles();
            if particles.is_empty() {
                continue;
            }
            if particle_type_name_is_smud(&info.particle_type_name) {
                if use_heat {
                    let (front, back) = particles.as_slices();
                    let mut remaining = front.len() + back.len();
                    for slice in [front, back] {
                        for particle in slice {
                            remaining -= 1;
                            if !particle.is_draw_alive() {
                                continue;
                            }
                            // Preserve two source draws even for an invisible-size
                            // smudge; collection filters after authored generation.
                            let offset = [random(-0.06, 0.06), random(-0.03, 0.03)];
                            if particle.size > 0. && particle.alpha > 0. {
                                if frame.heat_smudges.len() == frame.heat_smudges.capacity() {
                                    frame.heat_smudges.reserve(1 + remaining);
                                }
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
            batches: Vec::with_capacity(systems.len()),
            particles_rendered: 0,
            source_particle_count: 0,
            preparation_time: std::time::Duration::ZERO,
            scatter: Default::default(),
            heat_smudges: Vec::new(),
            gas: None,
            bursts: Vec::new(),
            fields: Vec::new(),
            nodes: Vec::new(),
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
        if particle_type_name_is_smud(&info.particle_type_name) {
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
        let particles = system.particles();
        if particles.is_empty()
            || matches!(
                info.particle_type,
                ParticleType::Invalid | ParticleType::Drawable | ParticleType::Smudge
            )
        {
            return;
        }
        let (front, back) = particles.as_slices();
        let billboard_bool = !info.is_ground_aligned;
        let billboard = if billboard_bool { 1.0 } else { 0.0 };

        let (class, mut vertices) = if info.particle_type == ParticleType::Streak {
            let mut source_count = 0usize;
            let mut first_pair: Option<(&Particle, &Particle)> = None;
            let mut rest_front: &[Particle] = &[];
            let mut rest_back: &[Particle] = &[];
            if let Some(idx0) = front.iter().position(|p| p.is_draw_alive()) {
                source_count = 1;
                if let Some(rel1) = front[idx0 + 1..].iter().position(|p| p.is_draw_alive()) {
                    let idx1 = idx0 + 1 + rel1;
                    source_count = 2;
                    first_pair = Some((&front[idx0], &front[idx1]));
                    rest_front = &front[idx1 + 1..];
                    rest_back = back;
                } else if let Some(idx1) = back.iter().position(|p| p.is_draw_alive()) {
                    source_count = 2;
                    first_pair = Some((&front[idx0], &back[idx1]));
                    rest_back = &back[idx1 + 1..];
                }
            } else if let Some(idx0) = back.iter().position(|p| p.is_draw_alive()) {
                source_count = 1;
                if let Some(rel1) = back[idx0 + 1..].iter().position(|p| p.is_draw_alive()) {
                    let idx1 = idx0 + 1 + rel1;
                    source_count = 2;
                    first_pair = Some((&back[idx0], &back[idx1]));
                    rest_back = &back[idx1 + 1..];
                }
            }
            let Some((p0, p1)) = first_pair else {
                self.source_particle_count += source_count;
                return;
            };
            let class = shader_selection::classify_sprite(system);
            let ribbon = class.field == FieldShader::Trail;
            let ribbon_additive = ribbon && info.shader_type == ParticleShaderType::Additive;
            let cap = (1 + rest_front.len() + rest_back.len()).min(MAX_PARTICLES_PER_BATCH);
            let mut vertices = Vec::with_capacity(cap);
            vertices.push(build_streak_segment_vertex(
                p0,
                p1,
                billboard,
                0,
                ribbon,
                ribbon_additive,
            ));
            let mut prev = p1;
            let mut index = 1usize;
            for slice in [rest_front, rest_back] {
                for particle in slice {
                    if !particle.is_draw_alive() {
                        continue;
                    }
                    source_count += 1;
                    if vertices.len() < MAX_PARTICLES_PER_BATCH {
                        vertices.push(build_streak_segment_vertex(
                            prev,
                            particle,
                            billboard,
                            index,
                            ribbon,
                            ribbon_additive,
                        ));
                        index += 1;
                    }
                    prev = particle;
                }
            }
            self.particles_rendered += vertices.len();
            self.source_particle_count += source_count;
            (class, vertices)
        } else if info.particle_type == ParticleType::VolumeParticle {
            // One bounded source group expands layer-major, not one complete
            // stack per particle. The 512-source cap does not cap layer instances.
            let mut source_count = 0usize;
            let mut first_size = 0.0f32;
            'count: for slice in [front, back] {
                for particle in slice {
                    if !particle.is_draw_alive() {
                        continue;
                    }
                    if source_count == 0 {
                        first_size = particle.size;
                    }
                    source_count += 1;
                    if source_count >= MAX_PARTICLES_PER_BATCH {
                        break 'count;
                    }
                }
            }
            if source_count == 0 {
                return;
            }
            let class = shader_selection::classify_sprite(system);
            // ParticleSys.h:560 returns a fixed six layers for VOLUME_PARTICLE;
            // the serialized m_volumeParticleDepth is not the render-time selector.
            let depth = OPTIMUM_VOLUME_PARTICLE_DEPTH.min(MAX_VOLUME_PARTICLE_DEPTH) as usize;
            let reciprocal_depth = 0.1 / depth as f32;
            let mut vertices = Vec::with_capacity(source_count * depth);
            let mut rays = Vec::with_capacity(if billboard_bool && depth > 1 {
                source_count
            } else {
                0
            });
            let cam = Vec3::from(camera_position);
            let mut emitted = 0usize;
            // PointGroup::RenderVolumeParticle (pointgr.cpp:1626-1814) renders
            // every source point in a layer before beginning the next layer.
            'layer0: for slice in [front, back] {
                for particle in slice {
                    if !particle.is_draw_alive() {
                        continue;
                    }
                    let mut vertex = build_billboard_vertex(particle, billboard);
                    if billboard_bool {
                        let mut toward_camera = cam - particle.position;
                        // Vector3::Normalize leaves a zero-length vector unchanged.
                        let length_squared = toward_camera.length_squared();
                        if length_squared != 0.0 {
                            toward_camera *= 1.0 / length_squared.sqrt();
                        }
                        // The original dereferences current_size, not current_size[i].
                        let shift = 0.0 * first_size * reciprocal_depth;
                        vertex.position = (particle.position + toward_camera * shift).to_array();
                        if depth > 1 {
                            rays.push((particle.position, toward_camera));
                        }
                    }
                    // The C++ attenuation block is commented out: retain full alpha.
                    vertices.push(vertex);
                    emitted += 1;
                    if emitted >= source_count {
                        break 'layer0;
                    }
                }
            }
            if billboard_bool {
                for layer in 1..depth {
                    let shift = layer as f32 * first_size * reciprocal_depth;
                    for (i, &(base_pos, toward_camera)) in rays.iter().enumerate() {
                        let mut vertex = vertices[i];
                        vertex.position = (base_pos + toward_camera * shift).to_array();
                        vertices.push(vertex);
                    }
                }
            } else {
                for _ in 1..depth {
                    vertices.extend_from_within(0..source_count);
                }
            }
            self.particles_rendered += vertices.len();
            // C++ W3DParticleSys.cpp:328 adds the source `count`, not expanded layers.
            self.source_particle_count += source_count;
            (class, vertices)
        } else {
            let (first, rest_front, rest_back) =
                if let Some(idx) = front.iter().position(|p| p.is_draw_alive()) {
                    (&front[idx], &front[idx + 1..], back)
                } else if let Some(idx) = back.iter().position(|p| p.is_draw_alive()) {
                    (&back[idx], &[][..], &back[idx + 1..])
                } else {
                    return;
                };
            let class = shader_selection::classify_sprite(system);
            let field = class.field;
            let cap = (1 + rest_front.len() + rest_back.len()).min(MAX_PARTICLES_PER_BATCH);
            let mut vertices = Vec::with_capacity(cap);

            if field == FieldShader::Classic {
                let mut count = 1usize;
                vertices.push(build_billboard_vertex(first, billboard));
                for slice in [rest_front, rest_back] {
                    for particle in slice {
                        if !particle.is_draw_alive() {
                            continue;
                        }
                        if vertices.len() < MAX_PARTICLES_PER_BATCH {
                            vertices.push(build_billboard_vertex(particle, billboard));
                        }
                        count += 1;
                    }
                }
                self.particles_rendered += count;
                self.source_particle_count += count;
            } else {
                let template = system.template();
                let is_auto = template.field_shader == FieldShader::Auto;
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
                    density / (1. + 0.055 * particles.len().saturating_sub(1) as f32).sqrt()
                } else {
                    density
                };
                // Weapon exhaust uses the same optical artwork as beacons and jets.
                // Only the enhanced point pipeline interprets a negative phase as
                // motor light. Preserve the original size and tint for texture fallbacks.
                let motor_light = matches!(field, FieldShader::Glow { .. })
                    && info.priority == ParticlePriorityType::WeaponTrail
                    && is_auto
                    && !info.is_ground_aligned
                    && info
                        .particle_type_name
                        .get(..9)
                        .is_some_and(|s| s.eq_ignore_ascii_case("EXLnzFlar"));
                let cooling = if matches!(field, FieldShader::Burst { .. })
                    && info.priority == ParticlePriorityType::WeaponExplosion
                    && is_auto
                {
                    weapon_burst_duration(info.start_size.max)
                } else {
                    f32::INFINITY
                };
                let is_cooling = cooling.is_finite();
                let afterglow = matches!(field, FieldShader::Glow { .. })
                    && is_auto
                    && info.particle_type_name.eq_ignore_ascii_case("EXLnzFlar2.tga")
                    && is_nuke_flare_name(template.name());
                let is_spark_billboard =
                    matches!(field, FieldShader::Spark { .. }) && billboard_bool;
                let grit = class.is_impact_grit;
                let has_fragment = class.fragment.is_some();
                let is_grit_or_fragment = grit || has_fragment;
                let heated = class.heated;

                if !(is_cooling || motor_light || afterglow || is_spark_billboard || is_grit_or_fragment) {
                    vertices.push(build_field_vertex(first, billboard, motion, density));
                    'plain: for slice in [rest_front, rest_back] {
                        for particle in slice {
                            if !particle.is_draw_alive() {
                                continue;
                            }
                            if vertices.len() >= MAX_PARTICLES_PER_BATCH {
                                break 'plain;
                            }
                            vertices.push(build_field_vertex(particle, billboard, motion, density));
                        }
                    }
                } else {
                    let view = if is_spark_billboard || heated {
                        Some(Mat4::from_cols_array_2d(&self.uniforms.view_matrix))
                    } else {
                        None
                    };
                    let apply_modifiers = |particle: &Particle| -> ParticleVertex {
                        let mut vertex = build_field_vertex(particle, billboard, motion, density);
                        let age = particle.lifetime.saturating_sub(particle.lifetime_left);
                        if is_cooling {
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
                        if is_spark_billboard {
                            if let Some(ref view) = view {
                                let local = sprite_travel_with_view(
                                    view,
                                    vertex.rotation,
                                    particle.velocity,
                                );
                                let trail = (local / particle.size.max(0.01)).clamp_length_max(1.);
                                vertex.uv_rect[..2].copy_from_slice(&trail.to_array());
                            }
                        }
                        if is_grit_or_fragment {
                            vertex.uv_rect[1] = particle.fineness();
                            if heated {
                                if let Some(ref view) = view {
                                    heat_solid_with_view(
                                        &mut vertex,
                                        particle,
                                        view,
                                        age,
                                        !has_fragment,
                                    );
                                }
                            }
                            if grit && particle.lifetime > 1 {
                                // The retail MortarDebris alpha ramp ends at 150,
                                // fifty ticks after its entire burst expires. Stagger
                                // the visible tail without changing lifetime or RNG.
                                let remaining = particle.lifetime_left.saturating_sub(1) as f32;
                                let tail = particle.lifetime as f32
                                    * if particle.resting_normal.is_some() {
                                        0.22 + 0.20 * vertex.uv_rect[0]
                                    } else {
                                        0.06 + 0.08 * vertex.uv_rect[0]
                                    };
                                let t = (remaining / tail).min(1.);
                                vertex.uv_rect[3] *= t * t * (3. - 2. * t);
                            }
                            if let Some(n) = particle.resting_normal {
                                // Carry the solver's contact through preparation. A
                                // second bare-heightmap query would lose raised decks.
                                vertex.contact_plane = [n.x, n.y, n.z, 1.];
                            }
                        }
                        vertex
                    };
                    vertices.push(apply_modifiers(first));
                    'mod_loop: for slice in [rest_front, rest_back] {
                        for particle in slice {
                            if !particle.is_draw_alive() {
                                continue;
                            }
                            if vertices.len() >= MAX_PARTICLES_PER_BATCH {
                                break 'mod_loop;
                            }
                            vertices.push(apply_modifiers(particle));
                        }
                    }
                }
                self.particles_rendered += vertices.len();
                self.source_particle_count += vertices.len();
            }
            (class, vertices)
        };

        // C++ skips texture lookup and draw submission for an empty system.
        if !vertices.is_empty() {
            let template = system.template();
            let is_auto = template.field_shader == FieldShader::Auto;
            let field = class.field;
            let texture_name = if info.particle_type_name.is_empty() {
                "default".to_string()
            } else {
                info.particle_type_name.clone()
            };
            // `W3DParticleSystemManager::doParticles` renders every live system
            // immediately in `m_allParticleSystemList` order.  Keep a separate
            // submission even when adjacent systems share a texture/shader.
            let impact = if nuclear::authored_cloud(template.name()) {
                Some(Impact::AuthoredNuclear(system.position().truncate()))
            } else if matches!(field, FieldShader::Burst { .. }) && is_auto {
                let structure = template
                    .name()
                    .get(..9)
                    .is_some_and(|s| s.eq_ignore_ascii_case("Structure"));
                Some(Impact::Burst { structure })
            } else if let Some(material) = class.fragment {
                let size = info.start_size;
                let max_size = size.max.max(size.min);
                let origin = system.position();
                let burst_age = if class.heated {
                    particles
                        .front()
                        .map(|p| p.lifetime.saturating_sub(p.lifetime_left))
                } else {
                    None
                };
                let energy = impact::burst_energy(info);
                Some(Impact::Fragment {
                    max_size,
                    material,
                    origin,
                    burst_age,
                    energy,
                })
            } else if class.is_impact_grit && is_auto {
                let origin = system.position();
                let burst_age = if class.heated {
                    particles
                        .front()
                        .map(|p| p.lifetime.saturating_sub(p.lifetime_left))
                } else {
                    None
                };
                let energy = impact::burst_energy(info);
                Some(Impact::Grains {
                    origin,
                    burst_age,
                    energy,
                })
            } else if class.is_impact_dust {
                impact::ImpactDust::observe(system).map(Impact::Dust)
            } else {
                None
            };
            self.nodes.extend(sky_beam::Node::of(system));
            // A flattened bench or lamp post stirs up dust its own size, not a
            // cloud as wide as the house behind it.
            if template.name().eq_ignore_ascii_case("PuffLarge") {
                for v in &mut vertices {
                    v.size = v.size.map(|s| s * 0.4);
                    v.alpha *= 0.6;
                }
            }
            self.batches.push(PreparedParticleBatch {
                heat: HeatSource::from_system(system),
                plume_base: matches!(field, FieldShader::Plume { .. })
                    .then(|| PlumeBase::Emitter(system.position().z)),
                burst: burst::replaces(system),
                exhaust: wake::is_exhaust(system).then(|| system.position()),
                taint: field::Field::of(system),
                emits_heat: matches!(template.artwork_shader, FieldShader::Combustion { .. }),
                impact,
                shader_type: info.shader_type,
                field,
                verify_artwork: field != FieldShader::Classic && is_auto,
                texture_name,
                vertices,
            });
        }
    }
}
