use super::super::gas_volume::{GasBody, VAPOUR};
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

/// Lateral clearance result for a finite-width puff drifting past obstacles.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PuffClearance {
    position: glam::Vec2,
    alpha_scale: f32,
    width_scale: f32,
}

/// Probe lateral extents (`±0.5 r`, `±r`) perpendicular to `direction` around
/// `end` so wide smoke puffs wrap cleanly around building corners instead of
/// intersecting walls once only their center clears.
///
/// Every probe starts at `origin.extend(height)` to preserve the caller's ray
/// origin invariant. Returns `end` untouched when `radius <= 0` or unobstructed.
fn resolve_puff_clearance(
    origin: glam::Vec2,
    end: glam::Vec2,
    direction: glam::Vec2,
    height: f32,
    radius: f32,
    clear: &impl Fn(Vec3, Vec3) -> bool,
) -> PuffClearance {
    let unchanged = PuffClearance {
        position: end,
        alpha_scale: 1.,
        width_scale: 1.,
    };
    if !radius.is_finite()
        || radius <= 0.
        || !end.is_finite()
        || !origin.is_finite()
        || !height.is_finite()
    {
        return unchanged;
    }
    let dir_len = direction.length();
    if !dir_len.is_finite() || dir_len <= f32::EPSILON {
        return unchanged;
    }
    let perp = (direction / dir_len).perp();
    let start = origin.extend(height);
    let side_clear = |base: glam::Vec2, sign: f32, span: f32| {
        if span <= f32::EPSILON {
            return true;
        }
        clear(start, (base + perp * (sign * 0.5 * span)).extend(height))
            && clear(start, (base + perp * (sign * span)).extend(height))
    };

    let pos_clear = side_clear(end, 1., radius);
    let neg_clear = side_clear(end, -1., radius);
    if pos_clear && neg_clear {
        return unchanged;
    }

    // One lateral edge clips a corner/wall while the opposite side is open:
    // find the minimal outward wrap offset along the clear side and verify the
    // shifted center and far edge still stay unobstructed.
    if pos_clear != neg_clear {
        let blocked_sign = if pos_clear { -1. } else { 1. };
        let clear_sign = -blocked_sign;
        let near_clear = |shift: f32| {
            let shifted = end + perp * (clear_sign * shift);
            side_clear(shifted, blocked_sign, radius)
        };
        if near_clear(radius) {
            let mut lo = 0.;
            let mut hi = radius;
            for _ in 0..5 {
                let mid = (lo + hi) * 0.5;
                if near_clear(mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            let shifted = end + perp * (clear_sign * hi);
            let shifted_ok = clear(start, shifted.extend(height))
                && side_clear(shifted, clear_sign, radius);
            if shifted_ok {
                return PuffClearance {
                    position: shifted,
                    alpha_scale: 1.,
                    width_scale: 1.,
                };
            }
        }
    }

    // Narrow corridor (both sides clipped) or deflecting would hit the far wall:
    // keep the centerline and shrink/soften to the clear symmetric half-width.
    let both_clear = |span: f32| side_clear(end, 1., span) && side_clear(end, -1., span);
    let mut lo = 0.;
    let mut hi = radius;
    for _ in 0..5 {
        let mid = (lo + hi) * 0.5;
        if both_clear(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let ratio = (lo / radius).clamp(0., 1.);
    PuffClearance {
        position: end,
        alpha_scale: ratio,
        width_scale: ratio.max(0.15),
    }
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
            let Some(origin) = &batch.plume_base else { continue };
            for (i, v) in batch.vertices.iter_mut().enumerate() {
                if v.billboard < 0.5 { continue; }
                let base = match origin {
                    PlumeBase::Emitter(z) => *z,
                    PlumeBase::Surface(floors) => floors[i],
                };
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
                FieldShader::Radiance { .. } => 0.30,
                FieldShader::Point { .. } if batch.plume_base.is_some() => 0.85,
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
                let suspended = matches!(batch.field, FieldShader::Mist { .. } | FieldShader::Radiance { .. });
                if age == 0. || (v.billboard <= 0.5 && !suspended) {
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
                    // Radiation and chemical art follows its near-surface
                    // aerosol only within the footprint of the authored field.
                    let travel = if suspended {
                        v.size[0].min(38.) * 0.22
                    } else {
                        v.size[0].min(38.)
                    };
                    let drift = flow.lateral * (response * age * travel);
                    let (end, _, _) = trace_drift(origin, height, drift, |p, z, _| {
                        clear(origin.extend(z), p.extend(z)).then_some(z)
                    });
                    let radius = if v.size[0].is_finite() {
                        (v.size[0] * 0.5).max(0.)
                    } else {
                        0.
                    };
                    let clearance =
                        resolve_puff_clearance(origin, end, drift, height, radius, &clear);
                    v.position = [clearance.position.x, clearance.position.y, height];
                    if clearance.width_scale < 1. {
                        v.size[0] *= clearance.width_scale;
                        v.size[1] *= clearance.width_scale;
                    }
                    if clearance.alpha_scale < 1. {
                        v.alpha *= clearance.alpha_scale;
                    }
                    (clearance.position, flow.downwash)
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
                    FieldShader::Mist { .. } | FieldShader::Radiance { .. } => 0.6,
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
                    let gust = (sample.wind_impulse * (age * 0.28 * scatter))
                        .clamp_length_max(v.size[0].abs() * 0.45);
                    let pushed = (end + gust).extend(height);
                    if gust != Vec2::ZERO && clear(end.extend(height), pushed) {
                        v.position = pushed.to_array();
                    }
                    if suspended || is_plume {
                        let water = sample.wetness.clamp(0., 1.);
                        v.alpha *= 1. - 0.28 * water * age.min(1.);
                        for c in &mut v.color[..3] {
                            *c += (0.83 - *c) * water * 0.18;
                        }
                    }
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
                let start = Vec3::from_array(v.position);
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

    /// The volumetric clouds live in the same air as the sprites: rotor wash
    /// and jet wakes part them and press them down. The breeze is already in
    /// how they were made, and explosions act in `gas_blow`. `air` is Y-up.
    pub fn stir_gas(&mut self, air: &SurfaceAirflow) {
        let Some(gas) = self.gas.as_mut() else { return };
        // What each rotor drives out from under it: how much, and its colour.
        let rotors: Vec<_> = air.rotors().collect();
        let mut driven = vec![(0f32, Vec3::ZERO, 0f32, 0f32); rotors.len()];
        for b in &mut gas.bodies {
            let at = Vec3::from(b.center);
            let flow = air.sample_exposed(at.truncate(), at.z, |_| true);
            // Flames hold on to what feeds them. Cold smoke just goes.
            let loose = 1. - 0.7 * b.heat.clamp(0., 1.);
            let size = (b.radius + b.ring).min(40.);
            let push = (flow.lateral - air.wind) * (loose * (14. + 1.1 * size));
            let down = flow.downwash * loose;
            if push.length_squared() < 0.04 && down < 0.02 { continue; }
            if let Some(i) = (0..rotors.len()).min_by(|&i, &j| {
                let far = |k: usize| rotors[k].0.truncate().distance_squared(at.truncate());
                far(i).total_cmp(&far(j))
            }) {
                // Only what is thrown against the ground curls up again.
                let low = f32::from(at.z < rotors[i].0.z - 1.3 * rotors[i].1);
                let load = low * down * b.density * b.height * (1. - b.heat.min(1.));
                let d = &mut driven[i];
                *d = (d.0 + load, d.1 + Vec3::from(b.tint) * load, d.2 + (at.z - 0.5 * b.height) * load, d.3 + load * f32::from(b.is_vapour()));
            }
            b.center[0] += push.x;
            b.center[1] += push.y;
            b.center[2] -= down * 0.35 * b.height.min(24.);
            // Spread along the ground, and thinner for it.
            let (wide, flat) = (1. + 0.7 * down, 1. - 0.45 * down);
            b.radius *= wide;
            b.height *= flat;
            b.density /= wide * wide * flat * (1. + 2.6 * down);
            if !b.is_vapour() { b.torn = (b.torn + 0.35 * down).min(0.95); }
        }
        // It comes up again around the disc, in a roll that turns over itself.
        for ((at, radius), (load, tint, floor, vapour)) in rotors.into_iter().zip(driven) {
            if load < 0.03 { continue; }
            let (thick, much) = (0.24 * radius, 1. - (-1.2 * load).exp());
            gas.bodies.push(GasBody {
                ring: 1.12 * radius,
                density: 1.5 * much / (2. * thick),
                tint: (tint / load).to_array(),
                torn: if vapour > 0.5 * load { VAPOUR } else { 0.7 },
                roll: -2.2 * gas.light.time,
                ..GasBody::ball(at.with_z(floor / load + 0.75 * thick), thick, thick)
            });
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
            burst: false, exhaust: None, taint: None,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn smoke_frame(pos: [f32; 3], size: [f32; 2], age: f32) -> ParticleRenderFrame {
        let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&smoke],
            &ParticleUniforms {
                source_z_up: 1,
                ..Default::default()
            },
            false,
            &mut |_, _| panic!("unexpected RNG"),
        );
        let v = &mut frame.batches[0].vertices[0];
        v.position = pos;
        v.size = size;
        v.uv_rect[2] = age;
        v.alpha = 0.8;
        frame
    }

    #[test]
    fn wide_puff_deflects_around_building_corner_without_wall_overlap() {
        let mut air = SurfaceAirflow::default();
        air.wind = glam::Vec2::X;
        // Building occupies x in [12, 40], y in [10, 40].
        let wall = |p: Vec3| (12.0..=40.0).contains(&p.x) && (10.0..=40.0).contains(&p.y);
        let mut frame = smoke_frame([0., 5., 7.], [24., 24.], 0.9);
        frame.apply_airflow(&air, |_from, to| !wall(to));
        let v = frame.batches[0].vertices[0];
        let half_w = v.size[0] * 0.5;
        assert!(v.position[0] > 12., "puff still advances past corner: {v:?}");
        assert!(
            v.position[1] + half_w < 10.,
            "wide puff near edge must clear building wall y=10: center_y={} half_w={half_w}",
            v.position[1]
        );
        assert_eq!(v.alpha, 0.8, "unconstrained wrap keeps full opacity");
        assert_eq!(v.size, [24., 24.], "unconstrained wrap keeps puff width");
    }

    #[test]
    fn open_space_puffs_drift_identically_and_zero_radius_skips_probes() {
        let mut air = SurfaceAirflow::default();
        air.wind = glam::Vec2::X;

        let mut open = smoke_frame([0., 5., 7.], [24., 24.], 0.9);
        open.apply_airflow(&air, |_, _| true);
        let v = open.batches[0].vertices[0];
        let expected_dx = 0.85 * 0.9 * 24.;
        assert!((v.position[0] - expected_dx).abs() < 1.0e-5);
        assert_eq!(v.position[1], 5.);
        assert_eq!(v.position[2], 7.);
        assert_eq!(v.size, [24., 24.]);
        assert_eq!(v.alpha, 0.8);

        let probes = std::cell::Cell::new(0usize);
        let res = resolve_puff_clearance(
            glam::Vec2::ZERO,
            glam::Vec2::new(10., 0.),
            glam::Vec2::X,
            7.,
            0.,
            &|_, _| {
                probes.set(probes.get() + 1);
                false
            },
        );
        assert_eq!(probes.get(), 0, "zero radius skips lateral clear probes");
        assert_eq!(res.position, glam::Vec2::new(10., 0.));
        assert_eq!(res.alpha_scale, 1.);
        assert_eq!(res.width_scale, 1.);
    }

    #[test]
    fn puff_inside_wide_wall_or_narrow_corridor_stays_finite_and_bounded() {
        let mut air = SurfaceAirflow::default();
        air.wind = glam::Vec2::X;

        // Center already buried inside a wide solid wall: never NaNs, clamps safely.
        let mut buried = smoke_frame([20., 20., 7.], [24., 24.], 0.9);
        buried.apply_airflow(&air, |_, _| false);
        let bv = buried.batches[0].vertices[0];
        assert!(bv.position.iter().all(|c| c.is_finite()));
        assert!(bv.size.iter().all(|c| c.is_finite() && *c > 0.));
        assert!(bv.alpha.is_finite() && bv.alpha == 0.);
        assert_eq!(bv.position, [20., 20., 7.]);

        // Narrow corridor between y=0 and y=10 (width 10 < puff width 24).
        let mut corridor = smoke_frame([0., 5., 7.], [24., 24.], 0.9);
        corridor.apply_airflow(&air, |_, to| to.y > 0. && to.y < 10.);
        let cv = corridor.batches[0].vertices[0];
        assert!(cv.position.iter().all(|c| c.is_finite()));
        assert_eq!(cv.position[1], 5., "stays centered in symmetric corridor");
        let half_w = cv.size[0] * 0.5;
        assert!(cv.position[1] + half_w < 10. && cv.position[1] - half_w > 0.);
        assert!(cv.alpha > 0. && cv.alpha < 0.8);
    }
}
