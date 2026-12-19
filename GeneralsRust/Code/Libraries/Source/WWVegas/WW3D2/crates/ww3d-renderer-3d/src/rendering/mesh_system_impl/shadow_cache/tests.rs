use super::super::{W3dTriangleStruct, W3dVectorStruct};
use super::*;

fn cube_model(name: &str) -> Arc<MeshModelClass> {
    let pts = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
    ];
    let quads = [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [1, 2, 6, 5],
        [0, 4, 7, 3],
    ];
    let mut model = MeshModelClass::new(name);
    model.vertices = pts
        .into_iter()
        .map(|[x, y, z]| W3dVectorStruct { x, y, z })
        .collect();
    for q in quads {
        for vindex in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            model.triangles.push(W3dTriangleStruct {
                vindex,
                attributes: 0,
                normal: W3dVectorStruct {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                distance: 0.0,
            });
        }
    }
    Arc::new(model)
}

#[test]
fn static_casters_reuse_cached_volumes_across_identical_frames() {
    let mut cache = ShadowVolumeCache::new();
    let barracks = cube_model("barracks");
    let factory = cube_model("factory");
    let sun = Vec3::new(-0.4, -0.9, 0.1).normalize();
    let t1 = Mat4::from_translation(Vec3::new(10.0, 0.0, 10.0));
    let t2 = Mat4::from_translation(Vec3::new(80.0, 0.0, 10.0));

    assert!(cache.begin_frame(sun));
    let h1 = cache.upsert_static_caster(ShadowCasterId(1), &barracks, t1, 1, 0.0);
    let h2 = cache.upsert_static_caster(ShadowCasterId(2), &factory, t2, 1, 0.0);
    assert!(h1.as_ref().is_some_and(|h| h.rebuilt));
    assert!(h2.as_ref().is_some_and(|h| h.rebuilt));
    assert_eq!(cache.stats().static_rebuilds, 2);
    assert_eq!(cache.stats().static_hits, 0);
    assert!(cache.stats().resident_bytes > 0);
    let r1 = h1.map(|h| (h.vertex_range, h.index_range));
    let r2 = h2.map(|h| (h.vertex_range, h.index_range));

    // Identical frame: zero rebuilds, exact cached ranges reused.
    assert!(!cache.begin_frame(sun));
    let h1_again = cache.upsert_static_caster(ShadowCasterId(1), &barracks, t1, 1, 0.0);
    let h2_again = cache.upsert_static_caster(ShadowCasterId(2), &factory, t2, 1, 0.0);
    assert!(h1_again.as_ref().is_some_and(|h| !h.rebuilt));
    assert!(h2_again.as_ref().is_some_and(|h| !h.rebuilt));
    assert_eq!(h1_again.map(|h| (h.vertex_range, h.index_range)), r1);
    assert_eq!(h2_again.map(|h| (h.vertex_range, h.index_range)), r2);
    assert_eq!(cache.stats().static_hits, 2);
    assert_eq!(cache.stats().static_rebuilds, 0);

    // Sub-epsilon sun jitter stays cached.
    let jitter = glam::Quat::from_rotation_x(DEFAULT_SUN_ANGLE_EPSILON_RAD * 0.4) * sun;
    assert!(!cache.begin_frame(jitter));
    let h1_jitter = cache.upsert_static_caster(ShadowCasterId(1), &barracks, t1, 1, 0.0);
    assert!(h1_jitter.is_some_and(|h| !h.rebuilt));
    assert_eq!(cache.stats().static_hits, 1);
    assert_eq!(cache.stats().static_rebuilds, 0);
}

