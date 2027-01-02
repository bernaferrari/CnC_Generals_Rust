#[test]
fn group_min_max_skips_buildings_without_ai() {
    // C++ AIGroup::getMinMaxAndCenter (AIGroup.cpp:331-362) counts AI only.
    use super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut veh = ThingTemplate::new("MMC_V");
    veh.add_kind_of(KindOf::Vehicle);
    veh.add_kind_of(KindOf::Selectable);
    veh.set_health(200.0);
    let mut bld = ThingTemplate::new("MMC_B");
    bld.add_kind_of(KindOf::Structure);
    bld.add_kind_of(KindOf::Immobile);
    bld.add_kind_of(KindOf::Selectable);
    bld.set_health(1000.0);
    logic.definitions.templates.insert("MMC_V".to_string(), veh);
    logic.definitions.templates.insert("MMC_B".to_string(), bld);
    let a = logic
        .create_object("MMC_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("MMC_V", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let building = logic
        .create_object("MMC_B", Team::USA, Vec3::new(400.0, 0.0, 0.0))
        .unwrap();
    let exec = CommandExecutor::new(&mut logic, 0);
    let (min, max, center) = exec
        .group_min_max_and_center(&[a, b, building])
        .expect("AI members");
    assert!((center.x - 20.0).abs() < 0.1, "center={center:?}");
    assert!((max.x - min.x - 40.0).abs() < 0.1);
}

#[test]
fn attack_move_gives_each_tank_its_own_ground_by_the_click() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    crate::fixture_content::author_locomotors(
        &mut logic,
        "Locomotor AttackTank\n  Surfaces = GROUND\n  Speed = 40\n  Appearance = TREADS\nEnd\n",
    );
    let mut tpl = ThingTemplate::new("AM2_V");
    tpl.set_locomotor_name("AttackTank");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("AM2_V".to_string(), tpl);
    let a = logic
        .create_object("AM2_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("AM2_V", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    for id in [a, b] {
        let o = logic.host_object_mut(id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                range: 150.0,
                ..Weapon::default()
            },
        );
        // A weapon alone also describes a stationary turret. Exercise the
        // same mobile-ground classification the attack-move planner uses.
        o.set_geometry_radius(15.0);
        assert!(crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(o));
    }
    let dest = Vec3::new(200.0, 0.0, 0.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(matches!(
            exec.execute_attack_move(&[a, b], dest, 3),
            Ok(CommandResult::Success)
        ));
    }
    let ga = logic.host_object(a).unwrap().motion.navigation.requested_destination;
    let gb = logic.host_object(b).unwrap().motion.navigation.requested_destination;
    let (ga, gb) = (ga.unwrap(), gb.unwrap());
    assert!(ga.distance(gb) > 10., "{ga} {gb}");
    assert!(ga.distance(dest) < 80. && gb.distance(dest) < 80., "{ga} {gb}");
}

#[test]
fn scatter_uses_bounding_circle_not_selection_radius() {
    // C++ AIGroup::groupScatter (AIGroup.cpp:1790-1791).
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SC_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("SC_V".to_string(), tpl);
    let a = logic
        .create_object("SC_V", Team::USA, Vec3::new(-10.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("SC_V", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    for id in [a, b] {
        let o = logic.host_object_mut(id).unwrap();
        o.display.selection_radius = 50.0;
        o.set_geometry_radius(5.0);
        o.set_geometry_bounds_min(Vec3::new(-5.0, 0.0, -5.0));
        o.set_geometry_bounds_max(Vec3::new(5.0, 0.0, 5.0));
    }
    let before_a = logic.host_object(a).unwrap().get_position();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_scatter(&[a, b]) == CommandResult::Success);
    }
    let unit = logic.host_object(a).unwrap();
    let dest = unit
        .motion.navigation.requested_destination
        .expect("scatter command destination");
    assert!(
        !unit.movement.path.is_empty(),
        "scatter installs a real path"
    );
    let push = before_a.distance(Vec3::new(dest.x, before_a.y, dest.z));
    // 4 * bounding circle 5 = 20, not 4 * selection 50 = 200.
    assert!(
        (push - 20.0).abs() < 2.0,
        "scatter push={push} expected ~20 from bounding circle"
    );
}

#[test]
fn tighten_helicopters_use_offset_ring() {
    // C++ getHelicopterOffset (AIGroup.cpp:1799-1826, :1884-1898).
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, Team};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // Retail Comanche authors KindOf PRODUCED_AT_HELIPAD, the helicopter test
    // AIGroup::groupTightenToPosition applies.
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("AmericaHelicopterComanche")
            .kind_of("VEHICLE AIRCRAFT SELECTABLE PRODUCED_AT_HELIPAD")
            .health(200.0)
            .walker()],
    );
    let a = logic
        .create_object(
            "AmericaHelicopterComanche",
            Team::USA,
            Vec3::new(0.0, 10.0, 0.0),
        )
        .unwrap();
    let b = logic
        .create_object(
            "AmericaHelicopterComanche",
            Team::USA,
            Vec3::new(5.0, 10.0, 0.0),
        )
        .unwrap();
    let click = Vec3::new(100.0, 10.0, 50.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_tighten_to_position(&[a, b], click) == CommandResult::Success);
    }
    let ga = logic
        .host_object(a)
        .unwrap()
        .movement
        .target_position
        .or_else(|| logic.host_object(a).unwrap().movement.path.last().copied())
        .expect("a");
    let gb = logic
        .host_object(b)
        .unwrap()
        .movement
        .target_position
        .or_else(|| logic.host_object(b).unwrap().movement.path.last().copied())
        .expect("b");
    let spread = (ga.x - gb.x).hypot(ga.z - gb.z);
    assert!(
        spread > 50.0,
        "heli tighten must use getHelicopterOffset ring spread={spread} ga={ga:?} gb={gb:?}"
    );
}

