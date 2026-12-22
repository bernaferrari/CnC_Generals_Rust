use super::*;

pub(super) fn bgra_u32_to_rgba_f32(packed: u32) -> [f32; 4] {
    let b = (packed & 0xFF) as f32 / 255.0;
    let g = ((packed >> 8) & 0xFF) as f32 / 255.0;
    let r = ((packed >> 16) & 0xFF) as f32 / 255.0;
    let a = ((packed >> 24) & 0xFF) as f32 / 255.0;
    [r, g, b, a]
}

pub(super) fn rgba_f32_to_bgra_u32(color: [f32; 4]) -> u32 {
    let r = (color[0].clamp(0.0, 1.0) * 255.0) as u32;
    let g = (color[1].clamp(0.0, 1.0) * 255.0) as u32;
    let b = (color[2].clamp(0.0, 1.0) * 255.0) as u32;
    let a = (color[3].clamp(0.0, 1.0) * 255.0) as u32;
    b | (g << 8) | (r << 16) | (a << 24)
}

impl ChunkLightBounds {
    pub(in crate::terrain) fn ground_extent(&self) -> ([f32; 2], [f32; 2]) {
        ([self.min[0], self.min[1]], [self.max[0], self.max[1]])
    }

    /// Same mesh bounds used for lighting, converted from map XY + height
    /// back to render XZ + Y. Allow room for wind-blown tips and relief.
    /// Return the largest possible projected vertical scale for any point
    /// in the box, or None if the whole box is outside the frustum.
    pub(in crate::terrain) fn projected_scale(&self, vp: &Mat4) -> Option<f32> {
        let render = |[x, z, y]: [f32; 3]| Vec3::new(x, y, z);
        let lo = render(self.min);
        let hi = render(self.max);
        let center = *vp * ((lo + hi) * 0.5).extend(1.);
        let half = (hi - lo) * 0.5 + Vec3::splat(8.);
        let radius = vp.x_axis.abs() * half.x
            + vp.y_axis.abs() * half.y
            + vp.z_axis.abs() * half.z;
        let w = center.w + radius.w;
        // Conservative even for boxes straddling the near plane.
        if (center.truncate().abs() - radius.truncate()).max_element() > w {
            return None;
        }
        // The nearest corner bounds all triangle centers, including those
        // straddling the near plane. Use the shader's clip.w floor.
        Some(vp.y_axis.y.abs() / (center.w - radius.w).max(0.001))
    }

    pub(in crate::terrain) fn new(vertices: &[TerrainVertex]) -> Option<Self> {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for vertex in vertices {
            let [x, height, y] = vertex.position;
            for (axis, coordinate) in [x, y, height].into_iter().enumerate() {
                if !coordinate.is_finite() {
                    return None;
                }
                min[axis] = min[axis].min(coordinate);
                max[axis] = max[axis].max(coordinate);
            }
        }
        (!vertices.is_empty()).then_some(Self { min, max })
    }

    pub(in crate::terrain) fn can_be_lit_by(&self, light: &DisplayDynamicLight) -> bool {
        if !light.enabled || !light.far_attenuation || light.far_atten_start < 0.1 {
            return false;
        }
        if !light.far_atten_end.is_finite() || !light.pos.iter().all(|value| value.is_finite()) {
            return true;
        }
        let [dx, dy, dz] = std::array::from_fn(|axis| {
            let center = light.pos[axis];
            center.clamp(self.min[axis], self.max[axis]) - center
        });
        // Match do_the_dynamic_light's distance and far-radius cutoff.
        (dx * dx + dy * dy + dz * dz).sqrt() < light.far_atten_end
    }
}

impl ChunkLightMode {
    pub(in crate::terrain) fn for_scene(bounds: Option<&ChunkLightBounds>, lights: &[DisplayDynamicLight]) -> Self {
        if lights.is_empty() {
            Self::Static
        } else if bounds.is_some_and(|bounds| !lights.iter().any(|light| bounds.can_be_lit_by(light))) {
            Self::Quantized
        } else {
            Self::PossiblyLit
        }
    }

}

