use super::*;

#[test]
fn camera_culling_uses_render_axes_and_keeps_overhanging_blades() {
    let bounds = ChunkLightBounds { min: [0., 90., 0.], max: [10., 100., 3.] };
    let view = |x, y, z| Mat4::from_translation(-Vec3::new(x, y, z));
    assert!(bounds.projected_scale(&view(5., 0., 95.)).is_some());
    assert!(bounds.projected_scale(&view(16., 7., 95.)).is_some());
    assert!(bounds.projected_scale(&view(5., 95., 0.)).is_none());
    assert!(bounds.projected_scale(&view(-15., 0., 95.)).is_none());
}

#[test]
fn projected_scale_bounds_the_nearest_grass_even_across_the_eye_plane() {
    let vp = Mat4::perspective_rh(1.2, 1.5, 1., 5000.);
    let scale = |near: f32| ChunkLightBounds {
        min: [-10., -3000., 0.],
        max: [10., -near, 3.],
    }.projected_scale(&vp).unwrap();
    assert!(scale(2500.) < 0.0011);
    assert!(scale(1000.) >= vp.y_axis.y / 1000.);
    assert!(scale(-1.) > 1.);
}

#[test]
fn bordered_heightmap_chunks_cover_authored_samples_without_edge_overhang() {
    crate::test_support::ensure_ambient_host();
    // C++ HeightMap.cpp converts every full-map sample i to
    // (i - border) * MAP_XY_FACTOR. The playable world is only the
    // interior; the renderer still has geometry for the authored border.
    let mut heightmap = HeightMap::new(24, 24, 255.0, 10.0);
    heightmap.border_size = 2;
    heightmap.set_height_at_index(0, 0, 1.0);
    heightmap.set_height_at_index(23, 23, 0.5);
    let config = TerrainConfig {
        world_size: (200.0, 200.0),
        chunk_size: 64,
        ..TerrainConfig::default()
    };
    let mut manager = ChunkManager::with_config(config.clone());
    manager.load_heightmap(&heightmap, &config).unwrap();

    assert!(
        manager
            .get_chunk_at_position(&Vec3::new(-10.0, 0.0, -10.0))
            .is_some()
    );
    assert!(
        manager
            .get_chunk_at_position(&Vec3::new(205.0, 0.0, 205.0))
            .is_some()
    );
    assert!(
        manager
            .get_chunk_at_position(&Vec3::new(211.0, 0.0, 211.0))
            .is_none()
    );
    let southwest = manager
        .get_chunk_at_position(&Vec3::new(-20.0, 0.0, -20.0))
        .unwrap();
    assert!((southwest.heights[0][0] - 255.0).abs() < 0.001);
    let northeast = manager
        .get_chunk_at_position(&Vec3::new(210.0, 0.0, 210.0))
        .unwrap();
    assert!((northeast.heights.last().unwrap().last().unwrap() - 127.5).abs() < 0.001);

    for chunk in manager.chunks.values_mut() {
        chunk.generate_geometry(3).unwrap();
        for vertex in &chunk.vertices {
            let position = vertex.position();
            assert!(
                (-20.0..=210.0).contains(&position.x),
                "vertex x={}",
                position.x
            );
            assert!(
                (-20.0..=210.0).contains(&position.z),
                "vertex z={}",
                position.z
            );
        }
    }
}

#[test]
fn test_chunk_creation() {
    crate::test_support::ensure_ambient_host();
    let chunk = TerrainChunk::new(1, Vec3::new(0.0, 0.0, 0.0), 64.0);
    assert_eq!(chunk.id, 1);
    assert_eq!(chunk.size, 64.0);
    assert!(chunk.dirty);
    assert!(!chunk.visible);
}