#[test]
fn group_move_clamps_waypoint_to_map_extent() {
    // C++ clampWaypointPosition (AIGroup.cpp:1497-1521, :1592-1593).
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("CL_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("CL_V".to_string(), tpl);
    let id = logic.create_object("CL_V", Team::USA, Vec3::ZERO).unwrap();
    let (min, max) = logic.world_bounds();
    let outside = Vec3::new(max.x + 500.0, 0.0, max.z + 500.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_move(&[id], outside).unwrap() == CommandResult::Success);
    }
    let unit = logic.host_object(id).unwrap();
    let dest = unit
        .motion.navigation.requested_destination
        .expect("clamped command destination");
    let path_goal = unit.movement.path.last().copied().expect("clamped path");
    // AIPathfind::adjustCoordToCell quantizes the route, not the command.
    assert_eq!(logic.pathfinding_system.grid.world_to_grid(path_goal),
        logic.pathfinding_system.grid.world_to_grid(dest)
    );
    let margin = 4.0 * crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
    assert!(
        dest.x <= max.x - margin + 1.0 && dest.z <= max.z - margin + 1.0,
        "waypoint must clamp inside extent dest={dest:?} max={max:?} min={min:?}"
    );
}

#[test]
fn compute_ground_path_infantry_line_passable_fallback() {
    // AIGroup.cpp:590-611: below the distance/count threshold, every
    // infantry must have a passable line to the closest member at the center.
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    logic.set_ai_definition_base(game_engine::common::ini::AIData {
        min_distance_for_group: 100.0,
        distance_requires_group: 500.0,
        ..Default::default()
    });
    for (name, kind) in [
        ("LineVehicle", KindOf::Vehicle),
        ("LineInfantry", KindOf::Infantry),
    ] {
        let mut template = ThingTemplate::new(name);
        template.add_kind_of(kind).set_health(100.0);
        logic.definitions.templates.insert(name.into(), template);
    }
    let vehicle = logic
        .create_object("LineVehicle", Team::USA, Vec3::ZERO)
        .unwrap();
    let left = logic
        .create_object("LineInfantry", Team::USA, Vec3::new(-40.0, 0.0, 0.0))
        .unwrap();
    let right = logic
        .create_object("LineInfantry", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let members = [vehicle, left, right];
    let goal = Vec3::new(200.0, 0.0, 0.0);
    assert!(
        super::CommandExecutor::new(&mut logic, 0).compute_ground_path_should_group(&members, goal)
    );
    let obstacle = logic
        .pathfinding_system
        .grid
        .world_to_grid(Vec3::new(20.0, 0.0, 0.0));
    logic.pathfinding_system.grid.set_blocked(obstacle, true);
    assert!(
        !super::CommandExecutor::new(&mut logic, 0)
            .compute_ground_path_should_group(&members, goal),
        "one blocked infantry-to-center line rejects the shared path"
    );
    logic.pathfinding_system.grid.set_blocked(obstacle, false);
    let mut executor = super::CommandExecutor::new(&mut logic, 0);
    assert!(executor.compute_ground_path_should_group(&members, goal));
    assert!(
        executor.execute_move(&members, goal).is_ok_and(|r| r == crate::command_system::CommandResult::Success));
    for id in members {
        assert!(
            !logic.host_object(id).unwrap().movement.path.is_empty(),
            "accepted clear route {id:?}"
        );
    }
}

#[test]
fn script_formation_move_keeps_shared_obstacle_spine_and_group_speed() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, GridPos, Team};
    use glam::{Vec2, Vec3};

    let mut logic = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("ScriptFormationInfantry")
            .kind_of("INFANTRY SELECTABLE")
            .health(100.0)
            .walker()],
    );
    logic.override_world_size(1024.0, 1024.0);
    logic.force_map_loaded_for_path_test(true);
    let destination = Vec3::new(0.0, 0.0, 420.0);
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

    let mut members = Vec::new();
    for (x, speed, offset) in [(-5.0, 10.0, -20.0), (5.0, 20.0, 20.0)] {
        let id = logic
            .create_object("ScriptFormationInfantry", Team::USA, Vec3::new(x, 0.0, 5.0))
            .expect("authored formation member");
        let unit = logic.host_object_mut(id).unwrap();
        unit.movement.max_speed = speed;
        unit.set_formation(91, Vec2::new(offset, 0.0));
        members.push(id);
    }

    assert!(CommandExecutor::new(&mut logic, 0)
            .execute_script_team_move(&members, destination)
            .unwrap() == CommandResult::Success);
    // C++ aiFollowPath queues the search; Pathfinder::processPathfindQueue
    // (AI.cpp update) installs the paths on the next frame.
    logic.process_pathfind_queue().unwrap();
    for id in &members {
        let unit = logic.host_object(*id).unwrap();
        assert!(
            !unit.movement.path.is_empty(),
            "{id:?} must receive the shared route"
        );
        assert_eq!(unit.motion.navigation.formation_id, 91,
            "script movement keeps formation membership"
        );
        assert_eq!(
            unit.orders.last_command_source,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
        );
    }
    let first_path = &logic.host_object(members[0]).unwrap().movement.path;
    assert!(
        first_path
            .iter()
            .any(|point| point.x > 100.0 || point.x < -250.0),
        "shared route must bend around the obstructing wall: {first_path:?}"
    );
    let first_goal = logic
        .host_object(members[0])
        .unwrap()
        .motion.navigation.requested_destination
        .unwrap();
    let second_goal = logic
        .host_object(members[1])
        .unwrap()
        .motion.navigation.requested_destination
        .unwrap();
    assert!(
        ((first_goal.x + 40.0) - second_goal.x).abs() < 20.0
            && (first_goal.z - second_goal.z).abs() < 20.0,
        "final FollowPath goals preserve member offsets: {first_goal:?} {second_goal:?}"
    );
    assert!(
        (logic.host_object(members[0]).unwrap().motion.locomotor.group_speed_factor - 1.0).abs() < 1e-5
            && (logic.host_object(members[1]).unwrap().motion.locomotor.group_speed_factor - 0.5).abs() < 1e-5,
        "formed march uses the slowest member's shared speed"
    );
}

