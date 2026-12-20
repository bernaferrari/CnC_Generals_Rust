use super::*;

#[test]
fn test_road_creation() {
    crate::test_support::ensure_ambient_host();
    let road = Road::new(
        1,
        "Main Street".to_string(),
        RoadType::AsphaltRoad {
            condition: RoadCondition::Good,
            lane_markings: true,
        },
    );

    assert_eq!(road.id, 1);
    assert_eq!(road.name, "Main Street");
    assert!(road.segments.is_empty());
}

#[test]
fn test_segment_creation() {
    crate::test_support::ensure_ambient_host();
    let start = Vec3::new(0.0, 0.0, 0.0);
    let end = Vec3::new(100.0, 0.0, 0.0);
    let segment = RoadSegment::new(1, 1, start, end, 8.0);

    assert_eq!(segment.id, 1);
    assert_eq!(segment.road_id, 1);
    assert_eq!(segment.width, 8.0);
    assert!(segment.dirty);
}

#[test]
fn test_segment_length() {
    crate::test_support::ensure_ambient_host();
    let start = Vec3::new(0.0, 0.0, 0.0);
    let end = Vec3::new(100.0, 0.0, 0.0);
    let segment = RoadSegment::new(1, 1, start, end, 8.0);

    let length = segment.get_length();
    assert!((length - 100.0).abs() < 0.001);
}

#[test]
fn test_curve_sampling() {
    crate::test_support::ensure_ambient_host();
    let start = Vec3::new(0.0, 0.0, 0.0);
    let end = Vec3::new(100.0, 0.0, 0.0);
    let mut segment = RoadSegment::new(1, 1, start, end, 8.0);

    let midpoint = segment.sample_curve(0.5);
    assert!((midpoint.x - 50.0).abs() < 0.001);

    // Test with control point
    segment.add_control_point(Vec3::new(50.0, 10.0, 0.0));
    let curved_midpoint = segment.sample_curve(0.5);
    assert!(curved_midpoint.y > 0.0); // Should be curved upward
}

#[test]
fn test_road_manager() {
    crate::test_support::ensure_ambient_host();
    let mut manager = RoadManager::new();

    let road_id = manager.create_road(
        "Test Road".to_string(),
        RoadType::DirtPath { wear_factor: 0.5 },
    );
    assert_eq!(road_id, 1);

    let start = Vec3::new(0.0, 0.0, 0.0);
    let end = Vec3::new(50.0, 0.0, 0.0);
    let segment_result = manager.create_segment(road_id, start, end, Some(6.0));
    assert!(segment_result.is_ok());

    let segment_id = segment_result.unwrap();
    assert_eq!(segment_id, 1);

    // Check that road now contains the segment
    let road = manager.get_road(road_id).unwrap();
    assert_eq!(road.segments.len(), 1);
    assert_eq!(road.segments[0], segment_id);
}

#[test]
fn test_geometry_generation() {
    crate::test_support::ensure_ambient_host();
    let mut segment = RoadSegment::new(
        1,
        1,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(10.0, 0.0, 0.0),
        4.0,
    );

    let config = RoadGenerationConfig::default();
    let result = segment.generate_geometry(&config);

    assert!(result.is_ok());
    assert!(segment.geometry.is_some());
    assert!(!segment.dirty);

    let geometry = segment.geometry.unwrap();
    assert!(!geometry.vertices.is_empty());
    assert!(!geometry.indices.is_empty());
}

#[test]
fn test_geometry_generation_produces_slope_aware_normals() {
    crate::test_support::ensure_ambient_host();
    let mut segment = RoadSegment::new(
        1,
        1,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(10.0, 4.0, 0.0),
        4.0,
    );

    segment
        .generate_geometry(&RoadGenerationConfig::default())
        .unwrap();

    let geometry = segment.geometry.as_ref().unwrap();
    let n = geometry.vertices[0].normal;
    // Sloped road should no longer be hardcoded to world up.
    assert!(n[1] > 0.0);
    assert!(n[1] < 0.9999);
}

#[test]
fn test_geometry_generation_handles_vertical_tangent_without_nan() {
    crate::test_support::ensure_ambient_host();
    let mut segment = RoadSegment::new(
        1,
        1,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, 10.0, 0.0),
        4.0,
    );

    segment
        .generate_geometry(&RoadGenerationConfig::default())
        .unwrap();

    let geometry = segment.geometry.as_ref().unwrap();
    for vertex in &geometry.vertices {
        assert!(vertex.normal.iter().all(|c| c.is_finite()));
    }
}

