use super::*;
use crate::game_logic::pathfinding::{PathQuery, Traversal};

#[test]
fn sync_crate_astar_updates_ground_in_place_and_resets_after_direct_bridge_clear() {
    let mut sys = PathfindingSystem::new(160.0, 160.0);
    let obs = GridPos::new(5, 5);
    sys.grid
        .set_cell_obstacle_owned(obs, true, true, 42, None, None);
    sys.sync_crate_astar();

    let coord = GridCoord::new(obs.x, obs.y);
    let probe_zone = GridCoord::new(0, 0);
    {
        let finder = &mut sys.crate_astar.as_mut().expect("synced").finder;
        assert_eq!(
            finder.get_cell_type(coord),
            Some(PathfindCellType::Obstacle)
        );
        assert_eq!(finder.get_cell_obstacle_id(coord), Some(42));
        assert!(finder.is_obstacle_fence(coord));
        assert!(finder.is_obstacle_transparent(coord));
        finder.set_zone_passable(probe_zone, false);
        assert!(!finder.is_zone_passable(probe_zone));
    }

    // Spurious terrain_gen bump with no cell changes syncs in place (no reset).
    sys.grid.terrain_gen = sys.grid.terrain_gen.wrapping_add(1);
    sys.sync_crate_astar();
    assert!(
        !sys.crate_astar
            .as_ref()
            .expect("synced")
            .finder
            .is_zone_passable(probe_zone)
    );

    // Transition Obstacle -> Water clears stale obstacle metadata in place.
    sys.grid.set_cell_type(obs, PathfindCellType::Water);
    sys.sync_crate_astar();
    let finder = &sys.crate_astar.as_ref().expect("synced").finder;
    assert_eq!(finder.get_cell_type(coord), Some(PathfindCellType::Water));
    assert_eq!(finder.get_cell_obstacle_id(coord), None);
    assert!(!finder.is_obstacle_fence(coord));
    assert!(!finder.is_obstacle_transparent(coord));
    assert!(!finder.is_zone_passable(probe_zone));

    // Transition Water -> Clear stays in place.
    sys.grid.set_cell_type(obs, PathfindCellType::Clear);
    sys.sync_crate_astar();
    let finder = &sys.crate_astar.as_ref().expect("synced").finder;
    assert_eq!(finder.get_cell_type(coord), Some(PathfindCellType::Clear));
    assert!(!finder.is_zone_passable(probe_zone));

    // Direct bridge clear on `grid` must trigger a clean reset without stale connect layers.
    let mut deck = HostBridgeLayer {
        id: 2,
        from_left: Vec3::new(30.0, 20.0, 30.0),
        from_right: Vec3::new(50.0, 20.0, 30.0),
        to_left: Vec3::new(30.0, 20.0, 70.0),
        to_right: Vec3::new(50.0, 20.0, 70.0),
        cells: HashMap::new(),
        destroyed: false,
        object_id: 0,
        ground_connect_cells: vec![(3, 3)],
    };
    deck.cells.insert(
        (3, 3),
        (PathfindCellType::Clear, PathfindLayerEnum::Ground as u8),
    );
    sys.grid.bridge_layers.push(deck);
    let connect_idx = sys.grid.bit_index(GridPos::new(3, 3)).expect("valid");
    sys.grid.ground_connect[connect_idx] = 2;
    sys.grid.terrain_gen = sys.grid.terrain_gen.wrapping_add(1);
    sys.sync_crate_astar();
    assert_eq!(
        sys.crate_astar
            .as_ref()
            .expect("synced")
            .finder
            .get_cell_connect_layer(GridCoord::new(3, 3)),
        Some(PathfindLayerEnum::Top)
    );

    // Moving only the far-left corner preserves the former cache fingerprint,
    // but the midpoint of the far entrance still has to move on this revision.
    let old_jump = sys.crate_astar.as_ref().unwrap().bridge_jumps[0];
    sys.grid.bridge_layers[0].to_left.x += 40.;
    sys.grid.terrain_gen = sys.grid.terrain_gen.wrapping_add(1);
    sys.sync_crate_astar();
    let new_jump = sys.crate_astar.as_ref().unwrap().bridge_jumps[0];
    assert_eq!(new_jump.0, old_jump.0);
    assert_eq!(new_jump.1.x, old_jump.1.x + 2);

    sys.grid.bridge_layers.clear();
    sys.grid.ground_connect[connect_idx] = 0;
    sys.grid.terrain_gen = sys.grid.terrain_gen.wrapping_add(1);
    sys.sync_crate_astar();
    assert!(sys.crate_astar.as_ref().unwrap().bridge_jumps.is_empty());
    let finder = &sys.crate_astar.as_ref().expect("synced").finder;
    assert_eq!(
        finder.get_cell_connect_layer(GridCoord::new(3, 3)),
        Some(PathfindLayerEnum::Invalid)
    );
    assert!(finder.is_zone_passable(probe_zone));
}

