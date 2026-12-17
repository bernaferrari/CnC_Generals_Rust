//! Surface response for material thrown up by impacts and rotor wash.
use super::*;
use crate::terrain::scorch_mesh::ImpactSurface;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Impact {
    Burst { structure: bool },
    Composed { scale: f32, lift: f32 },
    Grains { origin: Vec3, burst_age: Option<u32>, energy: f32 },
    Dust(ImpactDust),
    Fragment {
        max_size: f32,
        material: generals_sim::material::Material,
        origin: Vec3,
        burst_age: Option<u32>,
        energy: f32,
    },
    Solid,
    Suspended,
}

// Cooling and overlap share the expansion clock. Suspended fines last
// beyond the initial column, independently of grain contact.
fn plume_phase(age: u32) -> f32 {
    age as f32 / 45.
}

impl PreparedParticleBatch {
    pub(in crate::effects::particle_renderer) fn solid_grains(&self) -> bool {
        self.impact == Some(Impact::Solid)
    }

    pub(in crate::effects::particle_renderer) fn soil_cloud(&self) -> bool {
        self.impact == Some(Impact::Suspended)
    }

    pub(in crate::effects::particle_renderer) fn compose_vertex(&self, v: &mut ParticleVertex) {
        if let Some(Impact::Composed { scale, lift }) = self.impact {
            let rise = lift * v.size[1];
            v.position[2] += rise;
            v.contact_plane[3] += rise * v.contact_plane[2];
            v.size = [v.size[0] * scale, v.size[1] * (scale + lift)];
        }
    }

    pub(super) fn resolve_impact(
        &mut self,
        neighbors: f32,
        sample: &impl Fn(Vec3) -> (ImpactSurface, Option<f32>),
    ) -> Vec<Self> {
        let mut generated = Vec::new();
        // Share optical coverage across coincident sources. The envelope
        // grows toward a limit even when the entire scene converges here.
        let scale = 1. + 0.48 * neighbors / (2. + neighbors);
        let coverage = 1. / (1. + 0.63 * neighbors);
        self.impact = match self.impact {
            Some(Impact::Burst { structure }) => {
                let mut lift = 0.;
                if structure {
                    // Let the collapse breathe upward as the initial flash cools.
                    let age = self.vertices[0].uv_rect[2].clamp(0., 1.);
                    lift = 0.28 * (1. - (-5. * age).exp());
                }
                for v in &mut self.vertices {
                    v.color[3] *= coverage;
                }
                Some(Impact::Composed { scale, lift })
            }
            Some(Impact::Grains { origin, burst_age, energy }) => {
                let (surface, water) = sample(origin);
                let soil = Soil::at(surface);
                if let Some(age) = burst_age.filter(|_| water.is_none()) {
                    if let Some(cloud) =
                        soil.entrained_dust(&self.vertices, origin, age, scale * energy.sqrt(), coverage, energy)
                    {
                        generated.push(cloud);
                    }
                }
                generated.extend(water_ring(origin, burst_age, energy, water, scale, coverage));
                soil.grains(&mut self.vertices, water, energy);
                Some(Impact::Solid)
            }
            Some(Impact::Dust(dust)) => {
                generated.extend(dust.apply(&mut self.vertices, scale, coverage, sample));
                Some(Impact::Suspended)
            }
            Some(Impact::Fragment { max_size, material, origin, burst_age, energy }) => {
                let water = burst_age.and_then(|_| sample(origin).1);
                generated.extend(water_ring(origin, burst_age, energy, water, scale, coverage));
                // Coincident showers share the air: each keeps a stable,
                // seed-chosen share of its shards, so a salvo throws more
                // debris than one shell but never the sum of all of them.
                if neighbors > 0. {
                    let keep = 0.35 + 0.65 * coverage;
                    self.vertices.retain(|v| v.uv_rect[0] <= keep);
                }
                fragments(&mut self.vertices, max_size, material, energy);
                Some(Impact::Solid)
            }
            ready => ready,
        };
        generated
    }
}

/// Authored blast size, read once per emitter from its burst: a shell that
/// throws more debris is a bigger blast. Unity at a dozen pieces.
pub(super) fn burst_energy(info: &ParticleSystemInfo) -> f32 {
    let count = info.burst_count.max.max(info.burst_count.min).max(1.);
    (count / 12.).sqrt().clamp(0.6, 1.6)
}

/// A heated blast that lands in water rings its surface as the mortar dust
/// does, scaled by the same energy.
fn water_ring(
    origin: Vec3,
    burst_age: Option<u32>,
    energy: f32,
    water: Option<f32>,
    scale: f32,
    coverage: f32,
) -> Option<PreparedParticleBatch> {
    let (age, level) = (burst_age?, water?);
    let dust = ImpactDust { origin, ticks: age, explosive: true, energy: energy.clamp(0.55, 1.45) };
    dust.expanding_ripple(level, scale, coverage)
}

