//! Enhanced soft edges for the stencil shadow volumes.
//!
//! Classic keeps the C++ resolve exactly: one screen triangle multiplies the
//! colour by the shadow tint wherever the stencil count is non-zero
//! (`shadow_volume.rs`, `fs_fill`). The shading passes cannot read the
//! stencil, so with Enhanced surface detail the counts are resolved into a
//! full-resolution coverage mask instead, blurred at half resolution by two
//! separable depth-aware passes and multiplied in with the same blend. Fully
//! covered pixels away from an edge receive exactly the authored tint; only
//! the edges change.
//!
//! Work per frame at W x H: the mask pass writes one R8 texel per covered
//! pixel; the horizontal blur reads five bilinear coverage taps and five
//! depth texels per half-resolution pixel; the vertical blur five RG16F taps;
//! the composite one bilinear tap per pixel (discarding outside the shadow).
//! At 1920x1080 that is ~2.1M + 5.2M + 2.6M + 2.1M = ~12M texel reads, plus
//! one extra load/store of the scene attachments for the split pass. Measured
//! about 0.2 ms per frame on an Apple M2 Max (`soft_resolve_cost_at_1080p`).

/// Full-resolution stencil coverage.
const COVERAGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// Half-resolution blur texel: coverage plus inverse depth for the edge stop.
// The vertical pass consumes horizontal depth. Composite only needs R,
// so keep all 16 coverage bits and drop the unused depth channel there.
const HORIZONTAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
const COVERAGE_RESULT: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

/// Whether this frame resolves the stencil shadow with soft edges. Classic
/// (no surface detail) always keeps the hard multiply, as does any depth
/// target the blur cannot sample.
pub(crate) fn soft_shadow_edges(surface_detail: bool, depth: &wgpu::Texture) -> bool {
    surface_detail
        && depth.sample_count() == 1
        && depth.format().has_stencil_aspect()
        && depth.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING)
}

/// Tap spacing in half-resolution pixels: a constant apparent penumbra
/// (about +-4 pixels at 1080p) up to 4K.
pub(crate) fn blur_spacing(height: u32) -> f32 {
    0.5 * (height as f32 / 1080.0).clamp(1.0, 2.5)
}

struct Targets {
    size: (u32, u32),
    coverage: wgpu::TextureView,
    horizontal: wgpu::TextureView,
    blurred: wgpu::TextureView,
    depth: wgpu::Texture,
    blur_x: wgpu::BindGroup,
    blur_y: wgpu::BindGroup,
    composite: wgpu::BindGroup,
}

pub(super) struct SoftShadowResolve {
    coverage: wgpu::RenderPipeline,
    blur_x: wgpu::RenderPipeline,
    blur_y: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    depth_layout: wgpu::BindGroupLayout,
    source_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
    last_params: Option<[f32; 8]>,
    composite_rect: [u32; 4],
    viewport: [u32; 4],
    targets: Option<Targets>,
}

