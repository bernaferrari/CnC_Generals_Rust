use super::*;

// Independent cell-by-cell traversal for small maps. Seeding in row order
// checks stable IDs as well as the connectivity of each component.
fn reference(cells: &[Cell], width: usize) -> Vec<u16> {
    let mut zones = vec![0; cells.len()];
    let mut id = 0;
    for (start, &kind) in cells.iter().enumerate() {
        if zones[start] != 0 {
            continue;
        }
        id += 1;
        zones[start] = id;
        let mut queue = std::collections::VecDeque::from([start]);
        while let Some(i) = queue.pop_front() {
            for j in [i.wrapping_sub(width), i + width, i.wrapping_sub(1), i + 1] {
                if j >= cells.len() || i % width != j % width && i / width != j / width {
                    continue;
                }
                if zones[j] == 0 && cells[j] == kind {
                    zones[j] = id;
                    queue.push_back(j);
                }
            }
        }
    }
    zones
}

#[test]
fn scanline_labels_and_surface_links_match_all_three_by_three_partitions() {
    let mut links = ZoneConnectivity::default();
    let mut labels = [0; 9];
    for (kind, surface) in [
        (Cell::Water, SURFACE_WATER),
        (Cell::Rubble, SURFACE_RUBBLE),
        (Cell::Cliff, SURFACE_CLIFF),
        (Cell::Obstacle, 0),
    ] {
        for mask in 0..512 {
            let cells: [Cell; 9] = std::array::from_fn(|i| {
                if mask & (1 << i) == 0 {
                    Cell::Clear
                } else {
                    kind
                }
            });
            links.rebuild(&mut labels, 3, |i| cells[i], |_| true, &[0; 9]);
            assert_eq!(labels.as_slice(), reference(&cells, 3), "mask {mask}");
            for &zone in &labels {
                assert_eq!(links.effective_zone(SURFACE_GROUND, false, zone), zone);
                assert_eq!(
                    links.effective_zone(SURFACE_GROUND | surface, kind == Cell::Obstacle, zone),
                    1
                );
                let terrain = if kind == Cell::Obstacle { 1 } else { zone };
                assert_eq!(links.terrain()[zone as usize], terrain);
            }
        }
    }
}

#[test]
fn bridge_links_cross_ground_but_keep_local_search_blocks_separate() {
    let cells = [
        Cell::Clear,
        Cell::Water,
        Cell::Clear,
        Cell::Cliff,
        Cell::Clear,
    ];
    let deck = PathfindLayerEnum::Bridge1 as u8;
    let mut labels = [0; 5];
    let links = HierarchicalZones::build(
        &mut labels,
        5,
        |i| cells[i],
        |_| false,
        [(0, deck), (1, deck), (4, deck)].into_iter(),
    );
    assert_eq!(labels, [1, 2, 3, 4, 5]);
    for surface in [0, SURFACE_WATER, SURFACE_CLIFF, SURFACE_RUBBLE] {
        let mask = SURFACE_GROUND | surface;
        assert_eq!(
            links.local.effective_zone(mask, false, 5),
            if surface == SURFACE_CLIFF { 3 } else { 5 }
        );
        assert_eq!(links.global.effective_zone(mask, false, 5), 1);
    }
    assert_eq!(links.global.effective_zone(SURFACE_GROUND, false, 2), 2);
    assert_eq!(
        links
            .global
            .effective_zone(SURFACE_GROUND | SURFACE_CLIFF, false, 3),
        1
    );

    let mut host = ZoneConnectivity::default();
    host.rebuild(
        &mut labels,
        5,
        |i| cells[i],
        |_| false,
        &[deck, deck, 0, 0, deck],
    );
    assert_eq!(labels, [1, 2, 3, 4, 1]);
    assert_eq!(host.terrain().len(), 5);
    assert_eq!(host.effective_zone(SURFACE_GROUND, false, 5), 5);
    host.rebuild(&mut labels, 5, |i| cells[i], |_| false, &[0; 5]);
    assert_eq!(labels, [1, 2, 3, 4, 5]);
    assert_eq!(host.terrain().len(), 6);
}

#[test]
fn leaving_a_block_to_bypass_a_wall_only_connects_global_zones() {
    let mut labels = vec![0; BLOCK * (BLOCK + 1)];
    let links = HierarchicalZones::build(
        &mut labels,
        BLOCK,
        |i| {
            if i % BLOCK == 5 && i / BLOCK < BLOCK {
                Cell::Impassable
            } else {
                Cell::Clear
            }
        },
        |_| false,
        std::iter::empty(),
    );
    let a = labels[5 * BLOCK + 4];
    let b = labels[5 * BLOCK + 6];
    assert_ne!(
        links.local.effective_zone(SURFACE_GROUND, false, a),
        links.local.effective_zone(SURFACE_GROUND, false, b)
    );
    assert_eq!(
        links.global.effective_zone(SURFACE_GROUND, false, a),
        links.global.effective_zone(SURFACE_GROUND, false, b)
    );
}

#[test]
fn crusher_applies_before_water_and_water_takes_priority_over_rubble() {
    let cells = [
        Cell::Water,
        Cell::Clear,
        Cell::Obstacle,
        Cell::Clear,
        Cell::Rubble,
    ];
    let mut labels = [0; 5];
    let mut links = ZoneConnectivity::default();
    links.rebuild(&mut labels, 5, |i| cells[i], |_| true, &[0; 5]);
    let mask = SURFACE_GROUND | SURFACE_WATER | SURFACE_RUBBLE;
    assert_eq!(links.effective_zone(mask, true, 4), 1);
    assert_eq!(links.effective_zone(mask, false, 4), 4);
    assert_eq!(links.effective_zone(mask, false, 5), 5);
    assert_eq!(
        links.effective_zone(SURFACE_GROUND | SURFACE_RUBBLE, false, 5),
        4
    );
}

#[test]
fn last_representable_zone_is_flattened_even_at_full_capacity() {
    let mut union = ZoneUnion::default();
    union.reset(u16::MAX);
    union.join(u16::MAX, u16::MAX - 1);
    union.join(u16::MAX - 1, 1);
    union.flatten();
    assert_eq!(union.get(u16::MAX), 1);
}
