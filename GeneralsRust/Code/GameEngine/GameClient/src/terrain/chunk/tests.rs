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
    let pitched = vp * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let bounds = ChunkLightBounds { min: [-5., -5., -500.], max: [5., 5., -480.] };
    let center = pitched * Vec3::new(0., -490., 0.).extend(1.);
    let gpu_scale = Vec3::new(pitched.x_axis.y, pitched.y_axis.y, pitched.z_axis.y).length() / center.w;
    assert!(gpu_scale > 0.0013);
    assert!(bounds.projected_scale(&pitched).unwrap() >= gpu_scale);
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

#[test]
fn unchanged_view_skips_work_until_the_ground_or_camera_changes() {
    let mut manager = ChunkManager::new();
    let map = HeightMap::new(8, 8, 255., 10.);
    manager.load_heightmap(&map, &TerrainConfig::default()).unwrap();
    assert!(manager.refresh_with_dynamic_lights(&[]).unwrap());
    let first = manager.get_stats().geometry_updates;
    assert!(first > 0);
    assert!(!manager.refresh_with_dynamic_lights(&[]).unwrap());
    manager.mark_region_dirty(0., 0., 80., 80.);
    manager.refresh_dirty_chunks(&map);
    assert!(manager.refresh_with_dynamic_lights(&[]).unwrap());
    assert!(manager.get_stats().geometry_updates > first);
    assert!(!manager.refresh_with_dynamic_lights(&[]).unwrap());
    manager.set_camera(Vec3::new(10., 30., 10.));
    assert!(manager.refresh_with_dynamic_lights(&[]).unwrap());
    manager.clear();
    assert!(manager.refresh_with_dynamic_lights(&[]).unwrap());
    assert_eq!(manager.get_stats().visible_chunks, 0);
}
