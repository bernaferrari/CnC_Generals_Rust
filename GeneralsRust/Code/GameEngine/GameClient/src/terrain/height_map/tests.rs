#[test]
fn shoreline_water_is_sampled_once_per_height_vertex() {
    let map = HeightMap::new(9, 5, 0.0, 10.0);
    let calls = std::cell::Cell::new(0);
    let tiles = map.rebuild_shoreline_tiles(|_, _| {
        calls.set(calls.get() + 1);
        1.0
    }, 2.0, true);
    assert_eq!(calls.get(), 9 * 5);
    assert_eq!(tiles.len(), 8 * 4);
    assert!(tiles.iter().all(|tile| tile.t == [0.5; 4]));
}

use super::*;

#[test]
fn test_heightmap_creation() {
    crate::test_support::ensure_ambient_host();
    let heightmap = HeightMap::new(64, 64, 100.0, 1.0);

    assert_eq!(heightmap.width, 64);
    assert_eq!(heightmap.height, 64);
    assert_eq!(heightmap.max_height, 100.0);
    assert_eq!(heightmap.heights.len(), 64 * 64);
    assert_eq!(heightmap.extra_blend_tile_ndxes.len(), 64 * 64);
}

#[test]
fn extra_blend_tile_ndxes_survive_assign_and_read_back() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(2, 2, 100.0, 1.0);
    heightmap.assign_extra_blend_tile_ndxes(vec![0, 7, 0, 3]);
    assert_eq!(heightmap.extra_blend_tile_ndxes, vec![0, 7, 0, 3]);
    assert_eq!(heightmap.get_extra_blend_tile_index(1, 0), 7);
    assert_eq!(heightmap.get_extra_blend_tile_index(1, 1), 3);
    assert_eq!(heightmap.get_extra_blend_tile_index(0, 0), 0);
}

#[test]
fn extra_blend_tile_positions_pack_i_or_j_shift_16_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(3, 3, 100.0, 1.0);
    // 3x3 samples → 2x2 cells. Extra blend at (1,0) and (0,1).
    let mut ndxes = vec![0i16; 9];
    ndxes[1] = 4; // x=1,y=0
    ndxes[3] = 2; // x=0,y=1
    heightmap.assign_extra_blend_tile_ndxes(ndxes);
    let positions = heightmap.collect_extra_blend_tile_positions();
    assert_eq!(positions, vec![1 | (0 << 16), 0 | (1 << 16)]);
}

#[test]
fn extra_blend_alpha_uv_sets_horiz_alphas_and_flip() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(2, 2, 100.0, 1.0);
    heightmap.assign_extra_blend_tile_ndxes(vec![1, 0, 0, 0]);
    let mut tiles = vec![BlendTileInfo::new(); 2];
    tiles[1].horiz = 1;
    tiles[1].inverted = FLIPPED_MASK | INVERTED_MASK;
    heightmap.assign_blended_tiles(tiles);

    let data = heightmap
        .get_extra_alpha_uv_data(0, 0)
        .expect("extra blend cell");
    assert!(data.need_flip);
    assert_eq!(data.alpha, [255, 0, 0, 255]);
    assert!(heightmap.get_extra_alpha_uv_data(1, 0).is_none());
}

#[test]
fn extra_blend_draw_mesh_has_two_triangles_per_tile() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(3, 3, 100.0, 1.0);
    let mut ndxes = vec![0i16; 9];
    ndxes[0] = 1;
    heightmap.assign_extra_blend_tile_ndxes(ndxes);
    let mesh = heightmap.build_extra_blend_draw_mesh(&[]);
    assert!(
        mesh.vertex_count() >= 6,
        "one extra-blend tile must emit two triangles"
    );
    assert_eq!(mesh.index_count(), 6);
    assert_eq!(mesh.tile_count, 1);
}

