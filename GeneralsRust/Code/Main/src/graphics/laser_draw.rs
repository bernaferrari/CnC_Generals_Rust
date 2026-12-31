//! Screen-space antialiasing for camera-facing SegLine ribbons.

use std::sync::Arc;

pub const LASER_DRAW_WGSL: &str = r#"
struct CameraUniform {
    view_proj: mat4x4<f32>,
    viewport: vec2f,
};

@group(0) @binding(0) var<uniform> camera: CameraUniform;

@group(1) @binding(0) var ribbon: texture_2d<f32>;
@group(1) @binding(1) var ribbon_sampler: sampler;
struct VsIn {
    @location(4) tile_scroll: vec2f,
    @location(0) start: vec3f,
    @location(1) end: vec3f,
    @location(2) color: vec4f,
    @location(3) width: f32,
};

struct VsOut {
    @builtin(position) clip_position: vec4f,
    @location(0) @interpolate(linear) cross_section: vec2f,
    @location(1) color: vec4f,
    @location(2) along: f32,
};

@vertex
fn vs_main(in: VsIn, @builtin(vertex_index) corner: u32) -> VsOut {
    let a = camera.view_proj * vec4f(in.start, 1.0);
    let b = camera.view_proj * vec4f(in.end, 1.0);
    // Homogeneous difference avoids dividing by an endpoint behind the camera.
    let delta = (b.xy * a.w - a.xy * b.w) * camera.viewport;
    let normal = vec2f(-delta.y, delta.x) / max(length(delta), 1e-6);
    let point = select(a, b, corner >= 2u);
    let side = select(-1.0, 1.0, (corner & 1u) != 0u);
    // C++ W3DLaserDraw::Set_Width supplies the full world-space diameter.
    let scale_y = length(transpose(camera.view_proj)[1].xyz);
    let radius = in.width * scale_y * camera.viewport.y * 0.25 / max(point.w, 1e-4);
    let offset = side * (radius + 1.0);
    var out: VsOut;
    out.clip_position = point + vec4f(normal * offset * 2.0 * point.w / camera.viewport, 0.0, 0.0);
    out.cross_section = vec2f(offset, radius);
    out.color = in.color;
    out.along = in.tile_scroll.y + select(0.0, in.tile_scroll.x, corner >= 2u);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4f {
    // Integrate coverage over one pixel. Narrow trails fade continuously
    // between adjacent rows instead of snapping to a one-pixel hardware line.
    let d = abs(in.cross_section.x);
    let radius = in.cross_section.y;
    let coverage = saturate(radius - d + 0.5) - saturate(0.5 - radius - d);
    let r = d / max(radius, 1.0);
    // Retail SegLine textures use U across the ribbon and V along it.
    // The 1x1 sentinel keeps the analytic profile for missing/untextured lines.
    let across = 0.5 + 0.5 * in.cross_section.x / max(radius, 1.0);
    let texel = textureSample(ribbon, ribbon_sampler, vec2f(across, in.along));
    if (textureDimensions(ribbon).x > 1u) {
        let alpha = in.color.a * coverage * texel.a;
        return vec4f(in.color.rgb * texel.rgb * alpha, alpha);
    }
    let core = exp2(-5.0 * r * r);
    let profile = mix(1.0, 0.25 + 0.95 * core, smoothstep(0.5, 2.0, radius));
    let opacity = in.color.a * coverage;
    return vec4f(in.color.rgb * (opacity * profile), opacity);
}
"#;

/// GPU state for the live additive laser line draw.
#[derive(Clone)]
pub struct LaserDrawGpu {
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    fallback: wgpu::BindGroup,
    batches: Vec<(std::ops::Range<u32>, wgpu::BindGroup)>,
    pub pipeline: Arc<wgpu::RenderPipeline>,
    pub camera_bgl: wgpu::BindGroupLayout,
    pub camera_buffer: Arc<wgpu::Buffer>,
    pub camera_bind_group: Arc<wgpu::BindGroup>,
}

impl LaserDrawGpu {
    pub fn new(device: &wgpu::Device, color_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("laser_additive_segliner"),
            source: wgpu::ShaderSource::Wgsl(LASER_DRAW_WGSL.into()),
        });
        let camera_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("laser_camera_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("laser_camera_uniform"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("laser_camera_bg"),
            layout: &camera_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("SegLine material"),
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
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let blank = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("SegLine analytic fallback"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let fallback = Self::material(
            device,
            &texture_layout,
            &sampler,
            &blank.create_view(&Default::default()),
        );
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("laser_additive_layout"),
            bind_group_layouts: &[Some(&camera_bgl), Some(&texture_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("laser_additive_segliner_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: super::laser_segment_upload::LASER_BYTES_PER_SEGMENT as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 52,
                            shader_location: 4,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                        wgpu::VertexAttribute {
                            offset: 40,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                        wgpu::VertexAttribute {
                            offset: 20,
                            shader_location: 2,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 36,
                            shader_location: 3,
                            format: wgpu::VertexFormat::Float32,
                        },
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState {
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
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                // Must match the pass this pipeline draws into: the post-frame
                // laser pass attaches the ww3d frame depth (`depth_view_arc()`,
                // `Depth32Float`). wgpu fatals on pipeline/attachment mismatch.
                format: ww3d_gpu::SCENE_DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            texture_layout,
            sampler,
            fallback,
            batches: Vec::new(),
            pipeline: Arc::new(pipeline),
            camera_bgl,
            camera_buffer: Arc::new(camera_buffer),
            camera_bind_group: Arc::new(camera_bind_group),
        }
    }

    /// Use the physical tactical viewport for pixel coverage on high-DPI displays.
    pub(super) fn record(
        &self,
        queue: &wgpu::Queue,
        pass: &mut wgpu::RenderPass<'_>,
        matrix: glam::Mat4,
        viewport: ww3d_renderer_3d::SceneViewport,
        buffer: &wgpu::Buffer,
        vertex_count: u32,
    ) {
        let [_, _, width, height] = viewport.rect;
        let mut data = [0.0f32; 20];
        data[..16].copy_from_slice(&matrix.to_cols_array());
        data[16] = width.max(1.0);
        data[17] = height.max(1.0);
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&data));
        viewport.apply(pass);
        self.draw(pass, buffer, vertex_count);
    }

    fn material(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("SegLine texture"),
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
            ],
        })
    }

    pub(super) fn prepare(
        &mut self,
        device: &wgpu::Device,
        upload: &super::laser_segment_upload::LaserSegmentUpload,
        mut resolve: impl FnMut(&str) -> Option<wgpu::TextureView>,
    ) {
        self.batches.clear();
        let mut materials = std::collections::HashMap::new();
        for (range, name) in &upload.materials {
            let group = materials.entry(name.as_str()).or_insert_with(|| {
                if name.is_empty() {
                    return self.fallback.clone();
                }
                resolve(name)
                    .map(|view| Self::material(device, &self.texture_layout, &self.sampler, &view))
                    .unwrap_or_else(|| self.fallback.clone())
            });
            self.batches.push((range.clone(), group.clone()));
        }
    }

    /// Each instance consumes a pair of endpoints and draws a four-corner strip.
    fn draw(
        &self,
        render_pass: &mut wgpu::RenderPass<'_>,
        vertex_buffer: &wgpu::Buffer,
        vertex_count: u32,
    ) {
        if vertex_count < 2 {
            return;
        }
        render_pass.set_pipeline(self.pipeline.as_ref());
        render_pass.set_bind_group(0, Some(self.camera_bind_group.as_ref()), &[]);
        render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
        if self.batches.is_empty() {
            render_pass.set_bind_group(1, &self.fallback, &[]);
            render_pass.draw(0..4, 0..vertex_count / 2);
        }
        for (range, group) in &self.batches {
            render_pass.set_bind_group(1, group, &[]);
            render_pass.draw(0..4, range.clone());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::graphics::LaserSegmentUpload;

    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn ribbon_preserves_world_width_and_subpixel_coverage() {
        use crate::presentation_frame::PresentationSceneLine;

        let line = |y, width, z| PresentationSceneLine {
            start: (-0.75, y, z),
            end: (0.75, y, z),
            width,
            color: (0.6, 0.2, 0.1, 1.),
            texture_name: String::new(),
            tile_factor: 1.,
            scroll_rate: 0.,
        };
        let upload = LaserSegmentUpload::pack_beams_streams_and_scene_lines(
            &[],
            &[],
            &[
                line(0.5, 0.25, 0.3),
                line(-0.5, 1.0 / 64.0, 0.3),
                line(0., 0.25, 0.9),
                PresentationSceneLine {
                    texture_name: "mask".into(),
                    ..line(-0.75, 0.125, 0.3)
                },
            ],
        );
        let pixels = draw_ribbons(upload, glam::Mat4::IDENTITY, "mask");
        let red = |row: usize| pixels[row * 256 + 32 * 4];
        assert_eq!((0..32).filter(|&row| red(row) > 0).count(), 8);
        assert!(red(15) > red(12) && red(12) > 0);
        assert_eq!(red(32), 0, "occluded ribbon");
        assert_eq!(red(47), red(48));
        assert!((36..=40).contains(&red(47)), "quarter coverage in each row");
        assert_eq!(red(46), 0);
        assert_eq!(red(56), 0);
        assert!(pixels[56 * 256 + 32 * 4 + 1] > 40);
    }

    pub(crate) fn draw_ribbons(
        upload: LaserSegmentUpload,
        view: glam::Mat4,
        texture: &str,
    ) -> Vec<u8> {
        draw_in_view(upload, view, texture, ww3d_renderer_3d::ViewportClass::new())
    }

    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn ribbon_tracks_tactical_view_and_stays_out_of_the_hud() {
        use crate::presentation_frame::PresentationSceneLine;
        let line = |y| PresentationSceneLine {
            start: (-1., y, 0.3),
            end: (1., y, 0.3),
            width: 0.25,
            color: (1., 0., 0., 1.),
            texture_name: String::new(),
            tile_factor: 1.,
            scroll_rate: 0.,
        };
        let upload = LaserSegmentUpload::pack_beams_streams_and_scene_lines(
            &[], &[], &[line(0.), line(-1.)],
        );
        let view = ww3d_renderer_3d::ViewportClass::from_min_max(
            glam::Vec2::new(8., 6.) / 64.,
            glam::Vec2::new(56., 38.) / 64.,
        );
        let pixels = draw_in_view(upload, glam::Mat4::IDENTITY, "", view);
        let red = |x: usize, y: usize| pixels[y * 256 + x * 4];
        // NDC center belongs to row 22. Clip the lower half of the edge beam.
        assert!(red(32, 22) > 0, "beam missed the tactical center");
        assert_eq!(red(32, 32), 0, "beam used full attachment coordinates");
        assert!(red(32, 37) > 0);
        for y in 0..64 {
            for x in 0..64 {
                if !(8..56).contains(&x) || !(6..38).contains(&y) {
                    assert_eq!(red(x, y), 0, "leaked at {x}, {y}");
                }
            }
        }
    }

    fn draw_in_view(
        upload: LaserSegmentUpload,
        view: glam::Mat4,
        texture: &str,
        viewport: ww3d_renderer_3d::ViewportClass,
    ) -> Vec<u8> {
        use wgpu::util::DeviceExt;
        use wgpu::*;

        let adapter =
            pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let format = TextureFormat::Rgba8Unorm;
        let mut gpu = LaserDrawGpu::new(&device, format);
        // A green-only texture must mask the red channel in its own range.
        let mask = device.create_texture_with_data(
            &queue,
            &TextureDescriptor {
                label: None,
                size: Extent3d {
                    width: 2,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage: TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::default(),
            &[0, 255, 0, 255, 0, 255, 0, 255],
        );
        gpu.prepare(&device, &upload, |name| {
            assert_eq!(name, texture);
            Some(mask.create_view(&Default::default()))
        });
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &upload.vertex_bytes,
            usage: BufferUsages::VERTEX,
        });
        let size = Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        };
        let target = |format, usage| {
            device.create_texture(&TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let color = target(
            format,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        let depth = target(
            ww3d_gpu::SCENE_DEPTH_FORMAT,
            TextureUsages::RENDER_ATTACHMENT,
        );
        let viewport = ww3d_renderer_3d::SceneViewport::resolve(viewport, (64, 64));
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(0.5),
                        store: StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            gpu.record(&queue, &mut pass, view, viewport, &buffer, upload.vertex_count());
        }
        let readback = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 64 * 256,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            color.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &readback,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: None,
                },
            },
            size,
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        readback
            .slice(..)
            .map_async(MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let pixels = readback.slice(..).get_mapped_range().unwrap();
        pixels.to_vec()
    }
}
