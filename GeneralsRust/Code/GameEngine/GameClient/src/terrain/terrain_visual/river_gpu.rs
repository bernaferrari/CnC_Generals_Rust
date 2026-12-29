// C++ setupJbaWaterShader / m_riverWaterPixelShader / m_trapezoidWaterPixelShader.

const RIVER_NOISE_REPEAT: f32 = 1.0 / 16.0;
const RIVER_REFLECTION: f32 = 0.1;

const SEA_BUMP_SCALE: f32 = 0.045;
const SEA_REFLECTION_STRENGTH: f32 = 0.45;

fn sea_params_bytes(bump_frame: u32) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&bump_frame.to_le_bytes());
    out[4..8].copy_from_slice(&SEA_BUMP_SCALE.to_le_bytes());
    out[8..12].copy_from_slice(&SEA_REFLECTION_STRENGTH.to_le_bytes());
    out
}

impl TerrainVisualImpl {
    /// WaterRenderObjClass::updateRenderTargetTextures (W3DWater.cpp:1400).
    /// The receiving terrain owns both targets. Never expose them to a
    /// different map, an inactive water type, or an out-of-view plane.
    pub fn sea_mirror_targets(
        &self,
        view_projection: Mat4,
    ) -> Option<(f32, &TextureView, &TextureView)> {
        let level = self.visible_sea_level(view_projection)?;
        self.water.water_plane.as_ref()?;
        let details = self.water_gpu.river_gpu.sea_details.as_ref()?;
        Some((level, &details.mirror, &details.mirror_depth))
    }

    /// Scene collection can precede first-frame GPU hydration. Use the same
    /// map and clip test as the eventual render pass, independent of textures.
    pub fn visible_sea_level(&self, view_projection: Mat4) -> Option<f32> {
        if !self.enabled || !self.config.water_enabled || self.sources.height_map.is_none() {
            return None;
        }
        let ([x0, z0], [x1, z1], level) = self.water.water_rules.sea_plane_bounds()?;
        let corners = [(x0, z0), (x1, z0), (x1, z1), (x0, z1)]
            .map(|(x, z)| view_projection * glam::Vec4::new(x, level, z, 1.));
        // Reject only when all corners lie beyond the same clip plane.
        if corners.iter().all(|p| p.x < -p.w)
            || corners.iter().all(|p| p.x > p.w)
            || corners.iter().all(|p| p.y < -p.w)
            || corners.iter().all(|p| p.y > p.w)
            || corners.iter().all(|p| p.z < 0.)
            || corners.iter().all(|p| p.z > p.w)
        {
            return None;
        }
        Some(level)
    }

    // The animated water mesh spans several ground cells. Keep one copy of
    // the receiving height field across phases, including while paused.
    fn invalidate_water_bed(&mut self) {
        self.water_gpu.river_gpu.seabed = None;
        self.overlays.overlay.polygon_water_depths.clear();
        self.overlays.overlay.polygon_water_mesh_stamp = None;
        self.water.water_plane_inputs = None;
        self.overlays.overlay.water_grid_dirty = true;
    }

    fn water_bed(&self, device: &wgpu::Device) -> Option<&HeightMap> {
        if !self.water.water_rules.show_soft_water_edge
            || self.water.water_presentation.transparent_water_depth <= 0.
            || (self.overlays.overlay.water_areas.is_empty() && !self.water.water_grid_enabled)
        {
            return None;
        }
        let limit = device.limits().max_texture_dimension_2d;
        self.sources.height_map.as_ref().filter(|m| {
            m.width > 1
                && m.height > 1
                && m.width <= limit
                && m.height <= limit
                && m.scale > f32::EPSILON
                && m.heights.len() == m.width as usize * m.height as usize
        })
    }

    // Standing water uses world coordinates and the camera clock. Only a
    // textured river strip needs scrolling UVs or a new phase uniform.
    fn river_texture_phase(&self) -> f32 {
        if self.overlays.overlay.water_areas.iter().any(|area| area.is_river) {
            self.overlays.overlay.river_v_origin
        } else {
            0.0
        }
    }

    fn river_params(&self, device: &wgpu::Device) -> [f32; 12] {
        let mut params = [0.; 12];
        params[..4].copy_from_slice(&[
            self.river_texture_phase(),
            RIVER_NOISE_REPEAT,
            RIVER_REFLECTION,
            0.,
        ]);
        if let Some(map) = self.water_bed(device) {
            params[4..8].copy_from_slice(&[
                map.scale.recip(),
                map.border_size as f32,
                map.min_height,
                map.height_range,
            ]);
            params[8] = self.water.water_presentation.transparent_water_depth;
            params[9] = (self.standing_water_diffuse_packed() >> 24) as f32 / 255.;
        }
        params
    }

