use super::*;

#[test]
fn shroud_reuses_only_live_cells_stamped_for_the_exact_grid_and_pose() {
    let origin = [20.0, -30.0];
    let mut shroud = generals_sim::shroud::ShroudManager::new();
    shroud
        .init_shroud_grid_at_origin_with_cell_size(origin, 150.0, 180.0, 30.0)
        .unwrap();
    let (width, height, cell_size) = shroud.grid_dimensions().unwrap();
    let dimensions = [width, height];
    let mut partition = PartitionManager::new();
    partition.configure_grid_from_shroud(&shroud);

    let footprint = HostPartitionFootprint {
        major_radius: 40.0,
        minor_radius: 12.0,
        angle: 0.7,
        is_small: false,
        is_box: true,
    };
    let [x, z] = [48.0, 22.0];
    partition.register_object_geometry(7, x, z, footprint);
    let owner = partition.matching_shroud_grid(origin, dimensions, cell_size).unwrap();
    let cells = owner.stamped_footprint_cells(7, x, z, footprint).unwrap();
    let expected = super::super::partition_coi::cells_touched_for_footprint_on_grid(
        origin, dimensions, cell_size, x, z, footprint,
    )
    .unwrap();
    assert!(expected.len() > 1);
    assert_eq!(cells, expected);
    assert!(std::ptr::eq(cells, partition.object_cells[&7].cells.as_slice()));
    assert!(owner.stamped_footprint_cells(7, x + 0.001, z, footprint).is_none());
    assert!(owner.stamped_footprint_cells(7, x, z, HostPartitionFootprint {
        angle: 0.75,
        ..footprint
    }).is_none());
    assert!(partition.matching_shroud_grid([origin[0] + 1.0, origin[1]], dimensions, cell_size).is_none());

    partition.register_object_geometry(8, x, z, footprint);
    partition.register_object_geometry(7, x, z, footprint);
    for key in &expected {
        let ids: Vec<u32> = partition
            .cell_slice(key.0, key.1)
            .expect("registered cell")
            .iter()
            .map(|occupant| occupant.id)
            .collect();
        assert_eq!(ids, &[8, 7]);
    }
    assert!(partition.unregister_object(7));
    assert!(partition.stamped_footprint_cells(7, x, z, footprint).is_none());
}

#[test]
fn partition_cell_register_and_neighbors() {
    let mut pm = PartitionManager::new();
    assert_eq!(PARTITION_CELL_SIZE_RESIDUAL, 40.0);
    pm.register_object_at(1, 10.0, 10.0);
    pm.register_object_at(2, 15.0, 12.0); // same cell
    pm.register_object_at(3, 100.0, 100.0); // far cell
    assert_eq!(pm.registered_count(), 3);
    let n = pm.neighbor_object_ids(10.0, 10.0);
    assert!(n.contains(&1) && n.contains(&2));
    assert!(!n.contains(&3));
    pm.unregister_object(1);
    assert_eq!(pm.registered_count(), 2);
    // Move object 2 into far cell.
    pm.register_object_at(2, 100.0, 100.0);
    let n2 = pm.neighbor_object_ids(100.0, 100.0);
    assert!(n2.contains(&2) && n2.contains(&3));
    // Radius query includes far cell when radius is large enough.
    let wide = pm.ids_in_radius(10.0, 10.0, 200.0);
    assert!(wide.contains(&2) && wide.contains(&3));
    let tight = pm.ids_in_radius(10.0, 10.0, 5.0);
    assert!(!tight.contains(&3));
}

