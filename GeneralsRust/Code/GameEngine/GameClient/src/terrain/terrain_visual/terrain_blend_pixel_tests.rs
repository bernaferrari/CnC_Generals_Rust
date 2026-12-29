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
        ("PavementAlphaBase", [0, 0, 255]),
        ("PavementAlphaPrimary", [0, 255, 0]),
        ("PavementAlphaThird", [255, 0, 0]),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (name, rgb))| (TerrainSourceTileClass {
        first_tile: index as i32, num_tiles: 1, width: 1, name: name.into(),
    }, rgb))
    .collect();

    // One isolated cell keeps neighbouring cells out of all four corner
    // votes. Use paving so green ink does not grow a second layer of turf.
    let mut map = HeightMap::new(2, 2, 0.0, 1.0);
    let mut primary = BlendTileInfo::new();
    primary.blend_ndx = 4;
    primary.vert = 1;
    let mut extra = BlendTileInfo::new();
    extra.blend_ndx = 8;
    extra.horiz = 1;
    map.blended_tiles = vec![BlendTileInfo::new(), primary, extra];
    map.blend_tile_ndxes[0] = 1;
    map.extra_blend_tile_ndxes[0] = 2;
    let transform = Mat4::from_cols_array_2d(&[
        [2.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0],
        [0.0, 2.0, 0.0, 0.0], [-1.0, -1.0, 0.5, 1.0],
    ]);

    check_enhanced_blend_light(&device, &queue, &classes, map.clone(), transform);
    let mut opaque = live_terrain_visual(&device, &queue, &classes, map.clone(), 1.0);
    let mut transparent = live_terrain_visual(&device, &queue, &classes, map.clone(), 1.0);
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
    // The switch is consumed at map admission, before the GPU quilt is built.
    transparent.set_use_3way_terrain_blends(0);
    transparent.load_heightmap_from_data(map.clone(), None, None).unwrap();
    let disabled = render_live_terrain_visual_with_transform(
        &device, &queue, &mut transparent, transform,
    );

    // Author the same corners a second way: red as the primary horizontal
    // blend, then green on the upper left only. Both must produce the exact
    // same pixels through the live material border and lighting passes.
    let mut equivalent = map.clone();
    equivalent.blend_tile_ndxes[0] = 2;
    equivalent.extra_blend_tile_ndxes[0] = 1;
    equivalent.blended_tiles[1].vert = 0;
    equivalent.blended_tiles[1].left_diagonal = 1;
    opaque.load_heightmap_from_data(equivalent, None, None).unwrap();
    let primary_red = render_live_terrain_visual_with_transform(
        &device, &queue, &mut opaque, transform,
    );
    for row in 0..8 {
        for column in 0..32 {
            let start = row * 256 + column * 4;
            let pixel = start..start + 4;
            let solid = &enabled_opaque[pixel.clone()];
            assert_eq!(&primary_red[pixel.clone()], solid, "corner roles at ({column}, {row})");
            assert_eq!(&enabled_transparent[pixel], solid, "stored alpha at ({column}, {row})");
            assert_eq!(disabled[start + 2], 0, "red without the third layer at ({column}, {row})");
        }
    }

    // Verify the authored linear ramp before the shader shapes its edge.
    // Read the actual corner words supplied to the fragment shader.
    let words = weave_quilt(&GroundLayout::capture(&map, &metadata, &opaque.sources.source_surfaces));
    let corners = &words[4 + 2 * QUILT_MATERIALS..];
    assert_eq!(corners.iter().map(|w| w & 63).collect::<Vec<_>>(), [0, 2, 1, 2]);
    assert!(corners.iter().all(|w| (w >> 16) & 255 == 0));
    let red = |i: usize| f32::from((corners[i] & 63) == 2);
    for (column, expected_red) in [(8, 68u8), (24, 195u8)] {
        let x = (column as f32 + 0.5) / 32.;
        let ramp = 255. * (red(0) * (1. - x) + red(1) * x);
        assert_eq!(ramp.round() as u8, expected_red, "authored ramp at column {column}");
    }
    let [left, blend, right] = [0usize, 8, 24].map(|x| enabled_opaque[4 * 256 + x * 4 + 2]);
    assert!(left < 32 && left < blend && blend < right && right > 190,
        "lit red coverage across the border: {left}, {blend}, {right}");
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
    // Blend admission is map scoped, so compare two separately installed maps.
    let white: Vec<_> = classes.iter().map(|(c, _)| (c.clone(), [255; 3])).collect();
    let mut bank = live_terrain_visual(device, queue, &white, map.clone(), 0.12);
    let mut peer = live_terrain_visual(device, queue, &white, map.clone(), 0.12);
    peer.set_use_3way_terrain_blends(0);
    peer.load_heightmap_from_data(map, None, None).unwrap();
    bank.hold_still(true);
    peer.hold_still(true);
    // The two-way control has a vertical material transition through row
    // four. Its intentional contact shadow disappears when the third layer
    // covers it. Compare both interiors at the same column on the red bank.
    let rows = [1usize, 6];
    let sample = |v: &mut TerrainVisualImpl| {
        let image = render_live_terrain_visual_with_transform(device, queue, v, transform);
        rows.map(|row| image[row * 256 + 28 * 4 + 2])
    };
    let dark = sample(&mut bank);
    let dark_base = sample(&mut peer);
    for (i, row) in rows.into_iter().enumerate() {
        assert!(dark[i].abs_diff(dark_base[i]) <= 3,
            "ambient at (28, {row}): third layer {}, base {}", dark[i], dark_base[i]);
    }
    let mut fx = crate::fx_list::FxClientState::default();
    assert!(fx.create_display_light_pulse(crate::fx_list::DisplayLightPulse {
        pos: [0.5, 0.5, 10.],
        // Keep the graded response above 50 levels and below saturation.
        color: [0.30, 0., 0.],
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
    assert_eq!(sample(&mut bank), blended, "distant lights displaced the local pulse at rows {rows:?}");

    peer.admit_dynamic_lights(fx.scene.lights());
    let base = sample(&mut peer);
    for (i, row) in rows.into_iter().enumerate() {
        assert!(base[i].saturating_sub(dark_base[i]) > 50 && base[i] < 255,
            "base pulse at (28, {row}): lit {}, ambient {}", base[i], dark_base[i]);
        assert!(blended[i].saturating_sub(dark[i]) > 50 && blended[i] < 255,
            "third layer pulse at (28, {row}): lit {}, ambient {}", blended[i], dark[i]);
        assert!(blended[i].abs_diff(base[i]) <= 3,
            "lit seam at (28, {row}): third layer {}, base {}, ambient {} / {}",
            blended[i], base[i], dark[i], dark_base[i]);
    }
    bank.admit_dynamic_lights(&[]);
    assert_eq!(sample(&mut bank), dark, "pulse persisted after removal at rows {rows:?}");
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
    visual.gpu.device = Some(Arc::clone(device));
    visual.gpu.queue = Some(Arc::clone(queue));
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
    visual.sources.chunk_manager.update_with_dynamic_lights(&visual.lighting.dynamic_lights).unwrap();
    visual.update_chunk_meshes().unwrap();
    let (fog_color, fog) = visual.terrain_fog_uniforms();
    let uniforms = TerrainUniforms {
        pulses: visual.surface_pulses(Vec3::ZERO), wakes: visual.water_fx.surface_wakes, coastal_rocks: visual.reef_waterlines(), wash: visual.water_fx.surface_history.samples, sink_rings: Default::default(),
        water_bursts: Default::default(),
        foliage_wind,
        sun_meadow: visual.sun_meadow(),
        view_proj: transform.to_cols_array_2d(), view_matrix: Mat4::IDENTITY.to_cols_array_2d(),
        projection_matrix: Mat4::IDENTITY.to_cols_array_2d(), camera_position: [0.0, 0.0, 0.0, visual.terrain_detail_mode()],
        time: visual.clock.time,
        grid_center_step: visual.placement.build_grid[..3].try_into().unwrap(),
        grid_footprint: visual.placement.build_grid[4..8].try_into().unwrap(),
        grid_tiles: visual.placement.grid_tiles,
        grid_row: visual.placement.grid_row,
        fog_color,
        fog_range: [fog[0], fog[1], visual.placement.build_grid[3], visual.placement.build_grid[8]],
    };
    let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("live terrain test camera"), contents: bytemuck::bytes_of(&uniforms),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    visual.gpu.terrain_camera_bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("live terrain test camera binding"),
        layout: visual.gpu.terrain_camera_bind_group_layout.as_ref().unwrap(),
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
    }));
    // Match the camera retained by the live upload for CPU chunk culling.
    visual.gpu.terrain_uniforms_uploaded = Some(uniforms);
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
fn ground_resources_never_cross_device_owners() {
    let (device, queue) = terrain_pixel_device();
    let (peer, peer_queue) = terrain_pixel_device();
    let sources = || GroundMaterialSources { texels: 64, pictures: vec![None] };
    let layout = || GroundLayout::capture(&HeightMap::new(3, 3, 0., 1.), &[], &[]);
    let (first, reused) = sources().prepare(&device, &queue, layout(), None);
    assert!(!reused.materials && !reused.corners);
    let (same, reused) = sources().prepare(&Arc::clone(&device), &queue, layout(), Some(first));
    assert!(reused.materials && reused.corners);
    let (other, reused) = sources().prepare(&peer, &peer_queue, layout(), Some(same));
    assert!(!reused.materials && !reused.corners);
    assert!(Arc::ptr_eq(&peer, &other.device));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native wgpu device for offscreen readback"]
fn replacing_a_map_refreshes_geometry_and_materials_with_the_same_chunk_ids() {
    let (device, queue) = terrain_pixel_device();
    let classes = [
        (TerrainSourceTileClass { first_tile: 0, num_tiles: 1, width: 1, name: "PavementBlue".into() }, [0, 0, 255]),
        (TerrainSourceTileClass { first_tile: 1, num_tiles: 1, width: 1, name: "PavementRed".into() }, [255, 0, 0]),
    ];
    let mut map = HeightMap::new(2, 2, 1., 1.);
    let mut visual = live_terrain_visual(&device, &queue, &classes, map.clone(), 1.);
    // Only the selected unit-height slice lies inside the clip volume.
    let sample = |visual: &mut TerrainVisualImpl, height: f32| {
        let transform = Mat4::from_cols_array_2d(&[
            [2., 0., 0., 0.], [0., 0., 1., 0.],
            [0., 2., 0., 0.], [-1., -1., 0.5 - height, 1.],
        ]);
        let image = render_live_terrain_visual_with_transform(&device, &queue, visual, transform);
        let center = 4 * 256 + 16 * 4;
        <[u8; 4]>::try_from(&image[center..center + 4]).unwrap()
    };
    assert!(matches!(sample(&mut visual, 0.), [190..=255, 0, 0, 255]));
    map.heights.fill(1.);
    map.tile_ndxes.fill(4);
    let original = visual.ground.ground_resources.as_ref().unwrap().view.clone();
    let original_corners = visual.ground.ground_resources.as_ref().unwrap().corners.clone();
    visual.load_heightmap_from_data(map.clone(), None, None).unwrap();
    let raised = sample(&mut visual, 1.);
    assert!(matches!(raised, [0, 0, 190..=255, 255]), "replacement surface {raised:?}");
    assert_eq!(sample(&mut visual, 0.), [0, 0, 0, 255]);
    assert_eq!(visual.ground.ground_resources.as_ref().unwrap().view, original);
    assert_ne!(visual.ground.ground_resources.as_ref().unwrap().corners, original_corners);

    // A newly admitted map has separate decoded images, geometry and corners.
    // Only identical ordered pixels can keep the old GPU texture.
    map.tile_ndxes.fill(0);
    let mut restored = live_terrain_visual(&device, &queue, &classes, map.clone(), 1.);
    restored.inherit_ground_resources(&mut visual);
    assert!(matches!(sample(&mut restored, 1.), [190..=255, 0, 0, 255]));
    assert_eq!(restored.ground.ground_resources.as_ref().unwrap().view, original);

    let restored_corners = restored.ground.ground_resources.as_ref().unwrap().corners.clone();
    let mut changed = classes;
    changed[0].1 = [0, 255, 0];
    let mut replacement = live_terrain_visual(&device, &queue, &changed, map, 1.);
    replacement.inherit_ground_resources(&mut restored);
    assert!(matches!(sample(&mut replacement, 1.), [0, 190..=255, 0, 255]));
    assert_ne!(replacement.ground.ground_resources.as_ref().unwrap().view, original);
    assert_eq!(replacement.ground.ground_resources.as_ref().unwrap().corners, restored_corners);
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
        // Paving preserves the source phase. Soil deliberately drifts.
        name: "PavementSeamQuarters".into(),
    };
    let mut map = HeightMap::new(35, 4, 0.0, 1.0);
    // With a one-cell border, source cells 31 and 32 lie at world x=30
    // and 31, the left and right quarters of one two-cell paving tile.
    map.border_size = 1;
    map.tile_ndxes[35 + 32] = 1;
    let mut visual = live_terrain_visual(&device, &queue, &[(class.clone(), [255; 3])], map, 0.6);
    let mode = TerrainSamplerMode::current();
    visual.gpu.terrain_sampler_mode = Some(mode);
    visual.gpu.terrain_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
        lod_min_clamp: 0.,
        lod_max_clamp: 0.,
        ..mode.to_descriptor()
    }));
    // One source texel per pixel. Center the probes between the two
    // equal-colour texels of each stripe, away from the cubic fringe.
    let transform = Mat4::from_cols_array_2d(&[
        [2.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0],
        [0.0, 8.0, 0.0, 0.0], [-62.03125, -4.0, 0.5, 1.0],
    ]);
    // Expose a white reference at the exact same pixels. Dividing by
    // its non-clipped channels removes the lighting and pavement grain.
    let white = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    assert_eq!(
        visual.load_source_tiles_from_texture_classes_with_reader(&[class], |_| {
            let mut tga = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 0, 64, 0, 24, 0];
            for _ in 0..64 {
                for x in 0..64 {
                    let bgr = match x {
                        20..=21 => [0, 0, 255],
                        43..=44 => [0, 255, 0],
                        _ => [255, 0, 0],
                    };
                    tga.extend_from_slice(&bgr);
                }
            }
            Some(tga)
        }).unwrap(),
        1,
    );

    let pixels = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    for (column, expected) in [(4, [0, 0, 255]), (8, [255, 0, 0]), (27, [0, 255, 0])] {
        let start = 4 * 256 + column * 4;
        let bgr = [0, 1, 2].map(|channel| {
            let reference = white[start + channel];
            assert!((100..245).contains(&reference), "unlit or clipped probe at {column}");
            (255. * f32::from(pixels[start + channel]) / f32::from(reference)).round() as u8
        });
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
    // Keep the dry receiver exactly blue. Range fog covers the ground
    // before shorelines draw, so any red contamination remains visible.
    visual.set_lighting(None, None, None, Some([0., 0., 1.]), Some((0., 1.)));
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
    visual.water_gpu.water_texture_bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: visual.water_gpu.water_texture_bind_group_layout.as_ref().unwrap(),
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
    assert!(visual.overlays.overlay.shoreline_tiles.is_empty());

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
    let actual: Vec<_> = visual.overlays.overlay.shoreline_tiles.iter().map(|tile| tile.packed_xy).collect();
    assert_eq!(actual, expected);
    assert!(visual.overlays.overlay.shoreline_tiles.iter().all(|tile| tile.t == [0.25; 4]));
    let partial = capture(&mut visual);
    assert_eq!(&partial[dry_pixel..dry_pixel + 3], &base[dry_pixel..dry_pixel + 3]);

    visual.set_map_water_areas(Vec::new());
    assert!(visual.overlays.overlay.shoreline_tiles.is_empty());
    assert!(visual.water.shoreline_meshes.is_empty());
}

