use super::*;
use crate::game_logic::pathfinding::{DestinationRules, PathQuery, Traversal};

/// hq-9za5p: findClosestPath walks to a valid neighbor when the goal is blocked.
#[test]
fn find_closest_path_walks_to_valid_cell_when_goal_impassable() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let goal = GridPos::new(12, 5);
    sys.grid.set_cell_type(goal, PathfindCellType::Impassable);
    let from = Vec3::new(20.0, 0.0, 50.0);
    let to = sys.grid.grid_to_world(
        goal,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path = sys
        .find_closest_path(
            from,
            to,
            Traversal::new(SURFACE_GROUND, false),
            true,
            0.2,
            PathQuery::new(super::super::super::standalone_path_fixture().read(), crate::game_logic::ObjectId(1), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        )
        .expect("closest path").coords();
    let end = *path.last().expect("end");
    let end_cell = sys.grid.world_to_grid(end);
    assert_ne!(end_cell, goal, "must not stand on the impassable click");
    assert!(
        sys.grid.cell_passable_for(end_cell, SURFACE_GROUND, false),
        "closest dest {end_cell:?} must be a valid destination"
    );
    let d = (end_cell.x - goal.x).abs() + (end_cell.y - goal.y).abs();
    assert!(d <= 2, "should hug the blocked cell, end={end_cell:?}");
}

/// hq-1g4ym: flee cell stays outside both repulsor radii.
#[test]
fn find_safe_path_stays_outside_both_repulsors() {
    let mut sys = PathfindingSystem::new(400.0, 400.0);
    let from = Vec3::new(100.0, 0.0, 100.0);
    let r1 = Vec3::new(100.0, 0.0, 100.0);
    let r2 = Vec3::new(160.0, 0.0, 100.0);
    let radius = 40.0;
    let path = sys
        .find_safe_path_from(
            r1,
            r2,
            radius,
            Traversal::new(SURFACE_GROUND, false),
            true,
            PathQuery::new(
                super::super::super::standalone_path_fixture().read(),
                crate::game_logic::ObjectId(1),
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            ),
        )
        .expect("safe path")
        .coords();
    let end = *path.last().expect("end");
    let d1 = (end.x - r1.x).hypot(end.z - r1.z);
    let d2 = (end.x - r2.x).hypot(end.z - r2.z);
    assert!(
        d1.min(d2) > radius * 0.9,
        "end {end:?} must leave both radii d1={d1} d2={d2}"
    );
}

/// hq-2ugs5: checkPathCost straight line passes the 1.4*(dx+dy) gate.
#[test]
fn check_path_cost_straight_line_passes_group_gate() {
    let g = open_grid(32, 32);
    let from = Vec3::new(20.0, 0.0, 20.0);
    let to = Vec3::new(80.0, 0.0, 20.0);
    let cost = g.check_path_cost(SURFACE_GROUND, false, from, to);
    let dx = (to.x - from.x).abs();
    let dz = (to.z - from.z).abs();
    assert!(
        cost <= 1.4 * (dx + dz) + 1.0,
        "straight cost {cost} should pass 1.4*(dx+dz)={}",
        1.4 * (dx + dz)
    );
    let bad = g.check_path_cost(SURFACE_GROUND, false, Vec3::new(-100.0, 0.0, -100.0), to);
    assert!(bad >= 0x7fff_0000u32 as f32 * 0.5);
}

/// cnc-hr4z / AIPathfind.cpp:8573-8589: every valid neighbor burns the
/// checkPathCost cell budget, even the already-visited cell behind the head.
#[test]
fn check_path_cost_budget_counts_reexamined_neighbors() {
    let mut g = open_grid(300, 3);
    for x in 0..300 {
        g.set_cell_type(GridPos::new(x, 0), PathfindCellType::Impassable);
        g.set_cell_type(GridPos::new(x, 2), PathfindCellType::Impassable);
    }
    let ground = PathfindingGround::Flat(0.0);
    let from = g.grid_to_world(GridPos::new(1, 1), &ground);
    let near = g.grid_to_world(GridPos::new(200, 1), &ground);
    let far = g.grid_to_world(GridPos::new(280, 1), &ground);

    assert!(
        g.check_path_cost(SURFACE_GROUND, false, from, near) < 0x7fff_0000u32 as f32,
        "the nearer corridor goal is inside the 500-neighbor budget"
    );
    assert_eq!(
        g.check_path_cost(SURFACE_GROUND, false, from, far),
        0x7fff_0000u32 as f32,
        "two valid neighbors per corridor cell exhaust the budget before x=280"
    );
}

/// hq-2ugs5: groupDest cost gate rejects a long detour around a wall.
#[test]
fn adjust_destination_for_group_rejects_long_detour() {
    let mut g = open_grid(24, 24);
    // Wall between group click (4,10) and offset dest (16,10).
    for y in 0..24 {
        g.set_cell_type(GridPos::new(10, y), PathfindCellType::Impassable);
    }
    // Leave a far gap at the top so a path exists but is expensive.
    g.set_cell_type(GridPos::new(10, 22), PathfindCellType::Clear);
    let dest = GridPos::new(16, 10);
    let group = GridPos::new(4, 10);
    let snapped = g.adjust_destination_for_group(
        dest,
        group,
        DestinationRules { surfaces: SURFACE_GROUND, is_crusher: false, seeker_player: None, crusher_level: 0 },
        PathfindLayerEnum::Ground,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    if let Some(cell) = snapped {
        let cost = g.check_path_cost(
            SURFACE_GROUND,
            false,
            g.grid_to_world(
                group,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            ),
            g.grid_to_world(
                cell,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            ),
        );
        let w = g.grid_to_world(
            cell,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let gw = g.grid_to_world(
            group,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let dx = (gw.x - w.x).abs();
        let dz = (gw.z - w.z).abs();
        assert!(
            cost <= 1.4 * (dx + dz) + 1.0 || cell != dest,
            "group adjust must reject the far-side dest or pick a cheap cell, got {cell:?} cost={cost}"
        );
    }
}

/// hq-f4q2o: attack A* walks around a partial wall instead of through it.
#[test]
fn find_attack_path_goes_around_partial_wall() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    for y in 0..12 {
        sys.grid
            .set_cell_type(GridPos::new(10, y), PathfindCellType::Impassable);
    }
    let objects = HostObjectStore::new();
    let from = Vec3::new(20.0, 0.0, 50.0);
    let victim = Vec3::new(150.0, 0.0, 50.0);
    if let Some(p) = sys.find_attack_firing_position(
        from,
        victim,
        80.0,
        PathQuery::new(objects.read(), None, &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        false,
    ) {
        let crosses = p.coords().windows(2).any(|w| {
            let a = sys.grid.world_to_grid(w[0]);
            let b = sys.grid.world_to_grid(w[1]);
            sys.grid.cell_type(a) == PathfindCellType::Impassable
                || sys.grid.cell_type(b) == PathfindCellType::Impassable
        });
        assert!(
            !crosses,
            "attack A* must not step on Impassable, path={p:?}"
        );
        let end = *p.last().unwrap();
        let dist = (end.x - victim.x).hypot(end.z - victim.z);
        assert!(
            dist <= 80.0 + 15.0,
            "firing cell should be in/near range, end={end:?} dist={dist}"
        );
    }
}

/// Original checkForMovement rejects a fixed ally, but allows a crushable
/// fixed enemy when the receiving mover can crush it.
#[test]
fn seed_line_checks_fixed_occupants_against_the_receiving_mover() {
    use crate::game_logic::pathfinding::movement_footprint::MovementFootprint;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(24, 24);
    let mut masks = [0u16; 16];
    masks[0] = (1 << 0) | (1 << 1);
    g.set_player_ally_masks(masks);
    let mut objects = HostObjectStore::new();
    let mut mover_template = ThingTemplate::new("Mover");
    mover_template.add_kind_of(KindOf::Vehicle);
    let mut mover = Object::new(mover_template, ObjectId(1), Team::USA);
    mover.owner_player_id = Some(0);
    mover.motion.collision.crusher_level = 2;
    objects.admit(mover.id, mover);
    for (id, player, team, cell) in [
        (2, 1, Team::China, GridPos::new(8, 8)),
        (3, 2, Team::GLA, GridPos::new(10, 8)),
    ] {
        let mut template = ThingTemplate::new("Occupant");
        template.add_kind_of(KindOf::Vehicle);
        let mut occupant = Object::new(template, ObjectId(id), team);
        let position = g.grid_to_world(cell, &PathfindingGround::Flat(0.0));
        occupant.set_position(position);
        occupant.owner_player_id = Some(player);
        occupant.motion.collision.crushable_level = 1;
        objects.admit(occupant.id, occupant);
        let footprint = g.path_position_footprint(objects.lookup(&ObjectId(id)).unwrap());
        g.update_path_position_cell(&footprint, (-1, -1), position);
        g.update_ground_goal_cell(id, 2.0, false, (-1, -1), position);
    }
    g.update_dynamic_obstacles(objects.read(), &PathfindingGround::Flat(0.0));
    g.bind_query_occupants(objects.read(), Some(ObjectId(1)));
    let footprint = MovementFootprint {
        mover: ObjectId(1),
        start: GridPos::new(4, 4),
        radius: 0,
        center_in_cell: true,
        is_infantry: false,
    };
    assert!(!footprint.line_seed_clear(&g, GridPos::new(8, 8), PathfindLayerEnum::Ground));
    assert!(footprint.line_seed_clear(&g, GridPos::new(10, 8), PathfindLayerEnum::Ground));
    assert!(footprint.line_seed_clear(&g, GridPos::new(4, 4), PathfindLayerEnum::Ground));

    let wide = MovementFootprint { radius: 2, ..footprint };
    let middle = GridPos::new(8, 8);
    assert_eq!(
        wide.cost_and_ally_block(&g, middle, PathfindLayerEnum::Ground),
        Some((3 * COST_DIAGONAL as i32, true)),
    );
    assert_eq!(
        wide.cost_and_ally_block(&g, GridPos::new(1, 8), PathfindLayerEnum::Ground),
        None,
    );
    g.query_ignore_unit_id = 2;
    assert_eq!(
        wide.cost_and_ally_block(&g, middle, PathfindLayerEnum::Ground),
        Some((0, false)),
    );
}

#[test]
fn final_position_stamps_only_after_the_path_is_cleared() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(24, 24);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    sphere(&mut tmpl, 5.0);
    let mut inf = Object::new(tmpl, ObjectId(7), Team::USA);
    let stand = g.grid_to_world(
        GridPos::new(4, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path_end = g.grid_to_world(
        GridPos::new(12, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let planted = g.grid_to_world(
        GridPos::new(18, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    inf.set_position(stand);
    inf.owner_player_id = Some(0);
    inf.display.selection_radius = 5.0;
    inf.movement.path = PathRoute::from_coords(vec![stand, path_end]);
    inf.movement.path_cursor = inf.movement.path.cursor_at_ordinal(1);
    inf.motion.navigation.final_position = FinalPosition::new(planted, true);
    let old_goal = g.update_ground_goal_cell(inf.id.0, inf.geometry_info().bounding_circle_radius(), false, (-1, -1), path_end);
    objects.admit(inf.id, inf);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path_cell = g.cell_for_unit_position(path_end, true);
    let final_cell = g.cell_for_unit_position(planted, true);
    assert_eq!(
        g.occupancy_bits(path_cell, PathfindLayerEnum::Ground)
            .goal_unit,
        7,
        "a live path stamps the path node"
    );
    assert_eq!(
        g.occupancy_bits(final_cell, PathfindLayerEnum::Ground)
            .goal_unit,
        0
    );
    objects.get_mut(&ObjectId(7)).unwrap().movement.clear_path();
    let actor = objects.get(&ObjectId(7)).unwrap();
    g.update_ground_goal_cell(
        actor.id.0,
        actor.geometry_info().bounding_circle_radius(),
        false,
        old_goal,
        actor.motion.navigation.final_position.target(),
    );
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(
        g.occupancy_bits(final_cell, PathfindLayerEnum::Ground)
            .goal_unit,
        7,
        "an empty path stamps the snapped final cell"
    );
    assert_eq!(
        g.occupancy_bits(path_cell, PathfindLayerEnum::Ground)
            .goal_unit,
        0
    );
}

#[test]
fn aircraft_final_cell_stamps_only_after_the_path_is_cleared() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(24, 24);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Raptor");
    tmpl.add_kind_of(KindOf::Aircraft);
    sphere(&mut tmpl, 5.0);
    let mut jet = Object::new(tmpl, ObjectId(8), Team::USA);
    let stand = g.grid_to_world(
        GridPos::new(4, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path_end = g.grid_to_world(
        GridPos::new(12, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let planted = g.grid_to_world(
        GridPos::new(18, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    jet.set_position(stand);
    jet.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    jet.motion.locomotor.cur_locomotor_name = Some("TestWingLocomotor".into());
    jet.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    jet.display.selection_radius = 5.0;
    jet.movement.path = PathRoute::from_coords(vec![stand, path_end]);
    jet.motion.navigation.final_position = FinalPosition::new(planted, true);
    let old_goal = g.update_aircraft_goal_cell(jet.id.0, jet.geometry_info().bounding_circle_radius(), (-1, -1), 0, path_end, true);
    objects.admit(jet.id, jet);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path_cell = g.cell_for_unit_position(path_end, true);
    let final_cell = g.cell_for_unit_position(planted, true);
    assert_eq!(g.goal_aircraft(path_cell), 8);
    assert_eq!(g.goal_aircraft(final_cell), 0);
    objects.get_mut(&ObjectId(8)).unwrap().movement.clear_path();
    let actor = objects.get(&ObjectId(8)).unwrap();
    g.update_aircraft_goal_cell(
        actor.id.0,
        actor.geometry_info().bounding_circle_radius(),
        old_goal,
        0,
        actor.motion.navigation.final_position.target(),
        true,
    );
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(g.goal_aircraft(final_cell), 8);
    assert_eq!(g.goal_aircraft(path_cell), 0);
}

#[test]
fn obstacle_start_quick_path_preserves_surface_combiner_zone_identity() {
    for (barrier, surface) in [
        (PathfindCellType::Water, SURFACE_WATER),
        (PathfindCellType::Cliff, SURFACE_CLIFF),
        (PathfindCellType::Rubble, SURFACE_RUBBLE),
    ] {
        let mut grid = open_grid(8, 5);
        let start = GridPos::new(1, 2);
        grid.set_cell_type(start, PathfindCellType::Obstacle);
        for y in 0..5 {
            grid.set_cell_type(GridPos::new(3, y), barrier);
        }
        grid.rebuild_path_zones();
        let from = grid.grid_to_world(
            start,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let nearby = grid.grid_to_world(
            GridPos::new(2, 2),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        let beyond = grid.grid_to_world(
            GridPos::new(6, 2),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        assert!(
            grid.quick_path_exists_for(from, nearby, SURFACE_GROUND),
            "factory obstacle maps into adjacent clear terrain"
        );
        assert!(
            !grid.quick_path_exists_for(from, beyond, SURFACE_GROUND),
            "{barrier:?} still divides ground locomotion"
        );
        assert!(
            grid.quick_path_exists_for(from, beyond, SURFACE_GROUND | surface),
            "{barrier:?} must use the original surface combiner after terrain mapping"
        );
        assert!(
            !grid.quick_path_exists_for(beyond, from, SURFACE_GROUND | surface),
            "blocked building destination remains inadmissible"
        );
    }
}

#[test]
fn obstacle_start_terrain_mapping_never_bridges_an_impassable_wall() {
    let mut grid = open_grid(8, 5);
    grid.set_cell_type(GridPos::new(1, 2), PathfindCellType::Obstacle);
    for y in 0..5 {
        grid.set_cell_type(GridPos::new(3, y), PathfindCellType::Impassable);
    }
    grid.rebuild_path_zones();
    let from = grid.grid_to_world(
        GridPos::new(1, 2),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = grid.grid_to_world(
        GridPos::new(6, 2),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(!grid.quick_path_exists_for(from, to, SURFACE_GROUND | SURFACE_WATER));
    assert!(!grid.quick_path_exists_for(from, to, SURFACE_GROUND | SURFACE_CLIFF));
    assert!(!grid.quick_path_exists_for(from, to, SURFACE_GROUND | SURFACE_RUBBLE));
}
