use super::*;

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native wgpu device for offscreen readback"]
fn extra_terrain_blend_uses_corner_alpha_even_when_class_art_is_fully_transparent() {
    use crate::terrain::textures::BlendTileInfo;
    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        ..Default::default()
    }))
    .expect("extra-blend alpha test requires a GPU adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("extra-blend coverage from authored corners"),
        ..Default::default()
    }))
    .expect("extra-blend alpha test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);

    let classes: Vec<_> = [
        ("AlphaTestBase", [0, 0, 255]),
        ("AlphaTestPrimary", [0, 255, 0]),
        ("AlphaTestThird", [255, 0, 0]),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (name, rgb))| (TerrainSourceTileClass {
        first_tile: index as i32, num_tiles: 1, width: 1, name: name.into(),
    }, rgb))
    .collect();

    let mut map = HeightMap::new(4, 4, 0.0, 1.0);
    let mut primary = BlendTileInfo::new();
    primary.blend_ndx = 4;
    primary.vert = 1;
    let mut extra = BlendTileInfo::new();
    extra.blend_ndx = 8;
    extra.horiz = 1;
    map.blended_tiles = vec![BlendTileInfo::new(), primary, extra];
    map.blend_tile_ndxes[5] = 1;
    map.extra_blend_tile_ndxes[5] = 2;
    let transform = Mat4::from_cols_array_2d(&[
        [2.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0],
        [0.0, 2.0, 0.0, 0.0], [-3.0, -3.0, 0.5, 1.0],
    ]);

    check_enhanced_blend_light(&device, &queue, &classes, map.clone(), transform);
    let mut opaque = live_terrain_visual(&device, &queue, &classes, map.clone(), 1.0);
    let mut transparent = live_terrain_visual(&device, &queue, &classes, map, 1.0);
    let metadata: Vec<_> = classes.iter().map(|(class, _)| class.clone()).collect();
    assert_eq!(
        transparent.load_source_tiles_from_texture_classes_with_reader(&metadata, |path| {
            let (_, rgb) = classes.iter().find(|(class, _)| {
                path.to_ascii_lowercase().contains(&class.name.to_ascii_lowercase())
            })?;
            // Retail 32-bit ground TGAs can carry RGB with all alpha zero.
            let alpha = if rgb[0] == 255 { 0 } else { 255 };
            let mut tga = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 0, 64, 0, 32, 8];
            for _ in 0..64 * 64 {
                tga.extend_from_slice(&[rgb[2], rgb[1], rgb[0], alpha]);
            }
            Some(tga)
        }).unwrap(),
        3,
    );
    let enabled_opaque = render_live_terrain_visual_with_transform(
        &device, &queue, &mut opaque, transform,
    );
    let enabled_transparent = render_live_terrain_visual_with_transform(
        &device, &queue, &mut transparent, transform,
    );
    transparent.set_use_3way_terrain_blends(0);
    let disabled = render_live_terrain_visual_with_transform(
        &device, &queue, &mut transparent, transform,
    );

    for (column, expected_red) in [(8, 68u8), (24, 195u8)] {
        let start = 4 * 256 + column * 4;
        let solid = &enabled_opaque[start..start + 3];
        let clear = &enabled_transparent[start..start + 3];
        let base = &disabled[start..start + 3];
        assert_eq!(base[2], 0, "base and first blend contribute no red at column {column}");
        assert!(
            solid[2].abs_diff(expected_red) <= 2,
            "authored overlay ramp at column {column}: {solid:?}",
        );
        assert_eq!(
            clear, solid,
            "stored alpha changed authored coverage at column {column}",
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn check_enhanced_blend_light(
    device: &Arc<wgpu::Device>,
    queue: &Arc<wgpu::Queue>,
    classes: &[(TerrainSourceTileClass, [u8; 3])],
    map: HeightMap,
    transform: Mat4,
) {
    // Equal albedos isolate illumination across the same authored ramp.
    // The base receives chunk lighting and the third material keeps a static VB.
    let white: Vec<_> = classes.iter().map(|(c, _)| (c.clone(), [255; 3])).collect();
    let mut bank = live_terrain_visual(device, queue, &white, map, 0.12);
    bank.hold_still(true);
    let sample = |v: &mut TerrainVisualImpl| {
        let image = render_live_terrain_visual_with_transform(device, queue, v, transform);
        image[4 * 256 + 28 * 4 + 2]
    };
    let dark = sample(&mut bank);
    bank.set_use_3way_terrain_blends(0);
    assert!(dark.abs_diff(sample(&mut bank)) <= 3, "ambient seam");
    bank.set_use_3way_terrain_blends(1);
    let mut fx = crate::fx_list::FxClientState::default();
    assert!(fx.create_display_light_pulse(crate::fx_list::DisplayLightPulse {
        pos: [1.5, 1.5, 10.],
        color: [0.21, 0., 0.],
        inner_radius: 15.,
        outer_radius: 30.,
        increase_frames: 0,
        decay_frames: 4,
    }));
    bank.admit_dynamic_lights(fx.scene.lights());
    let blended = sample(&mut bank);
    let mut remote = fx.scene.lights()[0].clone();
    remote.pos[1] -= 512.;
    let mut crowded = vec![remote; 31];
    crowded.extend_from_slice(fx.scene.lights());
    bank.admit_dynamic_lights(&crowded);
    assert_eq!(sample(&mut bank), blended);

    bank.set_use_3way_terrain_blends(0);
    let base = sample(&mut bank);
    assert!(base > dark + 50, "light never reached the bank");
    assert!(blended.abs_diff(base) <= 3, "third layer {blended}, base {base}, dark {dark}");
    bank.set_use_3way_terrain_blends(1);
    bank.admit_dynamic_lights(&[]);
    assert_eq!(sample(&mut bank), dark);
}

/// Read pixels from the same admitted heightmap, class art, chunk upload and
/// draw path used by terrain rendering. The class list is deliberately an
/// input so larger material sets can reuse this fixture.
#[cfg(not(target_arch = "wasm32"))]
fn live_terrain_visual(
    device: &Arc<wgpu::Device>,
    queue: &Arc<wgpu::Queue>,
    classes: &[(TerrainSourceTileClass, [u8; 3])],
    map: HeightMap,
    ambient: f32,
) -> TerrainVisualImpl {
    let mut visual = TerrainVisualImpl::new();
    visual.admit_static_lighting(crate::terrain::chunk::TerrainStaticLighting {
        lights: Vec::new(), ambient: [ambient; 3], scorch_diffuse: [1.0; 3],
    });
    // Supply real encoded source images through the normal mounted-content
    // admission API, rather than manufacturing texture views or slot maps.
    let metadata: Vec<_> = classes.iter().map(|(class, _)| class.clone()).collect();
    visual.load_source_tiles_from_texture_classes_with_reader(&metadata, |path| {
        let (_, rgb) = classes.iter().find(|(class, _)| {
            path.to_ascii_lowercase().contains(&class.name.to_ascii_lowercase())
        })?;
        // Uncompressed 64x64, 24-bit TGA. Solid art isolates class selection
        // and blend weights from texture-coordinate filtering.
        let mut tga = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 0, 64, 0, 24, 0x20];
        for _ in 0..64 * 64 {
            tga.extend_from_slice(&[rgb[2], rgb[1], rgb[0]]);
        }
        Some(tga)
    }).unwrap();
    visual.load_heightmap_from_data(map, None, None).unwrap();
    visual.device = Some(Arc::clone(device));
    visual.queue = Some(Arc::clone(queue));
    visual.create_terrain_pipeline(device).unwrap();
    visual
}

#[cfg(not(target_arch = "wasm32"))]
fn render_live_terrain_visual(
    device: &Arc<wgpu::Device>,
    queue: &Arc<wgpu::Queue>,
    visual: &mut TerrainVisualImpl,
) -> Vec<u8> {
    // View x=[30,34], z=[1,2]; x=32 is the real 32-cell chunk seam.
    let transform = Mat4::from_cols_array_2d(&[
        [0.5, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0],
        [0.0, 2.0, 0.0, 0.0], [-16.0, -3.0, 0.5, 1.0],
    ]);
    render_live_terrain_visual_with_transform(device, queue, visual, transform)
}

#[cfg(not(target_arch = "wasm32"))]
fn render_live_terrain_visual_with_transform(
    device: &Arc<wgpu::Device>,
    queue: &Arc<wgpu::Queue>,
    visual: &mut TerrainVisualImpl,
    transform: Mat4,
) -> Vec<u8> {
    render_live_terrain_visual_with_transform_and_size(device, queue, visual, transform, 32, 8)
}

#[cfg(not(target_arch = "wasm32"))]
fn render_live_terrain_visual_with_transform_and_size(
    device: &Arc<wgpu::Device>,
    queue: &Arc<wgpu::Queue>,
    visual: &mut TerrainVisualImpl,
    transform: Mat4,
    width: u32,
    height: u32,
) -> Vec<u8> {
    render_terrain_in_wind(device, queue, visual, transform, width, height, [0.; 4])
}

#[cfg(not(target_arch = "wasm32"))]
fn render_terrain_in_wind(
    device: &Arc<wgpu::Device>,
    queue: &Arc<wgpu::Queue>,
    visual: &mut TerrainVisualImpl,
    transform: Mat4,
    width: u32,
    height: u32,
    foliage_wind: [f32; 4],
) -> Vec<u8> {
    use wgpu::util::DeviceExt;
    // Match the runtime's geometry update followed by its GPU upload.
    visual.chunk_manager.update_with_dynamic_lights(&visual.dynamic_lights).unwrap();
    visual.update_chunk_meshes().unwrap();
    let uniforms = TerrainUniforms {
        pulses: visual.surface_pulses(Vec3::ZERO), wakes: visual.surface_wakes, coastal_rocks: visual.reef_waterlines(), wash: visual.surface_history.samples, sink_rings: Default::default(),
        water_bursts: Default::default(),
        foliage_wind,
        view_proj: transform.to_cols_array_2d(), view_matrix: Mat4::IDENTITY.to_cols_array_2d(),
        projection_matrix: Mat4::IDENTITY.to_cols_array_2d(), camera_position: [0.0, 0.0, 0.0, visual.terrain_detail_mode()],
        time: visual.time,
        grid_center_step: visual.build_grid[..3].try_into().unwrap(),
        grid_footprint: visual.build_grid[4..8].try_into().unwrap(),
        grid_tiles: visual.grid_tiles,
        grid_row: visual.grid_row,
        fog_color: [0.0; 4],
        fog_range: [0.0, 0.0, visual.build_grid[3], visual.build_grid[8]],
    };
    let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("live terrain test camera"), contents: bytemuck::bytes_of(&uniforms),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    visual.terrain_camera_bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("live terrain test camera binding"),
        layout: visual.terrain_camera_bind_group_layout.as_ref().unwrap(),
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
    }));
    // Match the camera retained by the live upload for CPU chunk culling.
    visual.terrain_uniforms_uploaded = Some(uniforms);
    let extent = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let bytes_per_row = (width * 4).div_ceil(256) * 256;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("live terrain test target"), size: extent, mip_level_count: 1,
        sample_count: 1, dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("live terrain test depth"), size: extent, mip_level_count: 1,
        sample_count: 1, dimension: wgpu::TextureDimension::D2,
        format: TERRAIN_PIPELINES_DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("live terrain test pixels"), size: u64::from(bytes_per_row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let target_view = target.create_view(&Default::default());
    let depth_view = depth.create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    let ground = visual.prepare_native_ground(&mut encoder);
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("live terrain test pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view, resolve_target: None, depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }), timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
        });
        visual.record_chunk_draws_impl(&mut pass, true, true, ground);
        visual.record_projected_unit_shadows(&mut pass);
    }
    encoder.copy_texture_to_buffer(target.as_image_copy(), wgpu::TexelCopyBufferInfo {
        buffer: &readback, layout: wgpu::TexelCopyBufferLayout {
            offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: Some(height),
        },
    }, extent);
    queue.submit([encoder.finish()]);
    let (done, completed) = std::sync::mpsc::channel();
    readback.slice(..).map_async(wgpu::MapMode::Read, move |result| { done.send(result).unwrap(); });
    device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(20)) }).unwrap();
    completed.recv_timeout(std::time::Duration::from_secs(1)).unwrap().unwrap();
    let pixels = readback.slice(..).get_mapped_range().unwrap().to_vec();
    readback.unmap();
    pixels
}

