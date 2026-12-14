//! Offscreen depth pass. GPUI owns presentation and keeps the last frame until the view changes.
use wgpu::{util::DeviceExt, *};
pub type Vertex = [f32; 10];
pub struct Gpu {
    device: Device,
    queue: Queue,
    pipeline: RenderPipeline,
    group: BindGroup,
}
impl Gpu {
    pub async fn new(layers: &[image::RgbaImage]) -> Option<Self> {
        let adapter = Instance::default()
            .request_adapter(&Default::default())
            .await
            .ok()?;
        let (device, queue) = adapter
            .request_device(&DeviceDescriptor::default())
            .await
            .ok()?;
        eprintln!(
            "Frontier Isles WGPU {:?}, {} texture layers",
            adapter.get_info().backend,
            layers.len()
        );
        let tex = device.create_texture(&TextureDescriptor {
            label: Some("W3D materials"),
            size: Extent3d {
                width: 256,
                height: 256,
                depth_or_array_layers: layers.len() as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (i, layer) in layers.iter().enumerate() {
            queue.write_texture(
                TexelCopyTextureInfo {
                    origin: Origin3d {
                        x: 0,
                        y: 0,
                        z: i as u32,
                    },
                    ..tex.as_image_copy()
                },
                layer,
                TexelCopyBufferLayout {
                    bytes_per_row: Some(1024),
                    ..Default::default()
                },
                Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
            );
        }
        let view = tex.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..Default::default()
        });
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            ..Default::default()
        });
        let shader = device.create_shader_module(include_wgsl!("island.wgsl"));
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Frontier Isles"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: 40,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &vertex_attr_array![0=>Float32x3,1=>Float32x4,2=>Float32x3],
                })],
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Bgra8Unorm,
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&sampler),
                },
            ],
        });
        Some(Self {
            device,
            queue,
            pipeline,
            group,
        })
    }
    pub fn render(&self, vertices: &[Vertex], output: &mut image::RgbaImage) -> Option<()> {
        let d = &self.device;
        let (width, height) = output.dimensions();
        let size = Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let make = |format, extra| {
            d.create_texture(&TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage: TextureUsages::RENDER_ATTACHMENT | extra,
                view_formats: &[],
            })
        };
        let target = make(TextureFormat::Bgra8Unorm, TextureUsages::COPY_SRC);
        let depth = make(TextureFormat::Depth32Float, TextureUsages::empty());
        let pitch = (4 * width).next_multiple_of(256);
        let buffer = d.create_buffer(&BufferDescriptor {
            label: None,
            size: u64::from(pitch) * u64::from(height),
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let vertex = d.create_buffer_init(&util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(vertices),
            usage: BufferUsages::VERTEX,
        });
        let mut enc = d.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &target.create_view(&Default::default()),
                    resolve_target: None,
                    depth_slice: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::TRANSPARENT),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.set_vertex_buffer(0, vertex.slice(..));
            pass.draw(0..vertices.len() as u32, 0..1);
        }
        enc.copy_texture_to_buffer(
            target.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout: TexelCopyBufferLayout {
                    bytes_per_row: Some(pitch),
                    ..Default::default()
                },
            },
            size,
        );
        self.queue.submit([enc.finish()]);
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(PollType::wait_indefinitely()).ok()?;
        rx.recv().ok()?.ok()?;
        let data = slice.get_mapped_range().ok()?;
        for (row, src) in output
            .chunks_exact_mut(width as usize * 4)
            .zip(data.chunks_exact(pitch as usize))
        {
            row.copy_from_slice(&src[..row.len()])
        }
        Some(())
    }
}