impl SoftShadowResolve {
    pub(super) fn new(
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let module =
            device.create_shader_module(wgpu::include_wgsl!("../shader_system/soft_shadow.wgsl"));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let source_entries = [
            entry(
                1,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            entry(
                2,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            ),
            entry(
                3,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
        ];
        let mut depth_entries = vec![entry(
            0,
            wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
        )];
        depth_entries.extend(source_entries);
        let depth_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("soft_shadow_depth_and_source"),
            entries: &depth_entries,
        });
        let source_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("soft_shadow_source"),
            entries: &source_entries,
        });
        let layout = |groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("soft_shadow_layout"),
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        let empty_layout = layout(&[]);
        let depth_pipeline_layout = layout(&[Some(&depth_layout)]);
        let source_pipeline_layout = layout(&[Some(&source_layout)]);
        let pipeline = |entry: &str,
                        layout: &wgpu::PipelineLayout,
                        format: wgpu::TextureFormat,
                        blend: Option<wgpu::BlendState>,
                        depth_stencil: Option<wgpu::DepthStencilState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("triangle"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::COLOR,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        // Never writes depth or stencil, so the mask pass can load both read-only.
        let stencil = |compare| {
            let face = wgpu::StencilFaceState {
                compare,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: wgpu::StencilOperation::Keep,
            };
            Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState {
                    front: face,
                    back: face,
                    read_mask: 0xff,
                    write_mask: 0,
                },
                bias: Default::default(),
            })
        };
        // Same stencil test as the hard fill (`count != 0`).
        let coverage = pipeline(
            "shadowed",
            &empty_layout,
            COVERAGE_FORMAT,
            None,
            stencil(wgpu::CompareFunction::NotEqual),
        );
        let blur_x = pipeline("blur_x", &depth_pipeline_layout, HORIZONTAL_FORMAT, None, None);
        let blur_y = pipeline("blur_y", &source_pipeline_layout, COVERAGE_RESULT, None, None);
        // The hard fill's blend; the scene pass's depth/stencil is ignored.
        let multiply = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Dst,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        };
        let composite = pipeline(
            "composite",
            &source_pipeline_layout,
            color_format,
            Some(multiply),
            stencil(wgpu::CompareFunction::Always),
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("soft_shadow_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("soft_shadow_params"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            coverage,
            blur_x,
            blur_y,
            composite,
            depth_layout,
            source_layout,
            sampler,
            params,
            last_params: None,
            composite_rect: [0; 4],
            viewport: [0; 4],
            targets: None,
        }
    }

    fn depth_group(
        &self,
        device: &wgpu::Device,
        texture: &wgpu::Texture,
        coverage: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let depth_only = texture.create_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("soft_shadow_depth_and_coverage"),
            layout: &self.depth_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&depth_only),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(coverage),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.params.as_entire_binding(),
                },
            ],
        })
    }

    fn ensure_targets(&mut self, device: &wgpu::Device, depth: &wgpu::Texture) {
        let size = (depth.width(), depth.height());
        if let Some(t) = self.targets.as_ref().filter(|t| t.size == size) {
            // A same-size swapchain rebuild can replace depth independently.
            if &t.depth != depth {
                let group = self.depth_group(device, depth, &t.coverage);
                if let Some(targets) = self.targets.as_mut() {
                    targets.depth = depth.clone();
                    targets.blur_x = group;
                }
            }
            return;
        }
        let make = |label, (width, height): (u32, u32), format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: width.max(1),
                        height: height.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let half = (size.0.div_ceil(2), size.1.div_ceil(2));
        let coverage = make("soft_shadow_coverage", size, COVERAGE_FORMAT);
        let horizontal = make("soft_shadow_blur_x", half, HORIZONTAL_FORMAT);
        let blurred = make("soft_shadow_blur_y", half, COVERAGE_RESULT);
        self.targets = Some(Targets {
            size,
            depth: depth.clone(),
            blur_x: self.depth_group(device, depth, &coverage),
            blur_y: self.source_group(device, &horizontal),
            composite: self.source_group(device, &blurred),
            coverage,
            horizontal,
            blurred,
        });
    }

    fn source_group(&self, device: &wgpu::Device, source: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("soft_shadow_source"),
            layout: &self.source_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.params.as_entire_binding(),
                },
            ],
        })
    }

    /// Resolve the stencil counts into the blurred mask. Records three passes
    /// on `encoder`; the scene pass must be closed. `depth` is the scene
    /// depth/stencil attachment (loaded read-only by the coverage pass).
    pub(super) fn record_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        depth: &wgpu::TextureView,
        shadow_color: [f32; 4],
        coverage: [f32; 4],
        viewport: [u32; 4],
        timing: &mut ww3d_gpu::scene_pass::ScenePass,
    ) {
        let texture = depth.texture();
        let size = (texture.width(), texture.height());
        self.ensure_targets(device, texture);
        let mut data = [0f32; 8];
        data[..4].copy_from_slice(&shadow_color);
        data[4] = blur_spacing(size.1);
        if self.last_params != Some(data) {
            queue.write_buffer(&self.params, 0, bytemuck::cast_slice(&data));
            self.last_params = Some(data);
        }
        // Scissor the fragment work. Clear every attachment in full, including
        // regions occupied by last frame's shadows. The farthest tap is 3.231
        // half-res texels at 4K, plus bilinear filtering. The horizontal pass
        // must also supply depth to the vertical taps outside the penumbra.
        self.viewport = viewport;
        let scissor = |scale, pad| resolve_rect(coverage, viewport, size, scale, pad);
        let reach = (3.231 * data[4]).ceil() as u32 + 2;
        self.composite_rect = scissor(1, 2 * reach + 2);
        let targets = self.targets.as_ref().expect("soft shadow targets");
        let attach = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("soft_shadow_coverage"),
                color_attachments: &[attach(&targets.coverage)],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                timestamp_writes: timing.timestamps("coverage"),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_stencil_reference(0);
            let [x, y, w, h] = scissor(1, 2);
            pass.set_scissor_rect(x, y, w, h);
            pass.set_pipeline(&self.coverage);
            pass.draw(0..3, 0..1);
        }
        for (label, pipeline, group, target, pad) in [
            (
                "soft_shadow_blur_x",
                &self.blur_x,
                &targets.blur_x,
                &targets.horizontal,
                2 * reach,
            ),
            (
                "soft_shadow_blur_y",
                &self.blur_y,
                &targets.blur_y,
                &targets.blurred,
                reach,
            ),
        ] {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[attach(target)],
                depth_stencil_attachment: None,
                timestamp_writes: timing.timestamps(label),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let [x, y, w, h] = scissor(2, pad);
            pass.set_scissor_rect(x, y, w, h);
            pass.set_bind_group(0, group, &[]);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
    }

    /// Multiply the blurred mask into the reopened scene pass.
    pub(super) fn composite(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(targets) = self.targets.as_ref() else {
            return;
        };
        pass.set_bind_group(0, &targets.composite, &[]);
        pass.set_pipeline(&self.composite);
        let [x, y, w, h] = self.composite_rect;
        pass.set_scissor_rect(x, y, w, h);
        pass.draw(0..3, 0..1);
        let [x, y, w, h] = self.viewport;
        pass.set_scissor_rect(x, y, w, h);
    }
}

