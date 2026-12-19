//! Post-collection view preferences, impact response, contact softening, and accessors.

use super::*;

impl ParticleRenderFrame {
    /// Apply accessibility and display preferences to this view only. The
    /// simulation, replay state and the mod's authored template are unchanged.
    pub fn apply_sprite_preferences(&mut self, original: bool, gentle: bool) {
        if !original {
            // Hot additive trails carry the previous endpoint RGB in
            // contact_plane.xyz; reserve w for their shared exposure. Classic
            // restoration below returns the whole lane to its neutral plane.
            let is_contrail = |batch: &PreparedParticleBatch| {
                batch.field == FieldShader::Trail
                    && batch.shader_type == ParticleShaderType::Additive
                    && batch.texture_name.eq_ignore_ascii_case("EXContrail.tga")
                    && !batch.vertices.is_empty()
            };
            let count = self.batches.iter().filter(|batch| is_contrail(batch)).count();
            if count > 0 {
                let exposure = if gentle {
                    0.52
                } else {
                    1.0 - 0.42 * ((count.saturating_sub(4) as f32) / 16.).min(1.)
                };
                for batch in self.batches.iter_mut().filter(|batch| is_contrail(batch)) {
                    for vertex in &mut batch.vertices {
                        vertex.contact_plane[3] = exposure;
                    }
                }
            }
        }
        if !original && !gentle {
            return;
        }
        for batch in &mut self.batches {
            if batch.field == FieldShader::Classic {
                continue;
            }
            if original {
                let ribbon = batch.shader_type == ParticleShaderType::Additive && batch.field == FieldShader::Trail;
                batch.field = FieldShader::Classic;
                batch.verify_artwork = false;
                let impact = batch.impact.take();
                for vertex in &mut batch.vertices {
                    vertex.uv_rect = [0., 0., 1., 1.];
                    if ribbon { vertex.contact_plane = [0., 0., 0., 1.]; }
                    if impact.is_some() {
                        vertex.color[3] = 1.;
                        vertex.contact_plane = [0., 0., 0., 1.];
                    }
                }
            } else if !matches!(batch.field, FieldShader::Trail | FieldShader::VolumeGlow) {
                if let Some(Impact::Dust(dust)) = &mut batch.impact {
                    dust.explosive = false;
                }
                if let Some(Impact::Grains { burst_age, .. } | Impact::Fragment { burst_age, .. }) = &mut batch.impact {
                    *burst_age = None;
                }
                for vertex in &mut batch.vertices {
                    if matches!(batch.impact, Some(Impact::Grains { .. }) | Some(Impact::Fragment { .. })) {
                        vertex.color[3] = 1.;
                    } else if matches!(batch.field, FieldShader::Burst { .. } | FieldShader::Fireball) {
                        // Gentle effects attenuate the flash without prolonging it.
                        vertex.uv_rect[3] *= 0.65;
                    } else {
                        vertex.uv_rect[2] *= 0.25;
                    }
                }
            }
        }
    }

    /// One terrain lookup per emitter. Dirt keeps its launch material as
    /// it crosses a tile boundary. Never recolor fire or collapse smoke.
    pub fn apply_impact_surfaces(
        &mut self,
        sample: impl Fn(f32, f32) -> crate::terrain::scorch_mesh::ImpactSurface,
    ) {
        self.apply_impact_contacts(|pos| (sample(pos.x, pos.y), None));
    }

    /// Receives Z-up launch points so an intact deck can cover water below it.
    pub fn apply_impact_contacts(
        &mut self,
        sample: impl Fn(Vec3) -> (crate::terrain::scorch_mesh::ImpactSurface, Option<f32>),
    ) {
        let field = impact::Overlap::collect(&self.batches);
        for i in 0..self.batches.len() {
            let batch = &mut self.batches[i];
            for cloud in batch.resolve_impact(field.neighbors(batch), &sample) {
                self.particles_rendered += cloud.vertices.len();
                self.batches.push(cloud);
            }
        }
    }