#[test]
fn frustum_culling_keeps_the_clip_volume_and_camera_fallback() {
    let frustum = ViewFrustum::default();
    let crossing = TerrainChunk::new(0, Vec3::new(-8.0, 0.0, -8.0), 16.0);
    assert!(crossing.is_visible_in(
        frustum.projection_matrix * frustum.view_matrix,
        || panic!("a box that crosses the clip volume needs no camera fallback"),
    ));

    let nearby = TerrainChunk::new(1, Vec3::new(300.0, 0.0, 200.0), 32.0);
    let distant = TerrainChunk::new(2, Vec3::new(1024.0, 0.0, 960.0), 32.0);
    assert!(nearby.is_visible(&frustum));
    assert!(!distant.is_visible(&frustum));
}

#[test]
fn test_chunk_bounds() {
    crate::test_support::ensure_ambient_host();
    let bounds = ChunkBounds {
        min: Vec3::new(-10.0, -5.0, -10.0),
        max: Vec3::new(10.0, 5.0, 10.0),
    };

    assert!(bounds.contains_point(&Vec3::new(0.0, 0.0, 0.0)));
    assert!(!bounds.contains_point(&Vec3::new(15.0, 0.0, 0.0)));
}

#[test]
fn test_chunk_manager_creation() {
    crate::test_support::ensure_ambient_host();
    let config = TerrainConfig::default();
    let manager = ChunkManager::with_config(config);
    assert_eq!(manager.chunks.len(), 0);
    assert_eq!(manager.next_chunk_id, 1);
}

#[test]
fn test_chunk_region_creation() {
    crate::test_support::ensure_ambient_host();
    let config = TerrainConfig::default();
    let mut manager = ChunkManager::with_config(config);

    let result = manager.create_chunks_for_region(
        Vec3::new(-64.0, 0.0, -64.0),
        Vec3::new(64.0, 0.0, 64.0),
        64.0,
    );

    assert!(result.is_ok());
    assert_eq!(manager.chunks.len(), 4); // 2x2 grid
}

#[test]
fn test_lod_calculation() {
    crate::test_support::ensure_ambient_host();
    let mut chunk = TerrainChunk::new(1, Vec3::new(0.0, 0.0, 0.0), 64.0);
    let config = TerrainConfig::default();

    // Close camera - should be LOD 0
    chunk.update_lod(&Vec3::new(25.0, 0.0, 0.0), &config);
    assert_eq!(chunk.lod_level, 0);

    chunk.update_lod(&Vec3::new(250.0, 0.0, 0.0), &config);
    assert_eq!(chunk.lod_level, 1);

    chunk.update_lod(&Vec3::new(500.0, 0.0, 0.0), &config);
    assert_eq!(chunk.lod_level, 2);

    // Very distant camera - should be coarsest LOD
    chunk.update_lod(&Vec3::new(1500.0, 0.0, 0.0), &config);
    assert_eq!(chunk.lod_level, 4);
}

#[test]
fn generate_geometry_uses_p0_p2_split_like_cpp_heightmap() {
    let mut chunk = TerrainChunk::new(1, Vec3::new(32.0, 0.0, 32.0), 64.0);
    chunk.heights = vec![vec![0.0, 10.0], vec![20.0, 30.0]];

    chunk.generate_geometry(4).unwrap();

    let center = &chunk.vertices[5];
    let center_height = center.position().y;
    assert!(
        center_height > 10.0 && center_height < 20.0,
        "center vertex should interpolate chunk heights, got {center_height}"
    );
    assert_eq!(chunk.indices.len(), 3 * 3 * 2 * 3);
    assert_eq!(chunk.indices[0], 0);
    assert_eq!(chunk.indices[1], 1);
    assert_eq!(chunk.indices[2], 5);
    assert_eq!(chunk.indices[3], 0);
    assert_eq!(chunk.indices[4], 5);
    assert_eq!(chunk.indices[5], 4);
    let upper = chunk.sample_height_bilinear(0.25, 0.75);
    assert!(
        (upper - 17.5).abs() < 0.01,
        "upper triangle p0-p2 plane, got {upper}"
    );

    let last_col_top = chunk.vertices[3].position().y;
    assert!(
        (last_col_top - 10.0).abs() < 0.001,
        "top-right corner should preserve corner height, got {last_col_top}"
    );
}

