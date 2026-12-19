//! Unit and scale tests for the deterministic flow-field crowd navigation engine.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

use glam::Vec2;

use crate::pathfinding::cell::GridCoord;

use super::field::edge_traversal_cost;
use super::formation::quantized_pair_cost;
use super::*;

fn naive_dijkstra(grid: &impl CostField, goal: GridCoord) -> Vec<u32> {
    let w = grid.width();
    let h = grid.height();
    let mut dist = vec![UNREACHABLE_COST; w * h];
    let Some(goal_idx) = grid_index(goal, w, h) else {
        return dist;
    };
    if !grid.is_passable(goal) {
        return dist;
    }
    let mut heap: BinaryHeap<Reverse<(u32, i32, i32)>> = BinaryHeap::new();
    dist[goal_idx] = 0;
    heap.push(Reverse((0, goal.y, goal.x)));
    while let Some(Reverse((d, y, x))) = heap.pop() {
        let cur = GridCoord::new(x, y);
        let Some(ci) = grid_index(cur, w, h) else {
            continue;
        };
        if d != dist[ci] {
            continue;
        }
        let c_cost = grid.traversal_cost(cur);
        for &(dx, dy) in &NEIGHBOR_DIRS {
            let Some(n) = neighbor_step_allowed(grid, cur, dx, dy) else {
                continue;
            };
            let Some(ni) = grid_index(n, w, h) else {
                continue;
            };
            let nd = d.saturating_add(edge_traversal_cost(dx != 0 && dy != 0, c_cost));
            if nd < dist[ni] {
                dist[ni] = nd;
                heap.push(Reverse((nd, n.y, n.x)));
            }
        }
    }
    dist
}

#[test]
fn forbids_corner_cutting_around_l_shaped_walls() {
    let mut map = WalkabilityMap::new(8, 8, 10.0, Vec2::ZERO);
    // L-shaped wall with corner at (3, 3) blocking diagonal (2,3)->(3,2) and pinch (2,2)->(3,3).
    map.set_blocked(GridCoord::new(3, 3), true);
    map.set_blocked(GridCoord::new(4, 3), true);
    map.set_blocked(GridCoord::new(3, 4), true);

    let field = FlowField::build(&map, GridCoord::new(4, 4));
    // From (2, 3), stepping diagonally to (3, 2) or (3, 4) would cut across (3, 3).
    // Stepping straight east hits (3, 3). It must route strictly around the corner.
    let d_2_3 = field.flow_direction(GridCoord::new(2, 3));
    assert!(d_2_3.is_finite());
    assert!(
        !(d_2_3.x > 0.0 && d_2_3.y > 0.0),
        "flow at (2,3) must not cut into blocked corner (3,3)/(3,4): {d_2_3:?}"
    );

    // Diagonal pinch test: two walls touching at corners prevent squeezing between them.
    let mut pinch = WalkabilityMap::new(6, 6, 10.0, Vec2::ZERO);
    pinch.set_blocked(GridCoord::new(3, 2), true);
    pinch.set_blocked(GridCoord::new(2, 3), true);
    // Seal outer perimeter so the ONLY way from (2,2) to (3,3) would be diagonal squeeze.
    for i in 0..6 {
        pinch.set_blocked(GridCoord::new(i, 0), true);
        pinch.set_blocked(GridCoord::new(i, 5), true);
        pinch.set_blocked(GridCoord::new(0, i), true);
        pinch.set_blocked(GridCoord::new(5, i), true);
    }
    pinch.set_blocked(GridCoord::new(1, 3), true);
    pinch.set_blocked(GridCoord::new(3, 1), true);
    pinch.set_blocked(GridCoord::new(4, 2), true);
    pinch.set_blocked(GridCoord::new(2, 4), true);
    let pinch_field = FlowField::build(&pinch, GridCoord::new(3, 3));
    assert_eq!(
        pinch_field.integration_cost(GridCoord::new(2, 2)),
        UNREACHABLE_COST
    );
    assert_eq!(pinch_field.flow_direction(GridCoord::new(2, 2)), Vec2::ZERO);

    // Verify sampled direction at the corner never points into the blocked diagonal.
    let corner_sample = field.sample_direction(&map, map.cell_to_world(GridCoord::new(2, 3)));
    assert!(corner_sample.x <= 0.0 || corner_sample.y <= 0.0);
}

