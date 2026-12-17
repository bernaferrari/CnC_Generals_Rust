// Enhanced ground memory sampled by the terrain base pass: one packed RGBA8
// word per 16-unit cell of the shared `EnvironmentField` (heat, wetness,
// disturbance, scorch). The material group already uses all sixteen sampled
// textures, so the cells live in a read-only storage buffer and the shader
// filters them itself. Classic binds a zero word with zeroed parameters, and
// the shader only reads group 2 inside enhanced surface detail.

/// The field changes over seconds; refresh it every few presented frames.
const GROUND_MEMORY_UPLOAD_INTERVAL: u32 = 4;

#[derive(Default)]
struct GroundMemoryGpuState {
    layout: Option<Arc<BindGroupLayout>>,
    neutral: Option<BindGroup>,
    cells: Option<Buffer>,
    bind_group: Option<BindGroup>,
    /// Columns, rows and world origin of the uploaded field.
    key: Option<(u32, u32, [u32; 2])>,
    frames: u32,
}

impl TerrainVisualImpl {
    /// Group 2 of the terrain base and extra-blend pipelines.
    fn ground_memory_layout(&mut self, device: &wgpu::Device) -> Arc<BindGroupLayout> {
        if let Some(layout) = &self.ground_memory_gpu.layout {
            return Arc::clone(layout);
        }
        let buffer = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Terrain ground memory layout"),
            entries: &[
                buffer(0, wgpu::BufferBindingType::Storage { read_only: true }),
                buffer(1, wgpu::BufferBindingType::Uniform),
            ],
        }));
        let zero = Self::ground_memory_cells(device, 1);
        let neutral = Self::ground_memory_bind_group(device, &layout, &zero, [0.; 4]);
        self.ground_memory_gpu.neutral = Some(neutral);
        self.ground_memory_gpu.layout = Some(Arc::clone(&layout));
        layout
    }

    fn ground_memory_cells(device: &wgpu::Device, count: usize) -> Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Terrain ground memory cells"),
            size: 4 * count.max(1) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// `params` = world origin x, z, then columns and rows (0 = disabled).
    fn ground_memory_bind_group(
        device: &wgpu::Device,
        layout: &BindGroupLayout,
        cells: &Buffer,
        params: [f32; 4],
    ) -> BindGroup {
        let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Terrain ground memory params"),
            contents: bytemuck::cast_slice(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Terrain ground memory"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: cells.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: params.as_entire_binding() },
            ],
        })
    }

    /// Mirror the shared ground memory for enhanced surface detail. Classic,
    /// a missing field or a missing device leaves the neutral group bound.
    pub fn sync_ground_memory(&mut self, ground: Option<&generals_sim::environment::EnvironmentField>) {
        let ground = ground.filter(|g| !g.is_empty() && self.surface_detail_enabled());
        let (Some(ground), Some(device), Some(queue)) =
            (ground, self.device.clone(), self.queue.clone())
        else {
            self.ground_memory_gpu.bind_group = None;
            self.ground_memory_gpu.key = None;
            return;
        };
        let layout = self.ground_memory_layout(&device);
        let (cols, rows) = ground.dimensions();
        let origin = ground.origin();
        let key = (cols as u32, rows as u32, [origin.x.to_bits(), origin.y.to_bits()]);
        let state = &mut self.ground_memory_gpu;
        let fresh = state.key != Some(key) || state.bind_group.is_none();
        if fresh {
            let cells = Self::ground_memory_cells(&device, cols * rows);
            let params = [origin.x, origin.y, cols as f32, rows as f32];
            state.bind_group = Some(Self::ground_memory_bind_group(&device, &layout, &cells, params));
            state.cells = Some(cells);
            state.key = Some(key);
            state.frames = 0;
        }
        state.frames = state.frames.wrapping_add(1);
        if !fresh && state.frames % GROUND_MEMORY_UPLOAD_INTERVAL != 0 {
            return;
        }
        if let Some(cells) = &state.cells {
            let texels = ground.texels([0, 0, cols - 1, rows - 1]);
            queue.write_buffer(cells, 0, bytemuck::cast_slice(&texels));
        }
    }

    /// The group 2 binding for terrain draws: live memory or the zero word.
    fn ground_memory_binding(&self) -> Option<&BindGroup> {
        self.ground_memory_gpu.bind_group.as_ref().or(self.ground_memory_gpu.neutral.as_ref())
    }
}

