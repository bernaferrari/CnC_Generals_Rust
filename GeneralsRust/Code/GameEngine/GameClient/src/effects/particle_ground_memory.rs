//! Enhanced particle response to the shared ground memory and the weather.
//!
//! The renderer's own dust tables say what a surface throws when it is dry
//! and undisturbed. The presentation `EnvironmentField` remembers what the
//! battle did to that surface since, so the same blast throws a thin
//! skirt of clumps on soaked ground and a heavy curtain on dry, churned
//! sand. Rain scavenges airborne dust and smoke, and a collapsing structure
//! leaves a low cloud that spreads, drifts and settles over several seconds.
//!
//! Only the Enhanced particle path calls into this module. It changes
//! disposable render vertices, never emitters, the simulation or saves.
use super::*;
use generals_sim::environment::EnvSample;
use glam::Vec2;

/// Seconds a collapse cloud stays visible after the structure starts to sink.
pub const COLLAPSE_DUST_SECONDS: f32 = 9.;

/// A structure footprint collapsing into its own dust (Z-up ground point).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollapseDust {
    pub center: Vec2,
    pub ground: f32,
    pub radius: f32,
    /// Seconds since the structure began to sink.
    pub age: f32,
    /// Stable per-structure phase so neighbouring clouds do not march in step.
    pub seed: u32,
    /// StructureCollapseUpdate building height: the sink depth at which the
    /// last floor is crushed. Zero for sources that never vented (older saves).
    pub height: f32,
    /// Monotonic sink depth so far. Floor bands ride the sinking structure
    /// down and are crushed as the depth reaches their storey, so venting is
    /// a depth progression and survives a mid-collapse save/load unchanged.
    pub depth: f32,
    /// Ground direction of the broken side the building falls toward; zero
    /// for an intact shell. Dust pours out of the opening and less leaks
    /// through the standing walls.
    pub opening: Vec2,
}

/// How much more or less dust this ground gives than the dry, settled
/// surface the authored effects assume. Hard ground with no fines keeps
/// the authored load.
fn dust_scale(s: &EnvSample) -> f32 {
    if s.material.props().dust_yield <= 0. {
        return 1.;
    }
    s.dust_release().clamp(0.2, 1.75)
}

/// Opacity left after rain has washed the air for a fraction `age` of the
/// authored lifetime: heavy rain ends a puff at 40% of its life.
fn washout(rain: f32, age: f32) -> f32 {
    if rain <= 0. {
        return 1.;
    }
    let age = age.clamp(0., 1.);
    let end = 1. / (1. + 1.5 * rain.min(1.));
    ((1. - age / end).max(0.) / (1. - age).max(1.0e-3)).min(1.)
}

/// Dust escaping through openings. While the structure sinks, its interior
/// air is expelled through the storeys still above ground: each band rides
/// its floor down, strengthens as the sink deepens, and is crushed out as
/// the depth reaches its storey. Low bands die first, so the venting front
/// climbs the structure exactly as fast as the collapse consumes it.
pub fn collapse_jets(
    source: &CollapseDust,
    ground: &EnvSample,
    t: f32,
    rain: f32,
) -> Vec<ParticleVertex> {
    if !(source.height > 0.) || !(source.depth > 0.) || source.depth >= source.height {
        return Vec::new();
    }
    let mut vertices = Vec::new();
    let bands = ((source.height / 4.5).round() as u32).clamp(3, 10);
    let points = ((source.radius / 3.5).round() as u32).clamp(6, 12);
    let phase = (source.seed % 1024) as f32 * 0.381966;
    // Interior pressure builds as the fall accelerates; the first
    // third of the sink reaches full venting.
    let pressure = (source.depth / (0.35 * source.height)).min(1.);
    let jet_load = 0.55 * dust_scale(ground) * (1. - 0.6 * rain) * washout(rain, t);
    // Powdered interior material reads pale against the falling structure,
    // unlike the soil-tinted ground skirt.
    let jet_tint = Vec3::new(0.74, 0.72, 0.68).lerp(Vec3::from(ground.material.props().albedo), 0.2);
    for band in 1..bands {
        let storey = source.height * band as f32 / bands as f32;
        let clearance = storey - source.depth;
        if clearance <= 0. {
            continue;
        }
        // The floor reads as crushed across the last stretch
        // before the ground plane swallows it.
        let crush = (clearance / 1.8).min(1.);
        let floor_z = source.ground + clearance;
        for point in 0..points {
            let seed = ((point * bands + band) as f32 * 0.618034 + phase).rem_euclid(1.);
            let ray = Vec2::from_angle(
                (point as f32 + seed * 0.4) * std::f32::consts::TAU / points as f32,
            );
            // Expelled dust keeps the height it was vented at and
            // billows outward a bounded distance as it disperses.
            let open = ray.dot(source.opening);
            let outward = source.radius
                * (0.12 + 0.5 * (1. - (-2.2 * source.age).exp()) * (0.7 + 0.6 * seed))
                * (1. + 0.6 * open.max(0.));
            let drift = ground.effective_wind() * (source.age * 0.3);
            let at = source.center + ray * (source.radius * 0.92 + outward) + drift;
            let lift = source.radius * 0.06 * (1. - (-1.5 * source.age).exp());
            let flutter =
                0.75 + 0.25 * (source.age * (5. + 3. * seed) + seed * 19.).sin();
            let width = source.radius
                * (0.32 + 0.42 * (1. - (-2. * source.age).exp()))
                * (0.75 + 0.5 * seed);
            let shade = jet_tint * (0.95 + 0.25 * seed);
            vertices.push(ParticleVertex {
                position: [at.x, at.y, floor_z + lift],
                size: [width, width * (0.42 + 0.18 * seed)],
                color: shade.extend(1.).to_array(),
                uv_rect: [seed, band as f32 / bands as f32, t, 1.],
                rotation: seed * std::f32::consts::TAU,
                alpha: jet_load * pressure * crush * flutter * (1. + 0.9 * open).max(0.25),
                billboard: 1.,
                ..Default::default()
            });
        }
    }
    vertices
}

fn tile(p: Vec2) -> (i32, i32) {
    let v = (p / generals_sim::environment::landscape::SPAN).floor();
    (v.x as i32, v.y as i32)
}