#[test]
fn sun_direction_change_beyond_epsilon_invalidates_static_casters() {
    let config = ShadowCacheConfig {
        sun_angle_epsilon_rad: 0.01,
        ..ShadowCacheConfig::default()
    };
    let mut cache = ShadowVolumeCache::with_config(config);
    let model = cube_model("tower");
    let sun = Vec3::new(0.0, -1.0, 0.0);

    assert!(cache.begin_frame(sun));
    let first = cache.upsert_static_caster(ShadowCasterId(10), &model, Mat4::IDENTITY, 1, 0.0);
    assert!(first.is_some_and(|h| h.rebuilt));
    let first_verts = cache.static_vertex_slice(ShadowCasterId(10)).map(<[_]>::to_vec);

    // Cumulative drift past epsilon from the cached sun must invalidate.
    let step1 = glam::Quat::from_rotation_z(0.006) * sun;
    let step2 = glam::Quat::from_rotation_z(0.012) * sun;
    assert!(!cache.begin_frame(step1));
    assert!(
        cache
            .upsert_static_caster(ShadowCasterId(10), &model, Mat4::IDENTITY, 1, 0.0)
            .is_some_and(|h| !h.rebuilt)
    );

    assert!(cache.begin_frame(step2));
    let rebuilt = cache.upsert_static_caster(ShadowCasterId(10), &model, Mat4::IDENTITY, 1, 0.0);
    assert!(rebuilt.is_some_and(|h| h.rebuilt));
    assert_eq!(cache.stats().static_rebuilds, 1);
    assert_eq!(cache.stats().static_hits, 0);
    let second_verts = cache.static_vertex_slice(ShadowCasterId(10)).map(<[_]>::to_vec);
    assert_ne!(first_verts, second_verts);
}

#[test]
fn single_building_transform_mesh_or_demolition_leaves_siblings_cached() {
    let mut cache = ShadowVolumeCache::new();
    let bldg_a = cube_model("bldg_a");
    let bldg_a_damaged = cube_model("bldg_a_damaged");
    let bldg_b = cube_model("bldg_b");
    let sun = Vec3::new(-0.3, -0.95, 0.0).normalize();
    let moved_a = Mat4::from_translation(Vec3::new(5.0, 0.0, 0.0));
    let tb = Mat4::from_translation(Vec3::new(200.0, 0.0, 0.0));

    cache.begin_frame(sun);
    cache.upsert_static_caster(ShadowCasterId(1), &bldg_a, Mat4::IDENTITY, 1, 0.0);
    cache.upsert_static_caster(ShadowCasterId(2), &bldg_b, tb, 1, 0.0);

    // Transform revision bump on building A leaves B cached.
    cache.begin_frame(sun);
    let ha = cache.upsert_static_caster(ShadowCasterId(1), &bldg_a, moved_a, 2, 0.0);
    let hb = cache.upsert_static_caster(ShadowCasterId(2), &bldg_b, tb, 1, 0.0);
    assert!(ha.is_some_and(|h| h.rebuilt));
    assert!(hb.is_some_and(|h| !h.rebuilt));
    assert_eq!(cache.stats().static_rebuilds, 1);
    assert_eq!(cache.stats().static_hits, 1);

    // Mesh asset swap on building A leaves B cached.
    cache.begin_frame(sun);
    let ha_swap = cache.upsert_static_caster(ShadowCasterId(1), &bldg_a_damaged, moved_a, 2, 0.0);
    let hb_still = cache.upsert_static_caster(ShadowCasterId(2), &bldg_b, tb, 1, 0.0);
    assert!(ha_swap.is_some_and(|h| h.rebuilt));
    assert!(hb_still.is_some_and(|h| !h.rebuilt));

    // Demolish building A; sibling B stays intact and cached after prune_dead.
    cache.begin_frame(sun);
    assert!(cache.retire_caster(ShadowCasterId(1)));
    assert!(!cache.retire_caster(ShadowCasterId(1)));
    assert_eq!(cache.stats().retired_entries, 1);
    assert_eq!(cache.prune_dead(), 1);
    assert!(cache.static_entry(ShadowCasterId(1)).is_none());
    let hb_after = cache.upsert_static_caster(ShadowCasterId(2), &bldg_b, tb, 1, 0.0);
    assert!(hb_after.is_some_and(|h| !h.rebuilt));
    assert_eq!(cache.live_static_count(), 1);
    // Compacted arena indices remain valid and start at 0 for surviving sibling B.
    assert_eq!(
        cache.static_index_slice(ShadowCasterId(2)).and_then(|s| s.first().copied()),
        Some(0)
    );
}