// Splat one pulse per emitter, never one per sprite. The normalized
// trilinear footprint has unit self-overlap even across cell boundaries.
// Eight deposits and eight reads per source, including a dense pile-up.
#[derive(Default)]
pub(super) struct Overlap(std::collections::HashMap<glam::IVec3, f32>);

impl Overlap {
    fn source(batch: &PreparedParticleBatch) -> Option<(Vec3, f32)> {
        let (point, age) = match batch.impact? {
            Impact::Burst { .. } => {
                let v = batch.vertices.first()?;
                (Vec3::from(v.position), v.uv_rect[2] * 2.)
            }
            Impact::Grains { origin, burst_age: Some(age), .. }
            | Impact::Fragment { origin, burst_age: Some(age), .. } => (origin, plume_phase(age) / 0.8),
            Impact::Dust(dust) if dust.explosive => (dust.origin, dust.ticks as f32 / 16.),
            _ => return None,
        };
        if !point.is_finite() || !(0. ..1.).contains(&age) {
            return None;
        }
        Some((point / 18., (1. - age * age * (3. - 2. * age)).sqrt()))
    }

    fn footprint(p: Vec3) -> impl Iterator<Item = (glam::IVec3, f32)> {
        let base = p.floor();
        let high = p - base;
        let low = Vec3::ONE - high;
        let norm = (low * low + high * high).element_product().sqrt();
        (0..8).map(move |i| {
            let d = glam::IVec3::new(i & 1, (i >> 1) & 1, i >> 2);
            let weights = Vec3::select(d.cmpeq(glam::IVec3::ZERO), low, high);
            (base.as_ivec3() + d, weights.element_product() / norm)
        })
    }

    pub(super) fn collect(batches: &[PreparedParticleBatch]) -> Self {
        let mut sources = batches.iter().filter_map(Self::source);
        let mut field = Self::default();
        let (Some(first), Some(second)) = (sources.next(), sources.next()) else {
            return field;
        };
        for (p, energy) in [first, second].into_iter().chain(sources) {
            for (node, weight) in Self::footprint(p) {
                *field.0.entry(node).or_default() += weight * energy;
            }
        }
        field
    }

    pub(super) fn neighbors(&self, batch: &PreparedParticleBatch) -> f32 {
        if self.0.is_empty() {
            return 0.;
        }
        let Some((point, own)) = Self::source(batch) else {
            return 0.;
        };
        let total = Self::footprint(point)
            .map(|(node, w)| w * self.0[&node])
            .sum::<f32>();
        if total - own < 0.00001 {
            0.
        } else {
            (total - own) * own
        }
    }
}

// The authored debris bitmap represents a cluster of dirt. For a hard
// fragment source, each simulated particle instead becomes one bounded shard
// of the source material. Cool steel keeps a blue temper edge; masonry reads
// as pale mineral chunks. Selected fast particles carry the transient ember
// encoding already understood by the grain shader.
fn fragments(
    vertices: &mut [ParticleVertex],
    max_size: f32,
    material: generals_sim::material::Material,
    energy: f32,
) {
    use generals_sim::material::Material;
    // Harder blasts break off larger pieces; the count stays authored.
    let reach = energy.powf(0.3);
    for v in vertices {
        let [seed, fine, ..] = v.uv_rect;
        let cap = if max_size > 0. { max_size } else { v.size[0] };
        let source_width = v.size[0].clamp(0.1, cap);
        let width = source_width.sqrt() * (0.95 + 0.35 * seed) * (1.12 - 0.28 * fine) * reach;
        // Steel shears into flat flakes; brittle masonry breaks into chunks.
        let aspect = if material == Material::Metal {
            0.30 + 0.32 * fine
        } else {
            0.50 + 0.35 * fine
        };
        v.size = [width, width * aspect];
        let authored = (v.color[0] + v.color[1] + v.color[2]) / 3.;
        let exposure = 0.58 + 0.42 * authored.clamp(0., 1.);
        let albedo = material.props().albedo;
        v.color[0] = (albedo[0] + 0.025 * fine) * exposure;
        v.color[1] = (albedo[1] + 0.012 * fine) * exposure;
        v.color[2] = (albedo[2] + 0.004 * fine) * exposure;
    }
}

pub(super) struct Soil {
    pub tint: [f32; 3],
    pub pickup: f32,
    spread: f32,
    // Bound soil is released by disruption but resists ambient rotor wash.
    bound: f32,
    sod: f32,
    shard: f32,
}