/// C++ `BaseHeightMapRenderObjClass::getStaticDiffuse` analog.
/// Sums clamped N·L diffuse over all global lights like `doTheLight`
/// (`BaseHeightMap.cpp:491-566`), plus a Rust-only 0.35 floor.
pub(super) fn static_diffuse_from_normal(normal: Vec3, lighting: &TerrainStaticLighting) -> [f32; 4] {
    let mut color = super::super::terrain_visual::TerrainVisualImpl::terrain_static_diffuse_from_normal(
        normal,
        &lighting.lights,
        lighting.ambient,
    );
    color[0] = color[0].max(COLOR_FLOOR);
    color[1] = color[1].max(COLOR_FLOOR);
    color[2] = color[2].max(COLOR_FLOOR);
    color
}

impl TerrainChunk {
    /// C++ per-vertex dynamic light bake (`doTheDynamicLight`) into chunk VB colours.
    /// Starts from sun-lit `base_colors` (`getStaticDiffuse` / `vbMirror`) then adds pulses.
    /// Map coords are C++ Z-up: `(x, y, z) = (wgpu.x, wgpu.z, wgpu.y)`.
    pub fn apply_dynamic_lights(&mut self, lights: &[DisplayDynamicLight]) {
        // Standalone callers can edit the public vertex data.
        self.light_bounds = None;
        self.light_mode = None;
        self.baked_light_revision = None;
        self.apply_managed_lights(lights, lights.iter().any(|light| light.enabled));
    }

    pub(super) fn apply_managed_lights(&mut self, lights: &[DisplayDynamicLight], lights_active: bool) {
        let mode = ChunkLightMode::for_scene(self.light_bounds.as_ref(), lights);
        self.dynamic_lit = lights_active;
        if self.light_mode == Some(mode) && mode != ChunkLightMode::PossiblyLit {
            return;
        }
        // Preserve scene order and the quantization of an entirely distant
        // light list. Only mixed lists need temporary storage.
        let local;
        let lights = match &self.light_bounds {
            Some(bounds) if mode == ChunkLightMode::PossiblyLit && lights.len() > 1
                && lights.iter().any(|light| !bounds.can_be_lit_by(light)) =>
            {
                local = lights.iter().filter(|light| bounds.can_be_lit_by(light))
                    .cloned().collect::<Vec<_>>();
                local.as_slice()
            }
            _ => lights,
        };
        for (i, vertex) in self.vertices.iter_mut().enumerate() {
            let base = self
                .base_colors
                .get(i)
                .copied()
                .unwrap_or([1.0, 1.0, 1.0, 1.0]);
            let base_packed = rgba_f32_to_bgra_u32(base);
            let packed = match mode {
                ChunkLightMode::Static => base_packed,
                ChunkLightMode::Quantized => {
                    do_the_dynamic_light([0.0; 3], [0.0; 3], base_packed, &[])
                }
                ChunkLightMode::PossiblyLit => {
                    let [x, height, z] = vertex.position;
                    let [nx, ny, nz] = vertex.normal;
                    do_the_dynamic_light([x, z, height], [nx, nz, ny], base_packed, lights)
                }
            };
            vertex.color = bgra_u32_to_rgba_f32(packed);
        }
        self.light_mode = Some(mode);
    }

    /// C++ HeightMap fragment: texture sample * vb.diffuse (already lit).
    #[must_use]
    pub fn modulate_terrain_sample_by_vb_color(
        sample_rgb: [f32; 3],
        vb_color: [f32; 4],
    ) -> [f32; 3] {
        [
            (sample_rgb[0] * vb_color[0]).clamp(0.0, 1.0),
            (sample_rgb[1] * vb_color[1]).clamp(0.0, 1.0),
            (sample_rgb[2] * vb_color[2]).clamp(0.0, 1.0),
        ]
    }
}
