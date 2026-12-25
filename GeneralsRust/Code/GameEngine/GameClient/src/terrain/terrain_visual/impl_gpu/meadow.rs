// Turf triangles never change while their chunk is resident. Every frame the
// GPU grows blades from the ones in view into one buffer that all chunks
// share, and draws it with a single indirect call.
const MEADOW_MIN_SCALE: f32 = 0.0013;
const BLADE_BYTES: u64 = 48;
/// About twice what a screen full of grass needs at the usual height.
const MAX_BLADES: u64 = 300_000;

struct MeadowPatches {
    corners: Buffer,
    count: u32,
    group: std::sync::OnceLock<BindGroup>,
}

struct Meadow {
    layout: BindGroupLayout,
    grow: wgpu::ComputePipeline,
    count: wgpu::ComputePipeline,
    draw: wgpu::RenderPipeline,
    blades: Buffer,
    stand: Buffer,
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
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[("meadow_min_scale", f64::from(MEADOW_MIN_SCALE))],
                ..Default::default()
            },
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
            layout,
            draw,
            blades: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Meadow blades"), size: MAX_BLADES * BLADE_BYTES,
                usage: Usage::STORAGE | Usage::VERTEX, mapped_at_creation: false,
            }),
            stand: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Meadow draw"), size: 16,
                usage: Usage::STORAGE | Usage::INDIRECT | Usage::COPY_DST | Usage::COPY_SRC, mapped_at_creation: false,
            }),
            bare: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Bare meadow"), contents: cast_slice(&bare), usage: Usage::COPY_SRC,
            }),
        }
    }

    fn group<'a>(&self, device: &wgpu::Device, patches: &'a MeadowPatches) -> &'a BindGroup {
        patches.group.get_or_init(|| device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Meadow chunk"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: patches.corners.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: self.blades.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: self.stand.as_entire_binding() },
            ],
        }))
    }
}

pub struct PreparedGround {
    visible: Vec<ChunkId>,
    meadow: Vec<ChunkId>,
    grown: bool,
}

impl TerrainVisualImpl {
    /// Keep the resident triangle data for instant toggling. Disabled frames
    /// skip the entire growth pass, indirect reset and blade draw.
    pub fn set_grass_enabled(&mut self, enabled: bool) {
        self.grass_enabled = enabled;
    }

    fn visible_ground(&self) -> PreparedGround {
        let mut visible = self.chunk_ids_for_gpu_draw();
        let camera = self.terrain_uniforms_uploaded.as_ref().map(|u| Mat4::from_cols_array_2d(&u.view_proj));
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
            if self.grass_enabled && mesh.meadow.is_some() && scale >= MEADOW_MIN_SCALE {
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
            &self.device, &self.meadow, &self.terrain_camera_bind_group, self.ground_memory_binding(),
            self.quilt.as_ref().and_then(|q| q.bind_group.as_ref()),
        ) else {
            return frame;
        };
        encoder.copy_buffer_to_buffer(&meadow.bare, 0, &meadow.stand, 0, 16);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("Grow meadow"), timestamp_writes: None });
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, quilt, &[]);
        pass.set_bind_group(2, memory, &[]);
        pass.set_pipeline(&meadow.grow);
        for id in &frame.meadow {
            let patches = self.chunk_meshes[id].meadow.as_ref().expect("visible meadow");
            pass.set_bind_group(3, meadow.group(device, patches), &[]);
            pass.dispatch_workgroups(patches.count, 1, 1);
        }
        pass.set_pipeline(&meadow.count);
        pass.dispatch_workgroups(1, 1, 1);
        frame.grown = true;
        frame
    }

    /// After roads, tracks and the shroud have settled on the ground, before
    /// anything that stands in the grass.
    fn record_meadow(&self, pass: &mut RenderPass<'_>) {
        let (Some(meadow), Some(camera), Some(sight)) = (
            &self.meadow, &self.terrain_camera_bind_group,
            self.shroud_gpu.bind_group.as_ref().filter(|_| !self.overlay.shroud_cells.is_empty())
                .or(self.shroud_gpu.neutral_bind_group.as_ref()),
        ) else {
            return;
        };
        pass.set_pipeline(&meadow.draw);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, sight, &[]);
        pass.set_vertex_buffer(0, meadow.blades.slice(..));
        pass.draw_indirect(&meadow.stand, 0);
    }
}