#[test]
fn distinct_sweep_candidates_follow_live_membership_in_id_order() {
    let mut pm = PartitionManager::new();
    let tilted = HostPartitionFootprint {
        major_radius: 90.0,
        minor_radius: 10.0,
        angle: 0.7,
        is_small: false,
        is_box: true,
    };
    let check = |pm: &PartitionManager| {
        for (lo, hi) in [
            ((0.0, 0.0), (0.0, 0.0)),
            ((-500.0, -500.0), (500.0, 500.0)),
            ((-60.0, -20.0), (300.0, 10.0)),
            ((30.0, 40.0), (220.0, 400.0)),
            ((-200.0, 50.0), (-10.0, 90.0)),
        ] {
            let lo = glam::Vec3::new(lo.0, 0.0, lo.1);
            let hi = glam::Vec3::new(hi.0, 0.0, hi.1);
            // Both visitors share the broad query. Compare them against
            // actual cell membership, including gaps in rotated boxes.
            let (x0, z0) = pm.receiving_cell_coords(lo.x, lo.z);
            let (x1, z1) = pm.receiving_cell_coords(hi.x, hi.z);
            let mut expected = Vec::new();
            for ((x, z), occupants) in pm.occupied_cells() {
                if (x0..=x1).contains(&x) && (z0..=z1).contains(&z) {
                    expected.extend(occupants.iter().map(|occupant| occupant.id));
                }
            }
            expected.sort_unstable();
            expected.dedup();
            let mut every = Vec::new();
            pm.visit_sweep_candidates(lo, hi, |id| every.push(id));
            every.sort_unstable();
            every.dedup();
            assert_eq!(every, expected, "box {lo} .. {hi}");
            let mut distinct = Vec::new();
            pm.visit_distinct_sweep_candidates(lo, hi, |id| distinct.push(id));
            assert_eq!(distinct, every, "box {lo} .. {hi}");
        }
    };
    for id in (1..40).rev() {
        let at = id as f32 * 13.0 - 200.0;
        if id % 5 == 0 {
            pm.register_object_geometry(id, at, -at * 0.5, tilted);
        } else {
            pm.register_object_footprint(id, at, at * 0.3, (id % 4) as f32 * 9.0);
        }
    }
    check(&pm);
    // Force a local sweep to exceed inline capacity, including duplicates.
    for id in (40..125).rev() {
        pm.register_object_footprint(id, 0., 0., 8.);
    }
    check(&pm);
    for id in (2..40).step_by(3) {
        pm.register_object_at(id, -(id as f32) * 7.0, 120.0);
    }
    pm.unregister_object(7);
    pm.unregister_object(20);
    check(&pm);
    pm.clear_registered_objects();
    check(&pm);
    pm.register_object_geometry(3, 10.0, 10.0, tilted);
    check(&pm);
}

#[test]
fn large_box_coi_shares_cells_beyond_nine_cell_ring() {
    let mut pm = PartitionManager::new();
    let building = HostPartitionFootprint {
        major_radius: 80.0,
        minor_radius: 80.0,
        angle: 0.0,
        is_small: false,
        is_box: true,
    };
    pm.register_object_geometry(1, 0.0, 0.0, building);
    pm.register_object_geometry(2, 80.0, 0.0, HostPartitionFootprint::small_circle(5.0));
    // Centers are two 40wu cells apart — 9-cell from the tank center misses
    // a selection-radius stamp of the building, but COI cells overlap.
    let n = pm.neighbor_object_ids_of(2);
    assert!(
        n.contains(&1),
        "hull-sharing pair must be a collide candidate"
    );
    let near = pm.ids_in_radius(80.0, 0.0, 15.0);
    assert!(
        near.contains(&1),
        "iterate must see a structure whose hull is in range"
    );
}

#[test]
fn reveal_map_for_player_is_not_permanent() {
    let mut pm = PartitionManager::new();
    let mut shroud = generals_sim::shroud::ShroudManager::new();
    pm.reveal_map_for_player(&mut shroud, 0);
    assert!(
        !pm.has_revealed_map(0),
        "crate/script reveal must not latch permanent lookers"
    );
    pm.reveal_map_for_player_permanently(&mut shroud, 1);
    assert!(pm.has_revealed_map(1));
}
#[test]
fn cpp_fastest_iterator_preserves_cell_prepend_and_reinsert_order() {
    let mut partition = PartitionManager::new();
    partition.register_object_at(90, 10., 10.);
    partition.register_object_at(2, 10., 10.);
    partition.register_object_at(70, 10., 10.);
    assert_eq!(
        partition.ids_in_radius_iterator_order(10., 10., 0., |_| true),
        vec![90, 2, 70]
    );
    // updateCellsTouched removes every COI and then prepends new coverage,
    // including when the actor remains in the same cell.
    partition.register_object_at(2, 11., 11.);
    assert_eq!(
        partition.ids_in_radius_iterator_order(10., 10., 0., |_| true),
        vec![90, 70, 2]
    );
    assert_eq!(partition.ids_in_radius(10., 10., 0.), vec![2, 70, 90]);
}

