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
