use super::*;
use crate::terrain::terrain_visual::SurfaceAirflow;

impl ParticleRenderFrame {
    /// Offset the disposable render sample, never the emitter or simulation.
    /// Legacy particles are Z-up, while visible disturbance sources are Y-up.
    pub fn apply_airflow(&mut self, air: &SurfaceAirflow) {
        use glam::Vec2;
        if self.uniforms.source_z_up == 0 || air.is_still() {
            return;
        }
        for batch in &mut self.batches {
            let flame = matches!(batch.field, FieldShader::Flame { .. });
            if !flame && !matches!(batch.field, FieldShader::Plume { .. }) {
                continue;
            }
            for v in &mut batch.vertices {
                if v.billboard <= 0.5 {
                    continue;
                }
                let [x, y, height] = v.position;
                let flow = air.velocity(Vec2::new(x, y), height);
                let age = v.uv_rect[2].clamp(0., 1.);
                let response = if flame { 0.08 } else { 0.85 };
                let drift = flow * (response * age * v.size[0].min(38.));
                v.position[0] += drift.x;
                v.position[1] += drift.y;
            }
        }
    }

    /// Evaluate a staggered stream of low puffs from the frozen simulation
    /// clock. Probe each pickup point separately so a coastline can split
    /// one rotor disc between spray and dry dust.
    pub fn lift_surface_dust(
        &mut self,
        air: &SurfaceAirflow,
        sample: impl Fn(f32, f32) -> Option<(f32, crate::terrain::scorch_mesh::ImpactSurface)>,
    ) {
        use crate::terrain::scorch_mesh::ImpactSurface;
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
                let Some((ground, surface)) = sample(origin.x, origin.y) else {
                    continue;
                };
                let (tint, load) = match surface {
                    ImpactSurface::Sand => ([0.86, 0.66, 0.41], 0.51),
                    ImpactSurface::Snow => ([0.85, 0.91, 1.0], 0.42),
                    ImpactSurface::Soil => ([0.53, 0.38, 0.25], 0.23),
                    ImpactSurface::Turf | ImpactSurface::Stone => continue,
                };
                // Same vertical reach as the positive wakes in water_swell.
                let gap = altitude - ground;
                let pressure = SurfaceAirflow::clearance(gap, radius);
                if pressure <= 0. {
                    continue;
                }
                let travel = age * (2. - age);
                let pos = origin
                    + radius * (ray * (travel * 0.72 * pressure.sqrt()) + air.wind * age * 0.55);
                let Some((floor, _)) = sample(pos.x, pos.y) else {
                    continue;
                };
                let width = radius * (0.29 + 0.57 * travel);
                let lift = radius * pressure * (0.035 + 0.32 * age * (1. - age));
                vertices.push(ParticleVertex {
                    position: [pos.x, pos.y, floor + lift],
                    size: [width, width * 0.51],
                    color: [tint[0], tint[1], tint[2], 1.],
                    uv_rect: [seed, lane as f32 / 6., age, 1.],
                    alpha: load * pressure * 4. * age * (1. - age),
                    billboard: 1.,
                    ..Default::default()
                });
            }
        }
        if vertices.is_empty() {
            return;
        }
        self.particles_rendered += vertices.len();
        self.batches.push(PreparedParticleBatch {
            heat: None,
            impact_origin: None,
            emits_heat: false,
            shader_type: ParticleShaderType::Alpha,
            field: FieldShader::Plume {
                motion: 1.,
                density: 1.,
            },
            verify_artwork: false,
            texture_name: "EXSmokePuff.tga".into(),
            vertices,
        });
    }
}