#[test]
fn local_radius_queries_match_the_full_occupied_cell_scan() {
    for (origin, size, bounded) in [([0., 0.], 40., false), ([100.25, -60.5], 45.6, true)] {
        let mut partition = PartitionManager::new();
        if bounded {
            let mut shroud = generals_sim::shroud::ShroudManager::new();
            shroud
                .init_shroud_grid_at_origin_with_cell_size(origin, size * 28., size * 28., size)
                .unwrap();
            partition.configure_grid_from_shroud(&shroud);
        }
        let location = |x: f32, z: f32| (origin[0] + size * x, origin[1] + size * z);
        for row in 0..24 {
            for column in 0..24 {
                let (x, z) = location(column as f32 + 0.25, row as f32 + 0.25);
                partition.register_object_at(1 + row * 24 + column, x, z);
            }
        }
        let (x, z) = location(8.25, 8.25);
        partition.register_object_footprint(800, x, z, size * 1.4);
        partition.register_object_at(801, x, z);
        assert!(
            partition
                .radius_cell_query(x, z, 0.)
                .local_lookup_bounds(partition.cell_count())
                .is_some()
        );

        for (cx, cz) in [(8.25, 8.25), (0.25, 0.25), (-0.75, 1.25), (28.25, 28.25)] {
            let (x, z) = location(cx, cz);
            for radius in [
                0.,
                size / 7.,
                size,
                size * 2.,
                size * 20.,
                1_000_000.,
                -0.25,
                f32::NAN,
            ] {
                let query = partition.radius_cell_query(x, z, radius);
                let query_sorted = partition.radius_cell_query(x, z, radius.max(0.0));
                let mut ids: Vec<u32> = Vec::new();
                for (cell, occupants) in partition.occupied_cells() {
                    if query_sorted.accepts([cell.0, cell.1]) {
                        ids.extend(occupants.iter().map(|occupant| occupant.id));
                    }
                }
                ids.sort_unstable();
                ids.dedup();
                assert_eq!(partition.ids_in_radius(x, z, radius), ids);
                for needle in [1, 201, 800, 801, u32::MAX] {
                    assert_eq!(
                        partition.any_in_radius_buckets(x, z, radius, |id| id == needle),
                        ids.contains(&needle)
                    );
                }

                let mut buckets: Vec<((i32, i64, i64), Vec<u32>)> = Vec::new();
                for ((x, z), occupants) in partition.occupied_cells() {
                    if let Some(key) = query.traversal_key([x, z]) {
                        buckets.push((key, occupants.iter().map(|occupant| occupant.id).collect()));
                    }
                }
                buckets.sort_unstable_by_key(|(key, _)| *key);
                let mut seen = std::collections::HashSet::new();
                let mut encounters = Vec::new();
                for ((ring, _, _), occupants) in buckets {
                    encounters.extend(
                        occupants
                            .iter()
                            .rev()
                            .copied()
                            .filter(|&id| seen.insert(id))
                            .map(|id| (ring, id)),
                    );
                }
                let mut visited = Vec::new();
                partition.visit_radius_coi_order(x, z, radius, |id| visited.push(id));
                assert_eq!(
                    visited,
                    encounters.iter().map(|&(_, id)| id).collect::<Vec<_>>()
                );
                assert_eq!(
                    partition.ids_in_radius_iterator_order(x, z, radius, |id| id % 3 != 0),
                    visited
                        .iter()
                        .rev()
                        .copied()
                        .filter(|id| id % 3 != 0)
                        .collect::<Vec<_>>(),
                );

                let distance = |id: u32| (id % 5 != 0).then_some((id % 3) as f32);
                let mut expected_probes = Vec::new();
                let mut best = radius * radius;
                let mut chosen = None;
                let mut found_bucket = None;
                for (ring, id) in encounters {
                    if found_bucket.is_some_and(|found| ring > found) {
                        break;
                    }
                    expected_probes.push(id);
                    if let Some(d) = distance(id).filter(|&d| d < best) {
                        best = d;
                        chosen = Some(id);
                        found_bucket = Some(ring);
                    }
                }
                let mut probes = Vec::new();
                let closest = partition.closest_in_radius(x, z, radius, |id| {
                    probes.push(id);
                    distance(id)
                });
                assert_eq!(probes, expected_probes);
                assert_eq!(closest, chosen);
            }
        }
    }
}

