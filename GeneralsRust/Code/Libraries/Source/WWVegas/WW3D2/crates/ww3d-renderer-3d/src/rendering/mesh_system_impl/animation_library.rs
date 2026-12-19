//! Shared persistent GPU animation library.
//!
//! Bone matrices for whole animation clips are baked once on the CPU and
//! uploaded into one persistent storage buffer. Every skinned instance then
//! carries a compact 128-byte record (transform + pose reference) and the
//! vertex shader samples and interpolates frames directly on the GPU, so
//! per-frame CPU palette sampling disappears for animated crowds.

use glam::Mat4;
use std::collections::HashMap;
use std::sync::Arc;
use ww3d_gpu::device::GpuDevice;

/// Location of one baked clip inside the persistent library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GpuAnimClipHandle {
    pub base_matrix: u32,
    pub bone_count: u16,
    pub num_frames: u32,
}

/// Compact per-instance pose reference sampled by the vertex shader.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuAnimPoseRef {
    /// Matrix offset of frame A's bone 0 in the persistent GPU animation library.
    pub pose_a_base: u32,
    /// Matrix offset of frame B's bone 0 in the persistent GPU animation library.
    pub pose_b_base: u32,
    /// Number of bones in this hierarchy (`1..=256`).
    pub bone_count: u16,
    /// Linear blend weight in `[0.0, 1.0]` between frame A (`0.0`) and frame B (`1.0`).
    pub blend_t: f32,
}

/// Append-only CPU mirror plus GPU storage buffer of baked animation clips.
/// Slot 0 is a permanent identity sentinel so the GPU storage buffer is
/// always non-empty and valid even when no clips are registered.
pub struct GpuAnimationLibrary {
    clips: HashMap<u64, GpuAnimClipHandle>,
    matrices: Vec<Mat4>,
    uploaded_len: usize,
    buffer: Option<Arc<wgpu::Buffer>>,
    capacity_mats: usize,
}

impl Default for GpuAnimationLibrary {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuAnimationLibrary {
    pub fn new() -> Self {
        Self {
            clips: HashMap::new(),
            matrices: vec![Mat4::IDENTITY],
            uploaded_len: 0,
            buffer: None,
            capacity_mats: 0,
        }
    }

    pub fn lookup(&self, key: u64) -> Option<GpuAnimClipHandle> {
        self.clips.get(&key).copied()
    }

    pub fn clip_count(&self) -> usize {
        self.clips.len()
    }

    /// Append one baked clip (`bone_count * num_frames` matrices, frame-major)
    /// or return the existing registration for `key`.
    pub fn register(
        &mut self,
        key: u64,
        bone_count: u16,
        num_frames: u32,
        matrices: &[Mat4],
    ) -> GpuAnimClipHandle {
        if let Some(handle) = self.clips.get(&key) {
            return *handle;
        }
        assert!(
            bone_count >= 1 && num_frames >= 1
                && matrices.len() == usize::from(bone_count) * num_frames as usize,
            "clip shape mismatch: bone_count {bone_count} num_frames {num_frames} matrices {}",
            matrices.len()
        );
        let handle = GpuAnimClipHandle {
            base_matrix: self.matrices.len() as u32,
            bone_count,
            num_frames,
        };
        self.matrices.extend_from_slice(matrices);
        self.clips.insert(key, handle);
        handle
    }

    /// CPU mirror of frame A's palette, clamped safely. Used only by rare
    /// fallback paths like `SortingRenderer` triangle depth sorting.
    pub fn pose_a_slice(&self, pose: GpuAnimPoseRef) -> &[Mat4] {
        let start = pose.pose_a_base as usize;
        let len = usize::from(pose.bone_count);
        if start >= self.matrices.len() {
            return &[Mat4::IDENTITY];
        }
        let end = (start + len).min(self.matrices.len());
        &self.matrices[start..end]
    }

