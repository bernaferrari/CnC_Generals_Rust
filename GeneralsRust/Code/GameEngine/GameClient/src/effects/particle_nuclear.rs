//! A strike is one immutable observation of the active damage field. Nothing
//! here spawns emitters, advances the world RNG or integrates per render.
use super::*;
use generals_sim::special_power_strikes::{NEUTRON_LOGIC_FPS, neutron_front as pressure};
#[cfg(test)]
use generals_sim::special_power_strikes::retail_neutron_blasts;
use generals_sim::environment::atmosphere::{Atmosphere, ThermalColumn};
#[cfg(test)]
use generals_sim::environment::atmosphere::Parcel;
use glam::{Vec2, Vec3Swizzles};
#[path = "particle_mushroom.rs"]
mod mushroom;
#[path = "particle_ground_blast.rs"]
mod ground_blast;
pub use ground_blast::{BLAST_TICKS, GroundBlast};
pub(super) use ground_blast::Ground;

/// Ticks a strategic cloud stays in the air after detonation.
pub const CLOUD_TICKS: u32 = 750;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NuclearBurst {
    /// Particle coordinates (Z up).
    pub center: Vec3,
    pub id: u32,
    pub elapsed_ticks: u32,
    pub lifetime_ticks: u32,
}

// Only substitute the large strategic missile emitters. Tactical cannon,
// scripted and other warheads keep their independent artwork.
pub(super) fn authored_cloud(name: &str) -> bool {
    // Every faction's warhead lights the same air.
    let family = ["NukeBaikonur", "NukeGLA"]
        .iter()
        .find_map(|prefix| name.get(..prefix.len()).filter(|s| s.eq_ignore_ascii_case(prefix)));
    let renamed = family.map(|prefix| format!("Nuke{}", &name[prefix.len()..]));
    let name = renamed.as_deref().unwrap_or(name);
    [
        "NukeMushroom",
        "NeutronMushroom",
        "NukeShockwave",
        "NukeFlare",
        "NukeRing",
        "NukeBlastWave",
    ]
    .iter()
    .any(|prefix| {
        name.get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
    })
}

fn ease(t: f32) -> f32 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

/// Cache the wave once per visible origin. Coincident salvos feed a
/// single column and ring, without drawing a stack of identical surfaces.
struct Front {
    burst: NuclearBurst,
    open: f32,
    density: f32,
    radius: f32,
    coverage: f32,
    column: ThermalColumn,
    cap: Cap,
}

// One short exposure to the visible simulation field, in particle axes.
// Do not maintain an independent clock or velocity history in the renderer.
fn flow(
    air: Option<&Atmosphere>,
    pos: Vec3,
    open: f32,
    transmission: &impl Fn(Vec3, Vec3) -> f32,
) -> (Vec3, f32) {
    let Some(field) = air else { return (Vec3::ZERO, 0.) };
    let (velocity, vapor) = field.flow(pos.xzy(), |p| transmission(p.xzy(), pos));
    (velocity.xzy() * (0.22 * open), vapor)
}

fn coupled_fronts(
    bursts: &[NuclearBurst],
    lag: f32,
    air: Option<&Atmosphere>,
    wind: Vec2,
    transmission: &impl Fn(Vec3, Vec3) -> f32,
) -> Vec<Front> {
    let mut result: Vec<Front> = Vec::with_capacity(bursts.len());
    for &burst in bursts {
        let ticks = (burst.elapsed_ticks as f32 - lag).max(0.);
        if ticks >= burst.lifetime_ticks as f32 || !burst.center.is_finite() {
            continue;
        }
        if let Some(front) = result.iter_mut().find(|f| {
            f.burst.elapsed_ticks == burst.elapsed_ticks
                && (f.burst.center == burst.center
                    || (f.burst.center.distance_squared(burst.center) < 36.
                        && transmission(f.burst.center, burst.center) >= 1.))
        }) {
            front.column.mass += 1.;
            continue;
        }
        let (radius, coverage) = pressure(ticks);
        let t = ticks / NEUTRON_LOGIC_FPS;
        let open = 1. - (-3.2 * t).exp();
        let radius_at_head = (24. + 36. * open + 9. * t) * open;
        result.push(Front {
            burst,
            open,
            density: 1. - ease((ticks / burst.lifetime_ticks as f32 - 0.53) / 0.47),
            radius,
            coverage,
            column: ThermalColumn {
                source: burst.center.xzy(),
                height: 11. + 47. * t + 23. * ease(t / 0.68),
                radius: radius.min(radius_at_head * 1.5),
                mass: 1.,
                ticks,
            },
            cap: Cap { radius: radius_at_head, ..Cap::default() },
        });
    }
    // Freeze all rising volumes before sampling their common boundary.
    // A neighbour must see the same advected center that we actually draw.
    let breeze = wind.clamp_length_max(12.).extend(0.);
    for i in 0..result.len() {
        let f = &result[i];
        let (pull, mass) = f.column.entrain(
            // Retiring columns lose influence at the same rate they lose
            // opacity. A survivor must not snap back on its neighbor's last tick.
            result[..i].iter().chain(&result[i + 1..]).map(|other| ThermalColumn {
                mass: other.column.mass * other.density,
                ..other.column
            }),
            |a, b| transmission(a.xzy(), b.xzy()),
        );
        let scale = mass.min(4.).cbrt();
        let t = f.column.ticks / NEUTRON_LOGIC_FPS;
        let open = f.open;
        let base = f.burst.center + Vec3::Z * 13.;
        let (drift, steam) = flow(air, base, open, transmission);
        let head = f.burst.center + pull.xzy() + breeze * t + drift
            + Vec3::Z * (f.column.height * (0.5 + 0.5 * scale));
        // The crown can pass through an older drifting plume while the
        // surface underneath it remains still. Keep the lower flash rooted.
        let (aloft, _) = flow(air, head, open * ease((head.z - base.z) / 48.), transmission);
        result[i].cap = Cap {
            center: head + aloft,
            drift,
            steam,
            radius: f.cap.radius * scale,
            scale,
            share: f.column.mass / mass,
        };
    }
    result
}