#[test]
fn incoming_candidates_share_the_first_encounter_and_strict_distance_rule() {
    let mut partition = PartitionManager::new();
    partition.register_object_footprint(10, 10., 10., 48.);
    partition.register_object_at(20, 160., 10.);
    let mut probes = Vec::new();
    let closest =
        partition.closest_in_radius_including(10., 10., 240., [10, 30, 30, 40, 50], |id| {
            probes.push(id);
            Some(match id {
                10 | 30 => 16.,
                40 | 50 => 4.,
                _ => 0.,
            })
        });
    // The first published ring wins over later rings. Pending entries
    // are still compared once, in queue order, including equal distances.
    assert_eq!(probes, [10, 30, 40, 50]);
    assert_eq!(closest, Some(40));
}

#[test]
fn cpp_fastest_iterator_reverses_bucket_then_y_x_and_filters_once() {
    let mut partition = PartitionManager::new();
    partition.register_object_at(8, -30., -30.);
    partition.register_object_at(7, 10., 10.);
    partition.register_object_at(6, 50., 50.);
    // All adjacent cells belong to radius bucket zero. Source offsets
    // visit y then x; SimpleObjectIterator prepend reverses accepted rows.
    assert_eq!(
        partition.ids_in_radius_iterator_order(10., 10., 0., |_| true),
        vec![6, 7, 8]
    );
    partition.register_object_footprint(4, 10., 10., 50.);
    let mut calls = std::collections::HashMap::new();
    let accepted = partition.ids_in_radius_iterator_order(10., 10., 80., |id| {
        *calls.entry(id).or_insert(0) += 1;
        id != 4
    });
    assert_eq!(calls[&4], 1);
    assert!(!accepted.contains(&4));
    assert_eq!(accepted, vec![6, 7, 8]);
}

