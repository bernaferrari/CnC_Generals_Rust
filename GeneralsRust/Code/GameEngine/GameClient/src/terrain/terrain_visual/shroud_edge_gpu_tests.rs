use super::*;

const CELLS: u32 = 8;
const PIXELS_PER_CELL: u32 = 8;
const WIDTH: u32 = CELLS * PIXELS_PER_CELL;

/// Draw flat ground across an 8-cell shroud whose left half is black and right
/// half is clear, through the shipped ST_SHROUD terrain pipeline. Returns the
/// red channel of one row (the pass multiplies a white target by the mask).
fn shroud_visual() -> (TerrainVisualImpl, Arc<wgpu::Device>, Arc<wgpu::Queue>) {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let mut visual = TerrainVisualImpl::new();
    visual.gpu.device = Some(Arc::clone(&device));
    visual.gpu.queue = Some(Arc::clone(&queue));
    visual.create_terrain_pipeline(&device).unwrap();
    visual.create_shroud_overlay_pipelines(&device).unwrap();
    visual.overlays.overlay.shroud_width = CELLS as i32;
    visual.overlays.overlay.shroud_height = CELLS as i32;
    visual.overlays.overlay.shroud_cell_size = 10.0;
    visual.overlays.overlay.shroud_tint = Some([255; 3]);
    visual.overlays.overlay.shroud_cells = (0..CELLS * CELLS)
        .map(|i| if i % CELLS < CELLS / 2 { 0 } else { 255 })
        .collect::<Vec<u8>>()
        .into();
    visual.overlays.shroud_gpu.dirty = true;
    visual.sync_shroud_dest_texture();
    (visual, device, queue)
}

fn draw_shroud_row(visual: &TerrainVisualImpl, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u8> {
    // World x in [0, 80] spans the target; world z follows clip y. A dent moves behind the depth limit.
    let span = (CELLS as f32) * 10.0;
    let view_proj = Mat4::from_cols(
        glam::Vec4::new(2.0 / span, 0., 0., 0.),
        glam::Vec4::new(0., 0., -0.1, 0.),
        glam::Vec4::new(0., 2.0 / span, 0., 0.),
        glam::Vec4::new(-1., -1., 0.5, 1.),
    );
    let data = TerrainUniforms {
        pulses: Default::default(), wakes: Default::default(), coastal_rocks: Default::default(), wash: Default::default(), sink_rings: Default::default(),
        water_bursts: Default::default(),
        foliage_wind: Default::default(),
        sun_meadow: visual.sun_meadow(),
        view_proj: view_proj.to_cols_array_2d(), view_matrix: Mat4::IDENTITY.to_cols_array_2d(),
        projection_matrix: Mat4::IDENTITY.to_cols_array_2d(), camera_position: [0.; 4], time: 0.,
        grid_center_step: [0.; 3], grid_footprint: [0.; 4], grid_tiles: [0; 16], grid_row: [0.; 4],
        fog_color: [0.; 4], fog_range: [0.; 4],
    };
    let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None, contents: bytemuck::bytes_of(&data), usage: wgpu::BufferUsages::UNIFORM,
    });
    let camera = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None, layout: visual.gpu.terrain_camera_bind_group_layout.as_ref().unwrap(),
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
    });
    let vertices = [(0., 0.), (span, 0.), (span, span), (0., 0.), (span, span), (0., span)]
        .map(|(x, z)| TerrainVertex::from_components(Vec3::new(x, 0., z), Vec3::Y, (0., 0.), [0; 4], [1., 0., 0., 0.], [1.; 4]));
    let vertex = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None, contents: bytemuck::cast_slice(&vertices), usage: wgpu::BufferUsages::VERTEX,
    });
    let extent = wgpu::Extent3d { width: WIDTH, height: 4, depth_or_array_layers: 1 };
    let texture = |format, usage| device.create_texture(&wgpu::TextureDescriptor {
        label: None, size: extent, mip_level_count: 1, sample_count: 1,
        dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
    });
    let target = texture(wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
    let depth = texture(TERRAIN_PIPELINES_DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None, size: (WIDTH * 4 * 4) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false,
    });
    let (target_view, depth_view) = (target.create_view(&Default::default()), depth.create_view(&Default::default()));
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view, resolve_target: None, depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::WHITE), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.51), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
        });
        pass.set_pipeline(visual.overlays.shroud_gpu.terrain_pipeline.as_ref().unwrap());
        pass.set_bind_group(0, &camera, &[]);
        pass.set_bind_group(1, visual.overlays.shroud_gpu.bind_group.as_ref().unwrap(), &[]);
        pass.set_bind_group(2, visual.ground_memory_binding().unwrap(), &[]);
        pass.set_vertex_buffer(0, vertex.slice(..));
        pass.draw(0..6, 0..1);
    }
    encoder.copy_texture_to_buffer(target.as_image_copy(), wgpu::TexelCopyBufferInfo {
        buffer: &readback,
        layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(WIDTH * 4), rows_per_image: Some(4) },
    }, extent);
    queue.submit([encoder.finish()]);
    readback.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let mapped = readback.slice(..).get_mapped_range().unwrap();
    // Bgra8Unorm: the red channel is byte 2 of each texel in row 1.
    let row = (0..WIDTH as usize).map(|x| mapped[(WIDTH as usize * 4) + x * 4 + 2]).collect();
    drop(mapped);
    readback.unmap();
    row
}

#[test]
fn shroud_ground_shader_validates() {
    let module = naga::front::wgsl::parse_str(SHROUD_SHADER).expect("shroud overlay parses");
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("shroud overlay validates");
}


#[test]
#[ignore = "requires a native GPU adapter"]
fn shroud_ground_depth_follows_craters() {
    use generals_sim::{environment::EnvironmentField, material::Material};
    let (mut visual, device, queue) = shroud_visual();
    let flat = draw_shroud_row(&visual, &device, &queue);
    assert!(flat[12] < 128 && flat[52] > 200, "{flat:?}");

    // All four receiver vertices are inside a broad, deep bowl. An occluder
    // between the two heights must hide the entire displaced fog overlay.
    let mut field = EnvironmentField::new(Vec2::splat(-80.), 240., 240.);
    field.set_materials(|_| Material::Turf);
    // The blast radius includes the scorch. Its visible bowl is narrower.
    // Keep the corners well inside the depression, away from the raised rim.
    let span = CELLS as f32 * visual.overlays.overlay.shroud_cell_size;
    field.crater(Vec2::splat(span * 0.5), span * 4., 2.);
    for corner in [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE] {
        let height = field.relief().sink_at(corner * span);
        assert!(height < -0.2, "shroud corner {corner:?} at {height}");
    }
    visual.sync_ground_memory(Some(&field));
    let dented = draw_shroud_row(&visual, &device, &queue);
    assert!(dented.iter().all(|&red| red == 255), "{dented:?}");
}