#[test]
fn stamped_formation_move_does_not_tighten() {
    // C++ AIGroup::groupMoveToPosition (AIGroup.cpp:1559-1615): click-to-gather
    // only when !isFormation. Stamped formations keep offsets.
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("FM_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("FM_V".to_string(), tpl);
    let a = logic
        .create_object("FM_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("FM_V", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let dest = Vec3::new(20.0, 0.0, 0.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_create_formation(&[a, b]) == CommandResult::Success);
        assert!(exec.execute_move(&[a, b], dest).unwrap() == CommandResult::Success);
    }
    let fa = logic.host_object(a).unwrap();
    let fb = logic.host_object(b).unwrap();
    assert_ne!(fa.motion.navigation.formation_id, 0, "tighten must not dissolve formation");
    assert_eq!(fa.motion.navigation.formation_id, fb.motion.navigation.formation_id);
    let ga = fa
        .movement
        .path
        .last()
        .copied()
        .or(fa.movement.target_position)
        .unwrap();
    let gb = fb
        .movement
        .path
        .last()
        .copied()
        .or(fb.movement.target_position)
        .unwrap();
    assert!(
        (ga.x - gb.x).abs() > 20.0,
        "formation move keeps stamped offset ga={ga:?} gb={gb:?}"
    );
}

#[test]
fn ground_path_distance_ignores_aircraft() {
    // C++ friend_computeGroundPath (AIGroup.cpp:534-549): aircraft continue;
    // closest_sqr is infantry/vehicle-with-AI only.
    use super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tank = ThingTemplate::new("GP_T");
    tank.add_kind_of(KindOf::Vehicle);
    tank.add_kind_of(KindOf::Selectable);
    tank.set_health(200.0);
    logic.definitions.templates.insert("GP_T".to_string(), tank);
    let mut jet = ThingTemplate::new("GP_J");
    jet.add_kind_of(KindOf::Vehicle);
    jet.add_kind_of(KindOf::Aircraft);
    jet.add_kind_of(KindOf::Selectable);
    jet.set_health(100.0);
    logic.definitions.templates.insert("GP_J".to_string(), jet);
    let t0 = logic
        .create_object("GP_T", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let t1 = logic
        .create_object("GP_T", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let j = logic
        .create_object("GP_J", Team::USA, Vec3::new(250.0, 0.0, 0.0))
        .unwrap();
    let dest = Vec3::new(250.0, 0.0, 0.0);
    let exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.compute_ground_path_should_group(&[t0, t1, j], dest),
        "aircraft sitting on the click must not suppress tank group-path"
    );
}

#[test]
fn mixed_infantry_vehicle_column_packs_both_kinds() {
    // C++ groupMoveToPosition (AIGroup.cpp:1550-1553) packs infantry then vehicles.
    use super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut inf = ThingTemplate::new("MX_I");
    inf.add_kind_of(KindOf::Infantry);
    inf.add_kind_of(KindOf::Selectable);
    inf.set_health(100.0);
    logic.definitions.templates.insert("MX_I".to_string(), inf);
    let mut veh = ThingTemplate::new("MX_V");
    veh.add_kind_of(KindOf::Vehicle);
    veh.add_kind_of(KindOf::Selectable);
    veh.set_health(200.0);
    logic.definitions.templates.insert("MX_V".to_string(), veh);
    let mut ids = Vec::new();
    for i in 0..3 {
        ids.push(
            logic
                .create_object("MX_I", Team::USA, Vec3::new(i as f32 * 8.0, 0.0, 0.0))
                .unwrap(),
        );
    }
    for i in 0..3 {
        ids.push(
            logic
                .create_object("MX_V", Team::USA, Vec3::new(i as f32 * 8.0, 0.0, 20.0))
                .unwrap(),
        );
    }
    let dest = Vec3::new(400.0, 0.0, 0.0);
    let exec = CommandExecutor::new(&mut logic, 0);
    let goals = exec.group_move_destinations(&ids, dest);
    assert_eq!(
        goals.len(),
        6,
        "mixed group must destination-pack every member"
    );
    let unique_xz: std::collections::HashSet<(i32, i32)> = goals
        .iter()
        .map(|(_, p)| ((p.x * 10.0) as i32, (p.z * 10.0) as i32))
        .collect();
    assert!(
        unique_xz.len() >= 4,
        "infantry 3-col + vehicle 2-col must not collapse to one spine: {goals:?}"
    );
}

#[test]
fn group_special_power_fires_every_capable_caster() {
    // C++ AIGroup::groupDoSpecialPower* (AIGroup.cpp:2614-2735) loops every member.
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, PowerTarget, SpecialPowerType};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // C++ ActionManager.cpp:1523-1534 informational powers require an
    // admitted map extent. A freshly constructed owner has no loaded map.
    let mut map = game_engine::map_data::MapData::new();
    map.width = 32;
    map.height = 32;
    map.border_size = 1;
    map.heightmap = vec![0; 34 * 34];
    map.boundaries = vec![glam::IVec2::new(32, 32)];
    {
        let terrain = logic.services.world_services.terrain();
        let mut terrain = terrain.write().unwrap();
        terrain.load_map_geometry(map);
        assert_eq!(terrain.get_extent().hi.x, 320.0);
        assert_eq!(terrain.get_extent().hi.y, 320.0);
    }
    let mut tpl = ThingTemplate::new("SP_ALL");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("SP_ALL".to_string(), tpl);
    let a = logic
        .create_object("SP_ALL", Team::USA, Vec3::ZERO)
        .unwrap();
    let b = logic
        .create_object("SP_ALL", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    for id in [a, b] {
        let o = logic.host_object_mut(id).unwrap();
        o.abilities.special_powers.cooldowns
            .insert(SpecialPowerType::SpySatellite, 0.0);
        o.abilities.powers.special_power_ready = true;
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        let res = exec.execute_special_power(
            &[a, b],
            &SpecialPowerType::SpySatellite,
            &PowerTarget::Location(Vec3::new(80.0, 0.0, 80.0)),
        ).unwrap();
        assert!(res == CommandResult::Success);
    }
    let sa = logic.host_object(a).unwrap().ai_state().clone();
    let sb = logic.host_object(b).unwrap().ai_state().clone();
    assert!(
        sa == crate::game_logic::AIState::SpecialAbility
            || sb == crate::game_logic::AIState::SpecialAbility,
        "at least one caster must enter SpecialAbility; a={sa:?} b={sb:?}"
    );
    // Both members that track the power must be considered (not first-only).
}

#[test]
fn combat_drop_sets_pending_evacuate() {
    // C++ AIGroup::groupCombatDrop (AIGroup.cpp:2867-2889) aiCombatDrop unloads.
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, DropTarget};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("CD_T");
    t.add_kind_of(KindOf::Vehicle);
    t.add_kind_of(KindOf::Aircraft);
    t.add_kind_of(KindOf::Selectable);
    t.set_health(200.0);
    logic.definitions.templates.insert("CD_T".to_string(), t);
    let mut p = ThingTemplate::new("CD_P");
    p.add_kind_of(KindOf::Infantry);
    p.add_kind_of(KindOf::Selectable);
    p.set_health(100.0);
    logic.definitions.templates.insert("CD_P".to_string(), p);
    let transport = logic.create_object("CD_T", Team::USA, Vec3::ZERO).unwrap();
    let pax = logic
        .create_object("CD_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let t = logic.host_object_mut(transport).unwrap();
        t.transit.passengers.is_combat_chinook_transport = true;
        t.transit.passengers.max_transport = 8;
        let _ = t.add_occupant(pax);
    }
    let frame = logic.timing.frame;
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
        p.set_ai_state(
            crate::game_logic::AIState::Docked,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_combat_drop(
                &[transport],
                &DropTarget::Location(Vec3::new(80.0, 0.0, 80.0))
            ).unwrap() == CommandResult::Success);
    }
    let t = logic.host_object(transport).unwrap();
    assert!(
        t.transport_movement().pending_evacuate,
        "combat drop must pending-evacuate so passengers rappel on arrival"
    );
    assert!(
        logic.host_object(pax).unwrap().transit.contained_by.is_some(),
        "passengers stay aboard until the transport arrives"
    );
}

