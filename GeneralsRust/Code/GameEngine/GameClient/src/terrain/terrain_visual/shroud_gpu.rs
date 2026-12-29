// C++ ST_SHROUD_TEXTURE / setShroudTex projected dest texture.
// Wakes sample the shroud inline. Water planes, trees and bridges use separate passes.

const SHROUD_SHADER: &str = concat!(
    include_str!("../../shaders/ground_memory.wgsl"),
    include_str!("../../shaders/ground_relief.wgsl"),
    include_str!("../shaders/projected_shroud_sample.wgsl"),
    include_str!("../shaders/shroud_overlay.wgsl"),
);

impl TerrainVisualImpl {
    fn shroud_layout(device: &wgpu::Device) -> BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ST_SHROUD dest bind layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        })
    }

    fn create_shroud_overlay_pipelines(&mut self, device: &wgpu::Device) -> TerrainResult<()> {
        let memory = self.ground_memory_layout(device);
        let Some(camera_layout) = self.gpu.terrain_camera_bind_group_layout.as_ref() else {
            return Err(TerrainError::GPUError(
                "camera layout required for shroud overlay".into(),
            ));
        };
        let bind_layout = Arc::new(Self::shroud_layout(device));
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ST_SHROUD pipeline layout"),
            bind_group_layouts: &[Some(camera_layout.as_ref()), Some(bind_layout.as_ref())],
            immediate_size: 0,
        });
        let ground_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ST_SHROUD displaced terrain"),
            bind_group_layouts: &[Some(camera_layout), Some(&bind_layout), Some(&memory)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ST_SHROUD overlay"),
            source: wgpu::ShaderSource::Wgsl(SHROUD_SHADER.into()),
        });
        let multiply = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Dst,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
        });
        let make = |label: &str, stride: u64, z_compare: wgpu::CompareFunction, fragment: &str| {
            let ground = fragment == "fs_ground";
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(if ground { &ground_layout } else { &pipeline_layout }),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(if ground { "vs_ground" } else { "vs_main" }),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: stride,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x3,
                        }],
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: multiply,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(z_compare),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        // C++ HeightMap.cpp:2138 replays the same terrain VB under the
        // W3DShroud material pass after roads and terrain tracks.
        // The destination view and binding belong to the same device as these pipelines.
        self.overlays.shroud_gpu = ShroudGpuState::default();
        self.overlays.shroud_gpu.terrain_pipeline = Some(make(
            "ST_SHROUD terrain",
            std::mem::size_of::<TerrainVertex>() as u64,
            wgpu::CompareFunction::LessEqual,
            "fs_ground",
        ));
        // Water does not write Z — C++ forces LESSEQUAL on the extra shroud pass.
        self.overlays.shroud_gpu.water_pipeline = Some(make(
            "ST_SHROUD water",
            std::mem::size_of::<WaterGpuVertex>() as u64,
            wgpu::CompareFunction::LessEqual,
            "fs_main",
        ));
        // W3DWaterTracks.cpp:869-896 uses _PresetAlphaShader with the
        // projected shroud as a second source texture, even on additive maps.
        if let Some(water) = self.water_gpu.water_texture_bind_group_layout.as_ref() {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Water track shroud layout"),
                bind_group_layouts: &[
                    Some(camera_layout.as_ref()),
                    Some(water.as_ref()),
                    Some(bind_layout.as_ref()),
                ],
                immediate_size: 0,
            });
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Shrouded water tracks"),
                source: wgpu::ShaderSource::Wgsl(concat!(
                    include_str!("../shaders/projected_shroud_sample.wgsl"),
                    include_str!("../../shaders/surface_lights.wgsl"),
                    include_str!("../shaders/terrain_camera.wgsl"),
                    include_str!("../shaders/surface_flow.wgsl"),
                    include_str!("../shaders/water_swell.wgsl"),
                    include_str!("../shaders/water_shore.wgsl"),
                    include_str!("../shaders/water_surface.wgsl"),
                    include_str!("../shaders/water_churn_none.wgsl"),
                    include_str!("../shaders/water.wgsl"),
                    include_str!("../shaders/water_tracks.wgsl"),
                ).into()),
            });
            self.overlays.shroud_gpu.wake_pipeline = Some(Self::build_water_pipeline(
                device, &layout, &shader, "fs_track", "Water track alpha", wgpu::BlendState::ALPHA_BLENDING,
            ));
        }
        self.overlays.shroud_gpu.road_pipeline = Some(make(
            "ST_SHROUD bridges",
            std::mem::size_of::<OverlayGpuVertex>() as u64,
            wgpu::CompareFunction::LessEqual,
            "fs_main",
        ));
        self.overlays.shroud_gpu.params = Some(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ST_SHROUD params"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
        let sampler = Arc::new(device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ST_SHROUD dest sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        }));
        // C++ setupFlatWaterShader uses a white stage when the scene has no
        // shroud. The immutable disabled uniform yields white without sampling.
        let neutral_params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Disabled projected shroud parameters"),
            contents: bytemuck::bytes_of(&[0.0_f32; 12]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let neutral_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("Disabled projected shroud placeholder"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        self.overlays.shroud_gpu.neutral_bind_group = Some(Self::make_shroud_bind_group(
            device,
            &bind_layout,
            &neutral_view,
            &sampler,
            &neutral_params,
        ));
        self.overlays.shroud_gpu.bind_layout = Some(bind_layout);
        self.overlays.shroud_gpu.sampler = Some(sampler);
        Ok(())
    }

    fn make_shroud_bind_group(
        device: &wgpu::Device,
        layout: &BindGroupLayout,
        view: &TextureView,
        sampler: &Sampler,
        params: &Buffer,
    ) -> BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ST_SHROUD dest bind"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params.as_entire_binding(),
                },
            ],
        })
    }

    /// Lend a synced R8 mask only to this device and this exact frozen input.
    pub fn matching_shroud_sampling_resources(
        &self,
        device: &Arc<wgpu::Device>,
        extent: (u32, u32),
        cells: &[u8],
    ) -> Option<(&Arc<TextureView>, &Arc<Sampler>)> {
        let texture = self.overlays.shroud_gpu.dest_texture.as_ref()?;
        // WGPU object IDs can compare equal across independent instances.
        // Match the device owner actually shared with the render pipeline.
        let receiving_device = self.gpu.device.as_ref()?;
        let current = self.overlays.overlay.shroud_cells.as_ref();
        if !Arc::ptr_eq(receiving_device, device)
            || self.overlays.shroud_gpu.dirty
            || self.overlays.shroud_gpu.bind_group.is_none()
            || (texture.width(), texture.height()) != extent
            || (!std::ptr::eq(current, cells) && current != cells)
        {
            return None;
        }
        Some((
            self.overlays.shroud_gpu.dest_view.as_ref()?,
            self.overlays.shroud_gpu.sampler.as_ref()?,
        ))
    }

    /// Upload the changed projected mask. Returns the number of mask bytes queued.
    fn sync_shroud_dest_texture(&mut self) -> usize {
        if !self.overlays.shroud_gpu.dirty && self.overlays.shroud_gpu.bind_group.is_some() {
            return 0;
        }
        let (Some(device), Some(queue), Some(layout), Some(sampler), Some(buf)) = (
            self.gpu.device.clone(),
            self.gpu.queue.clone(),
            self.overlays.shroud_gpu.bind_layout.clone(),
            self.overlays.shroud_gpu.sampler.clone(),
            self.overlays.shroud_gpu.params.clone(),
        ) else {
            return 0;
        };
        let width = self.overlays.overlay.shroud_width.max(0) as u32;
        let height = self.overlays.overlay.shroud_height.max(0) as u32;
        let cells = Arc::clone(&self.overlays.overlay.shroud_cells);
        let enabled = width > 0 && height > 0 && !cells.is_empty();
        let (w, h) = if enabled { (width, height) } else { (1, 1) };
        let texel_count = w as usize * h as usize;
        let pixels: std::borrow::Cow<'_, [u8]> = if !enabled {
            std::borrow::Cow::Borrowed(&[255])
        } else if let Some(full_grid) = cells.get(..texel_count) {
            std::borrow::Cow::Borrowed(full_grid)
        } else {
            let mut padded = cells.to_vec();
            padded.resize(texel_count, 255);
            std::borrow::Cow::Owned(padded)
        };
        let extent = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let need_new = self
            .overlays.shroud_gpu
            .dest_texture
            .as_ref()
            .is_none_or(|texture| texture.width() != w || texture.height() != h);
        if need_new {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("W3DShroud dest"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                // ST_SHROUD samples only the normalized red channel.
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.overlays.shroud_gpu.dest_view = Some(Arc::new(texture.create_view(&Default::default())));
            self.overlays.shroud_gpu.dest_texture = Some(texture);
            self.overlays.shroud_gpu.bind_group = None;
        }
        let (Some(texture), Some(view)) = (
            self.overlays.shroud_gpu.dest_texture.clone(),
            self.overlays.shroud_gpu.dest_view.clone(),
        ) else {
            return 0;
        };
        let changed_cells = self.overlays.shroud_gpu.changed_cells.take();
        let rect = if need_new {
            Some(ShroudRect { min: [0, 0], end: [w, h] })
        } else {
            changed_cells
        };
        let mut uploaded = 0;
        if let Some(ShroudRect { min: [x, y], end: [end_x, end_y] }) = rect {
            let width = end_x.min(w).saturating_sub(x);
            let height = end_y.min(h).saturating_sub(y);
            if width != 0 && height != 0 {
                let offset = (y as usize * w as usize) + x as usize;
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        origin: wgpu::Origin3d { x, y, z: 0 },
                        ..texture.as_image_copy()
                    },
                    &pixels[offset..],
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(w),
                        rows_per_image: Some(h),
                    },
                    wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                );
                uploaded = width as usize * height as usize;
            }
        }
        let faded = self.sync_shroud_fade(enabled, w, h, &pixels, rect);
        let tint = self.overlays.overlay.shroud_tint.unwrap_or([255; 3]);
        let tint = tint.map(|channel| f32::from(channel) / 255.0);
        let params = [
            self.overlays.overlay.shroud_origin[0],
            self.overlays.overlay.shroud_origin[1],
            self.overlays.overlay.shroud_cell_size.max(1.0),
            if enabled { 1.0 } else { 0.0 },
            w as f32,
            h as f32,
            1.0,
            0.0,
            tint[0],
            tint[1],
            tint[2],
            if self.overlays.overlay.chart_unexplored_ground { 1.0 } else { 0.0 },
        ];
        let param_bits = params.map(f32::to_bits);
        if self.overlays.shroud_gpu.uploaded_params != Some(param_bits) {
            queue.write_buffer(&buf, 0, bytemuck::bytes_of(&params));
            self.overlays.shroud_gpu.uploaded_params = Some(param_bits);
        }
        if self.overlays.shroud_gpu.bound_faded != faded {
            self.overlays.shroud_gpu.bind_group = None;
        }
        if self.overlays.shroud_gpu.bind_group.is_none() {
            let view = if faded { self.overlays.shroud_gpu.fade_view.as_ref().unwrap_or(&view) } else { &view };
            self.overlays.shroud_gpu.bind_group =
                Some(Self::make_shroud_bind_group(&device, &layout, view, &sampler, &buf));
            self.overlays.shroud_gpu.bound_faded = faded;
        }
        self.overlays.shroud_gpu.dirty = false;
        uploaded
    }

    /// Enhanced keeps a second, temporally faded mask for the terrain-owned
    /// passes. Returns whether that copy exists and should be bound. Classic
    /// drops it so its binding is the exact mask, as before.
    fn sync_shroud_fade(
        &mut self,
        enabled: bool,
        w: u32,
        h: u32,
        pixels: &[u8],
        changed: Option<ShroudRect>,
    ) -> bool {
        let (Some(device), Some(queue)) = (self.gpu.device.as_ref(), self.gpu.queue.as_ref()) else {
            return false;
        };
        let gpu = &mut self.overlays.shroud_gpu;
        if !enabled {
            gpu.fade_texture = None;
            gpu.fade_view = None;
            gpu.field = Default::default();
            return false;
        }
        let fresh = gpu.fade_texture.as_ref().is_none_or(|t| t.width() != w || t.height() != h)
            || !gpu.field.fade.matches(w, h);
        if fresh {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("W3DShroud faded ground"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            gpu.field.reset(w, h, pixels);
            upload_shroud_fade(queue, &texture, &gpu.field, [0, 0, w, h]);
            gpu.fade_view = Some(texture.create_view(&Default::default()));
            gpu.fade_texture = Some(texture);
            gpu.bind_group = None;
        } else if let Some(ShroudRect { min: [x, y], end: [end_x, end_y] }) = changed {
            gpu.field.retarget(pixels, [x, y, end_x, end_y]);
        }
        true
    }

    /// Per presented frame, by real elapsed time. The exact mask, the
    /// particles' lookup and the dirty state are untouched.
    pub(crate) fn advance_shroud_fade(&mut self) {
        let dt = self.overlays.shroud_gpu.field.frame_seconds();
        self.advance_shroud_fade_by(dt);
    }

    fn advance_shroud_fade_by(&mut self, dt: f32) {
        let gpu = &mut self.overlays.shroud_gpu;
        let (Some(queue), Some(texture)) = (self.gpu.queue.as_ref(), gpu.fade_texture.as_ref()) else {
            return;
        };
        if gpu.field.settled() {
            return;
        }
        if let Some(rect) = gpu.field.advance(dt) {
            upload_shroud_fade(queue, texture, &gpu.field, rect);
        }
    }

    /// W3DWater.cpp:2906-2918 applies the secondary pass after the
    /// corresponding color draw. Terrain and wakes have their own shroud.
    fn record_shroud_water_pass(&self, pass: &mut RenderPass<'_>) {
        if self.overlays.overlay.shroud_cells.is_empty() {
            return;
        }
        let (Some(pipeline), Some(camera), Some(shroud)) = (
            self.overlays.shroud_gpu.water_pipeline.as_ref(),
            self.gpu.terrain_camera_bind_group.as_ref(),
            self.overlays.shroud_gpu.bind_group.as_ref(),
        ) else {
            return;
        };
        let meshes = self
            .water.water_plane
            .iter()
            .chain(self.water.polygon_water_meshes.iter().filter(|mesh| mesh.river));
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, shroud, &[]);
        for mesh in meshes {
            pass.set_vertex_buffer(0, mesh.vertex_slice());
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }

    fn record_shroud_ground_pass(&self, pass: &mut RenderPass<'_>, visible: &[ChunkId]) {
        if self.overlays.overlay.shroud_cells.is_empty() {
            return;
        }
        let (Some(terrain_pipeline), Some(road_pipeline), Some(camera), Some(shroud)) = (
            self.overlays.shroud_gpu.terrain_pipeline.as_ref(),
            self.overlays.shroud_gpu.road_pipeline.as_ref(),
            self.gpu.terrain_camera_bind_group.as_ref(),
            self.overlays.shroud_gpu.bind_group.as_ref(),
        ) else {
            return;
        };

        pass.set_pipeline(terrain_pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, shroud, &[]);
        let Some(memory) = self.ground_memory_binding() else { return };
        pass.set_bind_group(2, memory, &[]);
        // Replay precisely the chunks selected for the base draw.
        for chunk_id in visible {
            let mesh = &self.chunk_meshes[chunk_id];
            pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }

        // W3DShaderManager's road shader leaves the terrain depth intact, so
        // the terrain replay already shrouds authored roads. Ground overlays
        // using the compatibility pipeline still need their own replay.
        pass.set_pipeline(road_pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, shroud, &[]);
        let ground_overlays = self
            .roads.road_meshes
            .iter()
            .map(|mesh| &mesh.draw)
            .filter(|mesh| {
                mesh.diffuse_mode != RoadDiffuseMode::AuthoredRoad
                    || !self.roads.road_named_bind_groups.contains_key(mesh.texture_key.as_ref())
            })
            .chain(self.bridges.bridge_meshes.iter())
            // Scorches now use the same non-depth-writing path as authored roads.
            .chain(self.objects.prop_meshes.iter())
            .chain(self.viewport.flat_lod_meshes.iter())
            .chain(self.tracks.smudge_mesh.iter());
        for mesh in ground_overlays {
            pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }
}

/// Called for unequal, equal-shaped masks. Equal rows require only a slice comparison.
fn changed_shroud_rectangle(previous: &[u8], next: &[u8], width: usize) -> ShroudRect {
    let mut min = [width as u32, (previous.len() / width) as u32];
    let mut end = [0, 0];
    for (y, (a, b)) in previous.chunks_exact(width).zip(next.chunks_exact(width)).enumerate() {
        if a == b {
            continue;
        }
        let (Some(first), Some(last_rev)) = (
            a.iter().zip(b).position(|(a, b)| a != b),
            a.iter().zip(b).rev().position(|(a, b)| a != b),
        ) else {
            continue;
        };
        let first = first as u32;
        let last = width as u32 - last_rev as u32;
        min[0] = min[0].min(first);
        min[1] = min[1].min(y as u32);
        end[0] = end[0].max(last);
        end[1] = y as u32 + 1;
    }
    ShroudRect { min, end }
}

fn upload_shroud_fade(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    fade: &FogField,
    [x, y, end_x, end_y]: shroud_fade::FadeRect,
) {
    let w = fade.fade.width();
    let (width, height) = (end_x.saturating_sub(x), end_y.saturating_sub(y));
    if width == 0 || height == 0 {
        return;
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { origin: wgpu::Origin3d { x, y, z: 0 }, ..texture.as_image_copy() },
        &fade.texels()[y as usize * w as usize + x as usize..],
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w), rows_per_image: None },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
}