#[test]
fn terrain_normal_uses_source_sample_spacing_across_mesh_lods() {
    crate::test_support::ensure_ambient_host();
    // C++ HeightMap.cpp builds its normal vectors from neighboring map
    // samples separated by MAP_XY_FACTOR. The output should not steepen
    // when the chunk mesh changes from 17 to 65 vertices during zoom.
    let mut chunk = TerrainChunk::new(1, Vec3::new(32.0, 0.0, 32.0), 64.0);
    let sample_step = 64.0 / 7.0;
    chunk.heights = (0..8)
        .map(|z| vec![z as f32 * sample_step * 0.2; 8])
        .collect();
    let expected = Vec3::new(0.0, 1.0, -0.2).normalize();

    for resolution in [17, 65] {
        chunk.generate_geometry(resolution).unwrap();
        let center = (resolution / 2 * resolution + resolution / 2) as usize;
        let normal = Vec3::from_array(chunk.vertices[center].normal);
        assert!(
            normal.distance(expected) < 0.02,
            "resolution {resolution} normal {normal:?} differs from source slope {expected:?}"
        );
    }
}

#[test]
fn generate_geometry_bakes_do_the_dynamic_light_into_vertex_color() {
    crate::test_support::ensure_ambient_host();
    use crate::fx_list::{DisplayLightPulse, DisplayLightScene, do_the_dynamic_light};
    let mut scene = DisplayLightScene::default();
    assert!(scene.create_pulse(DisplayLightPulse {
        pos: [0.0, 0.0, 0.0],
        color: [1.0, 0.0, 0.0],
        inner_radius: 10.0,
        outer_radius: 80.0,
        increase_frames: 0,
        decay_frames: 0,
    }));

    let mut chunk = TerrainChunk::new(1, Vec3::new(0.0, 0.0, 0.0), 32.0);
    chunk.heights = vec![vec![0.0, 0.0], vec![0.0, 0.0]];
    chunk.generate_geometry(3).unwrap();
    assert!(!chunk.vertices.is_empty());
    // White global fill clamps added light; C++ vbMirror is sun-lit gray.
    for base in &mut chunk.base_colors {
        *base = [0.2, 0.2, 0.2, 1.0];
    }
    let lights = scene.lights();
    chunk.apply_dynamic_lights(lights);
    let v = &chunk.vertices[0];
    let expected = do_the_dynamic_light(
        [v.position[0], v.position[2], v.position[1]],
        [v.normal[0], v.normal[2], v.normal[1]],
        super::lighting::rgba_f32_to_bgra_u32([0.2, 0.2, 0.2, 1.0]),
        lights,
    );
    let expected_color = super::lighting::bgra_u32_to_rgba_f32(expected);
    for i in 0..4 {
        assert!(
            (v.color[i] - expected_color[i]).abs() < 1e-5,
            "vertex color[{i}]={} expected={}",
            v.color[i],
            expected_color[i]
        );
    }
    assert!(
        v.color[0] > v.color[1] + 0.05,
        "red pulse must raise R vs G from gray base, got {:?}",
        v.color
    );

    // Shipped wgpu FS must multiply sample by this baked color (no fake N·L).
    let shaded = TerrainChunk::modulate_terrain_sample_by_vb_color([1.0, 1.0, 1.0], v.color);
    assert!((shaded[0] - v.color[0]).abs() < 1e-5);
    assert!((shaded[1] - v.color[1]).abs() < 1e-5);
    assert!(shaded[0] > shaded[1] + 0.05);

    let shader = include_str!("../../shaders/terrain.wgsl");
    assert!(
        shader.contains("out.color = vec4f(painted_sun(vertex.color.rgb), vertex.color.a)"),
        "terrain VS must pass baked doTheDynamicLight color"
    );
    assert!(
        include_str!("../shaders/terrain_camera.wgsl")
            .contains("if (u32(camera.position.w + 0.5) & 144u) != 128u { return light; }"),
        "only the painted preset, by day, may change the baked color"
    );
    assert!(
        shader.contains("final_color.rgb * in.color.rgb"),
        "terrain FS must modulate by vb.diffuse"
    );
    assert!(
        !shader.contains("light_dir = normalize(vec3<f32>(0.3, 0.7, 0.2))"),
        "terrain FS must not fake-N·L after HeightMap bake"
    );
    // Enhanced computes sky light at vertices, Classic in the fragment.
    // Check the shared function, independent of local coordinate names.
    let sky = shader.split_once("fn sky_modulation(").unwrap().1.split_once("\n}").unwrap().0;
    assert!(sky.contains("mode & 1u") && sky.contains("mode & 2u"));
    assert!(sky.contains("smooth_fbm(") && sky.contains("smooth_value_noise("));
    assert!(!sky.contains("hash2("), "sky must use smooth interpolated noise");
    assert!(shader.contains("sky_modulation(world_position.xz, mode)"));
    assert!(shader.contains("sky_modulation(in.world_position.xz, u32(mode))"));
    assert!(!shader.contains("final_color.rgb * cloud * noise"));

    let sea_shader = include_str!("../shaders/water_sea.wgsl");
    assert!(
        !sea_shader.contains("in.tex_coords * 0.25"),
        "sea water FS must not map per-tile UVs across the clamped reflection texture"
    );
    assert!(
        sea_shader.contains("in.world_position.xz") && sea_shader.contains("in.proj_clip"),
        "sea water FS must use seamless world-space ripples and screen-projected reflection"
    );
}

