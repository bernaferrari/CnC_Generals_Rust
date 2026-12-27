use super::super::*;

fn open_grid(w: i32, h: i32) -> PathfindingGrid {
    PathfindingGrid::new(w as f32 * 10.0, h as f32 * 10.0, 10.0)
}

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
    bldg.selection_radius = 25.0;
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
    bldg.selection_radius = 25.0;
    objects.admit(bldg.id, bldg);

    let from = Vec3::new(0.0, 40.0, 0.0);
    let to = Vec3::new(100.0, 40.0, 0.0);
    let mut hover_t = ThingTemplate::new("AmericaChinook");
    hover_t.add_kind_of(KindOf::Aircraft);
    let mut hover = Object::new(hover_t, ObjectId(2), Team::USA);
    hover.loco_appearance = LocomotorAppearance::Hover;
    hover.set_position(from);
    objects.admit(hover.id, hover);
    let path = sys
        .find_path_ex_surfaces(
            from,
            to,
            objects.read(),
            true,
            SURFACE_AIR,
            false,
            Some(ObjectId(2)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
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
    drop.loco_appearance = LocomotorAppearance::Hover;
    drop.set_position(from);
    let mut ai = ChinookAi::new_combat([0.0, 40.0, 0.0]);
    ai.state = ChinookAiState::MoveToCombatDrop;
    ai.combat_drop_target = Some(1);
    drop.chinook_ai = Some(Box::new(ai));
    objects.admit(drop.id, drop);
    let ignored = sys
        .find_path_ex_surfaces(
            from,
            to,
            objects.read(),
            true,
            SURFACE_AIR,
            false,
            Some(ObjectId(3)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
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
    bldg.selection_radius = 30.0;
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
    logic.templates.insert("Ranger".into(), tmpl);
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
        unit.waiting_for_path,
        "C++ m_waitingForPath until next frame"
    );
    assert!(
        unit.movement.path.is_empty(),
        "waypoints must not land same frame"
    );
    logic.update();
    let unit = logic.host_object(id).expect("unit after queue");
    assert!(!unit.waiting_for_path);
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

/// C++ AIUpdate movement needs a current locomotor (isDoingGroundMovement,
/// AIUpdate.cpp:2339-2380); a template without one cannot walk.
fn bind_authored_locomotor(unit: &mut crate::game_logic::Object, name: &str) {
    use crate::game_logic::locomotor_bootstrap::{
        apply_host_locomotor_binding, fixture_locomotor_binding,
    };
    let binding = fixture_locomotor_binding(name).expect("authored fixture locomotor");
    unit.locomotor_set_names = vec![name.to_owned()];
    unit.cur_locomotor_name = Some(name.to_owned());
    apply_host_locomotor_binding(unit, &binding);
}

#[test]
fn open_ground_move_changes_position() {
    use crate::game_logic::{GameLogic, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.templates.insert("Ranger".into(), tmpl);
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
            unit.waiting_for_path,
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
    logic.templates.insert("Ranger".into(), tmpl);
    let origin = Vec3::new(10.0, 0.0, 10.0);
    let id = logic
        .create_object("Ranger", Team::USA, origin)
        .expect("ranger");
    let victim = logic
        .create_object("Ranger", Team::GLA, Vec3::new(90.0, 0.0, 10.0))
        .expect("victim");
    bind_authored_locomotor(logic.host_object_mut(id).unwrap(), "BasicHumanLocomotor");
    if let Some(unit) = logic.host_object_mut(id) {
        unit.weapon = Some(Weapon {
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
    logic.templates.insert("Ranger".into(), tmpl);
    let id = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("ranger");
    if let Some(unit) = logic.host_object_mut(id) {
        unit.shock.stun_frames = 20;
    }
    assert!(logic.unit_command_move_to_moving(id, Vec3::new(80.0, 0.0, 10.0)));
    assert!(logic.host_object(id).unwrap().pending_move.is_some());
    assert_eq!(logic.unit_command_stop(id).expect("result"), true);
    let unit = logic.host_object(id).expect("stopped");
    assert!(unit.pending_move.is_none());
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
    logic.templates.insert("Ranger".into(), tmpl);
    let id = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("ranger");
    let victim = logic
        .create_object("Ranger", Team::GLA, Vec3::new(25.0, 0.0, 10.0))
        .expect("victim");
    if let Some(unit) = logic.host_object_mut(id) {
        unit.weapon = Some(Weapon {
            range: 40.0,
            damage: 40.0,
            reload_time: 0.1,
            pre_attack_delay: 0.0,
            projectile_speed: 0.0,
            can_target_ground: true,
            ..Weapon::default()
        });
    }
    let before = logic.host_object(victim).expect("victim").health.current;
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
    let after = logic.host_object(victim).expect("victim").health.current;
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
    logic.templates.insert("Ranger".into(), tmpl);
    let id = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("ranger");
    let victim = logic
        .create_object("Ranger", Team::GLA, Vec3::new(25.0, 0.0, 10.0))
        .expect("victim");
    if let Some(unit) = logic.host_object_mut(id) {
        unit.weapon = Some(Weapon {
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
    let mid = logic.host_object(victim).expect("victim").health.current;
    assert!(mid < 100.0, "attack must land before stop, health={mid}");
    assert_eq!(logic.unit_command_stop(id).expect("result"), true);
    for _ in 0..40 {
        logic.update();
    }
    let after = logic.host_object(victim).expect("victim").health.current;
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
    logic.templates.insert("Ranger".into(), tmpl);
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
            u.cur_locomotor_name = Some("BasicHumanLocomotor".into());
            u.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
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
    assert!(leader.is_final_goal);
    assert_ne!(
        leader.pathfind_goal_cell,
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
    logic.templates.insert("Ranger".into(), tmpl);
    let safe = logic
        .create_object("Ranger", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("safe");
    let chute = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("chute");
    // CPP's AIGroup updateGoal guard requires the active ground locomotor;
    // the second member remains a parachute order after the group request.
    if let Some(u) = logic.host_object_mut(safe) {
        u.is_safe_path = true;
        u.is_attack_path = true;
        u.is_approach_path = true;
        u.is_final_goal = false;
        u.movement.max_speed = 20.0;
        u.cur_locomotor_name = Some("BasicHumanLocomotor".into());
        u.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    }
    if let Some(u) = logic.host_object_mut(chute) {
        u.set_status_parachuting(true);
        u.is_final_goal = true;
        u.movement.max_speed = 20.0;
        u.cur_locomotor_name = Some("BasicHumanLocomotor".into());
        u.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    }
    let dest = Vec3::new(80.0, 0.0, 0.0);
    assert!(logic.assign_shared_group_paths(
        &[(safe, dest), (chute, dest + Vec3::new(0.0, 0.0, 10.0))],
        dest,
    ));
    let safe_u = logic.host_object(safe).unwrap();
    assert!(!safe_u.is_safe_path);
    assert!(!safe_u.is_attack_path);
    assert!(!safe_u.is_approach_path);
    assert!(safe_u.is_final_goal);
    assert_ne!(safe_u.pathfind_goal_cell, (-1, -1));
    let chute_u = logic.host_object(chute).unwrap();
    assert!(!chute_u.is_final_goal);
    assert_eq!(chute_u.pathfind_goal_cell, (-1, -1));
}

#[test]
fn cliff_pinch_converts_clear_neighbors() {
    let mut g = open_grid(8, 8);
    g.set_cell_type(GridPos::new(4, 4), PathfindCellType::Cliff);
    g.pinch_tighten_cliffs();
    assert_eq!(g.cell_type(GridPos::new(4, 5)), PathfindCellType::Cliff);
    assert!(
        g.is_pinched(GridPos::new(4, 6))
            || g.cell_type(GridPos::new(4, 5)) == PathfindCellType::Cliff
    );
}

#[test]
fn terrain_zones_split_on_water() {
    let mut g = open_grid(8, 8);
    for y in 0..8 {
        g.set_cell_type(GridPos::new(4, y), PathfindCellType::Water);
    }
    g.rebuild_terrain_zones();
    let a = g.terrain_zone(GridPos::new(1, 4));
    let b = g.terrain_zone(GridPos::new(6, 4));
    assert_ne!(a, 0);
    assert_ne!(b, 0);
    assert_ne!(a, b, "water must split terrain zones");
    let from = g.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(!g.quick_path_exists_for_ui(from, to));
}

#[test]
fn terrain_zones_ignore_structure_obstacles() {
    let mut g = open_grid(8, 8);
    for y in 0..8 {
        g.set_cell_type(GridPos::new(4, y), PathfindCellType::Obstacle);
    }
    g.rebuild_terrain_zones();
    let from = g.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(g.quick_path_exists_for_ui(from, to));
}

#[test]
fn bridge_deck_classifies_layer_not_flatten() {
    // C++ PathfindLayer: deck CLEAR on its layer, river under stays Water,
    // sides BRIDGE_IMPASSABLE, destroy closes the layer only.
    let mut g = open_grid(12, 12);
    for y in 4..=6 {
        for x in 3..8 {
            g.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    let from_l = Vec3::new(20.0, 20.0, 40.0);
    let from_r = Vec3::new(20.0, 20.0, 60.0);
    let to_l = Vec3::new(90.0, 20.0, 40.0);
    let to_r = Vec3::new(90.0, 20.0, 60.0);
    g.stamp_bridge_deck(
        from_l,
        from_r,
        to_l,
        to_r,
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let layer = g.first_bridge_layer_id().expect("bridge layer");
    let deck = GridPos::new(5, 5);
    assert_eq!(
        g.cell_type(deck),
        PathfindCellType::Water,
        "must not flatten deck onto ground"
    );
    assert_eq!(
        g.layer_cell_type(layer, deck),
        Some(PathfindCellType::Clear)
    );
    let side = GridPos::new(5, 3);
    assert_eq!(
        g.layer_cell_type(layer, side),
        Some(PathfindCellType::BridgeImpassable)
    );
    g.stamp_bridge_deck(
        from_l,
        from_r,
        to_l,
        to_r,
        true,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(
        g.cell_type(deck),
        PathfindCellType::Water,
        "destroyed deck must not slab the river"
    );
    assert_eq!(
        g.layer_cell_type(layer, deck),
        Some(PathfindCellType::BridgeImpassable)
    );
    assert_eq!(g.ground_connect_layer(deck), 0);
}

#[test]
fn low_overpass_stamps_ground_bridge_impassable() {
    let mut g = open_grid(12, 12);
    g.stamp_bridge_deck(
        Vec3::new(20.0, 0.0, 40.0),
        Vec3::new(20.0, 0.0, 60.0),
        Vec3::new(90.0, 0.0, 40.0),
        Vec3::new(90.0, 0.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(
        g.cell_type(GridPos::new(5, 5)),
        PathfindCellType::BridgeImpassable
    );
    assert!(g.is_static_blocked(GridPos::new(5, 5)));
}

#[test]
fn long_chassis_reaches_a_low_bridge_from_either_bank_without_clipping_its_rails() {
    use crate::game_logic::{HostGeometryType, KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    use generals_sim::world_rules::MotionRules;
    let mut grid = open_grid(30, 20);
    let stamp = |grid: &mut PathfindingGrid, height, destroyed| {
        grid.stamp_bridge_deck(
            Vec3::new(100., height, 60.), Vec3::new(100., height, 140.),
            Vec3::new(200., height, 60.), Vec3::new(200., height, 140.),
            destroyed, &PathfindingGround::Flat(0.),
        );
    };
    stamp(&mut grid, 3., false);
    let layer = grid.first_bridge_layer_id().unwrap();
    let ground = PathfindLayerEnum::Ground as u8;
    let mut template = ThingTemplate::new("BridgeDozer");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    template.geometry_info.authored = true;
    template.geometry_info.geom_type = HostGeometryType::Box;
    template.geometry_info.major_radius = 17.;
    template.geometry_info.minor_radius = 10.;
    let mut mover = Object::new(template, ObjectId(85), Team::USA);
    mover.loco_appearance = LocomotorAppearance::Treads;
    mover.pathfind_layer = ground;
    let march = |grid: &PathfindingGrid, mover: &Object, a, b| {
        grid.march_contact(mover, a, b, MotionRules::Enhanced)
    };
    for (bank, sign) in [(100_f32, 1_f32), (200., -1.)] {
        let at = |distance: f32| Vec3::new(bank + sign * distance, 0., 100.);
        let nose = grid.world_to_grid(at(5.));
        assert_eq!(grid.cell_type(nose), PathfindCellType::BridgeImpassable);
        assert_eq!(grid.layer_cell_type(layer, nose), Some(PathfindCellType::Clear));
        assert_eq!(grid.ground_connect_layer(grid.world_to_grid(at(-5.))), layer);
        mover.set_position(at(-18.));
        mover.set_orientation(if sign > 0. { 0. } else { std::f32::consts::PI });
        mover.movement.path = PathRoute::from_layered(
            vec![at(-45.), at(-5.), at(25.).with_y(3.)], vec![ground, ground, layer],
        );
        mover.movement.path_cursor = mover.movement.path.cursor_at_ordinal(1);
        // The nose crosses the stamp two units before center admission.
        assert!(!grid.object_interacts_with_bridge_layer(at(-18.), 10., ground, layer));
        assert!(march(&grid, &mover, at(-18.), at(-16.)).is_none());
        assert!(march(&grid, &mover, at(-16.), at(-14.)).is_none());
        assert!(grid.object_interacts_with_bridge_layer(at(-14.), 10., ground, layer));
        mover.movement.path_cursor.advance(&mover.movement.path);
        assert!(march(&grid, &mover, at(-18.), at(-16.)).is_none());

        let mut broken = grid.clone();
        stamp(&mut broken, 3., true);
        assert!(march(&broken, &mover, at(-18.), at(-16.)).is_some());
        let mut blocked = grid.clone();
        blocked.set_cell_type(nose, PathfindCellType::Obstacle);
        assert!(march(&blocked, &mover, at(-18.), at(-16.)).is_some());
        mover.movement.clear_path();
        assert!(march(&grid, &mover, at(-18.), at(-16.)).is_some());
    }

    // A route naming a bridge never grants access through its side wall.
    let from = Vec3::new(150., 0., 32.);
    let to = from + Vec3::Z * 2.;
    mover.set_position(from);
    mover.set_orientation(-std::f32::consts::FRAC_PI_2);
    mover.movement.path = PathRoute::from_layered(
        vec![from, Vec3::new(150., 3., 100.)], vec![ground, layer],
    );
    mover.movement.path_cursor = mover.movement.path.cursor_at_ordinal(1);
    assert!(march(&grid, &mover, from, to).is_some());
    let mut high = open_grid(30, 20);
    stamp(&mut high, 30., false);
    mover.movement.clear_path();
    assert!(march(&high, &mover, from, from + Vec3::Z * 130.).is_none());
}

#[test]
fn classified_bridge_layer_hops_across_river() {
    let mut sys = PathfindingSystem::new(120.0, 120.0);
    for y in 0..12 {
        for x in 3..8 {
            sys.grid
                .set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    sys.grid.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let objects = HostObjectStore::new();
    let from = sys.grid.grid_to_world(
        GridPos::new(1, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = sys.grid.grid_to_world(
        GridPos::new(10, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path = sys.find_path(
        from,
        to,
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        path.as_ref().map(|p| p.coords().len() >= 2).unwrap_or(false),
        "crate A* must hop the classified deck across water"
    );
}

#[test]
fn path_zone_spans_keep_row_major_ids_across_split_runs() {
    let mut grid = open_grid(5, 3);
    for (x, y) in [(2, 0), (0, 1), (2, 1), (3, 1), (3, 2)] {
        grid.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
    }
    grid.rebuild_path_zones();
    assert_eq!(grid.path_zones, [1, 1, 2, 3, 3, 4, 1, 2, 2, 3, 1, 1, 1, 2, 3]);
}

/// hq-z66hi: rally/dozer zone gate must honor bridge connectLayer.
#[test]
fn connect_layer_merges_zones_across_river() {
    let mut g = open_grid(12, 12);
    for y in 0..12 {
        for x in 3..8 {
            g.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    g.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    g.rebuild_terrain_zones();
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(1, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(10, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        g.quick_path_exists(from, to),
        "clientSafeQuickDoesPathExist must join banks via connectLayer"
    );
    assert!(
        g.quick_path_exists_for_ui(from, to),
        "ForUI effectiveTerrainZone still applies hierarchical bridge merge"
    );
    g.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        true,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    g.rebuild_terrain_zones();
    g.rebuild_path_zones();
    assert!(
        !g.quick_path_exists(from, to),
        "destroyed deck must drop ground connect and split banks"
    );
}

/// hq-nya50: findBrokenBridge returns the destroyed span that joins the banks.
#[test]
fn find_broken_bridge_returns_destroyed_connecting_span() {
    let mut g = open_grid(12, 12);
    for y in 0..12 {
        for x in 3..8 {
            g.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    let from_l = Vec3::new(20.0, 20.0, 40.0);
    let from_r = Vec3::new(20.0, 20.0, 60.0);
    let to_l = Vec3::new(90.0, 20.0, 40.0);
    let to_r = Vec3::new(90.0, 20.0, 60.0);
    g.stamp_bridge_deck(
        from_l,
        from_r,
        to_l,
        to_r,
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    g.bind_bridge_layer_object_id(from_l, from_r, to_l, to_r, 42);
    g.rebuild_terrain_zones();
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(1, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(10, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(g.find_broken_bridge(from, to).is_none());

    g.stamp_bridge_deck(
        from_l,
        from_r,
        to_l,
        to_r,
        true,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    g.bind_bridge_layer_object_id(from_l, from_r, to_l, to_r, 42);
    g.rebuild_terrain_zones();
    g.rebuild_path_zones();
    assert_eq!(
        g.find_broken_bridge(from, to),
        Some(ObjectId(42)),
        "destroyed layer that connects the two banks must return the span id"
    );
    assert!(
        g.find_broken_bridge(from, from).is_none(),
        "same-zone hop must not pick a bridge"
    );
}

/// hq-54w0z: dest on a deck stays on the deck (not snapped to the riverbank).
#[test]
fn adjust_destination_keeps_bridge_deck() {
    let mut g = open_grid(12, 12);
    for y in 4..=6 {
        for x in 3..8 {
            g.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    g.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let dest = GridPos::new(5, 5);
    let world = g.grid_to_world(
        dest,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let on_deck = Vec3::new(world.x, 20.0, world.z);
    let layer = g.layer_for_destination(
        on_deck,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_ne!(
        layer,
        PathfindLayerEnum::Ground,
        "deck click must pick the span"
    );
    let snapped = g
        .adjust_destination_on_layer(
            dest,
            SURFACE_GROUND,
            false,
            400,
            None,
            0,
            layer,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("deck dest");
    assert_eq!(snapped, dest, "must not spiral off the Clear deck cell");
    let bank = g.adjust_destination_ex(
        dest,
        SURFACE_GROUND,
        false,
        400,
        None,
        0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_ne!(
        bank,
        Some(dest),
        "ground-only adjust still refuses Water under the span"
    );
}

/// hq-tg3cs: deck traffic must not stamp the roadbed under the span.
#[test]
fn deck_occupancy_does_not_block_roadbed() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(12, 12);
    g.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let deck = GridPos::new(5, 5);
    let world = g.grid_to_world(
        deck,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let layer = g.layer_for_destination(
        Vec3::new(world.x, 20.0, world.z),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_ne!(layer, PathfindLayerEnum::Ground);

    let mut objects = HostObjectStore::new();
    let mut deck_t = ThingTemplate::new("Humvee");
    deck_t.add_kind_of(KindOf::Vehicle);
    let mut on_deck = Object::new(deck_t, ObjectId(10), Team::USA);
    on_deck.set_position(Vec3::new(world.x, 20.0, world.z));
    // C++ Object::setLayer places the deck unit on the bridge layer.
    on_deck.pathfind_layer = layer as u8;
    on_deck.selection_radius = 1.0;
    on_deck.owner_player_id = Some(1);
    objects.admit(on_deck.id, on_deck);
    g.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );

    assert!(
        !g.is_blocked(deck),
        "mid-span deck unit must not set ground dynamic_bits"
    );
    // A player-0 searcher in the far corner observes the enemy occupants.
    let mut seeker = Object::new(ThingTemplate::new("Searcher"), ObjectId(50), Team::USA);
    seeker.owner_player_id = Some(0);
    seeker.set_position(Vec3::new(115.0, 0.0, 115.0));
    objects.admit(seeker.id, seeker);
    g.bind_query_occupants(objects.read(), Some(ObjectId(50)));
    g.query_layer = PathfindLayerEnum::Ground as u8;
    assert_eq!(
        g.occupancy_extra_cost(deck, false),
        0,
        "roadbed under the span must ignore deck occupancy"
    );
    g.query_layer = layer as u8;
    assert_eq!(
        g.occupancy_extra_cost(deck, false),
        u32::MAX / 8,
        "same XZ on the deck still occupies the layer"
    );

    let mut ground_t = ThingTemplate::new("Battlemaster");
    ground_t.add_kind_of(KindOf::Vehicle);
    let mut on_ground = Object::new(ground_t, ObjectId(11), Team::China);
    on_ground.set_position(Vec3::new(world.x, 0.0, world.z));
    on_ground.selection_radius = 1.0;
    on_ground.owner_player_id = Some(2);
    objects.admit(on_ground.id, on_ground);
    g.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );

    g.bind_query_occupants(objects.read(), Some(ObjectId(50)));
    g.query_layer = PathfindLayerEnum::Ground as u8;
    assert_eq!(
        g.occupancy_extra_cost(deck, false),
        u32::MAX / 8,
        "ground unit still occupies the roadbed"
    );
    g.query_layer = layer as u8;
    assert_eq!(
        g.occupancy_extra_cost(deck, false),
        u32::MAX / 8,
        "deck unit still occupies the layer after ground stamp"
    );
}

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
    tmpl.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    tmpl.geometry_info.major_radius = 25.0;
    tmpl.geometry_info.authored = true;
    let mut tank = Object::new(tmpl, ObjectId(1), Team::China);
    tank.set_position(Vec3::new(50.0, 0.0, 50.0));
    tank.selection_radius = 25.0;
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
    a.object_type = ObjectType::Aircraft;
    a.loco_appearance = LocomotorAppearance::Hover;
    a.cur_locomotor_name = Some("TestHoverLocomotor".into());
    a.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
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
    b.object_type = ObjectType::Aircraft;
    b.loco_appearance = LocomotorAppearance::Hover;
    b.cur_locomotor_name = Some("TestHoverLocomotor".into());
    b.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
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
            SURFACE_AIR,
            false,
            400,
            Some(0),
            0,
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
    a.object_type = ObjectType::Aircraft;
    a.loco_appearance = LocomotorAppearance::Hover;
    a.cur_locomotor_name = Some("TestHoverLocomotor".into());
    a.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    a.status.airborne_target = true;
    a.set_position(Vec3::new(20.0, 40.0, 200.0));
    a.movement.target_position = Some(dest);
    a.selection_radius = 8.0;
    objects.admit(a.id, a);

    let mut tmpl_b = ThingTemplate::new("AmericaVehicleComanche");
    tmpl_b.add_kind_of(KindOf::Aircraft);
    tmpl_b.add_kind_of(KindOf::Vehicle);
    let mut b = Object::new(tmpl_b, ObjectId(22), Team::USA);
    b.object_type = ObjectType::Aircraft;
    b.loco_appearance = LocomotorAppearance::Hover;
    b.cur_locomotor_name = Some("TestHoverLocomotor".into());
    b.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    b.status.airborne_target = true;
    b.set_position(Vec3::new(30.0, 40.0, 190.0));
    b.selection_radius = 8.0;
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
        target,
        8.0,
        SURFACE_AIR,
        false,
        8.0,
        5.0,
        150.0,
        0.0,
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
        car.crushable_level = 1;
        car.crusher_level = 0;
        car.owner_player_id = Some(1);
        car.selection_radius = 4.0;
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
    tank.crusher_level = 2;
    tank.crushable_level = 2;
    tank.owner_player_id = Some(0);
    objects.admit(tank.id, tank);

    let start = Vec3::new(10.0, 0.0, 50.0);
    let goal = Vec3::new(150.0, 0.0, 50.0);
    let crushed = sys
        .find_path_ex_surfaces(
            start,
            goal,
            objects.read(),
            false,
            SURFACE_GROUND,
            true,
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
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
    inf.crusher_level = 0;
    inf.owner_player_id = Some(0);
    objects.admit(inf.id, inf);
    objects.remove(&ObjectId(1));
    sys.note_logic_frame(1);
    let walked = sys
        .find_path_ex_surfaces(
            start,
            goal,
            objects.read(),
            false,
            SURFACE_GROUND,
            false,
            Some(ObjectId(2)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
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
        car.crushable_level = 1;
        car.crusher_level = 0;
        car.owner_player_id = Some(1);
        car.selection_radius = 4.0;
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
    tank.crusher_level = 2;
    tank.crushable_level = 2;
    tank.owner_player_id = Some(0);
    objects.admit(tank.id, tank);

    let start = Vec3::new(10.0, 0.0, 50.0);
    let goal = Vec3::new(150.0, 0.0, 50.0);
    let path = sys
        .find_path_ex_surfaces(
            start,
            goal,
            objects.read(),
            false,
            SURFACE_GROUND,
            true,
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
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

/// hq-bw35t: attack / requestPath must not fail-open through sealed walls.
#[test]
fn attack_and_request_path_fail_closed_through_walls() {
    use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    for y in 0..20 {
        sys.grid
            .set_cell_type(GridPos::new(10, y), PathfindCellType::Impassable);
    }
    let objects = HostObjectStore::new();
    let from = Vec3::new(20.0, 0.0, 50.0);
    let to = Vec3::new(150.0, 0.0, 50.0);
    let crosses_wall = |system: &PathfindingSystem, path: &[Vec3]| {
        path.windows(2).any(|w| {
            let a = system.grid.world_to_grid(w[0]);
            let b = system.grid.world_to_grid(w[1]);
            (a.x - 10) * (b.x - 10) <= 0 && (a.x != 10 || b.x != 10)
                || system.grid.cell_type(a) == PathfindCellType::Impassable
                || system.grid.cell_type(b) == PathfindCellType::Impassable
        })
    };
    if let Some(p) = sys.find_path_ex_surfaces(
        from,
        to,
        objects.read(),
        false,
        SURFACE_GROUND,
        false,
        None,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ) {
        assert!(
            !crosses_wall(&sys, &p.coords()),
            "A* must not walk Impassable, path={p:?}"
        );
    }
    if let Some(p) = sys.find_attack_firing_position(
        from,
        to,
        50.0,
        objects.read(),
        false,
        None,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ) {
        assert!(
            !crosses_wall(&sys, &p.coords()),
            "findAttackPath must not install a through-wall march, path={p:?}"
        );
        assert!(
            !(p.coords().len() == 2 && (p.coords()[1] - to).length() < 1.0),
            "must not fail-open start→goal through the wall"
        );
    }

    let mut logic = GameLogic::new();
    // GameLogic grids are centered at (-w/2,-h/2): derive the wall column from
    // the LIVE grid so it truly separates start and goal cells.
    let wall_x = {
        let grid = &logic.pathfinding_system.grid;
        let start_cell = grid.world_to_grid(from);
        let goal_cell = grid.world_to_grid(to);
        let wx = (start_cell.x + goal_cell.x) / 2;
        assert!(
            start_cell.x < wx && wx < goal_cell.x,
            "wall column {wx} must sit between start cell {start_cell:?} and goal cell {goal_cell:?}"
        );
        wx
    };
    for y in 0..logic.pathfinding_system.grid.height() {
        logic
            .pathfinding_system
            .grid
            .set_cell_type(GridPos::new(wall_x, y), PathfindCellType::Impassable);
    }
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let id = ObjectId(7);
    let mut unit = Object::new(tmpl, id, Team::USA);
    unit.set_position(from);
    logic.objects.admit(id, unit);
    let ok = logic.request_object_path(id, to);
    let unit = logic.objects.get(&id).expect("unit");
    if ok {
        let path = unit.movement.path.coords();
        let through = path.windows(2).any(|w| {
            let a = logic.pathfinding_system.grid.world_to_grid(w[0]);
            let b = logic.pathfinding_system.grid.world_to_grid(w[1]);
            (a.x - wall_x) * (b.x - wall_x) <= 0 && (a.x != wall_x || b.x != wall_x)
                || logic.pathfinding_system.grid.cell_type(a) == PathfindCellType::Impassable
                || logic.pathfinding_system.grid.cell_type(b) == PathfindCellType::Impassable
        });
        assert!(
            !through,
            "requestPath must not march through the wall: {path:?}"
        );
    }
}

/// A loaded map snaps a disconnected click to the reachable source zone.
#[test]
fn blocked_route_does_not_walk_the_click() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.templates.insert("Ranger".into(), tmpl);
    let from = Vec3::new(20.0, 0.0, 50.0);
    let to = Vec3::new(150.0, 0.0, 50.0);
    let id = logic
        .create_object("Ranger", Team::USA, from)
        .expect("ranger");
    let scatter = logic
        .create_object("Ranger", Team::USA, from)
        .expect("scatter");
    let tight = logic
        .create_object("Ranger", Team::USA, from)
        .expect("tighten");
    let stun = logic
        .create_object("Ranger", Team::USA, from)
        .expect("stun");
    // These orders exercise ground Pathfinder requests, which in CPP require
    // an AIUpdate with a live ground locomotor before updateGoal can stamp.
    for unit_id in [id, scatter, tight, stun] {
        if let Some(unit) = logic.host_object_mut(unit_id) {
            unit.cur_locomotor_name = Some("BasicHumanLocomotor".into());
            unit.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
        }
    }
    let wall_x = {
        let grid = &logic.pathfinding_system.grid;
        let start_cell = grid.world_to_grid(from);
        let goal_cell = grid.world_to_grid(to);
        let wx = (start_cell.x + goal_cell.x) / 2;
        assert!(start_cell.x < wx && wx < goal_cell.x);
        wx
    };
    for y in 0..logic.pathfinding_system.grid.height() {
        logic
            .pathfinding_system
            .grid
            .set_cell_type(GridPos::new(wall_x, y), PathfindCellType::Impassable);
    }
    logic.force_map_loaded_for_path_test(true);
    if let Some(unit) = logic.host_object_mut(stun) {
        unit.shock.stun_frames = 20;
    }
    assert!(logic.unit_command_move_to_moving(stun, to));
    {
        let unit = logic.host_object(stun).expect("stun");
        assert_eq!(unit.pending_move, Some(to));
        assert!(unit.movement.target_position.is_none());
        assert!(unit.movement.path.is_empty());
    }
    assert!(logic.unit_command_move_to(id, to));
    assert!(logic.unit_command_move_to_moving(scatter, to));
    assert!(logic.unit_command_tighten_to(tight, to));
    for _ in 0..4 {
        let _ = logic.process_pathfind_queue();
    }
    for unit_id in [id, scatter, tight] {
        let unit = logic.host_object(unit_id).expect("mover");
        assert!(!unit.waiting_for_path);
        // CPP adjustDestination searches outward from a disconnected click
        // until it finds a valid cell in the mover's source zone. The path may
        // therefore end at the near side of this wall, but never cross it.
        let cells: Vec<_> = unit
            .movement
            .path
            .iter()
            .map(|point| logic.pathfinding_system.grid.world_to_grid(*point))
            .collect();
        assert!(
            !cells.is_empty(),
            "same-zone adjusted path should be installed"
        );
        assert!(
            cells.iter().all(|cell| cell.x < wall_x),
            "snapped goal/path must stay in the source zone before wall x={wall_x}: {cells:?}"
        );
        assert!(unit.movement.target_position.is_some());
    }
    if let Some(unit) = logic.host_object_mut(stun) {
        unit.shock.stun_frames = 0;
    }
    let _ = logic.reissue_pending_moves();
    {
        let unit = logic.host_object(stun).expect("stun");
        assert!(unit.pending_move.is_none());
        assert!(unit.waiting_for_path);
        assert!(unit.movement.target_position.is_none());
    }
    let _ = logic.process_pathfind_queue();
    {
        let unit = logic.host_object(stun).expect("stun");
        let cells: Vec<_> = unit
            .movement
            .path
            .iter()
            .map(|point| logic.pathfinding_system.grid.world_to_grid(*point))
            .collect();
        assert!(
            !cells.is_empty(),
            "stun release should find a source-zone route"
        );
        assert!(
            cells.iter().all(|cell| cell.x < wall_x),
            "stun release must not route through wall x={wall_x}: {cells:?}"
        );
        assert!(unit.movement.target_position.is_some());
    }
    let packed = logic
        .create_object("Ranger", Team::USA, from)
        .expect("packed");
    let near = Vec3::new(from.x + 20.0, 0.0, from.z);
    if let Some(unit) = logic.host_object_mut(packed) {
        unit.cur_locomotor_name = Some("BasicHumanLocomotor".into());
        unit.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
        unit.deploy_style = Some(crate::game_logic::host_deploy_style::HostDeployStyleData {
            state: crate::game_logic::host_deploy_style::HostDeployStyleState::ReadyToAttack,
            ready_frame: 0,
            pack_frames: 2,
            unpack_frames: 2,
            turrets_must_center_before_packing: false,
        });
        unit.set_deployed(
            true,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(logic.unit_command_move_to_moving(packed, near));
    logic.frame = 0;
    let _ = logic.reissue_pending_moves();
    let pack_ready_frame = {
        let unit = logic.host_object(packed).expect("packed");
        assert_eq!(unit.pending_move, Some(near));
        assert!(!unit.waiting_for_path);
        assert!(unit.movement.path.is_empty());
        assert!(unit.movement.target_position.is_none());
        let ds = unit.deploy_style.as_ref().expect("deploy style");
        assert_eq!(
            ds.state,
            crate::game_logic::host_deploy_style::HostDeployStyleState::Undeploying
        );
        assert!(ds.ready_frame > logic.frame);
        ds.ready_frame
    };
    let _ = logic.reissue_pending_moves();
    {
        let unit = logic.host_object(packed).expect("still packing");
        let ds = unit.deploy_style.as_ref().expect("deploy style");
        assert_eq!(
            ds.state,
            crate::game_logic::host_deploy_style::HostDeployStyleState::Undeploying
        );
        assert_eq!(ds.ready_frame, pack_ready_frame);
        assert_eq!(unit.pending_move, Some(near));
        assert!(!unit.waiting_for_path);
        assert!(unit.movement.path.is_empty());
    }
    let pack_done = 2u32;
    logic.frame = pack_done;
    if let Some(unit) = logic.host_object_mut(packed) {
        if let Some(ds) = unit.deploy_style.as_mut() {
            let (_attack, ready) = ds.tick(pack_done);
            assert!(ready);
        }
    }
    let _ = logic.reissue_pending_moves();
    {
        let unit = logic.host_object(packed).expect("ready");
        assert!(unit.pending_move.is_none());
        assert!(unit.waiting_for_path);
        assert!(unit.movement.target_position.is_none());
    }
}

/// C++ locomotors need the RUBBLE surface even when the mover is a crusher.
#[test]
fn assign_unit_path_rubble_capable_crusher_walks_rubble() {
    use crate::game_logic::{GameLogic, KindOf, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.force_map_loaded_for_path_test(false);
    let start = Vec3::new(10.0, 0.0, 10.0);
    let goal = Vec3::new(80.0, 0.0, 10.0);
    let start_cell = logic.pathfinding_system.grid.world_to_grid(start);
    let goal_cell = logic.pathfinding_system.grid.world_to_grid(goal);
    let wall_x = (start_cell.x + goal_cell.x) / 2;
    for y in 0..logic.pathfinding_system.grid.height() {
        logic
            .pathfinding_system
            .grid
            .set_cell_type(GridPos::new(wall_x, y), PathfindCellType::Rubble);
    }
    let mut tmpl = ThingTemplate::new("Overlord");
    tmpl.add_kind_of(KindOf::Vehicle);
    logic.templates.insert("Overlord".into(), tmpl);
    let id = logic
        .create_object("Overlord", Team::USA, start)
        .expect("overlord");
    if let Some(u) = logic.host_object_mut(id) {
        u.crusher_level = 2;
        u.locomotor_surfaces = SURFACE_GROUND | SURFACE_RUBBLE;
        u.movement.max_speed = 20.0;
    }
    assert!(
        logic.assign_unit_path_for_test(id, goal, &[]),
        "crusher assign_unit_path must path CELL_RUBBLE"
    );
    let unit = logic.host_object(id).expect("unit");
    assert!(
        unit.movement.path.len() >= 2,
        "crusher must receive a live A* path, got {:?}",
        unit.movement.path
    );
}

/// hq-8q7gp: adjustDestination refuses uncrushable parked occupants.
#[test]
fn adjust_destination_refuses_enemy_fixed_occupant() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(16, 16);
    let dest = GridPos::new(8, 8);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("CivilianCar");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut car = Object::new(tmpl, ObjectId(9), Team::GLA);
    car.set_position(g.grid_to_world(
        dest,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    car.crushable_level = 1;
    car.owner_player_id = Some(1);
    objects.admit(car.id, car);
    g.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    // C++ checkDestination asks the moving object canCrushOrSquish (AIPathfind.cpp:4949-4953).
    for (id, crusher_level) in [(50, 0), (51, 2)] {
        let mut seeker = Object::new(ThingTemplate::new("Seeker"), ObjectId(id), Team::USA);
        seeker.owner_player_id = Some(0);
        seeker.crusher_level = crusher_level;
        objects.admit(seeker.id, seeker);
    }
    g.bind_query_occupants(objects.read(), Some(ObjectId(50)));
    let snapped = g
        .adjust_destination_ex(
            dest,
            SURFACE_GROUND,
            false,
            64,
            Some(0),
            0,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("neighbor");
    assert_ne!(snapped, dest, "must not accept the occupied cell");
    assert!(
        !g.has_blocking_fixed_occupant(snapped, 0),
        "spiral must land off the parked car"
    );
    g.bind_query_occupants(objects.read(), Some(ObjectId(51)));
    let crushed = g
        .adjust_destination_ex(
            dest,
            SURFACE_GROUND,
            true,
            64,
            Some(0),
            2,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("crusher");
    assert_eq!(crushed, dest, "crusher may occupy the crushable car cell");
}

/// hq-9erk0: rally uses structure-aware zones, not ForUI terrain zones.
#[test]
fn rally_gate_rejects_structure_enclosed_courtyard() {
    let mut g = open_grid(12, 12);
    for y in 0..12 {
        g.set_cell_type(GridPos::new(6, y), PathfindCellType::Obstacle);
    }
    g.rebuild_terrain_zones();
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(2, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(10, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        g.quick_path_exists_for_ui(from, to),
        "ForUI ignores structure obstacles"
    );
    assert!(
        !g.quick_path_exists(from, to),
        "clientSafeQuickDoesPathExist must split on Obstacle"
    );
}

/// hq-c88bl: rubble husks stamp CELL_RUBBLE, not Clear / Obstacle.
#[test]
fn destroyed_building_stamps_rubble_not_clear() {
    use generals_sim::object::BodyDamageType;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("AmericaWarFactory");
    tmpl.add_kind_of(KindOf::Structure);
    let mut factory = Object::new(tmpl, ObjectId(3), Team::USA);
    factory.set_position(Vec3::new(80.0, 0.0, 80.0));
    factory.selection_radius = 20.0;
    factory.body_damage_state = BodyDamageType::Rubble;
    factory.status.keep_as_rubble = true;
    factory.status.effectively_dead = true;
    factory.health.current = 0.0;
    objects.admit(factory.id, factory);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let cell = sys.grid.world_to_grid(Vec3::new(80.0, 0.0, 80.0));
    assert_eq!(sys.grid.cell_type(cell), PathfindCellType::Rubble);
    assert_ne!(
        sys.grid.path_zone(cell),
        0,
        "rubble husk must get a real zone"
    );
    let nearby = sys.grid.world_to_grid(Vec3::new(20.0, 0.0, 20.0));
    assert_ne!(
        sys.grid.path_zone(cell),
        sys.grid.path_zone(nearby),
        "rubble husk must not merge into Clear ground"
    );
    assert!(
        !sys.grid.cell_passable_for(cell, SURFACE_GROUND, false),
        "infantry cannot walk rubble at full ground surfaces"
    );
    assert!(
        !sys.grid.cell_passable_for(cell, SURFACE_GROUND, true),
        "a crusher still needs the rubble surface"
    );
    assert!(
        sys.grid
            .cell_passable_for(cell, SURFACE_GROUND | SURFACE_RUBBLE, true),
        "rubble-capable locomotors can walk rubble"
    );
}

/// hq-2f8q0 revisited against AIPathfind.cpp:953-993: with no passable goal
/// an on-path unit (k == 0) still advances alongPathDist to the segment end,
/// so C++ Path::computePointOnPath returns the next node even when a wall
/// blocks the straight line (the path itself, not the lead, routes around).
#[test]
fn cpop_blocked_on_path_lead_heads_for_next_node_like_cpp() {
    let mut g = open_grid(16, 16);
    for y in 0..16 {
        g.set_cell_type(GridPos::new(8, y), PathfindCellType::Obstacle);
    }
    let a = g.grid_to_world(
        GridPos::new(2, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let b = g.grid_to_world(
        GridPos::new(14, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let pos = g.grid_to_world(
        GridPos::new(4, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let lead =
        PathfindingSystem::compute_point_on_path_ex(pos, &[a, b], Some(&g), SURFACE_GROUND, false);
    assert_eq!(lead, b, "C++ !gotPos with k == 0 targets the next node");
    let blind = PathfindingSystem::compute_point_on_path(pos, &[a, b]);
    let blind_cell = g.world_to_grid(blind);
    assert!(
        blind_cell.x >= 8,
        "ungated geometric lead still crosses the wall (control)"
    );
}

/// hq-5g9m3: C++ always tries lead; offset of 2 cells must still cut to next.
#[test]
fn cpop_leads_when_two_cells_off_clear_path() {
    let g = open_grid(16, 16);
    let a = g.grid_to_world(
        GridPos::new(2, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let b = g.grid_to_world(
        GridPos::new(14, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    // Two cells off the polyline (C++ k = 2/3, still tries next node).
    let pos = g.grid_to_world(
        GridPos::new(4, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let lead =
        PathfindingSystem::compute_point_on_path_ex(pos, &[a, b], Some(&g), SURFACE_GROUND, false);
    let lead_cell = g.world_to_grid(lead);
    assert!(
        lead_cell.x >= 12,
        "clear line must lead to next node, lead={lead:?} cell={lead_cell:?}"
    );
}

/// hq-csg1b: pinched cells on a straight A* jog still collapse.
#[test]
fn optimize_collapses_pinched_collinear_jog() {
    let mut g = open_grid(12, 8);
    for x in 3..9 {
        g.set_pinched(GridPos::new(x, 4), true);
    }
    let raw: Vec<Vec3> = (2..=10)
        .map(|x| {
            g.grid_to_world(
                GridPos::new(x, 4),
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            )
        })
        .collect();
    let opt = g.optimize_ground_path_ex(
        &raw,
        SURFACE_GROUND,
        false,
        None,
        0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        opt.len() <= 2,
        "straight pinched jog must collapse, got {opt:?}"
    );
}

/// C++ classifyObjectFootprint box raster: `numStepsX =
/// REAL_TO_INT_CEIL(2*halfsizeX/STEP_SIZE)` (AIPathfind.cpp:4201-4204). The
/// almost-one add in `fast_float_ceil` (BaseType.h:204-210) turns an integral
/// 2.0 into three samples, so a 10x10 box at (50,50) reaches cell row 4.
#[test]
fn box_footprint_steps_use_source_real_to_int_ceil() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(12, 12);
    let mut template = ThingTemplate::new("IntegralBox");
    template.add_kind_of(KindOf::Structure).set_health(100.0);
    template.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        authored: true,
        major_radius: 5.0,
        minor_radius: 5.0,
        ..Default::default()
    };
    let mut object = Object::new(template, ObjectId(1), Team::USA);
    object.set_position(Vec3::new(50.0, 0.0, 50.0));
    g.classify_object_footprint(
        &object,
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    )
    .expect("box footprint stamps cells");
    for x in [4, 5] {
        for y in [4, 5] {
            assert_eq!(
                g.cell_type(GridPos::new(x, y)),
                PathfindCellType::Obstacle,
                "cell ({x},{y}) is sampled by the third source step"
            );
        }
    }
    assert_eq!(g.cell_type(GridPos::new(6, 5)), PathfindCellType::Clear);
}

#[test]
fn rotated_wall_stamps_match_the_physical_hull_and_clear_on_removal() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut template = ThingTemplate::new("LongWall");
    template.add_kind_of(KindOf::Structure).set_health(100.0);
    template.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        authored: true,
        major_radius: 45.0,
        minor_radius: 6.0,
        ..Default::default()
    };
    let mut wall = Object::new(template, ObjectId(21), Team::USA);
    wall.set_position(Vec3::new(125.0, 0.0, 125.0));
    let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
    for sign in [-1.0, 1.0] {
        wall.set_orientation(sign * std::f32::consts::FRAC_PI_4);
        let mut grid = open_grid(25, 25);
        let along = wall.unit_direction_vector_2d() * 40.0;
        let face = grid.world_to_grid(wall.get_position() + Vec3::new(along.x, 0., along.y));
        let mirrored = grid.world_to_grid(wall.get_position() + Vec3::new(along.x, 0., -along.y));
        let bounds = grid.classify_object_footprint(&wall, false, &ground).unwrap();
        assert!(grid.is_static_blocked(face));
        assert!(!grid.is_static_blocked(mirrored));
        let cells = grid.obstacle_cells_owned(wall.id.0).collect::<Vec<_>>();
        assert_eq!(
            grid.classify_object_footprint_change(&wall, false, &ground, false),
            Some(bounds),
        );
        assert!(grid.obstacle_cells_owned(wall.id.0).next().is_none());

        assert_eq!(grid.create_wall_from_object(&wall), Some(bounds));
        assert_eq!(grid.obstacle_cells_owned(wall.id.0).count(), cells.len());
        assert!(cells.iter().all(|&cell| grid.is_static_blocked(cell)));
        assert_eq!(grid.remove_wall_from_object(&wall), Some(bounds));
        assert!(cells.iter().all(|&cell| !grid.is_static_blocked(cell)));
    }
}

#[test]
fn rotated_fence_starts_at_its_authored_post_and_extends_forward() {
    let mut grid = open_grid(25, 25);
    let set_fence = |grid: &mut PathfindingGrid, insert| {
        grid.classify_fence_world(
            Vec3::new(125.0, 0.0, 125.0),
            std::f32::consts::FRAC_PI_4,
            60.0, 0.0, false, 22, None, None, false, insert,
        )
    };
    let end = GridPos::new(15, 9);
    let bounds = set_fence(&mut grid, true).unwrap();
    assert!(grid.is_obstacle_fence(end));
    assert!(!grid.is_static_blocked(GridPos::new(15, 15)), "reflected yaw");
    assert!(!grid.is_static_blocked(GridPos::new(9, 15)), "behind the post");
    assert_eq!(set_fence(&mut grid, false), Some(bounds));
    assert!(!grid.is_static_blocked(end));
}
