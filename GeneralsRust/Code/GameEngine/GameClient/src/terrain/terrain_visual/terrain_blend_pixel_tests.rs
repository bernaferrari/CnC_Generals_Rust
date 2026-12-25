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
#[path = "terrain_blend_pixel_tests/snow.rs"]
mod snow;

#[cfg(not(target_arch = "wasm32"))]
#[path = "terrain_blend_pixel_tests/enhanced_relief.rs"]
mod enhanced_relief;

#[cfg(not(target_arch = "wasm32"))]
#[path = "terrain_blend_pixel_tests/rotor_turf.rs"]
mod rotor_turf;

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
    visual.admit_projected_unit_shadows(Vec::new(), |_| None);
    visual.update_projected_unit_shadow_meshes();
    let bare = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    // The authored shadow multiplies a textured, lit receiver. Isolate its
    // attenuation from ground color and the narrow filter at the band edges.
    let transmission = |column: usize, row: usize| {
        let i = row * 256 + column * 4;
        assert!(bare[i] > 0);
        f32::from(pixels[i]) / f32::from(bare[i])
    };
    for (x, y, expected) in [(13, 5, 64.), (13, 2, 160.), (22, 5, 64.)] {
        let t = transmission(x, y);
        assert!((t - expected / 255.).abs() < 0.08, "({x},{y}) transmission {t}");
    }
    assert_eq!(transmission(7, 5), 1., "terrain outside the shifted footprint");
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
    // A retained step can hide a live owner without removing the descriptor.
    // It must leave neither a new mark nor a trail across the unseen path.
    pose(&mut visual, 28.);
    visual.time += 0.1;
    visual.resolve_posed_shadow_casters(|s, _| {
        s.opacity = 0.;
        let delta = 2.5 * Vec3::X;
        Some((Mat4::from_translation(delta) * s.transform, s.size,
            s.joints.map(|j| j.map(|p| p + delta))))
    });
    assert_eq!(draw(&mut visual), bare, "hidden caster left a footprint");
    assert!(visual.projected_shadow_gpu.as_ref().unwrap().footprints.walkers.is_empty());
    visual.time += 0.1;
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
