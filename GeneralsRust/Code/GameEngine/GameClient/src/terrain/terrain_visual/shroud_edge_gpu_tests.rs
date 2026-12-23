use super::*;

const CELLS: u32 = 8;
const PIXELS_PER_CELL: u32 = 8;
const WIDTH: u32 = CELLS * PIXELS_PER_CELL;

/// Draw flat ground across an 8-cell shroud whose left half is black and right
/// half is clear, through the shipped ST_SHROUD terrain pipeline. Returns the
/// red channel of one row (the pass multiplies a white target by the mask).
fn shroud_row(enhanced: bool) -> Vec<u8> {
    let (visual, device, queue) = shroud_visual(enhanced);
    draw_shroud_row(&visual, &device, &queue)
}

fn shroud_visual(enhanced: bool) -> (TerrainVisualImpl, Arc<wgpu::Device>, Arc<wgpu::Queue>) {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let mut visual = TerrainVisualImpl::new();
    visual.device = Some(Arc::clone(&device));
    visual.queue = Some(Arc::clone(&queue));
    visual.create_terrain_pipeline(&device).unwrap();
    visual.create_shroud_overlay_pipelines(&device).unwrap();
    visual.set_surface_detail(enhanced, false);
    visual.overlay.shroud_width = CELLS as i32;
    visual.overlay.shroud_height = CELLS as i32;
    visual.overlay.shroud_cell_size = 10.0;
    visual.overlay.shroud_tint = Some([255; 3]);
    visual.overlay.shroud_cells = (0..CELLS * CELLS)
        .map(|i| if i % CELLS < CELLS / 2 { 0 } else { 255 })
        .collect::<Vec<u8>>()
        .into();
    visual.shroud_gpu.dirty = true;
    visual.sync_shroud_dest_texture();
    (visual, device, queue)
}

fn draw_shroud_row(visual: &TerrainVisualImpl, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u8> {
    // World x in [0, 80] spans the target; world z follows clip y; depth 0.5.
    let span = (CELLS as f32) * 10.0;
    let view_proj = Mat4::from_cols(
        glam::Vec4::new(2.0 / span, 0., 0., 0.),
        glam::Vec4::ZERO,
        glam::Vec4::new(0., 2.0 / span, 0., 0.),
        glam::Vec4::new(-1., -1., 0.5, 1.),
    );
    let data = TerrainUniforms {
        pulses: Default::default(), wakes: Default::default(), coastal_rocks: Default::default(), wash: Default::default(), sink_rings: Default::default(),
        water_bursts: Default::default(),
            foliage_wind: Default::default(),
        view_proj: view_proj.to_cols_array_2d(), view_matrix: Mat4::IDENTITY.to_cols_array_2d(),
        projection_matrix: Mat4::IDENTITY.to_cols_array_2d(), camera_position: [0.; 4], time: 0.,
        grid_center_step: [0.; 3], grid_footprint: [0.; 4], grid_tiles: [0; 16], grid_row: [0.; 4],
        fog_color: [0.; 4], fog_range: [0.; 4],
    };
    let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None, contents: bytemuck::bytes_of(&data), usage: wgpu::BufferUsages::UNIFORM,
    });
    let camera = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None, layout: visual.terrain_camera_bind_group_layout.as_ref().unwrap(),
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
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
        });
        pass.set_pipeline(visual.shroud_gpu.terrain_pipeline.as_ref().unwrap());
        pass.set_bind_group(0, &camera, &[]);
        pass.set_bind_group(1, visual.shroud_gpu.bind_group.as_ref().unwrap(), &[]);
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

/// Classic row captured from the shipped shader before the Enhanced dusk ring.
const CLASSIC_ROW: [u8; WIDTH as usize] = [
    11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 12,
    16, 19, 23, 27, 40, 60, 85, 112, 133, 142, 147, 163, 174, 176, 187, 200, 214, 230, 246, 255,
    255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
];

fn transition_width(row: &[u8]) -> usize {
    row.iter().filter(|&&v| v > row[0] && v < 255).count()
}

#[test]
fn shroud_ground_shader_validates() {
    let source = concat!(
        include_str!("../shaders/projected_shroud_sample.wgsl"),
        include_str!("../shaders/shroud_overlay.wgsl"),
    );
    let module = naga::front::wgsl::parse_str(source).expect("shroud overlay parses");
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("shroud overlay validates");
}

