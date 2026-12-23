use super::*;

/// Exercises the actual extra-blend upload and WGPU record path over a
/// two-material base. The third material is a solid red authored overlay.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a serialized native GPU"]
fn three_way_blend_setting_changes_actual_terrain_pixels() {
    use crate::terrain::textures::BlendTileInfo;
    use wgpu::util::DeviceExt;
    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    })).expect("terrain blend pixel test requires a GPU adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("terrain blend pixel test"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    })).expect("terrain blend pixel test requires a GPU device");
    let device = Arc::new(device);

    fn render(device: &Arc<wgpu::Device>, queue: &wgpu::Queue, setting: i32) -> [u8; 4] {
        let mut map = HeightMap::new(3, 3, 0.0, 1.0);
        map.tile_ndxes[0] = 1;
        map.blend_tile_ndxes[0] = 1;
        map.extra_blend_tile_ndxes[0] = 2;
        let mut second = BlendTileInfo::new();
        second.blend_ndx = 2;
        second.horiz = 1;
        let mut third = BlendTileInfo::new();
        third.blend_ndx = 3;
        third.vert = 1;
        map.blended_tiles = vec![BlendTileInfo::new(), second, third];
        let mut visual = TerrainVisualImpl::new();
        visual.set_use_3way_terrain_blends(setting);
        visual.admit_static_lighting(crate::terrain::chunk::TerrainStaticLighting {
            lights: Vec::new(), ambient: [1.0; 3], scorch_diffuse: [1.0; 3],
        });
        visual.load_heightmap_from_data(map, None, None).unwrap();
        visual.create_terrain_pipeline(device).unwrap();
        visual.device = Some(Arc::clone(device));
        visual.upload_extra_blend_overlay();

        let extent = wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("terrain blend target"), size: extent, mip_level_count: 1,
            sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("terrain blend depth"), size: extent, mip_level_count: 1,
            sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: TERRAIN_PIPELINES_DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
        });
        let material_extent = wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 };
        let materials: Vec<_> = [[0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255]]
            .into_iter().map(|rgba| {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("authored terrain material"), size: material_extent,
                    mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                queue.write_texture(texture.as_image_copy(), &rgba, wgpu::TexelCopyBufferLayout {
                    offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1),
                }, material_extent);
                texture
            }).collect();
        let views: Vec<_> = materials.iter().map(|t| t.create_view(&Default::default())).collect();
        let sampler = device.create_sampler(&Default::default());
        let bind_materials = |overlay: bool| {
            let mut entries: Vec<_> = (0..MAX_TEXTURES_PER_CHUNK).map(|slot| wgpu::BindGroupEntry {
                binding: slot as u32,
                resource: wgpu::BindingResource::TextureView(&views[if overlay { 2 } else { slot.min(1) }]),
            }).collect();
            entries.push(wgpu::BindGroupEntry { binding: MAX_TEXTURES_PER_CHUNK as u32,
                resource: wgpu::BindingResource::Sampler(&sampler) });
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("terrain blend materials"),
                layout: visual.terrain_texture_bind_group_layout.as_ref().unwrap(), entries: &entries,
            })
        };
        let base_materials = bind_materials(false);
        let overlay_materials = bind_materials(true);
        visual.extra_blend_batches = vec![GpuTerrainBatch {
            indices: 0..visual.extra_blend_index_count,
            single_top: false,
            bind_group: overlay_materials,
        }];
        let transform = Mat4::from_cols_array_2d(&[
            [2.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0],
            [0.0, 2.0, 0.0, 0.0], [-1.0, -1.0, 0.5, 1.0],
        ]);
        let uniforms = TerrainUniforms {
            pulses: Default::default(), wakes: Default::default(), coastal_rocks: Default::default(), wash: Default::default(), sink_rings: Default::default(),
            water_bursts: Default::default(),
            foliage_wind: Default::default(),
            view_proj: transform.to_cols_array_2d(), view_matrix: Mat4::IDENTITY.to_cols_array_2d(),
            projection_matrix: Mat4::IDENTITY.to_cols_array_2d(), camera_position: [0.0; 4],
            time: 0.0, grid_center_step: [0.0; 3], grid_footprint: [0.0; 4], grid_tiles: [0; 16], grid_row: [0.; 4], fog_color: [0.0; 4], fog_range: [0.0; 4],
        };
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("terrain blend camera"), contents: bytemuck::bytes_of(&uniforms),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        visual.terrain_camera_bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terrain blend camera binding"),
            layout: visual.terrain_camera_bind_group_layout.as_ref().unwrap(),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        }));
        let vertex = |x: f32, z: f32| TerrainVertex::from_components(
            Vec3::new(x, 0.0, z), Vec3::Y, (x, z), [0, 1, 0, 0],
            [1.0 - x, x, 0.0, 0.0], [1.0; 4],
        );
        let vertices = [vertex(0.0, 0.0), vertex(1.0, 0.0), vertex(1.0, 1.0),
            vertex(0.0, 0.0), vertex(1.0, 1.0), vertex(0.0, 1.0)];
        let base = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("authored two-material base"), contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("terrain blend pixels"), size: 256 * 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let target_view = target.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("real terrain blend pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view, resolve_target: None, depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }), timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&visual.terrain_pipeline.as_ref().unwrap().wake);
            pass.set_bind_group(0, visual.terrain_camera_bind_group.as_ref().unwrap(), &[]);
            pass.set_bind_group(1, &base_materials, &[]);
            pass.set_bind_group(2, visual.ground_memory_binding().unwrap(), &[]);
            pass.set_vertex_buffer(0, base.slice(..));
            pass.draw(0..6, 0..1);
            visual.record_extra_blend_pass(&mut pass);
        }
        encoder.copy_texture_to_buffer(target.as_image_copy(), wgpu::TexelCopyBufferInfo {
            buffer: &readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(4) },
        }, extent);
        queue.submit([encoder.finish()]);
        let (done, completed) = std::sync::mpsc::channel();
        readback.slice(..).map_async(wgpu::MapMode::Read, move |result| { done.send(result).unwrap(); });
        device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(20)) }).unwrap();
        completed.recv_timeout(std::time::Duration::from_secs(1)).unwrap().unwrap();
        let mapped = readback.slice(..).get_mapped_range().unwrap();
        let pixel = mapped[256 + 2 * 4..256 + 2 * 4 + 4].try_into().unwrap();
        drop(mapped);
        readback.unmap();
        pixel
    }
    let off = render(&device, &queue, 0);
    let on = render(&device, &queue, 1);
    let debug = render(&device, &queue, 2);
    // BGRA: the base is a blue/green mix; only the overlay contributes red.
    assert_eq!(off[2], 0, "disabled world must retain the two-material base: {off:?}");
    assert!(off[0] > 20 && off[1] > 20, "base materials must both render: {off:?}");
    assert!(on[2] > 80, "enabled world must render the red third material: {on:?}");
    assert_eq!(on, debug, "nonzero debug mode must keep the extra pass");
}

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
    bank.set_surface_detail(true, true);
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
fn live_terrain_classes_blend_across_chunk_seam() {
    use crate::terrain::textures::BlendTileInfo;
    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower, compatible_surface: None,
        force_fallback_adapter: false, apply_limit_buckets: false,
    })).expect("live terrain pixel test requires a GPU adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("live terrain pixel test"), required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(), ..Default::default()
    })).expect("live terrain pixel test requires a GPU device");
    let classes: Vec<_> = [("LiveBlue", [0, 0, 255]), ("LiveGreen", [0, 255, 0]), ("LiveRed", [255, 0, 0])]
        .into_iter().enumerate().map(|(i, (name, color))| (TerrainSourceTileClass {
            first_tile: i as i32, num_tiles: 1, width: 1, name: name.to_string(),
        }, color)).collect();
    let mut map = HeightMap::new(35, 4, 0.0, 1.0);
    // The two seam-adjacent cells have the same authored blue/red blend;
    // the next cell selects green without blending.
    let mut blend = BlendTileInfo::new();
    blend.blend_ndx = 8;
    blend.horiz = 1;
    map.blended_tiles = vec![BlendTileInfo::new(), blend];
    for x in [31, 32] {
        map.blend_tile_ndxes[35 + x] = 1;
    }
    map.tile_ndxes[35 + 33] = 4;
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let mut visual = live_terrain_visual(&device, &queue, &classes, map, 1.0);
    let pixels = render_live_terrain_visual(&device, &queue, &mut visual);
    let pixel = |x: usize, y: usize| &pixels[y * 256 + x * 4..y * 256 + x * 4 + 4];
    let blue = pixel(4, 4);
    let left = pixel(12, 4);
    let right = pixel(20, 4);
    let green = pixel(28, 4);
    assert!(blue[0] > 100 && blue[1] < 20 && blue[2] < 20, "blue class: {blue:?}");
    assert!(green[1] > 100 && green[0] < 20 && green[2] < 20, "green class: {green:?}");
    for mixed in [left, right] {
        assert!(mixed[0] > 35 && mixed[2] > 35 && mixed[1] < 20, "blue/red blend: {mixed:?}");
    }
    for channel in 0..3 {
        assert!(left[channel].abs_diff(right[channel]) <= 8, "chunk seam: {left:?} vs {right:?}");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn live_terrain_more_than_sixteen_classes_preserve_both_blend_layers() {
    use crate::terrain::textures::BlendTileInfo;
    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower, compatible_surface: None,
        force_fallback_adapter: false, apply_limit_buckets: false,
    })).expect("terrain material pixel test requires a GPU adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("terrain material pixel test"), required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(), ..Default::default()
    })).expect("terrain material pixel test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let classes: Vec<_> = (0..18).map(|i| {
        let color = match i {
            0 => [255, 0, 0],
            1 => [0, 255, 0],
            17 => [0, 0, 255],
            _ => [20 + (i as u8 - 2) * 14, 60, 90],
        };
        (TerrainSourceTileClass {
            first_tile: i, num_tiles: 1, width: 1, name: format!("BatchClass{i:02}"),
        }, color)
    }).collect();
    let mut map = HeightMap::new(22, 4, 0.0, 1.0);
    for i in 0..18 {
        map.tile_ndxes[22 + i] = (i * 4) as i16;
    }
    let mut first = BlendTileInfo::new();
    first.blend_ndx = 17 * 4;
    first.horiz = 1;
    let mut third = BlendTileInfo::new();
    third.blend_ndx = 4;
    third.horiz = 1;
    map.blended_tiles = vec![BlendTileInfo::new(), first, third];
    map.blend_tile_ndxes[22 + 18] = 1;
    map.blend_tile_ndxes[22 + 19] = 1;
    map.extra_blend_tile_ndxes[22 + 19] = 2;
    let mut visual = live_terrain_visual(&device, &queue, &classes, map, 1.0);
    let transform = Mat4::from_cols_array_2d(&[
        [0.1, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0],
        [0.0, 2.0, 0.0, 0.0], [-1.0, -3.0, 0.5, 1.0],
    ]);
    visual.set_use_3way_terrain_blends(0);
    let off = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    visual.set_use_3way_terrain_blends(1);
    let on = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    // All eighteen classes must survive regrouping across texture banks.
    // Repeat with the general pipeline, reusing the same resident bindings.
    let groups = visual.terrain_material_bind_groups.len();
    assert!(visual.chunk_meshes.values().flat_map(|mesh| &mesh.batches)
        .filter(|batch| batch.single_top).count() >= classes.len());
    let _single = visual.single_top_pipelines.take().unwrap();
    let reference = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    assert_eq!(visual.terrain_material_bind_groups.len(), groups);
    assert_eq!(on, reference);
    let pixel = |pixels: &[u8], cell: usize| {
        let x = ((cell as f32 + 0.5) * 32.0 / 20.0) as usize;
        let start = 4 * 256 + x * 4;
        [pixels[start + 2], pixels[start + 1], pixels[start]]
    };
    for (i, (_, expected)) in classes.iter().enumerate() {
        let actual = pixel(&on, i);
        for channel in 0..3 {
            assert!(actual[channel].abs_diff(expected[channel]) <= 8,
                "class {i}: expected {expected:?}, got {actual:?}");
        }
    }
    let mixed = pixel(&off, 18);
    assert!(mixed[0] > 30 && mixed[2] > 30 && mixed[1] < 20,
        "first blend must mix red and the seventeenth class: {mixed:?}");
    let before = pixel(&off, 19);
    let after = pixel(&on, 19);
    assert!(after[1] > before[1] + 30,
        "third blend must add green: disabled {before:?}, enabled {after:?}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn three_way_blend_keeps_flat_terrain_directional_lighting() {
    use crate::terrain::chunk::TerrainStaticLighting;
    use crate::terrain::textures::BlendTileInfo;

    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("three-way blend test requires a GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("three-way blend test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);

    let classes = [
        ("LightingSnowA", [140, 160, 200]),
        ("LightingSnowB", [170, 170, 200]),
        ("LightingSnowC", [220, 180, 200]),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (name, color))| {
        (TerrainSourceTileClass {
            first_tile: i as i32,
            num_tiles: 1,
            width: 1,
            name: name.into(),
        }, color)
    })
    .collect::<Vec<_>>();
    let mut map = HeightMap::new(35, 4, 0.0, 1.0);
    // Authored left-long diagonal as used by the Lone Eagle extra blend at
    // source grid (212, 126). The camera fixture draws the equivalent cell
    // at (32, 1), on the real chunk seam.
    let mut primary = BlendTileInfo::new();
    primary.blend_ndx = 4;
    primary.left_diagonal = 1;
    primary.inverted = 1;
    primary.long_diagonal = 1;
    let mut extra = primary.clone();
    extra.blend_ndx = 8;
    map.blended_tiles = vec![BlendTileInfo::new(), primary, extra];
    map.blend_tile_ndxes[35 + 32] = 1;
    map.extra_blend_tile_ndxes[35 + 32] = 2;
    let lighting = TerrainStaticLighting {
        lights: vec![(-Vec3::Y, [0.5, 0.45, 0.4])],
        ambient: [0.2, 0.25, 0.3],
        scorch_diffuse: [1.0; 3],
    };
    let mut visual = live_terrain_visual(&device, &queue, &classes, map, 1.0);
    visual.admit_static_lighting(lighting);
    visual.set_use_3way_terrain_blends(0);
    let off = render_live_terrain_visual(&device, &queue, &mut visual);
    visual.set_use_3way_terrain_blends(1);
    let on = render_live_terrain_visual(&device, &queue, &mut visual);

    let pixel = 4 * 256 + 19 * 4;
    assert_eq!(off[pixel], 140, "the flat base receives the overhead light");
    assert_eq!(
        on[pixel], off[pixel],
        "every authored texture uses blue=200, so the blend must preserve lit blue"
    );
    assert!(on[pixel + 2] > off[pixel + 2] + 25, "the extra layer must draw");

    use crate::fx_list::{DisplayLightPulse, DisplayLightScene};
    let overlay = visual.extra_blend_draw_mesh.vertices.as_ptr();
    let mut scene = DisplayLightScene::default();
    assert!(scene.create_pulse(DisplayLightPulse {
        pos: [32.0, 1.5, 3.0],
        color: [0.4, 0.0, 0.0],
        inner_radius: 20.0,
        outer_radius: 30.0,
        increase_frames: 0,
        decay_frames: 0,
    }));
    visual.admit_dynamic_lights(scene.lights());
    let pulsing = render_live_terrain_visual(&device, &queue, &mut visual);
    assert_ne!(pulsing, on);
    assert_eq!(visual.extra_blend_draw_mesh.vertices.as_ptr(), overlay);

    visual.admit_dynamic_lights(&[]);
    let restored = render_live_terrain_visual(&device, &queue, &mut visual);
    assert_eq!(restored, on);
    assert_eq!(visual.extra_blend_draw_mesh.vertices.as_ptr(), overlay);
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
        visual.set_surface_detail(true, false);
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
            visual.set_surface_detail(true, false);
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
fn coastal_terrain_tracks_the_waterline_independently_of_rock_origins() {
    let (device, queue) = terrain_pixel_device();
    let classes = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "Bank".to_string(),
    }, [122, 121, 119])];
    let mut map = HeightMap::new(35, 4, 255., 1.);
    for y in 0..4 {
        for x in 0..35 {
            map.set_raw_height(x, y, x as u8);
        }
    }
    let mut bank = live_terrain_visual(&device, &queue, &classes, map, 1.);
    let draw = |v: &mut TerrainVisualImpl| render_live_terrain_visual(&device, &queue, v);
    let classic = draw(&mut bank);
    bank.set_surface_detail(true, true);
    let exposed = draw(&mut bank);
    let sea = |level| vec![TerrainWaterArea {
        points: vec![[0., level, 0.], [35., level, 0.], [35., level, 4.], [0., level, 4.]],
        is_river: false, river_start: 0,
    }];
    bank.set_map_water_areas(sea(31.));
    bank.admit_coastal_rocks([[32., 29., 2., 43.]]);
    let wet = draw(&mut bank);
    assert_ne!(wet, exposed);
    bank.admit_coastal_rocks([[32., 12., 2., 43.]]);
    assert_eq!(wet, draw(&mut bank), "model origin must not move the waterline");
    bank.set_map_water_areas(sea(15.));
    bank.admit_coastal_rocks([[32., 12., 2., 43.]]);
    assert_ne!(wet, draw(&mut bank), "lower sea must expose dry rock");
    bank.set_surface_detail(false, false);
    assert_eq!(classic, draw(&mut bank));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn receiving_terrain_owners_render_their_own_live_lights_and_restore_static_color() {
    use crate::fx_list::{DisplayLightPulse, FxClientState};
    let (device, queue) = terrain_pixel_device();
    let classes = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "LightWhite".to_string(),
    }, [255, 255, 255])];
    let make_visual = || live_terrain_visual(
        &device, &queue, &classes, HeightMap::new(35, 4, 0.0, 1.0), 0.1,
    );
    let mut a = make_visual();
    let mut b = make_visual();
    let sample = |pixels: Vec<u8>| -> [u8; 4] {
        pixels[4 * 256 + 16 * 4..4 * 256 + 16 * 4 + 4].try_into().unwrap()
    };
    let baseline = sample(render_live_terrain_visual(&device, &queue, &mut a));
    assert_eq!(baseline, sample(render_live_terrain_visual(&device, &queue, &mut b)));
    let original = render_live_terrain_visual(&device, &queue, &mut a);
    a.set_surface_detail(true, false);
    let day = render_live_terrain_visual(&device, &queue, &mut a);
    assert_ne!(original, day);
    let saved = a.water_rules();
    let mut night = saved;
    night.time_of_day = game_engine::common::global_data::TimeOfDay::Night as u8;
    a.admit_water_rules(night);
    let moon = render_live_terrain_visual(&device, &queue, &mut a);
    assert_ne!(day, moon);
    assert_eq!(sample(day)[3], sample(moon)[3]);
    a.set_surface_detail(false, false);
    assert_eq!(original, render_live_terrain_visual(&device, &queue, &mut a));
    a.admit_water_rules(saved);
    a.set_surface_detail(false, false);
    assert_eq!(original, render_live_terrain_visual(&device, &queue, &mut a));
    let pulse = |color| DisplayLightPulse {
        pos: [32.0, 1.5, 10.0], color, inner_radius: 50.0, outer_radius: 30.0,
        increase_frames: 2, decay_frames: 2,
    };
    let mut first = FxClientState::default();
    let mut second = FxClientState::default();
    // Both clients use their first light slot; pulse lights have no explicit ID.
    assert!(first.create_display_light_pulse(pulse([0.3, 0.0, 0.0])));
    assert!(second.create_display_light_pulse(pulse([0.0, 0.0, 0.3])));
    a.admit_dynamic_lights(first.scene.lights());
    b.admit_dynamic_lights(second.scene.lights());
    let red = sample(render_live_terrain_visual(&device, &queue, &mut a));
    let blue = sample(render_live_terrain_visual(&device, &queue, &mut b));
    assert!(red[2] > baseline[2] + 20 && red[0] == baseline[0], "{red:?} vs {baseline:?}");
    assert!(blue[0] > baseline[0] + 20 && blue[2] == baseline[2], "{blue:?} vs {baseline:?}");

    a.set_surface_detail(true, false);
    let lit = render_live_terrain_visual(&device, &queue, &mut a);
    a.admit_dynamic_lights(&[]);
    let unlit = render_live_terrain_visual(&device, &queue, &mut a);
    assert!(lit.chunks_exact(4).zip(unlit.chunks_exact(4)).any(|(on, off)| on[2] > off[2]));
    a.set_surface_detail(false, false);
    a.admit_dynamic_lights(first.scene.lights());
    assert_eq!(red, sample(render_live_terrain_visual(&device, &queue, &mut a)));

    first.tick_scene_dynamic_lights(); // First increase frame changes the color to half.
    a.admit_dynamic_lights(first.scene.lights());
    let faded = sample(render_live_terrain_visual(&device, &queue, &mut a));
    assert!(faded[2] > baseline[2] && faded[2] < red[2], "{faded:?} vs {red:?}");
    assert_eq!(blue, sample(render_live_terrain_visual(&device, &queue, &mut b)));
    second.clear_scene_dynamic_lights();
    b.admit_dynamic_lights(second.scene.lights());
    assert_eq!(baseline, sample(render_live_terrain_visual(&device, &queue, &mut b)));
    assert_eq!(faded, sample(render_live_terrain_visual(&device, &queue, &mut a)));

    first.tick_scene_dynamic_lights();
    first.tick_scene_dynamic_lights();
    first.tick_scene_dynamic_lights(); // Decay expires the first client's light.
    assert!(first.scene.lights().is_empty());
    a.admit_dynamic_lights(first.scene.lights());
    assert_eq!(baseline, sample(render_live_terrain_visual(&device, &queue, &mut a)));
    assert_eq!(baseline, sample(render_live_terrain_visual(&device, &queue, &mut b)));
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
fn projected_shadow_conforms_to_native_diagonal_blend_receiver() {
    use crate::terrain::textures::BlendTileInfo;

    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("terrain receiver fixture requires a native GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("terrain receiver fixture requires a native GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let classes = [
        (
            TerrainSourceTileClass {
                first_tile: 0,
                num_tiles: 1,
                width: 1,
                name: "PlaneGround".into(),
            },
            [200; 3],
        ),
        (
            TerrainSourceTileClass {
                first_tile: 1,
                num_tiles: 1,
                width: 1,
                name: "PlaneBlend".into(),
            },
            [200; 3],
        ),
    ];

    let mut map = HeightMap::new(8, 8, 255.0, 10.0);
    map.adjust_cliff_textures = false;
    map.set_raw_height(2, 1, 18);
    // Right diagonal with neither bit set still flips the *geometry*.
    // C++ WorldHeightMap.cpp:2080–2093 and 2168–2181.
    map.blended_tiles.push(BlendTileInfo::default());
    map.blended_tiles.push(BlendTileInfo {
        blend_ndx: 4,
        right_diagonal: 1,
        ..Default::default()
    });
    map.blend_tile_ndxes[9] = 1;
    let mut visual = live_terrain_visual(&device, &queue, &classes, map, 1.0);

    // X=[0,32], Z=[8,24]. Height is retained in the projected depth.
    let transform = Mat4::from_cols_array_2d(&[
        [0.0625, 0.0, 0.0, 0.0],
        [0.0, 0.0, -0.02, 0.0],
        [0.0, 0.125, 0.0, 0.0],
        [-1.0, -2.0, 0.5, 1.0],
    ]);
    let bare = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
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
        transform: Mat4::from_translation(Vec3::new(17.0, 0.0, 15.0)),
        size: Vec2::new(24.0, 16.0),
        offset: Vec2::ZERO,
        layer_height: None,
        texture_name: "DiagonalWitness".into(),
    };
    assert_eq!(
        visual.admit_projected_unit_shadows(vec![caster], |path| {
            (path == "Art/Textures/diagonalwitness.tga").then(|| encoded.get_ref().clone())
        }),
        HashSet::from([73]),
    );
    visual
        .update_native(
            TerrainVisualMotion {
                frame: 0,
                paused: false,
                gravity: 0.0,
                breeze: Default::default(),
            },
            None,
        )
        .unwrap();
    let shaded = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);

    // Preserve the same view of the footprint while compressing the depth
    // range. The projected lift now falls below a depth step on the far side
    // of the cell, as it can during a long cinematic camera sweep.
    let mut distant = transform;
    distant.y_axis.z = -2.0e-8;
    distant.z_axis.z = -2.5e-5;
    distant.w_axis.z = 0.995;
    let far = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, distant);
    let gray = |pixels: &[u8], column: usize, row: usize| pixels[row * 256 + column * 4];
    for row in 1..7 {
        for column in 7..27 {
            assert_eq!(
                gray(&far, column, row),
                gray(&shaded, column, row),
                "distant projected shadow split at {column}, {row}"
            );
        }
    }
    for (column, row) in [(25, 4), (14, 5), (14, 3)] {
        // The first probe is in an ordinary adjacent cell; both others are
        // across the flipped cell. A stale p0–p2 receiver sinks into the ground.
        assert_eq!(gray(&bare, column, row), 200, "fixture at {column}, {row}");
        let value = gray(&shaded, column, row);
        assert!(
            (99..=101).contains(&value),
            "receiver at {column}, {row}: {value}"
        );
    }

    // Beach cinematic: a scorch across just one cell of the shadow must
    // leave its full footprint available, including transparent atlas edges.
    visual.create_road_pipeline(&device).unwrap();
    assert!(visual.add_scorch([15.0, 15.0, 0.0], 4.0, 0));
    visual.update_scorch_meshes(&device);
    assert!(!visual.scorch_meshes.is_empty());
    let both = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, distant);
    visual.admit_projected_unit_shadows(Vec::new(), |_| None);
    let marked = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, distant);
    assert_ne!(marked, bare, "scorch must cover the receiver");
    visual.set_surface_detail(true, false);
    let eroded = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, distant);
    assert_eq!(eroded, render_live_terrain_visual_with_transform(&device, &queue, &mut visual, distant));

    // Isolate the decal so light on the underlying ground cannot make this
    // check pass. A red pulse must reach the mark without changing coverage.
    use crate::fx_list::{DisplayLightPulse, DisplayLightScene};
    let mut scene = DisplayLightScene::default();
    assert!(scene.create_pulse(DisplayLightPulse {
        pos: [15., 15., 5.], color: [1., 0., 0.],
        inner_radius: 10., outer_radius: 20., increase_frames: 0, decay_frames: 0,
    }));
    let mesh = visual.scorch_meshes[0].vertex_buffer.clone();
    let ground = visual.terrain_pipeline.take();
    let isolated = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, distant);
    visual.admit_dynamic_lights(scene.lights());
    let flash = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, distant);
    let mut gain = 0;
    for (base, lit) in isolated.chunks_exact(4).zip(flash.chunks_exact(4)) {
        assert_eq!(base[..2], lit[..2]); // BGRA
        assert_eq!(base[3], lit[3]);
        gain = gain.max(lit[2].saturating_sub(base[2]));
    }
    assert!(gain > 2, "unlit crater during flash, red gain {gain}");
    assert_eq!(visual.scorch_meshes[0].vertex_buffer, mesh);
    visual.terrain_pipeline = ground;
    visual.admit_dynamic_lights(&[]);
    assert_eq!(eroded, render_live_terrain_visual_with_transform(&device, &queue, &mut visual, distant));
    visual.set_surface_detail(false, false);
    assert_eq!(marked, render_live_terrain_visual_with_transform(&device, &queue, &mut visual, distant));
    for row in 2..7 {
        for column in 10..23 {
            let base = gray(&marked, column, row);
            let shadowed = gray(&both, column, row);
            assert!(
                shadowed.abs_diff(base / 2) <= 2,
                "scorch clipped shadow at {column}, {row}: {base} -> {shadowed}"
            );
        }
    }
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
    visual.set_surface_detail(true, false);
    visual.set_ultra_surfaces(true);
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
fn projected_unit_shadow_multiplies_source_color_on_native_terrain() {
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
    let source = std::env::var_os("GENERALS_TEST_WORKER_SHADOW_DDS")
        .map(|path| std::fs::read(path).expect("read retail ShadowI DDS witness"));
    let mut encoded = std::io::Cursor::new(Vec::new());
    let synthetic = image::RgbaImage::from_fn(64, 64, |x, _| {
        image::Rgba(match x {
            3..=12 => [242, 236, 230, 255],
            24..=40 => [136, 128, 112, 0],
            _ => [255; 4],
        })
    });
    synthetic
        .write_to(&mut encoded, image::ImageFormat::Tga)
        .unwrap();
    let caster = ProjectedUnitShadow {
        opacity: 1.0,
        contact_only: false,
        infantry_height: None,
        joints: None,
        object_id: 42,
        module_index: None,
        transform: Mat4::from_translation(Vec3::new(30.5, 0.0, 1.5)),
        size: Vec2::splat(14.0),
        offset: Vec2::ZERO,
        layer_height: None,
        texture_name: "ShadowI".into(),
    };
    let casters = visual.admit_projected_unit_shadows(
        vec![caster.clone()],
        |path| match path {
            "Art/Textures/shadowi.dds" => source.clone(),
            "Art/Textures/shadowi.tga" => Some(encoded.get_ref().clone()),
            _ => None,
        },
    );
    assert_eq!(casters, HashSet::from([42]));
    let motion = TerrainVisualMotion {
        frame: 0,
        paused: false,
        gravity: 0.0,
        breeze: Default::default(),
    };
    visual.update_native(motion, None).unwrap();
    let transform = Mat4::from_cols_array_2d(&[
        [0.125, 0.0, 0.0, 0.0],
        [0.0, 0.0, -0.02, 0.0],
        [0.0, 2.0, 0.0, 0.0],
        [-3.8125, -3.0, 0.5, 1.0],
    ]);
    let pixels = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    let pixel = |x: usize| -> [u8; 4] {
        pixels[4 * 256 + x * 4..4 * 256 + x * 4 + 4]
            .try_into()
            .unwrap()
    };
    visual.set_surface_detail(true, true);
    let detailed = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    let center_offset = 4 * 256 + 16 * 4;
    assert!(detailed[center_offset] < pixels[center_offset], "contact should darken");
    visual.set_surface_detail(false, false);
    assert_eq!(pixels, render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform));
    let (edge, center) = (pixel(4), pixel(16));
    assert_eq!(pixel(0), [200, 200, 200, 255]);
    if source.is_some() {
        assert!(
            (98..=112).contains(&center[0]) && (180..=199).contains(&edge[0]),
            "ShadowI edge {edge:?}, center {center:?}"
        );
    } else {
        assert_eq!(
            center,
            [88, 100, 107, 255],
            "zero texture alpha preserves multiplicative RGB"
        );
        assert_eq!(edge, [180, 185, 190, 255]);
    }

    let repeated_bytes = (0..20)
        .map(|_| {
            assert_eq!(
                visual.admit_projected_unit_shadows(vec![caster.clone()], |_| {
                    panic!("resident shadow texture should not be reloaded")
                }),
                casters
            );
            visual.retain_projected_unit_shadow_casters(|_| Some(caster.transform));
            visual.update_projected_unit_shadow_meshes()
        })
        .sum::<usize>();
    assert_eq!(
        repeated_bytes, 0,
        "stationary authored decal uploaded {repeated_bytes} duplicate geometry bytes"
    );
    assert_eq!(
        render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform),
        pixels
    );

    // A prone body should make a continuous shadow along the sand, even
    // across cell diagonals. An authored replacement keeps its own mask.
    let posed = |visual: &mut TerrainVisualImpl, altitude: f32| {
        visual.resolve_posed_shadow_casters(|shadow, retail| {
            assert_eq!(retail, source.is_some());
            let joints = [25., 26., 30., 35.].map(|x| Vec3::new(x, altitude, 1.5));
            Some((shadow.transform, shadow.size, Some(joints)))
        });
        visual.update_projected_unit_shadow_meshes()
    };
    if source.is_some() {
        assert!(posed(&mut visual, 0.5) > 0);
        let prone = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
        for x in 7..25 {
            assert!(prone[4 * 256 + x * 4] < 160, "missing contact at {x}");
        }
        assert_eq!(posed(&mut visual, 0.5), 0, "unchanged skeleton uploaded twice");
        assert!(posed(&mut visual, -0.35) > 0);
        let settling = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
        for x in 7..25 {
            assert!(settling[4 * 256 + x * 4] < 160, "pivot crossing opened a gap at {x}");
        }
        assert!(posed(&mut visual, -5.) > 0);
        let buried = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
        assert!(buried[4 * 256 + 16 * 4] > 180);
        assert!(posed(&mut visual, 16.) > 0);
        let lifted = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
        assert!(lifted[4 * 256 + 16 * 4] > 180);
        visual.retain_projected_unit_shadow_casters(|_| Some(caster.transform));
        assert!(visual.update_projected_unit_shadow_meshes() > 0);
    } else {
        assert_eq!(posed(&mut visual, 0.5), 0);
    }
    assert_eq!(render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform), pixels);

    // A stationary body fades without changing pose or loading more artwork.
    let mut fade = |opacity| {
        let shadow = ProjectedUnitShadow { opacity, ..caster.clone() };
        visual.admit_projected_unit_shadows(vec![shadow], |_| unreachable!());
        assert!(posed(&mut visual, 0.5) > 0);
        render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform)[center_offset]
    };
    let partial = fade(0.5);
    let gone = fade(0.);
    assert!(partial > center[0] && partial < gone);
    assert_eq!(gone, 200);

    // The enhanced pose stays on the same receiver during flight and
    // retirement even when the source decal is a replacement texture.
    visual.set_surface_detail(true, true);
    let old_sun = visual.sun_direction;
    visual.sun_direction = -Vec3::Y;
    let mut sample_body = |altitude: f32, opacity: f32| {
        let shadow = ProjectedUnitShadow {
            infantry_height: Some(10.),
            opacity,
            ..caster.clone()
        };
        visual.admit_projected_unit_shadows(vec![shadow], |_| unreachable!());
        visual.resolve_posed_shadow_casters(|s, use_pose| {
            assert!(use_pose);
            let joints = [25., 26., 30., 35.].map(|x| Vec3::new(x, altitude, 1.5));
            Some((s.transform, s.size, Some(joints)))
        });
        visual.update_projected_unit_shadow_meshes();
        let image = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
        image[center_offset]
    };
    let flying = sample_body(16., 1.);
    let landed = sample_body(0.5, 1.);
    let fading = sample_body(0.5, 0.5);
    let retired = sample_body(0.5, 0.);
    assert!(landed < flying && flying < retired);
    assert!(landed < fading && fading < retired);
    visual.admit_projected_unit_shadows(Vec::new(), |_| unreachable!());
    visual.update_projected_unit_shadow_meshes();
    let bare = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    assert_eq!(retired, bare[center_offset]);
    visual.sun_direction = old_sun;
    visual.set_surface_detail(false, false);
    visual.admit_projected_unit_shadows(vec![caster.clone()], |_| unreachable!());
    visual.retain_projected_unit_shadow_casters(|_| Some(caster.transform));
    visual.update_projected_unit_shadow_meshes();

    // Only altitude changes. Sample the exact same receiver as the unit
    // rises and lands, including the stationary mesh-cache path.
    let mut previous = center[0];
    for altitude in [7., 28., 112.] {
        let mut flying = caster.transform;
        flying.w_axis.y += altitude;
        visual.retain_projected_unit_shadow_casters(|_| Some(flying));
        assert!(visual.update_projected_unit_shadow_meshes() > 0);
        let airborne = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
        let intensity = airborne[4 * 256 + 16 * 4];
        assert!(intensity > previous && intensity < 200, "height {altitude}: {previous} -> {intensity}");
        assert_eq!(airborne[4 * 256], 200, "shadow leaked beyond the receiver");
        previous = intensity;
    }
    visual.retain_projected_unit_shadow_casters(|_| Some(caster.transform));
    assert!(visual.update_projected_unit_shadow_meshes() > 0);
    assert_eq!(render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform), pixels);

    // Main admits a position before the Draw visit supplies the final
    // oriented model matrix. A stationary actor can repeat that handoff.
    let rotated = caster.transform * Mat4::from_rotation_y(0.55);
    visual.retain_projected_unit_shadow_casters(|_| Some(rotated));
    let first_rotated_bytes = visual.update_projected_unit_shadow_meshes();
    assert!(first_rotated_bytes > 0);
    let oriented_pixels = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    assert_ne!(oriented_pixels, pixels);
    let repeated_rotated_bytes = (0..20)
        .map(|_| {
            assert_eq!(
                visual.admit_projected_unit_shadows(vec![caster.clone()], |_| {
                    panic!("resident shadow texture should not be reloaded")
                }),
                casters
            );
            assert!(visual.has_projected_unit_shadow_inputs());
            visual.retain_projected_unit_shadow_casters(|_| Some(rotated));
            visual.update_projected_unit_shadow_meshes()
        })
        .sum::<usize>();
    eprintln!(
        "oriented authored decal CRC32 {:08x}, initial {first_rotated_bytes} bytes, 20 repeated Draw poses {repeated_rotated_bytes} bytes",
        crc32fast::hash(&oriented_pixels)
    );
    assert_eq!(repeated_rotated_bytes, 0);
    assert_eq!(
        render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform),
        oriented_pixels
    );
    visual.retain_projected_unit_shadow_casters(|_| Some(caster.transform));
    assert!(visual.update_projected_unit_shadow_meshes() > 0);

    let moved = Mat4::from_translation(Vec3::new(34.5, 0.0, 1.5));
    visual.retain_projected_unit_shadow_casters(|id| (id == caster.object_id).then_some(moved));
    let move_bytes = visual.update_projected_unit_shadow_meshes();
    assert!(move_bytes > 0);
    assert_ne!(
        render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform),
        pixels
    );
    visual.retain_projected_unit_shadow_casters(|_| Some(caster.transform));
    assert_eq!(visual.update_projected_unit_shadow_meshes(), move_bytes);

    let restore_draw_origin = visual.draw_origin_x;
    // Cinematic cameras can see chunks beyond the legacy draw area. Sliding
    // that area through a visible caster must neither cut the decal nor upload
    // changed geometry for a stationary unit.
    visual.draw_origin_x = 32;
    assert_eq!(visual.update_projected_unit_shadow_meshes(), 0);
    assert_eq!(
        render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform),
        pixels
    );
    visual.draw_origin_x = restore_draw_origin;
    assert_eq!(visual.update_projected_unit_shadow_meshes(), 0);

    let center_height = |visual: &TerrainVisualImpl| {
        visual.projected_shadow_gpu.as_ref().unwrap().vertices.iter()
            .find(|vertex| vertex.position[0] == 31.0 && vertex.position[2] == 1.0)
            .unwrap().position[1]
    };
    let flat = center_height(&visual);
    visual.apply_accepted_height(31, 1, 18);
    assert_eq!(visual.update_projected_unit_shadow_meshes(), move_bytes);
    assert!(center_height(&visual) > flat);
    visual.apply_accepted_height(31, 1, 0);
    assert_eq!(visual.update_projected_unit_shadow_meshes(), move_bytes);
    assert_eq!(center_height(&visual), flat);
    assert_eq!(
        render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform),
        pixels
    );

    visual.add_seismic_simulation(SeismicSimulationNode::new(Vec3::new(31.0, 0.0, 1.0), 3.0, 0.01));
    visual.update_seismic_simulations();
    assert_eq!(visual.update_projected_unit_shadow_meshes(), move_bytes);
    assert!(center_height(&visual) > flat);
    eprintln!(
        "authored decal CRC32 {:08x}, 20 idle updates {repeated_bytes} bytes, moved {move_bytes}",
        crc32fast::hash(&pixels)
    );

    visual.retain_projected_unit_shadow_casters(|_| None);
    visual.update_native(motion, None).unwrap();
    let hidden = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
    let sample = 4 * 256 + 16 * 4;
    assert_eq!(&hidden[sample..sample + 4], &[200, 200, 200, 255]);

    let missing_names = ["MissingDecalOne", "MissingDecalTwo"];
    for name in missing_names {
        let mut missing = caster.clone();
        missing.texture_name = name.into();
        let mut empty = caster.clone();
        empty.object_id += 1;
        empty.texture_name.clear();
        let mut requested = Vec::new();
        let admitted = visual.admit_projected_unit_shadows(vec![missing.clone(), empty], |path| {
            requested.push(path.to_owned());
            None
        });
        assert_eq!(admitted, casters, "retain the missing named WW3D texture");
        assert_eq!(
            requested,
            ["dds", "tga"]
                .map(|ext| format!("Art/Textures/{}.{ext}", name.to_ascii_lowercase()))
        );
        visual.retain_projected_unit_shadow_casters(|_| Some(missing.transform));
        visual.update_native(motion, None).unwrap();
        let pixels = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, transform);
        assert_eq!(&pixels[sample..sample + 4], &[200, 0, 200, 255]);
        assert_eq!(&pixels[4 * 256..4 * 256 + 4], &[200, 200, 200, 255]);
    }
    let textures = &visual.projected_shadow_gpu.as_ref().unwrap().textures;
    assert_eq!(textures["missingdecalone"], textures["missingdecaltwo"]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn authored_tank_tracks_draw_in_used_order_and_fade_on_the_receiving_clock() {
    crate::test_support::ensure_ambient_host();
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("tank track test requires a GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("tank track test requires a GPU device");
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let classes = [(
        TerrainSourceTileClass {
            first_tile: 0,
            num_tiles: 1,
            width: 1,
            name: "TrackReceiver".to_owned(),
        },
        [200; 3],
    )];
    let mut visual = live_terrain_visual(
        &device,
        &queue,
        &classes,
        HeightMap::new(64, 64, 0.0, 1.0),
        1.0,
    );
    visual.admit_static_lighting(crate::terrain::chunk::TerrainStaticLighting {
        lights: Vec::new(),
        ambient: [1.0; 3],
        scorch_diffuse: [0.0; 3],
    });
    visual.create_road_pipeline(&device).unwrap();
    visual.ensure_road_texture_bind_group(&device);
    visual.set_terrain_tracks_detail_with_config(TerrainTracksConfig {
        max_tank_track_fade_delay: 100,
        ..TerrainTracksConfig::default()
    });
    for name in ["RedTrack.tga", "BlueTrack.tga"] {
        let handle = visual.terrain_tracks_mut().bind_track(0.5, 10.0, name).unwrap();
        for x in [0.5, 11.5, 22.5, 33.5, 44.5, 55.5] {
            visual.add_track_edge(handle, x, 1.5, 1000);
        }
    }
    let tga = |color| {
        let mut encoded = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(4, 4, image::Rgba(color))
            .write_to(&mut encoded, image::ImageFormat::Tga)
            .unwrap();
        encoded.into_inner()
    };
    let red = tga([255, 0, 0, 128]);
    let blue = tga([0, 0, 255, 128]);
    let read = |path: &str| match path {
        "Art/Textures/redtrack.tga" => Some(red.clone()),
        "Art/Textures/bluetrack.tga" => Some(blue.clone()),
        _ => None,
    };
    let view = Mat4::from_cols_array_2d(&[
        [0.125, 0.0, 0.0, 0.0],
        [0.0, 0.0, -0.02, 0.0],
        [0.0, 2.0, 0.0, 0.0],
        [-5.0625, -3.0, 0.5, 1.0],
    ]);
    let sample = 4 * 256 + 16 * 4;
    let assert_pixel = |pixels: &[u8], expected: [u8; 4]| {
        let actual = &pixels[sample..sample + 4];
        assert!(
            actual.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1),
            "expected BGRA {expected:?}, got {actual:?}",
        );
        assert_eq!(&pixels[64..68], &[200, 200, 200, 255]);
    };
    visual.prepare_tank_track_draws(read);
    let shared_indices = visual.tank_track_draws.index_buffer.as_ref().unwrap().clone();
    assert_eq!(std::mem::size_of::<TerrainTrackVertex>(), 24);
    let initial = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, view);
    // C++ bind inserts at the head of the used list. Blue blends first.
    assert_pixel(&initial, [113, 50, 178, 255]);
    visual.set_surface_detail(true, false);
    let detailed = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, view);
    assert_ne!(&detailed[sample..sample + 3], &initial[sample..sample + 3]);
    visual.set_surface_detail(false, false);
    let uploaded = visual.tank_track_draws.uploaded_vertices.as_ptr();
    visual.prepare_tank_track_draws(|_| panic!("resident track art was opened again"));
    assert_eq!(visual.tank_track_draws.uploaded_vertices.as_ptr(), uploaded);
    assert_eq!(
        render_live_terrain_visual_with_transform(&device, &queue, &mut visual, view),
        initial,
    );

    visual.age_tank_tracks(1050);
    visual.prepare_tank_track_draws(|_| panic!("resident track art was opened again"));
    assert_eq!(visual.tank_track_draws.index_buffer.as_ref(), Some(&shared_indices));
    assert_ne!(visual.tank_track_draws.uploaded_vertices.as_ptr(), uploaded);
    assert_eq!(visual.tank_track_draws.uploaded_vertices.last().unwrap().diffuse >> 24, 127);
    let faded = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, view);
    assert_pixel(&faded, [160, 113, 176, 255]);

    // The same stored path can be inspected with either presentation style.
    // Changing the response must never feed back into the original edge clock.
    visual.set_surface_detail(true, false);
    let tracks = |visual: &mut TerrainVisualImpl, name: &str| {
        visual.admit_source_tile_classes(&[TerrainSourceTileClass {
            name: name.into(), first_tile: 0, num_tiles: 1, width: 1,
        }]);
        visual.prepare_tank_track_draws(|_| panic!("unexpected texture reload"));
        let vertices = &visual.tank_track_draws.uploaded_vertices;
        assert_eq!(vertices[0].diffuse >> 24, 0, "transparent restart edge");
        vertices.last().unwrap().diffuse >> 24
    };
    let stone = tracks(&mut visual, "Asphalt");
    let grass = tracks(&mut visual, "Grass");
    let sand = tracks(&mut visual, "BeachSand");
    let snow = tracks(&mut visual, "DeepSnow");
    assert!(stone < grass && grass < sand && sand < snow, "{stone} {grass} {sand} {snow}");
    use generals_sim::{environment::EnvironmentField, material::Material};
    let mut ground = EnvironmentField::new(glam::Vec2::ZERO, 80., 32.);
    ground.set_materials(|_| Material::Sand);
    ground.wet(glam::Vec2::new(56., 8.), 24., 1.);
    let wet_tracks = |visual: &mut TerrainVisualImpl| {
        visual.prepare_tank_track_draws_on_ground(Some(&ground), |_| panic!("track art reopened"));
        let vertices = &visual.tank_track_draws.uploaded_vertices;
        assert_eq!(vertices[0].diffuse >> 24, 0);
        assert_eq!(visual.tank_track_draws.index_buffer.as_ref(), Some(&shared_indices));
        vertices.last().unwrap().diffuse >> 24
    };
    assert_eq!(tracks(&mut visual, "Asphalt"), stone);
    assert_eq!(wet_tracks(&mut visual), stone);
    assert_eq!(tracks(&mut visual, "BeachSand"), sand);
    let dry_pixels = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, view);
    assert!(wet_tracks(&mut visual) > sand);
    let wet_pixels = render_live_terrain_visual_with_transform(&device, &queue, &mut visual, view);
    assert_ne!(&dry_pixels[sample..sample + 3], &wet_pixels[sample..sample + 3]);
    assert_eq!(tracks(&mut visual, "BeachSand"), sand);
    visual.set_surface_detail(false, false);
    assert_eq!(tracks(&mut visual, "DeepSnow"), 127);
    assert_eq!(wet_tracks(&mut visual), 127);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn persistent_impact_matches_live_shading_and_survives_other_hits() {
    let (device, queue) = terrain_pixel_device();
    let classes = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "Grass".into(),
    }, [115, 160, 81])];
    let mut visual = live_terrain_visual(
        &device, &queue, &classes, HeightMap::new(24, 24, 0., 10.), 1.,
    );
    visual.create_road_pipeline(&device).unwrap();
    visual.set_surface_detail(true, false);
    let transform = Mat4::from_cols_array_2d(&[
        [0.01, 0., 0., 0.], [0., 0., -0.02, 0.],
        [0., 0.01, 0., 0.], [-1., -1., 0.5, 1.],
    ]);
    let render = |visual: &mut TerrainVisualImpl| {
        render_live_terrain_visual_with_transform_and_size(
            &device, &queue, visual, transform, 256, 256,
        )
    };
    let bare = render(&mut visual);
    assert!(visual.add_scorch([100., 100., 0.], 75., 0));
    visual.update_scorch_meshes(&device);
    assert_eq!(visual.imprints.len(), 1);
    let cached = render(&mut visual);
    let active = std::mem::take(&mut visual.imprints);
    let live = render(&mut visual);
    let error = |other: &[u8]| live.iter().zip(other).map(|(&a, &b)| {
        u64::from(a.abs_diff(b))
    }).sum::<u64>();
    assert!(error(&cached) * 5 < error(&bare), "cache {}, bare {}", error(&cached), error(&bare));
    let material = active[0].material.clone();
    visual.imprints = active;
    assert!(visual.add_scorch([60., 70., 0.], 12., 1));
    visual.update_scorch_meshes(&device);
    assert_eq!(visual.imprints.len(), 1);
    assert_eq!(visual.imprints[0].material, material);
    visual.set_surface_detail(false, false);
    visual.update_scorch_meshes(&device);
    assert!(visual.imprints.is_empty());
    visual.set_surface_detail(true, false);
    visual.update_scorch_meshes(&device);
    assert_eq!(visual.imprints.len(), 1);
    visual.clear_scorches();
    assert!(visual.imprints.is_empty());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn sand_scorch_displaces_grains_into_an_irregular_depression_and_classic_is_unchanged() {
    let (device, queue) = terrain_pixel_device();
    let transform = Mat4::from_cols_array_2d(&[
        [0.05, 0.0, 0.0, 0.0], [0.0, 0.0, -0.02, 0.0],
        [0.0, 0.05, 0.0, 0.0], [-2.0, -2.0, 0.5, 1.0],
    ]);
    let render = |class: &str, rgb: [u8; 3], enhanced: bool, expected, size: u32| {
        let classes = [(TerrainSourceTileClass {
            first_tile: 0, num_tiles: 1, width: 1, name: class.into(),
        }, rgb)];
        let mut visual = live_terrain_visual(
            &device, &queue, &classes, HeightMap::new(8, 8, 0.0, 10.0), 1.0,
        );
        visual.create_road_pipeline(&device).unwrap();
        visual.set_surface_detail(enhanced, false);
        assert_eq!(visual.impact_surface_at(40., 40.), expected);
        assert!(visual.add_scorch([40.0, 40.0, 0.0], 16.0, 0));
        visual.update_scorch_meshes(&device);
        render_live_terrain_visual_with_transform_and_size(&device, &queue, &mut visual, transform, size, size)
    };
    use crate::terrain::scorch_mesh::ImpactSurface;
    let sand = render("BeachSand", [188, 155, 103], true, ImpactSurface::Sand, 256);
    let soil = render("Dirt", [113, 82, 49], true, ImpactSurface::Soil, 256);
    assert_ne!(
        render("BeachSand", [128, 128, 128], true, ImpactSurface::Sand, 64),
        render("Dirt", [128, 128, 128], true, ImpactSurface::Soil, 64)
    );
    assert_eq!(
        render("BeachSand", [128, 128, 128], false, ImpactSurface::Sand, 64),
        render("Dirt", [128, 128, 128], false, ImpactSurface::Soil, 64)
    );
    if let Some(directory) = std::env::var_os("GENERALS_SCORCH_REVIEW_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        write_bgra_png(&directory.join("sand-scorch.png"), &sand, 256, 256);
        write_bgra_png(&directory.join("soil-scorch.png"), &soil, 256, 256);
    }

    let stride = 256 * 4;
    let luma = |pixels: &[u8], column: usize, row: usize| {
        let i = row * stride + column * 4;
        (f32::from(pixels[i]) + f32::from(pixels[i + 1]) + f32::from(pixels[i + 2])) / 3.
    };
    let region = |pixels: &[u8], x0: usize, y0: usize, x1: usize, y1: usize| {
        let mut values = Vec::new();
        let mut gradient = 0.;
        for row in y0 + 1..y1 {
            for column in x0 + 1..x1 {
                let value = luma(pixels, column, row);
                values.push(value);
                gradient += (value - luma(pixels, column - 1, row)).abs()
                    + (value - luma(pixels, column, row - 1)).abs();
            }
        }
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        let variance = values.iter().map(|value| (value - mean).powi(2)).sum::<f32>()
            / values.len() as f32;
        let minimum = values.iter().copied().fold(f32::INFINITY, f32::min);
        let maximum = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        (mean, variance.sqrt(), gradient / (2. * values.len() as f32), minimum, maximum)
    };
    let (_, apron_sd, apron_gradient, apron_min, apron_max) = region(&sand, 52, 62, 92, 102);
    let (far_mean, far_sd, far_gradient, _, _) = region(&sand, 200, 10, 240, 50);
    let (center_mean, _, _, _, _) = region(&sand, 100, 100, 160, 165);
    assert!(
        apron_gradient > far_gradient * 1.35,
        "granular apron {apron_gradient}, undisturbed sand {far_gradient}",
    );
    assert!(
        apron_sd > far_sd + 1.,
        "settled grains should break up the apron: apron sd {apron_sd}, undisturbed sd {far_sd}",
    );
    assert!(
        apron_min + 25. < far_mean && apron_max > far_mean,
        "displaced sand should add both shadowed and exposed grains: apron {apron_min}..{apron_max}, undisturbed mean {far_mean}",
    );
    let sand_depth = far_mean - center_mean;
    assert!(sand_depth > 20., "sand depression contrast {sand_depth}");

    let (soil_far_mean, _, _, _, _) = region(&soil, 200, 10, 240, 50);
    let (soil_center_mean, _, _, _, _) = region(&soil, 100, 100, 160, 165);
    let soil_depth = soil_far_mean - soil_center_mean;
    assert!(
        sand_depth > soil_depth + 5.,
        "yielding sand should excavate more than soil: sand {sand_depth}, soil {soil_depth}",
    );

    let threshold = far_mean - 12.;
    let mut count = 0usize;
    let mut sum_x = 0.;
    let mut sum_y = 0.;
    for row in 70..190 {
        for column in 65..200 {
            if luma(&sand, column, row) < threshold {
                count += 1;
                sum_x += column as f32;
                sum_y += row as f32;
            }
        }
    }
    assert!(count > 1_000, "depression pixel count {count}");
    let centroid_x = sum_x / count as f32 - 128.;
    let centroid_y = sum_y / count as f32 - 128.;
    // The exact direction is incidental: before the moisture pockets stopped
    // staining open sand, their noise-shaped darkening superimposed on the pit
    // and dragged the measured mass with it. What matters semantically is
    // that the displaced mass sits well off the strike centre at all.
    let displacement = (centroid_x * centroid_x + centroid_y * centroid_y).sqrt();
    assert!(
        displacement > 3.,
        "the depression should be irregular rather than centred: ({centroid_x}, {centroid_y})",
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn grass_scorch_tears_vegetation_into_soil_clumps_and_classic_is_unchanged() {
    let (device, queue) = terrain_pixel_device();
    let transform = Mat4::from_cols_array_2d(&[
        [0.05, 0.0, 0.0, 0.0], [0.0, 0.0, -0.02, 0.0],
        [0.0, 0.05, 0.0, 0.0], [-2.0, -2.0, 0.5, 1.0],
    ]);
    let render = |class: &str, rgb: [u8; 3], enhanced: bool, expected, size: u32| {
        let classes = [(TerrainSourceTileClass {
            first_tile: 0, num_tiles: 1, width: 1, name: class.into(),
        }, rgb)];
        let mut visual = live_terrain_visual(
            &device, &queue, &classes, HeightMap::new(8, 8, 0.0, 10.0), 1.0,
        );
        visual.create_road_pipeline(&device).unwrap();
        visual.set_surface_detail(enhanced, false);
        assert_eq!(visual.impact_surface_at(40., 40.), expected);
        assert!(visual.add_scorch([40.0, 40.0, 0.0], 16.0, 0));
        visual.update_scorch_meshes(&device);
        render_live_terrain_visual_with_transform_and_size(&device, &queue, &mut visual, transform, size, size)
    };
    use crate::terrain::scorch_mesh::ImpactSurface;
    let turf = render("GrassMediumType37a", [74, 96, 42], true, ImpactSurface::Turf, 256);
    let soil = render("Dirt", [113, 82, 49], true, ImpactSurface::Soil, 256);
    assert_ne!(
        render("GrassMediumType37a", [128, 128, 128], true, ImpactSurface::Turf, 64),
        render("Dirt", [128, 128, 128], true, ImpactSurface::Soil, 64)
    );
    assert_eq!(
        render("GrassMediumType37a", [128, 128, 128], false, ImpactSurface::Turf, 64),
        render("Dirt", [128, 128, 128], false, ImpactSurface::Soil, 64)
    );
    if let Some(directory) = std::env::var_os("GENERALS_SCORCH_REVIEW_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        write_bgra_png(&directory.join("grass-scorch.png"), &turf, 256, 256);
        write_bgra_png(&directory.join("grass-soil-scorch.png"), &soil, 256, 256);
    }

    let region = |pixels: &[u8], x0: usize, y0: usize, x1: usize, y1: usize| {
        let mut vegetation = 0usize;
        let mut mineral = 0usize;
        let mut transitions = 0usize;
        let mut gradient = 0.0f32;
        let mut lumas = Vec::new();
        let classify = |x: usize, y: usize| {
            let i = (y * 256 + x) * 4;
            let blue = u16::from(pixels[i]);
            let green = u16::from(pixels[i + 1]);
            let red = u16::from(pixels[i + 2]);
            let luma = (blue + green + red) as f32 / 3.0;
            let class = if green > red + 8 && green > blue + 8 {
                0
            } else if red >= green && red > blue {
                1
            } else {
                2
            };
            (class, luma)
        };
        for y in y0 + 1..y1 {
            for x in x0 + 1..x1 {
                let (pixel_class, luma) = classify(x, y);
                vegetation += usize::from(pixel_class == 0);
                mineral += usize::from(pixel_class == 1);
                transitions += usize::from(pixel_class != classify(x - 1, y).0);
                transitions += usize::from(pixel_class != classify(x, y - 1).0);
                gradient += (luma - classify(x - 1, y).1).abs();
                gradient += (luma - classify(x, y - 1).1).abs();
                lumas.push(luma);
            }
        }
        let samples = lumas.len() as f32;
        let mean = lumas.iter().sum::<f32>() / samples;
        let variance = lumas.iter().map(|luma| (luma - mean).powi(2)).sum::<f32>() / samples;
        (
            vegetation as f32 / samples,
            mineral as f32 / samples,
            transitions as f32 / (2.0 * samples),
            gradient / (2.0 * samples),
            variance.sqrt(),
        )
    };
    let wound = region(&turf, 100, 100, 160, 165);
    let apron = region(&turf, 70, 70, 190, 190);
    let far = region(&turf, 200, 10, 240, 50);
    let soil_wound = region(&soil, 100, 100, 160, 165);
    assert!(
        wound.0 < 0.75 && wound.0 > 0.20,
        "turf wound vegetation fraction {} should be a torn mixture",
        wound.0,
    );
    assert!(
        wound.1 > 0.025,
        "turf wound exposed-soil fraction {} is too low",
        wound.1,
    );
    assert!(
        soil_wound.1 > 0.80 && wound.1 < soil_wound.1,
        "turf should expose soil without becoming the soil control: turf {}, soil {}",
        wound.1,
        soil_wound.1,
    );
    assert!(
        apron.0 > 0.45 && apron.0 < 0.95 && apron.2 > 0.025,
        "turf apron vegetation/mineral/transition fractions {apron:?}",
    );
    assert!(
        wound.2 > 0.03 && wound.3 > far.3 * 1.1 && apron.4 > far.4 + 1.0,
        "turf wound/apron/far detail {wound:?} {apron:?} {far:?}",
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn snow_scorch_compresses_powder_into_exposed_earth_and_classic_is_unchanged() {
    let (device, queue) = terrain_pixel_device();
    let transform = Mat4::from_cols_array_2d(&[
        [0.05, 0.0, 0.0, 0.0], [0.0, 0.0, -0.02, 0.0],
        [0.0, 0.05, 0.0, 0.0], [-2.0, -2.0, 0.5, 1.0],
    ]);
    let render = |class: &str, rgb: [u8; 3], enhanced: bool, expected, size: u32| {
        let classes = [(TerrainSourceTileClass {
            first_tile: 0, num_tiles: 1, width: 1, name: class.into(),
        }, rgb)];
        let mut visual = live_terrain_visual(
            &device, &queue, &classes, HeightMap::new(8, 8, 0.0, 10.0), 1.0,
        );
        visual.create_road_pipeline(&device).unwrap();
        visual.set_surface_detail(enhanced, false);
        assert_eq!(visual.impact_surface_at(40., 40.), expected);
        assert!(visual.add_scorch([40.0, 40.0, 0.0], 16.0, 0));
        visual.update_scorch_meshes(&device);
        render_live_terrain_visual_with_transform_and_size(&device, &queue, &mut visual, transform, size, size)
    };
    use crate::terrain::scorch_mesh::ImpactSurface;
    let snow = render("DeepSnow", [210, 220, 230], true, ImpactSurface::Snow, 256);
    let soil = render("Dirt", [113, 82, 49], true, ImpactSurface::Soil, 256);
    assert_ne!(
        render("DeepSnow", [128, 128, 128], true, ImpactSurface::Snow, 64),
        render("Dirt", [128, 128, 128], true, ImpactSurface::Soil, 64)
    );
    assert_eq!(
        render("DeepSnow", [128, 128, 128], false, ImpactSurface::Snow, 64),
        render("Dirt", [128, 128, 128], false, ImpactSurface::Soil, 64)
    );
    if let Some(directory) = std::env::var_os("GENERALS_SCORCH_REVIEW_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        write_bgra_png(&directory.join("snow-scorch.png"), &snow, 256, 256);
        write_bgra_png(&directory.join("snow-soil-scorch.png"), &soil, 256, 256);
    }

    let radial = |pixels: &[u8]| {
        let mut wound = [0usize; 2];
        let mut ring = [0usize; 3];
        let mut far = [0usize; 3];
        for (index, pixel) in pixels.chunks_exact(4).enumerate() {
            let x = index % 256;
            let y = index / 256;
            let dx = x as f32 - 128.0;
            let dy = y as f32 - 128.0;
            let distance = (dx * dx + dy * dy).sqrt();
            let blue = u16::from(pixel[0]);
            let green = u16::from(pixel[1]);
            let red = u16::from(pixel[2]);
            let luma = (blue + green + red) as f32 / 3.0;
            let exposed_earth = red > green + 2 && red > blue + 2;
            let compressed = blue >= red + 4 && (110.0..190.0).contains(&luma);
            let powder = blue >= red + 4 && luma >= 190.0;
            if distance < 32.0 {
                wound[0] += usize::from(exposed_earth);
                wound[1] += 1;
            }
            if (40.0..58.0).contains(&distance) {
                ring[0] += usize::from(compressed);
                ring[1] += usize::from(powder);
                ring[2] += 1;
            }
            if distance > 75.0 {
                far[0] += usize::from(exposed_earth);
                far[1] += usize::from(powder);
                far[2] += 1;
            }
        }
        (
            wound[0] as f32 / wound[1] as f32,
            ring[0] as f32 / ring[2] as f32,
            ring[1] as f32 / ring[2] as f32,
            far[0] as f32 / far[2] as f32,
            far[1] as f32 / far[2] as f32,
        )
    };
    let snow_metrics = radial(&snow);
    let soil_metrics = radial(&soil);
    assert!(
        snow_metrics.0 > 0.025 && snow_metrics.0 < 0.35 && soil_metrics.0 > 0.80,
        "snow wound should expose earth without becoming soil: snow {}, soil {}",
        snow_metrics.0,
        soil_metrics.0,
    );
    assert!(
        snow_metrics.1 > 0.25,
        "snow impact ring should retain blue-gray compressed crust, got {}",
        snow_metrics.1,
    );
    assert!(
        snow_metrics.2 > 0.15,
        "snow impact ring should retain light powder around the compression, got {}",
        snow_metrics.2,
    );
    assert!(
        snow_metrics.3 < 0.005 && snow_metrics.4 > 0.85,
        "undisturbed snow should remain powder rather than exposed earth: earth {}, powder {}",
        snow_metrics.3,
        snow_metrics.4,
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn concrete_scorch_fractures_are_actual_pixels_and_classic_is_unchanged() {
    let (device, queue) = terrain_pixel_device();
    let transform = Mat4::from_cols_array_2d(&[
        [0.25, 0.0, 0.0, 0.0],
        [0.0, 0.0, -0.02, 0.0],
        [0.0, 0.25, 0.0, 0.0],
        [-9.0, -9.0, 0.5, 1.0],
    ]);
    let mark = |class: &str, road_template: Option<&str>, enhanced: bool, expected, size: u32| {
        let classes = [(TerrainSourceTileClass {
            first_tile: 0, num_tiles: 1, width: 1, name: class.into(),
        }, [128, 128, 128])];
        let mut visual = live_terrain_visual(
            &device, &queue, &classes, HeightMap::new(8, 8, 0.0, 10.0), 1.0,
        );
        if let Some(template) = road_template {
            visual.set_runtime_map_road_segments(&[RuntimeRoadVisualSegment {
                start: [0., 0., 40.],
                end: [80., 0., 40.],
                width: 12.,
                template_name: template.into(),
                width_in_texture: 1.,
                road_type_id: 0,
                start_is_angled: false,
                start_is_join: false,
                end_is_angled: false,
                end_is_join: false,
                curve_radius: 0.,
            }], &[]).unwrap();
        }
        visual.create_road_pipeline(&device).unwrap();
        visual.set_surface_detail(enhanced, false);
        assert_eq!(visual.impact_surface_at(40., 40.), expected);
        assert!(visual.add_scorch([40.0, 40.0, 0.0], 8.0, 0));
        visual.update_scorch_meshes(&device);
        render_live_terrain_visual_with_transform_and_size(&device, &queue, &mut visual, transform, size, size)
    };
    use crate::terrain::scorch_mesh::ImpactSurface;
    let concrete = mark("Dirt", Some("PavedRoad"), true, ImpactSurface::Concrete, 64);
    let stone = mark("RockyCliff", None, true, ImpactSurface::Stone, 64);
    assert_ne!(concrete, stone);
    assert_eq!(
        mark("Dirt", Some("PavedRoad"), false, ImpactSurface::Concrete, 64),
        mark("RockyCliff", None, false, ImpactSurface::Stone, 64)
    );
    if let Some(directory) = std::env::var_os("GENERALS_SCORCH_REVIEW_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        let concrete_large = mark("Dirt", Some("PavedRoad"), true, ImpactSurface::Concrete, 256);
        let stone_large = mark("RockyCliff", None, true, ImpactSurface::Stone, 256);
        write_bgra_png(&directory.join("concrete-scorch.png"), &concrete, 64, 64);
        write_bgra_png(&directory.join("stone-scorch.png"), &stone, 64, 64);
        write_bgra_png(&directory.join("concrete-scorch-large.png"), &concrete_large, 256, 256);
        write_bgra_png(&directory.join("stone-scorch-large.png"), &stone_large, 256, 256);
    }

    let luma = |pixels: &[u8], column: usize, row: usize| {
        let i = row * 256 + column * 4;
        (u32::from(pixels[i]) + u32::from(pixels[i + 1]) + u32::from(pixels[i + 2])) / 3
    };
    let horizontal_energy = |pixels: &[u8]| {
        let mut total = 0;
        for row in 1..63 {
            for column in 1..63 {
                total += luma(pixels, column, row).abs_diff(luma(pixels, column - 1, row));
            }
        }
        total
    };
    let concrete_energy = horizontal_energy(&concrete);
    let stone_energy = horizontal_energy(&stone);
    assert!(
        concrete_energy > stone_energy + stone_energy / 4,
        "concrete {concrete_energy}, stone {stone_energy}",
    );
    let dark_count = |pixels: &[u8]| {
        let mut total = 0;
        for row in 1..63 {
            for column in 1..63 {
                total += usize::from(luma(pixels, column, row) < 80);
            }
        }
        total
    };
    let concrete_dark = dark_count(&concrete);
    let stone_dark = dark_count(&stone);
    assert!(concrete_dark >= 12, "concrete dark crack pixels {concrete_dark}");
    assert!(stone_dark <= 4, "stone dark crack pixels {stone_dark}");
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

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn native_tree_decal_first_dirty_build_defers_draw_and_uses_world_aligned_uv() {
    use crate::terrain::{
        TREE_TILE_DATA_LEN, TreeModuleData, TreeSphere, TreeTgaHeader, TreeTileImageSpec,
        TreeTypeMesh, W3DToppleState,
    };

    crate::test_support::ensure_ambient_host();
    let adapter = pollster::block_on(
        wgpu::Instance::default().request_adapter(&wgpu::RequestAdapterOptions::default()),
    )
    .expect("tree decal test requires a GPU adapter");
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let device = Arc::new(device);
    let queue = Arc::new(queue);
    let mut visual = live_terrain_visual(
        &device,
        &queue,
        &[],
        HeightMap::new(64, 64, 255., 10.),
        1.,
    );
    visual.add_tree(
        12,
        Vec3::new(140., 160., 34.),
        3.,
        0.5,
        0.,
        TreeModuleData {
            model_name: "TreeDecalWitness".into(),
            texture_name: "TreeDecalWitness.tga".into(),
            do_shadow: true,
            ..Default::default()
        },
        TreeSphere { center: Vec3::new(2., 3., 4.), radius: 10. },
    );
    assert!(visual.tree_buffer.set_tree_type_mesh(0, TreeTypeMesh {
        positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 3.]],
        normals: None,
        uvs: vec![[0., 0.]; 3],
        colors: None,
        polygons: vec![[0, 1, 2]],
        emissive: [0.; 3],
    }));
    visual.tree_buffer.update_texture(&[TreeTileImageSpec {
        texture_name: "TreeDecalWitness.tga".into(),
        header: TreeTgaHeader::truecolor(64, 64),
    }]);
    assert!(visual.tree_buffer.set_source_tile_bgra(0, &vec![255; TREE_TILE_DATA_LEN]));
    visual.observe_native_tree_view(&Mat4::IDENTITY, &Mat4::IDENTITY);
    visual.tree_buffer.cull_trees(Vec3::Z, |_| true);
    let motion = TerrainVisualMotion {
        paused: true,
        frame: 1,
        gravity: 0.,
        breeze: Default::default(),
    };

    visual.observe_projected_tree_decals(true);
    assert_eq!(visual.update_projected_tree_decal_mesh(), 0);
    visual.prepare_projected_tree_decal_texture(|_| panic!("no dirty tree build yet"));
    visual.update_tree_meshes_after_cpu(Some(motion), None);
    let mut requested = Vec::new();
    visual.prepare_projected_tree_decal_texture(|path| {
        requested.push(path.to_owned());
        None
    });
    assert_eq!(requested, ["Art/Textures/shadow.dds", "Art/Textures/shadow.tga"]);
    assert_eq!(visual.update_projected_tree_decal_mesh(), 0, "dirty-build pass has no caster batch");
    visual.tree_buffer.force_vertex_rebuild();
    visual.update_tree_meshes_after_cpu(Some(motion), None);
    visual.prepare_projected_tree_decal_texture(|_| {
        panic!("the missing tree decal is already resident")
    });

    // The source queues the shadow first. This tree becomes Down during the
    // same motion step, but the submitted decal survives until the next draw.
    visual.tree_buffer.tree_mut(0).unwrap().topple_state = W3DToppleState::Fogged;
    visual.observe_projected_tree_decals(true);
    visual.tree_buffer.tick_cpu(false, |_| crate::terrain::TreeShroudStatus::Clear);
    assert!(visual.update_projected_tree_decal_mesh() > 0);
    let decals = &visual.projected_shadow_gpu.as_ref().unwrap().tree_decals;
    let vertex = |x, z| {
        decals.vertices.iter().find(|v| v.position[0] == x && v.position[2] == z).unwrap()
    };
    let near_y = vertex(130., 150.);
    let far_y = vertex(150., 170.);
    assert!((near_y.position[1] - 0.1).abs() < 1.0e-6);
    assert_eq!((near_y.uv, far_y.uv), ([0., 0.], [1., 1.]));
    assert_ne!(decals.indices.len(), 0);
    assert_eq!(visual.update_projected_tree_decal_mesh(), 0, "same batch reuses buffers");

    visual.surface_detail_flags |= 4;
    visual.sun_direction = Vec3::new(1., -1., 0.);
    assert!(visual.update_projected_tree_decal_mesh() > 0);
    let root_u = |v: &TerrainVisualImpl| {
        let mesh = &v.projected_shadow_gpu.as_ref().unwrap().tree_decals;
        let root = mesh.vertices.iter().find(|v| v.position[0] == 140. && v.position[2] == 160.).unwrap();
        assert_eq!(mesh.poses.rows[root.pose as usize][0][3], -2.);
        root.uv[0]
    };
    assert!(root_u(&visual) < 0.5);
    assert_eq!(visual.update_projected_tree_decal_mesh(), 0);
    visual.sun_direction = Vec3::NEG_Y;
    assert!(visual.update_projected_tree_decal_mesh() > 0);
    assert_eq!(root_u(&visual), 0.5);
    visual.surface_detail_flags &= !4;
    assert!(visual.update_projected_tree_decal_mesh() > 0);
    let mesh = &visual.projected_shadow_gpu.as_ref().unwrap().tree_decals;
    assert!(
        mesh.vertices
            .iter()
            .all(|v| mesh.poses.rows[v.pose as usize][0] == [0.; 4])
    );

    visual.observe_projected_tree_decals(true);
    visual.update_projected_tree_decal_mesh();
    assert!(visual.projected_shadow_gpu.as_ref().unwrap().tree_decals.indices.is_empty());
}

/// Renders a flat beach of the real retail TLSand01a tile at several zooms,
/// enhanced and classic, so repeating texture features can be inspected
/// directly rather than inferred. PNGs land in GENERALS_BEACH_REVIEW_DIR.
/// The assertions pin the anti-repetition contract: the second sample must
/// break close-range tiling without ghosting the texture's own clumps as
/// muddy large-scale blotches once the base sample mips flat, and Classic
/// must stay exactly as uniform as its deep mips already are.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn beach_mixing_breaks_close_tiling_without_stamping_distant_blotches() {
    use game_engine::common::system::big_file_system::BigArchiveBackend;
    use game_engine::common::system::file::FileAccess;
    use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
    crate::test_support::ensure_ambient_host();
    let Some(base) = std::env::var_os("GENERALS_BASE_DIR") else {
        eprintln!("beach review skips without GENERALS_BASE_DIR");
        return;
    };
    {
        let fs = get_file_system();
        let mut files = fs.lock().unwrap();
        let big = files.ensure_backend(BigArchiveBackend::new);
        if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
            big.add_search_path(zh);
        }
        big.add_search_path(base);
        big.init();
    }
    let read_bytes = |resource: &str| -> Option<Vec<u8>> {
        let fs = get_file_system();
        let mut files = fs.lock().unwrap();
        let access = FileAccess::READ.combine(FileAccess::BINARY);
        let big = files.get_backend_mut::<BigArchiveBackend>()?;
        let mut file = FileSystemBackend::open_file(big, resource, access)?;
        file.read_entire_and_close().ok()
    };
    // Resolve the real sand tile through the production candidate list.
    let sand = ["Art/Terrain/TLSand01a.tga", "Art\\Terrain\\TLSand01a.tga", "TLSand01a.tga"]
        .iter()
        .find_map(|candidate| read_bytes(candidate));
    let Some(sand) = sand else {
        eprintln!("beach review skips without retail TLSand01a.tga");
        return;
    };
    let (device, queue) = terrain_pixel_device();
    let sand = std::sync::Arc::new(sand);
    let build = |enhanced: bool| {
        let classes = [(TerrainSourceTileClass {
            first_tile: 0, num_tiles: 1, width: 1, name: "TLSand01a".into(),
        }, [0u8; 3])];
        let metadata: Vec<_> = classes.iter().map(|(class, _)| class.clone()).collect();
        let mut visual = TerrainVisualImpl::new();
        visual.admit_static_lighting(crate::terrain::chunk::TerrainStaticLighting {
            lights: Vec::new(), ambient: [1.0; 3], scorch_diffuse: [1.0; 3],
        });
        let sand = std::sync::Arc::clone(&sand);
        visual.load_source_tiles_from_texture_classes_with_reader(&metadata, move |path| {
            path.to_ascii_lowercase().contains("tlsand01a").then(|| (*sand).clone())
        }).unwrap();
        visual.load_heightmap_from_data(HeightMap::new(64, 64, 0.0, 10.0), None, None).unwrap();
        visual.create_terrain_pipeline(&device).unwrap();
        visual.device = Some(std::sync::Arc::clone(&device));
        visual.queue = Some(std::sync::Arc::clone(&queue));
        visual.set_surface_detail(enhanced, false);
        visual
    };
    // Flat terrain spans [0, 640] world units in x and z. Frame spans of 640,
    // 160 and 60 units around the centre for far, gameplay and close zooms.
    let transform = |span: f32| {
        let scale = 2.0 / span;
        let center = 320.0;
        Mat4::from_cols_array_2d(&[
            [scale, 0.0, 0.0, 0.0], [0.0, 0.0, -0.4 * scale, 0.0],
            [0.0, scale, 0.0, 0.0], [-center * scale, -center * scale, 0.5, 1.0],
        ])
    };
    let render = |visual: &mut TerrainVisualImpl, span: f32| {
        render_live_terrain_visual_with_transform_and_size(
            &device, &queue, visual, transform(span), 512, 512,
        )
    };
    let mut enhanced = build(true);
    let mut classic = build(false);
    let directory = std::env::var_os("GENERALS_BEACH_REVIEW_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp/beach-review"));
    std::fs::create_dir_all(&directory).unwrap();
    for (name, span) in [
        ("beach-enhanced-far.png", 640.0),
        ("beach-enhanced-mid.png", 160.0),
        ("beach-enhanced-close.png", 60.0),
    ] {
        let pixels = render(&mut enhanced, span);
        write_bgra_png(&directory.join(name), &pixels, 512, 512);
    }
    for (name, span) in [
        ("beach-classic-far.png", 640.0),
        ("beach-classic-mid.png", 160.0),
        ("beach-classic-close.png", 60.0),
    ] {
        let pixels = render(&mut classic, span);
        write_bgra_png(&directory.join(name), &pixels, 512, 512);
    }
    for (name, span) in [("beach-enhanced-320.png", 320.0), ("beach-classic-320.png", 320.0)] {
        let source = if name.contains("enhanced") { &mut enhanced } else { &mut classic };
        let pixels = render(source, span);
        write_bgra_png(&directory.join(name), &pixels, 512, 512);
    }

    let enhanced_far = render(&mut enhanced, 640.0);
    let enhanced_mid = render(&mut enhanced, 160.0);
    let enhanced_close = render(&mut enhanced, 60.0);
    let classic_far = render(&mut classic, 640.0);
    let classic_mid = render(&mut classic, 160.0);
    let luma = |pixels: &[u8], x: usize, y: usize| {
        let i = (y * 512 + x) * 4;
        (u32::from(pixels[i]) + u32::from(pixels[i + 1]) + u32::from(pixels[i + 2])) as f32 / 3.0
    };
    // Large-scale staining: average each interior 32px block, then measure
    // how much the block means disagree. A uniform beach stays near zero;
    // the ghosted clump patches this regression removes measured 2.9 far
    // and 4.6 at gameplay zoom.
    let blotch = |pixels: &[u8]| {
        let mut means = Vec::new();
        for by in (16..512 - 48).step_by(32) {
            for bx in (16..512 - 48).step_by(32) {
                let mut sum = 0.0;
                for y in (by..by + 32).step_by(2) {
                    for x in (bx..bx + 32).step_by(2) {
                        sum += luma(pixels, x, y);
                    }
                }
                means.push(sum / 256.0);
            }
        }
        let mean = means.iter().sum::<f32>() / means.len() as f32;
        (means.iter().map(|m| (m - mean) * (m - mean)).sum::<f32>() / means.len() as f32).sqrt()
    };
    // Fine detail: pixel-level disagreement inside one central 64px square,
    // which is what living texture grain looks like up close.
    let grain = |pixels: &[u8]| {
        let mut values = Vec::new();
        for y in 224..288 {
            for x in 224..288 {
                values.push(luma(pixels, x, y));
            }
        }
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        (values.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / values.len() as f32).sqrt()
    };
    assert!(
        blotch(&enhanced_far) < 2.0,
        "enhanced far zoom still stains the beach: block deviation {}",
        blotch(&enhanced_far)
    );
    assert!(
        blotch(&enhanced_mid) < 2.6,
        "enhanced gameplay zoom still stains the beach: block deviation {}",
        blotch(&enhanced_mid)
    );
    assert!(
        blotch(&classic_far) < 0.5 && blotch(&classic_mid) < 0.5,
        "classic beach lost its uniform mip average: far {} mid {}",
        blotch(&classic_far),
        blotch(&classic_mid)
    );
    assert!(
        grain(&enhanced_close) > 4.0,
        "enhanced close zoom lost the sand grain the mix exists to protect: {}",
        grain(&enhanced_close)
    );
}