/// Coverage is relative to the tactical viewport, not the attachment. The
/// filter may need depth just outside this viewport in its intermediate
/// targets. Only the full-size coverage and composite are clipped to it.
fn resolve_rect(
    coverage: [f32; 4],
    [x, y, w, h]: [u32; 4],
    size: (u32, u32),
    scale: u32,
    pad: u32,
) -> [u32; 4] {
    let axis = |start: u32, length: u32, full: u32, a: f32, b: f32| {
        let (begin, end) = if scale == 1 { (start, start + length) } else { (0, full) };
        // Viewport origin and width were independently rounded down. Add
        // two full pixels before conversion to cover both fractional parts.
        let lo = start + (a * length as f32) as u32;
        let hi = start + (b * length as f32).ceil() as u32;
        let min = (lo / scale).saturating_sub(pad).max(begin);
        let max = ((hi + 2).div_ceil(scale) + pad).min(end.div_ceil(scale));
        (min, max - min)
    };
    let (left, width) = axis(x, w, size.0, coverage[0], coverage[2]);
    let (top, height) = axis(y, h, size.1, coverage[1], coverage[3]);
    [left, top, width, height]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_rect_respects_tactical_view_and_odd_target_sizes() {
        let view = [101, 33, 701, 403];
        assert_eq!(resolve_rect([0., 0., 1., 1.], view, (901, 505), 1, 12), view);
        assert_eq!(resolve_rect([0., 0., 1., 1.], view, (901, 505), 2, 6), [44, 10, 364, 215]);
        assert_eq!(resolve_rect([0.5, 0.5, 1., 1.], view, (901, 505), 1, 2), [449, 232, 353, 204]);
    }

    #[test]
    fn soft_shadow_shader_validates() {
        let module =
            naga::front::wgsl::parse_str(include_str!("../shader_system/soft_shadow.wgsl"))
                .expect("soft shadow shader parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("soft shadow shader validates");
        for entry in ["triangle", "shadowed", "blur_x", "blur_y", "composite"] {
            assert!(
                module.entry_points.iter().any(|e| e.name == entry),
                "{entry}"
            );
        }
    }

    fn texture(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        usage: wgpu::TextureUsages,
        samples: u32,
    ) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 8,
                height: 8,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn classic_surface_detail_keeps_the_hard_stencil_fill() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, _queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        use wgpu::TextureUsages as U;
        let sampled = texture(
            &device,
            wgpu::TextureFormat::Depth24PlusStencil8,
            U::RENDER_ATTACHMENT | U::TEXTURE_BINDING,
            1,
        );
        // Classic never takes the soft resolve, whatever the target supports.
        assert!(!soft_shadow_edges(false, &sampled));
        assert!(soft_shadow_edges(true, &sampled));
        // Targets the mask pass cannot read fall back to the hard fill.
        let attachment_only = texture(
            &device,
            wgpu::TextureFormat::Depth24PlusStencil8,
            U::RENDER_ATTACHMENT,
            1,
        );
        assert!(!soft_shadow_edges(true, &attachment_only));
        let no_stencil = texture(
            &device,
            wgpu::TextureFormat::Depth32Float,
            U::RENDER_ATTACHMENT | U::TEXTURE_BINDING,
            1,
        );
        assert!(!soft_shadow_edges(true, &no_stencil));
        let multisampled = texture(
            &device,
            wgpu::TextureFormat::Depth24PlusStencil8,
            U::RENDER_ATTACHMENT,
            4,
        );
        assert!(!soft_shadow_edges(true, &multisampled));
    }

    #[test]
    fn penumbra_keeps_its_apparent_width_across_resolutions() {
        assert_eq!(blur_spacing(720), 0.5);
        assert_eq!(blur_spacing(1080), 0.5);
        assert_eq!(blur_spacing(2160), 1.0);
        assert_eq!(blur_spacing(8640), 0.5 * 2.5);
    }

    const STENCIL_QUAD: &str = r#"
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    // Left half of the target at depth 0.5.
    let xy = array<vec2f,6>(vec2f(-1,-1),vec2f(0,-1),vec2f(0,1),vec2f(-1,-1),vec2f(0,1),vec2f(-1,1));
    return vec4f(xy[i], 0.5, 1.0);
}
@fragment
fn fs() -> @location(0) vec4f { return vec4f(0.0); }
"#;

    fn scene<'e>(
        encoder: &'e mut wgpu::CommandEncoder,
        color_view: &wgpu::TextureView,
        depth_view: &wgpu::TextureView,
        clear: bool,
        lit_depth: f32,
    ) -> wgpu::RenderPass<'e> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if clear {
                        wgpu::LoadOp::Clear(wgpu::Color::WHITE)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: if clear {
                        wgpu::LoadOp::Clear(lit_depth)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: if clear {
                        wgpu::LoadOp::Clear(0)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                }),
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    struct Harness {
        device: wgpu::Device,
        queue: wgpu::Queue,
        color: wgpu::Texture,
        color_view: wgpu::TextureView,
        depth_view: wgpu::TextureView,
        stencil: wgpu::RenderPipeline,
        soft: SoftShadowResolve,
        rect: [f32; 4],
        size: (u32, u32),
    }

    const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
    const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

    impl Harness {
        fn new(size: (u32, u32)) -> Self {
            let instance = wgpu::Instance::default();
            let adapter =
                pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
            let (device, queue) =
                pollster::block_on(adapter.request_device(&Default::default())).unwrap();
            let make = |format, usage| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
            };
            use wgpu::TextureUsages as U;
            let color = make(COLOR, U::RENDER_ATTACHMENT | U::COPY_SRC);
            let depth = make(DEPTH, U::RENDER_ATTACHMENT | U::TEXTURE_BINDING);
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(STENCIL_QUAD.into()),
            });
            let face = wgpu::StencilFaceState {
                compare: wgpu::CompareFunction::Always,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op: wgpu::StencilOperation::IncrementClamp,
            };
            let stencil = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend: None,
                        write_mask: wgpu::ColorWrites::empty(),
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState {
                        front: face,
                        back: face,
                        read_mask: 0xff,
                        write_mask: 0xff,
                    },
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            });
            let soft = SoftShadowResolve::new(&device, COLOR, DEPTH);
            let color_view = color.create_view(&Default::default());
            let depth_view = depth.create_view(&Default::default());
            Self {
                device,
                queue,
                color,
                color_view,
                depth_view,
                stencil,
                soft,
                rect: [0., 0., 1., 1.],
                size,
            }
        }

        /// Scene pass (stencil quad), mask + blurs, reopened scene pass
        /// (composite), the same order `record_mesh_flush` uses.
        fn record(&mut self, encoder: &mut wgpu::CommandEncoder, lit_depth: f32, first: bool) {
            let (color_view, depth_view) = (&self.color_view, &self.depth_view);
            if first {
                let mut pass = scene(encoder, color_view, depth_view, true, lit_depth);
                pass.set_pipeline(&self.stencil);
                pass.draw(0..6, 0..1);
            }
            self.soft.record_mask(
                &self.device,
                &self.queue,
                encoder,
                depth_view,
                super::super::shadow_volume::SHADOW_COLOR,
                self.rect,
                [0, 0, self.size.0, self.size.1],
                &mut Default::default(),
            );
            let mut pass = scene(encoder, color_view, depth_view, false, lit_depth);
            self.soft.composite(&mut pass);
        }

        fn middle_row(&mut self, lit_depth: f32) -> Vec<u8> {
            let (w, h) = self.size;
            let row_bytes = (w * 4).next_multiple_of(256);
            let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: u64::from(row_bytes * h),
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut encoder = self.device.create_command_encoder(&Default::default());
            self.record(&mut encoder, lit_depth, true);
            encoder.copy_texture_to_buffer(
                self.color.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row_bytes),
                        rows_per_image: Some(h),
                    },
                },
                self.color.size(),
            );
            self.queue.submit([encoder.finish()]);
            let slice = readback.slice(..);
            slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
            self.device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            let data = slice.get_mapped_range().unwrap();
            let start = (row_bytes * (h / 2)) as usize;
            (0..w as usize).map(|x| data[start + 4 * x]).collect()
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn soft_resolve_keeps_the_tint_inside_and_feathers_only_the_edge() {
        let mut gpu = Harness::new((64, 16));
        let shade = (SHADOW_TINT * 255.0).round() as u8;
        // One receiving surface: the edge feathers both ways.
        let row = gpu.middle_row(0.5);
        assert_eq!(row[4], shade, "{row:?}");
        assert_eq!(row[60], 255, "{row:?}");
        assert!(
            row.windows(2).all(|p| p[0] <= p[1]),
            "monotonic edge {row:?}"
        );
        let feathered = row.iter().filter(|&&v| v != shade && v != 255).count();
        assert!((4..=10).contains(&feathered), "{row:?}");
        assert!(row[31] > shade && row[32] < 255, "{row:?}");
        // The lit side is much farther away: the blur stops at the depth
        // edge; only the half-resolution upsample touches one pixel per side.
        let row = gpu.middle_row(0.99);
        assert_eq!(&row[..31], &[shade; 31][..], "{row:?}");
        assert_eq!(&row[33..], &[255; 31][..], "{row:?}");
        assert!(
            row.windows(2).all(|p| p[0] <= p[1]),
            "monotonic edge {row:?}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn soft_resolve_reuses_bindings_until_their_inputs_change() {
        let mut gpu = Harness::new((64, 16));
        let before = gpu.middle_row(0.5);
        gpu.rect = [0., 0., 0.5, 1.];
        let t = gpu.soft.targets.as_ref().unwrap();
        let groups = (t.blur_x.clone(), t.blur_y.clone(), t.composite.clone());
        assert_eq!(gpu.middle_row(0.5), before);
        let t = gpu.soft.targets.as_ref().unwrap();
        assert_eq!(t.blur_x, groups.0);
        assert_eq!(t.blur_y, groups.1);
        assert_eq!(t.composite, groups.2);

        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let small = texture(&gpu.device, DEPTH, usage, 1);
        gpu.soft.ensure_targets(&gpu.device, &small);
        let t = gpu.soft.targets.as_ref().unwrap();
        assert_ne!(t.blur_y, groups.1);
        assert_ne!(t.composite, groups.2);
        let x = t.blur_x.clone();
        let y = t.blur_y.clone();
        let replacement = texture(&gpu.device, DEPTH, usage, 1);
        gpu.soft.ensure_targets(&gpu.device, &replacement);
        let t = gpu.soft.targets.as_ref().unwrap();
        assert_ne!(t.blur_x, x);
        assert_eq!(t.blur_y, y);
    }

    const SHADOW_TINT: f32 = 160.0 / 255.0;

    /// Cost of the soft resolve at 1920x1080: coverage, two half-res blurs
    /// and the reopened scene pass with the composite. Wall clock of one
    /// large submission, minus an empty submission (pass timestamps bracketing
    /// the batch were unreliable on Metal).
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter; prints timing"]
    fn soft_resolve_cost_at_1080p() {
        let each = resolve_cost((1920, 1080), 300);
        assert!(each < 2.0, "soft shadow resolve {each} ms");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter; prints timing"]
    fn soft_resolve_cost_at_4k() {
        resolve_cost((3840, 2160), 75);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn resolve_cost(size: (u32, u32), count: u32) -> f64 {
        let mut gpu = Harness::new(size);
        let run = |gpu: &mut Harness, work: bool| {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            gpu.record(&mut encoder, 0.5, true);
            for _ in 0..count {
                if work {
                    gpu.record(&mut encoder, 0.5, false);
                }
            }
            let commands = encoder.finish();
            let start = std::time::Instant::now();
            gpu.queue.submit([commands]);
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            start.elapsed().as_secs_f64() * 1000.0
        };
        run(&mut gpu, true);
        let best =
            |gpu: &mut Harness, work| (0..5).map(|_| run(gpu, work)).fold(f64::MAX, f64::min);
        let idle = best(&mut gpu, false);
        let busy = best(&mut gpu, true);
        let each = (busy - idle) / f64::from(count);
        eprintln!(
            "soft shadow resolve at {size:?}: {each:.3} ms per frame ({busy:.1} - {idle:.1} ms over {count})"
        );
        each
    }
}