    /// GPU storage buffer with every registered matrix. Steady state (no
    /// new clips) performs zero uploads and zero allocations; growth either
    /// appends only the new tail or rebuilds at the next power of two.
    pub fn ensure_gpu_buffer(&mut self, gpu: &GpuDevice) -> Arc<wgpu::Buffer> {
        if self.buffer.is_none() || self.matrices.len() > self.capacity_mats {
            let capacity = self.matrices.len().max(4096).next_power_of_two();
            let buffer = Arc::new(gpu.wgpu_device().create_buffer(&wgpu::BufferDescriptor {
                label: Some("GPU animation library"),
                size: (capacity * 64) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            gpu.queue().write_buffer(
                buffer.as_ref(),
                0,
                bytemuck::cast_slice(&self.matrices),
            );
            self.capacity_mats = capacity;
            self.uploaded_len = self.matrices.len();
            self.buffer = Some(buffer);
        } else if self.uploaded_len < self.matrices.len() {
            let buffer = self.buffer.as_ref().expect("library buffer").clone();
            gpu.queue().write_buffer(
                buffer.as_ref(),
                (self.uploaded_len * 64) as u64,
                bytemuck::cast_slice(&self.matrices[self.uploaded_len..]),
            );
            self.uploaded_len = self.matrices.len();
        }
        Arc::clone(self.buffer.as_ref().expect("library buffer"))
    }
}

/// Pack the compact GPU-library instance records: two `Mat4`s per instance
/// (`128 B`), the second carrying the pose reference in its spare `.w`
/// lanes. Normals consume only XYZ, so those lanes are free.
pub fn pack_gpu_lib_skin_instances(meshes: &[Arc<super::MeshClass>], records: &mut Vec<Mat4>) {
    records.clear();
    records.reserve(2 * meshes.len());
    for mesh in meshes {
        let pose = mesh.gpu_anim_pose().expect("gpu library run requires a pose");
        let mut normal = mesh.transform.inverse().transpose();
        normal.x_axis.w = mesh.presentation_opacity();
        normal.y_axis.w = f32::from_bits(pose.pose_a_base);
        normal.z_axis.w = f32::from_bits(pose.pose_b_base);
        normal.w_axis.w = pose.blend_t;
        records.push(mesh.transform);
        records.push(normal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::MeshClass;

    fn mats(n: usize, seed: f32) -> Vec<Mat4> {
        (0..n)
            .map(|i| Mat4::from_translation(glam::Vec3::new(seed + i as f32, 0.0, 0.0)))
            .collect()
    }

    #[test]
    fn registration_dedupes_and_appends_in_order() {
        let mut library = GpuAnimationLibrary::new();
        assert_eq!(library.matrices[0], Mat4::IDENTITY, "slot 0 is the identity sentinel");
        let first = library.register(7, 4, 3, &mats(12, 1.0));
        assert_eq!(first.base_matrix, 1);
        assert_eq!(first.bone_count, 4);
        assert_eq!(first.num_frames, 3);
        let second = library.register(9, 2, 2, &mats(4, 50.0));
        assert_eq!(second.base_matrix, 13);
        let again = library.register(7, 4, 3, &mats(12, 999.0));
        assert_eq!(again, first, "re-registration returns the original handle");
        assert_eq!(library.matrices.len(), 17);
        assert_eq!(library.clip_count(), 2);
    }

    #[test]
    fn pose_a_slice_reads_frame_bones_and_clamps() {
        let mut library = GpuAnimationLibrary::new();
        let handle = library.register(3, 2, 2, &mats(4, 10.0));
        let pose = GpuAnimPoseRef {
            pose_a_base: handle.base_matrix,
            pose_b_base: handle.base_matrix,
            bone_count: 2,
            blend_t: 0.0,
        };
        let slice = library.pose_a_slice(pose);
        assert_eq!(slice.len(), 2);
        assert_eq!(slice[0].w_axis.x, 10.0);
        let wild = GpuAnimPoseRef { pose_a_base: 9999, ..pose };
        assert_eq!(library.pose_a_slice(wild).len(), 1, "out-of-range falls back to identity");
    }

    #[test]
    fn pack_gpu_lib_skin_instances_encodes_pose_reference_and_opacity() {
        let mut meshes = Vec::new();
        for i in 0..2 {
            let mut mesh = MeshClass::new();
            mesh.transform = Mat4::from_translation(glam::Vec3::new(i as f32 * 5.0, 1.0, 2.0));
            mesh.set_presentation_opacity(0.5 + i as f32 * 0.25);
            mesh.set_gpu_anim_pose(GpuAnimPoseRef {
                pose_a_base: 100 + i as u32 * 7,
                pose_b_base: 200 + i as u32 * 7,
                bone_count: 9,
                blend_t: 0.25 + i as f32 * 0.5,
            });
            meshes.push(Arc::new(mesh));
        }
        let mut records = Vec::new();
        pack_gpu_lib_skin_instances(&meshes, &mut records);
        assert_eq!(records.len(), 4, "two matrices per instance");
        for (i, mesh) in meshes.iter().enumerate() {
            let pose = mesh.gpu_anim_pose().unwrap();
            assert_eq!(records[2 * i], mesh.transform, "world transform at the even slot");
            let normal = records[2 * i + 1];
            let expected_normal = mesh.transform.inverse().transpose();
            for col in 0..4 {
                for row in 0..3 {
                    assert_eq!(normal.col(col)[row], expected_normal.col(col)[row]);
                }
            }
            assert_eq!(normal.x_axis.w, mesh.presentation_opacity());
            assert_eq!(normal.y_axis.w.to_bits(), pose.pose_a_base);
            assert_eq!(normal.z_axis.w.to_bits(), pose.pose_b_base);
            assert_eq!(normal.w_axis.w, pose.blend_t);
        }
    }

    #[test]
    fn ensure_gpu_buffer_grows_incrementally_then_is_steady() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let Some(adapter) = pollster::block_on(instance.request_adapter(
            &wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
                apply_limit_buckets: false,
            },
        ))
        .ok() else {
            return;
        };
        // STANDALONE DEVICE: #[cfg(test)] buffer growth test, not on the game path.
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            label: Some("gpu-anim-growth-test"),
            ..Default::default()
        })) else {
            return;
        };
        let gpu = GpuDevice::from_shared(Arc::new(device), Arc::new(queue));

        let mut library = GpuAnimationLibrary::new();
        let first = library.ensure_gpu_buffer(&gpu);
        assert!(first.size() >= 256 * 1024, "minimum initial capacity");
        assert_eq!(library.uploaded_len, 1, "identity sentinel uploaded");

        // Appending clips only uploads the tail into the same buffer.
        library.register(1, 4, 3, &mats(12, 1.0));
        let second = library.ensure_gpu_buffer(&gpu);
        assert!(Arc::ptr_eq(&first, &second), "small growth fits the initial capacity");
        assert_eq!(library.uploaded_len, 13);

        // Steady state: no writes, same buffer.
        let third = library.ensure_gpu_buffer(&gpu);
        assert!(Arc::ptr_eq(&first, &third));
        assert_eq!(library.uploaded_len, 13);

        // Overflowing the capacity reallocates power-of-two and reuploads all.
        let big = mats(4096 * 2, 3.0);
        library.register(2, 16, 256, &big);
        let fourth = library.ensure_gpu_buffer(&gpu);
        assert!(!Arc::ptr_eq(&first, &fourth), "capacity overflow reallocates");
        let expect_mats = library.matrices.len().max(4096).next_power_of_two();
        assert_eq!(fourth.size(), (expect_mats * 64) as u64);
        assert_eq!(library.uploaded_len, library.matrices.len());
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod native_gpu_tests {
    use crate::rendering::wgpu_renderer::wgpu_pipeline_manager::{
        VertexFormat, WgpuPipelineManager,
    };
    use crate::rendering::shader_system::ShaderClass;
    use glam::Mat4;
    use std::sync::Arc;
    use wgpu::util::DeviceExt;
    use ww3d_gpu::device::GpuDevice;

    const W: u32 = 128;
    const H: u32 = 128;

    fn translation(x: f32) -> [f32; 16] {
        [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            x, 0.0, 0.0, 1.0,
        ]
    }

    struct Harness {
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        pipeline: Arc<wgpu::RenderPipeline>,
        color: wgpu::Texture,
        depth_view: wgpu::TextureView,
        camera_group: wgpu::BindGroup,
        model_group: wgpu::BindGroup,
        texture_groups: Vec<wgpu::BindGroup>,
        vertex_buffer: wgpu::Buffer,
    }

    fn identity16() -> [f32; 16] {
        [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ]
    }

    /// Encode a stride-2 instance header pair: world transform plus the normal
    /// matrix carrying opacity and the GPU-library pose reference.
    fn header_pair(world_tx: f32, opacity: f32, pose_a: u32, pose_b: u32, blend: f32) -> [f32; 32] {
        let mut out = [0.0f32; 32];
        out[..16].copy_from_slice(&translation(world_tx));
        let mut normal = identity16();
        normal[3] = opacity;
        normal[7] = f32::from_bits(pose_a);
        normal[11] = f32::from_bits(pose_b);
        normal[15] = blend;
        out[16..].copy_from_slice(&normal);
        out
    }

    fn harness() -> Harness {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("native GPU adapter");
        // STANDALONE DEVICE: #[cfg(test)] headless skinning parity test, not on the game path.
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits {
                max_bind_groups: 8,
                max_sampled_textures_per_shader_stage: 17,
                ..Default::default()
            },
            label: Some("gpu-anim-library-test"),
            ..Default::default()
        }))
        .expect("native GPU device");
        let device = Arc::new(device);
        let queue = Arc::new(queue);
        let gpu = Arc::new(GpuDevice::from_shared(device.clone(), queue.clone()));
        let mut manager = WgpuPipelineManager::new(gpu);
        let pipeline = manager.get_or_create(
            &ShaderClass::default(),
            0,
            true,
            false,
            false,
            wgpu::PrimitiveTopology::TriangleList,
            VertexFormat::Skinned,
            wgpu::TextureFormat::Rgba8Unorm,
            Some(wgpu::TextureFormat::Depth32Float),
            0,
            true,
        );

        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gpu-anim-color"),
            size: wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gpu-anim-depth"),
            size: wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());

