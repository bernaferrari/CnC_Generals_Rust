const ROAD_SHADER: &str = concat!(
    include_str!("../../shaders/surface_lights.wgsl"),
    include_str!("../shaders/terrain_camera.wgsl"),
    include_str!("../../shaders/ground_placement.wgsl"),
    include_str!("../../shaders/light_rolloff.wgsl"),
    include_str!("../../shaders/ground_lighting.wgsl"),
    include_str!("../../shaders/ground_memory.wgsl"),
    include_str!("../../shaders/contamination.wgsl"),
    include_str!("../../shaders/road.wgsl"),
);

const TERRAIN_SHADER: &str = concat!(
    include_str!("../../shaders/surface_lights.wgsl"),
    include_str!("../shaders/terrain_camera.wgsl"),
    include_str!("../../shaders/ground_placement.wgsl"),
    include_str!("../../shaders/light_rolloff.wgsl"),
    include_str!("../../shaders/ground_lighting.wgsl"),
    include_str!("../../shaders/ground_memory.wgsl"),
    include_str!("../../shaders/contamination.wgsl"),
    include_str!("../../shaders/ground_relief.wgsl"),
    include_str!("../shaders/surface_flow.wgsl"),
    include_str!("../../shaders/terrain.wgsl"),
    include_str!("../shaders/meadow.wgsl"),
);

// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

