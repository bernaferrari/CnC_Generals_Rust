//! Screen-space antialiasing for camera-facing SegLine ribbons.

use std::sync::Arc;

pub const LASER_DRAW_WGSL: &str = r#"
struct CameraUniform {
    view_proj: mat4x4<f32>,
    viewport: vec2f,
};

@group(0) @binding(0) var<uniform> camera: CameraUniform;

struct VsIn {
    @location(0) start: vec3f,
    @location(1) end: vec3f,
    @location(2) color: vec4f,
    @location(3) width: f32,
};

struct VsOut {
    @builtin(position) clip_position: vec4f,
    @location(0) @interpolate(linear) cross_section: vec2f,
    @location(1) color: vec4f,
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
    let core = exp2(-5.0 * r * r);
    let profile = mix(1.0, 0.25 + 0.95 * core, smoothstep(0.5, 2.0, radius));
    let opacity = in.color.a * coverage;
    return vec4f(in.color.rgb * (opacity * profile), opacity);
}
"#;

/// GPU state for the live additive laser line draw.
#[derive(Clone)]
pub struct LaserDrawGpu {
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
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("laser_additive_layout"),
            bind_group_layouts: &[Some(&camera_bgl)],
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
            pipeline: Arc::new(pipeline),
            camera_bgl,
            camera_buffer: Arc::new(camera_buffer),
            camera_bind_group: Arc::new(camera_bind_group),
        }
    }

    /// Use the physical tactical viewport for pixel coverage on high-DPI displays.
    pub fn set_camera(&self, queue: &wgpu::Queue, matrix: glam::Mat4, width: f32, height: f32) {
        let mut data = [0.0f32; 20];
        data[..16].copy_from_slice(&matrix.to_cols_array());
        data[16] = width.max(1.0);
        data[17] = height.max(1.0);
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&data));
    }

    /// Each instance consumes a pair of endpoints and draws a four-corner strip.
    pub fn draw(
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
        render_pass.draw(0..4, 0..vertex_count / 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn ribbon_preserves_world_width_and_subpixel_coverage() {
        use crate::graphics::laser_segment_upload::LaserSegmentUpload;
        use crate::presentation_frame::PresentationSceneLine;
        use wgpu::util::DeviceExt;
        use wgpu::*;

        let adapter =
            pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let format = TextureFormat::Rgba8Unorm;
        let gpu = LaserDrawGpu::new(&device, format);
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
            ],
        );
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
        gpu.set_camera(&queue, glam::Mat4::IDENTITY, 64., 64.);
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
            gpu.draw(&mut pass, &buffer, upload.vertex_count());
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
        let red = |row: usize| pixels[row * 256 + 32 * 4];
        assert_eq!((0..32).filter(|&row| red(row) > 0).count(), 8);
        assert!(red(15) > red(12) && red(12) > 0);
        assert_eq!(red(32), 0, "occluded ribbon");
        assert_eq!(red(47), red(48));
        assert!((36..=40).contains(&red(47)), "quarter coverage in each row");
        assert_eq!(red(46), 0);
    }
}