/// A line of flame crossing one cell, from the side that burnt first to the
/// side that has not. Its tongues stand where the grass is still going.
fn grass_flames(
    fire: &mut Vec<ParticleVertex>, p: Vec2, c: &generals_sim::environment::landscape::Cell,
    burnt: &std::collections::HashMap<(i32, i32), f32>, time: f32,
) {
    use generals_sim::environment::landscape::SPAN;
    const TONGUES: u32 = 9;
    let (x, z) = tile(p);
    let ash = |dx: i32, dz: i32| burnt.get(&(x + dx, z + dz)).copied().unwrap_or(0.);
    let ahead = Vec2::new(ash(-1, 0) - ash(1, 0), ash(0, -1) - ash(0, 1)).normalize_or_zero();
    let vigor = c.blaze.min(1.).sqrt();
    for i in 0..TONGUES {
        let hash = |n: f32| ((x as f32 * 12.9898 + z as f32 * 78.233 + i as f32 * 37.719 + n).sin() * 43758.547).rem_euclid(1.);
        let place = Vec2::new(
            ((i % 3) as f32 + hash(1.)) / 3. - 0.5,
            ((i / 3) as f32 + hash(2.)) / 3. - 0.5,
        );
        let turn = 0.5 + 0.42 * place.dot(ahead) + 0.16 * (hash(3.) - 0.5);
        let here = 1. - ((c.spent - turn) / 0.36).abs();
        if here <= 0. { continue; }
        let phase = hash(4.) * std::f32::consts::TAU;
        let flicker = (time * (8. + 3. * hash(5.)) + phase).sin();
        let lick = (time * 4.1 + 2. * phase).sin();
        let height = (7. + 10. * hash(6.)) * vigor * here.sqrt() * (1. + 0.24 * flicker + 0.14 * lick);
        let at = p + place * SPAN * 1.08;
        let lean = (c.wind + c.gust + ahead * 5.).clamp_length_max(12.) * (0.022 * height);
        fire.push(ParticleVertex {
            position: [at.x + lean.x, at.y + lean.y, c.height + 0.36 * height],
            size: [(4.4 + 3.6 * hash(7.)) * (0.6 + 0.4 * here), height],
            color: [2.4, 1.10 + 0.3 * here + 0.16 * flicker, 0.42, 1.],
            alpha: (here * 1.6).min(1.) * vigor,
            rotation: 0.16 * lick,
            uv_rect: [phase * 0.16, 0.4, time * 2.3 + phase, 1.],
            billboard: 1.,
            ..Default::default()
        });
    }
}

impl ParticleRenderFrame {
    /// Scale impact dust by the ground it rose from, then let rain settle
    /// dust and shorten smoke. `sample` takes a Z-up point so stacked floors stay distinct.
    pub fn apply_ground_memory(&mut self, sample: impl Fn(Vec3) -> EnvSample, rain: f32) {
        if self.uniforms.source_z_up == 0 {
            return;
        }
        let rain = if rain.is_finite() { rain.clamp(0., 1.) } else { 0. };
        for batch in &mut self.batches {
            let dust = batch.soil_cloud();
            if !dust && !matches!(batch.field, FieldShader::Plume { .. }
                | FieldShader::Mist { .. } | FieldShader::Radiance { .. }) {
                continue;
            }
            // One sample per cloud keeps a plume coherent across cell edges.
            let load = match (dust, batch.vertices.first()) {
                (true, Some(v)) => dust_scale(&sample(Vec3::from_array(v.position))),
                _ => 1.,
            };
            for v in &mut batch.vertices {
                v.alpha *= load * washout(rain, v.uv_rect[2]);
            }
        }
    }

