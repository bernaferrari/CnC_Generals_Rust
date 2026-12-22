// The input is immutable for the lifetime of a terrain chunk. Only visible
// patches acquire output storage. Streaming the chunk out releases both.
const BLADE_BYTES: u64 = 4 * 16;
const BLADES_PER_PATCH: u32 = 12;

struct MeadowPatches {
    buffer: Buffer,
    count: u32,
    work: std::sync::OnceLock<MeadowWork>,
}

struct MeadowWork {
    blades: Buffer,
    group: BindGroup,
}

struct MeadowCompute {
    layout: BindGroupLayout,
    prepare: wgpu::ComputePipeline,
    draw: wgpu::RenderPipeline,
}

impl MeadowCompute {
    fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        camera: &BindGroupLayout,
        ground: &BindGroupLayout,
        draw: wgpu::RenderPipeline,
    ) -> Self {
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Meadow patches and blade poses"),
            entries: &[storage(0, true), storage(1, false)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Meadow motion"),
            bind_group_layouts: &[Some(camera), None, Some(ground), Some(&layout)],
            immediate_size: 0,
        });
        let prepare = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Meadow motion"),
            layout: Some(&pipeline_layout),
            module: shader,
            entry_point: Some("prepare_meadow"),
            compilation_options: Default::default(),
            cache: None,
        });
        Self {
            layout,
            prepare,
            draw,
        }
    }

    fn work(&self, device: &wgpu::Device, patches: &MeadowPatches) -> MeadowWork {
        let blades = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Visible meadow blade poses"),
            size: u64::from(patches.count * BLADES_PER_PATCH) * BLADE_BYTES,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Meadow chunk"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: patches.buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: blades.as_entire_binding(),
                },
            ],
        });
        MeadowWork { blades, group }
    }
}

pub struct PreparedGround {
    visible: Vec<ChunkId>,
    meadow: Vec<ChunkId>,
    blades: bool,
}

impl TerrainVisualImpl {
    fn visible_ground(&self) -> PreparedGround {
        let mut visible = self.chunk_ids_for_gpu_draw();
        let camera = self
            .terrain_uniforms_uploaded
            .as_ref()
            .map(|u| Mat4::from_cols_array_2d(&u.view_proj));
        let detail = self.meadow_pipeline.is_some() && self.surface_detail_enabled();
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
            // meadow_blade fades to zero at 0.0011. Leave a small margin
            // for CPU/GPU rounding. Keep the terrain and its canopy intact.
            if detail && mesh.meadow.is_some() && scale >= 0.00109 {
                meadow.push(*id);
            }
            true
        });
        PreparedGround {
            visible,
            meadow,
            blades: false,
        }
    }

    /// Record into the scene encoder, before opening the terrain pass. No
    /// readback, second queue submission or simulation mutation is required.
    pub fn prepare_native_ground(&self, encoder: &mut wgpu::CommandEncoder) -> PreparedGround {
        self.prepare_ground(encoder, None)
    }

    fn prepare_ground(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        timestamp_writes: Option<wgpu::ComputePassTimestampWrites<'_>>,
    ) -> PreparedGround {
        let mut frame = self.visible_ground();
        if !self.enabled || frame.meadow.is_empty() {
            return frame;
        }
        let (Some(device), Some(compute), Some(camera), Some(memory)) = (
            &self.device,
            &self.meadow_compute,
            &self.terrain_camera_bind_group,
            self.ground_memory_binding(),
        ) else {
            return frame;
        };
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Meadow response to ground and airflow"),
            timestamp_writes,
        });
        pass.set_pipeline(&compute.prepare);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(2, memory, &[]);
        for id in &frame.meadow {
            let patch = self.chunk_meshes[id].meadow.as_ref().expect("visible meadow");
            let work = patch.work.get_or_init(|| compute.work(device, patch));
            pass.set_bind_group(3, &work.group, &[]);
            pass.dispatch_workgroups((patch.count * BLADES_PER_PATCH).div_ceil(64), 1, 1);
        }
        frame.blades = true;
        frame
    }
}
