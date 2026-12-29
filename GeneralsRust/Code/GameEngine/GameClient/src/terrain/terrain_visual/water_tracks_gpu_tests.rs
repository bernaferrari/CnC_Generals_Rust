use super::*;
use crate::terrain::water_tracks::{WaterTrackDrawRange, WaterTrackType, WaterTrackVertex, WaterTracksFlush};

#[test]
#[ignore = "requires a serialized native GPU"]
fn unchanged_water_and_shoreline_keep_their_gpu_buffers() {
    use game_engine::common::common_services::{CommonServices, with_common_services};

    let (device, queue) = native_water_test_device();
    let mut visual = TerrainVisualImpl::new();
    visual.gpu.device = Some(Arc::clone(&device));
    visual.gpu.queue = Some(Arc::clone(&queue));
    let points = [[0.0, 0.0, 1.0], [4.0, 0.0, 1.0], [4.0, 4.0, 1.0], [0.0, 4.0, 1.0]];
    visual.overlays.overlay.shoreline_tiles.push(crate::terrain::ShoreLineTile {
        packed_xy: 0,
        verts: points,
        t: [0.0, 0.25, 0.5, 0.75],
        flip: false,
    });
    visual.set_map_water_areas(vec![TerrainWaterArea {
        points: points.to_vec(),
        is_river: false,
        river_start: 0,
    }]);
    visual.rebuild_all_overlays();
    let buffers = |visual: &TerrainVisualImpl| {
        let water = &visual.water.polygon_water_meshes[0];
        let shore = &visual.water.shoreline_meshes[0];
        (water.vertex_buffer.clone(), shore.vertex_buffer.clone())
    };
    let (first_water, first_shore) = buffers(&visual);
    // Client-frame refresh and a separate dirty-overlay flush can run together.
    visual.sync_polygon_water_meshes(&device).unwrap();
    visual.rebuild_all_overlays();
    assert_eq!(buffers(&visual), (first_water.clone(), first_shore.clone()));

    visual.overlays.overlay.river_v_origin += 0.002;
    visual.sync_polygon_water_meshes(&device).unwrap();
    let (advanced_water, unchanged_shore) = buffers(&visual);
    assert_eq!(advanced_water, first_water, "standing water animates in the shader");
    assert_eq!(unchanged_shore, first_shore);

    let elevated = points.map(|[x, y, z]| [x, y, z + 1.0]);
    visual.set_map_water_areas(vec![TerrainWaterArea {
        points: elevated.to_vec(),
        is_river: false,
        river_start: 0,
    }]);
    let (replaced_water, _) = buffers(&visual);
    assert_ne!(replaced_water, advanced_water);
    let common = Arc::new(CommonServices::new());
    with_common_services(&common, || visual.init_gpu_resources(device.clone(), queue)).unwrap();
    visual.rebuild_all_overlays();
    let (recreated_water, recreated_shore) = buffers(&visual);
    assert_ne!(recreated_water, replaced_water);
    assert_ne!(recreated_shore, first_shore);

    // A mixed map still needs the river's changing texture coordinates.
    // With no upload queue a rebake replaces the shared vertex buffer.
    visual.set_map_water_areas(vec![
        TerrainWaterArea {
            points: elevated.to_vec(),
            is_river: false,
            river_start: 0,
        },
        TerrainWaterArea {
            points: vec![[0., 5., 0.], [0., 5., 20.], [40., 5., 20.], [40., 5., 0.]],
            is_river: true,
            river_start: 0,
        },
    ]);
    let river = visual.water.polygon_water_meshes[1].vertex_buffer.clone();
    visual.overlays.overlay.river_v_origin += 0.002;
    visual.sync_polygon_water_meshes(&device).unwrap();
    assert_ne!(visual.water.polygon_water_meshes[1].vertex_buffer, river);

    visual.set_map_water_areas(Vec::new());
    assert!(visual.water.polygon_water_meshes.is_empty());
}

