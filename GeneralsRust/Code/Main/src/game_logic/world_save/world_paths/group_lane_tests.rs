use super::*;
use crate::game_logic::{GameLogic, GridPos, KindOf, Object, ObjectId, Team, ThingTemplate};

fn ranger(id: u32, pos: Vec3) -> Object {
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(id), Team::USA);
    unit.set_position(pos);
    unit
}

/// C++ `friend_moveInfantryToPos` per-node column offsets
/// (AIGroup.cpp:897-1008): a 12-infantry group must march the shared
/// spine in 3 lateral lanes (lane width 2.1 cells, ±half-cell rank
/// stagger) instead of one single-file line.
#[test]
fn shared_group_paths_march_in_lateral_lanes() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "shared_group_paths_march_in_lateral_lanes",
        shared_group_paths_in_admitted_world,
    );
}

fn shared_group_paths_in_admitted_world() {
    let mut logic = GameLogic::new();
    logic.override_world_size(1024.0, 1024.0);
    logic.force_map_loaded_for_path_test(true);
    let destination = Vec3::new(0.0, 0.0, 420.0);
    // Bend the spine: wall the direct north route so A* detours east.
    let wall_start = logic
        .pathfinding_system
        .grid
        .world_to_grid(Vec3::new(-250.0, 0.0, 100.0));
    let wall_end = logic
        .pathfinding_system
        .grid
        .world_to_grid(Vec3::new(100.0, 0.0, 100.0));
    for x in wall_start.x..wall_end.x {
        logic
            .pathfinding_system
            .grid
            .set_blocked(GridPos::new(x, wall_start.y), true);
    }
    assert!(logic
        .pathfinding_system
        .grid
        .is_valid_pos(logic.pathfinding_system.grid.world_to_grid(destination)));
    assert!(
        !logic.pathfinding_system.line_passable_for_surfaces(
            Vec3::new(0.0, 0.0, 5.0),
            destination,
            crate::game_logic::object::LOCO_SURFACE_GROUND,
        ),
        "the authored wall must actually obstruct the direct march"
    );
    let mut goals: Vec<(ObjectId, Vec3)> = Vec::new();
    for i in 0..12_i32 {
        let id = ObjectId(8600 + i as u32);
        // Keep the starting group compact so C++'s positive-progress
        // filter accepts the same first corner for every rank. A spread
        // group may legitimately skip that corner for some members.
        let mut unit = ranger(8600 + i as u32, Vec3::new((i as f32 - 5.5) * 2.0, 0.0, 5.0));
        let name = "BasicHumanLocomotor";
        let binding = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(name)
            .expect("authored infantry locomotor");
        unit.motion.locomotor.locomotor_set_names = vec![name.to_owned()];
        unit.motion.locomotor.cur_locomotor_name = Some(name.to_owned());
        crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(
            &mut unit, &binding,
        );
        logic.objects.insert(id, unit);
        // pack_column_kind-style column goal: destination + n*(delta*2.2
        // cells + stagger), n = (-dir.z, dir.x) for the north march.
        let column_delta = 1 - i / 4; // 4×+1, 4×0, 4×-1
        let stagger = if i % 2 == 1 { 10.0 } else { 0.0 };
        let lateral = column_delta as f32 * 22.0 + stagger;
        goals.push((id, Vec3::new(-lateral, 0.0, 420.0)));
    }
    let start = logic.objects[&ObjectId(8605)].get_position();
    let spine = ({
        let ground_owner = logic.services.world_services.terrain();
        let ground_loan = read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            logic.scenario.map_load.map_loaded,
            logic.battle.terrain.as_ref(),
            &logic.pathfinding_system.grid,
        );
        logic.pathfinding_system.find_group_ground_path(
            start,
            destination,
            logic
                .objects
                .read()
                .with_players(&logic.roster.players)
                .with_team_factory(&logic.team_factory),
            &ground_source,
        )
    })
    .unwrap();
    let distance_squared = |a: Vec3, b: Vec3| (a.x - b.x).powi(2) + (a.z - b.z).powi(2);
    let corner_index = spine
        .iter()
        .position(|p| distance_squared(*p, spine[0]) > 3600.0)
        .unwrap();
    let next = spine
        .iter()
        .skip(corner_index + 1)
        .find(|p| distance_squared(**p, spine[corner_index]) > 3600.0)
        .unwrap();
    let direction = *next - spine[0];
    for (id, _) in &goals {
        let forward = spine[corner_index] - logic.objects[id].get_position();
        assert!(
            direction.x * forward.x + direction.z * forward.z > 0.0,
            "fixture requires a common forward corner for all ranks"
        );
    }
    assert!(logic.assign_shared_group_paths(&goals, destination));

    let firsts: Vec<Vec3> = (8600..8612_u32)
        .filter_map(|i| {
            logic
                .host_object(ObjectId(i))
                .map(|o| o.movement.path.first().copied())
                .flatten()
        })
        .collect();
    assert_eq!(firsts.len(), 12, "every member must receive a path");
    // Within a lane the alternating stagger keeps nodes ≤ 10 apart;
    // adjacent lanes are 2.1 cells (21) apart, so cross-lane pairs are
    // ≥ 11 apart. 3 lanes × C(4,2) = 18 within-lane pairs exactly.
    let mut within_lane = 0_usize;
    for a in 0..firsts.len() {
        for b in (a + 1)..firsts.len() {
            let d = firsts[a].distance(firsts[b]);
            if d <= 10.5 {
                within_lane += 1;
            } else {
                assert!(
                    // The normalized corner normal is f32; rotating an
                    // exact 11-unit separation can round a few ulps low.
                    d >= 11.0 - 1e-4,
                    "adjacent lanes must differ by ~lane width, d={d}, firsts={firsts:?}"
                );
            }
        }
    }
    assert_eq!(
        within_lane, 18,
        "12-unit group must occupy exactly 3 lateral lanes, firsts={firsts:?}"
    );
    // The member goal stays the terminal node of its lane path.
    for (id, goal) in &goals {
        let path = &logic.host_object(*id).unwrap().movement.path;
        assert_eq!(path.last().unwrap(), goal);
    }
}