    /// One draw per material class, independent of how many sources met.
    /// Positions arrive in Y-up and are converted only for the particle pass.
    pub fn add_surface_transport(
        &mut self,
        mut mirror: Option<&mut Self>,
        patches: &[generals_sim::environment::transport::Patch],
        attached: &[generals_sim::environment::landscape::AttachedFire],
        cells: &[(Vec2, generals_sim::environment::landscape::Cell)],
        visible: impl Fn(glam::Vec3) -> bool,
    ) {
        use generals_sim::environment::transport::Load;
        use glam::Vec3Swizzles;
        if self.uniforms.source_z_up == 0
            || (patches.is_empty() && attached.is_empty() && cells.is_empty())
        {
            return;
        }
        self.add_aurora(mirror.as_deref_mut(), cells, &visible);
        let mut film = Vec::new();
        let mut fragments = Vec::new();
        let mut foam = Vec::new();
        let mut powder = Vec::new();
        let mut fire = Vec::new();
        let mut smoke = Vec::new();
        let mut floors = Vec::new();
        let mut motes = Vec::new();
        let mut mote_floors = Vec::new();
        let mut plume_at = |floor: f32, parcel: ParticleVertex| {
            floors.push(floor);
            smoke.push(parcel);
        };
        let burning: std::collections::HashMap<(i32, i32), f32> = if cells.iter().any(|(_, c)| c.blaze > 0.) {
            cells.iter().filter(|(_, c)| c.spent > 0.02).map(|(p, c)| (tile(*p), c.spent)).collect()
        } else {
            Default::default()
        };
        // Ground effects share the same batches and fog test as floating loads.
        // Their elevation already includes the water column and rubble pile.
        for &(p, c) in cells {
            if !visible(Vec3::new(p.x, c.height, p.y)) { continue; }
            let seed = ((p.x * 0.123 + p.y * 0.241).sin() + 1.) * 0.5;
            let mark = |h: f32, size: [f32; 2], rgb: [f32; 3], alpha: f32, billboard: f32| ParticleVertex {
                position: [p.x, p.y, c.height + h],
                size,
                color: Vec3::from(rgb).extend(1.).to_array(),
                alpha: alpha.min(0.86),
                rotation: seed * 6.28,
                uv_rect: [seed, 0.4, seed * billboard, 1.],
                billboard,
                ..Default::default()
            };
            // The terrain shader draws dry contamination itself.
            if c.water > 0.12 {
                let color = if c.concentration() > 0.04 { [0.35, 0.59, 0.14] } else { [0.16, 0.42, 0.53] };
                film.push(mark(0.28, [31., 30.], color, (c.water + c.dissolved).sqrt() * 0.5, 0.));
            }
            if c.ice > 0.04 {
                film.push(mark(
                    0.37,
                    [19., 17.],
                    [0.60, 0.83, 0.94],
                    c.ice.sqrt() * 0.69,
                    0.,
                ));
            } else if c.sediment > 0.015 {
                film.push(mark(
                    0.31,
                    [14., 9.],
                    [0.24, 0.15, 0.08],
                    c.sediment.sqrt() * 0.72,
                    0.,
                ));
            }
            if c.fuel > 0.02 {
                film.push(mark(
                    0.4,
                    [17., 12.],
                    [0.11, 0.08, 0.14],
                    c.fuel.sqrt() * 0.72,
                    0.,
                ));
                if c.heat > 0.42 {
                    let h = 5. + (self.uniforms.time * 11. + seed * 8.).sin() * 1.5;
                    let mut f = mark(h * 0.5, [5., h], [1.9, 0.68, 0.13], c.heat, 1.);
                    f.rotation = 0.;
                    f.uv_rect[2] = self.uniforms.time * 1.6;
                    fire.push(f);
                }
            }
            if c.blaze > 0. {
                grass_flames(&mut fire, p, &c, &burning, self.uniforms.time);
            }
            if c.pressure > 0.16 && c.front.length_squared() > 0.01 {
                // Follow the actual advancing pressure normal. Water breaks
                // into a raised spray skirt and loose fines leave a lower,
                // broad fan. Hard, dry surfaces give a much shorter pulse.
                let normal = c.front.normalize_or_zero();
                let props = c.material.props();
                let wet = c.material == generals_sim::material::Material::Water || c.water > 0.12;
                let power = c.front.length().min(1.);
                let tint = if wet {
                    [0.66, 0.86, 1.]
                } else {
                    props.albedo.map(|v| 0.15 + 0.85 * v)
                };
                let lift = if wet {
                    1.
                } else {
                    props.dust_yield * (1. - c.saturation())
                };
                let mut edge = mark(
                    0.48,
                    [2. + 3. * lift, 17.],
                    tint,
                    power * (0.25 + lift * 0.44),
                    0.,
                );
                edge.rotation = normal.y.atan2(normal.x);
                edge.position[0] += normal.x * 3.;
                edge.position[1] += normal.y * 3.;
                foam.push(edge);
                if lift * power > 0.12 {
                    let h = 2. + lift * power * (5. + 7. * seed);
                    let mut fan = mark(h * 0.48, [14., h], tint, 0.52 * power, 1.);
                    fan.position[0] += normal.x * h * 0.4;
                    fan.position[1] += normal.y * h * 0.4;
                    fan.rotation = 0.;
                    if wet {
                        foam.push(fan);
                    } else {
                        plume_at(c.height, fan);
                    }
                }
            }
            if c.embers > 0.08 {
                let t = (self.uniforms.time * 1.3 + seed).fract();
                let mut spark = mark(
                    1. + t * 8.,
                    [0.9, 2.],
                    [2.2, 0.74, 0.12],
                    c.embers.sqrt() * (1. - t),
                    1.,
                );
                let drift = (c.wind + c.gust).clamp_length_max(12.) * t;
                spark.position[0] += drift.x;
                spark.position[1] += drift.y;
                fire.push(spark);
            }
            if c.rubble > 1. && c.water < 0.5 {
                // The cell stores the pile top. Anchor the contact shadow
                // and broken aggregate to the floor underneath the ruin.
                let floor = 0.22 - c.rubble;
                let mass = (c.rubble / 8.).min(1.);
                let soil = Vec3::from(c.material.props().albedo);
                let tint = soil.lerp(Vec3::new(0.30, 0.26, 0.21), 0.65);
                film.push(mark(
                    floor,
                    [20., 16.],
                    (tint * 0.55).to_array(),
                    mass * 0.54,
                    0.,
                ));
                let span = 10. + 8. * mass;
                fragments.push(mark(
                    floor + 0.12,
                    [span, span * (0.72 + 0.23 * seed)],
                    (Vec3::splat(0.72) + tint).to_array(),
                    mass * 0.82,
                    0.,
                ));
            }
            if c.charge > 0.08 {
                film.push(mark(1., [1.5, 8. + seed * 6.], [0.51, 1.35, 2.3], c.charge.sqrt(), 1.));
            }
            // A slide pushes a wall of its own dust ahead of it.
            if c.slide > 0.06 {
                let push = c.impulse.normalize_or_zero();
                let load = c.slide.min(4.).sqrt();
                let tint = c.material.props().albedo.map(|v| 0.16 + 0.84 * v);
                for i in 0..2 {
                    let turn = seed * 6.28 + i as f32 * 2.6;
                    let at = p + push * (4. + 9. * i as f32) + Vec2::from_angle(turn) * 4.;
                    let radius = (10. + 7. * load) * (1. - 0.22 * i as f32);
                    powder.push(super::super::gas_volume::GasBody {
                        density: 0.10 * load / (1. + 0.3 * i as f32),
                        tint,
                        torn: 0.35,
                        carry: 0.35,
                        ..super::super::gas_volume::GasBody::ball(
                            Vec3::new(at.x, at.y, c.height + 0.45 * radius), radius, 0.62 * radius,
                        )
                    });
                }
            }
            let agitation = (c.pressure + c.wind.length() * 0.08 + c.gust.length() * 0.12).min(1.);
            if c.smoke > 0.1 || c.gas > 0.08 {
                let load = c.smoke + c.gas;
                // Soot where something burned, otherwise the ground's own dust.
                let burned = (3. * c.heat + 4. * c.spent + 2. * c.embers).min(1.);
                let soil = Vec3::from(c.material.props().albedo) * 0.85;
                // Green stalks give pale smoke, oil and rubber a black one.
                let grassy = c.material == generals_sim::material::Material::Turf && c.fuel < 0.02;
                let soot = if grassy { Vec3::new(0.50, 0.49, 0.46) } else { Vec3::new(0.22, 0.21, 0.20) };
                let haze = soil.lerp(soot, burned);
                let pigment = (haze * c.smoke + Vec3::new(0.54, 0.72, 0.19) * c.gas) / load;
                let age = (self.uniforms.time * (0.21 + 0.06 * seed) + seed).rem_euclid(1.);
                let lift = 6. + 6. * seed + 8. * agitation + 4. * c.heat.min(1.);
                let mut parcel = mark(
                    2. + lift * age, [21. + age * 13., 11. + lift * 0.7],
                    pigment.to_array(), (0.61 * load).min(1.1) * 4. * age * (1. - age), 1.,
                );
                parcel.uv_rect[2] = age;
                plume_at(c.height, parcel);
            }
            // Charged grains let go of the ground and wink out as they climb.
            let charged = if c.material == generals_sim::material::Material::Water { 0. } else { (c.fallout - 0.3).max(0.).sqrt() * (1. - c.saturation()) };
            if charged > 0.1 {
                let clock = self.uniforms.time * (0.12 + 0.07 * seed) + seed * 13.;
                let (turn, t) = (clock.floor(), clock.rem_euclid(1.));
                // A new place and a new moment each time round.
                let place = (turn * 0.618 + seed * 7.).fract();
                if place < 0.55 {
                    let danger = ((c.fallout - 0.6) / 2.).clamp(0., 1.);
                    let hue = Vec3::new(0.45, 1.6, 0.8).lerp(Vec3::new(0.75, 0.95, 2.0), danger);
                    let size = 2.4 + 3. * place;
                    let mut grain = mark(1. + (16. + 18. * danger) * t, [size, size], hue.to_array(), charged.min(1.) * 4. * t * (1. - t), 1.);
                    let way = Vec2::from_angle(place * 40. + 2.2 * t) * (3. + 9. * place);
                    grain.position[0] += way.x;
                    grain.position[1] += way.y;
                    grain.uv_rect = [seed, 0.8, t, 1.];
                    motes.push(grain);
                    mote_floors.push(c.height);
                }
            }
        }
        let use_gas = self.gas.is_some();
        let wind = cells.first().map_or(Vec3::ZERO, |(_, c)| c.wind.clamp_length_max(14.).extend(0.));
        // A connected bed of flame over the fuel and two uneven tongues.
        // Keep the old ceiling of three quads and one shared smoke plume.
        let mut burn = |fire: &mut Vec<ParticleVertex>, at: Vec3, axis: Vec3, radius: f32, amount: f32| {
            let load = (amount * 8.).clamp(0., 1.);
            if load == 0. { return; }
            let time = self.uniforms.time;
            let long = axis.length_squared() > 9.;
            // Recover the root from the middle of the burning span. Seeding
            // from a moving tip makes the entire flame flicker during a fall.
            let root = at - axis;
            let phase = (root.x * 0.77 + root.z * 1.13).rem_euclid(std::f32::consts::TAU);
            let vigor = load.sqrt();
            let side = if phase.sin() < 0. { -1. } else { 1. };
            let mut plume = Vec3::ZERO;
            let mut weight = 0.;
            for i in 0..if long { 3 } else { 1 } {
                let angle = phase + i as f32 * 2.4;
                let flicker = (time * (7. + angle.cos()) + angle).sin();
                let lick = (time * 3.7 + 2. * angle).sin();
                let (offset, width, rise, gain) = if !long {
                    (0., 1., 1.42, 1.)
                } else if i == 0 {
                    // The broad foot dims as fine fuel is exhausted.
                    (0., 1.64, 0.69, 0.78)
                } else if i == 1 {
                    (side * (0.36 + 0.13 * lick), 0.93, 1.55, 1.)
                } else {
                    (-side * (0.56 + 0.17 * lick), 0.67, 0.94, 0.72)
                };
                let base = at + axis * (0.48 * offset);
                if long && i != 0 && !visible(base) { continue; }
                let span = radius * (0.5 + 0.5 * vigor);
                let height = span * rise * (1. + 0.22 * flicker + 0.16 * lick);
                let strength = gain * (0.86 + 0.14 * flicker);
                let energy = height * strength;
                plume += (base + Vec3::Y * height * 0.84) * energy;
                weight += energy;
                fire.push(ParticleVertex {
                    position: (base.xzy() + Vec3::Z * height * 0.33).to_array(),
                    size: [span * width * (1. + 0.10 * lick), height],
                    color: [2.4, 1.18 + 0.28 * vigor + 0.19 * flicker, 0.54, 1.],
                    alpha: load * strength,
                    rotation: 0.12 * lick,
                    uv_rect: [angle * 0.16, 0.4, time * 2.1 + 1., 1.],
                    billboard: 1.,
                    ..Default::default()
                });
            }
            if weight <= 0. { return; }
            // Burning fuel and rubber feed a leaning column of rolling soot.
            if long && use_gas {
                for i in 0..4 {
                    let clock = time * 0.42 + phase + i as f32 * 0.25;
                    let t = clock.fract();
                    let turn = phase * 3. + (clock.floor() + i as f32) * 2.4;
                    let lean = wind * (1.4 * t);
                    let wander = Vec3::new(turn.cos(), turn.sin(), 0.) * radius * (0.18 + 0.4 * t);
                    let size = radius * (0.95 + 1.7 * t);
                    plume_at(at.y, ParticleVertex {
                        position: ((plume / weight).xzy() + Vec3::Z * radius * (0.35 + 4.2 * t) + lean + wander).to_array(),
                        size: [size, size * 1.1],
                        color: [0.075 + 0.05 * t, 0.07 + 0.05 * t, 0.068 + 0.05 * t, 1.],
                        alpha: load * vigor * (t * 6.).min(1.) * (1. - t).powf(1.3),
                        rotation: turn + time * 0.2,
                        uv_rect: [turn.sin(), 0.4, 0.15 + 0.55 * t, 1.],
                        billboard: 1.,
                        ..Default::default()
                    });
                }
                return;
            }
            plume_at(at.y, ParticleVertex {
                position: ((plume / weight).xzy() + Vec3::Z * radius * 0.52).to_array(),
                size: [radius * 1.7, radius * 2.4],
                color: [0.17, 0.15, 0.14, 1.],
                alpha: 0.58 * load,
                rotation: phase + time * 0.18,
                uv_rect: [phase.sin(), 0.4, (time * 0.4 + phase * 0.15).fract(), 1.],
                billboard: 1.,
                ..Default::default()
            });
        };
        for source in attached.iter().filter(|source| visible(source.at)) {
            burn(
                &mut fire,
                source.at,
                source.axis,
                source.radius,
                source.intensity,
            );
        }
        for p in patches {
            if !visible(p.at) {
                continue;
            }
            let radius = p.radius;
            let seed = ((p.at.x * 0.002 + p.at.z * 0.003).sin() + 1.) * 0.5;
            let fade = (p.age * 6.).min(1.);
            let quad =
                |height: f32, size: [f32; 2], tint: [f32; 3], alpha: f32, billboard: f32| ParticleVertex {
                    position: (p.at.xzy() + Vec3::Z * height).to_array(),
                    color: Vec3::from(tint).extend(1.).to_array(),
                    size,
                    alpha: alpha.clamp(0., 1.) * fade,
                    rotation: p.velocity.y.atan2(p.velocity.x),
                    uv_rect: [seed, 0.4, (p.age * 0.4).fract(), 1.],
                    billboard,
                    ..Default::default()
                };
            match p.load {
                Load::Crest => foam.push(quad(
                    0.45,
                    [radius * 0.55, radius * 2.],
                    [0.77, 0.93, 1.],
                    p.amount * 0.9,
                    0.,
                )),
                Load::Ember => fire.push(quad(
                    0.,
                    [0.9, 1.7],
                    [2.2, 0.74, 0.12],
                    (p.amount * 12.).min(1.),
                    1.,
                )),
                Load::Falling(m, _) if p.amount < 1. => fragments.push(quad(
                    0.,
                    [radius * 2.3, radius * 0.72],
                    m.props().albedo,
                    p.amount.sqrt(),
                    1.,
                )),
                // These loads are portions of the collapsing wall, already
                // visible in the sinking model. Only draw what settles.
                Load::Falling(..) => continue,
                Load::Fragment(m) => fragments.push(quad(
                    0.25,
                    [radius * 2., radius],
                    m.props().albedo,
                    p.amount,
                    0.,
                )),
                Load::Fuel => {
                    let load = (p.amount * 9.).min(1.);
                    film.push(quad(
                        0.26,
                        [radius * 2.5, radius * 1.8],
                        [0.065, 0.052, 0.076],
                        0.76 * load,
                        0.,
                    ));
                    if p.burning {
                        burn(&mut fire, p.at, Vec3::ZERO, radius, p.amount * fade);
                    }
                }
            }
        }
        if let Some(gas) = &mut self.gas {
            gas.bodies.append(&mut powder);
            // Crests and pressure edges roll as low foam or dust. As flat
            // cards they would pile up into scales where they start.
            gas.bodies.extend(foam.drain(..).filter(|v| v.alpha > 0.03).map(|v| {
                let long = v.size[0].max(v.size[1]) * 0.5;
                let height = if v.billboard > 0.5 { v.size[1] * 0.5 } else { long * 0.20 };
                super::super::gas_volume::GasBody {
                    density: 1.5 * v.alpha / (long + height),
                    tint: [v.color[0], v.color[1], v.color[2]],
                    torn: 0.62,
                    carry: 0.5,
                    ..super::super::gas_volume::GasBody::ball(Vec3::from(v.position), long, height.max(1.2))
                }
            }));
        }
        for (vertices, field) in [
            // These instances carry phase, age and gain in uv_rect. A
            // classic sprite would sample a slice of the atlas instead.
            (
                film,
                FieldShader::Puff {
                    motion: 0.,
                    density: 1.,
                },
            ),
            (
                fragments,
                FieldShader::Grit {
                    motion: 0.,
                    density: 1.,
                },
            ),
            (
                foam,
                FieldShader::Foam {
                    motion: 1.,
                    density: 1.,
                },
            ),
            (
                fire,
                FieldShader::Flame {
                    motion: 1.,
                    density: 1.,
                },
            ),
            (motes, FieldShader::Point { motion: 1., density: 1. }),
            (
                smoke,
                FieldShader::Plume {
                    motion: 1.,
                    density: 1.,
                },
            ),
        ] {
            if vertices.is_empty() {
                continue;
            }
            let batch = PreparedParticleBatch {
                heat: None,
                impact: None,
                plume_base: match field {
                    FieldShader::Plume { .. } => Some(PlumeBase::Surface(std::mem::take(&mut floors))),
                    FieldShader::Point { .. } => Some(PlumeBase::Surface(std::mem::take(&mut mote_floors))),
                    _ => None,
                },
                burst: false, exhaust: None, taint: None,
                emits_heat: matches!(field, FieldShader::Flame { .. }),
                shader_type: if matches!(field, FieldShader::Flame { .. } | FieldShader::Point { .. }) {
                    ParticleShaderType::Additive
                } else {
                    ParticleShaderType::Alpha
                },
                field,
                verify_artwork: false,
                texture_name: match field {
                    FieldShader::Grit { .. } => "EXSmallDirtDebris.tga",
                    FieldShader::Flame { .. } => "EXFire01.tga",
                    _ => "EXSmokePuff.tga",
                }
                .into(),
                vertices,
            };
            if let Some(r) = mirror.as_deref_mut().filter(|r| r.uniforms.source_z_up != 0) {
                r.particles_rendered += batch.vertices.len();
                r.batches.push(batch.clone());
            }
            self.particles_rendered += batch.vertices.len();
            self.batches.push(batch);
        }
    }

