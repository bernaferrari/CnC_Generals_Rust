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
            if !dust && !matches!(batch.field, FieldShader::Plume { .. }) {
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
            let spread = 1. + 1.4 * (1. - (-2.5 * t).exp());
            let phase = (source.seed % 1024) as f32 * 0.381966;
            for lane in 0..16u32 {
                let seed = (lane as f32 * 0.618034 + phase).rem_euclid(1.);
                let ring = if lane < 4 { 0.25 } else { 0.7 + 0.3 * seed };
                let ray = Vec2::from_angle((lane as f32 + seed) * std::f32::consts::TAU / 16.);
                let drift = ground.wind * (source.age * 0.4);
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
        }
        if vertices.is_empty() {
            return;
        }
        let cloud = PreparedParticleBatch {
            heat: None,
            impact: None,
            plume_base: None,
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
        }
    }

    fn batch(impact: Option<impact::Impact>, age: f32) -> PreparedParticleBatch {
        PreparedParticleBatch {
            heat: None,
            impact,
            plume_base: None,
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
        CollapseDust { center: Vec2::new(100., 50.), ground: 4., radius: 30., age, seed: 7 }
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
}