impl Soil {
    pub(super) fn at(surface: ImpactSurface) -> Self {
        let (tint, pickup, spread) = match surface {
            ImpactSurface::Sand => ([0.86, 0.69, 0.48], 0.51, 1.21),
            ImpactSurface::Snow => ([0.85, 0.91, 1.00], 0.42, 1.14),
            ImpactSurface::Soil => ([0.53, 0.38, 0.25], 0.23, 1.00),
            ImpactSurface::Turf => ([0.46, 0.42, 0.26], 0., 0.84),
            ImpactSurface::Stone => ([0.56, 0.54, 0.52], 0., 0.69),
            ImpactSurface::Concrete => ([0.66, 0.64, 0.59], 0., 0.78),
        };
        Self {
            tint,
            pickup,
            spread,
            bound: if matches!(surface, ImpactSurface::Turf | ImpactSurface::Concrete) { 0.12 } else { 0. },
            sod: if surface == ImpactSurface::Turf { 1.30 } else { 0. },
            shard: if surface == ImpactSurface::Concrete { 0.55 } else { 0. },
        }
    }

    // A sheet of fine sediment travels with the first clumps. Sample partway
    // along their actual paths so a low trajectory fans out and a high one
    // raises a column. No extra simulation, random draws or saved emitters.
    fn entrained_dust(
        &self,
        grains: &[ParticleVertex],
        origin: Vec3,
        age: u32,
        scale: f32,
        coverage: f32,
        energy: f32,
    ) -> Option<PreparedParticleBatch> {
        let phase = plume_phase(age);
        let load = self.pickup + self.bound;
        // Loose fines outlast bound soil. A concentrated group can sustain
        // a longer tail, but a lone puff should clear shortly after landing.
        let elapsed = phase / (1.32 + 0.66 * self.pickup + 0.33 * (scale - 1.).clamp(0., 1.));
        if elapsed >= 1. || load == 0. {
            return None;
        }
        let swell = 1. - (-9.6 * phase).exp();
        let heat = (1. - phase / 0.43).max(0.).powi(2);
        let grains = &grains[..grains.len().min(12)];
        let density = load * coverage * 16. / (grains.len().max(1) as f32).sqrt();
        // Transfer density continuously into a broader, cooler suspension.
        // A landing changes no opacity on its own.
        let coarse = (1. - phase).max(0.).powi(2);
        // Keep the fine fraction legible through the first landing, then
        // disperse it smoothly. Loose surfaces retain more airborne material.
        let remaining = (1. - elapsed).powi(2) * (1. + elapsed * (1. + self.pickup));
        let suspended = remaining * (1. - (-3. * phase).exp());
        // Separate heavy clods from fine suspension without creating a
        // second emitter. As the column rises, its optical depth falls.
        let lift = 1. - (-2.8 * phase).exp();
        let pigment = Vec3::from(self.tint);
        let cooled = pigment.lerp(Vec3::splat(pigment.element_sum() / 3.), lift * 0.60);
        let mut vertices = Vec::with_capacity(grains.len());
        for g in grains {
            let [seed, fine, ..] = g.uv_rect;
            let offset = Vec3::from(g.position) - origin;
            let mut center = origin + offset * (0.28 + 0.68 * seed);
            let width = (9. + swell * (10. + 15. * fine) + phase * 12.) * self.spread * scale;
            let height = (center.z - origin.z).max(0.);
            // Loose sand and powder throw a taller column from a harder blast.
            let column = (8. + 38. * fine) * (1. + (energy - 1.) * (0.4 + self.pickup));
            center.z = origin.z + height * (1. - lift) + lift * column
                + width * (0.13 + 0.12 * seed);
            let tint = cooled * (0.48 + 0.51 * seed);
            vertices.push(ParticleVertex {
                position: center.to_array(),
                size: [width, width * (0.78 + 0.68 * seed)],
                uv_rect: [seed, fine, phase, 1.],
                color: tint.extend(heat * (0.6 + 0.8 * fine)).to_array(),
                // Honor the existing expiry ramp of shorter-lived sources.
                alpha: density * (coarse * (1. - 0.48 * lift)
                    + suspended * (0.09 + 0.12 * fine)) * g.uv_rect[3],
                rotation: g.rotation,
                ..Default::default()
            });
        }
        (!vertices.is_empty()).then(|| PreparedParticleBatch {
            impact: Some(Impact::Suspended),
            plume_base: Some(origin.z),
            heat: None,
            emits_heat: false,
            shader_type: ParticleShaderType::Alpha,
            field: FieldShader::Plume { motion: 1., density: 1. },
            verify_artwork: false,
            texture_name: String::new(),
            vertices,
        })
    }

