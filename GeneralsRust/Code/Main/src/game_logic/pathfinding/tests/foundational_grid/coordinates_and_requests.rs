use super::*;
use crate::game_logic::pathfinding::{PathQuery, Traversal};

#[test]
fn world_to_grid_truncates_toward_zero_like_real_to_int() {
    let g = open_grid(20, 20);
    assert_eq!(
        g.world_to_grid(Vec3::new(19.9, 0.0, 5.0)),
        GridPos::new(1, 0),
        "19.9/10=1.99 → 1, 5/10=0.5 → 0 (round would be 2,1)"
    );
    assert_eq!(
        g.world_to_grid(Vec3::new(20.0, 0.0, 0.0)),
        GridPos::new(2, 0)
    );
    assert_eq!(
        g.world_to_grid(Vec3::new(-19.9, 0.0, -5.1)),
        GridPos::new(-1, 0)
    );
}

#[test]
fn compute_normal_radial_offset_xz_perpendicular() {
    let from = Vec3::new(0.0, 0.0, 0.0);
    let to = Vec3::new(100.0, 0.0, 0.0);
    let obj = Vec3::new(50.0, 0.0, 0.0);
    let p = PathfindingSystem::compute_normal_radial_offset_xz(from, to, obj, 10.0);
    // cross=0 uses fallback normal (1,0) or perpendicular — distance from obj ~ radius
    let d = ((p.x - obj.x).powi(2) + (p.z - obj.z).powi(2)).sqrt();
    assert!((d - 10.0).abs() < 0.01, "offset radius {d}");
}

#[test]
fn tall_building_aircraft_detour_inserts_waypoints() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("TallTower");
    tmpl.add_kind_of(KindOf::Structure);
    tmpl.add_kind_of(KindOf::AircraftPathAround);
    tmpl.add_kind_of(KindOf::Attackable);
    let mut bldg = Object::new(tmpl, ObjectId(1), Team::USA);
    bldg.set_position(Vec3::new(50.0, 0.0, 0.0));
    bldg.display.selection_radius = 25.0;
    objects.admit(bldg.id, bldg);

    let from = Vec3::new(0.0, 40.0, 0.0);
    let to = Vec3::new(100.0, 40.0, 0.0);
    let path = PathfindingSystem::detour_path_around_tall_buildings(&[from, to], objects.read());
    assert!(
        path.len() > 2,
        "expected inserted tall-building waypoints, got {}",
        path.len()
    );
    // Path should not go through building center (within radius).
    for p in &path[1..path.len() - 1] {
        let d = ((p.x - 50.0).powi(2) + (p.z - 0.0).powi(2)).sqrt();
        // inserts are on the radius circle (~45)
        assert!(d + 1e-3 >= 20.0, "waypoint inside building d={d} at {p:?}");
    }
}