#[test]
fn integration_field_matches_exact_dijkstra_on_weighted_terrain() {
    let mut map = WalkabilityMap::new(16, 12, 10.0, Vec2::new(-20.0, 5.0));
    // Road strip along y = 2.
    for x in 1..15 {
        map.set_cost(GridCoord::new(x, 2), ROAD_TRAVERSAL_COST);
    }
    // Mud patch across the center.
    for y in 4..9 {
        for x in 4..11 {
            map.set_cost(GridCoord::new(x, y), MUD_TRAVERSAL_COST);
        }
    }
    // Obstacle wall forcing detour.
    for y in 0..7 {
        map.set_blocked(GridCoord::new(12, y), true);
    }
    let goal = GridCoord::new(14, 5);
    let field = FlowField::build(&map, goal);
    let reference = naive_dijkstra(&map, goal);

    for y in 0..12 {
        for x in 0..16 {
            let c = GridCoord::new(x, y);
            let expected = reference[y as usize * 16 + x as usize];
            assert_eq!(
                field.integration_cost(c),
                expected,
                "mismatch at cell ({x}, {y})"
            );
        }
    }
    // Road at (3, 2) must be strictly cheaper than adjacent mud/clear cell above it.
    assert!(
        field.integration_cost(GridCoord::new(3, 2)) < field.integration_cost(GridCoord::new(3, 6))
    );
}

#[test]
fn cost_based_formation_assignment_beats_naive_index_pairing() {
    let map = WalkabilityMap::new(24, 24, 10.0, Vec2::ZERO);
    let goal = GridCoord::new(18, 12);
    let field = FlowField::build(&map, goal);
    let slots = generate_formation_slots(
        &map,
        map.cell_to_world(goal),
        Vec2::X,
        8,
        12.0,
        FormationLayout::Line,
    );
    assert_eq!(slots.len(), 8);

    // Place units in reversed order relative to slot Y positions so naive index pairing crisscrosses.
    let units: Vec<UnitRequest> = (0..8)
        .map(|i| UnitRequest {
            id: 100 + i as u32,
            pos: Vec2::new(60.0, slots[7 - i].pos.y),
        })
        .collect();

    let assignments = assign_formation_slots(&units, &slots, Some(&field));
    assert_eq!(assignments.len(), 8);

    let optimal_cost: u64 = assignments.iter().map(|a| a.cost as u64).sum();
    let naive_cost: u64 = (0..8)
        .map(|i| quantized_pair_cost(&units[i], &slots[i], Some(&field)))
        .sum();

    assert!(
        optimal_cost < naive_cost,
        "expected optimal cost {optimal_cost} < naive {naive_cost}"
    );
    // Unit 100 started opposite slot 7, so it should pick slot 7 instead of crossing to slot 0.
    assert_eq!(assignments[0].slot_index, 7);
    assert_eq!(assignments[7].slot_index, 0);
}