#[test]
fn dirty_region_invalidation_and_dynamic_updates_filter_locally() {
    let mut cache = ShadowVolumeCache::new();
    let unit = cube_model("tank");
    let bldg_near = cube_model("near");
    let bldg_far = cube_model("far");
    let sun = Vec3::new(0.0, -1.0, 0.0);
    let far_pos = Mat4::from_translation(Vec3::new(500.0, 0.0, 500.0));
    let d_pos = Mat4::from_translation(Vec3::new(20.0, 0.0, 20.0));

    cache.begin_frame(sun);
    cache.upsert_static_caster(ShadowCasterId(1), &bldg_near, Mat4::IDENTITY, 1, 0.0);
    cache.upsert_static_caster(ShadowCasterId(2), &bldg_far, far_pos, 1, 0.0);
    let d1 = cache.upsert_dynamic_caster(ShadowCasterId(100), &unit, d_pos, None, 0.0);
    assert!(d1.is_some_and(|h| h.updated));
    assert_eq!(cache.stats().dynamic_updates, 1);

    let near_box = AABoxClass::from_min_max(Vec3::new(-5.0, -30.0, -5.0), Vec3::new(5.0, 5.0, 5.0));
    let far_box =
        AABoxClass::from_min_max(Vec3::new(490.0, -30.0, 490.0), Vec3::new(510.0, 5.0, 510.0));
    assert_eq!(cache.query_static_in_region(&near_box), vec![ShadowCasterId(1)]);
    assert!(cache.query_dynamic_in_region(&near_box).is_empty());

    cache.clear_dirty_region();
    assert!(cache.dirty_region().is_empty());
    assert_eq!(cache.invalidate_region(near_box), 1);
    assert!(cache.dirty_region().intersects(&near_box));
    assert!(!cache.dirty_region().intersects(&far_box));

    // Next frame: near static rebuilds, far static hits, unchanged dynamic skips extrusion.
    cache.begin_frame(sun);
    assert!(
        cache
            .upsert_static_caster(ShadowCasterId(1), &bldg_near, Mat4::IDENTITY, 1, 0.0)
            .is_some_and(|h| h.rebuilt)
    );
    assert!(
        cache
            .upsert_static_caster(ShadowCasterId(2), &bldg_far, far_pos, 1, 0.0)
            .is_some_and(|h| !h.rebuilt)
    );
    assert!(
        cache
            .upsert_dynamic_caster(ShadowCasterId(100), &unit, d_pos, None, 0.0)
            .is_some_and(|h| !h.updated)
    );
    assert_eq!(cache.stats().dynamic_updates, 0);

    // Changing local light on dynamic caster triggers exactly one update.
    let local_light = Vec3::new(0.5, -0.8, 0.2).normalize();
    assert!(
        cache
            .upsert_dynamic_caster(ShadowCasterId(100), &unit, d_pos, Some(local_light), 0.0)
            .is_some_and(|h| h.updated)
    );
    assert_eq!(cache.stats().dynamic_updates, 1);
}