#[test]
fn dynamic_light_expiry_restores_static_color_once_then_skips_quiet_frames() {
    crate::test_support::ensure_ambient_host();
    use crate::fx_list::{DisplayLightPulse, DisplayLightScene};
    let mut scene = DisplayLightScene::default();

    let mut chunk = TerrainChunk::new(1, Vec3::ZERO, 32.0);
    chunk.heights = vec![vec![0.0; 2]; 2];
    chunk.generate_geometry(3).unwrap();
    for base in &mut chunk.base_colors {
        *base = [0.2, 0.2, 0.2, 1.0];
    }
    chunk.apply_dynamic_lights(&[]);
    let static_color = chunk.vertices[0].color;

    let mut manager = ChunkManager::with_config(TerrainConfig {
        lod_near_distance: 10_000.0,
        ..TerrainConfig::default()
    });
    manager.chunks.insert(chunk.id, chunk);
    assert!(scene.create_pulse(DisplayLightPulse {
        pos: [0.0, 0.0, 0.0],
        color: [1.0, 0.0, 0.0],
        inner_radius: 10.0,
        outer_radius: 80.0,
        increase_frames: 0,
        decay_frames: 0,
    }));

    manager.update_with_dynamic_lights(scene.lights()).unwrap();
    let lit_color = manager.get_chunk(1).unwrap().vertices[0].color;
    assert!(lit_color[0] > lit_color[1] + 0.05, "{lit_color:?}");

    scene.clear_lights();
    manager.set_camera(Vec3::new(5_000.0, 0.0, 5_000.0));
    manager.set_view_frustum(ViewFrustum {
        view_matrix: Mat4::from_translation(Vec3::new(-5_000.0, 0.0, -5_000.0)),
        ..ViewFrustum::default()
    });
    manager.update().unwrap();
    assert_eq!(manager.get_chunk(1).unwrap().vertices[0].color, lit_color);

    manager.set_camera(Vec3::ZERO);
    manager.set_view_frustum(ViewFrustum::default());
    manager.update().unwrap();
    assert_eq!(
        manager.get_chunk(1).unwrap().vertices[0].color,
        static_color
    );

    // A distinct value detects an unnecessary per-vertex repack on a
    // subsequent empty-light frame without relying on elapsed time.
    let sentinel = [0.123, 0.234, 0.345, 1.0];
    manager.chunks.get_mut(&1).unwrap().vertices[0].color = sentinel;
    manager.update().unwrap();
    assert_eq!(manager.get_chunk(1).unwrap().vertices[0].color, sentinel);
}