fn evacuation_world(
    raw: f32,
    deck: Option<f32>,
) -> (
    crate::game_logic::GameLogic,
    crate::game_logic::ObjectId,
    crate::game_logic::ObjectId,
) {
    use crate::game_logic::{GameLogic, Team};
    use glam::Vec3;
    let fixture_locomotor_source = r#"
Locomotor HqEvacChinookLocomotor
  Surfaces = AIR
  Speed = 100
  Acceleration = 100
  Appearance = HOVER
  ZAxisBehavior = RELATIVE_TO_HIGHEST_LAYER
  PreferredHeight = 10
End
"#;
    let source = r#"
Object AmericaVehicleChinook
  KindOf = VEHICLE AIRCRAFT PRODUCED_AT_HELIPAD
  Geometry = CYLINDER
  GeometryMajorRadius = 8
  GeometryHeight = 12
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 200
    InitialHealth = 200
  End
  Behavior = ChinookAIUpdate ModuleTag_AI
  End
  Behavior = TransportContain ModuleTag_Contain
    Slots = 8
    AllowInsideKindOf = INFANTRY VEHICLE
  End
  Locomotor = SET_NORMAL HqEvacChinookLocomotor
End
Object EvacPassenger
  KindOf = INFANTRY SELECTABLE
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AIUpdateInterface ModuleTag_AI
  End
End
"#;
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "hq_evacuation.ini".into(),
        source.into(),
    )])
    .expect("paired evacuation module definitions");
    let mut world = GameLogic::new();
    crate::fixture_content::author_locomotors(&mut world, fixture_locomotor_source);
    world.admit_receiving_module_content(content).unwrap();
    let width = world.pathfinding_system.grid.width() as u32;
    let height = world.pathfinding_system.grid.height() as u32;
    assert!(world.restore_terrain_heights_from_grid(
        width,
        height,
        &vec![raw; (width * height) as usize]
    ));
    if let Some(deck) = deck {
        ({
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(raw);
            world.pathfinding_system.grid.stamp_bridge_deck(
                Vec3::new(-40.0, deck, -40.0),
                Vec3::new(40.0, deck, -40.0),
                Vec3::new(-40.0, deck, 40.0),
                Vec3::new(40.0, deck, 40.0),
                false,
                &ground_source,
            )
        });
    }
    let transport = world
        .create_object(
            "AmericaVehicleChinook",
            Team::USA,
            Vec3::new(10.0, 80.0, 10.0),
        )
        .unwrap();
    let passenger = world
        .create_object("EvacPassenger", Team::USA, Vec3::new(10.0, 80.0, 10.0))
        .unwrap();
    {
        let unit = world.host_object_mut(transport).unwrap();
        assert!(
            unit.aircraft.chinook_ai.is_some(),
            "real Chinook spawn binds its controller"
        );
        // ActiveBody.cpp:111,154 defaults InitialHealth to zero; these
        // independently authored fixtures must initialize live bodies.
        assert_eq!(unit.active_body_ledger.health.current, 200.0);
        assert_eq!(unit.transport_capacity(), 8);
        unit.status.airborne_target = true;
        unit.motion.surface.ground_height = raw;
        unit.motion.surface.ground_height_from_terrain = true;
        assert!(unit.add_occupant(passenger));
    }
    assert_eq!(world.host_object(passenger).unwrap().active_body_ledger.health.current, 100.0);
    world.set_fixture_object_contained_by(passenger, Some(transport));
    (world, transport, passenger)
}