    fn upload_water_bed(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
        // Cache the bed incline at shared terrain vertices. Taking a derivative
        // inside each cell makes the surf cut off abruptly at the next cell.
        // The extra channel reuses the four height reads on every frame.
        let (width, height, samples) = if let Some(map) = self.water_bed(device) {
            let mut samples = Vec::with_capacity(map.heights.len());
            for z in 0..map.height {
                for x in 0..map.width {
                    let normal = map.render_normal_at_sample(x, z);
                    let incline = Vec2::new(normal.x, normal.z).length();
                    samples.push([map.get_height_at_index(x, z), incline]);
                }
            }
            (map.width, map.height, samples)
        } else {
            (1, 1, vec![[0.0, 0.0]])
        };
        device
            .create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some("Standing water terrain height and incline"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rg32Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                bytemuck::cast_slice(&samples),
            )
            .create_view(&Default::default())
    }

    fn create_river_pipeline(&mut self, device: &wgpu::Device) -> TerrainResult<()> {
        // The sea shares the terrain's ground memory group.
        let ground_memory_layout = self.ground_memory_layout(device);
        let Some(camera_layout) = self.gpu.terrain_camera_bind_group_layout.as_ref() else {
            return Err(TerrainError::GPUError(
                "camera layout required for river pipeline".into(),
            ));
        };
        let Some(shroud_layout) = self.overlays.shroud_gpu.bind_layout.as_ref() else {
            return Err(TerrainError::GPUError(
                "shroud layout required for trapezoid water".into(),
            ));
        };
        let bind_layout = Arc::new(device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("JBA river bind layout"),
                entries: &[
                    tex_entry(0),
                    sampler_entry(1),
                    tex_entry(2),
                    tex_entry(3),
                    tex_entry(4),
                    wgpu::BindGroupLayoutEntry {
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        ..tex_entry(6)
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            },
        ));
        let river_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("JBA river pipeline layout"),
            bind_group_layouts: &[
                Some(camera_layout.as_ref()),
                Some(bind_layout.as_ref()),
                Some(ground_memory_layout.as_ref()),
            ],
            immediate_size: 0,
        });
        let trapezoid_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("JBA trapezoid pipeline layout"),
            bind_group_layouts: &[
                Some(camera_layout.as_ref()),
                Some(bind_layout.as_ref()),
                Some(ground_memory_layout.as_ref()),
                Some(shroud_layout.as_ref()),
            ],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("JBA river shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../shaders/projected_shroud_sample.wgsl"),
                    include_str!("../../shaders/surface_lights.wgsl"),
                    include_str!("../shaders/terrain_camera.wgsl"),
                    include_str!("../shaders/surface_flow.wgsl"),
                    include_str!("../shaders/water_swell.wgsl"),
                    include_str!("../shaders/water_shore.wgsl"),
                    include_str!("../shaders/water_surface.wgsl"),
                    include_str!("../../shaders/ground_memory.wgsl"),
                    include_str!("../shaders/water_churn.wgsl"),
                    include_str!("../shaders/water_river.wgsl"),
                )
                .into(),
            ),
        });
        let make_pipeline = |label: &str,
                             layout: &wgpu::PipelineLayout,
                             fragment: &str,
                             blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(WaterGpuVertex::desc())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(blend),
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
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        self.water_gpu.river_gpu.pipeline = Some(make_pipeline(
            "JBA river pipeline",
            &river_layout,
            "fs_river",
            wgpu::BlendState::ALPHA_BLENDING,
        ));
        self.water_gpu.river_gpu.trapezoid_pipeline = Some(make_pipeline(
            "JBA trapezoid pipeline",
            &trapezoid_layout,
            "fs_trapezoid",
            wgpu::BlendState::ALPHA_BLENDING,
        ));
        // C++ drawRiverWater additive override (W3DWater.cpp:2882-2883):
        // SRCBLEND=SRCALPHA on top of PresetAdditiveShader => SRCALPHA, ONE.
        self.water_gpu.river_gpu.river_additive_pipeline = Some(make_pipeline(
            "JBA river additive pipeline",
            &river_layout,
            "fs_river",
            wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
            },
        ));
        // C++ setupFlatWaterShader additive (PresetAdditiveShader): ONE, ONE.
        self.water_gpu.river_gpu.trapezoid_additive_pipeline = Some(make_pipeline(
            "JBA trapezoid additive pipeline",
            &trapezoid_layout,
            "fs_trapezoid",
            wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
            },
        ));
        self.water_gpu.river_gpu.bind_layout = Some(bind_layout);
        let params = self.river_params(device);
        let make_params = |label: &str, is_trapezoid| {
            let mut data = params;
            data[3] = is_trapezoid;
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::bytes_of(&data),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
        };
        self.water_gpu.river_gpu.params = Some(make_params("JBA river params", 0.0));
        self.water_gpu.river_gpu.trapezoid_params = Some(make_params("JBA trapezoid params", 1.0));
        self.water_gpu.river_gpu.uploaded_params = Some(params);
        // C++ W3DWater.cpp:1799-1844: drawSea 32-frame bump + reflection pipeline.
        let sea_bind_layout = Arc::new(device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("Sea water bump+reflection bind layout"),
                entries: &[
                    tex_entry(0),
                    sampler_entry(1),
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2Array,
                            multisampled: false,
                        },
                        count: None,
                    },
                    tex_entry(3),
                    sampler_entry(4),
                    tex_entry(6),
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            },
        ));
        let sea_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Sea water pipeline layout"),
            bind_group_layouts: &[
                Some(camera_layout.as_ref()),
                Some(sea_bind_layout.as_ref()),
                Some(ground_memory_layout.as_ref()),
            ],
            immediate_size: 0,
        });
        let sea_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Sea water bump+reflection shader"),
            source: wgpu::ShaderSource::Wgsl(concat!(
                include_str!("../../shaders/surface_lights.wgsl"),
                include_str!("../shaders/terrain_camera.wgsl"),
                include_str!("../shaders/surface_flow.wgsl"),
                include_str!("../shaders/water_swell.wgsl"),
                include_str!("../shaders/water_shore.wgsl"),
                include_str!("../shaders/water_surface.wgsl"),
                include_str!("../../shaders/ground_memory.wgsl"),
                include_str!("../shaders/water_sea.wgsl"),
            ).into()),
        });
        let make_sea_pipeline = |label: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&sea_layout),
                vertex: wgpu::VertexState {
                    module: &sea_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(WaterGpuVertex::desc())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &sea_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(blend),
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
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        self.water_gpu.river_gpu.sea_pipeline = Some(make_sea_pipeline(
            "Sea water bump+reflection pipeline",
            wgpu::BlendState::ALPHA_BLENDING,
        ));
        self.water_gpu.river_gpu.sea_additive_pipeline = Some(make_sea_pipeline(
            "Sea water additive pipeline",
            wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
            },
        ));
        self.water_gpu.river_gpu.sea_bind_layout = Some(sea_bind_layout);
        let initial_bump_frame = self.overlays.overlay.bump_frame.rem_euclid(NUM_BUMP_FRAMES);
        self.water_gpu.river_gpu.sea_params = Some(device.create_buffer_init(
            &wgpu::util::BufferInitDescriptor {
                label: Some("Sea water params"),
                contents: &sea_params_bytes(initial_bump_frame as u32),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        ));
        self.water_gpu.river_gpu.uploaded_bump_frame = Some(initial_bump_frame);
        self.water_gpu.river_gpu.sea_bind_group = None;
        // Both groups retain the buffers they were made with.
        self.water_gpu.river_gpu.bind_group = None;
        self.water_gpu.river_gpu.trapezoid_bind_group = None;
        Ok(())
    }

    // C++ WaterRenderObjClass::updateMapOverrides changes m_riverTexture to
    // the owner's StandingWaterTexture (W3DWater.cpp:1110–1117).
    fn ensure_water_materials(&mut self, device: &wgpu::Device) {
        self.ensure_water_texture_bind_group(device);
        let (Some(surface), Some(sampler), Some(layout), Some(params), Some(trapezoid_params)) = (
            self.water_gpu.water_texture.as_ref(),
            self.water_gpu.water_sampler.as_ref(),
            self.water_gpu.river_gpu.bind_layout.as_ref(),
            self.water_gpu.river_gpu.params.as_ref(),
            self.water_gpu.river_gpu.trapezoid_params.as_ref(),
        ) else {
            return;
        };
        // W3DWater.cpp:881 creates mirror resources only for the shader sea.
        // Reevaluate this independently of the river albedo on a map switch.
        let sea = self.water.water_plane.is_some();
        if !sea {
            self.water_gpu.river_gpu.sea_bind_group = None;
            self.water_gpu.river_gpu.sea_details = None;
        }
        // A single texel satisfies the shared layout on dry maps and in Classic.
        // Rebind when the detail setting changes without a map reload.
        let needs_bed = self.water_bed(device).is_some();
        if let Some(view) = &self.water_gpu.river_gpu.seabed
            && (view.texture().width() > 1) != needs_bed
        {
            self.water_gpu.river_gpu.seabed = None;
        }
        if (!sea || self.water_gpu.river_gpu.sea_bind_group.is_some())
            && self.water_gpu.river_gpu.seabed.is_some()
            && self.water_gpu.river_gpu.bind_group.is_some()
            && self.water_gpu.river_gpu.trapezoid_bind_group.is_some()
            && self.water_gpu.river_gpu.river_tex.as_ref() == Some(surface)
        {
            return;
        }
        if self.water_gpu.river_gpu.detail_views.is_none() {
            let Some(queue) = self.gpu.queue.as_ref() else {
                return;
            };
            let load_view = |name, rgba, fallback_label| {
                self.load_first_available_named_texture(device, &[name], 4)
                    .unwrap_or_else(|| {
                        Self::create_solid_rgba_texture(device, queue, rgba, fallback_label)
                    })
                    .create_view(&wgpu::TextureViewDescriptor::default())
            };
            self.water_gpu.river_gpu.detail_views = Some(RiverDetailViews {
                sparkle: load_view(
                    "WaterSurfaceBubbles.tga",
                    [220, 230, 255, 80],
                    "sparkle fallback",
                ),
                noise: load_view("Noise0000.tga", [90, 90, 90, 255], "noise fallback"),
                edge: load_view("TWAlphaEdge.tga", [255, 255, 255, 255], "alpha-edge fallback"),
            });
        }
        let Some(details) = self.water_gpu.river_gpu.detail_views.as_ref() else {
            return;
        };
        if self.water_gpu.river_gpu.seabed.is_none() {
            let Some(queue) = self.gpu.queue.as_ref() else { return };
            self.water_gpu.river_gpu.seabed = Some(self.upload_water_bed(device, queue));
        }
        let Some(bed) = self.water_gpu.river_gpu.seabed.as_ref() else { return };
        let river_view = surface.create_view(&wgpu::TextureViewDescriptor::default());
        let make_bind = |label: &str, params: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: layout.as_ref(),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&river_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&details.sparkle),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&details.noise),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&details.edge),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(bed),
                    },
                ],
            })
        };
        let bind = make_bind("JBA river bind", params);
        let trapezoid_bind = make_bind("JBA trapezoid bind", trapezoid_params);
        self.water_gpu.river_gpu.river_tex = Some(surface.clone());
        self.water_gpu.river_gpu.bind_group = Some(bind);
        self.water_gpu.river_gpu.trapezoid_bind_group = Some(trapezoid_bind);

        if !sea {
            return;
        }

        // C++ W3DWater.cpp:1799-1844: build 32-frame bump texture array + reflection bind group.
        if let (Some(sea_layout), Some(sea_params), Some(queue)) = (
            self.water_gpu.river_gpu.sea_bind_layout.as_ref(),
            self.water_gpu.river_gpu.sea_params.as_ref(),
            self.gpu.queue.as_ref(),
        ) {
            if self.water_gpu.river_gpu.sea_details.is_none() {
                let bump_tex = Self::create_animated_water_bump_array(device, queue);
                let bump_array = bump_tex.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("Sea water 32-frame bump array view"),
                    dimension: Some(wgpu::TextureViewDimension::D2Array),
                    ..Default::default()
                });
                let reflection_tex = self
                    .load_first_available_named_texture(
                        device,
                        &["TSkyBox.tga", "SkyBox.tga", "TWWater01.tga"],
                        1,
                    )
                    .unwrap_or_else(|| {
                        Self::create_solid_rgba_texture(
                            device,
                            queue,
                            [210, 228, 245, 255],
                            "sea reflection fallback",
                        )
                    });
                let sky = reflection_tex.create_view(&wgpu::TextureViewDescriptor::default());
                let attachment = |name, format, usage| {
                    let size = super::w3d_overlay_mesh::SEA_REFLECTION_SIZE;
                    device.create_texture(&wgpu::TextureDescriptor {
                        label: Some(name),
                        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                        view_formats: &[],
                    }).create_view(&Default::default())
                };
                let mirror = attachment(
                    "Sea mirror color",
                    wgpu::TextureFormat::Bgra8Unorm,
                    wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                );
                let mirror_depth = attachment(
                    "Sea mirror depth",
                    TERRAIN_PIPELINES_DEPTH_FORMAT,
                    wgpu::TextureUsages::empty(),
                );
                let reflection_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("Sea reflection clamp sampler"),
                    address_mode_u: wgpu::AddressMode::ClampToEdge,
                    address_mode_v: wgpu::AddressMode::ClampToEdge,
                    address_mode_w: wgpu::AddressMode::ClampToEdge,
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    mipmap_filter: wgpu::MipmapFilterMode::Linear,
                    ..Default::default()
                });
                self.water_gpu.river_gpu.sea_details = Some(SeaDetailViews {
                    bump_array,
                    sky,
                    mirror,
                    mirror_depth,
                    reflection_sampler,
                });
            }
            if let Some(sea_details) = self.water_gpu.river_gpu.sea_details.as_ref() {
                let sea_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Sea water bump+reflection bind"),
                    layout: sea_layout.as_ref(),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&river_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&sea_details.bump_array),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&sea_details.sky),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Sampler(
                                &sea_details.reflection_sampler,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: sea_params.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(&sea_details.mirror),
                        },
                    ],
                });
                self.water_gpu.river_gpu.sea_bind_group = Some(sea_bind);
            }
        }
    }

    /// Upload the live `bump_frame` (0..32) to the sea shader uniform buffer.
    fn sync_sea_params(&mut self) -> bool {
        let bump_frame = self.overlays.overlay.bump_frame.rem_euclid(NUM_BUMP_FRAMES);
        if self.water_gpu.river_gpu.uploaded_bump_frame == Some(bump_frame) {
            return false;
        }
        let (Some(queue), Some(sea_params)) =
            (self.gpu.queue.as_ref(), self.water_gpu.river_gpu.sea_params.as_ref())
        else {
            return false;
        };
        queue.write_buffer(sea_params, 0, &sea_params_bytes(bump_frame as u32));
        self.water_gpu.river_gpu.uploaded_bump_frame = Some(bump_frame);
        true
    }

    /// Generate a seamless 32-frame 64×64 ripple bump texture array
    /// (`m_pBumpTexture[0..32]`, W3DWater.cpp:1208-1211, :1833).
    fn create_animated_water_bump_array(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> wgpu::Texture {
        const SIZE: u32 = 64;
        const LAYERS: u32 = NUM_BUMP_FRAMES as u32;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Sea water 32-frame bump array"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: LAYERS,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let two_pi = std::f32::consts::TAU;
        let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
        for frame in 0..LAYERS {
            let phase = (frame as f32 / LAYERS as f32) * two_pi;
            for y in 0..SIZE {
                let fy = (y as f32 / SIZE as f32) * two_pi;
                for x in 0..SIZE {
                    let fx = (x as f32 / SIZE as f32) * two_pi;
                    let du = 0.5
                        + 0.25 * (fx * 2.0 + phase).sin()
                        + 0.15 * (fx * 3.0 - fy * 2.0 + phase).cos()
                        + 0.10 * (fy * 4.0 - phase).sin();
                    let dv = 0.5
                        + 0.25 * (fy * 2.0 - phase).cos()
                        + 0.15 * (fx * 2.0 + fy * 3.0 + phase).sin()
                        + 0.10 * (fx * 4.0 + phase).cos();
                    let luma = 0.5
                        + 0.30 * (fx * 2.0 + fy * 2.0 + phase).sin()
                        + 0.20 * (fx * 3.0 - fy * 3.0 - phase).cos();
                    let idx = ((y * SIZE + x) * 4) as usize;
                    pixels[idx] = (du.clamp(0.0, 1.0) * 255.0) as u8;
                    pixels[idx + 1] = (dv.clamp(0.0, 1.0) * 255.0) as u8;
                    pixels[idx + 2] = (luma.clamp(0.0, 1.0) * 255.0) as u8;
                    pixels[idx + 3] = 255;
                }
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: frame,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIZE * 4),
                    rows_per_image: Some(SIZE),
                },
                wgpu::Extent3d {
                    width: SIZE,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
            );
        }
        texture
    }

    /// Refresh both materials on phase, lighting or shoreline changes.
    fn sync_river_params(&mut self) -> bool {
        let Some(device) = self.gpu.device.as_ref() else { return false };
        let params = self.river_params(device);
        if self.water_gpu.river_gpu.uploaded_params == Some(params) {
            return false;
        }
        let (Some(queue), Some(river), Some(trapezoid)) = (
            self.gpu.queue.as_ref(),
            self.water_gpu.river_gpu.params.as_ref(),
            self.water_gpu.river_gpu.trapezoid_params.as_ref(),
        ) else {
            return false;
        };
        for (buffer, is_trapezoid) in [(river, 0.0), (trapezoid, 1.0)] {
            let mut data = params;
            data[3] = is_trapezoid;
            queue.write_buffer(buffer, 0, bytemuck::bytes_of(&data));
        }
        self.water_gpu.river_gpu.uploaded_params = Some(params);
        true
    }

    fn load_first_available_named_texture(
        &self,
        device: &wgpu::Device,
        names: &[&str],
        mip_levels: u32,
    ) -> Option<wgpu::Texture> {
        for name in names {
            for path in Self::water_texture_path_candidates(name) {
                if let Ok(texture) = self.load_texture_from_path_with_mips(device, &path, mip_levels) {
                    return Some(texture);
                }
            }
        }
        None
    }

    fn create_solid_rgba_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rgba: [u8; 4],
        label: &str,
    ) -> wgpu::Texture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        texture
    }

    /// Resolve the mounted stage-zero wake materials before the receiving
    /// map's first water draw. The W3D texture loader prefers a DDS sibling
    /// and WaterTracksObj::init requests all levels retained by DDSFileClass.
    pub fn hydrate_mounted_water_track_textures(
        &mut self,
        mut read_texture: impl FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let (Some(device), Some(queue), Some(layout)) = (
            self.gpu.device.as_ref(),
            self.gpu.queue.as_ref(),
            self.water_gpu.water_texture_bind_group_layout.as_ref(),
        ) else {
            return;
        };
        let mut seen = HashSet::new();
        let mut textures = Vec::new();
        for name in self.water_fx.water_tracks.active_texture_names() {
            if !seen.insert(name) || self.water_gpu.water_named_bind_groups.contains_key(name) {
                continue;
            }
            let path = name.replace('\\', "/");
            let texture = ["dds", "tga"].into_iter().find_map(|extension| {
                let candidate = Path::new(&path).with_extension(extension);
                let bytes = read_texture(candidate.to_str()?)?;
                Self::upload_runtime_texture(device, queue, &candidate, &bytes, u32::MAX).ok()
            });
            if let Some(texture) = texture {
                textures.push((name.to_owned(), texture));
            }
        }
        if !textures.is_empty() {
            let device = Arc::clone(device);
            let layout = Arc::clone(layout);
            for (name, texture) in textures {
                self.bind_water_track_texture(&device, &layout, &name, texture);
            }
        }
    }

    fn ensure_named_water_bind_group(&mut self, device: &wgpu::Device, name: &str) {
        if name.is_empty() || self.water_gpu.water_named_bind_groups.contains_key(name) {
            return;
        }
        let Some(layout) = self.water_gpu.water_texture_bind_group_layout.clone() else {
            return;
        };
        let Some(queue) = self.gpu.queue.clone() else {
            return;
        };
        let texture = self
            .load_first_available_named_texture(device, &[name], u32::MAX)
            .unwrap_or_else(|| {
                Self::create_solid_rgba_texture(
                    device,
                    queue.as_ref(),
                    // A solid pale fallback exposes the entire wake rectangle
                    // on dry land when a map's foam texture is missing.
                    [255, 255, 255, 0],
                    "transparent missing wake",
                )
            });
        self.bind_water_track_texture(device, &layout, name, texture);
    }

    fn bind_water_track_texture(
        &mut self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        name: &str,
        texture: wgpu::Texture,
    ) {
        let sampler = self.water_gpu.water_sampler.get_or_insert_with(|| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Water Track Sampler"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                address_mode_w: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            })
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Water track named bind"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        self.water_gpu.water_named_bind_groups.insert(
            name.to_string(),
            NamedWaterBind {
                _texture: texture,
                bind_group,
            },
        );
    }
}

fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}