impl TerrainVisualImpl {
    /// Create terrain render pipeline
    fn create_terrain_pipeline(&mut self, device: &wgpu::Device) -> TerrainResult<()> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Terrain Shader"),
            source: wgpu::ShaderSource::Wgsl(TERRAIN_SHADER.into()),
        });

        self.prepare_surface_lattice(device, &shader);
        let camera_layout = Arc::new(device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("Terrain Camera Bind Group Layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            },
        ));

        let mut texture_entries: Vec<wgpu::BindGroupLayoutEntry> = (0..MAX_TEXTURES_PER_CHUNK)
            .map(|binding| wgpu::BindGroupLayoutEntry {
                binding: binding as u32,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            })
            .collect();

        texture_entries.push(wgpu::BindGroupLayoutEntry {
            binding: MAX_TEXTURES_PER_CHUNK as u32,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });

        let texture_layout = Arc::new(device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("Terrain Texture Bind Group Layout"),
                entries: &texture_entries,
            },
        ));

        self.terrain_camera_bind_group_layout = Some(Arc::clone(&camera_layout));
        self.terrain_texture_bind_group_layout = Some(Arc::clone(&texture_layout));

        let ground_memory_layout = self.ground_memory_layout(device);
        let bind_group_layouts = [
            Some(camera_layout.as_ref()),
            Some(texture_layout.as_ref()),
            Some(ground_memory_layout.as_ref()),
        ];
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Terrain Pipeline Layout"),
            bind_group_layouts: &bind_group_layouts,
            immediate_size: 0,
        });

        let ground_pipeline = |entry, single_top: bool, wakes: bool| device.create_render_pipeline(
            &wgpu::RenderPipelineDescriptor {
                label: Some("Terrain Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(TerrainVertex::desc())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[
                            ("single_top", f64::from(single_top)),
                            ("trace_wakes", f64::from(wakes)),
                            // The full wake shader is already memory bound at 4K.
                            ("cached_surface", f64::from(!wakes)),
                        ],
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            },
        );
        let variants = |single_top| GroundPipelines {
            undisturbed: ground_pipeline("fs_undisturbed", single_top, false),
            marked: ground_pipeline("fs_main", single_top, false),
            wake: ground_pipeline("fs_main", single_top, true),
        };
        self.terrain_pipeline = Some(variants(false));
        self.single_top_pipelines = Some(variants(true));

        self.create_extra_blend_pipeline(device, &shader, &pipeline_layout);

        let depth_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Terrain Depth Pipeline Layout"),
                // vs_main sinks Enhanced craters, so depth reads group 2 too.
                bind_group_layouts: &[Some(camera_layout.as_ref()), None, Some(ground_memory_layout.as_ref())],
                immediate_size: 0,
            });

        let meadow_pipeline = |entry, stride, attributes: &[wgpu::VertexAttribute]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Rooted meadow tufts"),
            layout: Some(&depth_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some(entry),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: stride,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes,
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_meadow"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                // Keep the underlying receiver for projected shadows and decals.
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
            })
        };
        self.meadow_pipeline = Some(meadow_pipeline("vs_meadow",
            std::mem::size_of::<[MeadowCorner; 3]>() as u64,
            &wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Float32x3,
                3 => Unorm8x4, 4 => Float32x3, 5 => Unorm8x4]));
        let prepared = meadow_pipeline("vs_prepared_meadow", BLADE_BYTES,
            &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4]);
        self.meadow_compute = Some(MeadowCompute::new(device, &shader, &camera_layout, &ground_memory_layout, prepared));
        // Debug A/B captures retain the exact same ground material and simulation.
        #[cfg(debug_assertions)]
        if std::env::var_os("GENERALS_DISABLE_MEADOW_BLADES").is_some() {
            self.meadow_pipeline = None;
        }

        self.terrain_depth_pipeline = Some(device.create_render_pipeline(
            &wgpu::RenderPipelineDescriptor {
                label: Some("Terrain Depth Pipeline"),
                layout: Some(&depth_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(TerrainVertex::desc())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: None,
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            },
        ));

        Ok(())
    }

    /// C++ `HeightMap.cpp` draws the extra blend with depth writes disabled.
    fn create_extra_blend_pipeline(
        &mut self,
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        pipeline_layout: &wgpu::PipelineLayout,
    ) {
        self.extra_blend_pipeline = Some(device.create_render_pipeline(
            &wgpu::RenderPipelineDescriptor {
                label: Some("Terrain Extra Blend Pipeline"),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_extra_blend"),
                    buffers: &[Some(TerrainVertex::desc())],
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[("terrain_color_floor", f64::from(super::chunk::COLOR_FLOOR))],
                        ..Default::default()
                    },
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_extra_blend"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    // Coplanar overlay over the base terrain mesh; tiny negative
                    // bias prevents Z-fighting flashes on steep mountain slopes.
                    bias: wgpu::DepthBiasState {
                        constant: -1,
                        slope_scale: -1.0,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            },
        ));
    }

    fn create_skybox_background_pipeline(&mut self, device: &wgpu::Device) -> TerrainResult<()> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Terrain Skybox Background Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/skybox_background.wgsl").into()),
        });

        let bind_group_layout = Arc::new(device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("Terrain Skybox Background Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            },
        ));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Terrain Skybox Background Pipeline Layout"),
            bind_group_layouts: &[Some(bind_group_layout.as_ref())],
            immediate_size: 0,
        });

        self.skybox_background_pipeline = Some(device.create_render_pipeline(
            &wgpu::RenderPipelineDescriptor {
                label: Some("Terrain Skybox Background Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            },
        ));

        self.skybox_background_bind_group_layout = Some(bind_group_layout);
        Ok(())
    }

    /// Create water render pipeline
    fn build_water_pipeline(
        device: &wgpu::Device,
        pipeline_layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        fragment: &str,
        label: &str,
        blend: wgpu::BlendState,
    ) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(WaterVertex::desc())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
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
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            // C++ water shaders are PASS_LEQUAL (SC_ALPHA_BLEND /
            // PresetAlphaShader family, W3DWater.cpp:107-131): water must
            // z-test against the whole scene it renders after.
            depth_stencil: Some(wgpu::DepthStencilState {
                format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        })
    }

    fn create_water_pipeline(&mut self, device: &wgpu::Device) -> TerrainResult<()> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Water Shader"),
            source: wgpu::ShaderSource::Wgsl(concat!(
                include_str!("../../shaders/surface_lights.wgsl"),
                include_str!("../shaders/terrain_camera.wgsl"),
                include_str!("../shaders/surface_flow.wgsl"),
                include_str!("../shaders/water_swell.wgsl"),
                include_str!("../shaders/water_shore.wgsl"),
                include_str!("../../shaders/ground_memory.wgsl"),
                include_str!("../shaders/water_churn.wgsl"),
                include_str!("../shaders/water.wgsl"),
            ).into()),
        });
        let ground_memory_layout = self.ground_memory_layout(device);

        let Some(camera_layout) = self.terrain_camera_bind_group_layout.as_ref() else {
            return Err(TerrainError::GPUError(
                "terrain camera bind group layout must exist before water pipeline creation"
                    .to_string(),
            ));
        };

        // Group 0 = terrain camera (view_proj). Group 1 = one albedo + sampler.
        // Do not declare group-0 bindings 1-7; those are never created.
        let texture_layout = Arc::new(device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("Water Texture Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            },
        ));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Water Pipeline Layout"),
            bind_group_layouts: &[Some(camera_layout.as_ref()), Some(texture_layout.as_ref())],
            immediate_size: 0,
        });
        self.water_texture_bind_group_layout = Some(texture_layout);

        // Only the open-water surface reads the shared ground memory.
        let surface_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Water Surface Pipeline Layout"),
            bind_group_layouts: &[
                Some(camera_layout.as_ref()),
                self.water_texture_bind_group_layout.as_deref(),
                Some(ground_memory_layout.as_ref()),
            ],
            immediate_size: 0,
        });
        let make_pipeline = |label: &str, blend: wgpu::BlendState| {
            Self::build_water_pipeline(device, &surface_layout, &shader, "fs_main", label, blend)
        };
        self.water_pipeline = Some(make_pipeline(
            "Water Pipeline",
            wgpu::BlendState::ALPHA_BLENDING,
        ));
        self.wake_pipeline = Some(Self::build_water_pipeline(
            device, &pipeline_layout, &shader, "fs_wake", "Water track alpha without shroud",
            wgpu::BlendState::ALPHA_BLENDING,
        ));
        self.water_additive_pipeline = Some(make_pipeline(
            "Water Additive Pipeline",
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
        self.shoreline_alpha_pipeline = Some(device.create_render_pipeline(
            &wgpu::RenderPipelineDescriptor {
                label: Some("Shoreline Destination Alpha Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(WaterVertex::desc())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_shoreline_alpha"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(wgpu::BlendState::REPLACE),
                        // C++ BaseHeightMap.cpp:2456: D3DCOLORWRITEENABLE_ALPHA only.
                        write_mask: wgpu::ColorWrites::ALPHA,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: -1,
                        slope_scale: -1.0,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            },
        ));

        Ok(())
    }

    /// Create road render pipeline
    fn create_road_pipeline(&mut self, device: &wgpu::Device) -> TerrainResult<()> {
        let memory = self.ground_memory_layout(device);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Road Shader"),
            source: wgpu::ShaderSource::Wgsl(ROAD_SHADER.into()),
        });

        let Some(camera_layout) = self.terrain_camera_bind_group_layout.as_ref() else {
            return Err(TerrainError::InitializationError(
                "Terrain camera bind group layout must exist before road pipeline creation"
                    .to_string(),
            ));
        };

        // Same texture+sampler pattern as the terrain/skybox fragment layouts.
        // C++ RoadType::applyTexture binds slot 0 with REPEAT addressing.
        let texture_layout = Arc::new(device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("Road Texture Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            },
        ));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Road Pipeline Layout"),
            bind_group_layouts: &[Some(camera_layout.as_ref()), Some(texture_layout.as_ref())],
            immediate_size: 0,
        });
        let enhanced_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Road surface response"),
            bind_group_layouts: &[
                Some(camera_layout.as_ref()),
                Some(texture_layout.as_ref()),
                Some(memory.as_ref()),
            ],
            immediate_size: 0,
        });
        self.road_texture_bind_group_layout = Some(texture_layout);

        let ground_overlay_pipeline = |label, vertex_entry, vertex_layout, fragment, write_depth| {
            let pipeline_layout = match fragment {
                "fs_main_placement" | "fs_texture_diffuse_placement" => &enhanced_layout,
                _ => &pipeline_layout,
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex_entry),
                    buffers: &[Some(vertex_layout)],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: (fragment != "fs_imprint").then_some(wgpu::DepthStencilState {
                    format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                    depth_write_enabled: Some(write_depth),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual), // Roads should render on top of terrain
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: -2,
                        slope_scale: -1.0,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            })
        };
        self.road_pipeline = Some(ground_overlay_pipeline(
            "Road Pipeline",
            "vs_main",
            RoadVertex::desc(),
            "fs_main",
            true,
        ));
        self.scorch_pipeline = Some(ground_overlay_pipeline(
            "Scorch relief", "vs_scorch", RoadVertex::desc(), "fs_scorch", false,
        ));
        self.imprint_pipelines = Some([
            ground_overlay_pipeline("Impact material bake", "vs_imprint", RoadVertex::desc(), "fs_imprint", false),
            ground_overlay_pipeline("Lit impact material", "vs_scorch", RoadVertex::desc(), "fs_lit_imprint", false),
        ]);
        self.terrain_alpha_pipeline = Some(ground_overlay_pipeline(
            "Terrain Alpha Pipeline",
            "vs_main",
            RoadVertex::desc(),
            "fs_texture_diffuse",
            false,
        ));
        // Only road draws use these variants. Props, snow, tracks and bibs
        // share the ordinary pipelines and must never inherit placement tint.
        self.placement_road_pipelines = Some([
            ground_overlay_pipeline("Road placement", "vs_main", RoadVertex::desc(), "fs_main_placement", true),
            ground_overlay_pipeline("Authored road placement", "vs_main", RoadVertex::desc(), "fs_texture_diffuse_placement", false),
        ]);
        self.tank_track_pipeline = Some(ground_overlay_pipeline(
            "Tank Track Pipeline",
            "vs_tank_track",
            TerrainTrackVertex::gpu_layout(),
            "fs_track",
            false,
        ));
        self.snow_pipeline = Some(
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Snow Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(RoadVertex::desc())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_snow"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                    // C++ W3DSnow.cpp:384 _PresetAlphaShader DEPTH_WRITE_DISABLE.
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            }),
        );


        Ok(())
    }

    fn create_tree_pipeline(&mut self, device: &wgpu::Device) -> TerrainResult<()> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Tree Shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../shaders/projected_shroud_sample.wgsl"),
                    include_str!("../../shaders/surface_lights.wgsl"),
                    include_str!("../shaders/terrain_camera.wgsl"),
                    include_str!("../shaders/surface_flow.wgsl"),
                    include_str!("../../shaders/tree.wgsl"),
                ).into(),
            ),
        });

        let Some(camera_layout) = self.terrain_camera_bind_group_layout.as_ref() else {
            return Err(TerrainError::InitializationError(
                "Terrain camera bind group layout must exist before tree pipeline creation"
                    .to_string(),
            ));
        };
        let Some(shroud_layout) = self.shroud_gpu.bind_layout.as_ref() else {
            return Err(TerrainError::InitializationError(
                "A projected shroud layout is required for tree materials".to_owned(),
            ));
        };

        let sway_layout = device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("Tree Sway Uniform Layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(
                            std::mem::size_of::<TreeSwayGpuUniform>() as u64,
                        ),
                    },
                    count: None,
                }],
            },
        );
        let sway_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Tree Sway Uniform Buffer"),
            contents: bytemuck::bytes_of(&self.tree_buffer.sway_uniform()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let sway_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Tree Sway Uniform Bind Group"),
            layout: &sway_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: sway_uniform_buffer.as_entire_binding(),
            }],
        });

        // Dedicated atlas layout. Do not reuse road/terrain bind groups.
        let atlas_layout = Arc::new(device.create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("Tree Atlas Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            },
        ));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Tree Pipeline Layout"),
            bind_group_layouts: &[
                Some(camera_layout.as_ref()),
                Some(atlas_layout.as_ref()),
                Some(shroud_layout.as_ref()),
                Some(&sway_layout),
            ],
            immediate_size: 0,
        });
        self.tree_atlas_bind_group_layout = Some(atlas_layout);
        self.tree_sway_uniform_buffer = Some(sway_uniform_buffer);
        self.tree_sway_bind_group = Some(sway_bind_group);

        self.tree_pipeline = Some(
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Tree Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[
                        Some(TreeGpuVertexStatic::desc()),
                        Some(TreeGpuVertexDynamic::desc()),
                    ],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: TERRAIN_PIPELINES_DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            }),
        );

        Ok(())
    }
}