#[test]
fn extra_blend_draw_mesh_honors_need_flip() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(3, 3, 100.0, 1.0);
    let mut ndxes = vec![0i16; 9];
    ndxes[0] = 1;
    heightmap.assign_extra_blend_tile_ndxes(ndxes);

    let unflipped = heightmap.build_extra_blend_draw_mesh(&[]);
    assert!(unflipped.vertex_count() >= 6);

    let mut tiles = vec![BlendTileInfo::new(); 2];
    tiles[1].right_diagonal = 1; // uninverted right diagonal forces flip
    heightmap.assign_blended_tiles(tiles);
    let flipped = heightmap.build_extra_blend_draw_mesh(&[]);
    assert!(flipped.vertex_count() >= 6);
    assert_ne!(
        unflipped.vertices[0].position, flipped.vertices[0].position,
        "need_flip must change the first triangle winding"
    );
    assert!(
        heightmap
            .get_extra_alpha_uv_data(0, 0)
            .expect("tile")
            .need_flip
    );
}

#[test]
fn extra_blend_overlay_changes_composed_pixels_vs_first_blend_only() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(1, 1, 255.0, 1.0);
    heightmap.tile_ndxes[0] = 0;
    heightmap.blend_tile_ndxes[0] = 1;
    heightmap.extra_blend_tile_ndxes[0] = 0;

    let source_tiles: Box<[Option<crate::terrain::textures::TileData>; NUM_SOURCE_TILES]> =
        vec![None; NUM_SOURCE_TILES]
            .into_boxed_slice()
            .try_into()
            .expect("source tile array size");
    let mut blend_tiles: Box<[crate::terrain::textures::BlendTileInfo; NUM_BLEND_TILES]> =
        vec![crate::terrain::textures::BlendTileInfo::new(); NUM_BLEND_TILES]
            .into_boxed_slice()
            .try_into()
            .expect("blend tile array size");
    blend_tiles[1].blend_ndx = 4;
    blend_tiles[1].horiz = 1;
    blend_tiles[2].blend_ndx = 8;
    blend_tiles[2].vert = 1;

    let alpha_tiles: [Option<Vec<u8>>; NUM_ALPHA_TILES] = std::array::from_fn(|index| {
        let mut pixel = vec![0, 0, 0, 0];
        if index == K_HORIZ {
            pixel[3] = 255;
        }
        if index == K_VERT {
            pixel[3] = 128;
        }
        Some(pixel)
    });

    let get_raw_tile_data = |tile_ndx: i16, _width: i32, buffer: &mut [u8]| match tile_ndx {
        0 => {
            buffer[..4].copy_from_slice(&[10, 20, 30, 255]);
            true
        }
        4 => {
            buffer[..4].copy_from_slice(&[110, 120, 130, 255]);
            true
        }
        8 => {
            buffer[..4].copy_from_slice(&[200, 10, 10, 255]);
            true
        }
        _ => false,
    };

    let first_only = heightmap
        .get_pointer_to_tile_data(
            0,
            0,
            1,
            &source_tiles,
            &blend_tiles,
            &alpha_tiles,
            &get_raw_tile_data,
        )
        .expect("first-blend compose");

    heightmap.extra_blend_tile_ndxes[0] = 2;
    let with_extra = heightmap
        .get_pointer_to_tile_data(
            0,
            0,
            1,
            &source_tiles,
            &blend_tiles,
            &alpha_tiles,
            &get_raw_tile_data,
        )
        .expect("extra-blend compose");

    assert_ne!(
        &first_only[..4],
        &with_extra[..4],
        "extra_blend_tile_ndxes must change composed atlas pixels"
    );
    assert_eq!(&first_only[..4], &[110, 120, 130, 255]);
    // second overlay: 128 alpha of [200,10,10] over [110,120,130]
    let expected_b = ((200 * 128) / 255 + (110 * 127) / 255) as u8;
    let expected_g = ((10 * 128) / 255 + (120 * 127) / 255) as u8;
    let expected_r = ((10 * 128) / 255 + (130 * 127) / 255) as u8;
    assert_eq!(&with_extra[..4], &[expected_b, expected_g, expected_r, 255]);
}