#[cfg(test)]
mod ground_memory_gpu_tests {
    use super::*;
    use generals_sim::environment::EnvironmentField;
    use generals_sim::material::Material;

    #[test]
    #[ignore = "requires a serialized native GPU"]
    fn enhanced_terrain_binds_ground_memory_and_classic_keeps_the_zero_texel() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let (device, queue) = (Arc::new(device), Arc::new(queue));
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut visual = TerrainVisualImpl::new();
        visual.create_terrain_pipeline(&device).unwrap();
        // The sea pass shares group 2 with the terrain and must still compile.
        visual.create_water_pipeline(&device).unwrap();
        visual.create_shroud_overlay_pipelines(&device).unwrap();
        visual.create_river_pipeline(&device).unwrap();
        assert!(visual.river_gpu.sea_pipeline.is_some());
        visual.device = Some(Arc::clone(&device));
        visual.queue = Some(Arc::clone(&queue));
        let mut field = EnvironmentField::new(Vec2::new(-32., 16.), 320., 160.);
        field.set_materials(|_| Material::Turf);
        field.blast(Vec2::new(100., 80.), 30., 1.);

        visual.sync_ground_memory(Some(&field));
        assert!(visual.ground_memory_gpu.bind_group.is_none(), "Classic never binds the field");
        assert!(visual.ground_memory_binding().is_some(), "the zero texel keeps group 2 valid");