/// hq-1dbmo: hover/thrust still run leftover segmentIntersectsTallBuilding.
#[test]
fn hover_aircraft_detour_around_tall_building() {
    use crate::game_logic::{
        KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate,
    };
    use generals_sim::chinook::{ChinookAi, ChinookAiState};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("CommandCenter");
    tmpl.add_kind_of(KindOf::Structure);
    tmpl.add_kind_of(KindOf::AircraftPathAround);
    let mut bldg = Object::new(tmpl, ObjectId(1), Team::USA);
    bldg.set_position(Vec3::new(50.0, 0.0, 0.0));
    bldg.display.selection_radius = 25.0;
    objects.admit(bldg.id, bldg);

    let from = Vec3::new(0.0, 40.0, 0.0);
    let to = Vec3::new(100.0, 40.0, 0.0);
    let mut hover_t = ThingTemplate::new("AmericaChinook");
    hover_t.add_kind_of(KindOf::Aircraft);
    let mut hover = Object::new(hover_t, ObjectId(2), Team::USA);
    hover.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    hover.set_position(from);
    objects.admit(hover.id, hover);
    let path = sys
        .find_path_ex_surfaces(
            from,
            to,
            PathQuery::new(objects.read(), Some(ObjectId(2)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
            true,
            Traversal::new(SURFACE_AIR, false),
        )
        .expect("hover aircraft path").coords();
    assert!(
        path.len() > 2,
        "hover/thrust must still insert tall-building detour, got {}",
        path.len()
    );

    let mut drop_t = ThingTemplate::new("CombatChinook");
    drop_t.add_kind_of(KindOf::Aircraft);
    let mut drop = Object::new(drop_t, ObjectId(3), Team::USA);
    drop.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    drop.set_position(from);
    let mut ai = ChinookAi::new_combat([0.0, 40.0, 0.0]);
    ai.state = ChinookAiState::MoveToCombatDrop;
    ai.combat_drop_target = Some(1);
    drop.aircraft.chinook_ai = Some(Box::new(ai));
    objects.admit(drop.id, drop);
    let ignored = sys
        .find_path_ex_surfaces(
            from,
            to,
            PathQuery::new(objects.read(), Some(ObjectId(3)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
            true,
            Traversal::new(SURFACE_AIR, false),
        )
        .expect("combat-drop path").coords();
    assert_eq!(
        ignored.len(),
        2,
        "getBuildingToNotPathAround must skip the combat-drop goal"
    );
}

#[test]
fn circle_clips_tall_building_nudges_goal() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("TallCC");
    tmpl.add_kind_of(KindOf::Structure);
    tmpl.add_kind_of(KindOf::AircraftPathAround);
    let mut bldg = Object::new(tmpl, ObjectId(9), Team::USA);
    bldg.set_position(Vec3::new(0.0, 0.0, 0.0));
    bldg.display.selection_radius = 30.0;
    objects.admit(bldg.id, bldg);

    let from = Vec3::new(-100.0, 50.0, 0.0);
    let to = Vec3::new(5.0, 50.0, 0.0); // inside building footprint
    let adj = PathfindingSystem::circle_clips_tall_building(from, to, 80.0, objects.read(), None)
        .expect("must clip");
    let d = (adj.x * adj.x + adj.z * adj.z).sqrt();
    // leftover/C++: bounding circle + 2 cells, then perpendicular offset
    assert!(
        d >= 45.0,
        "adjusted goal still inside building d={d} adj={adj:?}"
    );
}

/// C++ PathfindCell::CellType (AIPathfind.h:233-242) on the live host grid.
#[test]
fn host_grid_classifies_water_cliff_impassable() {
    let mut g = open_grid(8, 8);
    g.set_cell_type(GridPos::new(2, 2), PathfindCellType::Water);
    g.set_cell_type(GridPos::new(3, 3), PathfindCellType::Cliff);
    g.set_cell_type(GridPos::new(4, 4), PathfindCellType::Impassable);
    assert_eq!(g.cell_type(GridPos::new(2, 2)), PathfindCellType::Water);
    assert_eq!(g.cell_type(GridPos::new(3, 3)), PathfindCellType::Cliff);
    assert_eq!(
        g.cell_type(GridPos::new(4, 4)),
        PathfindCellType::Impassable
    );
    assert!(
        !g.is_static_blocked(GridPos::new(2, 2)),
        "water is not hard-blocked"
    );
    assert!(
        !g.is_static_blocked(GridPos::new(3, 3)),
        "cliff is not hard-blocked"
    );
    assert!(g.is_static_blocked(GridPos::new(4, 4)));
}

/// C++ Pathfinder::classifyMapCell (AIPathfind.cpp:4491-4521):
/// cliff at top-left, water if any of 4 corners — water wins. No slope gate.
#[test]
fn classify_map_cell_water_wins_over_cliff_no_slope_gate() {
    use PathfindCellType::*;
    assert_eq!(PathfindingGrid::classify_map_cell(false, false, false), Clear);
    assert_eq!(PathfindingGrid::classify_map_cell(true, false, false), Cliff);
    assert_eq!(PathfindingGrid::classify_map_cell(false, true, false), Water);
    assert_eq!(
        PathfindingGrid::classify_map_cell(true, true, false),
        Water,
        "C++ assigns water after cliff so wet cliff-base stays SURFACE_WATER"
    );
}

/// Live find_path_ex must call crate AStarPathfinder (AIPathfind.cpp:6438).
#[test]
fn live_find_path_ex_uses_crate_astar() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let objects = HostObjectStore::new();
    let path = sys
        .find_path_ex(
            Vec3::new(10.0, 0.0, 10.0),
            Vec3::new(80.0, 0.0, 10.0),
            objects.read(),
            false,
            None,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("crate A* open-field path").coords();
    assert!(path.len() >= 2);
    assert!(
        sys.crate_astar.is_some(),
        "crate A* must be wired after first search"
    );
    sys.grid
        .set_cell_type(GridPos::new(5, 1), PathfindCellType::Water);
    let wet = sys
        .find_path_ex(
            Vec3::new(10.0, 0.0, 10.0),
            Vec3::new(80.0, 0.0, 10.0),
            objects.read(),
            false,
            None,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("water-costed crate path").coords();
    assert!(wet.len() >= 2);
    assert_eq!(
        sys.grid.cell_type(GridPos::new(5, 1)),
        PathfindCellType::Water
    );
}

/// C++ Pathfinder::queueForPath / processPathfindQueue (AI.cpp:332-339).
#[test]
fn host_path_queue_defers_until_taken() {
    let mut sys = PathfindingSystem::new(100.0, 100.0);
    sys.queue_path(PendingHostPath {
        unit_id: ObjectId(1),
        start: Vec3::ZERO,
        destination: Vec3::new(50.0, 0.0, 0.0),
        waypoints: Vec::new(),
        aircraft: false,
        surfaces: SURFACE_GROUND,
        is_crusher: false,
        ignore_obstacle: None,
        adjust_destinations: true,
        follow_path_appends: Vec::new(),
    });
    assert_eq!(sys.pending_path_count(), 1);
    let drained = sys.take_pending_paths();
    assert_eq!(drained.len(), 1);
    assert_eq!(sys.pending_path_count(), 0);
}

/// Live assign_unit_path queues when map_loaded (AI.cpp:332-339).
#[test]
fn assign_unit_path_queues_until_next_update() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.add_kind_of(KindOf::Attackable);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let id = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("ranger");
    if let Some(u) = logic.host_object_mut(id) {
        u.movement.max_speed = 20.0;
    }
    logic.force_map_loaded_for_path_test(true);
    assert!(logic.assign_unit_path(id, Vec3::new(80.0, 0.0, 10.0), &[]));
    let unit = logic.host_object(id).expect("unit");
    assert!(
        unit.motion.navigation.waiting_for_path,
        "C++ m_waitingForPath until next frame"
    );
    assert!(
        unit.movement.path.is_empty(),
        "waypoints must not land same frame"
    );
    logic.update();
    let unit = logic.host_object(id).expect("unit after queue");
    assert!(!unit.motion.navigation.waiting_for_path);
    assert!(
        !unit.movement.path.is_empty(),
        "processPathfindQueue must install crate A* path"
    );
    assert!(
        unit.movement.velocity.length() < 1.0,
        "install must accelerate from rest, not charge at max speed ({})",
        unit.movement.velocity.length()
    );
}

#[test]
fn open_ground_move_changes_position() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let origin = Vec3::new(10.0, 0.0, 10.0);
    let id = logic
        .create_object("Ranger", Team::USA, origin)
        .expect("ranger");
    bind_authored_locomotor(logic.host_object_mut(id).unwrap(), "BasicHumanLocomotor");
    logic.force_map_loaded_for_path_test(true);
    assert!(logic.unit_command_move_to(id, Vec3::new(80.0, 0.0, 10.0)));
    logic.update();
    let snap = {
        let unit = logic.host_object(id).expect("after one update");
        format!(
            "wait={} path={:?} target={:?} ai={:?} vel={:?}",
            unit.motion.navigation.waiting_for_path,
            unit.movement.path,
            unit.movement.target_position,
            unit.ai_state(),
            unit.movement.velocity
        )
    };
    for _ in 0..30 {
        logic.update();
    }
    let end = logic.host_object(id).expect("ranger").get_position();
    assert!(
        end.distance(origin) > 1.0,
        "queued move must walk; after one update {snap}; end={end:?}"
    );
}

#[test]
fn attack_order_closes_on_open_ground() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    // C++ WeaponSet::getAbleToAttackSpecificObject validates the authored
    // Weapon.ini weapon before an attack order can begin.
    tmpl.add_kind_of(KindOf::Infantry).set_health(100.0);
    tmpl.set_primary_weapon_name(crate::game_logic::weapon_bootstrap::RANGER_PRIMARY_WEAPON);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let origin = Vec3::new(10.0, 0.0, 10.0);
    let id = logic
        .create_object("Ranger", Team::USA, origin)
        .expect("ranger");
    let victim = logic
        .create_object("Ranger", Team::GLA, Vec3::new(90.0, 0.0, 10.0))
        .expect("victim");
    bind_authored_locomotor(logic.host_object_mut(id).unwrap(), "BasicHumanLocomotor");
    if let Some(unit) = logic.host_object_mut(id) {
        unit.armament.weapon = Some(Weapon {
            range: 15.0,
            damage: 10.0,
            can_target_ground: true,
            ..Weapon::default()
        });
    }
    logic.force_map_loaded_for_path_test(true);
    assert!(
        logic
            .unit_command_attack(id, victim)
            .expect("valid attack command fixture")
    );
    for _ in 0..40 {
        logic.update();
    }
    let unit = logic.host_object(id).expect("ranger");
    let end = unit.get_position();
    assert_eq!(unit.ai_state(), AIState::Attacking);
    assert!(
        end.distance(origin) > 1.0,
        "attack out of range must chase, end={end:?}"
    );
}

#[test]
fn stop_drops_a_move_held_through_stun() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let id = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("ranger");
    if let Some(unit) = logic.host_object_mut(id) {
        unit.motion.shock.stun_frames = 20;
    }
    assert!(logic.unit_command_move_to_moving(id, Vec3::new(80.0, 0.0, 10.0)));
    assert!(logic.host_object(id).unwrap().motion.navigation.pending_move.is_some());
    assert_eq!(logic.unit_command_stop(id).expect("result"), true);
    let unit = logic.host_object(id).expect("stopped");
    assert!(unit.motion.navigation.pending_move.is_none());
    assert!(unit.movement.path.is_empty());
    assert!(unit.movement.target_position.is_none());
}