/// Ellipsoidal core of the rolling smoke. Top and bottom are closer than
/// the sides, so a second strike can rise beneath an older one.
#[derive(Clone, Copy, Default)]
struct Cap {
    center: Vec3,
    drift: Vec3,
    steam: f32,
    radius: f32,
    scale: f32,
    share: f32,
}

impl Front {
    // The ground skirt and the crown may be separated by different obstacles.
    // Test at the advected crown altitude once per neighbour, outside the
    // lobe loops. Reuse the scratch space across all strikes in this frame.
    fn neighbors(
        &self, fronts: &[Front], transmission: &impl Fn(Vec3, Vec3) -> f32,
        out: &mut Vec<CrownDensity>,
    ) {
        out.clear();
        for other in fronts {
            if std::ptr::eq(self, other) || other.cap.radius < 1. { continue; }
            let r = other.cap.radius;
            // Include the rolling rim, deflection and soft outer edge.
            let reach = self.cap.radius + r + 90.;
            if other.cap.center.distance_squared(self.cap.center) > reach * reach { continue; }
            let density = other.density * ease(r / 35.)
                * transmission(other.cap.center, self.cap.center).clamp(0., 1.);
            if density > 0. {
                out.push(CrownDensity { center: other.cap.center, extent: r + 22., density });
            }
        }
    }

    /// Sweep dust up where the leading edges meet and clear the arc
    /// already swept by a neighbouring wave. Reuse the skirt vertices.
    fn ridge(&self, fronts: &[Front], p: Vec3, transmission: impl Fn(Vec3) -> f32) -> (f32, f32) {
        let mut lift: f32 = 0.;
        let mut cover: f32 = 1.;
        for f in fronts {
            if std::ptr::eq(self, f) || f.coverage == 0. || f.radius < 10. {
                continue;
            }
            let distance = p.distance(f.burst.center) - f.radius;
            if distance > 24. {
                continue;
            }
            // Outside arcs remain intact. Shut down interior ones quickly,
            // without bringing them back as both waves fade. A shielded
            // neighbour cannot erase a front on this side of a mountain.
            let reach = transmission(f.burst.center);
            let edge = 1. - ease(distance.abs() / 24.);
            lift = lift.max(edge * f.coverage * reach);
            let swept = ease((4. - distance) / 19.);
            cover = cover.min(1. - swept * reach * (f.coverage / self.coverage.max(0.001)).min(1.));
        }
        (lift, cover)
    }
}

struct CrownDensity {
    center: Vec3,
    extent: f32,
    density: f32,
}

fn immersion(neighbors: &[CrownDensity], point: Vec3) -> f32 {
    let mut clear = 1.;
    for other in neighbors {
        let delta = point - other.center;
        let distance = delta.length_squared() + 2.5 * delta.z * delta.z;
        if distance < other.extent * other.extent {
            clear *= 1. - ease((other.extent - distance.sqrt()) / 40.) * other.density;
        }
    }
    1. - clear
}

#[derive(Default)]
struct Cloud<'a> {
    neighbors: Vec<CrownDensity>,
    // In Enhanced the fixed-step atmosphere supplies all persistent vapor.
    air: Option<&'a Atmosphere>,
    fire: Vec<ParticleVertex>,
    stem: Vec<ParticleVertex>,
    cap: Vec<ParticleVertex>,
    skirt: Vec<ParticleVertex>,
}