        visual.set_surface_detail(true, false);
        visual.sync_ground_memory(Some(&field));
        assert_eq!(
            visual.ground_memory_gpu.key,
            Some((20, 10, [(-32f32).to_bits(), 16f32.to_bits()]))
        );
        let live = visual.ground_memory_binding().unwrap() as *const BindGroup;
        assert_ne!(Some(live), visual.ground_memory_gpu.neutral.as_ref().map(|b| b as *const _));
        visual.sync_ground_memory(None);
        assert!(visual.ground_memory_gpu.bind_group.is_none());
        queue.submit([]);
        assert!(pollster::block_on(scope.pop()).is_none());
    }

    /// Draw one white terrain triangle through the shipped pipeline and read
    /// back its centre pixel. `mode` is the packed surface-detail word.
    fn centre_pixel(visual: &TerrainVisualImpl, device: &wgpu::Device, queue: &wgpu::Queue, mode: f32) -> [u8; 4] {
        let extent = wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 };
        let texture = |format, usage| device.create_texture(&wgpu::TextureDescriptor {
            label: None, size: extent, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
        });
        let target = texture(wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let depth = texture(TERRAIN_PIPELINES_DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let white = device.create_texture_with_data(queue, &wgpu::TextureDescriptor {
            label: None, size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[],
        }, wgpu::util::TextureDataOrder::LayerMajor, &[255; 4]);
        let white_view = white.create_view(&Default::default());
        let sampler = device.create_sampler(&Default::default());
        let mut entries: Vec<_> = (0..MAX_TEXTURES_PER_CHUNK as u32)
            .map(|binding| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(&white_view) })
            .collect();
        entries.push(wgpu::BindGroupEntry {
            binding: MAX_TEXTURES_PER_CHUNK as u32, resource: wgpu::BindingResource::Sampler(&sampler),
        });
        let materials = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None, layout: visual.terrain_texture_bind_group_layout.as_ref().unwrap(), entries: &entries,
        });
        let (fog_color, fog_range) = visual.terrain_fog_uniforms();
        let data = TerrainUniforms {
            pulses: Default::default(), wakes: Default::default(), coastal_rocks: Default::default(), wash: Default::default(),
            view_proj: Mat4::IDENTITY.to_cols_array_2d(), view_matrix: Mat4::IDENTITY.to_cols_array_2d(),
            projection_matrix: Mat4::IDENTITY.to_cols_array_2d(), camera_position: [0., 0., 10., mode], time: 0.,
            grid_center_step: [0.; 3], grid_footprint: [0.; 4], grid_tiles: [0; 16], grid_row: [0.; 4],
            fog_color, fog_range,
        };
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None, contents: bytemuck::bytes_of(&data), usage: wgpu::BufferUsages::UNIFORM,
        });
        let camera = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None, layout: visual.terrain_camera_bind_group_layout.as_ref().unwrap(),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let vertices = [Vec3::new(-1., -1., 0.5), Vec3::new(3., -1., 0.5), Vec3::new(-1., 3., 0.5)]
            .map(|p| TerrainVertex::from_components(p, Vec3::Y, (0., 0.), [0; 4], [1., 0., 0., 0.], [1.; 4]));
        let vertex = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None, contents: bytemuck::cast_slice(&vertices), usage: wgpu::BufferUsages::VERTEX,
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: None, size: 256 * 4, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let (target_view, depth_view) = (target.create_view(&Default::default()), depth.create_view(&Default::default()));
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view, resolve_target: None, depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(visual.terrain_pipeline.as_ref().unwrap());
            pass.set_bind_group(0, &camera, &[]);
            pass.set_bind_group(1, &materials, &[]);
            pass.set_bind_group(2, visual.ground_memory_binding().unwrap(), &[]);
            pass.set_vertex_buffer(0, vertex.slice(..));
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(target.as_image_copy(), wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(4) },
        }, extent);
        queue.submit([encoder.finish()]);
        readback.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let mapped = readback.slice(..).get_mapped_range().unwrap();
        let pixel = mapped[256 * 2 + 8..256 * 2 + 12].try_into().unwrap();
        drop(mapped);
        readback.unmap();
        pixel
    }

    #[test]
    #[ignore = "requires a serialized native GPU"]
    fn scorched_memory_darkens_only_enhanced_terrain_pixels() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let (device, queue) = (Arc::new(device), Arc::new(queue));
        let mut visual = TerrainVisualImpl::new();
        visual.create_terrain_pipeline(&device).unwrap();
        visual.device = Some(Arc::clone(&device));
        visual.queue = Some(Arc::clone(&queue));
        let classic = centre_pixel(&visual, &device, &queue, 0.);
        let enhanced = centre_pixel(&visual, &device, &queue, 4.);

        let mut field = EnvironmentField::new(Vec2::splat(-64.), 128., 128.);
        field.set_materials(|_| Material::Snow);
        visual.set_surface_detail(true, false);
        field.wet(Vec2::ZERO, 60., 0.8);
        visual.sync_ground_memory(Some(&field));
        let slush = centre_pixel(&visual, &device, &queue, 4.);
        // The render target is BGRA. Meltwater darkens red more than blue.
        assert!(slush[2] < enhanced[2] && slush[0] > slush[2], "{slush:?} vs {enhanced:?}");

        field.blast(Vec2::ZERO, 60., 1.5);
        for _ in 0..GROUND_MEMORY_UPLOAD_INTERVAL {
            visual.sync_ground_memory(Some(&field));
        }
        let scorched = centre_pixel(&visual, &device, &queue, 4.);
        assert_eq!(centre_pixel(&visual, &device, &queue, 0.), classic, "Classic never reads ground memory");
        let luma = |p: [u8; 4]| p[0] as u32 + p[1] as u32 + p[2] as u32;
        assert!(luma(enhanced) > 0, "the witness draws terrain");
        assert!(luma(scorched) * 2 < luma(enhanced), "{scorched:?} vs {enhanced:?}");
    }
}