#[test]
fn collapse_spill_preserves_the_next_house_and_the_river() {
    let mut grid = PathfindingGrid::new(150., 150., 10.);
    let house = GridPos::new(4, 5);
    let river = GridPos::new(6, 5);
    let road = GridPos::new(5, 5);
    grid.set_cell_obstacle_owned(house, false, false, 48, None, None);
    grid.set_cell_type(river, PathfindCellType::Water);
    grid.stamp_rubble_footprint(road, 2);
    assert_eq!(grid.cell_type(road), PathfindCellType::Rubble);
    assert_eq!(grid.cell_type(river), PathfindCellType::Water);
    assert_eq!(grid.obstacle_owner(house).unwrap().0, 48);
}

#[test]
fn hazard_field_bends_a_route_without_blocking_the_goal_or_bridge() {
    use generals_sim::environment::landscape::{Deposit, Ground};
    let mut sys = PathfindingSystem::new(200., 200.);
    sys.set_pathfind_cells_per_frame(10000);
    let objects = HostObjectStore::new();
    let start = Vec3::new(15., 0., 75.);
    let goal = Vec3::new(145., 0., 75.);
    let mut field = Ground::default();
    field.deposit(glam::Vec2::splat(72.), Deposit::Heat, 4.);
    sys.grid.observe_landscape(&field);
    let p = sys.grid.world_to_grid(Vec3::new(75., 0., 75.));
    assert!(sys.grid.hazard_cost(p, PathfindLayerEnum::Ground, false) > 0);
    assert_eq!(
        sys.grid.hazard_cost(p, PathfindLayerEnum::Bridge1, false),
        0
    );
    let mut find = |end| {
        sys.find_path_ex_surfaces(
            start,
            end,
            PathQuery::new(objects.read(), None, &PathfindingGround::Flat(0.)),
            false,
            Traversal::new(SURFACE_GROUND, false),
        )
        .unwrap()
    };
    let route = find(goal);
    assert!(route.iter().any(|p| (p.z - 75.).abs() > 9.), "{route:?}");
    let target = Vec3::new(75., 0., 75.);
    assert!(find(target).last().unwrap().distance(target) < 8.);
}

#[test]
fn clear_ground_line_bypass_returns_route_and_charges_two_cells() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let objects = HostObjectStore::new();
    sys.set_pathfind_cells_per_frame(1000);
    let route = sys
        .find_path_ex_surfaces(
            Vec3::new(15.0, 0.0, 15.0),
            Vec3::new(125.0, 0.0, 65.0),
            PathQuery::new(objects.read(), None, &PathfindingGround::Flat(0.0)),
            false,
            Traversal::new(SURFACE_GROUND, false),
        )
        .expect("open ground route");
    assert!(route.len() >= 2);
    assert!(!route.blocked_by_ally);
    assert_eq!(sys.cumulative_cells_allocated(), 2);
}

#[test]
fn unlayered_occupied_goal_rejects_early_without_charging_astar() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut mover_t = ThingTemplate::new("FastMover");
    mover_t.add_kind_of(KindOf::Vehicle);
    let mut mover = Object::new(mover_t, ObjectId(1), Team::USA);
    mover.set_position(Vec3::new(15.0, 0.0, 15.0));
    mover.owner_player_id = Some(0);
    mover.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;

    let mut enemy_t = ThingTemplate::new("BlockingEnemy");
    enemy_t.add_kind_of(KindOf::Vehicle);
    let mut enemy = Object::new(enemy_t, ObjectId(2), Team::GLA);
    let goal_pos = Vec3::new(85.0, 0.0, 15.0);
    enemy.set_position(goal_pos);
    enemy.owner_player_id = Some(1);
    enemy.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;

    let mut objects = HostObjectStore::new();
    objects.admit(mover.id, mover);
    objects.admit(enemy.id, enemy);

    let enemy_fp = sys
        .grid
        .path_position_footprint(objects.read().lookup(&ObjectId(2)).unwrap());
    sys.grid
        .update_path_position_cell(&enemy_fp, (-1, -1), goal_pos);
    sys.grid.update_path_goal_cell(PathGoalUpdate {
        unit_id: 2,
        radius: 0.0,
        old_cell: (-1, -1),
        old_layer: PathfindLayerEnum::Ground as u8,
        new_layer: PathfindLayerEnum::Ground as u8,
        new_on_ground: true,
        goal: goal_pos,
    });

    sys.set_adjust_goal(false);
    let route = sys.find_path_ex_surfaces(
        Vec3::new(15.0, 0.0, 15.0),
        goal_pos,
        PathQuery::new(objects.read(), Some(ObjectId(1)), &PathfindingGround::Flat(0.0)),
        false,
        Traversal::new(SURFACE_GROUND, false),
    );
    assert!(route.is_none());
    assert_eq!(sys.cumulative_cells_allocated(), 0);
}