#[cfg(not(target_arch = "wasm32"))]
fn write_bgra_png(path: &std::path::Path, pixels: &[u8], width: u32, height: u32) {
    let stride = ((width * 4).div_ceil(256) * 256) as usize;
    let width = width as usize;
    let height = height as usize;
    let mut rgba = vec![0; width * height * 4];
    for row in 0..height {
        for column in 0..width {
            let source = row * stride + column * 4;
            let target = (row * width + column) * 4;
            rgba[target] = pixels[source + 2];
            rgba[target + 1] = pixels[source + 1];
            rgba[target + 2] = pixels[source];
            rgba[target + 3] = pixels[source + 3];
        }
    }
    image::save_buffer(path, &rgba, width as u32, height as u32, image::ColorType::Rgba8).unwrap();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native wgpu device for offscreen readback"]
fn live_terrain_quarters_sample_the_authored_pixels_at_a_chunk_seam() {
    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        ..Default::default()
    }))
    .expect("terrain quarter pixel test requires a GPU adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("terrain quarter pixels at a chunk seam"),
        ..Default::default()
    }))
    .expect("terrain quarter pixel test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);

    let class = TerrainSourceTileClass {
        first_tile: 0,
        num_tiles: 1,
        width: 1,
        name: "SeamQuarters".into(),
    };
    let mut map = HeightMap::new(35, 4, 0.0, 1.0);
    // The two cells use neighboring quarters of the same source tile.
    map.tile_ndxes[35 + 32] = 1;
    let mut visual = live_terrain_visual(&device, &queue, &[(class.clone(), [0, 0, 255])], map, 1.0);
    assert_eq!(
        visual.load_source_tiles_from_texture_classes_with_reader(&[class], |_| {
            let mut tga = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 0, 64, 0, 24, 0];
            for _ in 0..64 {
                for x in 0..64 {
                    let bgr = match x {
                        20..=21 => [0, 0, 255],
                        42..=43 => [0, 255, 0],
                        _ => [255, 0, 0],
                    };
                    tga.extend_from_slice(&bgr);
                }
            }
            Some(tga)
        }).unwrap(),
        1,
    );

    let transform = Mat4::from_cols_array_2d(&[
        [2.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0],
        [0.0, 8.0, 0.0, 0.0], [-64.0, -12.0, 0.5, 1.0],
    ]);
    let pixels = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    // View x=[31.5,32.5] around the x=32 seam and z=[1.375,1.625].
    // Both derivatives advance exactly one source texel per pixel, so this
    // exercises class addressing at LOD 0 independently of mip filtering.
    for (column, expected) in [(4, [0, 0, 255]), (8, [255, 0, 0]), (27, [0, 255, 0])] {
        let start = 4 * 256 + column * 4;
        let bgr = &pixels[start..start + 3];
        assert!(
            bgr.iter().zip(expected).all(|(actual, expected)| actual.abs_diff(expected) <= 2),
            "column {column}: expected {expected:?}, got {bgr:?}",
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU"]
fn shoreline_uses_authored_water_areas_and_leaves_dry_ground_unchanged() {
    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let device = Arc::new(device);
    let queue = Arc::new(queue);

    let mut map = HeightMap::new(8, 5, 10.0, 1.0);
    map.heights.fill(0.625);
    let classes = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "DryShoreControl".into(),
    }, [0, 0, 255])];
    let mut visual = live_terrain_visual(&device, &queue, &classes, map, 1.0);
    visual.create_water_pipeline(&device).unwrap();
    let mut water = visual.water_presentation().clone();
    water.transparent_water_depth = 3.0;
    water.min_water_opacity = 1.0;
    visual.admit_water_presentation(&water).unwrap();


    let texture = TerrainVisualImpl::create_solid_rgba_texture(
        &device, &queue, [255, 0, 0, 255], "shoreline contamination control",
    );
    let view = texture.create_view(&Default::default());
    let sampler = device.create_sampler(&Default::default());
    visual.water_texture_bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: visual.water_texture_bind_group_layout.as_ref().unwrap(),
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
        ],
    }));

    // A flat bank at 6.25. The stock sea plane is at 7, but without a
    // PolygonTrigger the source shoreline pass must leave every pixel alone.
    let mut rules = visual.water_rules();
    rules.position = [0.0, 0.0, 7.0];
    rules.show_soft_water_edge = false;
    visual.admit_water_rules(rules);
    let transform = Mat4::from_cols_array_2d(&[
        [2.0 / 7.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0],
        [0.0, 0.5, 0.0, 0.0], [-1.0, -1.0, 0.5, 1.0],
    ]);
    let capture = |visual: &mut TerrainVisualImpl| {
        render_live_terrain_visual_with_transform(&device, &queue, visual, transform)
    };
    let base = capture(&mut visual);
    let dry_pixel = 4 * 256 + 25 * 4;
    assert_eq!(&base[dry_pixel..dry_pixel + 3], &[255, 0, 0]);

    rules.show_soft_water_edge = true;
    visual.admit_water_rules(rules);
    let dry = capture(&mut visual);
    assert_eq!(
        &dry[dry_pixel..dry_pixel + 3], &base[dry_pixel..dry_pixel + 3],
        "without a water polygon the global sea height feathered dry ground",
    );
    assert!(visual.overlay.shoreline_tiles.is_empty());

    let area = |elevation| TerrainWaterArea {
        points: vec![
            [0.0, elevation, 0.0], [4.0, elevation, 0.0],
            [4.0, elevation, 4.0], [0.0, elevation, 4.0],
        ],
        is_river: false,
        river_start: 0,
    };
    visual.set_map_water_areas(vec![area(7.0), area(6.0)]);
    // PolygonTrigger admits the samples x/z=1..4. All four corners of
    // cells 1..3 must be inside; the highest covering polygon is above ground.
    let expected: Vec<_> = (1..=3)
        .flat_map(|z| (1..=3).map(move |x| x | (z << 16)))
        .collect();
    let actual: Vec<_> = visual.overlay.shoreline_tiles.iter().map(|tile| tile.packed_xy).collect();
    assert_eq!(actual, expected);
    assert!(visual.overlay.shoreline_tiles.iter().all(|tile| tile.t == [0.25; 4]));
    let partial = capture(&mut visual);
    assert_eq!(&partial[dry_pixel..dry_pixel + 3], &base[dry_pixel..dry_pixel + 3]);

    visual.set_map_water_areas(Vec::new());
    assert!(visual.overlay.shoreline_tiles.is_empty());
    assert!(visual.shoreline_meshes.is_empty());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn lone_eagle_road_miter_fills_exterior_gap_pixels() {
    use game_engine::common::ini::ini_road::TerrainRoadCollection;

    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("road miter test requires a GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("road miter test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let directory = tempfile::tempdir().unwrap();
    let texture_path = directory.path().join("RoadMiterWitness.tga");
    image::RgbaImage::from_pixel(16, 16, image::Rgba([120u8, 100, 80, 255]))
        .save_with_format(&texture_path, image::ImageFormat::Tga)
        .unwrap();
    let mut definitions = TerrainRoadCollection::new();
    let road = definitions.new_road(AsciiString::from("RoadMiterWitness"));
    road.texture = AsciiString::from(texture_path.to_str().unwrap());
    let road_type_id = road.id;

    let mut roads = super::tests::lone_eagle_road_corner_segments();
    let origin = roads[0].start;
    for road in &mut roads {
        for endpoint in [&mut road.start, &mut road.end] {
            endpoint[0] = 40.0 + (endpoint[0] - origin[0]) * 0.1;
            endpoint[2] = 40.0 + (endpoint[2] - origin[2]) * 0.1;
        }
        road.width *= 0.1;
        road.road_type_id = road_type_id;
        road.template_name = "RoadMiterWitness".into();
    }
    let terrain = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "RoadWhiteGround".into(),
    }, [255; 3])];
    let mut visual = live_terrain_visual(
        &device, &queue, &terrain, HeightMap::new(64, 64, 0.0, 1.0), 1.0,
    );
    visual.create_road_pipeline(&device).unwrap();
    visual.admit_road_presentation(definitions.presentation());
    visual.set_runtime_map_road_segments(&roads, &[]).unwrap();
    visual.update_road_meshes().unwrap();
    let transform = Mat4::from_cols_array_2d(&[
        [5.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0],
        [0.0, 5.0, 0.0, 0.0], [-186.5, -198.25, 0.5, 1.0],
    ]);
    let with_miter = render_live_terrain_visual_with_transform(
        &device, &queue, &mut visual, transform,
    );

    let mut ids = Vec::new();
    visual.road_system.for_each_visible_overlay_source(|_, road| ids.push(road.id));
    for id in ids {
        visual.road_system.get_segment_mut(id).unwrap().properties.w3d_miters = [None; 2];
    }
    visual.overlay_gpu_meshes_dirty = true;
    visual.update_road_meshes().unwrap();
    let without_miter = render_live_terrain_visual_with_transform(
        &device, &queue, &mut visual, transform,
    );

    // This sample is outside both butt-ended strips and inside the
    // shared footprint at the miter's exterior side.
    let pixel = 4 * 256 + 11 * 4;
    assert_eq!(&without_miter[pixel..pixel + 4], &[255, 255, 255, 255]);
    assert_eq!(&with_miter[pixel..pixel + 4], &[80, 100, 120, 255]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn lone_eagle_tight_road_curve_draws_the_authored_atlas_row() {
    use game_engine::common::ini::ini_road::TerrainRoadCollection;

    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("road curve test requires a GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("road curve test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let directory = tempfile::tempdir().unwrap();
    let texture_path = directory.path().join("RoadCurveWitness.tga");
    let normal = [190, 45, 50, 255];
    let tight = [40, 185, 55, 255];
    image::RgbaImage::from_fn(128, 512, |_, y| {
        image::Rgba(match y {
            190..=315 => normal, // C++ normal curve row, 255/512
            355..=470 => tight,  // C++ tight curve row, 425/512
            _ => [110, 110, 110, 255],
        })
    })
    .save_with_format(&texture_path, image::ImageFormat::Tga)
    .unwrap();
    let mut definitions = TerrainRoadCollection::new();
    let road = definitions.new_road(AsciiString::from("RoadCurveWitness"));
    road.texture = AsciiString::from(texture_path.to_str().unwrap());
    let road_type_id = road.id;

    let mut roads = super::tests::lone_eagle_road_curve_segments();
    let origin = roads[0].start;
    for road in &mut roads {
        for endpoint in [&mut road.start, &mut road.end] {
            endpoint[0] = 40.0 + (endpoint[0] - origin[0]) * 0.1;
            endpoint[2] = 40.0 + (endpoint[2] - origin[2]) * 0.1;
        }
        road.width *= 0.1;
        road.road_type_id = road_type_id;
        road.template_name = "RoadCurveWitness".into();
    }
    let terrain = [(
        TerrainSourceTileClass {
            first_tile: 0,
            num_tiles: 1,
            width: 1,
            name: "CurveWhiteGround".into(),
        },
        [255; 3],
    )];
    let mut visual = live_terrain_visual(
        &device,
        &queue,
        &terrain,
        HeightMap::new(64, 64, 0.0, 1.0),
        1.0,
    );
    visual.create_road_pipeline(&device).unwrap();
    visual.admit_road_presentation(definitions.presentation());
    visual.set_runtime_map_road_segments(&roads, &[]).unwrap();
    visual
        .update_native(
            TerrainVisualMotion {
                sky: Default::default(),
                bolt: [0.; 4],
                frame: 0,
                paused: false,
                gravity: 0.0,
                breeze: Default::default(),
            },
            None,
        )
        .unwrap();
    let transform = Mat4::from_cols_array_2d(&[
        [5.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 0.0],
        [0.0, 5.0, 0.0, 0.0],
        [-200.0, -207.25, 0.5, 1.0],
    ]);
    let pixels = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    // Retail world (3179.58, 1940.74), sampled inside the generated curve
    // and beyond both adjoining straight strips.
    let pixel = 2 * 256 + 19 * 4;
    assert_eq!(
        &pixels[pixel..pixel + 4],
        &[tight[2], tight[1], tight[0], tight[3]]
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn tight_road_curve_preserves_max_cell_height_over_a_slope() {
    use game_engine::common::ini::ini_road::TerrainRoadCollection;

    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("sloped curve test requires a GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("sloped curve test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let directory = tempfile::tempdir().unwrap();
    let texture_path = directory.path().join("SlopedCurveWitness.tga");
    let color = [35, 160, 210, 255];
    image::RgbaImage::from_pixel(128, 512, image::Rgba(color))
        .save_with_format(&texture_path, image::ImageFormat::Tga)
        .unwrap();
    let mut definitions = TerrainRoadCollection::new();
    let road = definitions.new_road(AsciiString::from("SlopedCurveWitness"));
    road.texture = AsciiString::from(texture_path.to_str().unwrap());
    let road_type_id = road.id;

    let mut roads = super::tests::lone_eagle_road_curve_segments();
    let offset = Vec3::new(300.0, 0.0, 300.0) - Vec3::from_array(roads[0].start);
    for road in &mut roads {
        road.start = (Vec3::from_array(road.start) + offset).to_array();
        road.end = (Vec3::from_array(road.end) + offset).to_array();
        road.road_type_id = road_type_id;
        road.template_name = "SlopedCurveWitness".into();
    }
    let terrain = [(
        TerrainSourceTileClass {
            first_tile: 0,
            num_tiles: 1,
            width: 1,
            name: "CurveWhiteGround".into(),
        },
        [255; 3],
    )];
    let mut height_map = HeightMap::new(64, 64, 9.0, 10.0);
    height_map.set_raw_height(32, 32, u8::MAX);
    assert!((height_map.get_height_at(323.0, 318.0) - 4.5).abs() < 0.001);
    let mut visual = live_terrain_visual(&device, &queue, &terrain, height_map, 1.0);
    visual.create_road_pipeline(&device).unwrap();
    visual.admit_road_presentation(definitions.presentation());
    visual.set_runtime_map_road_segments(&roads, &[]).unwrap();
    let transform = Mat4::from_cols_array_2d(&[
        [0.5, 0.0, 0.0, 0.0],
        [0.0, 0.0, -0.02, 0.0],
        [0.0, 0.5, 0.0, 0.0],
        [-161.46875, -158.875, 0.5, 1.0],
    ]);
    // World (323, 318) lies on the curve exclusively. In the source the two
    // surrounding columns both reach the 9.0 peak plus the road float bias.
    let pixel = 3 * 256 + 16 * 4;
    for frame in 0..2 {
        if frame != 0 {
            visual.static_lighting_changed();
        }
        visual
            .update_native(
                TerrainVisualMotion {
                    sky: Default::default(),
                    bolt: [0.; 4],
                    frame,
                    paused: false,
                    gravity: 0.0,
                    breeze: Default::default(),
                },
                None,
            )
            .unwrap();
        let pixels =
            render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
        assert_eq!(
            &pixels[pixel..pixel + 4],
            &[color[2], color[1], color[0], color[3]],
            "road bake at frame {frame}"
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
enum RoadReceiverPass {
    Weathered(bool),
    Placement(f32),
    OuterGrid,
    PlacementEdge(f32),
    Lit,
    ProjectedShadow,
    Shroud,
    ExploredRelief,
    Unexplored,
}

#[cfg(not(target_arch = "wasm32"))]
fn render_named_road_pixel(
    texel: [u8; 4],
    ambient: f32,
    receiver_pass: RoadReceiverPass,
) -> ([u8; 4], [u8; 4]) {
    use game_engine::common::ini::ini_road::TerrainRoadCollection;

    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("authored road test requires a GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("authored road test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let directory = tempfile::tempdir().unwrap();
    let texture_path = directory.path().join("SnowRoadPalette.tga");
    image::RgbaImage::from_pixel(64, 64, image::Rgba(texel))
        .save_with_format(&texture_path, image::ImageFormat::Tga)
        .unwrap();

    let mut definitions = TerrainRoadCollection::new();
    let road_definition = definitions.new_road(AsciiString::from("SnowRoadPalette"));
    road_definition.texture = AsciiString::from(texture_path.to_str().unwrap());
    let roads = [RuntimeRoadVisualSegment {
        start: [26.0, 0.0, 2.0],
        end: [40.0, 0.0, 2.0],
        width: 2.0,
        template_name: "SnowRoadPalette".to_owned(),
        width_in_texture: 1.0,
        road_type_id: road_definition.id,
        start_is_angled: false,
        start_is_join: false,
        end_is_angled: false,
        end_is_join: false,
        curve_radius: 0.0,
    }];
    let terrain = [(
        TerrainSourceTileClass {
            first_tile: 0,
            num_tiles: 1,
            width: 1,
            name: "SnowRoadReceiver".to_owned(),
        },
        [255; 3],
    )];
    let mut visual = live_terrain_visual(
        &device,
        &queue,
        &terrain,
        HeightMap::new(64, 64, 0.0, 1.0),
        ambient,
    );
    visual.create_road_pipeline(&device).unwrap();
    visual.admit_road_presentation(definitions.presentation());
    visual.set_runtime_map_road_segments(&roads, &[]).unwrap();
    visual.update_road_meshes().unwrap();
    assert!(
        visual
            .road_named_bind_groups
            .contains_key(&texture_path.to_str().unwrap().to_ascii_lowercase()),
        "the receiving road definition must bind its own authored palette"
    );

    if let RoadReceiverPass::Weathered(mark) = receiver_pass {
        use generals_sim::environment::{EnvironmentField, landscape::Cell};
        let mut field = EnvironmentField::new(glam::Vec2::ZERO, 64., 64.);
        if mark {
            field.remember_ground(glam::Vec2::new(32., 2.), &Cell {
                spent: 1.,
                water: 0.7,
                ..Default::default()
            });
        }
        visual.hold_still(false);
        visual.sync_ground_memory(Some(&field));
    }

    if let RoadReceiverPass::PlacementEdge(minor) = receiver_pass {
        // The sample at (32, 2) is one diamond (+10, +10) from the
        // green site. Moving the whole building to that tile would fail.
        let mut tiles = [0; 16];
        tiles[7] = 2 << (2 * 8);
        visual.set_build_grid(
            Some([22., -8., 20., 2., 5., minor, 1., 0., 0.]),
            tiles,
            [0.; 4],
        );
    }

    if matches!(receiver_pass, RoadReceiverPass::OuterGrid) {
        // Four diamond steps from the anchor, outside the old two-tile band.
        let mut tiles = [0; 16];
        tiles[7] = 2 << (2 * 11);
        visual.set_build_grid(
            Some([-8., -38., 20., 2., 10., 10., 1., 0., 0.]),
            tiles,
            [0.; 4],
        );
    }

    if let RoadReceiverPass::Placement(style) = receiver_pass {
        visual.set_build_grid(
            Some([32., 2., 20., style, 10., 10., 1., 0., 0.]),
            [0; 16],
            [0.; 4],
        );
    }

    if matches!(receiver_pass, RoadReceiverPass::ProjectedShadow) {
        let mut encoded = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(32, 32, image::Rgba([128, 128, 128, 255]))
            .write_to(&mut encoded, image::ImageFormat::Tga)
            .unwrap();
        let caster = ProjectedUnitShadow {
            opacity: 1.0,
            contact_only: false,
            infantry_height: None,
            joints: None,
            object_id: 73,
            module_index: None,
            transform: Mat4::from_translation(Vec3::new(32.0, 0.0, 2.0)),
            size: Vec2::new(12.0, 12.0),
            offset: Vec2::ZERO,
            layer_height: None,
            texture_name: "RoadShadowWitness".into(),
        };
        assert_eq!(
            visual.admit_projected_unit_shadows(vec![caster], |path| {
                (path == "Art/Textures/roadshadowwitness.tga").then(|| encoded.get_ref().clone())
            }),
            HashSet::from([73]),
        );
        assert!(visual.update_projected_unit_shadow_meshes() > 0);
    }

    let shrouded = matches!(receiver_pass, RoadReceiverPass::Shroud | RoadReceiverPass::ExploredRelief | RoadReceiverPass::Unexplored);
    if shrouded {
        visual.create_shroud_overlay_pipelines(&device).unwrap();
        if matches!(receiver_pass, RoadReceiverPass::ExploredRelief) {
            visual.hold_still(false);
            visual.set_unexplored_ground_relief(true);
        }
        let level = if matches!(receiver_pass, RoadReceiverPass::Unexplored) { 0 } else { 132 };
        visual.set_shroud_overlay_r8(64, 64, 1.0, [0.0; 2], &[level; 64 * 64]);
        assert!(visual.sync_shroud_dest_texture() > 0);
    }

    // X=[30,34], Z=[0,4]. Column 16 crosses the road at row 4, with row 0
    // outside its coverage. The shroud case gives the road and ground equal depth.
    let transform = Mat4::from_cols_array_2d(&[
        [0.5, 0.0, 0.0, 0.0],
        [0.0, 0.0, if shrouded { 0.0 } else { -0.02 }, 0.0],
        [0.0, 0.5, 0.0, 0.0],
        [-16.0, -1.0, 0.5, 1.0],
    ]);
    let pixels = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    let pixel = |row: usize| pixels[row * 256 + 64..row * 256 + 68].try_into().unwrap();
    (pixel(4), pixel(0))
}

#[cfg(not(target_arch = "wasm32"))]
fn assert_road_pixel(road: [u8; 4], expected: [u8; 3]) {
    assert_eq!(road[3], 255);
    // The native UNORM blend may round to an adjacent channel value when
    // the sample is near the center of the authored coverage ramp.
    assert!(
        road[..3]
            .iter()
            .zip(expected)
            .all(|(&actual, expected)| actual.abs_diff(expected) <= 1),
        "authored road pixel {road:?} differs from {expected:?}",
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn fire_and_water_cross_the_edge_of_an_opaque_road() {
    let render = |mark| render_named_road_pixel([180, 170, 160, 255], 1., RoadReceiverPass::Weathered(mark));
    let (road, verge) = render(false);
    let (burnt, ash) = render(true);
    assert!(burnt[1].saturating_add(12) < road[1], "road {road:?} -> {burnt:?}");
    assert!(ash[1].saturating_add(12) < verge[1], "verge {verge:?} -> {ash:?}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn authored_road_keeps_dark_palette_rgb_and_coverage_alpha() {
    // A visible texel from retail TRGravelRoadS.dds. W3DShaderManager.cpp
    // :2377-2391 alpha-blends its unmodified RGB at full diffuse.
    let (road, terrain) = render_named_road_pixel([16, 8, 8, 253], 1.0, RoadReceiverPass::Lit);
    assert_eq!(terrain, [255; 4]);
    assert_road_pixel(road, [10, 10, 18]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn authored_road_uses_diffuse_below_the_old_lighting_floor() {
    let (road, terrain) = render_named_road_pixel([180, 140, 100, 255], 0.2, RoadReceiverPass::Lit);
    assert_road_pixel(road, [20, 28, 36]);
    // The adjacent terrain is still shaded by the separate terrain pass.
    assert_eq!(terrain, [89, 89, 89, 255]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn placement_grid_prioritizes_overlapping_footprint_over_blocked_neighbor() {
    // With half extents (5, 12) the diamond overlaps the active footprint.
    // At (5, 4) it misses the corner and must retain its red survey result.
    for (minor, overlaps) in [(12., true), (4., false)] {
        let (road, ground) =
            render_named_road_pixel([255; 4], 1., RoadReceiverPass::PlacementEdge(minor));
        for pixel in [road, ground] {
            let (green, red) = (pixel[1], pixel[2]);
            assert!(if overlaps { green > red } else { red > green }, "{minor}: {pixel:?}");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn placement_grid_shows_blocked_sites_four_tiles_away() {
    let (road, ground) = render_named_road_pixel([255; 4], 1., RoadReceiverPass::OuterGrid);
    for pixel in [road, ground] {
        assert!(pixel[2].saturating_sub(pixel[1]) > 40, "{pixel:?}");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn placement_grid_crosses_opaque_and_translucent_road_pixels() {
    // Equal albedo on both receivers must produce identical placement tint,
    // including at a road shoulder where both passes contribute.
    for (style, alpha) in [(2., 255), (-2., 128)] {
        let (road, ground) = render_named_road_pixel(
            [255, 255, 255, alpha], 1., RoadReceiverPass::Placement(style),
        );
        assert_road_pixel(road, ground[..3].try_into().unwrap());
        let (green, red) = (road[1], road[2]);
        assert!(if style > 0. { green > red } else { red > green }, "{road:?}");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn transparent_authored_road_does_not_cut_a_hole_in_the_projected_shadow() {
    let (road, ground) =
        render_named_road_pixel([0, 0, 0, 0], 1.0, RoadReceiverPass::ProjectedShadow);
    assert_eq!(ground, [128, 128, 128, 255]);
    assert_eq!(road, ground);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn transparent_authored_road_receives_shroud_exactly_once() {
    let (road, ground) = render_named_road_pixel([0, 0, 0, 0], 1.0, RoadReceiverPass::Shroud);
    assert_eq!(ground, [132, 132, 132, 255]);
    assert_eq!(road, ground);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn explored_ground_and_road_share_a_lighter_midpoint() {
    let (road, ground) = render_named_road_pixel([0; 4], 1., RoadReceiverPass::ExploredRelief);
    // Surface detail adds fine relief to the white fixture. Allow two
    // quantization levels around the expected 185, but no double shading.
    for pixel in [road, ground] {
        assert!(pixel[..3].iter().all(|c| (183..=187).contains(c)), "{pixel:?}");
        assert_eq!(pixel[3], 255);
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn transparent_authored_road_and_unexplored_ground_keep_dim_relief() {
    let (road, ground) = render_named_road_pixel([0, 0, 0, 0], 1.0, RoadReceiverPass::Unexplored);
    for pixel in [ground, road] {
        assert!(pixel[..3].iter().all(|c| (5..=26).contains(c)), "{pixel:?}");
        assert!(pixel[0] > pixel[2], "expected cool BGRA shadow: {pixel:?}");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "terrain_blend_pixel_tests/snow.rs"]
mod snow;

#[cfg(not(target_arch = "wasm32"))]
#[path = "terrain_blend_pixel_tests/enhanced_relief.rs"]
mod enhanced_relief;

#[cfg(not(target_arch = "wasm32"))]
#[path = "terrain_blend_pixel_tests/rotor_turf.rs"]
mod rotor_turf;

#[cfg(not(target_arch = "wasm32"))]
#[path = "terrain_blend_pixel_tests/meadow_bench.rs"]
mod meadow_bench;

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn consecutive_road_textures_batch_with_identical_lit_and_shrouded_pixels() {
    use crate::fx_list::{DisplayLightPulse, DisplayLightScene};
    use game_engine::common::ini::ini_road::TerrainRoadCollection;

    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("road batch test requires a GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("road batch test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let directory = tempfile::tempdir().unwrap();
    let primary = directory.path().join("Primary.tga");
    let alias = directory.path().join("PrimaryAlias.tga");
    let other = directory.path().join("Other.tga");
    image::RgbaImage::from_fn(128, 512, |x, _| {
        image::Rgba(if x < 64 {
            [200, 30, 60, 160]
        } else {
            [20, 180, 90, 96]
        })
    })
    .save_with_format(&primary, image::ImageFormat::Tga)
    .unwrap();
    std::fs::copy(&primary, &alias).unwrap();
    image::RgbaImage::from_pixel(128, 512, image::Rgba([40, 60, 210, 160]))
        .save_with_format(&other, image::ImageFormat::Tga)
        .unwrap();

    let segments = [
        ("PrimaryFirst", [26.0, 0.0, 1.25], [40.0, 0.0, 1.25]),
        ("PrimarySecond", [31.7, 0.0, 0.2], [31.7, 0.0, 3.8]),
        ("Crossing", [29.0, 0.0, 0.75], [35.0, 0.0, 2.5]),
        ("PrimaryLast", [26.5, 0.0, 1.57], [39.5, 0.0, 1.57]),
        ("Invisible", [28.0, 0.0, 1.8], [37.0, 0.0, 1.8]),
    ];
    let roads = segments.map(|(name, start, end)| RuntimeRoadVisualSegment {
        start,
        end,
        width: 1.4,
        template_name: name.into(),
        width_in_texture: 1.0,
        road_type_id: 1,
        start_is_angled: false,
        start_is_join: false,
        end_is_angled: false,
        end_is_join: false,
        curve_radius: 0.0,
    });
    let terrain = [(
        TerrainSourceTileClass {
            first_tile: 0,
            num_tiles: 1,
            width: 1,
            name: "RoadGround".into(),
        },
        [255; 3],
    )];
    let mut visual = live_terrain_visual(
        &device,
        &queue,
        &terrain,
        HeightMap::new(64, 64, 0.0, 1.0),
        0.5,
    );
    visual.create_road_pipeline(&device).unwrap();
    visual.create_shroud_overlay_pipelines(&device).unwrap();
    visual.set_runtime_map_road_segments(&roads, &[]).unwrap();
    let mut invisible = None;
    visual
        .road_system
        .for_each_visible_overlay_source(|road, _| {
            if road.name == "Invisible" {
                invisible = Some(road.id);
            }
        });
    visual
        .road_system
        .get_road_mut(invisible.unwrap())
        .unwrap()
        .visible = false;

    let mut scene = DisplayLightScene::default();
    assert!(scene.create_pulse(DisplayLightPulse {
        pos: [32.0, 1.5, 4.0],
        color: [0.35, 0.0, 0.0],
        inner_radius: 20.0,
        outer_radius: 30.0,
        increase_frames: 0,
        decay_frames: 0,
    }));
    let transform = Mat4::from_cols_array_2d(&[
        [0.5, 0.0, 0.0, 0.0],
        [0.0, 0.0, -0.02, 0.0],
        [0.0, 2.0, 0.0, 0.0],
        [-16.0, -3.0, 0.5, 1.0],
    ]);
    let mut render = |split: bool| {
        let mut definitions = TerrainRoadCollection::new();
        let second = if split { &alias } else { &primary };
        for ((name, _, _), path) in segments
            .iter()
            .zip([&primary, second, &other, &primary, &other])
        {
            definitions.new_road(AsciiString::from(*name)).texture =
                AsciiString::from(path.to_str().unwrap());
        }
        visual.admit_road_presentation(definitions.presentation());
        visual.clear_shroud_overlay();
        let capture = |visual: &mut TerrainVisualImpl, frame| {
            visual
                .update_native(
                    TerrainVisualMotion {
                        sky: Default::default(),
                        bolt: [0.; 4],
                        frame,
                        paused: false,
                        gravity: 0.0,
                        breeze: Default::default(),
                    },
                    None,
                )
                .unwrap();
            render_live_terrain_visual_with_transform(&device, &queue, visual, transform)
        };
        visual.admit_dynamic_lights(&[]);
        let unlit = capture(&mut visual, 0);
        let draw_buffers: Vec<_> = visual
            .road_meshes
            .iter()
            .map(|mesh| (mesh.draw.vertex_buffer.clone(), mesh.draw.index_buffer.clone()))
            .collect();
        visual.admit_dynamic_lights(scene.lights());
        let lit = capture(&mut visual, 1);
        assert_eq!(visual.road_meshes.len(), draw_buffers.len());
        assert!(visual.road_meshes.iter().zip(&draw_buffers)
            .any(|(mesh, buffers)| mesh.draw.vertex_buffer != buffers.0));
        for (mesh, buffers) in visual.road_meshes.iter().zip(&draw_buffers) {
            assert_eq!(mesh.draw.index_buffer, buffers.1);
        }

        visual.admit_dynamic_lights(&[]);
        let restored = capture(&mut visual, 2);
        assert_eq!(unlit, restored);
        visual.admit_dynamic_lights(scene.lights());
        visual.set_shroud_overlay_r8(64, 64, 1.0, [0.0; 2], &[132; 64 * 64]);
        let shrouded = capture(&mut visual, 3);
        let materials = visual
            .road_meshes
            .iter()
            .map(|mesh| mesh.draw.texture_name.clone())
            .collect::<Vec<_>>();
        assert!(visual.road_texture_bind_group.is_some());
        assert!(materials.iter().all(|name| visual
            .road_named_bind_groups
            .contains_key(&name.to_ascii_lowercase())));
        let indices: u32 = visual.road_meshes.iter().map(|mesh| mesh.draw.index_count).sum();
        ([unlit, lit, shrouded], materials, indices)
    };
    let (split_pixels, split_materials, split_indices) = render(true);
    let (batch_pixels, batch_materials, batch_indices) = render(false);
    let pixel = 3 * 256 + 14 * 4;
    let crossing = pixel..pixel + 4;
    assert_ne!(
        split_pixels[0][crossing.clone()],
        split_pixels[1][crossing.clone()],
        "active light must change the crossing"
    );
    assert_ne!(
        split_pixels[1][crossing.clone()],
        split_pixels[2][crossing],
        "projected shroud must change the crossing"
    );
    assert_eq!(batch_indices, split_indices);
    for (expected, actual) in split_pixels.iter().zip(batch_pixels.iter()) {
        assert!(
            expected == actual,
            "road batches must leave the captured pixels unchanged"
        );
    }
    assert_eq!(
        split_materials.len(),
        4,
        "one draw per distinct consecutive material"
    );
    assert_eq!(
        batch_materials,
        [&primary, &other, &primary].map(|path| path.to_str().unwrap().to_owned())
    );

    let late_texture = directory.path().join("Late.tga");
    let name = late_texture.to_str().unwrap();
    let mut definitions = TerrainRoadCollection::new();
    definitions.new_road(AsciiString::from(segments[0].0)).texture = AsciiString::from(name);
    visual.admit_road_presentation(definitions.presentation());
    visual.update_road_meshes().unwrap();
    assert_eq!(visual.pending_road_textures, [name]);

    let index_buffer = visual.road_meshes[0].draw.index_buffer.clone();
    std::fs::copy(&primary, &late_texture).unwrap();
    visual.admit_dynamic_lights(&[]);
    visual.update_road_meshes().unwrap();
    assert!(visual.pending_road_textures.is_empty());
    assert!(visual.road_named_bind_groups.contains_key(&name.to_ascii_lowercase()));
    assert_eq!(visual.road_meshes[0].draw.index_buffer, index_buffer);
}

#[cfg(not(target_arch = "wasm32"))]
fn terrain_pixel_device() -> (Arc<wgpu::Device>, Arc<wgpu::Queue>) {
    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower, compatible_surface: None,
        force_fallback_adapter: false, apply_limit_buckets: false,
    })).expect("terrain pixel test requires a GPU adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("terrain pixel test"), required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(), ..Default::default()
    })).expect("terrain pixel test requires a GPU device");
    (Arc::new(device), Arc::new(queue))
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn projected_unit_shadow_uses_source_v_axis_and_offsets_in_native_pixels() {
    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("projected shadow test requires a GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("projected shadow test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let classes = [(
        TerrainSourceTileClass {
            first_tile: 0,
            num_tiles: 1,
            width: 1,
            name: "ShadowReceiver".to_owned(),
        },
        [200; 3],
    )];
    let mut visual = live_terrain_visual(
        &device,
        &queue,
        &classes,
        HeightMap::new(64, 64, 255.0, 1.0),
        1.0,
    );
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_fn(64, 64, |x, y| {
        let gray = match (x, y) {
            (4..=59, 8..=23) => 64,
            (4..=59, 40..=55) => 160,
            _ => 255,
        };
        image::Rgba([gray, gray, gray, 255])
    })
    .write_to(&mut encoded, image::ImageFormat::Tga)
    .unwrap();
    let caster = ProjectedUnitShadow {
        opacity: 1.0,
        contact_only: false,
        infantry_height: None,
        joints: None,
        object_id: 7,
        module_index: None,
        transform: Mat4::from_translation(Vec3::new(14.0, 0.0, 18.0)),
        size: Vec2::new(16.0, 12.0),
        offset: Vec2::new(4.0, 2.0),
        layer_height: None,
        texture_name: "AxisWitness".to_owned(),
    };
    assert_eq!(
        visual.admit_projected_unit_shadows(vec![caster], |path| {
            (path == "Art/Textures/axiswitness.tga").then(|| encoded.get_ref().clone())
        }),
        HashSet::from([7])
    );
    visual
        .update_native(
            TerrainVisualMotion {
                sky: Default::default(),
                bolt: [0.; 4],
                frame: 0,
                paused: false,
                gravity: 0.0,
                breeze: Default::default(),
            },
            None,
        )
        .unwrap();
    // 32x8 top-down target covers X=[0,32] and Z=[8,24], with Z=23
    // at the first pixel row. The original midpoint is (18,16).
    let transform = Mat4::from_cols_array_2d(&[
        [0.0625, 0.0, 0.0, 0.0],
        [0.0, 0.0, -0.02, 0.0],
        [0.0, 0.125, 0.0, 0.0],
        [-1.0, -2.0, 0.5, 1.0],
    ]);
    let pixels = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    let gray = |column: usize, row: usize| pixels[row * 256 + column * 4];
    assert!((49..=51).contains(&gray(13, 5)), "Z=13 samples V=0.25");
    assert!((124..=126).contains(&gray(13, 2)), "Z=19 samples V=0.75");
    assert!((49..=51).contains(&gray(22, 5)), "the X offset shifts the footprint right");
    assert_eq!(gray(7, 5), 200, "terrain outside the shifted footprint");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn footprints_outlive_the_visible_pose_without_recording_hidden_steps() {
    crate::test_support::ensure_ambient_host();
    let adapter = pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let classes = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "Snow".into(),
    }, [200; 3])];
    let mut visual = live_terrain_visual(
        &device, &queue, &classes, HeightMap::new(64, 64, 255., 1.), 1.,
    );
    visual.hold_still(false);
    let view = Mat4::from_cols_array_2d(&[
        [0.125, 0., 0., 0.], [0., 0., -0.02, 0.], [0., 2., 0., 0.], [-3.8125, -3., 0.5, 1.],
    ]);
    let draw = |v: &mut TerrainVisualImpl| {
        v.update_projected_unit_shadow_meshes();
        render_live_terrain_visual_with_transform(&device, &queue, v, view)
    };
    let pose = |v: &mut TerrainVisualImpl, x: f32| {
        let foot = Vec3::new(x, 0., 1.5);
        let caster = ProjectedUnitShadow {
            opacity: 1.0,
            contact_only: false,
            infantry_height: None,
            joints: None, object_id: 42, module_index: None,
            transform: Mat4::from_translation(foot), size: Vec2::splat(14.),
            offset: Vec2::ZERO, layer_height: None, texture_name: "ShadowI".into(),
        };
        v.admit_projected_unit_shadows(vec![caster], |_| None);
        // Exercise pose routing without requiring a retail texture for this test.
        v.projected_shadow_gpu.as_mut().unwrap().infantry_masks.insert("shadowi".into());
        v.resolve_posed_shadow_casters(|s, _| {
            Some((s.transform, s.size, Some([foot, foot + Vec3::Y, foot + 3. * Vec3::Y, foot + 6. * Vec3::Y])))
        });
        v.update_projected_unit_shadow_meshes();
    };
    let hide = |v: &mut TerrainVisualImpl| {
        v.admit_projected_unit_shadows(Vec::new(), |_| unreachable!());
    };
    let bare = draw(&mut visual);
    pose(&mut visual, 28.);
    visual.time += 0.1;
    pose(&mut visual, 30.5);
    hide(&mut visual);
    let printed = draw(&mut visual);
    assert!(printed.iter().zip(&bare).any(|(&v, &b)| v.saturating_add(5) < b),
        "losing the last caster erased its grounded footprint");
    assert_eq!(visual.update_projected_unit_shadow_meshes(), 0);
    visual.time += 0.1;
    pose(&mut visual, 34.);
    hide(&mut visual);
    assert_eq!(draw(&mut visual), printed, "bridged an unobserved gap");
    visual.time += 3.;
    let darkness = |image: &[u8]| image.iter().zip(&bare)
        .map(|(&v, &b)| u32::from(b.saturating_sub(v))).sum::<u32>();
    let fading = darkness(&draw(&mut visual));
    assert!(fading > 0 && fading < darkness(&printed));
    visual.time += 2.;
    assert_eq!(draw(&mut visual), bare);
    pose(&mut visual, 28.);
    visual.time += 0.1;
    pose(&mut visual, 30.5);
    hide(&mut visual);
    assert!(darkness(&draw(&mut visual)) > 0);
    visual.clear_surface_inputs();
    assert_eq!(draw(&mut visual), bare);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn road_light_updates_reuse_scorch_buffers_until_their_inputs_change() {
    use crate::fx_list::{DisplayLightPulse, DisplayLightScene};

    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("scorch buffer test requires a GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("scorch buffer test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let mut visual = live_terrain_visual(
        &device,
        &queue,
        &[],
        HeightMap::new(64, 64, 0.0, 10.0),
        1.0,
    );
    visual.create_road_pipeline(&device).unwrap();
    assert!(visual.add_scorch([142.0, 152.0, 0.0], 18.0, 0));
    visual.update_road_meshes().unwrap();
    assert!(!visual.scorches_need_gpu_rebuild());
    let vertex_buffer = visual.scorch_meshes[0].vertex_buffer.clone();
    let index_buffer = visual.scorch_meshes[0].index_buffer.clone();

    let mut scene = DisplayLightScene::default();
    assert!(scene.create_pulse(DisplayLightPulse {
        pos: [142.0, 152.0, 0.0],
        color: [1.0, 0.0, 0.0],
        inner_radius: 10.0,
        outer_radius: 80.0,
        increase_frames: 0,
        decay_frames: 0,
    }));
    visual.admit_dynamic_lights(scene.lights());
    assert!(!visual.overlay_gpu_meshes_dirty);
    visual.update_road_meshes().unwrap();
    // A separate geometry rebuild also reuses the independent scorch meshes.
    visual.overlay_gpu_meshes_dirty = true;
    visual.update_road_meshes().unwrap();
    assert_eq!(visual.scorch_meshes[0].vertex_buffer, vertex_buffer);
    assert_eq!(visual.scorch_meshes[0].index_buffer, index_buffer);

    assert!(visual.add_scorch([182.0, 152.0, 0.0], 18.0, 1));
    assert!(visual.scorches_need_gpu_rebuild());
    visual.update_scorch_meshes(&device);
    let added_buffer = visual.scorch_meshes[0].vertex_buffer.clone();
    assert_ne!(added_buffer, vertex_buffer);

    visual.apply_accepted_height(14, 15, 50);
    assert!(visual.scorches_need_gpu_rebuild());
    visual.update_scorch_meshes(&device);
    let reshaped_buffer = visual.scorch_meshes[0].vertex_buffer.clone();
    assert_ne!(reshaped_buffer, added_buffer);
    assert!(!visual.scorches_need_gpu_rebuild());

    visual
        .load_heightmap_from_data(HeightMap::new(64, 64, 30.0, 10.0), None, None)
        .unwrap();
    assert!(visual.scorches_need_gpu_rebuild());
    visual.update_scorch_meshes(&device);
    assert_ne!(visual.scorch_meshes[0].vertex_buffer, reshaped_buffer);
}