#[test]
fn test_heightmap_sampling() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(4, 4, 100.0, 1.0);

    // Set some test heights
    heightmap.set_height_at_index(1, 1, 0.5); // 50% of max height
    heightmap.set_height_at_index(2, 1, 1.0); // 100% of max height
    heightmap.set_height_at_index(1, 2, 0.25); // 25% of max height
    heightmap.set_height_at_index(2, 2, 0.75); // 75% of max height

    // Test height sampling
    let height = heightmap.get_height_at(1.5, 1.5); // Sample center of 2x2 region
    let expected = (0.5 + 1.0 + 0.25 + 0.75) / 4.0 * 100.0; // Average * max_height

    assert!((height - expected).abs() < 0.001);
}

#[test]
fn heightmap_sampling_uses_cpp_triangle_split_not_bilinear() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(4, 4, 100.0, 1.0);

    heightmap.set_height_at_index(1, 1, 0.0);
    heightmap.set_height_at_index(2, 1, 0.0);
    heightmap.set_height_at_index(1, 2, 1.0);
    heightmap.set_height_at_index(2, 2, 0.0);

    let height = heightmap.get_height_at(1.25, 1.75);

    assert!((height - 50.0).abs() < 0.001);
}

#[test]
fn packed_terrain_tile_query_matches_cpp_floor_clamp_and_shift() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(4, 4, 100.0, 1.0);
    heightmap.border_size = 1;
    heightmap.tile_ndxes[(2 * 4 + 2) as usize] = 44;
    heightmap.tile_ndxes[0] = 28;

    assert_eq!(heightmap.get_packed_terrain_tile_at_world(1.25, 1.75), 11);
    assert_eq!(heightmap.get_packed_terrain_tile_at_world(-99.0, -99.0), 7);
}

#[test]
fn alpha_tile_selection_treats_any_nonzero_inverted_as_cpp_true() {
    crate::test_support::ensure_ambient_host();
    let alpha_tiles: [Option<Vec<u8>>; NUM_ALPHA_TILES] = std::array::from_fn(|index| {
        let mut data = vec![0u8; 4];
        data[3] = index as u8;
        Some(data)
    });
    let mut blend = crate::terrain::textures::BlendTileInfo::new();
    blend.horiz = 1;
    blend.inverted = crate::terrain::textures::FLIPPED_MASK;

    let alpha = HeightMap::get_rgb_alpha_data_for_width(1, &blend, &alpha_tiles);

    assert_eq!(alpha[3], (K_INV + K_HORIZ) as u8);
}

#[test]
fn get_height_at_adds_border_size_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(4, 4, 100.0, 1.0);
    heightmap.border_size = 1;
    heightmap.set_height_at_index(1, 1, 0.5);
    let height = heightmap.get_height_at(0.0, 0.0);
    assert!(
        (height - 50.0).abs() < 0.001,
        "playable (0,0) samples index (border,border); got {height}"
    );
}

#[test]
fn road_max_cell_height_uses_four_corners_and_border() {
    crate::test_support::ensure_ambient_host();
    // BaseHeightMapRenderObjClass::getMaxCellHeight picks the highest of
    // all four enclosing raw samples, not the triangle-interpolated point.
    let mut heightmap = HeightMap::new(4, 4, 100.0, 10.0);
    heightmap.border_size = 1;
    heightmap.set_height_at_index(1, 1, 0.2);
    heightmap.set_height_at_index(2, 2, 0.8);
    assert!(heightmap.get_height_at(2.0, 2.0) < 80.0);
    assert!((heightmap.get_max_cell_height(2.0, 2.0) - 80.0).abs() < 0.001);
    assert!((heightmap.get_max_cell_height(100.0, 100.0) - 80.0).abs() < 0.001);
}