impl Cloud<'_> {
    fn add_vapor(&mut self, lag: f32, gentle: bool) {
        let Some(parcels) = self.air else { return };
        for p in parcels.parcels() {
            if !p.visible_cloud() {
                continue;
            }
            let mut center = (p.center - p.velocity * (lag / NEUTRON_LOGIC_FPS)).xzy();
            let size = p.radius * 2.;
            // Compress against the underside of a deck without erasing
            // the entire volume when its center reaches the ceiling.
            let height = p.ceiling.map_or(size, |h| size.min((h - center.z + p.radius).max(0.)));
            if height < 0.5 { continue; }
            center.z -= (size - height) * 0.5;
            let density = p.opacity();
            let soot = p.smoke / (p.smoke + p.vapor);
            let tint = Vec3::new(1.15, 1.36, 1.48).lerp(Vec3::new(0.22, 0.21, 0.20), soot);
            self.skirt.push(ParticleVertex {
                position: center.to_array(),
                size: [size, height],
                color: tint.extend(1.).to_array(),
                uv_rect: [0.37, 0.67, 0.5 * (1. - density), 1.],
                alpha: density * if gentle { 0.6 } else { 1.35 },
                billboard: 1.,
                contact_plane: [0., 0., 0., 1.],
                ceiling_plane: [0., 0., 0., 1.],
                ..Default::default()
            });
        }
    }

    fn add(
        &mut self,
        front: &Front,
        fronts: &[Front],
        wind: Vec2,
        gentle: bool,
        pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
        transmission: &impl Fn(Vec3, Vec3) -> f32,
    ) {
        let Front {
            burst,
            open,
            radius,
            coverage,
            ..
        } = *front;
        let ticks = front.column.ticks;
        let age = ticks / burst.lifetime_ticks as f32;
        let Cap { center: head, drift, steam, scale, share, .. } = front.cap;
        front.neighbors(fronts, transmission, &mut self.neighbors);
        let t = ticks / NEUTRON_LOGIC_FPS;
        let seed = (burst.id.wrapping_mul(0x9e3779b9) >> 16) as f32 / 65536.;
        let phase = seed * std::f32::consts::TAU;
        let center = burst.center;
        let clear = front.density;
        // Parcels already carry their own impulse. Only the unresolved rim
        // needs the passing pressure from neighbouring explosions here.
        let deflect = |pos: Vec3| {
            let Some(field) = self.air else { return pos };
            let impulse = field.pressure_at(pos.xzy(), |f| {
                if f.nuclear && f.origin.xzy() == center { 0. }
                else { transmission(f.origin.xzy(), pos) }
            });
            pos + impulse.xzy() * 0.18
        };
        // Probe the low flash only while hot. The high cap can still rise
        // above rooftops, even when the streets below are heavily enclosed.
        let mut spread = 1.;
        if t < 1.92 {
            let mut total = 0.;
            for i in 0..8 {
                let mut p = center + Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_4).extend(0.) * 54.;
                p.z = pickup(p).0;
                total += transmission(center, p);
            }
            spread = 0.38 + 0.62 * (total / 8.).sqrt();
        }
        let puff = |pos: Vec3, w: f32, h: f32, color: Vec3, alpha: f32, lane: f32, life: f32| {
            ParticleVertex {
                position: pos.into(),
                size: [w, h],
                color: color.extend(1.).into(),
                uv_rect: [
                    (seed + lane * 0.618034).fract(),
                    (seed + lane * 0.37).fract(),
                    life,
                    1.,
                ],
                alpha,
                billboard: 1.,
                contact_plane: [0., 0., 0., 1.],
                ceiling_plane: [0., 0., 0., 1.],
                ..Default::default()
            }
        };

        // The hot head continues through the lethal wave. Water quenches
        // the low flash first and feeds a pale column beneath it.
        let (level, material) = pickup(center);
        let wet_core = material == PickupSurface::Water && (center.z - level).abs() <= 6.;
        let heat = 1. - ease((t - 1.04) / 0.88);
        if heat > 0. {
            let power = if gentle { 0.68 } else { 1.32 };
            let d = (44. + 75. * open) * scale;
            self.fire.push(puff(
                head,
                d,
                0.92 * d,
                Vec3::new(1.65, 1.24, 0.72),
                power * share * (1. + 0.55 * (-t * 7.).exp()) * heat,
                0.,
                t * 0.175,
            ));
            let base = if wet_core {
                1. - ease((t - 0.18) / 0.68)
            } else {
                // The overpressure outruns the burning column. Draw the
                // ground flash into its stem as the cap rises away.
                heat * (1. - 0.88 * ease((t - 0.28) / 1.02))
            };
            if base > 0. {
                self.fire.push(puff(
                    (center + Vec3::Z * 13. + drift).lerp(head, 0.28 * open),
                    d * (0.98 - 0.36 * open) * spread,
                    d * (0.43 + 0.38 * open) * spread,
                    Vec3::new(1., 0.61, 0.24),
                    power * base * 0.82 * spread * (1. - 0.65 * steam),
                    1.,
                    t * 0.20,
                ));
            }
            // Break up the edge with a few rolling pockets in the same draw.
            // They cool into the cap before the stem loses its glow.
            if !gentle && open > 0. {
                for i in 0..5 {
                    let a = phase + i as f32 * std::f32::consts::TAU / 5.;
                    let curl = (a * 3. + t * 3.5).sin();
                    let pos = head
                        + Vec2::from_angle(a).extend(0.) * (42. * open * scale)
                        + Vec3::Z * (curl * 9. - 7.);
                    let pos = deflect(pos);
                    let exposed = 1. - immersion(&self.neighbors, pos);
                    if exposed < 0.01 { continue; }
                    let width = (46. + curl * 9.) * open;
                    self.fire.push(puff(
                        pos,
                        width,
                        width * 0.9,
                        Vec3::new(1.25, 0.74, 0.35),
                        heat * open * share * exposed * (1. + curl * 0.17),
                        52. + i as f32,
                        t * 0.26,
                    ));
                }
            }
        }

        // Roll the rim outward and over itself. Neighbouring lobes have
        // distinct, stable phases. The low stem stays pinned to ground.
        let cloud = ease(t / 0.64) * clear;
        if cloud > 0. {
            for i in 0..5 {
                let u = (i as f32 + 0.4) / 5.;
                let pos = center.lerp(head, u) + Vec3::X * (phase + 7. * u + t).sin() * 4.;
                let width = 36. + (2. * u - 1.).abs() * 25. + 8. * t;
                let (offset, vapor) = flow(self.air, pos, open, transmission);
                let pos = pos + offset * (1. - u);
                let vapor = if self.air.is_some() {
                    vapor
                } else if wet_core {
                    (1. - ease(u)) * (1. - ease((t - 1.5) / 1.4))
                } else {
                    0.
                };
                self.stem.push(puff(
                    pos,
                    width,
                    width * 1.32,
                    Vec3::new(0.43, 0.37, 0.32).lerp(Vec3::new(1.12, 1.31, 1.44), vapor),
                    cloud * 1.16 * share.sqrt(),
                    i as f32 + 2.,
                    age,
                ));
            }
            for i in 0..11 {
                let n = i as f32;
                let angle = phase + n * std::f32::consts::TAU / 11.;
                let curl = (3. * angle + t * 2.3).sin();
                let ring = front.cap.radius + 6. * curl * open * scale;
                let pos = head
                    + Vec2::from_angle(angle).extend(0.) * ring
                    + Vec3::Z * (curl * 8. + 5. * (5. * angle - t).cos());
                let pos = deflect(pos);
                let buried = immersion(&self.neighbors, pos);
                let pos = pos + Vec3::Z * (buried * 19.);
                let d = (56. + 21. * open + 7. * t) * (1. + 0.11 * curl);
                let light = 0.68 + 0.22 * angle.cos() + 0.10 * curl;
                self.cap.push(puff(
                    pos,
                    d * 1.18,
                    d,
                    Vec3::new(0.76, 0.64, 0.53) * light,
                    cloud * 1.03 * share.sqrt() * (1. - 0.88 * buried),
                    n + 7.,
                    age,
                ));
            }
            self.cap.push(puff(
                head + Vec3::Z * 8.,
                125. * open * scale,
                99. * open * scale,
                Vec3::new(0.68, 0.59, 0.52),
                cloud * share,
                19.,
                age,
            ));
        }

        if coverage > 0. && radius > 10. {
            let count = if gentle { 16 } else { 32 };
            for i in 0..count {
                let n = i as f32;
                let a = phase + n * std::f32::consts::TAU / count as f32;
                let gust = (5. * a + t).sin() + 0.6 * (13. * a).cos();
                let mut pos =
                    center + Vec2::from_angle(a).extend(0.) * radius * (1. + 0.024 * gust);
                let (ground, material) = pickup(pos);
                pos.z = ground;
                let reach = transmission(center, pos);
                if reach < 0.04 {
                    continue;
                }
                let (mut lift, cover) = front.ridge(fronts, pos, |from| transmission(from, pos));
                if cover <= 0. {
                    continue;
                }
                // Energy stopped at a wall lifts the remaining street dust.
                lift = lift.max((1. - reach) * 0.65);
                // Lift the material under this arc. A bridge presents its slab,
                // and a high bank presents soil even beside a wet arc.
                let (tint, density, height) = match material {
                    PickupSurface::Water => (Vec3::new(0.78, 1.08, 1.22), 1.34, 0.82),
                    PickupSurface::Ground(kind) => {
                        let soil = impact::Soil::at(kind);
                        let tint = Vec3::from(soil.tint) * 0.83 + Vec3::splat(0.31);
                        (tint, 0.62 + soil.pickup, 0.45 + soil.pickup * 0.47)
                    }
                };
                pos.z += 6. + gust * 2. + 18. * lift;
                let width = (18. + radius * 0.31) * front.column.mass.min(4.).cbrt() * reach.sqrt();
                self.skirt.push(puff(
                    pos,
                    width,
                    width * (height + 0.60 * lift),
                    tint,
                    coverage * ease(t / 0.35) * density * cover * reach,
                    n + 20.,
                    age,
                ));
            }
        }

        if self.air.is_some() { return; }
        // Sample fixed places the leading edge has already crossed. Deriving
        // launch time and location from the wave clock lets steam stay behind
        // on the river, even if the camera skipped the actual splash.
        let life = NEUTRON_LOGIC_FPS * 0.9;
        let step = if gentle { 3 } else { 1 };
        let first = ((ticks - life).max(0.) / step as f32).ceil() as u32;
        let last = (ticks / step as f32).floor() as u32;
        for i in first..=last {
            let born = (i * step) as f32;
            let (distance, strength) = pressure(born);
            if strength < 1. {
                break;
            }
            let u = (ticks - born) / life;
            let fade = ease(u * 5.) * (1. - ease(u));
            if fade <= 0. {
                continue;
            }
            let dir = Vec2::from_angle(phase + i as f32 * 2.399963);
            let mut pos = center + (dir * distance).extend(0.);
            let (level, PickupSurface::Water) = pickup(pos) else {
                continue;
            };
            pos.z = level;
            let reach = transmission(center, pos);
            if reach < 0.04 {
                continue;
            }
            // Rising vapour loses outward momentum and is carried by wind.
            let seconds = u * life / NEUTRON_LOGIC_FPS;
            let hot = (1. - 0.65 * born / NEUTRON_LOGIC_FPS).max(0.25);
            let drift = wind.clamp_length_max(12.) * seconds + dir * (u * (2. - u) * 8.);
            pos += drift.extend(3. + (12. + hot * 20.) * u);
            let size = (31. + 38. * u) * scale;
            self.skirt.push(puff(
                pos,
                size,
                size * (0.64 + 0.58 * u),
                Vec3::new(1.24, 1.53, 1.68),
                fade * reach * (1.42 + hot) * share.sqrt(),
                64. + i as f32,
                u * 0.55,
            ));
        }
    }
}