/// Exact minimum XZ distance between a segment and an axis-aligned cell
/// rectangle; zero when they overlap. Test reference oracle only.
fn xz_segment_cell_distance(ax: f32, az: f32, bx: f32, bz: f32, cell: [f32; 4]) -> f32 {
    // Sample the exact segment-to-aabb distance by clamping segment
    // points: exact for convex shapes — compute min over segment of the
    // point-to-rect distance using the slab parametric form.
    let mut best = f32::INFINITY;
    // The closest pair between a segment and a convex rect lies either
    // with the segment endpoint closest to the rect or at a rect corner
    // projected onto the segment. Checking endpoints-in-rect, rect
    // corners-on-segment, and edge-edge crossings covers convex-convex
    // exactly; a cheap dense sampling is exact enough as a test oracle
    // because implementation padding exceeds one full cell everywhere.
    let point_rect = |px: f32, pz: f32| {
        let dx = (cell[0] - px).max(0.0).max(px - cell[2]);
        let dz = (cell[1] - pz).max(0.0).max(pz - cell[3]);
        (dx * dx + dz * dz).sqrt()
    };
    best = best.min(point_rect(ax, az)).min(point_rect(bx, bz));
    let seg_point = |t: f32| (ax + (bx - ax) * t, az + (bz - az) * t);
    for &(cx, cz) in &[(cell[0], cell[1]), (cell[2], cell[1]), (cell[0], cell[3]), (cell[2], cell[3])] {
        let dx = bx - ax;
        let dz = bz - az;
        let len2 = dx * dx + dz * dz;
        let t = if len2 > 0.0 {
            (((cx - ax) * dx + (cz - az) * dz) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (px, pz) = seg_point(t);
        let d = ((px - cx) * (px - cx) + (pz - cz) * (pz - cz)).sqrt();
        best = best.min(d);
    }
    // Edge-edge intersections mean zero distance.
    let crosses = |x1: f32, z1: f32, x2: f32, z2: f32, x3: f32, z3: f32, x4: f32, z4: f32| {
        let d = (x2 - x1) * (z4 - z3) - (z2 - z1) * (x4 - x3);
        if d.abs() < 1e-12 {
            return false;
        }
        let t = ((x3 - x1) * (z4 - z3) - (z3 - z1) * (x4 - x3)) / d;
        let u = ((x3 - x1) * (z2 - z1) - (z3 - z1) * (x2 - x1)) / d;
        (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)
    };
    let edges = [
        (cell[0], cell[1], cell[2], cell[1]),
        (cell[2], cell[1], cell[2], cell[3]),
        (cell[2], cell[3], cell[0], cell[3]),
        (cell[0], cell[3], cell[0], cell[1]),
    ];
    for &(x3, z3, x4, z4) in &edges {
        if crosses(ax, az, bx, bz, x3, z3, x4, z4) {
            return 0.0;
        }
    }
    // Segment fully inside rect (both endpoints) → zero.
    let inside = |px: f32, pz: f32| {
        px >= cell[0] && px <= cell[2] && pz >= cell[1] && pz <= cell[3]
    };
    if inside(ax, az) || inside(bx, bz) {
        return 0.0;
    }
    best
}

#[test]
fn swept_segment_candidates_cover_capsule_cells_with_linear_cost() {
    let origin = [0.0f32, 0.0f32];
    let mut shroud = generals_sim::shroud::ShroudManager::new();
    shroud
        .init_shroud_grid_at_origin_with_cell_size(origin, 80.0, 80.0, 10.0)
        .unwrap();
    let mut pm = PartitionManager::new();
    pm.configure_grid_from_shroud(&shroud);
    // Deterministic pseudo-random population of circles and boxes.
    let mut state = 0x12345678u32;
    let mut rng = move || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 8) as f32 / 16777216.0
    };
    for id in 1..=120u32 {
        let x = rng() * 780.0 + 10.0;
        let z = rng() * 780.0 + 10.0;
        let fp = if id % 3 == 0 {
            HostPartitionFootprint {
                major_radius: 6.0 + rng() * 10.0,
                minor_radius: 2.0 + rng() * 4.0,
                angle: rng() * 3.0,
                is_small: false,
                is_box: true,
            }
        } else {
            HostPartitionFootprint {
                major_radius: 3.0 + rng() * 5.0,
                minor_radius: 3.0,
                angle: 0.0,
                is_small: false,
                is_box: false,
            }
        };
        pm.register_object_geometry(id, x, z, fp);
    }
    let cell_size = 10.0f32;
    // 500+ deterministic segments across angles, lengths, and coordinates.
    let mut checked = 0usize;
    let mut long_diag_savings = Vec::new();
    // Retain the original centiradian grid and also cover a full turn.
    for (case, period) in [628.0_f32 / 100.0, std::f32::consts::TAU]
        .into_iter()
        .flat_map(|period| (0..540usize).map(move |case| (case, period)))
    {
        let t = case as f32;
        let fx = (t * 37.0) % 700.0 + 40.0;
        let fz = (t * 53.0) % 700.0 + 40.0;
        let angle = (t * 0.71) % period;
        let length = 30.0 + (t * 17.0) % 350.0;
        let mut tx = fx + angle.p_cos() * length;
        let mut tz = fz + angle.p_sin() * length;
        if case % 5 == 4 {
            // negative / out-of-grid endpoints
            tx -= 850.0;
        }
        if case % 7 == 6 {
            tz -= 880.0;
        }
        let from = glam::Vec3::new(fx, 0.0, fz);
        let to = glam::Vec3::new(tx, 0.0, tz);
        let radius = 8.0 + (t * 3.0) % 24.0;
        let mut visited = std::collections::HashSet::new();
        let mut visited_cells = std::collections::HashSet::new();
        pm.visit_swept_segment_candidates(from, to, radius, |row| {
            visited.insert(row.id);
        });
        pm.for_each_swept_segment_cell(from, to, radius, |cx, cz| {
            visited_cells.insert((cx, cz));
        });
        // Reference: every object in any cell overlapping the capsule,
        // computed with the exact segment-cell oracle.
        let mut reference = std::collections::HashSet::new();
        let minx = fx.min(tx) - radius - cell_size;
        let maxx = fx.max(tx) + radius + cell_size;
        let minz = fz.min(tz) - radius - cell_size;
        let maxz = fz.max(tz) + radius + cell_size;
        let (ccx0, ccz0) = pm.receiving_cell_coords(minx, minz);
        let (ccx1, ccz1) = pm.receiving_cell_coords(maxx, maxz);
        for cz in ccz0..=ccz1 {
            for cx in ccx0..=ccx1 {
                let rect = [
                    origin[0] + cx as f32 * cell_size,
                    origin[1] + cz as f32 * cell_size,
                    origin[0] + (cx + 1) as f32 * cell_size,
                    origin[1] + (cz + 1) as f32 * cell_size,
                ];
                if xz_segment_cell_distance(fx, fz, tx, tz, rect) <= radius {
                    if let Some(occupants) = pm.cell_slice(cx, cz) {
                        for occupant in occupants {
                            reference.insert(occupant.id);
                        }
                    }
                }
            }
        }
        let missing: Vec<u32> = reference.difference(&visited).copied().collect();
        assert!(
            missing.is_empty(),
            "case {case}: capsule objects missed by traversal: {missing:?}"
        );
        checked += 1;
        // Cost check on long diagonal sweeps: traversal must visit
        // strictly fewer cells than the axis-aligned box walk.
        if length > 200.0 && (angle.p_cos().abs() - angle.p_sin().abs()).abs() < 0.3 {
            let lo = glam::Vec3::new(fx.min(tx) - radius, 0.0, fz.min(tz) - radius);
            let hi = glam::Vec3::new(fx.max(tx) + radius, 0.0, fz.max(tz) + radius);
            let (bx0, bz0) = pm.receiving_cell_coords(lo.x, lo.z);
            let (bx1, bz1) = pm.receiving_cell_coords(hi.x, hi.z);
            let box_area = (bx1 - bx0 + 1) as i64 * (bz1 - bz0 + 1) as i64;
            long_diag_savings.push((box_area, visited_cells.len() as i64));
        }
    }
    assert_eq!(checked, 1080);
    assert!(!long_diag_savings.is_empty());
    for (box_area, capsule_cells) in long_diag_savings {
        assert!(
            capsule_cells < box_area,
            "long diagonal capsule {capsule_cells} not below box {box_area}"
        );
    }
}

