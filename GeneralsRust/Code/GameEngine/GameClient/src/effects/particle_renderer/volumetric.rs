//! Half-resolution volumetric smoke/explosion rendering.
//!
//! Giant soft volumetrics (plumes, columns, fireballs, glows) shade into a
//! half-resolution premultiplied `Rgba16Float` target whose alpha channel is
//! transmittance `T`, depth-tested against a checkerboard min/max half-res
//! depth. A bilateral upsample composites them back inside the single
//! full-res particle pass, so foreground silhouettes stay crisp while the
//! volumetric fill-rate cost drops 4x.

use wgpu;

use super::prepared_frame::PreparedParticleBatch;
use crate::effects::particle_manager::{FieldShader, ParticleShaderType};

/// Halve the framebuffer extent, rounding up so scissor math never clips.
pub(super) fn half_extent(full: u32) -> u32 {
    full.div_ceil(2).max(1)
}

/// Half-res volumetric textures plus their views/bind groups, sized for one
/// framebuffer extent. The depth texture is both the checkerboard min/max
/// downsample output and the read-only depth attachment of the smoke pass.
pub(super) struct VolumetricTargets {
    pub full_extent: (u32, u32),
    pub half_color: wgpu::Texture,
    pub half_color_view: wgpu::TextureView,
    pub half_depth: wgpu::Texture,
    pub half_depth_view: wgpu::TextureView,
}

impl VolumetricTargets {
    fn new(device: &wgpu::Device, full_w: u32, full_h: u32) -> Self {
        let hw = half_extent(full_w);
        let hh = half_extent(full_h);
        let size = wgpu::Extent3d { width: hw, height: hh, depth_or_array_layers: 1 };
        let half_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Volumetric half color"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let half_color_view = half_color.create_view(&wgpu::TextureViewDescriptor::default());
        let half_depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Volumetric half depth"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let half_depth_view = half_depth.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            full_extent: (full_w, full_h),
            half_color,
            half_color_view,
            half_depth,
            half_depth_view,
        }
    }
}

/// Owns every pipeline and the lazily-resized half-res targets needed to
/// render volumetrics at half resolution. One instance per
/// `ParticleRenderer` — no process statics.
pub(super) struct VolumetricPass {
    pub plume_pipeline: wgpu::RenderPipeline,
    pub soil_pipeline: wgpu::RenderPipeline,
    pub column_pipeline: wgpu::RenderPipeline,
    pub crown_pipeline: wgpu::RenderPipeline,
    pub dust_front_pipeline: wgpu::RenderPipeline,
    pub puff_pipeline: wgpu::RenderPipeline,
    pub fireball_pipeline: wgpu::RenderPipeline,
    pub volume_glow_pipeline: wgpu::RenderPipeline,
    pub glow_pipeline: wgpu::RenderPipeline,
    pub field_pipeline: wgpu::RenderPipeline,
    pub radiance_pipeline: wgpu::RenderPipeline,
    pub wave_pipeline: wgpu::RenderPipeline,
    pub downsample_pipeline: wgpu::RenderPipeline,
    pub downsample_bgl: wgpu::BindGroupLayout,
    pub composite_pipeline: wgpu::RenderPipeline,
    pub composite_bgl: wgpu::BindGroupLayout,
    pub targets: Option<VolumetricTargets>,
    /// Bind groups rebuilt only when the full-res depth texture changes.
    depth_binding: Option<(wgpu::Texture, wgpu::BindGroup, wgpu::BindGroup)>,
    /// Uniform+half-depth bind group for the volumetric pass, rebuilt when
    /// the targets are resized.
    vol_view_binding: Option<(wgpu::Texture, wgpu::BindGroup)>,
}