impl ParticleRenderFrame {
    fn replace_authored_clouds(&mut self, bursts: &[NuclearBurst], replaced: &[(Vec3, u32)]) {
        // Keep the authored emitter lifecycle, random draws, sounds and lights.
        // Replace only artwork at a visible detonation, including in reflections.
        // Large legacy heat lenses would refract an entire column, cutting
        // hard triangles through the new fireball. Keep local exhaust haze.
        self.heat_smudges.retain(|smudge| {
            smudge.size < 40.
                || !bursts.iter().any(|b| {
                    let delta = Vec3::from(smudge.world_pos) - b.center;
                    delta.truncate().length_squared() < 55. * 55. && delta.z.abs() < 180.
                })
        });
        self.batches.retain(|batch| {
            if let Some(Impact::AuthoredNuclear(origin)) = batch.impact
                && replaced.iter().any(|(center, _)| center.truncate().distance_squared(origin) < 32. * 32.)
            {
                self.particles_rendered =
                    self.particles_rendered.saturating_sub(batch.vertices.len());
                return false;
            }
            true
        });
    }

    pub fn add_airborne_effects(
        &mut self,
        mut mirror: Option<&mut Self>,
        bursts: &[NuclearBurst],
        air: Option<&Atmosphere>,
        replaced: &[(Vec3, u32)],
        blasts: &[GroundBlast],
        tick: u32,
        lag: f32,
        wind: Vec2,
        gentle: bool,
        pickup: impl Fn(Vec3) -> (f32, PickupSurface),
        undisturbed: impl Fn(Vec3) -> (f32, PickupSurface),
        transmission: impl Fn(Vec3, Vec3) -> f32,
    ) {
        if self.uniforms.source_z_up == 0 {
            return;
        }
        self.replace_authored_clouds(bursts, replaced);
        if let Some(gas) = &mut self.gas {
            mushroom::add(gas, bursts, replaced, tick, air, lag, wind, &undisturbed, &transmission);
            let hushed: Vec<(Vec3, u32)> = self.bursts.iter()
                .filter(|b| matches!(b.kind, super::burst::BurstKind::Toxic(_) | super::burst::BurstKind::Flash)).map(|b| (b.at, b.tick)).collect();
            ground_blast::add(gas, blasts, replaced, &hushed, tick, lag, wind, &undisturbed, &transmission);
            let clods = ground_blast::clods(blasts, &hushed, tick, lag, &undisturbed);
            super::burst::add(gas, &self.bursts, tick, lag, wind, &undisturbed, &transmission);
            let time = (tick as f32 - lag) / NEUTRON_LOGIC_FPS;
            super::field::add(gas, &self.fields, time, wind, &undisturbed, &transmission);
            let motes = super::field::motes(&self.fields, time, wind, &undisturbed);
            if let Some(other) = mirror.filter(|m| m.uniforms.source_z_up != 0) {
                other.replace_authored_clouds(bursts, replaced);
                other.drop_burst_sprites();
                other.reflect_gas(&gas.bodies);
            }
            let view = Mat4::from_cols_array_2d(&self.uniforms.view_matrix);
            self.push_glow(motes);
            if !clods.is_empty() {
                self.particles_rendered += clods.len();
                self.batches.push(PreparedParticleBatch {
                    heat: None, impact: None, plume_base: None, burst: false, exhaust: None, taint: None, emits_heat: false,
                    shader_type: ParticleShaderType::Alpha, field: FieldShader::Grit { motion: 1., density: 1. },
                    verify_artwork: false, texture_name: "EXDirtDebris.tga".into(), vertices: clods,
                });
            }
            self.push_sparks(super::burst::sparks(&self.bursts, tick, lag, view));
            return;
        }
        if let Some(other) = mirror.as_deref_mut() {
            other.replace_authored_clouds(bursts, replaced);
        }
        if bursts.is_empty() && air.is_none_or(|a| a.parcels().is_empty()) { return; }
        let mut layers = Cloud { air, ..Default::default() };
        layers.add_vapor(lag, gentle);
        let active = coupled_fronts(bursts, lag, air, wind, &transmission);
        for front in &active {
            layers.add(front, &active, wind, gentle, &pickup, &transmission);
        }
        for (field, vertices) in [
            (FieldShader::DustFront, layers.skirt),
            (FieldShader::Column, layers.stem),
            (FieldShader::Crown, layers.cap),
            (FieldShader::Fireball, layers.fire),
        ] {
            if vertices.is_empty() {
                continue;
            }
            let hot = field == FieldShader::Fireball;
            let batch = PreparedParticleBatch {
                field,
                vertices,
                heat: None,
                impact: None,
                plume_base: None,
                burst: false, exhaust: None, taint: None,
                emits_heat: false,
                // These lobes carry physical opacity, including dilution at
                // a junction. Retail additive sprites encode that in RGB.
                verify_artwork: false,
                shader_type: if hot {
                    ParticleShaderType::Additive
                } else {
                    ParticleShaderType::Alpha
                },
                texture_name: "EXCloud01.tga".into(),
            };
            if let Some(other) = mirror
                .as_deref_mut()
                .filter(|m| m.uniforms.source_z_up != 0)
            {
                other.particles_rendered += batch.vertices.len();
                other.batches.push(batch.clone());
            }
            self.particles_rendered += batch.vertices.len();
            self.batches.push(batch);
        }
    }
}