#[test]
fn dense_and_overflow_cells_stay_consistent_across_moves_and_removals() {
    let origin = [0.0f32, 0.0f32];
    let mut shroud = generals_sim::shroud::ShroudManager::new();
    shroud
        .init_shroud_grid_at_origin_with_cell_size(origin, 100.0, 100.0, 10.0)
        .unwrap();
    let mut pm = PartitionManager::new();
    pm.configure_grid_from_shroud(&shroud);
    let fp = HostPartitionFootprint::small_circle(2.0);
    // In-grid registrations land in dense storage; footprint fill clips
    // out-of-grid coverage away entirely, exactly like the sparse map.
    pm.register_object_geometry(1, 50.0, 50.0, fp);
    pm.register_object_geometry(2, 55.0, 55.0, fp);
    pm.register_object_geometry(3, -41.3, -42.7, fp);
    let count = pm.occupied_cell_count();
    assert_eq!(count, pm.cell_count());
    let rows = pm.captured_cell_id_rows();
    assert_eq!(rows.len(), count);
    assert!(
        pm.overflow_cells.is_empty(),
        "grid-clipped coverage never reaches overflow: {:?}",
        pm.overflow_cells.keys().collect::<Vec<_>>()
    );
    assert!(pm.object_cells[&3].cells.is_empty(), "off-map object keeps no COI cells");
    // COI neighbor order identical for dense membership: newest first.
    let order = pm.neighbor_ids_in_coi_order(1);
    assert_eq!(order.first(), Some(&2));
    // Moves inside the grid stay dense and counts remain exact.
    pm.register_object_geometry(2, 95.0, 95.0, fp);
    assert!(pm.cell_slice(9, 9).is_some());
    let before = pm.occupied_cell_count();
    pm.unregister_object(2);
    assert_eq!(pm.occupied_cell_count(), before - 1);
    // Radius query reads dense membership.
    let wide = pm.ids_in_radius(50.0, 50.0, 30.0);
    assert!(wide.contains(&1));
    // Pre-map registrations use overflow exclusively; installing the grid
    // clears them through configure, so the modes never mix.
    let mut premap = PartitionManager::new();
    premap.register_object_geometry(9, -41.3, -42.7, fp);
    premap.register_object_geometry(10, 13.0, 17.0, fp);
    assert!(!premap.overflow_cells.is_empty());
    assert!(premap.dense_cells.is_empty());
    assert_eq!(premap.occupied_cell_count(), premap.overflow_cells.len());
    let rows = premap.captured_cell_id_rows();
    assert_eq!(rows.len(), premap.overflow_cells.len());
    // Re-bucketing a capture restores identical membership rows.
    let mut restored = PartitionManager::new();
    restored.rebucket_captured_cells(rows.clone());
    assert_eq!(restored.captured_cell_id_rows(), rows);
}

