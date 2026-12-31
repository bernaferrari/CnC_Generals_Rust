// Turf triangles never change while their chunk is resident. Every frame the
// GPU grows blades from the ones in view into one buffer that all chunks
// share, and draws it with a single indirect call.
const BLADE_BYTES: u64 = 48;
// One normal chunk fits in a page. Larger custom meshes use consecutive
// aligned ranges of the same corner buffer, with no extra candidate storage.
const PATCHES_PER_PAGE: u32 = 2 * crate::terrain::chunk::CHUNK_CELLS.pow(2);
const PATCH_GROWTH_BYTES: u64 = 16 + 64 * BLADE_BYTES;

struct MeadowBuffers {
    instances: Buffer,
    stand: Buffer,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TerrainQuality {
    Light,
    Balanced,
    High,
}

impl TerrainQuality {
    fn blade_limit(self) -> u64 {
        match self {
            Self::Light => 70_000,
            Self::Balanced => 150_000,
            Self::High => 300_000,
        }
    }

    /// Minimum vertical NDC span of one world unit. Shared by the chunk
    /// culler and the compute pass, which fades out individual patches.
    fn meadow_min_scale(self) -> f32 {
        match self {
            Self::Light => 0.0035,
            Self::Balanced => 0.00215,
            Self::High => 0.0013,
        }
    }

    fn quilt_texels(self) -> u32 {
        match self {
            Self::Light => QUILT_TEXELS / 2,
            Self::Balanced | Self::High => QUILT_TEXELS,
        }
    }
}

struct MeadowPatches {
    corners: Buffer,
    count: u32,
    group: std::sync::OnceLock<Vec<(BindGroup, u32)>>,
}

struct Meadow {
    layout: BindGroupLayout,
    grow: wgpu::ComputePipeline,
    count: wgpu::ComputePipeline,
    pack: wgpu::ComputePipeline,
    draw: wgpu::RenderPipeline,
    blades: std::sync::OnceLock<MeadowBuffers>,
    /// `stand` before anything has grown.
    bare: Buffer,
}

impl Meadow {
    fn new(
        device: &wgpu::Device, shader: &wgpu::ShaderModule, camera: &BindGroupLayout,
        quilt: &BindGroupLayout, ground: &BindGroupLayout,
    ) -> Self {
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Meadow"),
            entries: &[storage(0, true), storage(1, false), storage(2, false)],
        });
        let compute_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Meadow growth"),
            bind_group_layouts: &[Some(camera), Some(quilt), Some(ground), Some(&layout)],
            immediate_size: 0,
        });
        let compute = |entry| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry), layout: Some(&compute_layout), module: shader, entry_point: Some(entry),
            compilation_options: Default::default(),
            cache: None,
        });
        let shroud = TerrainVisualImpl::shroud_layout(device);
        let draw_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Meadow blades"),
            bind_group_layouts: &[Some(camera), Some(&shroud)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Unorm8x4];
        let draw = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Meadow blades"),
            layout: Some(&draw_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_meadow"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: BLADE_BYTES, step_mode: wgpu::VertexStepMode::Instance, attributes: &attributes,
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_meadow"),
                targets: &[Some(wgpu::TextureFormat::Bgra8Unorm.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        use wgpu::BufferUsages as Usage;
        let bare: [u32; 4] = [5, 0, 0, 0];
        Self {
            grow: compute("grow_meadow"),
            count: compute("count_meadow"),
            pack: compute("pack_meadow"),
            layout,
            draw,
            blades: std::sync::OnceLock::new(),
            bare: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Bare meadow"), contents: cast_slice(&bare), usage: Usage::COPY_SRC,
            }),
        }
    }

    fn pages<'a>(&self, device: &wgpu::Device, patches: &'a MeadowPatches, buffers: &MeadowBuffers) -> &'a [(BindGroup, u32)] {
        patches.group.get_or_init(|| {
            let stride = 3 * std::mem::size_of::<MeadowCorner>() as u64;
            (0..patches.count).step_by(PATCHES_PER_PAGE as usize).map(|first| {
                let count = (patches.count - first).min(PATCHES_PER_PAGE);
                let corners = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &patches.corners,
                    offset: u64::from(first) * stride,
                    size: wgpu::BufferSize::new(u64::from(count) * stride),
                });
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Meadow chunk"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: corners },
                        wgpu::BindGroupEntry { binding: 1, resource: buffers.instances.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 2, resource: buffers.stand.as_entire_binding() },
                    ],
                });
                (group, count)
            }).collect()
        })
    }
}

pub struct PreparedGround {
    visible: Vec<ChunkId>,
    meadow: Vec<ChunkId>,
    grown: bool,
}

impl TerrainVisualImpl {
    /// Scene preferences can change between two retained draws. The grass
    /// switch is independent so Light can still show close-up blades.
    pub fn set_scene_quality(&mut self, quality: i32) {
        let next = match quality {
            0 => TerrainQuality::Light,
            2 => TerrainQuality::High,
            _ => TerrainQuality::Balanced,
        };
        if next == self.viewport.scene_quality { return; }
        self.ground.quilt_stale |= self.viewport.scene_quality.quilt_texels() != next.quilt_texels();
        self.release_blades();
        self.viewport.scene_quality = next;
    }