fn test_heightmap_sampling_includes_exact_map_edges() {
    let mut heightmap = HeightMap::new(4, 4, 100.0, 1.0);
    heightmap.set_height_at_index(3, 0, 0.25);
    heightmap.set_height_at_index(0, 3, 0.5);
    heightmap.set_height_at_index(3, 3, 0.75);

    assert!((heightmap.get_height_at(3.0, 0.0) - 25.0).abs() < 0.001);
    assert!((heightmap.get_height_at(0.0, 3.0) - 50.0).abs() < 0.001);
    assert!((heightmap.get_height_at(3.0, 3.0) - 75.0).abs() < 0.001);
    // C++ getClipHeight: OOB clamps to the edge cell, never a synthetic 0.
    assert!((heightmap.get_height_at(3.001, 3.0) - 75.0).abs() < 0.001);
    assert!(
        (heightmap.get_height_at(-1.0, -1.0) - heightmap.get_height_at(0.0, 0.0)).abs() < 0.001
    );
}

#[test]
fn test_normal_calculation() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(5, 5, 100.0, 1.0);

    // Create a slope
    for y in 0..5 {
        for x in 0..5 {
            heightmap.set_height_at_index(x, y, x as f32 / 4.0);
        }
    }

    let normal = heightmap.get_normal_at(2.0, 2.0);

    // Should point generally upward and to the left (negative X slope)
    assert!(normal.z > 0.0);
    assert!(normal.x < 0.0);

    // Should be normalized
    assert!((normal.length() - 1.0).abs() < 0.001);
}

#[test]
fn normal_matches_linear_x_and_y_slopes_at_multiple_sample_scales() {
    crate::test_support::ensure_ambient_host();
    for scale in [1.0, 10.0] {
        let mut x_ramp = HeightMap::new(9, 9, 100.0, scale);
        let mut y_ramp = HeightMap::new(9, 9, 100.0, scale);
        let normalized_step = 0.5 * scale / 100.0;
        for y in 0..9 {
            for x in 0..9 {
                x_ramp.set_height_at_index(x, y, x as f32 * normalized_step);
                y_ramp.set_height_at_index(x, y, y as f32 * normalized_step);
            }
        }

        let sample = 4.0 * scale;
        let x_normal = x_ramp.get_normal_at(sample, sample);
        let y_normal = y_ramp.get_normal_at(sample, sample);
        let expected_x = Vec3::new(-0.5, 0.0, 1.0).normalize();
        let expected_y = Vec3::new(0.0, -0.5, 1.0).normalize();

        assert!(
            (x_normal - expected_x).length() < 0.001,
            "x ramp at sample scale {scale}: got {x_normal:?}, expected {expected_x:?}"
        );
        assert!(
            (y_normal - expected_y).length() < 0.001,
            "y ramp at sample scale {scale}: got {y_normal:?}, expected {expected_y:?}"
        );
    }
}

#[test]
fn normal_matches_cpp_smoothed_asymmetric_twelve_sample_fixture() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(7, 7, 100.0, 10.0);
    // CPP BaseHeightMap.cpp:914-964 samples around (ix=2, iy=2), then
    // interpolates with fx=0.25, fy=0.6. Values are literal CPP height
    // bytes converted to world units by MAP_HEIGHT_SCALE.
    for (x, y, height) in [
        (2, 2, 20.0), // d0
        (3, 2, 24.0), // d1
        (3, 3, 29.0), // d2
        (2, 3, 25.0), // d3
        (2, 1, 16.0), // d4
        (3, 1, 22.0), // d5
        (4, 2, 35.0), // d6
        (4, 3, 31.0), // d7
        (3, 4, 38.0), // d8
        (2, 4, 27.0), // d9
        (1, 3, 19.0), // d10
        (1, 2, 18.0), // d11
    ] {
        heightmap.set_height_at_index(x, y, height * MAP_HEIGHT_SCALE / 100.0);
    }

    // CPP's unusual deltaZ_X3 = d6-d0 is retained in the fixture:
    // deltaX=10.95, deltaY=8.65. Cross((32,0,deltaX),(0,32,deltaY)).
    let expected = Vec3::new(-10.95 / 32.0, -8.65 / 32.0, 1.0).normalize();
    let normal = heightmap.get_normal_at(22.5, 26.0);
    assert!(
        (normal - expected).length() < 0.001,
        "got {normal:?}, expected CPP smoothed normal {expected:?}"
    );
}

