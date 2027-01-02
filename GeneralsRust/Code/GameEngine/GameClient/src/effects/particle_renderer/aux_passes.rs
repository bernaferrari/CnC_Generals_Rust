//! Grow-only frame geometry ring and auxiliary effect passes (weather, tracers/rays, heat haze).

use super::draw::begin_load_pass;
use super::{FieldShader, ParticleRenderer, ParticleShaderType, ParticleUniforms, ParticleVertex};

/// Bound texture reads, not just writes. Ordinary fans have a displaced
/// centre UV. Rising air carries animation phase there instead. The scene
/// texture keeps full-frame coordinates, including at the HUD scissor.
fn heat_haze_copy_bounds(
    vertices: &[crate::effects::heat_haze::HeatHazeGpuVertex],
    projection: &[[f32; 4]; 4],
    [width, height]: [u32; 2],
    clip: Option<[u32; 4]>,
    enhanced: bool,
) -> Option<[u32; 4]> {
    use glam::{Mat4, Vec2, Vec3, Vec2Swizzles};

    let [x, y, w, h] = clip.unwrap_or([0, 0, width, height]);
    let size = Vec2::new(width as f32, height as f32);
    let clip_lo = Vec2::new(x as f32, y as f32);
    let clip_hi = size.min(clip_lo + Vec2::new(w as f32, h as f32));
    if clip_lo.cmpge(clip_hi).any() { return None; }
    let projection = Mat4::from_cols_array_2d(projection);
    // A tilted projection with varying W would make the UV interpolation
    // non-affine. Keep the old copy for that unusual camera.
    if projection.x_axis.w != 0. || projection.y_axis.w != 0. {
        return Some([0, 0, width, height]);
    }
    let mut first = size;
    let mut last = Vec2::ZERO;
    for fan in vertices.chunks_exact(5) {
        let middle = fan[4];
        let center = projection * Vec3::from_array(middle.view_pos).extend(1.);
        if center.w <= 0. || !center.is_finite() { continue; }
        let to_pixels = size * Vec2::new(0.5, -0.5) / center.w;
        let at = size * 0.5 + Vec2::new(center.x, center.y) * to_pixels;
        let span = (Vec3::from(fan[2].view_pos) - Vec3::from(fan[0].view_pos)).abs();
        let axes = projection.x_axis.abs() * span.x + projection.y_axis.abs() * span.y;
        let half = Vec2::new(axes.x, axes.y) * to_pixels.abs() * 0.5;
        let lo = (at - half).max(clip_lo);
        let hi = (at + half).min(clip_hi);
        if lo.cmpge(hi).any() { continue; }
        let uv = Vec2::from_array(middle.uv) * size;
        if enhanced && middle.opacity > 1. {
            // fs_detail bends by at most 1.6 * 0.0065 / length(fwidth(p)).
            // Local p spans two units across the fan.
            let pad = Vec2::splat(0.011 * half.length() * (middle.opacity - 1.));
            first = first.min(lo - pad);
            last = last.max(hi + pad);
        } else if middle.opacity > 1. {
            // A phase-coded fan in the plain pipeline samples a constant UV.
            first = first.min(uv.clamp(Vec2::ZERO, size));
            last = last.max(uv.clamp(Vec2::ZERO, size));
        } else {
            let delta = uv - at;
            // The detail shader adds a perpendicular eddy no larger than
            // 26% of the displacement. Falloff can only shorten that vector.
            let eddy = if enhanced { 0.26 * delta.yx().abs() } else { Vec2::ZERO };
            first = first.min(lo + delta.min(Vec2::ZERO) - eddy);
            last = last.max(hi + delta.max(Vec2::ZERO) + eddy);
        }
    }
    if first.cmpgt(last).any() { return None; }
    // Cover bilinear neighbours and subpixel rounding at both edges.
    let [left, top] = (first - 2.).floor().max(Vec2::ZERO).as_uvec2().to_array();
    let [right, bottom] = (last + 2.).ceil().min(size).as_uvec2().to_array();
    Some([left, top, right - left, bottom - top])
}

/// Grow-only geometry storage for the per-call effect passes (renderer plan
/// R6): each pass appends its vertices/indices at a rising offset with one
/// `write_buffer`, and the cursor rewinds at `begin_frame`. Regions are never
/// reused inside a frame, so every recorded pass keeps its own data until
/// submit; a full buffer is replaced (the old one lives until its passes run).
#[derive(Default)]
pub(super) struct FrameGeometryRing {
    buffer: Option<wgpu::Buffer>,
    capacity: u64,
    cursor: u64,
}

/// A sub-range of the ring; `slice(..)` yields exactly the allocation.
pub(super) struct RingSlice {
    buffer: wgpu::Buffer,
    range: std::ops::Range<u64>,
}

impl RingSlice {
    pub(super) fn slice(&self, _: std::ops::RangeFull) -> wgpu::BufferSlice<'_> {
        self.buffer.slice(self.range.clone())
    }
}

impl FrameGeometryRing {
    const ALIGN: u64 = 256;

    pub(super) fn begin_frame(&mut self) {
        self.cursor = 0;
    }