        // CameraUniform: identity view/proj/view_proj, eye at origin.
        let mut camera = [0u32; 52];
        for base in [0usize, 16, 32] {
            camera[base] = 1.0f32.to_bits();
            camera[base + 5] = 1.0f32.to_bits();
            camera[base + 10] = 1.0f32.to_bits();
            camera[base + 15] = 1.0f32.to_bits();
        }
        camera[48..52].copy_from_slice(&[0.0f32, 0.0, 0.0, 1.0].map(f32::to_bits));
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("gpu-anim-camera"),
            contents: bytemuck::cast_slice(&camera),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let camera_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gpu-anim-camera-group"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        // ModelUniform: identity transforms, white diffuse, white emissive,
        // overrides (alpha=1, pass=1, emissive=1, blend=0).
        let mut model = [0u32; 60];
        for base in [0usize, 16] {
            model[base] = 1.0f32.to_bits();
            model[base + 5] = 1.0f32.to_bits();
            model[base + 10] = 1.0f32.to_bits();
            model[base + 15] = 1.0f32.to_bits();
        }
        model[40..44].copy_from_slice(&[1.0f32, 1.0, 1.0, 1.0].map(f32::to_bits));
        model[48..52].copy_from_slice(&[1.0f32, 1.0, 1.0, 0.0].map(f32::to_bits));
        model[52..56].copy_from_slice(&[1.0f32, 1.0, 1.0, 0.0].map(f32::to_bits));
        model[56] = 1.0f32.to_bits();
        model[58] = 1.0f32.to_bits();
        let model_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("gpu-anim-model"),
            contents: bytemuck::cast_slice(&model),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        // LightingUniform: white ambient, fog disabled (generous zero padding).
        let mut lighting = [0u32; 160];
        lighting[0..4].copy_from_slice(&[1.0f32, 1.0, 1.0, 1.0].map(f32::to_bits));
        let lighting_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("gpu-anim-lighting"),
            contents: bytemuck::cast_slice(&lighting),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let csm_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gpu-anim-csm"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM,
            mapped_at_creation: false,
        });
        let csm_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gpu-anim-csm-depth"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let csm_view = csm_texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let csm_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let model_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gpu-anim-model-group"),
            layout: &pipeline.get_bind_group_layout(3),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: model_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: lighting_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: csm_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&csm_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&csm_sampler) },
            ],
        });

        // One combined texture + vertex color group (8 stages x 3 bindings,
        // then the diffuse/illumination storage buffers at 24/25).
        let tex2d = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gpu-anim-fallback-2d"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &tex2d, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &[255, 255, 255, 255],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        let tex2d_view = tex2d.create_view(&wgpu::TextureViewDescriptor::default());
        let cube = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gpu-anim-fallback-cube"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 6 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &cube, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &[255; 24],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 6 },
        );
        let cube_view = cube.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::Cube),
            ..Default::default()
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
        let white = [1.0f32, 1.0, 1.0, 1.0];
        let vcolor = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("gpu-anim-vcolor"),
            contents: bytemuck::cast_slice(&white),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let mut tex_entries: Vec<wgpu::BindGroupEntry> = Vec::new();
        for stage in 0..8u32 {
            let base = stage * 3;
            tex_entries.push(wgpu::BindGroupEntry {
                binding: base,
                resource: wgpu::BindingResource::TextureView(&tex2d_view),
            });
            tex_entries.push(wgpu::BindGroupEntry {
                binding: base + 1,
                resource: wgpu::BindingResource::TextureView(&cube_view),
            });
            tex_entries.push(wgpu::BindGroupEntry {
                binding: base + 2,
                resource: wgpu::BindingResource::Sampler(&sampler),
            });
        }
        tex_entries.push(wgpu::BindGroupEntry { binding: 24, resource: vcolor.as_entire_binding() });
        tex_entries.push(wgpu::BindGroupEntry { binding: 25, resource: vcolor.as_entire_binding() });
        let texture_groups = vec![device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gpu-anim-texture-group"),
            layout: &pipeline.get_bind_group_layout(1),
            entries: &tex_entries,
        })];

        // One triangle covering the left half of NDC, all verts on bone 0.
        // ABI: pos3, normal3, uv2 x4, bone_indices u32x4, weights f32x4 (88 B).
        let mut verts = Vec::new();
        for pos in [[-0.9f32, -0.9, 0.5], [0.2, -0.9, 0.5], [-0.35, 0.9, 0.5]] {
            let mut v = [0.0f32; 22];
            v[0] = pos[0];
            v[1] = pos[1];
            v[2] = pos[2];
            v[5] = 1.0; // normal z
            v[18] = 1.0; // weight of bone 0 (u32 indices are zeroed)
            verts.extend_from_slice(&v);
        }
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("gpu-anim-vertices"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });

        Harness {
            device,
            queue,
            pipeline,
            color,
            depth_view,
            camera_group,
            model_group,
            texture_groups,
            vertex_buffer,
        }
    }

    impl Harness {
        /// Render the triangle with the given bones buffer content, UV meta
        /// `(palette_len, bone_base, stride)` and animation library, then read
        /// back the BGRA-free RGBA pixels.
        fn render(
            &self,
            bones_data: &[f32],
            palette_len: u32,
            stride: u32,
            library_data: &[f32],
            instances: u32,
        ) -> Vec<u8> {
            let bones = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("gpu-anim-bones"),
                contents: bytemuck::cast_slice(bones_data),
                usage: wgpu::BufferUsages::STORAGE,
            });
            let fallback_library = identity16();
            let library_slice = if library_data.is_empty() { &fallback_library } else { library_data };
            let library = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("gpu-anim-library"),
                contents: bytemuck::cast_slice(library_slice),
                usage: wgpu::BufferUsages::STORAGE,
            });
            let mut uv = [0u32; 16];
            uv[1] = palette_len;
            uv[2] = 0; // bone_base
            uv[3] = stride;
            let uv_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("gpu-anim-uv"),
                contents: bytemuck::cast_slice(&uv),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let uv_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("gpu-anim-uv-group"),
                layout: &self.pipeline.get_bind_group_layout(2),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: bones.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: uv_buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: library.as_entire_binding() },
                ],
            });

            let color_view = self.color.create_view(&wgpu::TextureViewDescriptor::default());
            let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("gpu-anim-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &color_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_view,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.camera_group, &[0]);
                pass.set_bind_group(1, &self.texture_groups[0], &[]);
                pass.set_bind_group(2, &uv_group, &[0]);
                pass.set_bind_group(3, &self.model_group, &[0, 0]);
                pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
                pass.draw(0..3, 0..instances);
            }
            let bytes_per_row = W * 4;
            let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gpu-anim-readback"),
                size: u64::from(bytes_per_row * H),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.color,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(bytes_per_row),
                        rows_per_image: Some(H),
                    },
                },
                wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
            );
            self.queue.submit([encoder.finish()]);
            let slice = readback.slice(..);
            let (sender, receiver) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
            let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
            receiver.recv().expect("readback callback").expect("readback map");
            let pixels = slice.get_mapped_range().expect("buffer map").to_vec();
            readback.unmap();
            pixels
        }
    }

    fn lit_centroid_x(pixels: &[u8]) -> (f32, usize) {
        let mut sum_x = 0.0f32;
        let mut count = 0usize;
        for y in 0..H {
            for x in 0..W {
                let base = ((y * W + x) * 4) as usize;
                let lit = pixels[base] > 8 || pixels[base + 1] > 8 || pixels[base + 2] > 8;
                if lit {
                    sum_x += x as f32;
                    count += 1;
                }
            }
        }
        (if count == 0 { 0.0 } else { sum_x / count as f32 }, count)
    }

    /// Frame-zero GPU-library poses must be bit-identical to the legacy CPU
    /// bone palette path, while a 0.5 blend visibly interpolates geometry.
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn gpu_library_pose_matches_cpu_palette_exactly_and_blends_distinctly() {
        let harness = harness();
        // Library: slot 0 identity sentinel, frame 0 = translation(0.0) at
        // matrix 1, frame 1 = translation(0.4) at matrix 2 (bone_count 1).
        let mut library = Vec::new();
        library.extend_from_slice(&identity16());
        library.extend_from_slice(&translation(0.0));
        library.extend_from_slice(&translation(0.4));

        // Legacy CPU palette: bones[0] = frame-0 matrix, stride 0.
        let cpu_pixels = harness.render(&translation(0.0), 1, 0, &library, 1);

        // GPU library pose, blend_t == 0: two header mats, pose_a = pose_b = 1.
        let headers = header_pair(0.0, 1.0, 1, 1, 0.0);
        let lib_pixels = harness.render(&headers, 1, 2, &library, 1);

        assert_eq!(
            cpu_pixels, lib_pixels,
            "blend_t == 0 library pose must rasterize bit-identically to the CPU palette"
        );

        // blend_t == 0.5 towards frame 1 (translation +0.4 => +0.2 midpoint).
        let headers_blend = header_pair(0.0, 1.0, 1, 2, 0.5);
        let blend_pixels = harness.render(&headers_blend, 1, 2, &library, 1);
        assert_ne!(
            lib_pixels, blend_pixels,
            "blend_t == 0.5 must deform geometry away from the frame-0 pose"
        );
        let (x0, lit0) = lit_centroid_x(&lib_pixels);
        let (x5, lit5) = lit_centroid_x(&blend_pixels);
        assert!(lit0 > 500, "frame-0 pose must rasterize visible pixels: {lit0}");
        assert!(lit5 > 500, "blended pose must rasterize visible pixels: {lit5}");
        assert!(
            x5 - x0 > 8.0,
            "blend midpoint must shift geometry right by roughly half the frame delta: x0={x0} x5={x5}"
        );

        // Multi-instance: instance 0 at world x=0 with frame 0, instance 1 at
        // world y-shifted with blend 0.5 — one instanced draw, both deform
        // distinctly and both are visible.
        let mut two = Vec::new();
        two.extend_from_slice(&header_pair(0.0, 1.0, 1, 1, 0.0));
        two.extend_from_slice(&header_pair(0.0, 1.0, 1, 2, 0.5));
        let multi = harness.render(&two, 1, 2, &library, 2);
        let (_, lit_multi) = lit_centroid_x(&multi);
        assert!(
            lit_multi > lit0 + 200,
            "two instances must cover more pixels than one: multi={lit_multi} single={lit0}"
        );
        assert_ne!(
            multi, lib_pixels,
            "instanced draw with a blended second instance must differ from the single frame-0 draw"
        );
    }
}
