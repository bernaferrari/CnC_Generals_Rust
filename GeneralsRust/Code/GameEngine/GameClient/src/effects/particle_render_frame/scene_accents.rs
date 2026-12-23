//! Short-lived dynamic light and heat-haze accent selection for prepared batches.

use super::*;

impl ParticleRenderer {
    /// Main camera only. Resolve texture overrides before lighting the world,
    /// using the same upload cache as the later sprite draw.
    pub fn scene_accents(
        &mut self,
        frame: &mut ParticleRenderFrame,
        mirror: Option<&mut ParticleRenderFrame>,
        authored: &[crate::fx_list::DisplayDynamicLight],
        tick: u32,
        heat: bool,
    ) -> Vec<crate::fx_list::DisplayDynamicLight> {
        let lights = frame.scene_accents(authored, tick, heat, |name| {
            self.is_retail_field_texture_loaded(name)
        });
        // A reflected particle receives the same world light. Do not emit
        // another flash, reselect sources or duplicate heat distortion.
        if let Some(mirror) = mirror {
            mirror.scatter = frame.scatter;
        }
        lights
    }
}

impl ParticleRenderFrame {
    pub(super) fn scene_accents(
        &mut self,
        authored: &[crate::fx_list::DisplayDynamicLight],
        tick: u32,
        heat: bool,
        mut retail: impl FnMut(&str) -> bool,
    ) -> Vec<crate::fx_list::DisplayDynamicLight> {
        use crate::fx_list::DisplayDynamicLight;
        use crate::effects::heat_haze::HeatHazeSmudge;
        let mut lights: Vec<DisplayDynamicLight> = Vec::new();
        if heat && let Some(gas) = &self.gas {
            self.heat_smudges.extend(gas.rising_heat(tick));
        }
        let heat_limit = self.heat_smudges.len() + 12;
        // Bound synthetic emitters separately from the authored scene.
        const MAX_ACCENTS: usize = 12;
        for batch in &self.batches {
            let fireball = batch.field == FieldShader::Fireball;
            let burst = fireball || matches!(batch.field, FieldShader::Burst { .. });
            // Shared combustion materials used to glow without lighting the
            // ground or their own smoke. Exclude additive fog conversions.
            let combustion = batch.emits_heat && matches!(batch.field, FieldShader::Combustion { .. });
            let procedural = fireball && !batch.verify_artwork;
            let luminous = (procedural || batch.verify_artwork)
                && (burst || combustion || matches!(batch.field, FieldShader::Flame { .. }));
            let shimmer = heat && (batch.heat.is_some() || (burst && batch.verify_artwork)) && self.heat_smudges.len() < heat_limit;
            if !(shimmer || (luminous && lights.len() < MAX_ACCENTS)) || (!procedural && !retail(&batch.texture_name)) {
                continue;
            }
            // One representative per emitter. Old, transparent debris cannot
            // keep a flash alive. No scene tick, snapshot or RNG is consumed.
            let Some((v, strength)) = batch.vertices.iter().filter_map(|v| {
                let age = v.uv_rect[2].clamp(0., 1.);
                let envelope = if burst {
                    (1. - age * 1.8).max(0.).powi(2)
                } else if combustion {
                    (1. - age).powi(2)
                } else {
                    1.
                };
                // W3D additive emitters animate RGB and can leave all alpha keys zero.
                let power = v.color[0] * envelope * if procedural { v.alpha } else if burst { 1. } else { v.color[3] };
                (v.size[0].is_finite() && v.size[0] > 0. && Vec3::from(v.position).is_finite()
                    && power.is_finite() && power > 0.015).then_some((v, power.min(1.)))
            }).max_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
            let mut composed = *v;
            batch.compose_vertex(&mut composed);
            let v = &composed;
            let mut pos = Vec3::from(v.position);
            let phase = tick as f32 * 0.32 + pos.x * 0.077 + pos.y * 0.09;
            if shimmer {
                let jet = batch.heat == Some(HeatSource::Jet);
                let size = (v.size[0] * 1.8).clamp(4., if fireball { 96. } else { 34. });
                let center = if jet { pos } else { pos + Vec3::Z * (size * 0.37) };
                self.heat_smudges.push(HeatHazeSmudge {
                    world_pos: center.to_array(), size,
                    offset: [0.057 * phase.sin(), 0.035 * phase.cos()],
                    opacity: strength * if jet { 0.32 } else { 0.22 },
                });
            }
            if !luminous || lights.len() >= MAX_ACCENTS { continue; }
            let range = if fireball { (v.size[0] * 3.2).clamp(88., 280.) }
                        else if burst || combustion { (v.size[0] * 2.4).clamp(28., 96.) }
                        else { (v.size[0] * 1.7).clamp(22., 52.) };
            pos.z += range * 0.12;
            if authored.iter().chain(&lights).any(|l| l.enabled &&
                Vec3::from(l.pos).distance(pos) < 0.42 * range.min(l.far_atten_end)) {
                continue;
            }
            let tint = if fireball {
                Vec3::new(1., 0.87, 0.65).lerp(Vec3::new(0.86, 0.32, 0.09), 1. - strength)
            } else if burst || combustion { Vec3::new(0.64, 0.32, 0.11) }
                else { Vec3::new(0.21, 0.085, 0.023) * (0.91 + 0.09 * phase.sin()) };
            let color = (tint * strength).to_array();
            lights.push(DisplayDynamicLight {
                pos: pos.to_array(), color, far_atten_start: range * 0.18,
                far_atten_end: range, increase_frames: 0, decay_frames: 0,
                cur_increase_frames: 0, cur_decay_frames: 0,
                target_color: color, target_far_atten_end: range,
                decay_range: false, decay_color: false, far_attenuation: true, enabled: true,
            });
        }
        // Use the same short-lived lights as the terrain. Rebuild on every
        // submission so paused frames and camera changes never accumulate tint.
        self.scatter = SurfacePulses::collect(authored.iter().chain(&lights), self.uniforms.camera_position);
        lights
    }
}
