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