    fn sun_meadow(&self) -> [f32; 4] {
        let [x, y, z, _] = toward_sun(self.lighting.sun_direction);
        [x, y, z, self.viewport.scene_quality.meadow_min_scale()]
    }

    /// Each chunk binding holds another reference to the shared storage.
    /// Keep the patch corners so re-enabling grass requires no mesh rebuild.
    fn release_blades(&mut self) {
        if self.vegetation.meadow.as_mut().and_then(|m| m.blades.take()).is_none() { return; }
        for mesh in self.chunk_meshes.values_mut() {
            if let Some(patches) = &mut mesh.meadow {
                patches.group.take();
            }
        }
    }

    pub fn set_grass_enabled(&mut self, enabled: bool) {
        if self.vegetation.grass_enabled && !enabled { self.release_blades(); }
        self.vegetation.grass_enabled = enabled;
    }

    fn visible_ground(&self) -> PreparedGround {
        let mut visible = self.chunk_ids_for_gpu_draw();
        let camera = self.gpu.terrain_uniforms_uploaded.as_ref().map(|u| Mat4::from_cols_array_2d(&u.view_proj));
        let mut meadow = Vec::new();
        visible.retain(|id| {
            let Some(mesh) = self.chunk_meshes.get(id) else { return false };
            let scale = match (&mesh.light_bounds, &camera) {
                (Some(bounds), Some(vp)) => {
                    let Some(scale) = bounds.projected_scale(vp) else { return false };
                    scale
                }
                _ => f32::INFINITY,
            };
            if self.vegetation.grass_enabled && mesh.meadow.is_some() && scale >= self.viewport.scene_quality.meadow_min_scale() {
                meadow.push(*id);
            }
            true
        });
        PreparedGround { visible, meadow, grown: false }
    }

    /// Grow the grass in view. Recorded into the scene encoder before the
    /// terrain pass opens: no readback and no second submission.
    pub fn prepare_native_ground(&self, encoder: &mut wgpu::CommandEncoder) -> PreparedGround {
        let mut frame = self.visible_ground();
        if !self.enabled || frame.meadow.is_empty() { return frame; }
        let (Some(device), Some(meadow), Some(camera), Some(memory), Some(quilt)) = (
            &self.gpu.device, &self.vegetation.meadow, &self.gpu.terrain_camera_bind_group, self.ground_memory_binding(),
            self.ground.quilt.as_ref().and_then(|q| q.bind_group.as_ref()),
        ) else {
            return frame;
        };
        use wgpu::BufferUsages as Usage;
        let buffers = meadow.blades.get_or_init(|| MeadowBuffers {
            instances: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Meadow blades"),
                size: self.viewport.scene_quality.blade_limit() * BLADE_BYTES,
                usage: Usage::STORAGE | Usage::VERTEX | Usage::COPY_SRC,
                mapped_at_creation: false,
            }),
            stand: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Meadow draw and patch candidates"),
                size: 16 + PATCH_GROWTH_BYTES * u64::from(PATCHES_PER_PAGE),
                usage: Usage::STORAGE | Usage::INDIRECT | Usage::COPY_DST | Usage::COPY_SRC,
                mapped_at_creation: false,
            }),
        });
        encoder.copy_buffer_to_buffer(&meadow.bare, 0, &buffers.stand, 0, 16);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("Grow meadow"), timestamp_writes: None });
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, quilt, &[]);
        pass.set_bind_group(2, memory, &[]);
        for id in &frame.meadow {
            let patches = self.chunk_meshes[id].meadow.as_ref().expect("visible meadow");
            for (group, count) in meadow.pages(device, patches, buffers) {
                pass.set_bind_group(3, group, &[]);
                pass.set_pipeline(&meadow.grow);
                pass.dispatch_workgroups(*count, 1, 1);
                pass.set_pipeline(&meadow.count);
                pass.dispatch_workgroups(1, 1, 1);
                pass.set_pipeline(&meadow.pack);
                pass.dispatch_workgroups(*count, 1, 1);
            }
        }
        frame.grown = true;
        frame
    }

    /// After roads, tracks and the shroud have settled on the ground, before
    /// anything that stands in the grass.
    fn record_meadow(&self, pass: &mut RenderPass<'_>) {
        let (Some(meadow), Some(camera), Some(sight)) = (
            &self.vegetation.meadow, &self.gpu.terrain_camera_bind_group,
            self.overlays.shroud_gpu.bind_group.as_ref().filter(|_| !self.overlays.overlay.shroud_cells.is_empty())
                .or(self.overlays.shroud_gpu.neutral_bind_group.as_ref()),
        ) else {
            return;
        };
        let Some(blades) = meadow.blades.get() else { return };
        pass.set_pipeline(&meadow.draw);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, sight, &[]);
        pass.set_vertex_buffer(0, blades.instances.slice(..));
        pass.draw_indirect(&blades.stand, 0);
    }
}