#[test]
fn footprint_sample_cache_roundtrips_encoded_costs_and_flags() {
    let mut sys = PathfindingSystem::new(160.0, 160.0);
    let mut mover_t = ThingTemplate::new("CacheMover");
    mover_t.add_kind_of(KindOf::Vehicle);
    let mover = Object::new(mover_t, ObjectId(1), Team::USA);
    let mut ally_t = ThingTemplate::new("CacheAlly");
    ally_t.add_kind_of(KindOf::Vehicle);
    let ally = Object::new(ally_t, ObjectId(2), Team::USA);
    let mut enemy_t = ThingTemplate::new("CacheEnemy");
    enemy_t.add_kind_of(KindOf::Vehicle);
    let enemy = Object::new(enemy_t, ObjectId(3), Team::GLA);
    let mut objects = HostObjectStore::new();
    objects.admit(mover.id, mover);
    objects.admit(ally.id, ally);
    objects.admit(enemy.id, enemy);

    let ally_pos = Vec3::new(45.0, 0.0, 45.0);
    let ally_fp = sys
        .grid
        .path_position_footprint(objects.read().lookup(&ObjectId(2)).unwrap());
    sys.grid
        .update_path_position_cell(&ally_fp, (-1, -1), ally_pos);
    sys.grid.update_path_goal_cell(PathGoalUpdate {
        unit_id: 2,
        radius: 0.0,
        old_cell: (-1, -1),
        old_layer: PathfindLayerEnum::Ground as u8,
        new_layer: PathfindLayerEnum::Ground as u8,
        new_on_ground: true,
        goal: ally_pos,
    });
    let enemy_pos = Vec3::new(65.0, 0.0, 45.0);
    let enemy_fp = sys
        .grid
        .path_position_footprint(objects.read().lookup(&ObjectId(3)).unwrap());
    sys.grid
        .update_path_position_cell(&enemy_fp, (-1, -1), enemy_pos);
    sys.grid.update_path_goal_cell(PathGoalUpdate {
        unit_id: 3,
        radius: 0.0,
        old_cell: (-1, -1),
        old_layer: PathfindLayerEnum::Ground as u8,
        new_layer: PathfindLayerEnum::Ground as u8,
        new_on_ground: true,
        goal: enemy_pos,
    });
    sys.grid
        .bind_query_occupants(objects.read(), Some(ObjectId(1)));

    let fp = MovementFootprint {
        mover: ObjectId(1),
        start: GridPos::new(1, 1),
        radius: 0,
        center_in_cell: true,
        is_infantry: false,
    };
    let cache = FootprintSampleCache::new();
    let ally_c = GridCoord::new(4, 4);
    assert_eq!(
        cache.sample(Some(&fp), &sys.grid, ally_c, PathfindLayerEnum::Ground),
        Some((3 * COST_DIAGONAL as i32, true, false))
    );
    assert_eq!(
        cache.sample(Some(&fp), &sys.grid, ally_c, PathfindLayerEnum::Ground),
        Some((3 * COST_DIAGONAL as i32, true, false))
    );
    let enemy_c = GridCoord::new(6, 4);
    assert_eq!(
        cache.sample(Some(&fp), &sys.grid, enemy_c, PathfindLayerEnum::Ground),
        Some((0, false, true))
    );
    assert_eq!(
        cache.sample(Some(&fp), &sys.grid, enemy_c, PathfindLayerEnum::Ground),
        Some((0, false, true))
    );
    let clear_c = GridCoord::new(2, 2);
    assert_eq!(
        cache.sample(Some(&fp), &sys.grid, clear_c, PathfindLayerEnum::Ground),
        Some((0, false, false))
    );
    assert_eq!(
        cache.sample(
            Some(&fp),
            &sys.grid,
            GridCoord::new(40_000, 0),
            PathfindLayerEnum::Ground
        ),
        Some((0, false, true))
    );
}