#[test]
fn attack_in_range_damages_the_target() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry).set_health(100.0);
    tmpl.set_primary_weapon_name(crate::game_logic::weapon_bootstrap::RANGER_PRIMARY_WEAPON);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let id = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("ranger");
    let victim = logic
        .create_object("Ranger", Team::GLA, Vec3::new(25.0, 0.0, 10.0))
        .expect("victim");
    if let Some(unit) = logic.host_object_mut(id) {
        unit.armament.weapon = Some(Weapon {
            range: 40.0,
            damage: 40.0,
            reload_time: 0.1,
            pre_attack_delay: 0.0,
            projectile_speed: 0.0,
            can_target_ground: true,
            ..Weapon::default()
        });
    }
    let before = logic.host_object(victim).expect("victim").active_body_ledger.health.current;
    assert!(
        logic
            .unit_command_attack(id, victim)
            .expect("valid attack command fixture")
    );
    // Observe a bounded firing interval: enough for the 0.1s reload weapon to
    // hit, but not enough to kill the 100 HP victim and remove it from the
    // live object list.
    for _ in 0..8 {
        logic.update();
    }
    let after = logic.host_object(victim).expect("victim").active_body_ledger.health.current;
    assert!(
        after < before,
        "in-range attack must deal damage, before={before} after={after}"
    );
}