#[test]
fn normal_uses_authored_border_and_cpp_out_of_range_default() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(9, 9, 100.0, 10.0);
    heightmap.border_size = 2;
    for y in 0..9 {
        for x in 0..9 {
            // Five world-height units per cell gives a 0.5 slope at
            // MAP_XY_FACTOR=10. The playable origin samples index 2.
            heightmap.set_height_at_index(x, y, x as f32 * 0.05);
        }
    }

    let at_playable_origin = heightmap.get_normal_at(0.0, 0.0);
    let expected_slope = Vec3::new(-0.5, 0.0, 1.0).normalize();
    assert!(
        (at_playable_origin - expected_slope).length() < 0.001,
        "authored border should place playable origin on the interior ramp: {at_playable_origin:?}"
    );

    // C++ BaseHeightMap.cpp:871-894 returns the up normal when the
    // computed map index is outside the smoothed-normal sampling range.
    let outside_map = heightmap.get_normal_at(-20.0, 0.0);
    assert_eq!(outside_map, Vec3::Z);
}

#[test]
fn test_ray_intersection() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(10, 10, 100.0, 1.0);

    // Create a raised area
    heightmap.set_height_at_index(5, 5, 1.0);

    // Ray from above should intersect
    let ray_start = Vec3::new(5.0, 5.0, 200.0);
    let ray_end = Vec3::new(5.0, 5.0, 0.0);

    let intersection = heightmap.intersect_ray(ray_start, ray_end);
    assert!(intersection.is_some());

    let hit_point = intersection.unwrap();
    assert_eq!(hit_point.x, 5.0);
    assert_eq!(hit_point.y, 5.0);
    assert!(hit_point.z > 90.0); // Should be near max height
}

#[test]
fn test_terrain_modification() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(10, 10, 100.0, 1.0);

    // Raise terrain at center
    let center = Vec3::new(5.0, 5.0, 0.0);
    heightmap.apply_modification(center, 2.0, 0.5, HeightModOperation::Raise);

    // Check that center was raised
    let center_height = heightmap.get_height_at_index(5, 5);
    assert!(center_height > 0.0);

    // Check that effect diminishes with distance
    let edge_height = heightmap.get_height_at_index(7, 5);
    assert!(edge_height < center_height);
}

#[test]
fn test_mesh_generation() {
    crate::test_support::ensure_ambient_host();
    let heightmap = HeightMap::new(5, 5, 100.0, 1.0);
    let (vertices, indices) = heightmap.generate_mesh(0, 0, 4, 4, 0);

    // Should generate 5x5 = 25 vertices
    assert_eq!(vertices.len(), 25);

    // Should generate 4x4 quads = 32 triangles = 96 indices
    assert_eq!(indices.len(), 96);

    // Check first vertex
    assert_eq!(vertices[0].position, [0.0, 0.0, 0.0]);
    assert_eq!(vertices[0].tex_coords, [0.0, 0.0]);
}

#[test]
fn generate_mesh_subtracts_border_size_like_cpp_adjust_from_index() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(4, 4, 100.0, 10.0);
    heightmap.border_size = 1;
    heightmap.set_height_at_index(1, 1, 0.5);
    let (vertices, _) = heightmap.generate_mesh(0, 0, 3, 3, 0);
    // Index 0 → world (-border * scale) = -10
    assert_eq!(vertices[0].position[0], -10.0);
    assert_eq!(vertices[0].position[1], -10.0);
    // Index 1,1 → playable origin (0,0); height matches get_height_at(0,0)
    let origin = vertices
        .iter()
        .find(|v| v.position[0] == 0.0 && v.position[1] == 0.0)
        .expect("border-adjusted origin vertex");
    let sampled = heightmap.get_height_at(0.0, 0.0);
    assert!((origin.position[2] - sampled).abs() < 0.001);
}

