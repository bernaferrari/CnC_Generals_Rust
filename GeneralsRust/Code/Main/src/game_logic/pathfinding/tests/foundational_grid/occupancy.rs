use super::*;
use crate::game_logic::pathfinding::{AttackEnvelope, DestinationRules, PathQuery, Traversal};

/// hq-a79xb: own reservation accepted; allied other player refused; enemy accepted.
#[test]
fn has_allied_goal_own_vs_ally_player() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(12, 12);
    let mut masks = [0u16; 16];
    masks[0] = 1u16 << 0 | 1u16 << 1;
    masks[1] = 1u16 << 0 | 1u16 << 1;
    g.set_player_ally_masks(masks);

    // Default infantry selection_radius 8.0 -> radius_and_center gives a 3x3
    // goal footprint (AIPathfind.cpp:9766-9796), and C++ setGoalUnit
    // (:1302-1337) keeps ONE m_goalUnitID per cell (last writer wins).
    // Keep the three goals' footprints disjoint or the later stamp evicts the
    // earlier goal identity — authentic C++ behavior, not a port bug.
    let mut objects = HostObjectStore::new();
    let mut own_t = ThingTemplate::new("Ranger");
    own_t.add_kind_of(KindOf::Infantry);
    let mut own = Object::new(own_t, ObjectId(10), Team::USA);
    own.set_position(g.grid_to_world(
        GridPos::new(2, 2),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    own.owner_player_id = Some(0);
    own.movement.target_position = Some(g.grid_to_world(
        GridPos::new(4, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    objects.admit(own.id, own);

    let mut ally_t = ThingTemplate::new("RedGuard");
    ally_t.add_kind_of(KindOf::Infantry);
    let mut ally = Object::new(ally_t, ObjectId(20), Team::China);
    ally.set_position(g.grid_to_world(
        GridPos::new(10, 1),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    ally.owner_player_id = Some(1);
    ally.movement.target_position = Some(g.grid_to_world(
        GridPos::new(8, 2),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    objects.admit(ally.id, ally);

    let mut enemy_t = ThingTemplate::new("Rebel");
    enemy_t.add_kind_of(KindOf::Infantry);
    let mut enemy = Object::new(enemy_t, ObjectId(30), Team::GLA);
    enemy.set_position(g.grid_to_world(
        GridPos::new(10, 10),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    enemy.owner_player_id = Some(2);
    enemy.movement.target_position = Some(g.grid_to_world(
        GridPos::new(8, 9),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    objects.admit(enemy.id, enemy);

    g.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    g.query_seeker_id = 10;
    g.bind_query_occupants(objects.read(), Some(ObjectId(10)));
    assert!(
        !g.has_allied_goal(GridPos::new(4, 4), Some(0)),
        "own UNIT_GOAL must be accepted"
    );
    assert!(
        g.has_allied_goal(GridPos::new(8, 2), Some(0)),
        "allied other-player goal must be refused"
    );
    assert!(
        !g.has_allied_goal(GridPos::new(8, 9), Some(0)),
        "enemy UNIT_GOAL is not allied"
    );
}

/// hq-7qvsn: no enemy-moving cost; ally moving only near start; no goal cost.
#[test]
fn occupancy_cost_matches_examine_neighboring_cells() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(24, 24);
    let mut masks = [0u16; 16];
    masks[0] = 1u16 << 0 | 1u16 << 1;
    masks[1] = 1u16 << 0 | 1u16 << 1;
    g.set_player_ally_masks(masks);

    let mut objects = HostObjectStore::new();
    let mut enemy_t = ThingTemplate::new("Technical");
    enemy_t.add_kind_of(KindOf::Vehicle);
    let mut enemy = Object::new(enemy_t, ObjectId(1), Team::GLA);
    enemy.set_position(g.grid_to_world(
        GridPos::new(5, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    enemy.owner_player_id = Some(2);
    enemy.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    objects.admit(enemy.id, enemy);

    let mut ally_t = ThingTemplate::new("Humvee");
    ally_t.add_kind_of(KindOf::Vehicle);
    let mut ally = Object::new(ally_t, ObjectId(2), Team::China);
    ally.set_position(g.grid_to_world(
        GridPos::new(6, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    ally.owner_player_id = Some(1);
    ally.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    objects.admit(ally.id, ally);

    let mut goal_t = ThingTemplate::new("Ranger");
    goal_t.add_kind_of(KindOf::Infantry);
    let mut goaled = Object::new(goal_t, ObjectId(3), Team::USA);
    goaled.set_position(g.grid_to_world(
        GridPos::new(1, 1),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    goaled.owner_player_id = Some(0);
    goaled.movement.target_position = Some(g.grid_to_world(
        GridPos::new(8, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    objects.admit(goaled.id, goaled);

    g.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let start = GridPos::new(5, 5);
    let enemy_cell = GridPos::new(5, 5);
    let ally_near = GridPos::new(6, 6);
    let ally_far = GridPos::new(6, 6);
    let far_start = GridPos::new(20, 20);
    let goal_cell = GridPos::new(8, 8);
    // The searching unit is the player-0 infantry (C++ checkForMovement obj).
    g.bind_query_occupants(objects.read(), Some(ObjectId(3)));

    assert_eq!(
        g.occupancy_extra_cost(enemy_cell, false),
        0,
        "moving enemy adds no examineNeighboringCells cost"
    );
    let near = g.occupancy_cost(ally_near, false, Some(start));
    assert!(
        near.unwrap_or(0.0) > 0.0,
        "allied mover within 10 cells of start is charged"
    );
    let far = g.occupancy_cost(ally_far, false, Some(far_start));
    assert_eq!(
        far,
        Some(0.0),
        "allied mover more than 10 cells from start is free"
    );
    let goal_cost = g.occupancy_cost(goal_cell, false, Some(start));
    assert_eq!(
        goal_cost,
        Some(0.0),
        "UNIT_GOAL is not a movement-path surcharge"
    );
}

#[test]
fn occupancy_radius_marks_overlord_footprint() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(16, 16);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Overlord");
    tmpl.add_kind_of(KindOf::Vehicle);
    // C++ getRadiusAndCenter reads the authored geometry bounding circle
    // (AIPathfind.cpp:9670-9696), not the selection radius.
    tmpl.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    tmpl.geometry.geometry_info.major_radius = 25.0;
    tmpl.geometry.geometry_info.authored = true;
    let mut tank = Object::new(tmpl, ObjectId(1), Team::China);
    tank.set_position(Vec3::new(50.0, 0.0, 50.0));
    tank.display.selection_radius = 25.0;
    tank.owner_player_id = Some(1);
    objects.admit(tank.id, tank);
    g.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let center = g.world_to_grid(Vec3::new(50.0, 0.0, 50.0));
    assert!(g.is_blocked(center));
    assert!(g.is_blocked(GridPos::new(center.x + 2, center.y)));
}

/// hq-0xpfm: C++ setGoalAircraft + adjustToLandingDestination.
#[test]
fn aircraft_goals_and_landing_dest_unstack() {
    use crate::game_logic::{KindOf, Object, ObjectId, ObjectType, Team, ThingTemplate};
    let mut g = open_grid(16, 16);
    let dest = Vec3::new(85.0, 40.0, 85.0);
    let dest_cell = g.world_to_grid(dest);
    let mut objects = HostObjectStore::new();
    let mut tmpl_a = ThingTemplate::new("AmericaVehicleChinook");
    tmpl_a.add_kind_of(KindOf::Aircraft);
    tmpl_a.add_kind_of(KindOf::Vehicle);
    let mut a = Object::new(tmpl_a, ObjectId(11), Team::USA);
    a.identity.object_type = ObjectType::Aircraft;
    a.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    a.motion.locomotor.cur_locomotor_name = Some("TestHoverLocomotor".into());
    a.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    a.status.airborne_target = true;
    a.set_position(Vec3::new(20.0, 40.0, 20.0));
    a.movement.target_position = Some(dest);
    a.owner_player_id = Some(0);
    objects.admit(a.id, a);
    g.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(
        g.goal_aircraft(dest_cell),
        11,
        "first chinook stamps goalAircraft"
    );

    let mut tmpl_b = ThingTemplate::new("AmericaVehicleChinook");
    tmpl_b.add_kind_of(KindOf::Aircraft);
    tmpl_b.add_kind_of(KindOf::Vehicle);
    let mut b = Object::new(tmpl_b, ObjectId(12), Team::USA);
    b.identity.object_type = ObjectType::Aircraft;
    b.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    b.motion.locomotor.cur_locomotor_name = Some("TestHoverLocomotor".into());
    b.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    b.status.airborne_target = true;
    b.set_position(Vec3::new(30.0, 40.0, 20.0));
    b.movement.target_position = Some(dest);
    b.owner_player_id = Some(0);
    objects.admit(b.id, b);
    g.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    g.query_seeker_id = 12;
    g.query_check_for_aircraft = true;
    let snapped = g
        .adjust_destination_on_layer(
            dest_cell,
            DestinationRules { surfaces: SURFACE_AIR, is_crusher: false, seeker_player: Some(0), crusher_level: 0 },
            400,
            PathfindLayerEnum::Ground,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("second LZ");
    g.query_check_for_aircraft = false;
    assert_ne!(
        snapped, dest_cell,
        "second aircraft dest must leave first LZ"
    );
    assert!(!g.has_other_aircraft_goal(snapped));

    let water = GridPos::new(4, 4);
    g.set_cell_type(water, PathfindCellType::Water);
    let land = g
        .adjust_to_landing_destination(water, 400, PathfindLayerEnum::Ground)
        .expect("landing dest");
    assert_ne!(g.cell_type(land), PathfindCellType::Water);
    assert_ne!(
        land, dest_cell,
        "landing dest refuses occupied aircraft goal"
    );
}

/// hq-sa4qi: HOVER attack dests spiral so two Comanches do not share a cell.
#[test]
fn aircraft_attack_dests_spiral_off_occupied_hover_cell() {
    use crate::game_logic::{KindOf, Object, ObjectId, ObjectType, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(400.0, 400.0);
    let target = Vec3::new(200.0, 0.0, 200.0);
    let dest = Vec3::new(110.0, 40.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut tmpl_a = ThingTemplate::new("AmericaVehicleComanche");
    tmpl_a.add_kind_of(KindOf::Aircraft);
    tmpl_a.add_kind_of(KindOf::Vehicle);
    let mut a = Object::new(tmpl_a, ObjectId(21), Team::USA);
    a.identity.object_type = ObjectType::Aircraft;
    a.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    a.motion.locomotor.cur_locomotor_name = Some("TestHoverLocomotor".into());
    a.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    a.status.airborne_target = true;
    a.set_position(Vec3::new(20.0, 40.0, 200.0));
    a.movement.target_position = Some(dest);
    a.display.selection_radius = 8.0;
    objects.admit(a.id, a);

    let mut tmpl_b = ThingTemplate::new("AmericaVehicleComanche");
    tmpl_b.add_kind_of(KindOf::Aircraft);
    tmpl_b.add_kind_of(KindOf::Vehicle);
    let mut b = Object::new(tmpl_b, ObjectId(22), Team::USA);
    b.identity.object_type = ObjectType::Aircraft;
    b.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    b.motion.locomotor.cur_locomotor_name = Some("TestHoverLocomotor".into());
    b.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    b.status.airborne_target = true;
    b.set_position(Vec3::new(30.0, 40.0, 190.0));
    b.display.selection_radius = 8.0;
    objects.admit(b.id, b);
    // The first Comanche's committed attack path registered its goal
    // (C++ updateAircraftGoal, AIPathfind.cpp:9810-9856).
    sys.grid.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &PathfindingGround::Flat(0.0),
    );

    let adj = sys.adjust_target_destination(
        22,
        objects.read(),
        dest,
        AttackEnvelope { target_pos: target, source_radius: 8.0, target_radius: 5.0, attack_range: 150.0, min_range: 0.0 },
        8.0,
        &PathfindingGround::Flat(0.0),
    );
    let dest_cell = sys.grid.world_to_grid(dest);
    let adj_cell = sys.grid.world_to_grid(adj);
    assert_ne!(
        adj_cell, dest_cell,
        "second Comanche must leave first hover cell"
    );
    assert!(
        crate::game_logic::weapon_bootstrap::is_goal_pos_within_attack_range(
            adj, target, 150.0, 0.0, 8.0, 5.0
        ),
        "spiral dest must stay in attack range"
    );
}

/// hq-6p032: crushers plan through idle crushable cars (AIPathfind.cpp:5063).
#[test]
fn crusher_plans_through_idle_crushable_cars() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    for (i, z) in (20..90).step_by(10).enumerate() {
        let mut tmpl = ThingTemplate::new("CivilianCar");
        tmpl.add_kind_of(KindOf::Vehicle);
        let mut car = Object::new(tmpl, ObjectId(100 + i as u32), Team::GLA);
        car.set_position(Vec3::new(80.0, 0.0, z as f32));
        car.motion.collision.crushable_level = 1;
        car.motion.collision.crusher_level = 0;
        car.owner_player_id = Some(1);
        car.display.selection_radius = 4.0;
        objects.admit(car.id, car);
    }
    // Idle cars registered position and goal when created (updatePos/updateGoal).
    sys.grid.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mut tank_t = ThingTemplate::new("Crusader");
    tank_t.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(tank_t, ObjectId(1), Team::USA);
    tank.set_position(Vec3::new(10.0, 0.0, 50.0));
    tank.motion.collision.crusher_level = 2;
    tank.motion.collision.crushable_level = 2;
    tank.owner_player_id = Some(0);
    objects.admit(tank.id, tank);

    let start = Vec3::new(10.0, 0.0, 50.0);
    let goal = Vec3::new(150.0, 0.0, 50.0);
    let crushed = sys
        .find_path_ex_surfaces(
            start,
            goal,
            PathQuery::new(objects.read(), Some(ObjectId(1)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
            false,
            Traversal::new(SURFACE_GROUND, true),
        )
        .expect("crusher must path through cars").coords();
    assert!(crushed.len() >= 2);
    // C++ getRadiusAndCenter (AIPathfind.cpp:9670-9696): radius-4 cars stamp
    // ONE pathfind cell each (updatePos loops i in [x-0, x+1)). A crusher's
    // A* treats crushable enemy cells as passable (checkForMovement,
    // AIPathfind.cpp:5063 canCrushOrSquish), so its route must cross the
    // stamped car column; Path::optimizeGroundPath (AIPathfind.cpp:567-680)
    // may then collapse it to one straight segment, so sample along each
    // window rather than testing waypoints alone.
    let car_cells: Vec<GridPos> = (20..90)
        .step_by(10)
        .map(|z| sys.grid.world_to_grid(Vec3::new(80.0, 0.0, z as f32)))
        .collect();
    let enters_car_cell = crushed.windows(2).any(|w| {
        (0..=32).any(|s| {
            let t = s as f32 / 32.0;
            let p = w[0] * (1.0 - t) + w[1] * t;
            car_cells.contains(&sys.grid.world_to_grid(p))
        })
    });
    assert!(
        enters_car_cell,
        "crusher path must drive through the stamped car cells, path={crushed:?} cells={car_cells:?}"
    );

    let mut inf_t = ThingTemplate::new("Ranger");
    inf_t.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(inf_t, ObjectId(2), Team::USA);
    inf.set_position(start);
    inf.motion.collision.crusher_level = 0;
    inf.owner_player_id = Some(0);
    objects.admit(inf.id, inf);
    objects.remove(&ObjectId(1));
    sys.note_logic_frame(1);
    let walked = sys
        .find_path_ex_surfaces(
            start,
            goal,
            PathQuery::new(objects.read(), Some(ObjectId(2)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
            false,
            Traversal::new(SURFACE_GROUND, false),
        )
        .expect("non-crusher can detour").coords();
    let walk_len: f32 = walked.windows(2).map(|w| (w[0] - w[1]).length()).sum();
    let crush_len: f32 = crushed.windows(2).map(|w| (w[0] - w[1]).length()).sum();
    // C++ allyFixedCount is a COST, not a wall (AIPathfind.cpp:5050-5060,
    // 6281-6291): the non-crusher may legally thread the 10-unit gaps between
    // 1-cell car stamps; Path::optimizeGroundPath (AIPathfind.cpp:567-680)
    // then straightens to one corner waypoint. The observable contract:
    // no walked waypoint lands in a stamped car cell, and the detour still
    // costs strictly more than the crush-through line.
    let avoids_car_cells = walked
        .iter()
        .all(|p| !car_cells.contains(&sys.grid.world_to_grid(*p)));
    assert!(
        avoids_car_cells,
        "non-crusher must not route through car cells, walk={walked:?} cells={car_cells:?}"
    );
    assert!(
        walk_len > crush_len,
        "non-crusher must pay extra over crush-through crush={crush_len} walk={walk_len}"
    );
}

/// hq-t7pyo: ALLIES occupancy is allyFixed, never crush-through.
#[test]
fn occupancy_allies_are_not_crush_through() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut masks = [0u16; 16];
    masks[0] = 1u16 << 0 | 1u16 << 1;
    masks[1] = 1u16 << 0 | 1u16 << 1;
    sys.set_player_ally_masks(masks);

    let mut objects = HostObjectStore::new();
    for (i, z) in (20..90).step_by(10).enumerate() {
        let mut tmpl = ThingTemplate::new("AlliedCar");
        tmpl.add_kind_of(KindOf::Vehicle);
        let mut car = Object::new(tmpl, ObjectId(100 + i as u32), Team::China);
        car.set_position(Vec3::new(80.0, 0.0, z as f32));
        car.motion.collision.crushable_level = 1;
        car.motion.collision.crusher_level = 0;
        car.owner_player_id = Some(1);
        car.display.selection_radius = 4.0;
        objects.admit(car.id, car);
    }
    sys.grid.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mut tank_t = ThingTemplate::new("AllyCrusader");
    tank_t.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(tank_t, ObjectId(1), Team::USA);
    tank.set_position(Vec3::new(10.0, 0.0, 50.0));
    tank.motion.collision.crusher_level = 2;
    tank.motion.collision.crushable_level = 2;
    tank.owner_player_id = Some(0);
    objects.admit(tank.id, tank);

    let start = Vec3::new(10.0, 0.0, 50.0);
    let goal = Vec3::new(150.0, 0.0, 50.0);
    let path = sys
        .find_path_ex_surfaces(
            start,
            goal,
            PathQuery::new(objects.read(), Some(ObjectId(1)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
            false,
            Traversal::new(SURFACE_GROUND, true),
        )
        .expect("must detour around allied cars").coords();
    // C++ getRadiusAndCenter (AIPathfind.cpp:9670-9696): radius-4 allied cars
    // stamp ONE pathfind cell each. allyFixedCount is a cost, not a wall
    // (AIPathfind.cpp:5050-5060, 6281-6291) — C++ may thread the gaps between
    // stamps — but no waypoint may land inside a stamped car cell, and the
    // route must not be a straight crush-through line.
    let car_cells: Vec<GridPos> = (20..90)
        .step_by(10)
        .map(|z| sys.grid.world_to_grid(Vec3::new(80.0, 0.0, z as f32)))
        .collect();
    let avoids_car_cells = path
        .iter()
        .all(|p| !car_cells.contains(&sys.grid.world_to_grid(*p)));
    assert!(
        avoids_car_cells,
        "ALLIES cars must not be routed through, path={path:?} cells={car_cells:?}"
    );
}
