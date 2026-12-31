//! Native comparison of sunlight culling against the full screen-tile shadow masks.

use super::*;

#[test]
#[ignore = "requires a native GPU adapter"]
fn sunlight_bins_match_all_shadow_candidates_on_gpu() {
    use wgpu::*;

    let adapter = pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let size = Extent3d { width: 256, height: 128, depth_or_array_layers: 1 };
    let target = |format, usage| {
        device.create_texture(&TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | usage,
            view_formats: &[],
        })
    };
    let color = target(TextureFormat::Rgba16Float, TextureUsages::COPY_SRC);
    let depth = target(TextureFormat::Depth32Float, TextureUsages::TEXTURE_BINDING);
    let color_view = color.create_view(&Default::default());
    let depth_view = depth.create_view(&Default::default());
    let pitch = size.width * 8;
    let readback = device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(pitch * size.height),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let center = Vec3::new(150., 80., 0.);
    let view = Mat4::look_at_rh(Vec3::new(150., -260., 300.), center, Vec3::Z);
    let projection = Mat4::perspective_rh(0.9, 2., 5., 900.);
    let camera = ParticleUniforms {
        source_z_up: 1,
        view_matrix: view.to_cols_array_2d(),
        projection_matrix: projection.to_cols_array_2d(),
        ..Default::default()
    };
    // Put a receiver through the base of the columns. A blank sky would
    // bypass cast_light entirely and make the comparison vacuous.
    let mut encoder = device.create_command_encoder(&Default::default());
    let receiver = (projection * view).project_point3(center).z;
    drop(encoder.begin_render_pass(&RenderPassDescriptor {
        depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
            view: &depth_view,
            depth_ops: Some(Operations { load: LoadOp::Clear(receiver), store: StoreOp::Store }),
            stencil_ops: None,
        }),
        ..Default::default()
    }));
    queue.submit([encoder.finish()]);

    let mut volume = GasVolume::default();
    let mut draw = |plan: &GasPlan| {
        volume.prepare(&device, &queue, plan, &depth_view);
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(Color::TRANSPARENT), store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            volume.draw(&mut pass);
        }
        encoder.copy_texture_to_buffer(
            color.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &readback,
                layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pitch), rows_per_image: None },
            },
            size,
        );
        queue.submit([encoder.finish()]);
        readback.slice(..).map_async(MapMode::Read, |result| result.unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        let pixels = readback.slice(..).get_mapped_range().unwrap().to_vec();
        readback.unmap();
        pixels
    };
    for to_sun in [Vec3::new(0.96, -0.05, 0.28), Vec3::new(-0.2, 0.6, 0.7), Vec3::Z] {
        let mut frame = GasFrame::new(GasLight { to_sun, night: false, time: 3. });
        frame.bodies = tests::burning_base(40, 20.);
        let mut plan = GasPlan::new(&frame, &camera, (size.width, size.height)).unwrap();
        let actual = draw(&plan);
        plan.tiles[TILES * TILE_WORDS..].fill(u32::MAX);
        assert!(actual == draw(&plan), "lost shadow at {to_sun:?}");
        plan.tiles[TILES * TILE_WORDS..].fill(0);
        assert!(actual != draw(&plan), "no visible shadow at {to_sun:?}");
    }
}