    pub(super) fn alloc(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: &[u8],
    ) -> RingSlice {
        let len = bytes.len() as u64;
        let padded = len.max(4).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
        let start = self.cursor.next_multiple_of(Self::ALIGN);
        let buffer = match self.buffer.as_ref() {
            Some(buffer) if start + padded <= self.capacity => buffer.clone(),
            _ => {
                let capacity = (self.capacity * 2)
                    .max(padded.next_power_of_two())
                    .max(64 * 1024);
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Effects Frame Geometry Ring"),
                    size: capacity,
                    usage: wgpu::BufferUsages::VERTEX
                        | wgpu::BufferUsages::INDEX
                        | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.buffer = Some(buffer.clone());
                self.capacity = capacity;
                self.cursor = 0;
                buffer
            }
        };
        let start = self.cursor.next_multiple_of(Self::ALIGN);
        if padded == len {
            queue.write_buffer(&buffer, start, bytes);
        } else {
            let mut data = bytes.to_vec();
            data.resize(padded as usize, 0);
            queue.write_buffer(&buffer, start, &data);
        }
        self.cursor = start + padded;
        RingSlice {
            buffer,
            range: start..start + len.max(1),
        }
    }
}

impl ParticleRenderer {

    pub fn render_heat_haze_with_detail(
        &mut self,
        scene: &mut dyn ww3d_gpu::scene_pass::SceneRecorder,
        scene_source: Option<&wgpu::Texture>,
        smudges: &[crate::effects::heat_haze::HeatHazeSmudge],
        uniforms: &ParticleUniforms,
        enhanced: bool,
        clip: Option<[u32; 4]>,
    ) {
        let (vertices, indices) = crate::effects::heat_haze::heat_haze_gpu_mesh(
            smudges,
            &uniforms.view_matrix,
            &uniforms.projection_matrix,
            [0.5, 0.5],
            [1.0, 1.0],
        );
        if vertices.is_empty() || indices.is_empty() {
            return;
        }
        // C++ `W3DSmudgeManager::render` CopyRects of the backbuffer into
        // `m_backgroundTexture` so the 5-vertex quads can sample the scene
        // while writing the color target.
        let Some(source) = scene_source else { return };
        if !source.usage().contains(wgpu::TextureUsages::COPY_SRC) || source.sample_count() != 1 {
            return;
        }
        let Some(bounds) = heat_haze_copy_bounds(
            &vertices, &uniforms.projection_matrix, [source.width(), source.height()], clip, enhanced,
        ) else { return };
        self.copy_scene_for_heat_haze(scene.encoder(), source, bounds);
        self.scene_view.write_raw_uniforms(&self.queue, uniforms);
        let vertex_buffer =
            self.geometry_ring
                .alloc(&self.device, &self.queue, bytemuck::cast_slice(&vertices));
        let index_buffer =
            self.geometry_ring
                .alloc(&self.device, &self.queue, bytemuck::cast_slice(&indices));
        {
            let render_pass = scene.scene_pass();
            if let Some([x, y, w, h]) = clip {
                render_pass.set_scissor_rect(x, y, w, h);
            }
            render_pass.set_pipeline(self.pipelines.select_heat_haze(enhanced));
            render_pass.set_bind_group(0, &self.scene_view.uniform_bind_group, &[]);
            render_pass.set_bind_group(1, self.scene_copy_bind_group.as_ref().expect("scene copied"), &[]);
            render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            render_pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint16);
            render_pass.draw_indexed(0..indices.len() as u32, 0, 0..1);
            if clip.is_some() {
                render_pass.set_scissor_rect(0, 0, source.width(), source.height());
            }
        }
        self.stats.draw_calls += 1;
    }
}

#[cfg(test)]
mod heat_haze_tests {
    use super::heat_haze_copy_bounds;
    use crate::effects::heat_haze::{HeatHazeSmudge, heat_haze_gpu_mesh};
    use glam::{Mat4, Vec3};

    fn bounds(smudge: HeatHazeSmudge, enhanced: bool, clip: Option<[u32; 4]>) -> Option<[u32; 4]> {
        let identity = Mat4::IDENTITY.to_cols_array_2d();
        let (vertices, _) = heat_haze_gpu_mesh(&[smudge], &identity, &identity, [0.5; 2], [1.; 2]);
        heat_haze_copy_bounds(&vertices, &identity, [1024, 768], clip, enhanced)
    }

    #[test]
    fn scene_copy_contains_the_warp_and_eddy_without_copying_the_whole_frame() {
        let lens = HeatHazeSmudge {
            world_pos: [0., 0., 0.5],
            size: 0.25,
            offset: [0.25, 0.],
            opacity: 0.5,
        };
        // Centre displacement is [32, 24] px. The eddy extends beyond
        // that by up to [6.24, 8.32] px plus two filtering texels.
        assert_eq!(bounds(lens, false, None), Some([446, 334, 164, 124]));
        assert_eq!(bounds(lens, true, None), Some([439, 325, 178, 142]));
        assert_eq!(bounds(lens, true, Some([0, 0, 440, 768])), None);
        let clipped = bounds(lens, true, Some([0, 0, 512, 768])).unwrap();
        assert!(clipped[0] + clipped[2] > 512 && clipped[2] < 178);
        let away = HeatHazeSmudge { world_pos: [2., 0., 0.5], ..lens };
        assert_eq!(bounds(away, true, None), None);
    }

    #[test]
    fn rising_heat_uses_the_projected_fan_instead_of_its_phase_uv() {
        let air = HeatHazeSmudge::rising(Vec3::new(-1., 1., 0.5), 0.25, 1., 820.);
        let area = bounds(air, true, None).unwrap();
        assert_eq!(area, [0, 0, 67, 51]);
        let identity = Mat4::IDENTITY.to_cols_array_2d();
        let perspective = glam::camera::rh::proj::directx::perspective(1., 1., 0.1, 500.).to_cols_array_2d();
        let (vertices, _) = heat_haze_gpu_mesh(&[air], &identity, &perspective, [0.5; 2], [1.; 2]);
        assert_eq!(heat_haze_copy_bounds(&vertices, &perspective, [1024, 768], None, true), None);
    }
}