fn occupied_click_world(adjust: bool) -> GameLogic {
    let mut logic = GameLogic::new();
    logic.force_map_loaded_for_path_test(true);
    let start = Vec3::new(0.0, 0.0, 0.0);
    let click = Vec3::new(80.0, 0.0, 0.0);
    let mut car_tmpl = ThingTemplate::new("CivilianCar");
    car_tmpl.add_kind_of(KindOf::Vehicle);
    let mut car = Object::new(car_tmpl, ObjectId(8700), Team::GLA);
    car.set_position(click);
    car.motion.collision.crushable_level = 1;
    car.owner_player_id = Some(1);
    logic.objects.insert(ObjectId(8700), car);
    let mut unit = ranger(8701, start);
    unit.motion.navigation.is_final_goal = true;
    unit.set_adjust_destinations(adjust);
    unit.owner_player_id = Some(0);
    logic.objects.insert(ObjectId(8701), unit);
    ({
        let ground_owner = logic.services.world_services.terrain();
        let ground_loan = read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            logic.scenario.map_load.map_loaded,
            logic.battle.terrain.as_ref(),
            &logic.pathfinding_system.grid,
        );
        // Raw inserts skip Object::setPosition / AI idle registration;
        // deliver those C++ Pathfinder::updatePos/updateGoal events.
        logic
            .pathfinding_system
            .grid
            .update_dynamic_obstacles_after_creation_events(
                logic
                    .objects
                    .read()
                    .with_players(&logic.roster.players)
                    .with_team_factory(&logic.team_factory),
                &ground_source,
            )
    });
    logic
}

#[test]
fn final_hop_spiral_respects_live_adjust_flag() {
    let click = Vec3::new(80.0, 0.0, 0.0);
    let mut adjusting = occupied_click_world(true);
    adjusting.pathfinding_system.set_adjust_goal(false);
    assert!(adjusting.assign_unit_path(ObjectId(8701), click, &[]));
    let _ = adjusting.process_pathfind_queue();
    let open_end = adjusting
        .host_object(ObjectId(8701))
        .and_then(|u| u.movement.path.last().copied())
        .expect("adjusting path");
    assert!(!adjusting.pathfinding_system.adjusts_goal());

    let mut pinned = occupied_click_world(false);
    pinned.pathfinding_system.set_adjust_goal(true);
    let _ = pinned.assign_unit_path(ObjectId(8701), click, &[]);
    let _ = pinned.process_pathfind_queue();
    assert!(pinned.pathfinding_system.adjusts_goal());
    let pinned_end = pinned
        .host_object(ObjectId(8701))
        .and_then(|u| u.movement.path.last().copied())
        .expect("non-adjusting path");
    assert_ne!(
        adjusting.pathfinding_system.grid.world_to_grid(open_end),
        pinned.pathfinding_system.grid.world_to_grid(pinned_end),
        "the live adjust flag must change the path end"
    );
}