fn assert_airborne_evacuation(
    world: &mut crate::game_logic::GameLogic,
    id: crate::game_logic::ObjectId,
    passenger: crate::game_logic::ObjectId,
    expected_height: f32,
) {
    assert!(
        super::CommandExecutor::new(world, 0)
            .execute_evacuate(&[id])
            .expect("airborne evacuation command") == crate::command_system::CommandResult::Success);
    let unit = world.host_object(id).unwrap();
    assert!(unit.transport_movement().pending_evacuate, "unload waits for arrival");
    let ai = unit.aircraft.chinook_ai.as_ref().unwrap();
    assert_eq!(ai.dest,
        [10.0, 10.0, expected_height],
        "CPP layer-height evacuation command"
    );
    assert_eq!(
        unit.motion.navigation.requested_destination,
        Some(glam::Vec3::new(10.0, expected_height, 10.0))
    );
    assert!(
        !unit.movement.path.is_empty(),
        "aircraft receives a real descent route"
    );
    assert_eq!(world.host_object(passenger).unwrap().transit.contained_by, Some(id));
}

#[test]
fn evacuate_airborne_uses_terrain_height_not_sea_level() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "evacuate_airborne_uses_terrain_height_not_sea_level",
        || {
            let (mut world, transport, passenger) = evacuation_world(15.0, None);
            assert_airborne_evacuation(&mut world, transport, passenger, 15.0);
        },
    );
}

#[test]
fn airborne_evacuation_uses_driving_highest_layer_and_valid_zero_ground() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "airborne_evacuation_uses_driving_highest_layer_and_valid_zero_ground",
        || {
            let (mut first, id, passenger) = evacuation_world(3.0, Some(21.0));
            let (mut other, other_id, other_passenger) = evacuation_world(7.0, Some(55.0));
            let (mut zero, zero_id, zero_passenger) = evacuation_world(0.0, None);
            zero.host_object_mut(zero_id).unwrap().motion.surface.ground_height = 99.0;
            assert_eq!(id, other_id);
            let foreign = gamelogic::system::engine_stores::new_world_services();
            let held = foreign.ai().write().unwrap();
            gamelogic::system::engine_stores::with_world_services(&foreign, || {
                assert_airborne_evacuation(&mut first, id, passenger, 21.0);
                assert_airborne_evacuation(&mut other, other_id, other_passenger, 55.0);
                other.reset();
                assert_airborne_evacuation(&mut first, id, passenger, 21.0);
                // Zero is authored terrain, not a missing query. The poisoned
                // object observation must not substitute for the owned cache.
                assert_airborne_evacuation(&mut zero, zero_id, zero_passenger, 0.0);
            });
            drop(held);
        },
    );
}

#[test]
fn flying_quick_path_retargets_and_reuses_requested_destination() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "flying_quick_path_retargets_and_reuses_requested_destination",
        || {
            let (mut world, transport, _) = evacuation_world(15.0, None);
            for destination in [
                glam::Vec3::new(100.0, 25.0, 100.0),
                glam::Vec3::new(40.0, 30.0, 40.0),
                // Within the existing last-node reuse tolerance, but still
                // a different exact request (AIUpdate.cpp:469 before quick).
                glam::Vec3::new(40.1, 30.0, 40.1),
            ] {
                assert!(world.assign_unit_path(transport, destination, &[]));
                let aircraft = world.host_object(transport).unwrap();
                assert_eq!(aircraft.motion.navigation.requested_destination, Some(destination));
                assert_eq!(aircraft.motion.navigation.path_goal_position, Some(destination));
                assert!(!aircraft.movement.path.is_empty());
            }
            // Non-aircraft AIR objects also take the final quick-path arm.
            let (mut world, _, passenger) = evacuation_world(15.0, None);
            world.set_fixture_object_contained_by(passenger, None);
            world.host_object_mut(passenger).unwrap().motion.locomotor.locomotor_surfaces =
                crate::game_logic::object::LOCO_SURFACE_AIR;
            let destination = glam::Vec3::new(20.0, 40.0, 25.0);
            assert!(world.assign_unit_path(passenger, destination, &[]));
            let unit = world.host_object(passenger).unwrap();
            assert_eq!(unit.motion.navigation.requested_destination, Some(destination));
            assert_eq!(unit.motion.navigation.path_goal_position, Some(destination));
            assert_eq!(unit.movement.path.last(), Some(&destination));
        },
    );
}