fn water_test_bounds(areas: &[TerrainWaterArea]) -> (Vec2, Vec2) {
    let (min, max) = areas.iter().flat_map(|area| &area.points).fold(
        (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
        |(min, max), p| {
            let v = Vec2::new(p[0], p[2]);
            (min.min(v), max.max(v))
        },
    );
    (min - Vec2::splat(20.0), max + Vec2::splat(20.0))
}

fn water_diffuse_test_lighting(count: usize) -> crate::terrain::chunk::TerrainStaticLighting {
    let lights = [
        (Vec3::NEG_Y, [0.125, 0.25, 0.0]),
        (Vec3::NEG_Y * 0.5, [0.25, 0.0, 0.5]),
        (Vec3::Y * 0.5, [1.0; 3]),
    ];
    crate::terrain::chunk::TerrainStaticLighting {
        lights: lights[..count].to_vec(),
        ambient: [0.125; 3],
        scorch_diffuse: [0.0; 3],
    }
}

fn admit_water_diffuse_test_presentation(visual: &mut TerrainVisualImpl) {
    let mut rules = visual.water_rules();
    rules.feather_water = 0;
    visual.admit_water_rules(rules);
    let mut water = visual.water_presentation().clone();
    water.standing_water_color = (1.0, 1.0, 1.0);
    for setting in &mut water.settings {
        setting.surface_color = (255.0, 255.0, 255.0, 128.0);
    }
    visual.admit_water_presentation(&water).unwrap();
}

#[test]
fn water_diffuse_uses_every_admitted_terrain_light_and_cpp_truncation() {
    let mut visual = TerrainVisualImpl::new();
    admit_water_diffuse_test_presentation(&mut visual);
    visual.set_lighting(
        Some(Vec3::NEG_Y.to_array()),
        Some([0.125, 0.25, 0.0]),
        Some([0.125; 3]),
        None,
        None,
    );
    let standalone = visual.standing_water_diffuse_packed();
    let default_lighting = visual.sources.chunk_manager.static_lighting().clone();
    assert!(!visual.admit_static_lighting(default_lighting));
    let admitted_default = visual.standing_water_diffuse_packed();
    let colors: [_; 4] = std::array::from_fn(|count| {
        visual.admit_static_lighting(water_diffuse_test_lighting(count));
        visual.standing_water_diffuse_packed()
    });
    visual.set_lighting(
        Some(Vec3::Y.to_array()),
        Some([0.0; 3]),
        Some([0.0; 3]),
        None,
        None,
    );
    let complete_after_standalone_setter = visual.standing_water_diffuse_packed();
    let mut water = visual.water_presentation().clone();
    water.standing_water_color = (0.6, 0.7, 1.0);
    visual.admit_water_presentation(&water).unwrap();
    let override_color = visual.standing_water_diffuse_packed();
    eprintln!(
        "Water diffuse for zero through three admitted lights {colors:08x?}, authored override {override_color:08x}"
    );
    // Original W3DWater.cpp sum/pack with BaseType.h REAL_TO_INT.
    assert_eq!(colors, [0x801f_1f1f, 0x803f_5f1f, 0x805f_5f5f, 0x805f_5f5f]);
    assert_eq!(standalone, 0x803f_5f1f);
    assert_ne!(admitted_default, standalone);
    assert_eq!(complete_after_standalone_setter, colors[3]);
    assert_eq!(override_color, 0x8099_b2ff);
}

fn legacy_shroud_binding(
    visual: &TerrainVisualImpl,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    cells: &[u8],
    width: u32,
    height: u32,
) -> wgpu::BindGroup {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("prior RGBA terrain shroud test control"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let pixels: Vec<_> = cells
        .iter()
        .flat_map(|&cell| [cell, cell, cell, 255])
        .collect();
    queue.write_texture(
        texture.as_image_copy(),
        &pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * width),
            rows_per_image: Some(height),
        },
        size,
    );
    let view = texture.create_view(&Default::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("prior RGBA terrain shroud test control"),
        layout: visual.overlays.shroud_gpu.bind_layout.as_ref().unwrap(),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(
                    visual.overlays.shroud_gpu.sampler.as_ref().unwrap(),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: visual
                    .overlays.shroud_gpu
                    .params
                    .as_ref()
                    .unwrap()
                    .as_entire_binding(),
            },
        ],
    })
}

#[test]
#[ignore = "requires native GPU and the retail Zero Hour MapsZH.big"]
fn tournament_b_water_tracks_upload_one_mesh() {
    use game_engine::common::system::big_file_system::BigFileSystem;
    use std::io::Read;

    let assets_dir =
        std::env::var_os("GENERALS_ASSETS_DIR").expect("retail Zero Hour assets required");
    let mut files = BigFileSystem::new();
    files
        .open_archive_file(Path::new(&assets_dir).join("Data").join("MapsZH.big"))
        .unwrap();
    let mut bytes = Vec::new();
    files
        .open_file("Maps/TournamentB/TournamentB.wak", 0)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    let records = crate::terrain::water_tracks::decode_wak_records(&bytes).unwrap();
    let mut visual = TerrainVisualImpl::new();
    assert_eq!(visual.water_tracks_mut().load_records(&records).len(), 921);
    let (device, queue) = native_water_test_device();
    visual.gpu.device = Some(device);
    visual.gpu.queue = Some(queue);
    visual.flush_water_tracks();

    assert_eq!(visual.last_water_tracks_flush().ranges.len(), 921);
    assert_eq!(visual.water_fx.water_track_meshes.len(), 1);
    assert_eq!(visual.water_fx.water_track_meshes[0].index_count, 921 * 6);
    assert_eq!(visual.water_fx.water_track_meshes[0].texture_name, "wave256.tga");

    let indices = visual.water_fx.water_track_meshes[0].index_buffer.clone();
    let vertices = visual.water_fx.water_track_meshes[0].vertex_buffer.clone();
    let initial_vertices = visual.last_water_tracks_flush().vertices.clone();
    for _ in 0..30 {
        visual.flush_water_tracks();
        assert_eq!(visual.water_fx.water_track_meshes.len(), 1);
        assert_eq!(visual.water_fx.water_track_meshes[0].index_buffer, indices);
        assert_ne!(visual.water_fx.water_track_meshes[0].vertex_buffer, vertices);
    }
    assert_ne!(visual.last_water_tracks_flush().vertices, initial_vertices);
}