#[test]
fn stop_prevents_further_attack_damage() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry).set_health(100.0);
    tmpl.set_primary_weapon_name(crate::game_logic::weapon_bootstrap::RANGER_PRIMARY_WEAPON);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let id = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("ranger");
    let victim = logic
        .create_object("Ranger", Team::GLA, Vec3::new(25.0, 0.0, 10.0))
        .expect("victim");
    if let Some(unit) = logic.host_object_mut(id) {
        unit.armament.weapon = Some(Weapon {
            range: 40.0,
            damage: 40.0,
            reload_time: 0.1,
            pre_attack_delay: 0.0,
            projectile_speed: 0.0,
            can_target_ground: true,
            ..Weapon::default()
        });
    }
    assert!(
        logic
            .unit_command_attack(id, victim)
            .expect("valid attack command fixture")
    );
    for _ in 0..8 {
        logic.update();
    }
    let mid = logic.host_object(victim).expect("victim").active_body_ledger.health.current;
    assert!(mid < 100.0, "attack must land before stop, health={mid}");
    assert_eq!(logic.unit_command_stop(id).expect("result"), true);
    for _ in 0..40 {
        logic.update();
    }
    let after = logic.host_object(victim).expect("victim").active_body_ledger.health.current;
    assert_eq!(after, mid, "stop must halt further damage");
}