#[test]
fn narrow_passage_reservation_enforces_capacity_and_advances_queue() {
    let mut map = WalkabilityMap::new(14, 7, 10.0, Vec2::ZERO);
    // Build a wall across x = 6 with a 2-cell gate at y = 3..=4.
    for y in 0..7 {
        if y != 3 && y != 4 {
            map.set_blocked(GridCoord::new(6, y), true);
        }
    }
    let spans = map.detect_choke_points(2);
    assert!(!spans.is_empty());
    let gate_id = map.choke_tag(GridCoord::new(6, 3));
    assert_ne!(gate_id, 0);

    let mut table = PassageReservationTable::new();
    table.register_passage(PassageSpan {
        id: gate_id,
        cells: vec![GridCoord::new(6, 3), GridCoord::new(6, 4)],
        capacity: 2,
        traversal_ticks: 5,
    });

    let unit_ids = [10, 11, 12, 13, 14, 15];
    let reservations = table.request_batch_slots(gate_id, &unit_ids, 0, Some(5));
    assert_eq!(reservations.len(), 6);

    // No tick ever exceeds capacity 2.
    for tick in 0..20 {
        assert!(table.active_count(gate_id, tick) <= 2);
    }
    assert_eq!(table.active_count(gate_id, 0), 2);
    assert_eq!(table.queued_count(gate_id, 0), 4);
    assert!(table.can_enter(gate_id, 10, 0));
    assert!(table.can_enter(gate_id, 11, 0));
    assert!(!table.can_enter(gate_id, 12, 0));

    // Advance past the first wave; queued units 12 and 13 move into active slots cleanly.
    table.advance_tick(5);
    assert_eq!(table.active_count(gate_id, 5), 2);
    assert_eq!(table.queued_count(gate_id, 5), 2);
    assert!(!table.can_enter(gate_id, 10, 5));
    assert!(table.can_enter(gate_id, 12, 5));
    assert!(table.can_enter(gate_id, 13, 5));

    table.release_unit(14);
    table.advance_tick(10);
    assert_eq!(table.active_count(gate_id, 10), 1);
    assert!(table.can_enter(gate_id, 15, 10));
}

#[test]
fn local_obstruction_invalidation_repairs_wall_and_preserves_distant_cells() {
    let mut map = WalkabilityMap::new(40, 20, 10.0, Vec2::ZERO);
    // Split map into two disconnected zones with a vertical barrier at x = 25.
    for y in 0..20 {
        map.set_blocked(GridCoord::new(25, y), true);
    }
    let mut cache = FlowFieldCache::new(4);
    let key_main = FlowFieldKey::ground(GridCoord::new(20, 10));
    let key_far = FlowFieldKey::ground(GridCoord::new(35, 10));

    let _ = cache.get_or_build(&map, key_main);
    let _ = cache.get_or_build(&map, key_far);
    let far_before = cache
        .peek(&key_far)
        .map(|f| f.integration_cost(GridCoord::new(30, 10)));

    // Place a new vertical wall blocking the direct path to (20, 10).
    let wall_rect = GridRect::new(GridCoord::new(14, 7), GridCoord::new(14, 13));
    let new_rev = map.fill_rect_cost(wall_rect, IMPASSABLE_COST);
    let dirty_count = cache.invalidate_rect(wall_rect, new_rev);
    assert_eq!(dirty_count, 1);
    assert!(cache.is_dirty(&key_main));
    assert!(!cache.is_dirty(&key_far));

    // Repair locally and compare every cell against a fresh full rebuild.
    let repaired = cache.get_or_build(&map, key_main).clone();
    let fresh = FlowField::build(&map, key_main.goal_cell);
    assert_eq!(repaired.grid_revision(), new_rev);
    for y in 0..20 {
        for x in 0..40 {
            let c = GridCoord::new(x, y);
            assert_eq!(
                repaired.integration_cost(c),
                fresh.integration_cost(c),
                "local repair diverged from full build at ({x}, {y})"
            );
        }
    }
    // Distant isolated field remained untouched and valid at new revision.
    let far_after = cache.peek(&key_far).map(|f| {
        (
            f.grid_revision(),
            f.integration_cost(GridCoord::new(30, 10)),
        )
    });
    assert_eq!(far_after, Some((new_rev, far_before.unwrap_or(0))));
}