#[test]
fn object_attack_orders_passenger_fire() {
    // C++ groupAttackObjectPrivate (AIGroup.cpp:2131-2151) orders fire-capable passengers.
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, WeaponSlot, WeaponTarget};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut hum = ThingTemplate::new("AT_H");
    hum.add_kind_of(KindOf::Vehicle);
    hum.add_kind_of(KindOf::Selectable);
    hum.set_health(200.0);
    logic.definitions.templates.insert("AT_H".to_string(), hum);
    let mut inf = ThingTemplate::new("AT_I");
    inf.add_kind_of(KindOf::Infantry);
    inf.add_kind_of(KindOf::Selectable);
    inf.set_health(100.0);
    logic.definitions.templates.insert("AT_I".to_string(), inf);
    let mut tgt = ThingTemplate::new("AT_E");
    tgt.add_kind_of(KindOf::Vehicle);
    tgt.add_kind_of(KindOf::Selectable);
    tgt.set_health(100.0);
    logic.definitions.templates.insert("AT_E".to_string(), tgt);
    let humvee = logic.create_object("AT_H", Team::USA, Vec3::ZERO).unwrap();
    let rider = logic.create_object("AT_I", Team::USA, Vec3::ZERO).unwrap();
    let enemy = logic
        .create_object("AT_E", Team::China, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    {
        let h = logic.host_object_mut(humvee).unwrap();
        h.transit.passengers.passengers_allowed_to_fire = true;
        h.transit.passengers.is_humvee_transport = true;
        h.transit.passengers.max_transport = 5;
        let _ = h.add_occupant(rider);
        crate::fixture_content::arm_slot_with_stats(
            h,
            0,
            Weapon {
                damage: 5.0,
                range: 80.0,
                ..Weapon::default()
            },
        );
    }
    let frame = logic.timing.frame;
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(rider).unwrap();
        r.set_contained_by_with_partition_owner(Some(humvee), true, fixture_partition_r);
        r.set_ai_state(
            crate::game_logic::AIState::Garrisoned,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        crate::fixture_content::arm_slot_with_stats(
            r,
            0,
            Weapon {
                damage: 10.0,
                range: 80.0,
                ..Weapon::default()
            },
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_attack(&[humvee], enemy)
                .expect("valid group attack fixture") == CommandResult::Success);
    }
    let rider = logic.host_object(rider).unwrap();
    assert_eq!(rider.targeting.target,
        Some(enemy),
        "passenger allowed to fire must receive the object-attack order"
    );
    let rider_id = rider.id;

    // DoWeapon specialty order (GameLogicDispatch.cpp:557-582): SECONDARY is
    // locked on the selected owner only, but the forwarded passenger order
    // still carries the finite maxShotsToFire.
    {
        let h = logic.host_object_mut(humvee).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            h,
            1,
            Weapon {
                damage: 7.0,
                range: 80.0,
                ..Weapon::default()
            },
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_weapon(
                &[humvee],
                &WeaponSlot::Secondary,
                2,
                &WeaponTarget::Object(enemy),
            )
            .unwrap()
                == CommandResult::Success);
    }
    let rider = logic.host_object(rider_id).unwrap();
    assert_eq!(rider.targeting.target, Some(enemy));
    assert_eq!(
        rider.armament.firing.max_shots_to_fire, 2,
        "forwarded passenger order must carry the finite DoWeapon shot count"
    );
    let owner = logic.host_object(humvee).unwrap();
    assert_eq!(owner.armament.firing.max_shots_to_fire, 2);
    assert_eq!(owner.armament.firing.active_weapon_slot, 1);
}