#[test]
fn generate_mesh_uses_cpp_p0_p2_split_matching_get_height_at() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(4, 4, 100.0, 1.0);
    heightmap.set_height_at_index(1, 1, 0.0);
    heightmap.set_height_at_index(2, 1, 0.0);
    heightmap.set_height_at_index(1, 2, 1.0);
    heightmap.set_height_at_index(2, 2, 0.0);

    let (vertices, indices) = heightmap.generate_mesh(1, 1, 2, 2, 0);
    assert_eq!(vertices.len(), 4);
    assert_eq!(indices.len(), 6);
    // p0,p3,p2 then p0,p2,p1
    assert_eq!(indices, vec![0, 2, 3, 0, 3, 1]);

    let sampled = heightmap.get_height_at(1.25, 1.75);
    assert!((sampled - 50.0).abs() < 0.001);

    // Upper triangle p0-p3-p2 contains (1.25, 1.75) because fy > fx.
    let p0 = vertices[0].position;
    let p3 = vertices[2].position;
    let p2 = vertices[3].position;
    let mesh_z = interpolate_z_in_triangle(
        [p0[0], p0[1], p0[2]],
        [p3[0], p3[1], p3[2]],
        [p2[0], p2[1], p2[2]],
        1.25,
        1.75,
    );
    assert!(
        (mesh_z - sampled).abs() < 0.001,
        "mesh plane {mesh_z} must match get_height_at {sampled}"
    );
}

#[test]
fn calculate_bounds_uses_world_height_remap() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(2, 2, 80.0, 1.0);
    heightmap.min_height = 20.0;
    heightmap.height_range = 80.0;
    heightmap.set_height_at_index(0, 0, 0.0);
    heightmap.set_height_at_index(1, 1, 1.0);
    let (min, max) = heightmap.calculate_bounds(0, 0, 1, 1);
    assert!((min.z - 20.0).abs() < 0.001);
    assert!((max.z - 100.0).abs() < 0.001);
}

fn interpolate_z_in_triangle(a: [f32; 3], b: [f32; 3], c: [f32; 3], x: f32, y: f32) -> f32 {
    let v0x = b[0] - a[0];
    let v0y = b[1] - a[1];
    let v1x = c[0] - a[0];
    let v1y = c[1] - a[1];
    let v2x = x - a[0];
    let v2y = y - a[1];
    let den = v0x * v1y - v1x * v0y;
    let v = (v2x * v1y - v1x * v2y) / den;
    let w = (v0x * v2y - v2x * v0y) / den;
    let u = 1.0 - v - w;
    u * a[2] + v * b[2] + w * c[2]
}