#[test]
fn mapless_restamp_rotates_existing_rows_and_reindexes_only_new_coverage() {
    let mut grid = PartitionManager::new();
    let shape = HostPartitionFootprint::small_circle(1.);
    for (id, x) in [(1, -15.), (2, -18.), (1, -15.), (2, -19.)] {
        grid.register_object_geometry(id, x, 15., shape);
    }
    let rows = grid.cell_slice(-1, 0).unwrap_or_default();
    assert_eq!(
        rows.iter().map(|row| (row.id, row.x)).collect::<Vec<_>>(),
        [(1, -15.), (2, -19.)]
    );
    assert_eq!(grid.occupied_cell_count(), 1);
    grid.register_object_geometry(1, 80.5, 15., shape);
    assert_eq!(grid.cell_slice(-1, 0).map(|rows| rows.len()), Some(1));
    assert_eq!(grid.object_cell_bounds(1), Some([1, 0, 2, 0]));
    assert_eq!(grid.bounds_by_id, [(1, [1, 0, 2, 0]), (2, [-1, 0, -1, 0])]);
}

#[test]
fn same_cell_reregistration_refreshes_occupant_pose() {
    let origin = [0.0f32, 0.0f32];
    let mut shroud = generals_sim::shroud::ShroudManager::new();
    shroud
        .init_shroud_grid_at_origin_with_cell_size(origin, 100.0, 100.0, 10.0)
        .unwrap();
    let mut pm = PartitionManager::new();
    pm.configure_grid_from_shroud(&shroud);
    let fp = HostPartitionFootprint::small_circle(1.0);
    // Both units live in cell (0, 0); 3.0 apart with combined radius
    // 2.0 means the exact contact check fails: not touching.
    pm.register_object_geometry(1, 5.0, 5.0, fp);
    pm.register_object_geometry(2, 8.0, 5.0, fp);
    // Move unit 1 inside the SAME cell right next to unit 2. Coverage is
    // unchanged, so this exercises the rotation branch that previously
    // kept the entry-point pose.
    pm.register_object_geometry(1, 6.5, 5.0, fp);
    let occupants = pm.cell_slice(0, 0).expect("dense cell");
    let moved = occupants.iter().find(|o| o.id == 1).expect("unit 1 occupant");
    assert_eq!(moved.x, 6.5, "occupant x must refresh on same-cell moves");
    assert_eq!(moved.z, 5.0, "occupant z must refresh on same-cell moves");
    assert_eq!(moved.contact_radius, 1.0);
    // The shock broadphase pre-rejection circle test must pass for this
    // real contact (distance 1.5 < reach 1.0 + 1.0 + 0.01 + 0.02); with
    // the stale entry pose at x = 5.0 it would have falsely rejected.
    let other = occupants.iter().find(|o| o.id == 2).expect("unit 2 occupant");
    assert!(pm.may_reach_occupant(glam::Vec3::new(6.5, 0., 5.), 1., other));
}