impl ParticleRenderFrame {
    /// Water is wavy and dim, so it reflects each body as one soft sprite
    /// instead of marching the medium a second time.
    fn reflect_gas(&mut self, bodies: &[super::super::gas_volume::GasBody]) {
        for (hot, shader_type, field) in [
            (false, ParticleShaderType::Alpha, FieldShader::Column),
            (true, ParticleShaderType::Additive, FieldShader::Fireball),
        ] {
            let vertices: Vec<_> = bodies
                .iter()
                .enumerate()
                .filter(|(_, b)| (b.heat > 0.3) == hot)
                .map(|(i, b)| ParticleVertex {
                    position: b.center,
                    size: [2. * (b.radius + b.ring), 2. * b.height],
                    color: if hot { [1., 0.62, 0.30, 1.] } else { [b.tint[0], b.tint[1], b.tint[2], 1.] },
                    uv_rect: [(i as f32 * 0.618).fract(), 0.5, if hot { 1. - b.heat } else { 0.3 }, 1.],
                    alpha: 1. - (-b.density * b.radius).exp(),
                    billboard: 1.,
                    ..Default::default()
                })
                .collect();
            if vertices.is_empty() { continue; }
            self.particles_rendered += vertices.len();
            self.batches.push(PreparedParticleBatch {
                field,
                vertices,
                heat: None,
                impact: None,
                plume_base: None,
                burst: false, exhaust: None, taint: None,
                emits_heat: false,
                verify_artwork: false,
                shader_type,
                texture_name: "EXCloud01.tga".into(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_steam_interpolates_in_particle_coordinates_and_stays_below_decks() {
        let mut p = Parcel {
            smoke: 0.,
            center: Vec3::new(10., 20., 30.),
            velocity: Vec3::Y * NEUTRON_LOGIC_FPS,
            radius: 15., heat: 1., vapor: 0.8, ceiling: None,
        };
        let render = |p: Parcel| {
            let mut parcels = Atmosphere::default();
            parcels.emit(p);
            let mut cloud = Cloud { air: Some(&parcels), ..Default::default() };
            cloud.add_vapor(0.5, false);
            cloud.skirt
        };
        let free = render(p);
        assert_eq!(free.len(), 1);
        assert_eq!(free[0].position, [10., 30., 19.5]);
        p.ceiling = Some(20.);
        let trapped = render(p);
        assert_eq!(trapped.len(), 1);
        assert_eq!(trapped[0].position[2] + trapped[0].size[1] * 0.5, 20.);
        p.vapor = 0.;
        assert!(render(p).is_empty());
    }

    fn fronts(bursts: &[NuclearBurst], lag: f32) -> Vec<Front> {
        coupled_fronts(bursts, lag, None, Vec2::ZERO, &|_, _| 1.)
    }

    fn sample(tick: u32, gentle: bool) -> Cloud<'static> {
        let mut cloud = Cloud::default();
        let active = fronts(
            &[NuclearBurst {
                id: 7,
                center: Vec3::new(10., 20., 30.),
                elapsed_ticks: tick,
                lifetime_ticks: 105,
            }],
            0.,
        );
        if active.is_empty() {
            return cloud;
        }
        cloud.add(
            &active[0],
            &active,
            Vec2::X,
            gentle,
            &|p| {
                (
                    if p.x < 10. { 60. } else { 40. },
                    PickupSurface::Ground(Default::default()),
                )
            },
            &|_, _| 1.,
        );
        cloud
    }

    #[test]
    fn passing_conventional_wave_bends_the_exposed_crown_only() {
        let burst = NuclearBurst { center: Vec3::ZERO, id: 4, elapsed_ticks: 28, lifetime_ticks: 105 };
        let active = fronts(&[burst], 0.);
        let render = |air: &Atmosphere, cover: f32| {
            let mut cloud = Cloud { air: Some(air), ..Default::default() };
            cloud.add(&active[0], &active, Vec2::ZERO, false,
                &|_| (0., PickupSurface::Ground(Default::default())), &|_, _| cover);
            Vec3::from(cloud.cap[0].position)
        };
        let mut air = Atmosphere::default();
        let undisturbed = render(&air, 1.);
        air.release_pressure(undisturbed.xzy() - Vec3::X * 14., 12, 60., 30., false);
        air.advance_pressure(|_, _| 1.);
        air.advance_pressure(|_, _| 1.);
        assert!(render(&air, 1.).x > undisturbed.x + 3.);
        assert_eq!(render(&air, 0.), undisturbed);
    }

    #[test]
    fn crown_samples_the_same_sheltered_air_as_an_aircraft_above_the_flash() {
        let burst = NuclearBurst { id: 1, center: Vec3::ZERO, elapsed_ticks: 38, lifetime_ticks: 105 };
        let still = fronts(&[burst], 0.)[0].cap;
        let mut air = Atmosphere::default();
        let point = still.center.xzy();
        air.emit(Parcel {
            center: point, velocity: Vec3::X * 26., heat: 0.9,
            vapor: 0.7, radius: 20., smoke: 0., ceiling: None,
        });
        let sample = |open| coupled_fronts(&[burst], 0., Some(&air), Vec2::ZERO, &|_, _| open)[0].cap;
        let moving = sample(1.);
        assert!(moving.center.x > still.center.x + 5.);
        assert!(air.gust(point, 38, |_| true).length() > 0.1);
        assert_eq!(air.gust(point, 38, |_| false), Vec3::ZERO);
        assert_eq!(sample(0.).center, still.center);
        assert_eq!(moving.drift, still.drift);
    }

    #[test]
    fn moving_steam_cools_and_carries_the_flash_only_in_connected_air() {
        let strike = NuclearBurst { id: 7, center: Vec3::ZERO, elapsed_ticks: 21, lifetime_ticks: 105 };
        let render = |vapor, reach| {
            let mut parcels = Atmosphere::default();
            parcels.emit(Parcel {
                center: Vec3::Y * 13., velocity: Vec3::Z * 24., heat: 0.5,
                vapor, radius: 32., smoke: 0., ceiling: None,
            });
            let mut cloud = Cloud { air: Some(&parcels), ..Default::default() };
            let path = |from: Vec3, _| if from.z == 13. { reach } else { 1. };
            let active = coupled_fronts(&[strike], 0., cloud.air, Vec2::ZERO, &path);
            cloud.add(&active[0], &active, Vec2::ZERO, false,
                &|_| (0., PickupSurface::Ground(Default::default())), &path);
            cloud.fire[1]
        };
        let wet = render(1., 1.);
        let dry = render(0., 1.);
        let sheltered = render(1., 0.);
        assert!(wet.position[1] > 4. && wet.alpha < dry.alpha);
        assert_eq!(sheltered.position[1], 0.);
        assert_eq!(sheltered.alpha, dry.alpha);
    }

    #[test]
    fn only_surface_contact_quenches_the_base_of_the_flash() {
        let strike = |altitude| {
            let active = fronts(
                &[NuclearBurst {
                    id: 7,
                    center: Vec3::Z * altitude,
                    elapsed_ticks: 32,
                    lifetime_ticks: 105,
                }],
                0.,
            );
            let mut cloud = Cloud::default();
            cloud.add(
                &active[0],
                &active,
                Vec2::ZERO,
                false,
                &|_| (10., PickupSurface::Water),
                &|_, _| 1.,
            );
            cloud
        };
        let water = strike(10.);
        let air = strike(50.);
        assert_eq!(water.fire.len() + 1, air.fire.len());
        assert_eq!(water.fire[0].alpha, air.fire[0].alpha);
        assert!(water.stem[0].color[2] > air.stem[0].color[2]);
    }

    #[test]
    fn shoreline_changes_pickup_and_leaves_a_short_windblown_wake() {
        use crate::terrain::scorch_mesh::ImpactSurface;
        let observe = |ticks, wind, reach, gentle| {
            let mut cloud = Cloud::default();
            let active = fronts(
                &[NuclearBurst {
                    id: 3,
                    center: Vec3::ZERO,
                    elapsed_ticks: ticks,
                    lifetime_ticks: 105,
                }],
                0.,
            );
            cloud.add(
                &active[0],
                &active,
                wind,
                gentle,
                &|p| {
                    if p.x <= 0. {
                        (18., PickupSurface::Water)
                    } else {
                        (22., PickupSurface::Ground(ImpactSurface::Sand))
                    }
                },
                &|_, pos| {
                    assert_eq!(pos.z, if pos.x <= 0. { 18. } else { 22. });
                    reach
                },
            );
            cloud.skirt
        };
        let still = observe(20, Vec2::ZERO, 1., false);
        let gust = observe(20, Vec2::X * 6., 1., false);
        assert!(still.len() > 32 && still.len() <= 59);
        for p in &still[..32] {
            assert_eq!(p.color[2] > p.color[0], p.position[0] <= 0.);
        }
        // The first steam sample comes from the epicentre at tick zero.
        let vapor = &still[32];
        assert!(vapor.position[2] > 18.);
        assert!((gust[32].position[0] - vapor.position[0] - 4.).abs() < 0.001);
        assert_eq!(gust[32].position[2], vapor.position[2]);
        assert!(observe(20, Vec2::ZERO, 0., false).is_empty());
        assert!(observe(20, Vec2::ZERO, 1., true).len() < still.len());
        assert!(observe(65, Vec2::ZERO, 1., false).is_empty());
    }

    #[test]
    fn loose_sand_and_snow_lift_more_than_a_stone_deck() {
        use crate::terrain::scorch_mesh::ImpactSurface;
        let front = |kind| {
            let mut cloud = Cloud::default();
            let active = fronts(
                &[NuclearBurst {
                    id: 7,
                    center: Vec3::ZERO,
                    elapsed_ticks: 24,
                    lifetime_ticks: 105,
                }],
                0.,
            );
            cloud.add(
                &active[0],
                &active,
                Vec2::ZERO,
                false,
                &|_| (10., PickupSurface::Ground(kind)),
                &|_, _| 1.,
            );
            assert_eq!(cloud.skirt.len(), 32);
            cloud.skirt.remove(0)
        };
        let rock = front(ImpactSurface::Stone);
        let sand = front(ImpactSurface::Sand);
        let snow = front(ImpactSurface::Snow);
        assert!(snow.alpha > rock.alpha && sand.alpha > rock.alpha);
        assert!(sand.size[1] > rock.size[1]);
        assert!(snow.color[2] > snow.color[0] && sand.color[2] < sand.color[0]);
    }

    #[test]
    fn salvos_merge_only_where_and_when_the_fronts_interact() {
        let origin = NuclearBurst {
            id: 1,
            center: Vec3::ZERO,
            elapsed_ticks: 25,
            lifetime_ticks: 105,
        };
        let stacked = fronts(&[origin; 50], 0.);
        assert_eq!(stacked.len(), 1);
        assert!(stacked[0].cap.scale < 1.6);
        let pair = |x, elapsed_ticks| {
            fronts(
                &[
                    origin,
                    NuclearBurst {
                        center: Vec3::X * x,
                        elapsed_ticks,
                        id: 2,
                        ..origin
                    },
                ],
                0.,
            )
        };
        let close = [origin, NuclearBurst { id: 2, center: Vec3::X * 4., ..origin }];
        assert_eq!(fronts(&close, 0.).len(), 1);
        let divided = coupled_fronts(&close, 0., None, Vec2::ZERO, &|_, _| 0.);
        assert_eq!(divided.len(), 2);
        assert_eq!(divided[1].cap.center.x, 4.);
        assert_eq!(divided[0].cap.share, 1.);
        let late = NuclearBurst { elapsed_ticks: 92, ..origin };
        let dying = NuclearBurst { center: Vec3::X * 60., elapsed_ticks: 104, ..origin };
        let fading = fronts(&[late, dying], 0.);
        assert!(fading[0].cap.center.x < 0.1);
        assert!(fading[0].cap.share > 0.998);
        let adjacent = pair(105., 25);
        let cap = &adjacent[0].cap;
        assert!(cap.center.x > 0. && cap.scale > 1. && cap.share < 1.);
        let screened = coupled_fronts(&[origin, adjacent[1].burst], 0., None, Vec2::ZERO, &|_, _| 0.);
        assert_eq!(screened[0].cap.center.x, 0.);
        assert_eq!(screened[0].cap.share, 1.);
        let contact = Vec3::X * (105. + adjacent[1].radius);
        assert_eq!(adjacent[0].ridge(&adjacent, contact, |_| 1.).0, 1.);
        assert_eq!(
            adjacent[0].ridge(&adjacent, Vec3::X * 105., |_| 1.),
            (0., 0.)
        );
        assert_eq!(
            adjacent[0].ridge(&adjacent, Vec3::X * 105., |_| 0.),
            (0., 1.)
        );
        for isolated in [pair(500., 25), pair(60., 72)] {
            let cap = &isolated[0].cap;
            assert_eq!((cap.center.truncate(), cap.scale, cap.share), (Vec2::ZERO, 1., 1.));
        }
    }

    #[test]
    fn crown_interaction_is_three_dimensional_and_follows_wind() {
        let bursts = [0., 90., 180.].map(|x| NuclearBurst {
            id: x as u32, center: Vec3::X * x, elapsed_ticks: 47, lifetime_ticks: 105,
        });
        let mut air = Atmosphere::default();
        air.emit(Parcel {
            center: Vec3::Y * 13., velocity: Vec3::Z * 24., heat: 0.5,
            vapor: 1., radius: 32., smoke: 0., ceiling: None,
        });
        let open = |_, _| 1.;
        let wind = Vec2::X * 8.;
        let group = coupled_fronts(&bursts, 0., Some(&air), wind, &open);
        let middle = &group[1];
        let joint = group[0].cap.center;
        let still = fronts(&bursts, 0.)[0].cap.center;
        assert!((joint.x - still.x - wind.x * (47. / NEUTRON_LOGIC_FPS)).abs() < 0.001);
        assert!(joint.y > still.y + 4.);
        assert_eq!(middle.cap.center.y, 0.);
        let mut neighbors = Vec::new();
        middle.neighbors(&group, &open, &mut neighbors);
        assert!(immersion(&neighbors, joint) > 0.95);
        assert_eq!(immersion(&neighbors, joint + Vec3::Z * 110.), 0.);
        assert_eq!(immersion(&neighbors, joint - Vec3::X * 180.), 0.);
        let calls = std::cell::Cell::new(0);
        middle.neighbors(&group, &|from, to| {
            assert!(from.z > 70. && to.z > 70.);
            calls.set(calls.get() + 1);
            0.
        }, &mut neighbors);
        assert_eq!(calls.get(), 2);
        assert_eq!(immersion(&neighbors, joint), 0.);
        let mut cloud = Cloud { air: Some(&air), ..Default::default() };
        cloud.add(&group[0], &group, wind, false,
            &|_| (0., PickupSurface::Ground(Default::default())), &open);
        assert_eq!(cloud.fire[0].position, joint.to_array());
    }

    #[test]
    fn only_strategic_clouds_are_replaced() {
        assert!(authored_cloud("NukeMushroomRingSmall"));
        assert!(authored_cloud("NukeRing"));
        assert!(authored_cloud("NukeBlastWave"));
        assert!(!authored_cloud("NukeCannonBlastWave"));
        assert!(authored_cloud("nukeshockwaveinverted"));
        assert!(!authored_cloud("NukeCannonMushroomExplosion"));
        assert!(!authored_cloud("NukeRadiationInitial"));
    }

    #[test]
    fn pressure_reaches_each_gameplay_radius_and_coasts() {
        for wave in retail_neutron_blasts()
            .into_iter()
            .filter(|w| w.enabled && w.delay_frames < 105.)
        {
            assert!((pressure(wave.delay_frames).0 - wave.outer_radius).abs() < 0.001);
        }
        assert_eq!(pressure(61.).1, 0.);
        assert!(pressure(36.).0 >= 210.);
    }

    #[test]
    fn skipped_frames_preserve_flash_front_and_ground_contact_at_damage() {
        let impact = sample(0, false);
        assert!(!impact.fire.is_empty());
        let damage = sample(36, false);
        assert!(damage.fire[0].alpha > 1. && damage.fire[0].uv_rect[2] < 0.3);
        assert_eq!(damage.skirt.len(), 32);
        for p in &damage.skirt {
            let [x, _, z] = p.position;
            let height = z - if x < 10. { 60. } else { 40. };
            assert!((2.0..10.0).contains(&height));
        }
        let gentle = sample(36, true);
        assert_eq!(gentle.skirt.len(), 16);
        assert!(gentle.fire[0].alpha < damage.fire[0].alpha);
        assert_eq!(damage.cap[2].position, gentle.cap[2].position);
        let late = sample(75, false);
        assert!(late.cap[2].position[2] > damage.cap[2].position[2]);
        assert!(late.fire.is_empty() && late.skirt.is_empty());
        for tick in 0..=105 {
            let c = sample(tick, false);
            let count = c.fire.len() + c.cap.len() + c.skirt.len() + c.stem.len();
            assert!(count <= 56);
            assert_eq!(count == 0, tick == 105);
        }
    }
}