/// Read the same meshes with the shipped texture × diffuse pass. The
/// ungraded night light preserves white vertex diffuse. Neither rut detail
/// nor the warm daylight grade belongs in the raw atlas byte comparison.
#[cfg(not(target_arch = "wasm32"))]
fn render_authored_road(
    device: &Arc<wgpu::Device>,
    queue: &Arc<wgpu::Queue>,
    visual: &mut TerrainVisualImpl,
    transform: Mat4,
) -> Vec<u8> {
    let weathered = visual.roads.placement_road_pipelines.take().unwrap();
    let time = visual.water.water_rules.time_of_day;
    visual.water.water_rules.time_of_day = game_engine::common::global_data::TimeOfDay::Night as u8;
    let pixels = render_live_terrain_visual_with_transform(device, queue, visual, transform);
    visual.water.water_rules.time_of_day = time;
    visual.roads.placement_road_pipelines = Some(weathered);
    pixels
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
    // The underlying terrain still writes depth, with a uniform white
    // background to distinguish an uncovered gap from either road pass.
    visual.set_lighting(None, None, None, Some([1.; 3]), Some((0., 1.)));
    let weathered = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    let with_miter = render_authored_road(&device, &queue, &mut visual, transform);

    let mut ids = Vec::new();
    visual.roads.road_system.for_each_visible_overlay_source(|_, road| ids.push(road.id));
    for id in ids {
        visual.roads.road_system.get_segment_mut(id).unwrap().properties.w3d_miters = [None; 2];
    }
    visual.overlays.overlay_gpu_meshes_dirty = true;
    visual.update_road_meshes().unwrap();
    let without_miter = render_live_terrain_visual_with_transform(
        &device, &queue, &mut visual, transform,
    );

    // This sample is outside both butt-ended strips and inside the
    // shared footprint at the miter's exterior side.
    let pixel = 4 * 256 + 11 * 4;
    assert_eq!(&without_miter[pixel..pixel + 4], &[255, 255, 255, 255]);
    let road = &weathered[pixel..pixel + 4];
    assert!(road[0] < road[1] && road[1] < road[2] && road[2] < 160 && road[3] == 255, "{road:?}");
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
    let road = &pixels[pixel..pixel + 4];
    assert!(road[0] < 80 && road[1] > 140 && road[2] < 80 && road[3] == 255, "{road:?}");
    let pixels = render_authored_road(&device, &queue, &mut visual, transform);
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
        let road = &pixels[pixel..pixel + 4];
        assert!(road[0] > 175 && road[1] > 130 && road[2] < 55 && road[3] == 255, "{road:?}");
        let pixels = render_authored_road(&device, &queue, &mut visual, transform);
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
        v.overlays.projected_shadow_gpu.as_mut().unwrap().infantry_masks.insert("shadowi".into());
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
    visual.clock.time += 0.1;
    visual.resolve_posed_shadow_casters(|s, _| {
        s.opacity = 0.;
        let delta = 2.5 * Vec3::X;
        Some((Mat4::from_translation(delta) * s.transform, s.size,
            s.joints.map(|j| j.map(|p| p + delta))))
    });
    assert_eq!(draw(&mut visual), bare, "hidden caster left a footprint");
    assert!(visual.overlays.projected_shadow_gpu.as_ref().unwrap().footprints.walkers.is_empty());
    visual.clock.time += 0.1;
    pose(&mut visual, 28.);
    visual.clock.time += 0.1;
    pose(&mut visual, 30.5);
    hide(&mut visual);
    let printed = draw(&mut visual);
    assert!(printed.iter().zip(&bare).any(|(&v, &b)| v.saturating_add(5) < b),
        "losing the last caster erased its grounded footprint");
    assert_eq!(visual.update_projected_unit_shadow_meshes(), 0);
    visual.clock.time += 0.1;
    pose(&mut visual, 34.);
    hide(&mut visual);
    assert_eq!(draw(&mut visual), printed, "bridged an unobserved gap");
    visual.clock.time += 3.;
    let darkness = |image: &[u8]| image.iter().zip(&bare)
        .map(|(&v, &b)| u32::from(b.saturating_sub(v))).sum::<u32>();
    let fading = darkness(&draw(&mut visual));
    assert!(fading > 0 && fading < darkness(&printed));
    visual.clock.time += 2.;
    assert_eq!(draw(&mut visual), bare);
    pose(&mut visual, 28.);
    visual.clock.time += 0.1;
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
    let vertex_buffer = visual.scorch.meshes[0].vertex_buffer.clone();
    let index_buffer = visual.scorch.meshes[0].index_buffer.clone();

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
    assert!(!visual.overlays.overlay_gpu_meshes_dirty);
    visual.update_road_meshes().unwrap();
    // A separate geometry rebuild also reuses the independent scorch meshes.
    visual.overlays.overlay_gpu_meshes_dirty = true;
    visual.update_road_meshes().unwrap();
    assert_eq!(visual.scorch.meshes[0].vertex_buffer, vertex_buffer);
    assert_eq!(visual.scorch.meshes[0].index_buffer, index_buffer);

    assert!(visual.add_scorch([182.0, 152.0, 0.0], 18.0, 1));
    assert!(visual.scorches_need_gpu_rebuild());
    visual.update_scorch_meshes(&device);
    let added_buffer = visual.scorch.meshes[0].vertex_buffer.clone();
    assert_ne!(added_buffer, vertex_buffer);

    visual.apply_accepted_height(14, 15, 50);
    assert!(visual.scorches_need_gpu_rebuild());
    visual.update_scorch_meshes(&device);
    let reshaped_buffer = visual.scorch.meshes[0].vertex_buffer.clone();
    assert_ne!(reshaped_buffer, added_buffer);
    assert!(!visual.scorches_need_gpu_rebuild());

    visual
        .load_heightmap_from_data(HeightMap::new(64, 64, 30.0, 10.0), None, None)
        .unwrap();
    assert!(visual.scorches_need_gpu_rebuild());
    visual.update_scorch_meshes(&device);
    assert_ne!(visual.scorch.meshes[0].vertex_buffer, reshaped_buffer);
}