impl VolumetricPass {
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        pipeline_layout: &wgpu::PipelineLayout,
        billboard_layout: &wgpu::VertexBufferLayout<'_>,
        vertex_buffer_layout: &wgpu::VertexBufferLayout<'_>,
    ) -> Self {
        let vertex_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particle Vertex Shader (volumetric)"),
            source: wgpu::ShaderSource::Wgsl(concat!(
                include_str!("../../shaders/surface_lights.wgsl"),
                include_str!("../shaders/particle_view.wgsl"), "\n",
                include_str!("../shaders/particle_vertex.wgsl"),
            ).into()),
        });
        let alpha_fragment_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particle Alpha Fragment Shader (volumetric)"),
            source: wgpu::ShaderSource::Wgsl(concat!(
                include_str!("../../shaders/surface_lights.wgsl"),
                include_str!("../../shaders/light_rolloff.wgsl"),
                include_str!("../shaders/particle_view.wgsl"), "\n",
                include_str!("../shaders/particle_contact.wgsl"), "\n",
                include_str!("../shaders/particle_alpha.wgsl"), "\n",
                include_str!("../shaders/particle_soil.wgsl"),
            ).into()),
        });
        let additive_fragment_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particle Additive Fragment Shader (volumetric)"),
            source: wgpu::ShaderSource::Wgsl(concat!(
                include_str!("../shaders/particle_contact.wgsl"), "\n",
                include_str!("../shaders/particle_additive.wgsl"),
            ).into()),
        });

        let half_format = wgpu::TextureFormat::Rgba16Float;
        let blend = |src_factor, dst_factor| wgpu::BlendComponent {
            src_factor,
            dst_factor,
            operation: wgpu::BlendOperation::Add,
        };
        use wgpu::BlendFactor::{One, OneMinusSrcAlpha, SrcAlpha, Zero};

        let vol = |label: &str,
                   vs: &str,
                   module: &wgpu::ShaderModule,
                   fs: &str,
                   color: wgpu::BlendComponent,
                   alpha: wgpu::BlendComponent| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &vertex_shader,
                    entry_point: Some(vs),
                    buffers: &[Some(billboard_layout.clone()), Some(vertex_buffer_layout.clone())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: half_format,
                        blend: Some(wgpu::BlendState { color, alpha }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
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

        // Alpha-family: over-composited color (premultiplied accumulation
        // from a transparent-black clear) with transmittance tracked in alpha.
        let alpha_color = blend(SrcAlpha, OneMinusSrcAlpha);
        let alpha_alpha = blend(Zero, OneMinusSrcAlpha);
        let a = |label: &str, vs: &str, fs: &str| {
            vol(label, vs, &alpha_fragment_shader, fs, alpha_color, alpha_alpha)
        };
        let plume_pipeline = a("Volumetric plume", "vs_plume", "fs_plume");
        let soil_pipeline = a("Volumetric soil", "vs_scatter", "fs_soil");
        let column_pipeline = a("Volumetric column", "vs_scatter", "fs_column");
        let crown_pipeline = a("Volumetric crown", "vs_scatter", "fs_crown");
        let dust_front_pipeline = a("Volumetric dust front", "vs_scatter", "fs_dust_front");
        let puff_pipeline = a("Volumetric puff", "vs_soft", "fs_puff");

        // Fireball: premultiplied coverage that still absorbs the backdrop.
        let fireball_pipeline = vol(
            "Volumetric fireball",
            "vs_field",
            &additive_fragment_shader,
            "fs_fireball",
            blend(One, OneMinusSrcAlpha),
            blend(Zero, OneMinusSrcAlpha),
        );

        // Pure additive family: light adds up, transmittance untouched.
        let additive_color = blend(SrcAlpha, One);
        let additive_alpha = blend(Zero, One);
        let ad = |label: &str, vs: &str, fs: &str| {
            vol(label, vs, &additive_fragment_shader, fs, additive_color, additive_alpha)
        };
        let volume_glow_pipeline = ad("Volumetric volume glow", "vs_main", "fs_volume_glow");
        let glow_pipeline = ad("Volumetric glow", "vs_field", "fs_glow");
        let field_pipeline = ad("Volumetric field", "vs_field", "fs_field");
        let radiance_pipeline = ad("Volumetric radiance", "vs_field", "fs_radiance");
        let wave_pipeline = ad("Volumetric wave", "vs_field", "fs_wave");

        let composite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Volumetric composite shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../shaders/particle_volumetric_composite.wgsl").into()
            ),
        });

        let downsample_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Volumetric downsample layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let downsample_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Volumetric downsample pipeline layout"),
            bind_group_layouts: &[Some(&downsample_bgl)],
            immediate_size: 0,
        });
        let downsample_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Volumetric depth downsample"),
            layout: Some(&downsample_layout),
            vertex: wgpu::VertexState {
                module: &composite_shader,
                entry_point: Some("vs_fullscreen"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &composite_shader,
                entry_point: Some("fs_downsample_depth"),
                targets: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let composite_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Volumetric composite layout"),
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
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let composite_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Volumetric composite pipeline layout"),
            bind_group_layouts: &[Some(&composite_bgl)],
            immediate_size: 0,
        });
        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Volumetric bilateral composite"),
            layout: Some(&composite_layout),
            vertex: wgpu::VertexState {
                module: &composite_shader,
                entry_point: Some("vs_fullscreen"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &composite_shader,
                entry_point: Some("fs_composite"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState {
                        color: blend(One, SrcAlpha),
                        alpha: blend(Zero, One),
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            plume_pipeline,
            soil_pipeline,
            column_pipeline,
            crown_pipeline,
            dust_front_pipeline,
            puff_pipeline,
            fireball_pipeline,
            volume_glow_pipeline,
            glow_pipeline,
            field_pipeline,
            radiance_pipeline,
            wave_pipeline,
            downsample_pipeline,
            downsample_bgl,
            composite_pipeline,
            composite_bgl,
            targets: None,
            depth_binding: None,
            vol_view_binding: None,
        }
    }

    /// The half-res pipeline for a volumetric batch, or `None` when the
    /// batch renders at full resolution (debris, sparks, crisp cores,
    /// contrails, ripples, cutouts, classic sprites, optical flares).
    pub fn volumetric_pipeline(
        &self,
        shader_type: ParticleShaderType,
        field: &FieldShader,
        batch: &PreparedParticleBatch,
    ) -> Option<&wgpu::RenderPipeline> {
        match shader_type {
            ParticleShaderType::Alpha => match field {
                FieldShader::Column => Some(&self.column_pipeline),
                FieldShader::Crown => Some(&self.crown_pipeline),
                FieldShader::DustFront => Some(&self.dust_front_pipeline),
                FieldShader::Plume { .. } => Some(if batch.soil_cloud() {
                    &self.soil_pipeline
                } else {
                    &self.plume_pipeline
                }),
                FieldShader::Puff { .. } => Some(&self.puff_pipeline),
                _ => None,
            },
            ParticleShaderType::Additive => match field {
                FieldShader::Fireball => Some(&self.fireball_pipeline),
                FieldShader::VolumeGlow => Some(&self.volume_glow_pipeline),
                FieldShader::Glow { .. } => {
                    let flare = batch.texture_name.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("EXLnzFlar"));
                    let starburst = batch.texture_name.eq_ignore_ascii_case("EXStarburst.tga");
                    if flare || starburst {
                        None
                    } else {
                        Some(&self.glow_pipeline)
                    }
                }
                FieldShader::Mist { .. } => Some(&self.field_pipeline),
                FieldShader::Radiance { .. } => Some(&self.radiance_pipeline),
                FieldShader::Wave { .. } => Some(&self.wave_pipeline),
                _ => None,
            },
            _ => None,
        }
    }

    /// Lazily sized half-res targets for one framebuffer extent.
    pub fn ensure_targets(
        &mut self,
        device: &wgpu::Device,
        full_w: u32,
        full_h: u32,
    ) -> &VolumetricTargets {
        let stale = self
            .targets
            .as_ref()
            .is_none_or(|t| t.full_extent != (full_w, full_h));
        if stale {
            self.targets = Some(VolumetricTargets::new(device, full_w, full_h));
            self.vol_view_binding = None;
            self.depth_binding = None;
        }
        self.targets.as_ref().expect("volumetric targets just ensured")
    }

    /// Bind groups for the current full-res depth texture, refreshed only
    /// when that texture object changes: the downsample input binding and
    /// the composite binding (half color + half depth + full depth).
    pub fn depth_bind_groups(
        &mut self,
        device: &wgpu::Device,
        full_depth: &wgpu::Texture,
    ) -> (&wgpu::BindGroup, &wgpu::BindGroup) {
        let stale = self
            .depth_binding
            .as_ref()
            .is_none_or(|(tex, _, _)| tex != full_depth);
        if stale {
            let full_view = full_depth.create_view(&wgpu::TextureViewDescriptor {
                aspect: wgpu::TextureAspect::DepthOnly,
                ..Default::default()
            });
            let downsample_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Volumetric downsample input"),
                layout: &self.downsample_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&full_view),
                }],
            });
            let targets = self.targets.as_ref().expect("targets before depth bindings");
            let half_depth_view = targets.half_depth.create_view(&wgpu::TextureViewDescriptor {
                aspect: wgpu::TextureAspect::DepthOnly,
                ..Default::default()
            });
            let composite_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Volumetric composite input"),
                layout: &self.composite_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&targets.half_color_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&half_depth_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&full_view),
                    },
                ],
            });
            self.depth_binding = Some((full_depth.clone(), downsample_bg, composite_bg));
        }
        let (_, downsample_bg, composite_bg) = self.depth_binding.as_ref().expect("depth bindings");
        (downsample_bg, composite_bg)
    }

    /// Uniform + half-depth view bind group used as group 0 in the
    /// volumetric pass. The uniform buffer is the shared scene-view buffer,
    /// so camera/lighting state matches the full-res pass exactly.
    pub fn vol_view_bind_group(
        &mut self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        uniforms: &wgpu::Buffer,
    ) -> &wgpu::BindGroup {
        let stale = self
            .vol_view_binding
            .as_ref()
            .is_none_or(|(tex, _)| {
                !self
                    .targets
                    .as_ref()
                    .is_some_and(|t| tex == &t.half_depth)
            });
        if stale {
            let targets = self.targets.as_ref().expect("targets before view binding");
            let depth_view = targets.half_depth.create_view(&wgpu::TextureViewDescriptor {
                aspect: wgpu::TextureAspect::DepthOnly,
                ..Default::default()
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Volumetric view and half depth"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&depth_view),
                    },
                ],
            });
            self.vol_view_binding = Some((targets.half_depth.clone(), bg));
        }
        &self.vol_view_binding.as_ref().expect("view binding").1
    }
}