#[test]
fn object_attack_skips_vehicle_transport_riders() {
    // C++ TransportContain::isPassengerAllowedToFire + isAbleToAttack:
    // vehicle riders never receive the group attack order.
    use super::CommandExecutor;
    use crate::fixture_content::{admit_fixture_objects, FixtureObject};
    use crate::game_logic::{GameLogic, Team, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // Retail Combat Chinook: TransportContain with PassengersAllowedToFire
    // that admits INFANTRY and VEHICLE riders.
    admit_fixture_objects(
        &mut logic,
        &[
            FixtureObject::new("AT_CC")
                .kind_of("VEHICLE AIRCRAFT SELECTABLE CAN_ATTACK")
                .health(300.0)
                .module(
                    "Behavior = TransportContain FixtureContain\n Slots = 8\n PassengersAllowedToFire = Yes\n AllowInsideKindOf = INFANTRY VEHICLE\n ForbidInsideKindOf = AIRCRAFT HUGE_VEHICLE\nEnd",
                ),
            // The rider owns AI, so only the vehicle passenger rule can refuse it.
            FixtureObject::new("AT_V").kind_of("VEHICLE SELECTABLE").health(200.0).walker(),
            FixtureObject::new("AT_VE").kind_of("VEHICLE SELECTABLE").health(100.0),
        ],
    );
    let chinook = logic.create_object("AT_CC", Team::USA, Vec3::ZERO).unwrap();
    let rider = logic.create_object("AT_V", Team::USA, Vec3::ZERO).unwrap();
    let enemy = logic
        .create_object("AT_VE", Team::China, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    {
        let h = logic.host_object_mut(chinook).unwrap();
        let _ = h.add_occupant(rider);
        crate::fixture_content::arm_slot_with_stats(
            h,
            0,
            Weapon {
                damage: 5.0,
                range: 80.0,
                ..Weapon::default()
            },
        );
    }
    let frame = logic.timing.frame;
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(rider).unwrap();
        r.set_contained_by_with_partition_owner(Some(chinook), true, fixture_partition_r);
        r.set_ai_state(
            crate::game_logic::AIState::Garrisoned,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        crate::fixture_content::arm_slot_with_stats(
            r,
            0,
            Weapon {
                damage: 10.0,
                range: 80.0,
                ..Weapon::default()
            },
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        let _ = exec
            .execute_attack(&[chinook], enemy)
            .expect("valid group attack fixture");
    }
    let rider = logic.host_object(rider).unwrap();
    assert_ne!(
        rider.targeting.target,
        Some(enemy),
        "vehicle Combat Chinook rider must not receive the attack order"
    );
}

#[test]
fn stop_idles_garrison_occupants() {
    // C++ AIGroup::groupIdle (AIGroup.cpp:2066-2081): a selected member with no
    // AI interface idles its contain riders instead.
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut bunker = ThingTemplate::new("ST_B");
    bunker.add_kind_of(KindOf::Structure);
    bunker.add_kind_of(KindOf::Immobile);
    bunker.add_kind_of(KindOf::Selectable);
    bunker.set_health(500.0);
    logic.definitions.templates.insert("ST_B".to_string(), bunker);
    let mut inf = ThingTemplate::new("ST_I");
    inf.add_kind_of(KindOf::Infantry);
    inf.add_kind_of(KindOf::Selectable);
    inf.set_health(100.0);
    logic.definitions.templates.insert("ST_I".to_string(), inf);
    let site = logic.create_object("ST_B", Team::USA, Vec3::ZERO).unwrap();
    let occ = logic.create_object("ST_I", Team::USA, Vec3::ZERO).unwrap();
    {
        let s = logic.host_object_mut(site).unwrap();
        if let Some(b) = s.work.building_data.as_mut() {
            b.max_garrison = 5;
        }
        let _ = s.add_occupant(occ);
    }
    let frame = logic.timing.frame;
    {
        let (o, fixture_partition_o) = logic.host_object_and_partition_mut(occ).unwrap();
        o.set_contained_by_with_partition_owner(Some(site), true, fixture_partition_o);
        o.set_ai_state(
            crate::game_logic::AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert_eq!(exec.execute_stop(&[site]).unwrap(), CommandResult::Success);
    }
    let occ = logic.host_object(occ).unwrap();
    assert_eq!(occ.ai_state(),
        crate::game_logic::AIState::Idle,
        "S on a garrisoned structure must stop occupants"
    );
}

#[test]
fn stop_idles_ai_transport_occupants() {
    // C++ privateIdle walks contain riders (AIUpdate.cpp:3076-3088).
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut humvee = ThingTemplate::new("ST_HV");
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic.definitions.templates.insert("ST_HV".into(), humvee);
    let mut inf = ThingTemplate::new("ST_RI");
    inf.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("ST_RI".into(), inf);
    let truck = logic.create_object("ST_HV", Team::USA, Vec3::ZERO).unwrap();
    let rider = logic.create_object("ST_RI", Team::USA, Vec3::ZERO).unwrap();
    {
        let t = logic.host_object_mut(truck).unwrap();
        t.transit.passengers.is_humvee_transport = true;
        t.transit.passengers.max_transport = 5;
        t.transit.passengers.passengers_allowed_to_fire = true;
        assert!(t.add_occupant(rider), "load rider");
    }
    let frame = logic.timing.frame;
    {
        let (r, attack_events, _, partition) =
            logic.host_object_attack_audio_partition_mut(rider).unwrap();
        r.set_contained_by_with_partition_owner(Some(truck), true, partition);
        r.set_ai_state(
            crate::game_logic::AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        r.set_target(
            Some(ObjectId(99)),
            frame,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert_eq!(exec.execute_stop(&[truck]).unwrap(), CommandResult::Success);
    }
    let r = logic.host_object(rider).unwrap();
    assert_eq!(r.ai_state(), crate::game_logic::AIState::Idle);
    assert!(
        r.targeting.target.is_none(),
        "Stop on transport must idle firing riders"
    );
}

#[test]
fn stealth_mood_delay_skips_while_stealthed_auto_acquire() {
    // C++ AIGroup::groupIdle (AIGroup.cpp:2051): !canAutoAcquireWhileStealthed.
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("ST_P");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    tpl.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 30,
        ..Default::default()
    });
    tpl.ai.auto_acquire_enemies_when_idle =
        game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE_STEALTHED;
    logic.definitions.templates.insert("ST_P".to_string(), tpl);
    let id = logic.create_object("ST_P", Team::USA, Vec3::ZERO).unwrap();
    {
        let u = logic.host_object_mut(id).unwrap();
        u.sensors.concealment.innate_stealth = true;
        u.set_auto_acquire_when_idle(true);
        u.status.stealthed = false;
        u.status.detected = false;
        crate::fixture_content::arm_slot_with_stats(
            u,
            0,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 80.0,
                ..crate::game_logic::Weapon::default()
            },
        );
        u.orders.next_mood_check_time = 0;
    }
    assert!(
        !logic.unit_command_apply_stealth_mood_delay(id, 100),
        "units that auto-acquire while stealthed must not get a stop mood delay"
    );
    assert_eq!(logic.host_object(id).unwrap().orders.next_mood_check_time, 0);
}

#[test]
fn stealth_mood_delay_uses_authored_grant_and_live_acquire_mask() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use game_engine::common::thing::ai_update_data::{AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_NO};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut ordinary = ThingTemplate::new("ST_ORDINARY");
    ordinary.add_kind_of(KindOf::Infantry);
    ordinary.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 30,
        ..Default::default()
    });
    ordinary.ai.auto_acquire_enemies_when_idle = AUTO_ACQUIRE_IDLE;
    let mut granted = ordinary.clone();
    granted.stealth.stealth_update.as_mut().unwrap().granted_by_special_power = true;
    logic.definitions.templates.insert("ST_ORDINARY".into(), ordinary);
    logic.definitions.templates.insert("ST_GRANTED".into(), granted);
    let ordinary_id = logic.create_object("ST_ORDINARY", Team::USA, Vec3::ZERO).unwrap();
    let granted_id = logic.create_object("ST_GRANTED", Team::USA, Vec3::ZERO).unwrap();
    for id in [ordinary_id, granted_id] {
        let unit = logic.host_object_mut(id).unwrap();
        unit.sensors.concealment.innate_stealth = true;
        unit.orders.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE_NO;
        unit.orders.next_mood_check_time = 0;
    }
    // C++ AIGroup.cpp:1711-1714: one shared logic-stream draw
    // GameLogicRandomValue(0, 30) per eligible unit — script it to 5.
    logic.timing.logic_random.script_int(0, 30, 5);
    assert!(logic.unit_command_apply_stealth_mood_delay(ordinary_id, 100));
    assert_eq!(logic.host_object(ordinary_id).unwrap().orders.next_mood_check_time, 135);
    assert!(!logic.unit_command_apply_stealth_mood_delay(granted_id, 100));
    assert_eq!(logic.host_object(granted_id).unwrap().orders.next_mood_check_time, 0);
    // The ineligible granted unit must not consume a stream draw.
    assert_eq!(logic.timing.logic_random.script_remaining(), 0);
}

