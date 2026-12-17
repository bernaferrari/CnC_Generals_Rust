use super::*;
use crate::terrain::terrain_visual::SurfaceAirflow;

/// Trace a displacement at half-cell intervals, then refine the first bank.
/// Distances are measured from pickup so advancing the clock does not move the
/// sample lattice. The receiver chooses whether to follow the floor or stay aloft.
fn trace_drift(
    origin: glam::Vec2,
    ground: f32,
    drift: glam::Vec2,
    advance: impl Fn(glam::Vec2, f32, f32) -> Option<f32>,
) -> (glam::Vec2, f32, f32) {
    const STEP: f32 = game_engine::map_object::MAP_XY_FACTOR * 0.5;
    let distance = drift.length();
    if distance <= f32::EPSILON || !distance.is_finite() {
        return (origin, ground, 1.);
    }
    let direction = drift / distance;
    let mut traveled = 0.;
    let mut floor = ground;
    // The largest 58-unit disc in full wind travels under 74 units.
    // Bound malformed inputs too, without jumping past unchecked cells.
    for _ in 0..16 {
        if traveled >= distance {
            return (origin + drift, floor, 1.);
        }
        let end = (traveled + STEP).min(distance);
        let next = origin + direction * end;
        if let Some(h) = advance(next, floor, end - traveled) {
            traveled = end;
            floor = h;
            continue;
        }
        let (mut lo, mut hi, mut edge) = (traveled, end, floor);
        for _ in 0..3 {
            let mid = (lo + hi) * 0.5;
            if let Some(h) = advance(origin + direction * mid, floor, mid - traveled) {
                lo = mid;
                edge = h;
            } else {
                hi = mid;
            }
        }
        let remaining = 1. / (1. + (distance - lo) / STEP);
        return (origin + direction * lo, edge, remaining);
    }
    (
        origin + direction * traveled,
        floor,
        if traveled >= distance { 1. } else { 0. },
    )
}

impl ParticleRenderFrame {
    /// Test the vertical column at the puff's current footprint. A puff
    /// drifting out from under a finite deck can rise again at the edge.
    pub fn shelter_plumes(
        &mut self,
        crossing: impl Fn(Vec3, Vec3) -> Option<crate::effects::particle_manager::DeckHit>,
    ) {
        if self.uniforms.source_z_up == 0 {
            return;
        }
        for batch in &mut self.batches {
            let Some(base) = batch.plume_base else { continue };
            if !matches!(batch.field, FieldShader::Plume { .. }) {
                continue;
            }
            for v in &mut batch.vertices {
                if v.billboard < 0.5 { continue; }
                let center = Vec3::from(v.position);
                // Include the spread and lift that the vertex shader adds.
                let reach = v.size[0].max(v.size[1]) * 1.5;
                if center.z + reach <= base { continue; }
                let Some(hit) = crossing(center.with_z(base), center + Vec3::Z * reach) else {
                    continue;
                };
                if hit.normal.z >= -0.1 { continue; }
                let gap = (hit.point.z - base).max(0.);
                let band = (v.size[1] * 0.18).clamp(0.4, 12.).min(gap * 0.35).max(0.01);
                v.position[2] = center.z.min(hit.point.z - band);
                let gradient = hit.normal / band;
                v.ceiling_plane = gradient.extend(gradient.dot(Vec3::from(v.position) - hit.point)).to_array();
            }
        }
    }

    /// Offset the disposable render sample, never the emitter or simulation.
    /// Legacy particles are Z-up, while visible disturbance sources are Y-up.
    pub fn apply_airflow(&mut self, air: &SurfaceAirflow, clear: impl Fn(glam::Vec3, glam::Vec3) -> bool) {
        if !air.is_still() {
            self.apply_environment(air, clear, |_| None);
        }
    }