#[test]
#[ignore = "requires native WGPU readback for the shroud ground pass"]
fn enhanced_widens_the_sight_edge_and_classic_keeps_its_pixels() {
    let classic = shroud_row(false);
    for (x, (&got, &want)) in classic.iter().zip(&CLASSIC_ROW).enumerate() {
        assert!(got.abs_diff(want) <= 1, "classic pixel {x}: {got} != {want}\n{classic:?}");
    }
    let enhanced = shroud_row(true);
    // Same dark floor and clear plateau far from the boundary.
    assert_eq!((enhanced[0], enhanced[WIDTH as usize - 1]), (classic[0], 255));
    assert!(enhanced.windows(2).all(|w| w[0] <= w[1]), "monotone dusk: {enhanced:?}");
    assert!(
        transition_width(&enhanced) >= transition_width(&CLASSIC_ROW) + PIXELS_PER_CELL as usize,
        "Enhanced edge should be clearly wider: {enhanced:?}"
    );
}

/// Reveal the dark half. Classic and the particles' exact lookup switch at
/// once; the Enhanced ground eases toward the same clear row by frame time.
#[test]
#[ignore = "requires native WGPU readback for the shroud ground pass"]
fn enhanced_ground_fades_in_while_the_exact_mask_switches_at_once() {
    let clear: Arc<[u8]> = Arc::from(vec![255u8; (CELLS * CELLS) as usize]);
    let reveal = |visual: &mut TerrainVisualImpl| {
        visual.set_projected_shroud_overlay_r8(CELLS as i32, CELLS as i32, 10.0, [0.; 2], [255; 3], &clear);
        visual.sync_shroud_dest_texture();
    };
    let (mut classic, device, queue) = shroud_visual(false);
    assert!(classic.shroud_gpu.fade_texture.is_none() && !classic.shroud_gpu.bound_faded);
    reveal(&mut classic);
    classic.advance_shroud_fade_by(1. / 60.);
    assert!(draw_shroud_row(&classic, &device, &queue).iter().all(|&v| v == 255));

    let (mut enhanced, device, queue) = shroud_visual(true);
    assert!(enhanced.shroud_gpu.bound_faded);
    let before = draw_shroud_row(&enhanced, &device, &queue);
    reveal(&mut enhanced);
    // Particles still borrow the exact mask, already fully clear.
    let (view, _) = enhanced
        .matching_shroud_sampling_resources(&device, (CELLS, CELLS), &clear)
        .expect("exact mask shared with particles");
    assert!(Arc::ptr_eq(view, enhanced.shroud_gpu.dest_view.as_ref().unwrap()));
    assert_eq!(draw_shroud_row(&enhanced, &device, &queue), before, "no time has passed");
    enhanced.advance_shroud_fade_by(1. / 30.);
    let early = draw_shroud_row(&enhanced, &device, &queue);
    assert!(early[0] > before[0] && early[0] < 200, "partly revealed: {early:?}");
    for _ in 0..60 {
        enhanced.advance_shroud_fade_by(1. / 60.);
    }
    assert!(enhanced.shroud_gpu.field.settled());
    assert!(draw_shroud_row(&enhanced, &device, &queue).iter().all(|&v| v == 255));

    // Restore the original half-covered map, then let the fog spread right.
    let half: Arc<[u8]> = (0..CELLS * CELLS)
        .map(|i| if i % CELLS < CELLS / 2 { 0 } else { 255 }).collect();
    enhanced.set_projected_shroud_overlay_r8(CELLS as i32, CELLS as i32, 10., [0.; 2], [255; 3], &half);
    enhanced.sync_shroud_dest_texture();
    for _ in 0..48 {
        enhanced.advance_shroud_fade_by(1. / 60.);
    }
    assert_eq!(draw_shroud_row(&enhanced, &device, &queue), before);
    let dark: Arc<[u8]> = vec![0; (CELLS * CELLS) as usize].into();
    enhanced.set_projected_shroud_overlay_r8(CELLS as i32, CELLS as i32, 10., [0.; 2], [255; 3], &dark);
    enhanced.sync_shroud_dest_texture();
    enhanced.advance_shroud_fade_by(3.);
    let resumed = draw_shroud_row(&enhanced, &device, &queue);
    assert!(resumed.iter().zip(&before).all(|(a,b)| a.abs_diff(*b) <= 4));
    for _ in 0..10 {
        enhanced.advance_shroud_fade_by(1. / 60.);
    }
    let front = draw_shroud_row(&enhanced, &device, &queue);
    let mid = (WIDTH / 2 + PIXELS_PER_CELL) as usize;
    let end = WIDTH as usize - 1;
    assert!(front[end] < before[end]);
    assert!(before[mid] - front[mid] > before[end] - front[end], "{front:?}");
}