#[test]
#[ignore = "requires native GPU and the retail Generals Textures.big"]
fn stock_wake_texture_keeps_the_original_seven_dds_levels() {
    use game_engine::common::common_services::{CommonServices, with_common_services};
    use game_engine::common::system::big_file_system::BigArchiveBackend;
    use game_engine::common::system::file_system::get_file_system;
    use game_engine::common::system::subsystem_interface::SubsystemInterface;

    let base = std::env::var_os("GENERALS_BASE_DIR").expect("retail base Generals assets required");
    let archive = Path::new(&base).join("Data").join("Textures.big");
    let source = tempfile::tempdir().unwrap();
    std::fs::hard_link(archive, source.path().join("Textures.big")).unwrap();
    let common = Arc::new(CommonServices::new());
    with_common_services(&common, || {
        let mut backend = BigArchiveBackend::new();
        backend.add_search_path(source.path());
        {
            let files = get_file_system();
            let mut files = files.lock().unwrap();
            files.register_backend(Box::new(backend));
            files.init().unwrap();
        }
        let (device, queue) = native_water_test_device();
        let mut visual = TerrainVisualImpl::new();
        visual.create_terrain_pipeline(&device).unwrap();
        visual.create_water_pipeline(&device).unwrap();
        visual.gpu.device = Some(Arc::clone(&device));
        visual.gpu.queue = Some(queue);
        visual.ensure_named_water_bind_group(&device, "wave256.tga");
        let texture = &visual.water_gpu.water_named_bind_groups["wave256.tga"]._texture;
        assert_eq!((texture.width(), texture.height()), (256, 128));
        assert_eq!(texture.mip_level_count(), 7);
    });
}

fn set_water_test_camera(
    visual: &mut TerrainVisualImpl,
    device: &wgpu::Device,
    min: Vec2,
    max: Vec2,
) {
    set_water_test_eye(visual, device, min, max, Vec3::ZERO);
}

fn set_water_test_eye(
    visual: &mut TerrainVisualImpl,
    device: &wgpu::Device,
    min: Vec2,
    max: Vec2,
    eye: Vec3,
) {
    let scale = Vec2::splat(2.0) / (max - min);
    let projection = Mat4::from_cols_array_2d(&[
        [scale.x, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 0.0],
        [0.0, scale.y, 0.0, 0.0],
        [-1.0 - min.x * scale.x, -1.0 - min.y * scale.y, 0.5, 1.0],
    ]);
    let uniforms = TerrainUniforms {
        pulses: visual.surface_pulses(eye), wakes: visual.water_fx.surface_wakes, coastal_rocks: visual.reef_waterlines(), wash: visual.water_fx.surface_history.samples, sink_rings: Default::default(),
        water_bursts: Default::default(),
        foliage_wind: Default::default(),
        sun_meadow: visual.sun_meadow(),
        view_proj: projection.to_cols_array_2d(),
        view_matrix: Mat4::IDENTITY.to_cols_array_2d(),
        projection_matrix: projection.to_cols_array_2d(),
        camera_position: eye.extend(visual.terrain_detail_mode()).to_array(),
        time: visual.clock.time,
        grid_center_step: [0.0; 3], grid_footprint: [0.0; 4], grid_tiles: [0; 16], grid_row: [0.; 4],
        fog_color: [0.0; 4],
        fog_range: [0.0; 4],
    };
    let camera = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("water track test camera"),
        contents: bytemuck::bytes_of(&uniforms),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    visual.gpu.terrain_camera_bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: visual.gpu.terrain_camera_bind_group_layout.as_ref().unwrap(),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: camera.as_entire_binding(),
        }],
    }));
}

fn native_water_test_device() -> (Arc<wgpu::Device>, Arc<wgpu::Queue>) {
    native_water_test_device_with_limits(wgpu::Limits::default())
}

fn native_water_test_device_with_limits(
    required_limits: wgpu::Limits,
) -> (Arc<wgpu::Device>, Arc<wgpu::Queue>) {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits,
        ..Default::default()
    }))
    .unwrap();
    (Arc::new(device), Arc::new(queue))
}