#[test]
fn packed_sweep_is_identical_to_scalar_including_dirty_rows_and_tails() {
    let mut pm = PartitionManager::new();
    let rows: Vec<_> = (0..33).map(|id| CellOccupant::of(
        id, ((id * 773) % 17) as f32, ((id * 29) % 11) as f32,
        HostPartitionFootprint::small_circle((id % 5) as f32),
    )).collect();
    for dirty in [false, true] {
        if dirty {
            for id in (0..33).step_by(3) { pm.pending_cell_updates.insert(id); }
        }
        for count in 0..=rows.len() {
            for radius in [0., 0.97, 3., 8., f32::INFINITY, f32::NAN] {
                let center = glam::Vec3::new(4., 1., 3.);
                let expected = pm.reachable_rows(&rows[..count], center, radius).map(|r| r.id);
                let mut actual = Vec::new();
                pm.visit_reachable::<false>(&rows[..count], center, radius, &mut |r| actual.push(r.id));
                assert!(expected.eq(actual.iter().copied()));
                let mut reverse = Vec::new();
                pm.visit_reachable::<true>(&rows[..count], center, radius, &mut |r| reverse.push(r.id));
                assert!(actual.into_iter().rev().eq(reverse));
            }
        }
    }
}

#[test]
fn reachable_cell_rows_preserve_sweep_and_contact_order() {
    let mut pm = PartitionManager::new();
    let birth = std::sync::Arc::new(());
    pm.attach_receiving_identity_for_test(7, &birth);
    pm.pending_cell_updates.insert(7);
    let rows = [4, 5, 6, 7, 8].map(|id| CellOccupant::of(
        id, if id % 2 == 0 { 0. } else { 20. }, 0., HostPartitionFootprint::small_circle(1.),
    ));
    let ids = || pm.reachable_rows(&rows, glam::Vec3::ZERO, 0.5).map(|r| r.id);
    assert!(ids().eq([4, 6, 7, 8]));
    assert!(ids().rev().eq([8, 7, 6, 4]));
}

#[test]
fn stale_or_near_contact_always_reaches_the_exact_test() {
    let mut pm = PartitionManager::new();
    let birth = std::sync::Arc::new(());
    let row = CellOccupant::of(7, 10., 0., HostPartitionFootprint::small_circle(1.));
    assert!(!pm.may_reach_occupant(glam::Vec3::ZERO, 1., &row));
    assert!(pm.may_reach_occupant(glam::Vec3::new(7.976, 0., 0.), 1., &row));
    pm.attach_receiving_identity_for_test(7, &birth);
    assert!(pm.may_reach_occupant(glam::Vec3::ZERO, 1., &row));
}

#[test]
fn pending_cell_update_flag_tracks_dirty_queue_lifecycle() {
    let mut pm = PartitionManager::new();
    let birth = std::sync::Arc::new(());
    // attach via the internal identity path used by dirty tests
    pm.attach_receiving_identity_for_test(7, &birth);
    assert!(pm.is_pending_cell_update(7), "attach dirties with cells=true");
    let dirty = pm.take_next_receiving_dirty().expect("queued");
    assert_eq!(dirty.object_id, 7);
    assert!(!pm.is_pending_cell_update(7), "pop clears the pending flag");
    pm.mark_receiving_object_dirty(7, &birth, false);
    assert!(!pm.is_pending_cell_update(7), "collision-only dirty is exact");
    pm.mark_receiving_object_dirty(7, &birth, true);
    assert!(pm.is_pending_cell_update(7), "upgrade arms the pending flag");
    pm.mark_receiving_object_dirty(7, &birth, false);
    assert!(pm.is_pending_cell_update(7), "flag is not disarmed by later collision-only dirties");
    assert!(pm.unregister_object(7));
    assert!(!pm.is_pending_cell_update(7), "detach clears the pending flag");
}