#[test]
fn lru_and_dead_entry_pruning_reclaims_all_storage_without_leaks() {
    let config = ShadowCacheConfig {
        sun_angle_epsilon_rad: 0.005,
        idle_frames_before_evict: 2,
        max_static_entries: 2,
        max_dynamic_entries: 1,
    };
    let mut cache = ShadowVolumeCache::with_config(config);
    let m1 = cube_model("m1");
    let m2 = cube_model("m2");
    let m3 = cube_model("m3");
    let sun = Vec3::new(0.0, -1.0, 0.0);

    // Frame 1: touch casters 1, 2, 3 (exceeds max_static_entries = 2).
    cache.begin_frame(sun);
    cache.upsert_static_caster(ShadowCasterId(1), &m1, Mat4::IDENTITY, 1, 0.0);
    cache.upsert_static_caster(ShadowCasterId(2), &m2, Mat4::IDENTITY, 1, 0.0);
    cache.upsert_static_caster(ShadowCasterId(3), &m3, Mat4::IDENTITY, 1, 0.0);
    cache.upsert_dynamic_caster(ShadowCasterId(10), &m1, Mat4::IDENTITY, None, 0.0);
    cache.upsert_dynamic_caster(ShadowCasterId(11), &m2, Mat4::IDENTITY, None, 0.0);

    // Frame 2: refresh casters 2 and 3 so caster 1 is strictly least-recently-used.
    cache.begin_frame(sun);
    cache.upsert_static_caster(ShadowCasterId(2), &m2, Mat4::IDENTITY, 1, 0.0);
    cache.upsert_static_caster(ShadowCasterId(3), &m3, Mat4::IDENTITY, 1, 0.0);
    cache.upsert_dynamic_caster(ShadowCasterId(11), &m2, Mat4::IDENTITY, None, 0.0);

    assert_eq!(cache.prune_dead(), 2);
    assert!(cache.static_entry(ShadowCasterId(1)).is_none());
    assert!(cache.static_entry(ShadowCasterId(2)).is_some());
    assert!(cache.static_entry(ShadowCasterId(3)).is_some());
    assert!(cache.dynamic_entry(ShadowCasterId(10)).is_none());
    assert!(cache.dynamic_entry(ShadowCasterId(11)).is_some());
    assert_eq!(cache.stats().retired_entries, 2);

    // Advance past idle_frames_before_evict without touching remaining casters.
    for _ in 0..3 {
        cache.begin_frame(sun);
    }
    assert_eq!(cache.prune_dead(), 3);
    assert_eq!(cache.live_static_count(), 0);
    assert_eq!(cache.live_dynamic_count(), 0);
    assert_eq!(cache.cached_edge_mesh_count(), 0);
    assert_eq!(cache.static_vertices().len(), 0);
    assert_eq!(cache.static_indices().len(), 0);
    assert_eq!(cache.stats().resident_bytes, 0);
}

#[test]
fn independent_cache_instances_are_completely_isolated() {
    let mut cache_a = ShadowVolumeCache::new();
    let mut cache_b = ShadowVolumeCache::new();
    let model = cube_model("shared_asset");
    let sun_a = Vec3::new(0.0, -1.0, 0.0);
    let sun_b = Vec3::new(-0.7, -0.7, 0.0).normalize();

    cache_a.begin_frame(sun_a);
    cache_b.begin_frame(sun_b);
    cache_a.upsert_static_caster(ShadowCasterId(7), &model, Mat4::IDENTITY, 1, 0.0);
    cache_b.upsert_static_caster(ShadowCasterId(7), &model, Mat4::IDENTITY, 1, 0.0);

    // Mutating and retiring cache A must not touch cache B.
    cache_a.begin_frame(sun_a);
    assert!(cache_a.retire_caster(ShadowCasterId(7)));
    assert_eq!(cache_a.prune_dead(), 1);
    assert_eq!(cache_a.stats().resident_bytes, 0);

    cache_b.begin_frame(sun_b);
    let hb = cache_b.upsert_static_caster(ShadowCasterId(7), &model, Mat4::IDENTITY, 1, 0.0);
    assert!(hb.is_some_and(|h| !h.rebuilt));
    assert_eq!(cache_b.stats().static_hits, 1);
    assert!(cache_b.stats().resident_bytes > 0);
}