    /// Low rolling dust around collapsing structures. Puffs are evaluated
    /// from each cloud's age, so no emitter, random draw or saved state.
    pub fn add_collapse_dust(
        &mut self,
        mirror: Option<&mut Self>,
        sources: &[CollapseDust],
        sample: impl Fn(Vec3) -> EnvSample,
        rain: f32,
    ) {
        if self.uniforms.source_z_up == 0 || sources.is_empty() {
            return;
        }
        let rain = if rain.is_finite() { rain.clamp(0., 1.) } else { 0. };
        let mut vertices = Vec::new();
        for source in sources {
            let t = source.age / COLLAPSE_DUST_SECONDS;
            if !(0. ..1.).contains(&t) || !(source.radius > 0.) || !source.center.is_finite() {
                continue;
            }
            let ground = sample(source.center.extend(source.ground));
            // Rubble is mostly masonry; the ground under it tints the skirt.
            let albedo = Vec3::from(ground.material.props().albedo);
            let tint = Vec3::new(0.62, 0.60, 0.56).lerp(albedo, 0.35);
            let load = 0.62 * dust_scale(&ground) * (1. - 0.6 * rain) * washout(rain, t);
            // Fast billow, long settle: onset in a second, gone by the end.
            let presence = (1. - (-12. * t).exp()) * (1. - t).powi(2);
            // A passing shockfront blows the skirt outward on top of its
            // own billow; quiet ground keeps the authored spread exactly.
            let spread = (1. + 1.4 * (1. - (-2.5 * t).exp())) * (1. + 0.5 * ground.pressure.min(2.));
            let phase = (source.seed % 1024) as f32 * 0.381966;
            for lane in 0..16u32 {
                let seed = (lane as f32 * 0.618034 + phase).rem_euclid(1.);
                let ring = if lane < 4 { 0.25 } else { 0.7 + 0.3 * seed };
                let ray = Vec2::from_angle((lane as f32 + seed) * std::f32::consts::TAU / 16.);
                let drift = ground.effective_wind() * (source.age * 0.4);
                let at = source.center + ray * (source.radius * ring * spread) + drift;
                // The column rises with the fall, then sinks back to a ground skirt.
                let lift = source.radius * 0.5 * (1. - (-6. * t).exp()) * (1. - 0.75 * t)
                    * (0.6 + 0.4 * seed);
                let width = source.radius * (0.55 + 0.9 * t.sqrt()) * (0.8 + 0.4 * seed);
                let shade = tint * (0.85 + 0.25 * seed);
                vertices.push(ParticleVertex {
                    position: [at.x, at.y, source.ground + lift + source.radius * 0.1],
                    size: [width, width * (0.55 + 0.2 * seed)],
                    color: shade.extend(1.).to_array(),
                    uv_rect: [seed, lane as f32 / 16., t, 1.],
                    rotation: seed * std::f32::consts::TAU,
                    alpha: load * presence,
                    billboard: 1.,
                    ..Default::default()
                });
            }
            // Dust escaping through openings. While the structure sinks, its
            // interior air is expelled through the storeys still above ground.
            vertices.extend(collapse_jets(source, &ground, t, rain));
        }
        if vertices.is_empty() {
            return;
        }
        let cloud = PreparedParticleBatch {
            heat: None,
            impact: None,
            plume_base: None,
            burst: false, exhaust: None, taint: None,
            emits_heat: false,
            shader_type: ParticleShaderType::Alpha,
            field: FieldShader::Plume { motion: 1., density: 1. },
            verify_artwork: false,
            texture_name: "EXSmokePuff.tga".into(),
            vertices,
        };
        if let Some(reflection) = mirror.filter(|frame| frame.uniforms.source_z_up != 0) {
            reflection.particles_rendered += cloud.vertices.len();
            reflection.batches.push(cloud.clone());
        }
        self.particles_rendered += cloud.vertices.len();
        self.batches.push(cloud);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::material::Material;

    fn frame(batches: Vec<PreparedParticleBatch>) -> ParticleRenderFrame {
        ParticleRenderFrame {
            preloaded_texture_assets: Arc::default(),
            uniforms: ParticleUniforms { source_z_up: 1, ..Default::default() },
            batches,
            particles_rendered: 0,
            source_particle_count: 0,
            preparation_time: std::time::Duration::ZERO,
            scatter: Default::default(),
            heat_smudges: Vec::new(),
            gas: None,
            bursts: Vec::new(),
            fields: Vec::new(),
            nodes: Vec::new(),
        }
    }

    fn batch(impact: Option<impact::Impact>, age: f32) -> PreparedParticleBatch {
        PreparedParticleBatch {
            heat: None,
            impact,
            plume_base: None,
            burst: false, exhaust: None, taint: None,
            emits_heat: false,
            shader_type: ParticleShaderType::Alpha,
            field: FieldShader::Plume { motion: 1., density: 1. },
            verify_artwork: false,
            texture_name: String::new(),
            vertices: vec![ParticleVertex {
                position: [10., 20., 0.],
                uv_rect: [0.5, 0.5, age, 1.],
                alpha: 1.,
                billboard: 1.,
                ..Default::default()
            }],
        }
    }

    fn ground(material: Material, wetness: f32, disturbance: f32) -> EnvSample {
        EnvSample { material, wetness, disturbance, ..Default::default() }
    }

    #[test]
    fn collapsing_wall_is_not_drawn_twice_and_rubble_lies_on_the_ground() {
        use generals_sim::environment::{
            landscape::Cell,
            transport::{Bed, Release, Transport},
        };
        let mut front = frame(vec![]);
        let mut mirror = frame(vec![]);
        let mut falling = Transport::default();
        falling.collapse(
            Release {
                at: Vec3::splat(32.),
                direction: Vec2::X,
                radius: 24.,
                material: generals_sim::material::Material::Concrete,
                fuel: 0.,
            },
            Bed {
                height: 10.,
                water: false,
            },
            36.,
        );
        let cells = [(
            Vec2::splat(32.),
            Cell {
                height: 18.,
                rubble: 8.,
                ..Default::default()
            },
        )];
        front.add_surface_transport(Some(&mut mirror), falling.patches(), &[], &cells, |_| true);
        for f in [&front, &mirror] {
            let batch = f
                .batches
                .iter()
                .find(|b| b.texture_name == "EXSmallDirtDebris.tga")
                .unwrap();
            assert_eq!(batch.vertices.len(), 1);
            let grit = batch.vertices[0];
            assert_eq!(grit.billboard, 0.);
            assert!((10.0..11.).contains(&grit.position[2]));
            assert_eq!(f.particles_rendered, 2);
        }
    }

    #[test]
    fn attached_fire_follows_its_axis_without_reseeding_or_leaking_through_fog() {
        use generals_sim::environment::landscape::AttachedFire;
        let root = Vec3::new(40., 10., 35.);
        let project = |axis: Vec3, radius: f32, hide_far: bool| {
            let mut f = frame(vec![]);
            f.uniforms.time = 1.37;
            let at = root + axis;
            let source = AttachedFire { at, axis, radius, intensity: 0.12 };
            f.add_surface_transport(None, &[], &[source], &[], |p| !hide_far || p.x <= at.x);
            f
        };
        let upright = project(Vec3::Y * 18., 10., false);
        let down = project(Vec3::X * 18., 10., false);
        // Three tongues and one plume. The soot column needs the gas volume.
        assert_eq!((down.batches.len(), down.particles_rendered), (2, 4));
        let flames = &down.batches[0];
        assert_eq!(flames.texture_name, "EXFire01.tga");
        assert_eq!(down.batches[1].texture_name, "EXSmokePuff.tga");
        let mut offsets = Vec::new();
        for (a,b) in upright.batches[0].vertices.iter().zip(&flames.vertices) {
            assert_eq!(a.uv_rect,b.uv_rect);
            assert_eq!(a.size,b.size);
            let height = a.position[2] - 0.33 * a.size[1] - root.y;
            let reach = b.position[0] - root.x;
            assert!((height - reach).abs() < 0.001);
            offsets.push(reach - 18.);
        }
        assert!(offsets[1] * offsets[2] < 0.);
        let hidden = project(Vec3::X * 18., 10., true);
        assert_eq!(hidden.batches[0].vertices.len(), 2);
        let embers = project(Vec3::X * 18., 4., false);
        assert!(embers.batches[0].vertices[0].size[0] < flames.vertices[0].size[0] * 0.5);
    }

    #[test]
    fn ambient_spill_batches_share_visibility_and_reflections() {
        use generals_sim::environment::transport::{Load, Patch};
        let mut front = frame(vec![]);
        let mut mirror = frame(vec![]);
        let patch = Patch {
            at: Vec3::new(50., 20., 70.),
            velocity: Vec2::X,
            radius: 8.,
            load: Load::Fuel,
            amount: 0.12,
            age: 0.5,
            burning: true,
        };
        front.add_surface_transport(Some(&mut mirror), &[patch], &[], &[], |_| false);
        assert_eq!(front.particles_rendered + mirror.particles_rendered, 0);
        front.add_surface_transport(Some(&mut mirror), &[patch; 3], &[], &[], |_| true);
        assert_eq!((front.batches.len(), front.particles_rendered), (3, 9));
        assert_eq!(mirror.particles_rendered, 9);
        for f in [&front, &mirror] {
            assert!(
                f.batches
                    .iter()
                    .all(|b| !matches!(b.field, FieldShader::Classic))
            );
            assert!(
                f.batches
                    .iter()
                    .any(|b| matches!(b.field, FieldShader::Flame { .. })
                        && b.shader_type == ParticleShaderType::Additive)
            );
        }
        assert_eq!(front.batches[0].vertices[0].position, [50., 70., 20.26]);
        let cells = [(Vec2::X, generals_sim::environment::landscape::Cell {
            water: 2., charge: 1., gas: 0.5, height: 12., ..Default::default()
        })];
        front.add_surface_transport(Some(&mut mirror), &[], &[], &cells, |_| false);
        assert_eq!(front.particles_rendered, 9);
        front.add_surface_transport(Some(&mut mirror), &[], &[], &cells, |_| true);
        assert_eq!(
            (front.particles_rendered, mirror.particles_rendered),
            (12, 12)
        );
        let mixed = [(
            Vec2::ZERO,
            generals_sim::environment::landscape::Cell {
                ice: 0.3,
                fuel: 0.4,
                heat: 0.9,
                pressure: 0.4,
                front: Vec2::X,
                embers: 0.2,
                ..Default::default()
            },
        )];
        front.add_surface_transport(Some(&mut mirror), &[], &[], &mixed, |_| true);
        assert_eq!(
            (front.particles_rendered, mirror.particles_rendered),
            (18, 18) // The pressure edge also lifts a fan of loose soil.
        );
    }

    #[test]
    fn fallout_raises_sparks_but_no_smoke_and_settles_in_water() {
        use generals_sim::environment::landscape::Cell;
        let draw = |cell: Cell, time: f32, visible: bool| {
            let mut f = frame(vec![]);
            f.uniforms.source_z_up = 1;
            f.uniforms.time = time;
            f.add_surface_transport(None, &[], &[], &[(Vec2::ZERO, cell)], |_| visible);
            f.batches
        };
        let count = |cell: Cell, kind: fn(&FieldShader) -> bool| (0..80)
            .flat_map(|i| draw(cell, i as f32 * 0.5, true)).filter(|b| kind(&b.field)).count();
        let dust = Cell { fallout: 2., height: 3., ..Default::default() };
        assert!(count(dust, |f| matches!(f, FieldShader::Point { .. })) > 0);
        assert!(count(dust, |f| *f == FieldShader::Aurora) > 0);
        assert_eq!(count(dust, |f| matches!(f, FieldShader::Plume { .. })), 0);
        assert!(count(Cell { gas: 0.7, ..dust }, |f| matches!(f, FieldShader::Plume { .. })) > 0);
        assert!(draw(dust, 0., false).is_empty());
        // Water traps it. Only the puddle itself is left to draw.
        assert_eq!(count(Cell { water: 1., ..dust }, |f| *f == FieldShader::Aurora), 0);
    }

    #[test]
    fn one_transport_batch_respects_each_source_floor_under_a_deck() {
        use generals_sim::environment::landscape::Cell;
        use crate::effects::particle_manager::DeckHit;
        let mut f = frame(vec![]);
        f.uniforms.source_z_up = 1;
        let bottom = Cell { smoke: 1., ..Default::default() };
        f.add_surface_transport(None, &[], &[], &[
            (Vec2::ZERO, bottom), (Vec2::ZERO, Cell { height: 10., ..bottom }),
        ], |_| true);
        f.shelter_plumes(|a, b| (a.z < 5. && b.z >= 5.).then_some(DeckHit {
            point: a.with_z(5.), normal: -Vec3::Z,
        }));
        for layer in f.batches.iter().filter(|b| b.plume_base.is_some()) {
            assert!(layer.vertices[0].position[2] < 5.);
            assert!(layer.vertices[0].ceiling_plane[2] < 0.);
            assert!(layer.vertices[1].position[2] > 10.);
        }
    }

    #[test]
    fn a_wet_pressure_crest_lifts_only_on_the_exposed_side() {
        let mut front = frame(vec![]);
        let cell = generals_sim::environment::landscape::Cell {
            material: Material::Water,
            front: Vec2::X,
            pressure: 1.,
            height: 9.,
            ..Default::default()
        };
        front.add_surface_transport(None, &[], &[], &[(Vec2::ZERO, cell)], |_| true);
        assert_eq!(front.particles_rendered, 2);
        let vertices = &front.batches[0].vertices;
        assert!(
            vertices
                .iter()
                .all(|v| v.position[0] > 0. && v.position[2] > 9.)
        );
    }

    #[test]
    fn cloud_queries_preserve_the_vertical_coordinate() {
        let mut f = frame(vec![batch(Some(impact::Impact::Suspended), 0.5)]);
        f.batches[0].vertices[0].position[2] = 25.;
        let seen = std::cell::Cell::new(None);
        let sample = |p| {
            seen.set(Some(p));
            ground(Material::Stone, 0., 0.)
        };
        f.apply_ground_memory(sample, 0.);
        assert_eq!(seen.get(), Some(Vec3::new(10., 20., 25.)));
        let mut source = collapse(1.);
        source.ground = 17.;
        f.add_collapse_dust(None, &[source], sample, 0.);
        assert_eq!(seen.get(), Some(source.center.extend(17.)));
    }

    fn dust_alpha(sample: EnvSample, rain: f32) -> f32 {
        let mut f = frame(vec![batch(Some(impact::Impact::Suspended), 0.5)]);
        f.apply_ground_memory(|_| sample, rain);
        f.batches[0].vertices[0].alpha
    }

    #[test]
    fn dry_churned_ground_throws_more_dust_than_wet_ground() {
        let settled = dust_alpha(ground(Material::Sand, 0., 0.), 0.);
        assert_eq!(settled, 1., "dry settled ground is what the effects were authored for");
        let churned = dust_alpha(ground(Material::Sand, 0., 1.), 0.);
        let soaked = dust_alpha(ground(Material::Sand, 1., 0.), 0.);
        assert!(churned > settled && settled > soaked, "{churned} {settled} {soaked}");
        assert_eq!(dust_alpha(ground(Material::Metal, 0., 1.), 0.), 1., "no fines, no change");
    }

    #[test]
    fn rain_settles_dust_and_shortens_smoke() {
        let dry = ground(Material::Soil, 0., 0.);
        assert!(dust_alpha(dry, 1.) < dust_alpha(dry, 0.));
        let smoke = |rain, age| {
            let mut f = frame(vec![batch(None, age)]);
            f.apply_ground_memory(|_| dry, rain);
            f.batches[0].vertices[0].alpha
        };
        assert_eq!(smoke(0., 0.6), 1., "dry weather keeps the authored lifetime");
        assert!(smoke(0.5, 0.3) < 1.);
        assert_eq!(smoke(1., 0.6), 0., "heavy rain ends smoke at 40% of its life");
    }

    #[test]
    fn original_particle_frames_are_untouched() {
        let mut f = frame(vec![batch(Some(impact::Impact::Suspended), 0.5)]);
        f.uniforms.source_z_up = 0;
        let before = f.clone();
        f.apply_ground_memory(|_| ground(Material::Sand, 1., 1.), 1.);
        f.add_collapse_dust(None, &[collapse(2.)], |_| ground(Material::Soil, 0., 0.), 0.);
        assert_eq!(f, before);
    }

    fn collapse(age: f32) -> CollapseDust {
        CollapseDust {
            center: Vec2::new(100., 50.),
            ground: 4.,
            radius: 30.,
            age,
            seed: 7,
            height: 0.,
            depth: 0.,
            opening: Vec2::ZERO,
        }
    }

    fn venting(age: f32, depth: f32) -> CollapseDust {
        CollapseDust { height: 27., depth, ..collapse(age) }
    }

    fn cloud(age: f32, rain: f32) -> (f32, f32, f32) {
        let mut f = frame(Vec::new());
        f.add_collapse_dust(None, &[collapse(age)], |_| ground(Material::Soil, 0., 0.), rain);
        let Some(b) = f.batches.first() else { return (0., 0., 0.) };
        let n = b.vertices.len() as f32;
        let reach = b.vertices.iter()
            .map(|v| Vec2::new(v.position[0], v.position[1]).distance(Vec2::new(100., 50.)))
            .sum::<f32>() / n;
        let height = b.vertices.iter().map(|v| v.position[2]).sum::<f32>() / n;
        let alpha = b.vertices.iter().map(|v| v.alpha).sum::<f32>();
        (reach, height, alpha)
    }

    #[test]
    fn shockwave_pressure_and_gust_disperse_the_dust_cloud() {
        let cloud_with = |sample: EnvSample| {
            let mut f = frame(Vec::new());
            f.add_collapse_dust(None, &[collapse(2.)], |_| sample, 0.);
            let b = f.batches.first().unwrap();
            let n = b.vertices.len() as f32;
            let reach = b.vertices.iter()
                .map(|v| Vec2::new(v.position[0], v.position[1]).distance(Vec2::new(100., 50.)))
                .sum::<f32>() / n;
            let mean_x = b.vertices.iter().map(|v| v.position[0]).sum::<f32>() / n;
            (reach, mean_x)
        };
        let base = ground(Material::Soil, 0., 0.);
        let (calm_reach, calm_x) = cloud_with(base);
        // A local shockfront gust carries the whole cloud downwind.
        let gusty = EnvSample { wind_impulse: glam::Vec2::X * 20., ..base };
        let (_, gust_x) = cloud_with(gusty);
        assert!(gust_x > calm_x + 4., "the gust carries the cloud: {calm_x} -> {gust_x}");
        // Overpressure blows the skirt outward past its authored billow.
        let pressed = EnvSample { pressure: 2., ..base };
        let (press_reach, _) = cloud_with(pressed);
        assert!(press_reach > calm_reach * 1.2, "pressure disperses the skirt: {calm_reach} -> {press_reach}");
        // Quiet cells keep the authored spread exactly.
        assert_eq!(cloud_with(base), (calm_reach, calm_x));
    }

    #[test]
    fn collapse_dust_billows_spreads_and_settles() {
        let (early_reach, early_height, early_alpha) = cloud(0.8, 0.);
        let (late_reach, late_height, late_alpha) = cloud(6., 0.);
        assert!(early_alpha > 0. && late_alpha > 0.);
        assert!(late_reach > early_reach, "the cloud spreads: {early_reach} -> {late_reach}");
        assert!(late_height < cloud(2., 0.).1, "and settles back toward the ground");
        assert!(late_alpha < early_alpha, "thinning as it settles");
        assert!(early_height > 4.);
        assert_eq!(cloud(COLLAPSE_DUST_SECONDS, 0.).2, 0., "gone after its lifetime");
        assert!(cloud(2., 1.).2 < cloud(2., 0.).2, "rain knocks it down");
    }

    fn jet_vertices(age: f32, depth: f32) -> Vec<ParticleVertex> {
        collapse_jets(&venting(age, depth), &ground(Material::Soil, 0., 0.), 0.3, 0.)
    }

    #[test]
    fn dust_pours_out_of_the_broken_side() {
        let east = CollapseDust { opening: Vec2::X, ..venting(1., 6.) };
        let jets = collapse_jets(&east, &ground(Material::Soil, 0., 0.), 0.3, 0.);
        let side = |sign: f32| -> f32 {
            jets.iter()
                .filter(|v| (v.position[0] - east.center.x) * sign > east.radius * 0.5)
                .map(|v| v.alpha)
                .sum()
        };
        assert!(side(1.) > 2. * side(-1.), "open {} vs walled {}", side(1.), side(-1.));
        let intact = jet_vertices(1., 6.);
        let total = |v: &[ParticleVertex]| v.iter().map(|v| v.alpha).sum::<f32>();
        assert!((total(&jets) - total(&intact)).abs() < 0.35 * total(&intact), "redirected, not multiplied");
    }

    #[test]
    fn the_batch_gains_jets_only_while_the_structure_sinks() {
        let count = |source: CollapseDust| {
            let mut f = frame(Vec::new());
            f.add_collapse_dust(None, &[source], |_| ground(Material::Soil, 0., 0.), 0.);
            f.batches.iter().map(|b| b.vertices.len()).sum::<usize>()
        };
        let sinking = count(venting(0.9, 6.));
        let settled = count(collapse(0.9));
        assert_eq!(settled, 16, "the skirt alone is the authored ring");
        assert!(sinking > settled, "venting storeys add their jets: {sinking}");
        assert_eq!(count(venting(3., 27.)), 16, "a fully sunk structure vents nothing");
    }

    #[test]
    fn dust_vents_through_openings_across_the_remaining_storeys() {
        // Mid-collapse of a 27-unit structure: half of it still stands.
        let jets = jet_vertices(0.9, 6.);
        assert!(!jets.is_empty(), "storeys above the sink must vent");
        let highest = jets.iter().map(|v| v.position[2]).fold(0.0f32, f32::max);
        assert!(highest > 4. + 15., "venting reaches the surviving floors: {highest}");
        let spread = jets
            .iter()
            .map(|v| Vec2::new(v.position[0], v.position[1]).distance(Vec2::new(100., 50.)))
            .fold(0.0f32, f32::max);
        assert!(spread >= 30. * 0.9, "jets escape at the perimeter: {spread}");
        let wide = jets.iter().all(|v| v.size[0] > v.size[1]);
        assert!(wide, "expelled air jets read horizontally");
        // Every jet rides a surviving floor: always above the ground plane.
        assert!(jets.iter().all(|v| v.position[2] > 4.));
    }

    #[test]
    fn crushed_storeys_stop_venting_from_low_floors_up() {
        // Storeys are spaced 4.5 apart in this 27-unit structure. Once the
        // sink passes a storey its band is crushed out: deeper sinks vent
        // fewer bands, and every surviving band rides its floor downward.
        let lanes = |depth: f32| jet_vertices(1.2, depth).len();
        assert!(lanes(2.) > lanes(7.) && lanes(7.) > lanes(12.), "bands crush in order");
        let jets = jet_vertices(1.2, 12.);
        assert!(!jets.is_empty());
        let highest = jets.iter().map(|v| v.position[2]).fold(0.0f32, f32::max);
        assert!(highest < 4. + 22.5 - 12. + 2., "surviving bands sank with the structure: {highest}");
        assert!(
            jets.iter().all(|v| v.position[2] > 4.),
            "openings vent above the ground plane that is crushing them"
        );
        let complete = jet_vertices(3., 27.);
        assert!(complete.is_empty(), "a fully sunk structure has no openings left");
        // The settling skirt carries on after the jets are gone.
        assert!(cloud(3., 0.).2 > 0.);
    }

    #[test]
    fn venting_strengthens_with_the_sink_not_the_clock() {
        // Same age, deeper sink: interior pressure builds as the fall
        // accelerates, so the deeper collapse vents harder per opening.
        let total = |depth: f32| -> f32 { jet_vertices(0.5, depth).iter().map(|v| v.alpha).sum() };
        assert!(total(8.) > total(2.), "pressure builds with the fall");
        // The progression is depth-driven: a save restored mid-collapse at a
        // restarted cloud age still crushes the same storeys.
        let young_deep = jet_vertices(0.1, 12.);
        assert_eq!(
            young_deep.len(),
            jet_vertices(1.2, 12.).len(),
            "the same storeys survive regardless of cloud age"
        );
    }

    #[test]
    fn collapse_dust_evaluation_is_deterministic() {
        let a = jet_vertices(1.1, 7.);
        let b = jet_vertices(1.1, 7.);
        assert_eq!(a.len(), b.len());
        assert!(a.iter().zip(&b).all(|(x, y)| x.position == y.position && x.alpha == y.alpha));
    }
}