#[test]
fn turn_lookahead_detects_upcoming_90_degree_bend() {
    let mut map = WalkabilityMap::new(14, 14, 10.0, Vec2::ZERO);
    // Carve an L-shaped corridor: east along y=2 (x=1..=8), then north along x=8 (y=2..=10).
    for y in 0..14 {
        for x in 0..14 {
            map.set_blocked(GridCoord::new(x, y), true);
        }
    }
    for x in 1..=8 {
        map.set_blocked(GridCoord::new(x, 2), false);
    }
    for y in 2..=10 {
        map.set_blocked(GridCoord::new(8, y), false);
    }

    let field = FlowField::build(&map, GridCoord::new(8, 10));
    let start_pos = map.cell_to_world(GridCoord::new(3, 2));
    let lookahead = field.sample_lookahead_turn(&map, start_pos, 15.0, 70.0);

    assert!(lookahead.current_dir.x > 0.8);
    assert!(lookahead.lookahead_dir.y > 0.8);
    assert!(
        lookahead.turn_angle_rad > 1.2,
        "expected ~90-deg turn detected, got {} rad",
        lookahead.turn_angle_rad
    );
    assert!(lookahead.turn_sign > 0.0, "left/CCW bend expected");
    assert!(lookahead.recommended_speed_scale < 0.85);
}

#[test]
fn benchmark_1024_units_shared_flow_assignment_and_deterministic_steering() {
    let mut map = WalkabilityMap::new(64, 64, 10.0, Vec2::ZERO);
    // Add a wall with a wide gate separating the army from the destination.
    for y in 0..64 {
        if !(26..38).contains(&y) {
            map.set_blocked(GridCoord::new(32, y), true);
        }
    }

    let goal = GridCoord::new(50, 32);
    let mut cache = FlowFieldCache::new(8);
    let field = cache
        .get_or_build(&map, FlowFieldKey::ground(goal))
        .clone();

    let count = 1024usize;
    let slots = generate_formation_slots(
        &map,
        map.cell_to_world(goal),
        Vec2::X,
        count,
        5.0,
        FormationLayout::Grid { columns: 32 },
    );
    assert_eq!(slots.len(), count);

    let mut units = Vec::with_capacity(count);
    let mut requests = Vec::with_capacity(count);
    for i in 0..count {
        let row = i / 32;
        let col = i % 32;
        let pos = Vec2::new(60.0 + row as f32 * 6.0, 220.0 + col as f32 * 6.0);
        let id = (count - i) as u32; // reversed IDs test deterministic sorting
        requests.push(UnitRequest { id, pos });
        units.push(CrowdUnitState {
            id,
            pos,
            vel: Vec2::ZERO,
            radius: 1.8,
            max_speed: 25.0,
        });
    }

    let assign_a = assign_formation_slots(&requests, &slots, Some(&field));
    let assign_b = assign_formation_slots(&requests, &slots, Some(&field));
    assert_eq!(assign_a.len(), count);
    assert_eq!(assign_a, assign_b);

    let mut overrides = BTreeMap::new();
    for a in &assign_a {
        overrides.insert(a.unit_id, slots[a.slot_index].pos);
    }
    let cfg = SteeringConfig::default();

    let run_a = steer_crowd_batch(&units, &field, &map, &overrides, &cfg);
    let run_b = steer_crowd_batch(&units, &field, &map, &overrides, &cfg);
    assert_eq!(run_a.len(), count);
    assert_eq!(run_a.len(), run_b.len());

    for (a, b) in run_a.iter().zip(run_b.iter()) {
        assert_eq!(a.unit_id, b.unit_id);
        assert_eq!(a.desired_vel.x.to_bits(), b.desired_vel.x.to_bits());
        assert_eq!(a.desired_vel.y.to_bits(), b.desired_vel.y.to_bits());
        assert_eq!(a.next_pos.x.to_bits(), b.next_pos.x.to_bits());
        assert_eq!(a.next_pos.y.to_bits(), b.next_pos.y.to_bits());
        assert!(a.desired_vel.is_finite());
        assert!(a.next_pos.is_finite());
        assert!(map.is_passable(map.world_to_cell(a.next_pos)));
    }
}