#[test]
fn cached_chunk_view_refreshes_after_camera_and_config_changes() {
    let mut manager = ChunkManager::new();
    let min = Vec3::new(4_000.0, 0.0, 4_000.0);
    let max = min + Vec3::new(32.0, 0.0, 32.0);
    manager.create_chunks_for_region(min, max, 32.0).unwrap();
    let center = min + Vec3::new(16.0, 0.0, 16.0);
    manager.get_chunk_at_position_mut(&center).unwrap().heights = vec![vec![0.0; 2]; 2];

    manager.update().unwrap();
    assert!(!manager.get_chunk(1).unwrap().visible);
    manager.update().unwrap();
    assert!(!manager.get_chunk(1).unwrap().visible);

    manager.set_view_frustum(ViewFrustum {
        view_matrix: Mat4::from_translation(-center),
        ..ViewFrustum::default()
    });
    manager.set_camera(center + Vec3::new(3.0, 0.0, 0.0));
    manager.update().unwrap();
    let chunk = manager.get_chunk(1).unwrap();
    assert!(chunk.visible);
    assert_eq!(chunk.camera_distance, 3.0);
    assert_eq!(chunk.lod_level, 0);

    let mut config = manager.config().clone();
    config.lod_near_distance = 0.0;
    config.lod_medium_distance = 0.0;
    config.lod_far_distance = 1.0;
    manager.set_config(config);
    manager.update().unwrap();
    let chunk = manager.get_chunk(1).unwrap();
    assert_eq!(chunk.lod_level, 4);
}

#[test]
fn managed_distant_pulses_keep_exact_cpu_colors_through_restore() {
    use crate::fx_list::{DisplayLightPulse, DisplayLightScene};

    let mut manager = ChunkManager::new();
    manager.load_heightmap(&HeightMap::new(8, 8, 255.0, 10.0), &TerrainConfig::default()).unwrap();
    let mut scene = DisplayLightScene::default();
    assert!(scene.create_pulse(DisplayLightPulse {
        pos: [15.0, 15.0, 20.0],
        color: [0.4, 0.0, 0.0],
        inner_radius: 10.0,
        outer_radius: 40.0,
        increase_frames: 0,
        decay_frames: 0,
    }));
    let near = scene.lights().to_vec();
    let mut far = near.clone();
    far[0].pos[0] = 5_000.0;
    let mut farther = far.clone();
    farther[0].pos[1] = 5_000.0;
    let mixed = [far[0].clone(), near[0].clone(), farther[0].clone(), near[0].clone()];
    for (lights, mode) in [
        (mixed.as_slice(), ChunkLightMode::PossiblyLit),
        (near.as_slice(), ChunkLightMode::PossiblyLit),
        (far.as_slice(), ChunkLightMode::Quantized),
        (farther.as_slice(), ChunkLightMode::Quantized),
        (near.as_slice(), ChunkLightMode::PossiblyLit),
        (&[][..], ChunkLightMode::Static),
    ] {
        manager.update_with_dynamic_lights(lights).unwrap();
        let chunk = manager.get_chunk(1).unwrap();
        assert_eq!(chunk.light_mode, Some(mode));
        let mut unculled = chunk.clone();
        unculled.apply_dynamic_lights(lights);
        for (cached, fresh) in chunk.vertices.iter().zip(unculled.vertices) {
            assert_eq!(cached.color.map(f32::to_bits), fresh.color.map(f32::to_bits));
        }
    }
}