    /// Sample heat at the advected footprint so wind can carry a plume
    /// away from its source. The caller owns exposure to the ground.
    pub fn apply_environment(
        &mut self,
        air: &SurfaceAirflow,
        clear: impl Fn(Vec3, Vec3) -> bool,
        thermal: impl Fn(Vec3) -> Option<generals_sim::environment::EnvSample>,
    ) {
        use glam::Vec2;
        if self.uniforms.source_z_up == 0 {
            return;
        }
        for batch in &mut self.batches {
            let response = match batch.field {
                FieldShader::Flame { .. } => 0.08,
                FieldShader::Combustion { .. } => 0.25,
                FieldShader::Mist { .. } => 0.65,
                FieldShader::Spark { .. } => 0.38,
                FieldShader::Spray { .. } => 0.42,
                FieldShader::Plume { .. } => 0.85,
                // Rolling dust and solid grains keep their inertia under the
                // breeze, but they still catch the light of a nearby fire.
                FieldShader::DustFront { .. } | FieldShader::Grit { .. }
                | FieldShader::Foam { .. } => 0.,
                _ => continue,
            };
            // Sediment has a second phase after the initial column falls.
            // Keep advecting the cooled fines through that entire interval.
            let end_age = if batch.soil_cloud() { 2. } else { 1. };
            for v in &mut batch.vertices {
                let age = v.uv_rect[2].clamp(0., end_age);
                if age == 0. || v.billboard <= 0.5 {
                    continue;
                }
                let [x, y, height] = v.position;
                let origin = Vec2::new(x, y);
                // Inert grit and dust still scatter light. Skip their airflow
                // queries and wall sweeps entirely.
                let (end, downwash) = if response > 0. {
                    let flow = air.sample_exposed(origin, height, |source| {
                        use glam::Vec3Swizzles;
                        clear(source.xzy(), origin.extend(height))
                    });
                    let drift = flow.lateral * (response * age * v.size[0].min(38.));
                    let (end, _, _) = trace_drift(origin, height, drift, |p, z, _| {
                        clear(origin.extend(z), p.extend(z)).then_some(z)
                    });
                    v.position = [end.x, end.y, height];
                    (end, flow.downwash)
                } else {
                    (origin, 0.)
                };
                let is_plume = matches!(batch.field, FieldShader::Plume { .. });
                // Fire light reaches every non-emissive airborne particle,
                // weighted by how pale and large its scattering surface is:
                // smoke most of all, then dust fronts, mist, spray and small
                // mineral grains. Emissive material is its own light source,
                // so adding fire light would only wash out the burn.
                // Mist is ground-hugging in everything retail authors, so it
                // never reaches this billboarded airborne path at all.
                let scatter = match batch.field {
                    FieldShader::Plume { .. } => 1.,
                    FieldShader::DustFront { .. } => 0.9,
                    FieldShader::Spray { .. } => 0.6,
                    FieldShader::Grit { .. } => 0.55,
                    FieldShader::Foam { .. } => 0.4,
                    _ => 0.,
                };
                if scatter == 0. {
                    continue;
                }
                // One vertical displacement. Rising hot air opposes local
                // downwash before the deck/solid sweep, never after it.
                let warm = thermal(end.extend(height));
                if let Some(sample) = warm.as_ref() {
                    let glow = sample.glow();
                    for (channel, light) in v.color[..3].iter_mut().zip(glow) {
                        *channel += (1. - *channel).max(0.) * 0.22 * light * scatter;
                    }
                }
                if !is_plume {
                    continue;
                }
                let rise = warm.as_ref().map_or(0., |s| {
                    (s.buoyancy() * 0.42 * age.min(1.)).min(v.size[1].abs() * 0.55)
                });
                let mix = downwash * (age * 3.).min(1.);
                let drop = v.size[1].min(38.) * 0.30 * mix;
                let start = end.extend(height);
                let target = start + Vec3::Z * (rise - drop);
                if target != start && clear(start, target) {
                    v.position[2] = target.z;
                }
                if mix > 0. {
                    // Spread along the receiving surface even when a bank
                    // arrests the descent. Thin the puff as its area grows.
                    let scale = [1. + 0.64 * mix, 1. - 0.20 * mix];
                    v.size[0] *= scale[0];
                    v.size[1] *= scale[1];
                    v.alpha /= scale[0] * scale[1] * (1. + 0.45 * mix);
                }
            }
        }
    }