#[test]
fn uv_for_tile_atlas_matches_cpp_offset_formula_for_quadrants() {
    crate::test_support::ensure_ambient_host();
    // C++ getUVForNdx (WorldHeightMap.cpp:1589-1634) with tile origin
    // (128, 192) in a 512x512 atlas: minU=128/512, maxU=192/512, and the
    // !fullTile quadrant split.
    // tileNdx=0 → the minV..midY quadrant (y's are flipped, C++ :1623);
    // U = [minU, midX, midX, minU], V = [maxV, maxV, minV, minV]
    // = [0.5, 0.5, 0.4375, 0.4375].
    let uv = HeightMap::uv_for_tile_atlas(0, false, (128, 192), 512.0, 512.0, None);
    assert!((uv.u[0] - 128.0 / 512.0).abs() < 1.0e-6);
    assert!((uv.u[1] - 160.0 / 512.0).abs() < 1.0e-6);
    assert!((uv.v[2] - 224.0 / 512.0).abs() < 1.0e-6);
    assert!((uv.v[0] - 256.0 / 512.0).abs() < 1.0e-6);
    // tileNdx&1 selects the +u half; tileNdx&2 the -v half.
    let uv_right = HeightMap::uv_for_tile_atlas(1, false, (128, 192), 512.0, 512.0, None);
    assert!(uv_right.u[0] > uv.u[0]);
    let uv_top = HeightMap::uv_for_tile_atlas(2, false, (128, 192), 512.0, 512.0, None);
    assert!(uv_top.v[2] < uv.v[2]);
    // fullTile keeps the whole 64px tile (C++ :1721-1723).
    let full = HeightMap::uv_for_tile_atlas(1, true, (128, 192), 512.0, 512.0, None);
    assert!((full.u[0] - 128.0 / 512.0).abs() < 1.0e-6);
    assert!((full.u[1] - 192.0 / 512.0).abs() < 1.0e-6);
}

#[test]
fn uv_for_tile_atlas_applies_cliff_class_remap() {
    crate::test_support::ensure_ambient_host();
    // C++ :1737-1757 — U = info.u + class.positionInTexture.x/width;
    // V = info.v * vFactor + (positionInTexture.y + width*64)/height.
    let info = TCliffInfo {
        u0: 0.0,
        v0: 0.0,
        u1: 1.0,
        v1: 0.0,
        u2: 1.0,
        v2: 1.0,
        u3: 0.0,
        v3: 1.0,
        flip: true,
        mutant: false,
        tile_index: 8,
    };
    // class at (256, 128), 2 tiles wide; vFactor = 2048/512 = 4.
    let uv = HeightMap::uv_for_tile_atlas(
        0,
        false,
        (0, 0),
        2048.0,
        512.0,
        Some((&info, 256.0, 128.0 + 2.0 * 64.0, 4.0)),
    );
    assert_eq!(uv.u[0], 256.0 / 2048.0);
    assert_eq!(uv.u[1], 1.0 + 256.0 / 2048.0);
    assert_eq!(uv.v[2], 1.0 * 4.0 + 256.0 / 512.0);
    assert_eq!(uv.v[3], 1.0 * 4.0 + 256.0 / 512.0);
    assert!(uv.flip);
    assert!(uv.stretched);
}

#[test]
fn cell_uv_at_world_uses_quarter_tiles_not_per_cell_repeats() {
    crate::test_support::ensure_ambient_host();
    let mut heightmap = HeightMap::new(4, 4, 255.0, 1.0);
    // C++ WorldHeightMap::getUVForNdx uses bit 0 for the U half and bit 1
    // for the V half of a shared 64px tile. Test all four quadrants.
    let mut tiles = vec![0_i16; 16];
    tiles[0] = 0;
    tiles[1] = 1;
    tiles[4] = 2;
    tiles[5] = 3;
    heightmap.tile_ndxes = tiles;
    let q0 = heightmap.cell_uv_at_world(0.5, 0.5);
    let q1 = heightmap.cell_uv_at_world(1.5, 0.5);
    let q2 = heightmap.cell_uv_at_world(0.5, 1.5);
    let q3 = heightmap.cell_uv_at_world(1.5, 1.5);
    for uv in [q0, q1, q2, q3] {
        assert!(uv.iter().all(|component| (0.0..=1.0).contains(component)));
    }
    assert!((q0[0] - q1[0]).abs() > 1.0e-3);
    assert!((q0[1] - q1[1]).abs() < 1.0e-6);
    assert!((q0[0] - q2[0]).abs() < 1.0e-6);
    assert!((q0[1] - q2[1]).abs() > 1.0e-3);
    assert!((q0[0] - q3[0]).abs() > 1.0e-3);
    assert!((q0[1] - q3[1]).abs() > 1.0e-3);
}