#[test]
fn cpu_light_bake_reuses_colors_until_lighting_or_geometry_changes() {
    crate::test_support::ensure_ambient_host();
    use crate::fx_list::{DisplayLightPulse, DisplayLightScene};

    let mut manager = ChunkManager::with_config(TerrainConfig {
        lod_near_distance: 10_000.0,
        ..TerrainConfig::default()
    });
    manager
        .create_chunks_for_region(Vec3::ZERO, Vec3::new(32.0, 0.0, 32.0), 32.0)
        .unwrap();
    let center = Vec3::new(16.0, 0.0, 16.0);
    let mut scene = DisplayLightScene::default();
    assert!(scene.create_pulse(DisplayLightPulse {
        pos: [16.0, 16.0, 10.0],
        color: [0.25, 0.0, 0.0],
        inner_radius: 10.0,
        outer_radius: 80.0,
        increase_frames: 0,
        decay_frames: 0,
    }));
    let mut lights = scene.lights().to_vec();
    let gray = [0.2, 0.2, 0.2, 1.0];
    let chunk = manager.get_chunk_at_position_mut(&center).unwrap();
    chunk.heights = vec![vec![0.0; 2]; 2];
    chunk.generate_geometry(3).unwrap();
    chunk.base_colors.fill(gray);

    manager.update_with_dynamic_lights(&lights).unwrap();
    let chunk = manager.get_chunk(1).unwrap();
    let lit = chunk.vertices[0].color;
    assert!(lit[0] > lit[1], "{lit:?}");
    let light_revision = chunk.baked_light_revision.unwrap();

    // Check that repeated updates skip the vertex walk, even when the
    // source light advances its clock without changing its current color.
    let sentinel = [0.125, 0.25, 0.375, 1.0];
    manager.chunks.get_mut(&1).unwrap().vertices[0].color = sentinel;
    manager.update_with_dynamic_lights(&lights).unwrap();
    lights[0].cur_decay_frames = 1;
    manager.update_with_dynamic_lights(&lights).unwrap();
    let chunk = manager.get_chunk(1).unwrap();
    assert_eq!(chunk.vertices[0].color, sentinel);
    assert_eq!(chunk.baked_light_revision, Some(light_revision));

    // The public mutable accessor must invalidate the cached bake.
    manager.get_chunk_at_position_mut(&center).unwrap().base_colors[0] = [0.0; 4];
    manager.update_with_dynamic_lights(&lights).unwrap();
    let chunk = manager.get_chunk(1).unwrap();
    assert_ne!(chunk.vertices[0].color, sentinel);
    assert_eq!(chunk.vertices[0].color[3], 0.0);
    assert_eq!(chunk.baked_light_revision, Some(light_revision));

    lights[0].color = [0.0, 0.0, 0.25];
    manager.update_with_dynamic_lights(&lights).unwrap();
    let chunk = manager.get_chunk(1).unwrap();
    assert!(chunk.vertices[0].color[2] > chunk.vertices[0].color[0]);
    assert_ne!(chunk.baked_light_revision, Some(light_revision));

    let geometry_revision = chunk.geometry_revision;
    manager.get_chunk_at_position_mut(&center).unwrap().dirty = true;
    manager.update_with_dynamic_lights(&lights).unwrap();
    let chunk = manager.get_chunk(1).unwrap();
    assert!(chunk.geometry_revision > geometry_revision);
    assert_eq!(chunk.baked_light_revision, Some(manager.dynamic_light_revision));
    let mut freshly_baked = chunk.clone();
    freshly_baked.apply_dynamic_lights(&lights);
    for (cached, fresh) in chunk.vertices.iter().zip(freshly_baked.vertices) {
        assert_eq!(cached.color, fresh.color);
    }
}

#[test]
fn load_heightmap_preserves_exact_edge_samples_for_render_chunks() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(4, 4, 100.0, 1.0);
    heightmap.set_height_at_index(3, 0, 0.25);
    heightmap.set_height_at_index(0, 3, 0.5);
    heightmap.set_height_at_index(3, 3, 0.75);

    let config = TerrainConfig {
        world_size: (3.0, 3.0),
        chunk_size: 3,
        ..Default::default()
    };
    let mut manager = ChunkManager::with_config(config.clone());
    manager.load_heightmap(&heightmap, &config).unwrap();

    let chunk = manager.get_chunk(1).unwrap();
    let top_right = *chunk.heights.first().and_then(|row| row.last()).unwrap();
    let bottom_left = chunk
        .heights
        .last()
        .and_then(|row| row.first())
        .copied()
        .unwrap();
    let bottom_right = chunk
        .heights
        .last()
        .and_then(|row| row.last())
        .copied()
        .unwrap();

    assert!((top_right - 25.0).abs() < 0.001);
    assert!((bottom_left - 50.0).abs() < 0.001);
    assert!((bottom_right - 75.0).abs() < 0.001);
}