#[test]
fn assign_shared_group_paths_uses_one_spine() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // C++ findGroundPath refuses group queries until m_isMapReady is true.
    logic.force_map_loaded_for_path_test(true);
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let a = logic
        .create_object("Ranger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("a");
    let b = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("b");
    // CPP AIGroup updates each pathfind goal only when AIUpdate has an active
    // ground locomotor (AIGroup.cpp:490; AIUpdate.cpp:2339-2380).
    for id in [a, b] {
        if let Some(u) = logic.host_object_mut(id) {
            u.movement.max_speed = 20.0;
            u.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
            u.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
        }
    }
    let dest = Vec3::new(80.0, 0.0, 0.0);
    let goals = vec![(a, dest), (b, dest + Vec3::new(0.0, 0.0, 10.0))];
    assert!(logic.assign_shared_group_paths(&goals, dest));
    let pa = logic.host_object(a).unwrap().movement.path.clone();
    let pb = logic.host_object(b).unwrap().movement.path.clone();
    assert!(!pa.is_empty() && !pb.is_empty());
    assert_eq!(
        pa.last().copied().unwrap(),
        dest,
        "leader last waypoint is destination"
    );
    assert_eq!(
        pb.last().copied().unwrap().z,
        10.0,
        "follower last waypoint is slot"
    );
    let leader = logic.host_object(a).unwrap();
    assert!(leader.motion.navigation.is_final_goal);
    assert_ne!(
        leader.motion.navigation.pathfind_goal_cell,
        (-1, -1),
        "a group install has no requestPath, so it must set the flag itself"
    );
}

#[test]
fn group_march_request_path_clears_safe_and_skips_parachute() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.force_map_loaded_for_path_test(true);
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let safe = logic
        .create_object("Ranger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("safe");
    let chute = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("chute");
    // CPP's AIGroup updateGoal guard requires the active ground locomotor;
    // the second member remains a parachute order after the group request.
    if let Some(u) = logic.host_object_mut(safe) {
        u.motion.navigation.is_safe_path = true;
        u.motion.navigation.is_attack_path = true;
        u.motion.navigation.is_approach_path = true;
        u.motion.navigation.is_final_goal = false;
        u.movement.max_speed = 20.0;
        u.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
        u.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    }
    if let Some(u) = logic.host_object_mut(chute) {
        u.set_status_parachuting(true);
        u.motion.navigation.is_final_goal = true;
        u.movement.max_speed = 20.0;
        u.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
        u.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    }
    let dest = Vec3::new(80.0, 0.0, 0.0);
    assert!(logic.assign_shared_group_paths(
        &[(safe, dest), (chute, dest + Vec3::new(0.0, 0.0, 10.0))],
        dest,
    ));
    let safe_u = logic.host_object(safe).unwrap();
    assert!(!safe_u.motion.navigation.is_safe_path);
    assert!(!safe_u.motion.navigation.is_attack_path);
    assert!(!safe_u.motion.navigation.is_approach_path);
    assert!(safe_u.motion.navigation.is_final_goal);
    assert_ne!(safe_u.motion.navigation.pathfind_goal_cell, (-1, -1));
    let chute_u = logic.host_object(chute).unwrap();
    assert!(!chute_u.motion.navigation.is_final_goal);
    assert_eq!(chute_u.motion.navigation.pathfind_goal_cell, (-1, -1));
}