    /// Evaluate a staggered stream of low puffs from the frozen simulation
    /// clock. Probe each pickup point separately so a coastline can split
    /// one rotor disc between spray and dry dust.
    pub fn lift_surface_particles(
        &mut self,
        mirror: Option<&mut Self>,
        air: &SurfaceAirflow,
        clear: impl Fn(Vec3, Vec3) -> bool,
        sample: impl Fn(Vec3) -> Option<(f32, RotorSurface)>,
    ) {
        use glam::Vec2;
        if self.uniforms.source_z_up == 0 {
            return;
        }
        let mut vertices = Vec::new();
        for ([x, altitude, y, radius], cohort_age, birth) in air.dust_sources() {
            let center = Vec2::new(x, y);
            // Six puffs for each of three deposits retain the 18-sprite budget.
            // Phase depends on the deposit, never on the camera or draw count.
            let phase = (birth % 1024) as f32 * 0.381966 + x * 0.027 + y * 0.043;
            for lane in 0..6u32 {
                let seed = (lane as f32 * 0.618034 + phase).rem_euclid(1.);
                let age = ((cohort_age - seed * 0.12) / (1. - seed * 0.12)).max(0.);
                let ray = Vec2::from_angle(seed * std::f32::consts::TAU);
                let origin = center + ray * (radius * (0.21 + 0.06 * (lane % 4) as f32));
                // Follow the column down from the rotor. Never sample through
                // a deck, including along the outward path of an older puff.
                let below = |p: Vec2| sample(p.extend(altitude));
                let Some((ground, surface)) = below(origin) else {
                    continue;
                };
                let (tint, load) = match surface {
                    RotorSurface::Water => ([0.76, 0.90, 0.96], 0.38),
                    RotorSurface::Ground(kind) => {
                        let soil = impact::Soil::at(kind);
                        if soil.pickup == 0. { continue; }
                        (soil.tint, soil.pickup)
                    }
                };
                let spray = surface == RotorSurface::Water;
                // Same vertical reach as the positive wakes in water_swell.
                let gap = altitude - ground;
                let pressure = SurfaceAirflow::clearance(gap, radius);
                let pickup = origin.extend(ground + 0.05);
                if pressure <= 0. || !clear(center.extend(altitude), pickup) {
                    continue;
                }
                let travel = age * (2. - age);
                let drift =
                    radius * (ray * (travel * 0.72 * pressure.sqrt()) + air.wind * age * 0.55);
                let (pos, floor, remaining) =
                    trace_drift(origin, ground, drift, |p, floor, step| {
                        let (h, next) = below(p)?;
                        // Spray can drift over a low bank. Sediment settles
                        // at the waterline instead of skimming across it.
                        if !spray && next == RotorSurface::Water { return None; }
                        // Flat probes can still straddle a cliff.
                        ((h - floor).abs() <= step + 0.01
                            && clear(pickup, p.extend(h + 0.05))).then_some(h)
                    });
                let width = radius * (0.29 + 0.57 * travel);
                let lift = radius * pressure * (0.035 + 0.32 * age * (1. - age));
                // Droplets spread in a low sheet and fall out sooner than dust.
                let (lift, aspect, opacity) = if spray {
                    (lift * (1. - 0.8 * age), 0.34, (1. - age * age) * pressure.sqrt())
                } else {
                    (lift, 0.51, 1.)
                };
                vertices.push(ParticleVertex {
                    position: [pos.x, pos.y, floor + lift],
                    size: [width, width * aspect],
                    color: [tint[0], tint[1], tint[2], 1.],
                    uv_rect: [seed, lane as f32 / 6., age, 1.],
                    alpha: load * opacity * pressure * remaining * 4. * age * (1. - age),
                    billboard: 1.,
                    ..Default::default()
                });
            }
        }
        if vertices.is_empty() {
            return;
        }
        let dust = PreparedParticleBatch {
            heat: None,
            impact: None,
            plume_base: None,
            emits_heat: false,
            shader_type: ParticleShaderType::Alpha,
            field: FieldShader::Plume {
                motion: 1.,
                density: 1.,
            },
            verify_artwork: false,
            texture_name: "EXSmokePuff.tga".into(),
            vertices,
        };
        // Both cameras see the same world-space particles. Only query the
        // terrain once and leave each camera's uniforms and clipping intact.
        if let Some(reflection) = mirror.filter(|frame| frame.uniforms.source_z_up != 0) {
            reflection.particles_rendered += dust.vertices.len();
            reflection.batches.push(dust.clone());
        }
        self.particles_rendered += dust.vertices.len();
        self.batches.push(dust);
    }
}