    pub(super) fn grains(&self, vertices: &mut [ParticleVertex], water: Option<f32>, energy: f32) {
        let reach = energy.powf(0.35);
        for v in vertices {
            // Finer particles experience more drag and have a smaller silhouette.
            let [seed, fine, ..] = v.uv_rect;
            let clod = if water.is_none() { (self.pickup + self.sod) * (1. - fine).powi(2) } else { 0. };
            let width = self.spread * (3.9 - 1.85 * fine + 1.35 * clod) * (1. - 0.18 * self.shard) * reach;
            let clod_aspect = 0.66 + 0.26 * seed;
            let shard_aspect = 0.38 + 0.42 * seed;
            let aspect = clod_aspect * (1. - self.shard) + shard_aspect * self.shard;
            v.size = [width, width * aspect];
            v.color[..3].copy_from_slice(&self.tint);
            if let Some(level) = water {
                // Spray follows the simulated trajectory. Lose contrast
                // rapidly once the particle sinks through the surface.
                v.color = [1.15, 1.38, 1.46, 1.];
                v.alpha *= 0.66 * (1. + (v.position[2] - level) * 0.62).clamp(0., 1.);
                v.size = [width * 0.55, width * 0.87];
            }
            if v.color[3] <= 1. {
                v.uv_rect[2] = 0.;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ImpactDust {
    origin: Vec3,
    ticks: u32,
    pub(super) explosive: bool,
    energy: f32,
}

impl ImpactDust {
    pub(super) fn matches(system: &ParticleSystem) -> bool {
        let info = system.info();
        !info.is_ground_aligned
            && info.shader_type == ParticleShaderType::Alpha
            && info
                .particle_type_name
                .eq_ignore_ascii_case("EXSmokePuff.tga")
            && [
                "MortarDust",
                "InfantryMortarDust",
                "ArtilleryBarrageDust",
                "StrategyCenterBarrageDust",
            ]
            .iter()
            .any(|name| system.template().name().eq_ignore_ascii_case(name))
    }

    pub(super) fn observe(system: &ParticleSystem) -> Option<Self> {
        if system.template().field_shader != FieldShader::Auto || !Self::matches(system) {
            return None;
        }
        let p = system.particles().front()?;
        // Keep the event clock when the first puff retires. A later emission
        // belongs to the cooling cloud and cannot light it up again.
        let ticks = p
            .create_timestamp
            .wrapping_sub(system.start_frame())
            .saturating_add(p.lifetime.saturating_sub(p.lifetime_left));
        let pos = system.position();
        let size = system.info().start_size;
        let authored_size = size.max.max(size.min).max(0.1);
        Some(Self {
            origin: pos,
            ticks,
            explosive: !system
                .template()
                .name()
                .eq_ignore_ascii_case("InfantryMortarDust"),
            // Ring energy follows the authored shell scale rather than object
            // identity. Size is already the shared authoring input for Mortar
            // and the larger barrage dust systems.
            energy: (authored_size / 8.).sqrt().clamp(0.55, 1.45),
        })
    }

    pub(super) fn apply(
        self,
        vertices: &mut [ParticleVertex],
        scale: f32,
        coverage: f32,
        sample: &impl Fn(Vec3) -> (ImpactSurface, Option<f32>),
    ) -> Vec<PreparedParticleBatch> {
        let (surface, water) = sample(self.origin);
        let soil = Soil::at(surface);
        let t = self.ticks as f32;
        let heat = if self.explosive {
            (1. - t / 13.).max(0.).powi(3)
        } else {
            0.
        };
        let load = 0.56 + soil.pickup;
        let pressure = if self.explosive {
            (1. - (-t * 0.18).exp()) * (-t / 16.).exp()
        } else {
            0.
        };
        let overlap = (vertices.len().max(1) as f32).sqrt();
        let impulse = (heat * 2.5 + pressure) / overlap;
        // Dense emitters should add texture without whitening the whole scene.
        let transparency = (3. / overlap).min(1.);
        for v in &mut *vertices {
            let [seed, variation, age, ..] = v.uv_rect;
            let cooled = Vec3::from(soil.tint) * (0.77 + 0.34 * seed);
            // The procedural material reads heat from the spare tint alpha.
            // Optical density still comes from the particle's separate alpha.
            v.color = cooled.extend(heat).to_array();
            let width = v.size[0] + (12. + seed * 9.) * pressure * scale;
            v.size = [width * soil.spread, width * (0.85 + variation * 0.35)];
            v.position[2] += width * (0.12 + variation * 0.18) * pressure;
            v.alpha = load * v.alpha * (1. - age.clamp(0., 1.)).sqrt() * transparency + impulse;
            if let Some(level) = water {
                // Foam rises from the waterline, never from the submerged bed.
                // Coarse droplets make the brief vertical splash; the fine
                // fraction spreads as a lower mist sheet and outlives it.
                let splash = pressure * (0.62 + variation);
                let clearance = (v.position[2] - self.origin.z).max(0.);
                if seed < 0.55 {
                    v.position[2] = level + clearance + width * splash;
                    v.size = [width * 0.81, width * (1. + splash)];
                    v.color = [0.78, 0.91, 1., heat * heat];
                    v.alpha = (v.alpha + splash / overlap) * (1. - age * 2.8).max(0.);
                } else {
                    let drift = glam::Vec2::new(
                        v.position[0] - self.origin.x,
                        v.position[1] - self.origin.y,
                    );
                    let reach = width * (0.28 + 0.48 * age) * (0.5 + variation);
                    let direction = if drift.length_squared() > 0.001 {
                        drift.normalize()
                    } else {
                        glam::Vec2::from_angle(seed * std::f32::consts::TAU)
                    };
                    v.position[0] += direction.x * reach;
                    v.position[1] += direction.y * reach;
                    v.position[2] = level + clearance * 0.25 + width * (0.10 + 0.08 * variation);
                    v.size = [
                        width * (1.08 + 0.46 * age),
                        width * (0.22 + 0.16 * variation),
                    ];
                    v.color = [0.82, 0.94, 1., heat * heat * 0.4];
                    v.alpha = (v.alpha * (0.42 + 0.22 * variation) + splash * 0.22 / overlap)
                        * (1. - age * 1.25).max(0.);
                }
            }
            if water.is_none() && self.explosive {
                // Dust and grain-derived fines occupy the same air. Keep
                // the launch flash, then let the lighter fraction rise clear.
                let rise = 1. - (-t / 13.).exp();
                v.position[2] += rise * (4. + 11. * variation);
                v.alpha *= 1. - 0.54 * rise;
            }
            v.alpha *= coverage;
        }
        let Some(level) = water else {
            return Vec::new();
        };
        let mut generated = Vec::new();
        if let Some(foam) = self.water_foam(vertices, heat, scale) {
            generated.push(foam);
        }
        if let Some(mist) = self.water_mist(vertices, heat, scale) {
            generated.push(mist);
        }
        if let Some(ripple) = self.expanding_ripple(level, scale, coverage) {
            generated.push(ripple);
        }
        generated
    }

    /// Coarse foam keeps the sharp droplet detail that a smoke puff cannot
    /// provide. The soft blue smoke underneath remains the continuous volume;
    /// this layer is the bright, broken water material flying through it.
    fn water_foam(
        &self,
        vertices: &[ParticleVertex],
        heat: f32,
        scale: f32,
    ) -> Option<PreparedParticleBatch> {
        let strength = if self.explosive { 1. } else { 0.55 };
        let density = (0.42 + 0.30 * heat) * strength;
        let mut foam = Vec::new();
        for source in vertices.iter().filter(|v| v.uv_rect[0] < 0.55 && v.alpha > 0.005) {
            let seed = source.uv_rect[0];
            let variation = source.uv_rect[1];
            let mut v = *source;
            let scatter = seed * std::f32::consts::TAU + variation;
            v.position[0] += scatter.cos() * source.size[0] * 0.035;
            v.position[1] += scatter.sin() * source.size[0] * 0.035;
            v.position[2] += source.size[1] * (0.015 + 0.025 * variation);
            v.rotation += 0.9 * (variation - 0.5);
            v.uv_rect[0] = (seed + 0.37).fract();
            v.size = [
                source.size[0] * (0.58 + 0.20 * variation) * scale.sqrt(),
                source.size[1] * (0.66 + 0.18 * seed),
            ];
            v.color = [0.86, 1.0, 1.08, density];
            v.alpha *= 0.26 + 0.15 * variation;
            foam.push(v);
        }
        (!foam.is_empty()).then(|| PreparedParticleBatch {
            impact: None,
            plume_base: None,
            heat: None,
            emits_heat: false,
            shader_type: ParticleShaderType::Alpha,
            field: FieldShader::Spray {
                motion: 1.,
                density: 1.,
            },
            verify_artwork: true,
            texture_name: "EXWater04.tga".into(),
            vertices: foam,
        })
    }

    /// Fine droplets use the authored water-mist artwork instead of merely
    /// tinting the soil smoke blue. They inherit the deterministic emission
    /// phase and the coverage already applied to the coarse spray vertices.
    fn water_mist(
        &self,
        vertices: &[ParticleVertex],
        heat: f32,
        scale: f32,
    ) -> Option<PreparedParticleBatch> {
        let strength = if self.explosive { 1. } else { 0.55 };
        let density = (0.34 + 0.28 * heat) * strength;
        let mut mist = Vec::new();
        for source in vertices.iter().filter(|v| v.uv_rect[0] >= 0.55 && v.alpha > 0.005) {
            let seed = source.uv_rect[0];
            let variation = source.uv_rect[1];
            let mut v = *source;
            let scatter = seed * std::f32::consts::TAU + variation + 1.7;
            v.position[0] += scatter.cos() * source.size[0] * 0.030;
            v.position[1] += scatter.sin() * source.size[0] * 0.030;
            v.position[2] += source.size[0] * (0.025 + 0.035 * variation);
            v.rotation += 1.2 * (seed - 0.5);
            v.uv_rect[0] = (seed + 0.61).fract();
            v.size = [
                source.size[0] * (0.72 + 0.18 * variation) * scale.sqrt(),
                source.size[1] * (1.15 + 0.25 * seed),
            ];
            v.color = [0.88, 1.0, 1.04, density];
            v.alpha *= 0.24 + 0.13 * variation;
            mist.push(v);
        }
        (!mist.is_empty()).then(|| PreparedParticleBatch {
            impact: None,
            plume_base: None,
            heat: None,
            emits_heat: false,
            shader_type: ParticleShaderType::Alpha,
            field: FieldShader::Spray {
                motion: 1.,
                density: 1.,
            },
            verify_artwork: true,
            texture_name: "EXWater05.tga".into(),
            vertices: mist,
        })
    }

    /// A pressure ring belongs to the exposed water plane even when the
    /// explosion and its light are centered at the submerged bed. Expansion
    /// uses the emission clock, not a draw count or additional RNG.
    fn expanding_ripple(
        &self,
        level: f32,
        scale: f32,
        coverage: f32,
    ) -> Option<PreparedParticleBatch> {
        let wave_scale = if self.explosive { self.energy } else { 0.55 };
        let duration = 48. * wave_scale;
        let event_age = self.ticks as f32 / duration;
        if !(0. ..1.).contains(&event_age) {
            return None;
        }
        let strength = if self.explosive { 1. } else { 0.55 };
        let reach = (20. + 12. * scale) * wave_scale;
        let seed = (self.origin.x * 0.037 + self.origin.y * 0.051).rem_euclid(1.);
        let mut vertices = Vec::new();
        for lane in 0..2u32 {
            let lag = lane as f32 * 0.18;
            let age = ((event_age - lag) / (1. - lag)).clamp(0., 1.);
            let expansion = 1. - (1. - age).powi(2);
            let radius = reach * (0.16 + 0.84 * expansion);
            let fade_in = ((age / 0.08).min(1.)).powi(2) * (3. - 2. * (age / 0.08).min(1.));
            // The ripple shader and additive blend both apply coverage. Keep
            // the peak near one and use a slower optical decay so the expanding
            // crest remains a water highlight rather than disappearing mid-ring.
            let alpha = coverage
                * strength
                * if lane == 0 { 0.95 } else { 0.62 }
                * fade_in
                * (1. - age).powf(0.9);
            if alpha <= 0.005 {
                continue;
            }
            vertices.push(ParticleVertex {
                position: [
                    self.origin.x,
                    self.origin.y,
                    level + 0.12 + lane as f32 * 0.025,
                ],
                size: [radius * 2., radius * 2.],
                color: [1.60, 1.90, 2.20, 1.],
                uv_rect: [
                    (seed + lane as f32 * 0.31).fract(),
                    0.5 + lane as f32 * 0.11,
                    age,
                    coverage,
                ],
                rotation: seed * std::f32::consts::TAU + lane as f32 * 0.7,
                alpha,
                billboard: 0.,
                ..Default::default()
            });
        }
        (!vertices.is_empty()).then(|| PreparedParticleBatch {
            impact: None,
            plume_base: None,
            heat: None,
            emits_heat: false,
            shader_type: ParticleShaderType::Additive,
            field: FieldShader::Ripple {
                motion: 1.,
                density: 1.,
            },
            verify_artwork: true,
            texture_name: "EXShockWav.tga".into(),
            vertices,
        })
    }
}

// Express travel in the spun sprite's UV axes (V down). Both the hot grains
// and spark trails follow the projected motion of their own physical body.
pub(super) fn sprite_travel(uniforms: &ParticleUniforms, angle: f32, travel: Vec3) -> glam::Vec2 {
    let view = glam::Mat4::from_cols_array_2d(&uniforms.view_matrix);
    let v = view.transform_vector3(travel).truncate();
    let (s, c) = angle.sin_cos();
    glam::Vec2::new(c * v.x + s * v.y, s * v.x - c * v.y)
}

pub(super) fn heat_grain(
    v: &mut ParticleVertex,
    p: &Particle,
    uniforms: &ParticleUniforms,
    age: u32,
) {
    heat_solid(v, p, uniforms, age, true);
}

pub(super) fn heat_fragment(
    v: &mut ParticleVertex,
    p: &Particle,
    uniforms: &ParticleUniforms,
    age: u32,
) {
    heat_solid(v, p, uniforms, age, false);
}

fn heat_solid(
    v: &mut ParticleVertex,
    p: &Particle,
    uniforms: &ParticleUniforms,
    age: u32,
    rising_only: bool,
) {
    // Only a few fast flecks catch the flash. Seed and velocity select them
    // without adding another emitter or consuming simulation randomness. Soil
    // is heated by its upward launch; metal is already hot from the impact and
    // commonly ricochets sideways, so its speed in any direction counts.
    let seed = v.uv_rect[0];
    if seed < 0.68 || p.resting_normal.is_some() || age >= 15
        || (rising_only && p.velocity.z <= 0.)
    {
        return;
    }
    let travel = sprite_travel(uniforms, v.rotation, p.position - p.last_position);
    let cooling = (1. - age as f32 / (8. + 7. * seed)).max(0.);
    let speed = if rising_only { p.velocity.z } else { p.velocity.length() };
    let heat = cooling * (speed * 0.8).min(1.) * travel.length().min(1.);
    if heat > 0. {
        v.uv_rect[2] = travel.y.atan2(travel.x);
        // Alpha above one encodes transient emission. Cold grains still
        // have normal coverage in the legacy untextured-map fallback.
        v.color[3] = 1. + heat;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::particle_system::ParticleInfo;

    #[test]
    fn incandescent_grain_tracks_projected_travel_then_cools() {
        let mut p = Particle::new(&ParticleInfo::default(), 1, 0);
        p.position = Vec3::new(0., 2., 3.);
        p.velocity = p.position;
        let sample = |p: &Particle, age, angle| {
            let mut v = ParticleVertex {
                color: [1.; 4],
                uv_rect: [0.9, 0., 0., 1.],
                rotation: angle,
                ..Default::default()
            };
            heat_grain(&mut v, p, &ParticleUniforms::default(), age);
            (v.color[3], v.uv_rect[2])
        };
        let (hot, orientation) = sample(&p, 1, 0.);
        assert!(hot > sample(&p, 8, 0.).0);
        assert!((orientation + std::f32::consts::FRAC_PI_2).abs() < 0.001);
        assert!(sample(&p, 1, std::f32::consts::FRAC_PI_2).1.abs() < 0.001);
        assert_eq!(sample(&p, 15, 0.).0, 1.);
        p.resting_normal = Some(Vec3::Z);
        assert_eq!(sample(&p, 2, 0.).0, 1.);
        p.resting_normal = None;
        p.velocity.z = -1.;
        assert_eq!(sample(&p, 2, 0.).0, 1.);
    }

    #[test]
    fn water_impact_separates_foam_droplets_from_lingering_mist() {
        let dust = ImpactDust {
            origin: Vec3::ZERO,
            ticks: 6,
            explosive: true,
            energy: 1.,
        };
        let vertex = |seed, particle_age| ParticleVertex {
            position: [2., 0., 11.],
            size: [8., 8.],
            color: [0.5, 0.5, 0.5, 1.],
            uv_rect: [seed, 0.4, particle_age, 1.],
            alpha: 0.6,
            billboard: 1.,
            ..Default::default()
        };
        let mut vertices = vec![vertex(0.2, 0.2), vertex(0.8, 0.2)];
        let generated = dust.apply(&mut vertices, 1., 1., &|_| (ImpactSurface::Sand, Some(10.)));
        assert_eq!(generated.len(), 3);
        assert_eq!(generated[0].texture_name, "EXWater04.tga");
        assert_eq!(generated[1].texture_name, "EXWater05.tga");
        assert_eq!(generated[2].texture_name, "EXShockWav.tga");
        assert_eq!(generated[0].vertices.len(), 1);
        assert_eq!(generated[1].vertices.len(), 1);
        let mut vertices = vec![vertex(0.2, 0.45), vertex(0.8, 0.45)];
        let generated = dust.apply(&mut vertices, 1., 1., &|_| (ImpactSurface::Sand, Some(10.)));
        assert_eq!(generated.len(), 2, "expired droplets do not retain an empty foam batch");
        assert_eq!(generated[0].texture_name, "EXWater05.tga");
        assert_eq!(generated[1].texture_name, "EXShockWav.tga");
        let droplet = vertices[0];
        let mist = vertices[1];
        assert!(droplet.position[2] > mist.position[2]);
        assert!(mist.size[0] > droplet.size[0]);
        assert!(mist.size[1] < droplet.size[1] * 0.5);
        assert_eq!(droplet.alpha, 0.);
        assert!(mist.alpha > 0., "fine mist should outlive the splash");
    }

    #[test]
    fn incandescent_metal_counts_horizontal_ricochets() {
        let mut p = Particle::new(&ParticleInfo::default(), 1, 0);
        p.last_position = Vec3::new(0., 0., 3.);
        p.position = Vec3::new(2., 0., 3.);
        p.velocity = Vec3::new(2., 0., 0.);
        let mut v = ParticleVertex {
            color: [1.; 4],
            uv_rect: [0.9, 0., 0., 1.],
            ..Default::default()
        };
        heat_grain(&mut v, &p, &ParticleUniforms::default(), 1);
        assert_eq!(v.color[3], 1.);
        heat_fragment(&mut v, &p, &ParticleUniforms::default(), 1);
        assert!(v.color[3] > 1.);
    }
    #[test]
    fn coincident_shard_showers_thin_while_distant_or_cold_ones_keep_every_shard() {
        use generals_sim::material::Material;
        let shower = |origin: Vec3, burst_age| PreparedParticleBatch {
            impact: Some(Impact::Fragment { max_size: 4., material: Material::Concrete, origin, burst_age, energy: 1. }),
            plume_base: None,
            heat: None,
            emits_heat: false,
            shader_type: ParticleShaderType::Alpha,
            field: FieldShader::Plume { motion: 1., density: 1. },
            verify_artwork: false,
            texture_name: String::new(),
            vertices: (0..20)
                .map(|i| ParticleVertex {
                    position: origin.to_array(),
                    size: [3., 3.],
                    color: [0.5, 0.5, 0.5, 1.],
                    uv_rect: [i as f32 / 19., 0.5, 0., 1.],
                    ..Default::default()
                })
                .collect(),
        };
        let shards = |batches: Vec<PreparedParticleBatch>| {
            let field = Overlap::collect(&batches);
            let mut first = batches[0].clone();
            first.resolve_impact(field.neighbors(&first), &|_| (ImpactSurface::Concrete, None));
            first.vertices.len()
        };
        let one = shards(vec![shower(Vec3::ZERO, Some(3))]);
        let salvo = shards(vec![shower(Vec3::ZERO, Some(3)); 4]);
        assert_eq!(one, 20);
        assert!(salvo < one && salvo >= 7, "{salvo}");
        let apart = vec![shower(Vec3::ZERO, Some(3)), shower(Vec3::X * 200., Some(3))];
        assert_eq!(shards(apart), 20);
        assert_eq!(shards(vec![shower(Vec3::ZERO, None); 4]), 20, "gentle debris is not a blast");
    }

    #[test]
    fn harder_blasts_throw_bigger_debris_and_taller_sand_columns() {
        use generals_sim::material::Material;
        let grain = |seed: f32| ParticleVertex {
            position: [4., 2., 9.],
            size: [3., 3.],
            color: [0.5, 0.5, 0.5, 1.],
            uv_rect: [seed, 0.5, 0., 1.],
            alpha: 1.,
            ..Default::default()
        };
        let sand = Soil::at(ImpactSurface::Sand);
        let width = |energy| {
            let mut v = [grain(0.4)];
            sand.grains(&mut v, None, energy);
            v[0].size[0]
        };
        assert!(width(1.5) > width(1.) && width(1.) > width(0.6));
        let shard = |energy| {
            let mut v = [grain(0.4)];
            fragments(&mut v, 4., Material::Concrete, energy);
            v[0].size[0]
        };
        assert!(shard(1.5) > shard(1.));
        let column = |surface, energy| {
            let cloud = Soil::at(surface)
                .entrained_dust(&[grain(0.3), grain(0.7)], Vec3::ZERO, 30, 1., 1., energy)
                .unwrap();
            cloud.vertices.iter().map(|v| v.position[2]).fold(0., f32::max)
        };
        let sand_gain = column(ImpactSurface::Sand, 1.5) / column(ImpactSurface::Sand, 1.);
        let turf_gain = column(ImpactSurface::Turf, 1.5) / column(ImpactSurface::Turf, 1.);
        assert!(sand_gain > turf_gain && turf_gain > 1., "{sand_gain} {turf_gain}");
        let mut info = ParticleSystemInfo::default();
        info.burst_count.min = 12.;
        info.burst_count.max = 12.;
        assert_eq!(burst_energy(&info), 1.);
        info.burst_count.max = 400.;
        assert_eq!(burst_energy(&info), 1.6);
    }
}