    /// Heightmap-only callers have no water or elevated support layers.
    pub fn soften_ground_contacts(&mut self, mut sample: impl FnMut(f32, f32) -> (f32, [f32; 3])) {
        self.soften_surface_contacts(|p| {
            let (height, normal) = sample(p.x, p.y);
            crate::effects::particle_manager::ParticleSurface {
                height, normal: Vec3::from(normal), water: None,
            }
        });
    }

    /// Sample the final Z-up position after wind displacement. Use the same
    /// deck, wall and submerged floor selection as falling particles.
    pub fn soften_surface_contacts(
        &mut self,
        mut sample: impl FnMut(Vec3) -> crate::effects::particle_manager::ParticleSurface,
    ) {
        if self.uniforms.source_z_up == 0 {
            return;
        }
        for batch in &mut self.batches {
            let impact = batch.shader_type == ParticleShaderType::Additive
                && matches!(batch.field,
                    FieldShader::Fireball | FieldShader::Burst { .. } | FieldShader::Combustion { .. } | FieldShader::Glow { .. });
            if batch.shader_type != ParticleShaderType::Alpha && !impact {
                continue;
            }
            let solid = batch.solid_grains();
            for vertex in &mut batch.vertices {
                if vertex.billboard < 0.5 {
                    continue;
                }
                if batch.impact.is_some() && vertex.contact_plane[2] > 0.
                    && matches!(batch.field, FieldShader::Grit { .. })
                {
                    vertex.billboard = 0.;
                    vertex.position[2] += 0.06;
                    if !solid {
                        let patch = 2.2 + 2.6 * vertex.uv_rect[1];
                        let width = vertex.size[0].clamp(patch, 2. * patch);
                        vertex.size = [width, width * 0.78];
                        vertex.uv_rect[2] = 0.;
                        vertex.uv_rect[3] *= 0.82;
                    }
                    continue;
                }
                let z = vertex.position[2];
                let surface = sample(Vec3::from(vertex.position));
                let (height, normal) = if solid {
                    (surface.height, surface.normal)
                } else {
                    surface.air_boundary()
                };
                let [nx, ny, nz] = normal.to_array();
                if nz > 0.1 && height.is_finite() && nx.is_finite() && ny.is_finite() {
                    if solid {
                        // Keep the solid center above the surface during a bounce.
                        let radius = vertex.size[1] * 0.11;
                        vertex.position[2] += radius;
                        let inv = (0.45 * radius).recip();
                        vertex.contact_plane = [nx * inv, ny * inv, nz * inv,
                            (z + radius - height) * nz * inv];
                        continue;
                    }
                    // Local plane with upward normal. Interpolate distance,
                    // then evaluate smoothstep per pixel, even on rotated puffs.
                    // A collapse can expand past 120 units. A seven-unit
                    // fade leaves a stack of visible cut lines across it.
                    let band = if matches!(batch.field, FieldShader::Grit { .. }
                        | FieldShader::Plume { .. } | FieldShader::DustFront
                        | FieldShader::Column | FieldShader::Crown)
                    {
                        36.
                    } else {
                        7.
                    };
                    let inv = (vertex.size[1] * 0.24).clamp(0.4, band).recip();
                    vertex.contact_plane = [nx * inv, ny * inv, nz * inv, (z - height) * nz * inv];
                }
            }
        }
    }

    /// Apply the same clip transform as decals and heat haze after scene culling.
    pub fn set_attachment_projection(&mut self, projection: [[f32; 4]; 4]) {
        self.uniforms.projection_matrix = projection;
    }

    pub fn needs_soft_depth(&self) -> bool {
        self.batches.iter().any(|b| b.field != FieldShader::Classic
            && matches!(b.shader_type, ParticleShaderType::Alpha | ParticleShaderType::Additive)
            && b.vertices.iter().any(|v| v.billboard > 0.5))
    }

    pub fn preloaded_texture_assets(&self) -> &[String] {
        &self.preloaded_texture_assets
    }
    pub(crate) fn with_preloaded_texture_assets(mut self, names: Arc<[String]>) -> Self {
        self.preloaded_texture_assets = names;
        self
    }
}