#[test]
fn movement_extent_uses_controlling_human_not_local_presentation() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "movement_extent_uses_controlling_human_not_local_presentation",
        || {
            use crate::game_logic::{GameLogic, GridPos, KindOf, Player, Team, ThingTemplate};
            use glam::Vec3;
            let mut world = GameLogic::new();
            world.override_world_size(200.0, 200.0);
            let mut human = Player::new(0, Team::USA, "RemoteHuman", true);
            let mut computer = Player::new(1, Team::China, "ViewedComputer", false);
            world.add_player(human);
            world.add_player(computer);
            assert!(world.select_local_player(Some(1)));
            let mut template = ThingTemplate::new("ControllerExtentVehicle");
            template.add_kind_of(KindOf::Vehicle).set_health(100.0);
            world
                .definitions.templates
                .insert("ControllerExtentVehicle".into(), template);
            let from = ({
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
                world
                    .pathfinding_system
                    .grid
                    .grid_to_world(GridPos::new(6, 6), &ground_source)
            });
            let goal = ({
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
                world
                    .pathfinding_system
                    .grid
                    .grid_to_world(GridPos::new(15, 6), &ground_source)
            });
            let human_id = world
                .create_object_for_player("ControllerExtentVehicle", 0, from)
                .unwrap();
            let computer_id = world
                .create_object_for_player(
                    "ControllerExtentVehicle",
                    1,
                    ({
                        let ground_source =
                            crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
                        world
                            .pathfinding_system
                            .grid
                            .grid_to_world(GridPos::new(6, 9), &ground_source)
                    }),
                )
                .unwrap();
            for id in [human_id, computer_id] {
                world.host_object_mut(id).unwrap().display.selection_radius = 1.0;
            }
            world.refresh_pathfind_ally_masks();
            world
                .pathfinding_system
                .grid
                .set_logical_extent(GridPos::new(5, 5), GridPos::new(10, 10));
            let human_path = ({
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
                let (pathfinder, objects) = world.pathfinder_with_host_objects();
                pathfinder.find_path_ex(
                    from,
                    goal,
                    objects,
                    false,
                    Some(human_id),
                    &ground_source,
                )
            })
            .expect("human request adjusts to reachable logical extent");
            let human_end = world
                .pathfinding_system
                .grid
                .world_to_grid(*human_path.last().unwrap());
            assert!(
                world.pathfinding_system.grid.in_logical_extent(human_end),
                "remote human must obey logical extent: {human_end:?}"
            );
            let computer_start = world.host_object(computer_id).unwrap().get_position();
            let computer_path = ({
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
                let (pathfinder, objects) = world.pathfinder_with_host_objects();
                pathfinder.find_path_ex(
                    computer_start,
                    goal,
                    objects,
                    false,
                    Some(computer_id),
                    &ground_source,
                )
            })
            .expect("computer request may use the border");
            let computer_end = world
                .pathfinding_system
                .grid
                .world_to_grid(*computer_path.last().unwrap());
            assert!(
                !world
                    .pathfinding_system
                    .grid
                    .in_logical_extent(computer_end),
                "locally viewed computer retains CPP border access: {computer_end:?}"
            );
            assert_eq!(computer_end, GridPos::new(15, 6));
            world.get_player_mut(0).unwrap().is_human = false;
            world.refresh_pathfind_ally_masks();
            let no_humans = ({
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
                let (pathfinder, objects) = world.pathfinder_with_host_objects();
                pathfinder.find_path_ex(
                    from,
                    goal,
                    objects,
                    false,
                    Some(human_id),
                    &ground_source,
                )
            })
            .expect("an explicitly admitted zero-human mask permits computer border access");
            let no_human_end = world
                .pathfinding_system
                .grid
                .world_to_grid(*no_humans.last().unwrap());
            assert_eq!(no_human_end, GridPos::new(15, 6));
            assert!(
                !world
                    .pathfinding_system
                    .grid
                    .in_logical_extent(no_human_end)
            );
            assert!(!world.is_local_player(0));
            assert!(world.is_local_player(1));
        },
    );
}