#[test]
fn test_straight_geometry_uses_map_cell_tessellation_density() {
    crate::test_support::ensure_ambient_host();
    let mut segment = RoadSegment::new(
        1,
        1,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(45.0, 0.0, 0.0),
        4.0,
    );
    segment
        .generate_geometry(&RoadGenerationConfig::default())
        .unwrap();
    let geometry = segment.geometry.as_ref().unwrap();

    let expected_resolution =
        (((segment.get_length() / MAP_XY_FACTOR) as u32).saturating_add(1)).max(2);
    assert_eq!(geometry.vertices.len(), (expected_resolution * 2) as usize);
}

#[test]
fn generated_road_geometry_passes_validation() {
    crate::test_support::ensure_ambient_host();
    let mut manager = RoadManager::new();
    let road_id = manager.create_road(
        "Render Test".to_string(),
        RoadType::DirtPath { wear_factor: 0.25 },
    );
    manager
        .create_segment(
            road_id,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(25.0, 0.0, 0.0),
            Some(6.0),
        )
        .unwrap();
    manager.update_geometry().unwrap();

    manager.validate_generated_geometry().unwrap();
}

#[test]
fn generated_road_geometry_rejects_out_of_bounds_indices() {
    crate::test_support::ensure_ambient_host();
    let mut manager = RoadManager::new();
    let road_id = manager.create_road(
        "Broken".to_string(),
        RoadType::DirtPath { wear_factor: 0.1 },
    );
    let segment_id = manager
        .create_segment(
            road_id,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(5.0, 0.0, 0.0),
            Some(4.0),
        )
        .unwrap();

    let segment = manager.get_segment_mut(segment_id).unwrap();
    segment.geometry = Some(RoadGeometry {
        vertices: vec![RoadVertex {
            position: [0.0, 0.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            tex_coords: [0.0, 0.0],
            color: [1.0, 1.0, 1.0, 1.0],
            road_distance: 0.0,
        }],
        indices: vec![0, 1, 0],
        uvs: Vec::new(),
        colors: Vec::new(),
        row_height_samples: Vec::new(),
        edge_geometry: None,
        marking_geometry: None,
    });
    segment.dirty = false;

    let result = manager.validate_generated_geometry();
    assert!(matches!(result, Err(TerrainError::InvalidData(_))));
}

#[test]
fn test_apply_terrain_normals_reprojects_surface_normals() {
    crate::test_support::ensure_ambient_host();
    let mut manager = RoadManager::new();
    let road_id = manager.create_road(
        "Normal Project".to_string(),
        RoadType::DirtPath { wear_factor: 0.2 },
    );
    let segment_id = manager
        .create_segment(
            road_id,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(12.0, 2.0, 0.0),
            Some(4.0),
        )
        .unwrap();
    manager.update_geometry().unwrap();

    manager.apply_terrain_normals(|_| Vec3::new(0.0, 1.0, 0.0));
    let geometry = manager
        .get_segment(segment_id)
        .and_then(|s| s.geometry.as_ref())
        .unwrap();
    assert!(geometry.vertices.iter().all(|v| {
        (v.normal[0] - 0.0).abs() < 1.0e-4
            && (v.normal[1] - 1.0).abs() < 1.0e-4
            && (v.normal[2] - 0.0).abs() < 1.0e-4
    }));
}

#[test]
fn test_apply_terrain_heights_and_normals_clamps_rows_to_max_height() {
    crate::test_support::ensure_ambient_host();
    let mut manager = RoadManager::new();
    let road_id = manager.create_road(
        "Height Project".to_string(),
        RoadType::DirtPath { wear_factor: 0.2 },
    );
    let segment_id = manager
        .create_segment(
            road_id,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(20.0, 0.0, 0.0),
            Some(4.0),
        )
        .unwrap();
    manager.update_geometry().unwrap();

    manager.apply_terrain_heights_and_normals(
        |pos| {
            if pos.z >= 0.0 { 2.0 } else { 5.0 }
        },
        |_| Vec3::new(0.0, 1.0, 0.0),
    );

    let geometry = manager
        .get_segment(segment_id)
        .and_then(|s| s.geometry.as_ref())
        .unwrap();
    let expected = 5.0 + RoadSegment::ROAD_FLOAT_HEIGHT_BIAS;
    for pair in geometry.vertices.chunks_exact(2) {
        assert!((pair[0].position[1] - expected).abs() < 1.0e-4);
        assert!((pair[1].position[1] - expected).abs() < 1.0e-4);
        assert!((pair[0].normal[1] - 1.0).abs() < 1.0e-4);
        assert!((pair[1].normal[1] - 1.0).abs() < 1.0e-4);
    }
}

#[test]
fn test_apply_terrain_heights_samples_full_width_before_collapsing_rows() {
    crate::test_support::ensure_ambient_host();
    let mut manager = RoadManager::new();
    let road_id = manager.create_road(
        "Center Ridge Project".to_string(),
        RoadType::DirtPath { wear_factor: 0.2 },
    );
    let segment_id = manager
        .create_segment(
            road_id,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(30.0, 0.0, 0.0),
            Some(40.0),
        )
        .unwrap();
    manager.update_geometry().unwrap();

    manager.apply_terrain_heights_and_normals(
        |pos| if pos.z.abs() < 1.0 { 10.0 } else { 0.0 },
        |_| Vec3::new(0.0, 1.0, 0.0),
    );

    let geometry = manager
        .get_segment(segment_id)
        .and_then(|s| s.geometry.as_ref())
        .unwrap();
    assert!(
        geometry.row_height_samples.iter().any(|row| row.len() > 2),
        "wide road rows should retain C++ lateral height samples"
    );
    let expected = 10.0 + RoadSegment::ROAD_FLOAT_HEIGHT_BIAS;
    for pair in geometry.vertices.chunks_exact(2) {
        assert!((pair[0].position[1] - expected).abs() < 1.0e-4);
        assert!((pair[1].position[1] - expected).abs() < 1.0e-4);
    }
}

#[test]
fn test_apply_terrain_heights_and_normals_clamps_synthetic_intersections_too() {
    crate::test_support::ensure_ambient_host();
    let mut manager = RoadManager::new();
    let road_id = manager.create_road(
        "Synthetic Height Project".to_string(),
        RoadType::DirtPath { wear_factor: 0.2 },
    );
    let segment_id = manager
        .create_segment(
            road_id,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(20.0, 0.0, 0.0),
            Some(4.0),
        )
        .unwrap();
    {
        let segment = manager.get_segment_mut(segment_id).unwrap();
        segment.properties.synthetic_intersection = Some(RoadSyntheticIntersectionKind::Tee);
    }
    manager.update_geometry().unwrap();

    manager.apply_terrain_heights_and_normals(
        |pos| if pos.x < 10.0 { 2.0 } else { 7.0 },
        |_| Vec3::new(0.0, 1.0, 0.0),
    );

    let geometry = manager
        .get_segment(segment_id)
        .and_then(|s| s.geometry.as_ref())
        .unwrap();
    for (row, pair) in geometry.vertices.chunks_exact(2).enumerate() {
        let max_height = geometry
            .row_height_samples
            .get(row)
            .filter(|samples| !samples.is_empty())
            .map(|samples| {
                samples
                    .iter()
                    .map(|pos| if pos.x < 10.0 { 2.0 } else { 7.0 })
                    .fold(f32::NEG_INFINITY, f32::max)
            })
            .unwrap_or_else(|| {
                let h0: f32 = if pair[0].position[0] < 10.0 { 2.0 } else { 7.0 };
                let h1: f32 = if pair[1].position[0] < 10.0 { 2.0 } else { 7.0 };
                h0.max(h1)
            });
        let expected = max_height + RoadSegment::ROAD_FLOAT_HEIGHT_BIAS;
        assert!((pair[0].position[1] - expected).abs() < 1.0e-4);
        assert!((pair[1].position[1] - expected).abs() < 1.0e-4);
    }
}

#[test]
fn test_apply_terrain_diffuse_updates_road_vertex_colors() {
    crate::test_support::ensure_ambient_host();
    let mut manager = RoadManager::new();
    let road_id = manager.create_road(
        "Lit Road".to_string(),
        RoadType::DirtPath { wear_factor: 0.2 },
    );
    let segment_id = manager
        .create_segment(
            road_id,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(20.0, 0.0, 0.0),
            Some(10.0),
        )
        .unwrap();
    {
        let segment = manager.get_segment_mut(segment_id).unwrap();
        segment.properties.texture_override =
            Some("Kind=SEGMENT WidthInTexture=1.0".to_string());
    }
    manager.update_geometry().unwrap();

    manager.apply_terrain_heights_normals_and_diffuse(
        |_| 3.0,
        |_| Vec3::new(0.0, 1.0, 0.0),
        |pos| {
            if pos.x < 10.0 {
                [0.25, 0.5, 0.75, 1.0]
            } else {
                [0.9, 0.8, 0.7, 1.0]
            }
        },
    );

    let geometry = manager
        .get_segment(segment_id)
        .and_then(|s| s.geometry.as_ref())
        .unwrap();
    assert_eq!(geometry.vertices[0].color, [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(
        geometry.vertices.last().unwrap().color,
        [0.9, 0.8, 0.7, 1.0]
    );
    assert_eq!(geometry.colors.len(), geometry.vertices.len());
    assert_eq!(geometry.colors[0], geometry.vertices[0].color);
    assert_eq!(
        *geometry.colors.last().unwrap(),
        geometry.vertices.last().unwrap().color
    );
}

fn assert_vertex_position(vertex: &RoadVertex, expected: Vec3) {
    assert!((vertex.position[0] - expected.x).abs() < 1.0e-4);
    assert!((vertex.position[1] - expected.y).abs() < 1.0e-4);
    assert!((vertex.position[2] - expected.z).abs() < 1.0e-4);
}

fn assert_near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1.0e-4);
}

#[test]
fn test_three_way_y_geometry_uses_w3d_join_constants() {
    crate::test_support::ensure_ambient_host();
    let segment = RoadSegment::new(
        1,
        1,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(20.0, 0.0, 0.0),
        10.0,
    );

    let geometry = segment
        .generate_synthetic_intersection_geometry(RoadSyntheticIntersectionKind::ThreeWayY)
        .unwrap();

    assert_vertex_position(&geometry.vertices[0], Vec3::new(-7.95, 0.0, -7.9));
    assert_vertex_position(&geometry.vertices[1], Vec3::new(-7.95, 0.0, 2.9));
    assert_near(geometry.vertices[0].tex_coords[0], 0.29929686);
    assert_near(geometry.vertices[0].tex_coords[1], 0.63890624);
}

#[test]
fn test_kind_segment_uses_w3d_preload_segment_quad() {
    crate::test_support::ensure_ambient_host();
    let mut segment = RoadSegment::new(
        1,
        1,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(20.0, 0.0, 0.0),
        10.0,
    );
    segment.properties.texture_override = Some("Kind=SEGMENT WidthInTexture=1.0".to_string());

    segment
        .generate_geometry(&RoadGenerationConfig::default())
        .unwrap();
    let geometry = segment.geometry.as_ref().unwrap();
    let last = geometry.vertices.len() - 2;

    assert_vertex_position(&geometry.vertices[0], Vec3::new(0.0, 0.0, -5.0));
    assert_vertex_position(&geometry.vertices[1], Vec3::new(0.0, 0.0, 5.0));
    assert_vertex_position(&geometry.vertices[last], Vec3::new(20.0, 0.0, -5.0));
    assert_vertex_position(&geometry.vertices[last + 1], Vec3::new(20.0, 0.0, 5.0));
    assert_near(geometry.vertices[0].tex_coords[0], 0.0);
    assert_near(geometry.vertices[0].tex_coords[1], 0.29101563);
    assert_near(geometry.vertices[last].tex_coords[0], 0.5);
    assert_near(geometry.vertices[last].tex_coords[1], 0.29101563);
}

#[test]
fn test_three_way_h_geometry_uses_w3d_join_constants_and_flip() {
    crate::test_support::ensure_ambient_host();
    let mut segment = RoadSegment::new(
        1,
        1,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(20.0, 0.0, 0.0),
        10.0,
    );
    segment.properties.texture_override = Some("WidthInTexture=1.0".to_string());

    let geometry = segment
        .generate_synthetic_intersection_geometry(RoadSyntheticIntersectionKind::ThreeWayH)
        .unwrap();
    assert_vertex_position(&geometry.vertices[0], Vec3::new(-5.0, 0.0, -10.8));
    assert_vertex_position(&geometry.vertices[1], Vec3::new(-5.0, 0.0, 2.7));
    assert_vertex_position(&geometry.vertices[2], Vec3::new(12.0, 0.0, -10.8));
    assert_near(geometry.vertices[0].tex_coords[0], 0.26953125);
    assert_near(geometry.vertices[0].tex_coords[1], 0.9809375);

    let flipped = segment
        .generate_synthetic_intersection_geometry(RoadSyntheticIntersectionKind::ThreeWayHFlip)
        .unwrap();
    assert_vertex_position(&flipped.vertices[0], Vec3::new(-5.0, 0.0, -2.7));
    assert_vertex_position(&flipped.vertices[1], Vec3::new(-5.0, 0.0, 10.8));
    assert_vertex_position(&flipped.vertices[2], Vec3::new(12.0, 0.0, -2.7));
}

#[test]
fn test_snapshot_minimap_samples_emits_segment_points() {
    crate::test_support::ensure_ambient_host();
    let mut manager = RoadManager::new();
    let road_id = manager.create_road(
        "Overlay".to_string(),
        RoadType::DirtPath { wear_factor: 0.3 },
    );
    manager
        .create_segment(
            road_id,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(20.0, 0.0, 0.0),
            Some(6.0),
        )
        .unwrap();

    let samples = manager.snapshot_minimap_samples(8);
    assert!(samples.len() >= 9);
    assert!(samples.iter().all(|s| s.width >= 0.1));
    assert!(samples.iter().all(|s| s.tint_rgb == [138, 112, 77]));
}
