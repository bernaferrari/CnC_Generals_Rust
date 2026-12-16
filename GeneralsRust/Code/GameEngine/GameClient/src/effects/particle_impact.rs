//! Surface response for material thrown up by impacts and rotor wash.
use super::*;
use crate::terrain::scorch_mesh::ImpactSurface;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Impact {
    Burst { structure: bool },
    Composed { scale: f32, lift: f32 },
    Grains { origin: Vec3, burst_age: Option<u32> },
    Dust(ImpactDust),
    Metal { max_size: f32 },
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
    ) -> Option<Self> {
        let mut spray = None;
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
            Some(Impact::Grains { origin, burst_age }) => {
                let (surface, water) = sample(origin);
                let soil = Soil::at(surface);
                if let Some(age) = burst_age.filter(|_| water.is_none()) {
                    spray = soil.entrained_dust(&self.vertices, origin, age, scale, coverage);
                }
                soil.grains(&mut self.vertices, water);
                Some(Impact::Solid)
            }
            Some(Impact::Dust(dust)) => {
                dust.apply(&mut self.vertices, scale, coverage, sample);
                Some(Impact::Suspended)
            }
            Some(Impact::Metal { max_size }) => {
                metal_fragments(&mut self.vertices, max_size);
                Some(Impact::Solid)
            }
            ready => ready,
        };
        spray
    }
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
            Impact::Grains { origin, burst_age: Some(age) } => (origin, plume_phase(age) / 0.8),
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

// The authored debris bitmap represents a cluster of dirt. For a metal
// source, each simulated particle instead becomes one bounded shard. Its
// cool temper color keeps a blue edge; selected fast particles carry the
// transient ember encoding already understood by the grain shader.
fn metal_fragments(vertices: &mut [ParticleVertex], max_size: f32) {
    for v in vertices {
        let [seed, fine, ..] = v.uv_rect;
        let cap = if max_size > 0. { max_size } else { v.size[0] };
        let source_width = v.size[0].clamp(0.1, cap);
        let width = source_width.sqrt() * (0.95 + 0.35 * seed) * (1.12 - 0.28 * fine);
        let aspect = 0.30 + 0.32 * fine;
        v.size = [width, width * aspect];
        let authored = (v.color[0] + v.color[1] + v.color[2]) / 3.;
        let exposure = 0.58 + 0.42 * authored.clamp(0., 1.);
        let albedo = generals_sim::material::Material::Metal.props().albedo;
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
            center.z = origin.z + height * (1. - lift) + lift * (8. + 38. * fine)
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

    pub(super) fn grains(&self, vertices: &mut [ParticleVertex], water: Option<f32>) {
        for v in vertices {
            // Finer particles experience more drag and have a smaller silhouette.
            let [seed, fine, ..] = v.uv_rect;
            let clod = if water.is_none() { (self.pickup + self.sod) * (1. - fine).powi(2) } else { 0. };
            let width = self.spread * (3.9 - 1.85 * fine + 1.35 * clod) * (1. - 0.18 * self.shard);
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
        Some(Self {
            origin: pos,
            ticks,
            explosive: !system
                .template()
                .name()
                .eq_ignore_ascii_case("InfantryMortarDust"),
        })
    }

    pub(super) fn apply(
        self,
        vertices: &mut [ParticleVertex],
        scale: f32,
        coverage: f32,
        sample: &impl Fn(Vec3) -> (ImpactSurface, Option<f32>),
    ) {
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
        for v in vertices {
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
                let splash = pressure * (0.62 + variation);
                let clearance = (v.position[2] - self.origin.z).max(0.);
                v.position[2] = level + clearance + width * splash;
                v.size = [width * 0.81, width * (1. + splash)];
                v.color = [0.78, 0.91, 1., heat * heat];
                v.alpha = (v.alpha + splash / overlap) * (1. - age * 2.8).max(0.);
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
}
