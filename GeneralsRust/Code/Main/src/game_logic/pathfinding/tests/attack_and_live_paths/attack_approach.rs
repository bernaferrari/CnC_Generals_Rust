use super::*;
use crate::game_logic::pathfinding::PathQuery;

#[test]
fn ignored_obstacle_follows_ownership_and_ground_classification() {
    let mut finder = PathfindingSystem::new(500.0, 700.0);
    let a = GridPos::new(3, 5);
    let b = GridPos::new(17, 41);
    finder.grid.set_cell_obstacle_owned(a, false, false, 17, None, None);
    finder.grid.set_cell_obstacle_owned(b, true, false, 17, None, None);
    finder.set_ignore_obstacle(Some(ObjectId(17)));
    let expected = |cells: &[GridPos]| cells.iter()
        .map(|pos| GridCoord::new(pos.x, pos.y))
        .collect::<HashSet<_>>();
    assert_eq!(finder.ignored_obstacle_cells(), Some(expected(&[a, b])));

    finder.grid.set_cell_obstacle_owned(b, false, false, 21, None, None);
    assert_eq!(finder.ignored_obstacle_cells(), Some(expected(&[a])));
    finder.grid.clear_static_blocks();
    assert_eq!(finder.ignored_obstacle_cells(), None);

    finder.grid.set_cell_type(a, PathfindCellType::Obstacle);
    assert_eq!(finder.ignored_obstacle_cells(), Some(expected(&[a])));
    assert!(finder.grid.clear_cell_obstacle_owned(a, 17));
    assert_eq!(finder.ignored_obstacle_cells(), None);
    finder.set_ignore_obstacle(Some(ObjectId(21)));
    finder.grid.set_cell_obstacle(b, false, false);
    assert_eq!(finder.ignored_obstacle_cells(), None);
}

/// hq-6a3ks: attack LOS leftover airborne + KINDOF gates.
#[test]
fn attack_los_airborne_and_kindof_gates() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    for y in 0..20 {
        sys.grid.set_cell_obstacle_owned(
            GridPos::new(10, y),
            false,
            false,
            99,
            Some(2),
            Some(Team::GLA),
        );
    }
    let from = Vec3::new(20.0, 0.0, 50.0);
    let to = Vec3::new(150.0, 0.0, 50.0);

    let mut atk_t = ThingTemplate::new("Ranger");
    atk_t.add_kind_of(KindOf::Infantry);
    let no_los = Object::new(atk_t.clone(), ObjectId(1), Team::USA);
    assert!(
        !sys.is_attack_view_blocked_for(
            from,
            to,
            Some(&no_los),
            None,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        "units without AttackNeedsLineOfSight must not refuse cells behind a building"
    );

    atk_t.add_kind_of(KindOf::AttackNeedsLineOfSight);
    let atk = Object::new(atk_t, ObjectId(1), Team::USA);
    assert!(
        sys.is_attack_view_blocked_for(
            from,
            to,
            Some(&atk),
            None,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        "LOS kind must still see the opaque wall"
    );

    let mut air_t = ThingTemplate::new("Raptor");
    air_t.add_kind_of(KindOf::Aircraft);
    let mut air = Object::new(air_t, ObjectId(7), Team::GLA);
    air.set_position(Vec3::new(150.0, 20.0, 50.0));
    air.motion.surface.ground_height = 0.0;
    assert!(
        air.is_significantly_above_terrain(),
        "control: victim is airborne"
    );
    assert!(
        !sys.is_attack_view_blocked_for(
            from,
            to,
            Some(&atk),
            Some(&air),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        "airborne victim must not count deck/structure cells as blocked LOS"
    );
}

/// hq-nxr47: findAttackPath A* applies leftover LOS_TERRAIN.
#[test]
fn attack_los_terrain_blocks_ridge_for_mobile_weapon() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let w = sys.grid.width();
    let h = sys.grid.height();
    let mut heights = vec![0.0f32; (w * h) as usize];
    let mid = w / 2;
    // Full-height wall of columns: the LOS ray from y=50 to y=50 must cross
    // raised cells regardless of the sample row; a 3-row band lets the
    // Bresenham step over it between samples.
    for y in 0..h {
        for x in (mid - 1).max(0)..=(mid + 1).min(w - 1) {
            heights[(y * w + x) as usize] = 80.0;
        }
    }
    let ground_source = crate::game_logic::pathfinding::PathfindingGround::Coarse {
        values: &heights,
        width: w,
        height: h,
        origin: sys.grid.origin(),
        cell_size: sys.grid.grid_size(),
    };

    let from = Vec3::new(20.0, 0.0, 50.0);
    let to = Vec3::new(150.0, 0.0, 50.0);
    let mut atk_t = ThingTemplate::new("Ranger");
    atk_t.add_kind_of(KindOf::Infantry);
    atk_t.add_kind_of(KindOf::AttackNeedsLineOfSight);
    let mut atk = Object::new(atk_t.clone(), ObjectId(1), Team::USA);
    atk.armament.weapon = Some(Weapon {
        damage: 10.0,
        range: 100.0,
        ..Weapon::default()
    });
    atk.display.selection_radius = 5.0;
    let mut victim = Object::new(
        {
            let mut t = ThingTemplate::new("Rebel");
            t.add_kind_of(KindOf::Infantry);
            t
        },
        ObjectId(2),
        Team::GLA,
    );
    victim.display.selection_radius = 5.0;

    assert!(
        sys.is_attack_view_blocked_for(from, to, Some(&atk), Some(&victim), &ground_source),
        "mobile weapon must treat a ridge as blocked LOS_TERRAIN"
    );

    let unarmed = Object::new(atk_t, ObjectId(4), Team::USA);
    assert!(
        sys.is_attack_view_blocked_for(from, to, Some(&unarmed), Some(&victim), &ground_source),
        "leftover no-weapon mobile still applies terrain LOS"
    );

    let mut turret_t = ThingTemplate::new("Patriot");
    turret_t.add_kind_of(KindOf::AttackNeedsLineOfSight);
    turret_t.add_kind_of(KindOf::Immobile);
    let mut turret = Object::new(turret_t, ObjectId(3), Team::USA);
    turret.armament.weapon = Some(Weapon {
        damage: 10.0,
        range: 100.0,
        ..Weapon::default()
    });
    assert!(
        !sys.is_attack_view_blocked_for(from, to, Some(&turret), Some(&victim), &ground_source),
        "immobile attackers skip terrain LOS (cannot path around)"
    );
}

#[test]
fn attack_path_checks_the_live_attackers_full_destination_footprint() {
    use crate::game_logic::{HostGeometryType, KindOf, Object, ObjectId, Team, ThingTemplate};

    let mut system = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut template = ThingTemplate::new("WideAttacker");
    template.add_kind_of(KindOf::Vehicle);
    template.geometry.geometry_info.geom_type = HostGeometryType::Sphere;
    template.geometry.geometry_info.major_radius = 15.0;
    template.geometry.geometry_info.authored = true;
    let mut attacker = Object::new(template, ObjectId(1), Team::USA);
    let start = Vec3::new(20.0, 0.0, 50.0);
    attacker.set_position(start);
    attacker.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    objects.admit(attacker.id, attacker);
    // The first quick-step center is clear, but its footprint includes this
    // obstacle (AIPathfind.cpp:10567-10595).
    system.grid.set_cell_obstacle_owned(GridPos::new(3, 6), false, false, 99, None, None);
    let ground = PathfindingGround::Flat(0.0);
    let path = system
        .find_attack_firing_position(
            start,
            Vec3::new(150.0, 0.0, 50.0),
            130.0,
            PathQuery::new(objects.read(), Some(ObjectId(1)), &ground),
            false,
        )
        .expect("a firing position exists around the obstacle")
        .coords();
    let end = *path.last().unwrap();
    let (radius, center) = PathfindingGrid::radius_and_center(15.0, system.grid.grid_size());
    assert!(system.grid.check_destination_for_object(
        system.grid.world_to_grid(end), PathfindLayerEnum::Ground, radius, center,
        objects.get(&ObjectId(1)).unwrap(), objects.read(),
    ), "the firing position must admit the entire attacking unit");
}

/// hq-nxr47: A* keeps searching when the first in-range cell is ridge-blocked.
#[test]
fn find_attack_path_circles_ridge_to_clear_shot() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let w = sys.grid.width();
    let h = sys.grid.height();
    let mut heights = vec![0.0f32; (w * h) as usize];
    let mid = w / 2;
    // Hill only on the east-west midline so a northern firing cell stays clear.
    for x in (mid - 1).max(0)..=(mid + 1).min(w - 1) {
        heights[(5 * w + x) as usize] = 80.0;
    }
    let ground_source = crate::game_logic::pathfinding::PathfindingGround::Coarse {
        values: &heights,
        width: w,
        height: h,
        origin: sys.grid.origin(),
        cell_size: sys.grid.grid_size(),
    };

    let mut objects = HostObjectStore::new();
    let mut atk_t = ThingTemplate::new("Ranger");
    atk_t.add_kind_of(KindOf::Infantry);
    atk_t.add_kind_of(KindOf::AttackNeedsLineOfSight);
    let mut atk = Object::new(atk_t, ObjectId(1), Team::USA);
    atk.set_position(Vec3::new(20.0, 0.0, 50.0));
    atk.owner_player_id = Some(0);
    atk.display.selection_radius = 5.0;
    atk.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    atk.armament.weapon = Some(Weapon {
        damage: 10.0,
        range: 90.0,
        ..Weapon::default()
    });
    objects.admit(atk.id, atk);

    let mut tgt_t = ThingTemplate::new("Rebel");
    tgt_t.add_kind_of(KindOf::Infantry);
    let mut tgt = Object::new(tgt_t, ObjectId(2), Team::GLA);
    tgt.set_position(Vec3::new(150.0, 0.0, 50.0));
    tgt.display.selection_radius = 5.0;
    objects.admit(tgt.id, tgt);

    let path = sys
        .find_attack_firing_position(
            Vec3::new(20.0, 0.0, 50.0),
            Vec3::new(150.0, 0.0, 50.0),
            90.0,
            PathQuery::new(objects.read(), Some(ObjectId(1)), &ground_source),
            false,
        )
        .expect("must find a terrain-clear firing cell").coords();
    let goal = *path.last().unwrap();
    let atk = objects.get(&ObjectId(1)).unwrap();
    let tgt = objects.get(&ObjectId(2)).unwrap();
    assert!(
        !sys.is_attack_view_blocked_for(
            goal,
            Vec3::new(150.0, 0.0, 50.0),
            Some(atk),
            Some(tgt),
            &ground_source
        ),
        "chosen firing cell must have leftover LOS_TERRAIN, goal={goal:?}"
    );
}

/// hq-p8eko: findAttackPath A* occupancy costs match leftover.
#[test]
fn attack_step_occupancy_matches_leftover() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(24, 24);
    let mut masks = [0u16; 16];
    masks[0] = 1u16 << 0 | 1u16 << 1;
    masks[1] = 1u16 << 0 | 1u16 << 1;
    g.set_player_ally_masks(masks);

    let mut objects = HostObjectStore::new();
    let mut enemy_t = ThingTemplate::new("Bunker");
    enemy_t.add_kind_of(KindOf::Vehicle);
    sphere(&mut enemy_t, 1.0);
    let mut enemy = Object::new(enemy_t, ObjectId(1), Team::GLA);
    enemy.set_position(g.grid_to_world(
        GridPos::new(5, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    enemy.owner_player_id = Some(2);
    enemy.motion.collision.crushable_level = 0;
    stamp_fixed(&mut g, &enemy, (-1, -1));
    objects.admit(enemy.id, enemy);

    let mut ally_t = ThingTemplate::new("Humvee");
    ally_t.add_kind_of(KindOf::Vehicle);
    sphere(&mut ally_t, 1.0);
    let mut ally = Object::new(ally_t, ObjectId(2), Team::China);
    ally.set_position(g.grid_to_world(
        GridPos::new(6, 6),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    ));
    // Authored radius 1.0 keeps the ally's pos-stamp to ONE cell (radius 0);
    // a default-vehicle 3x3 footprint would overlap (5,5) and evict the
    // enemy's single m_posUnitID (last writer wins, AIPathfind.cpp:1405).
    ally.display.selection_radius = 1.0;
    ally.owner_player_id = Some(1);
    stamp_fixed(&mut g, &ally, (-1, -1));
    objects.admit(ally.id, ally);

    let mut goal_t = ThingTemplate::new("Ranger");
    goal_t.add_kind_of(KindOf::Infantry);
    sphere(&mut goal_t, 1.0);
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
    g.update_ground_goal_cell(goaled.id.0, goaled.geometry_info().bounding_circle_radius(), false, (-1, -1), goaled.movement.target_position.unwrap());
    objects.admit(goaled.id, goaled);

    // The searching attacker belongs to player 0 (allied with player 1).
    let mut seeker = Object::new(ThingTemplate::new("Attacker"), ObjectId(50), Team::USA);
    seeker.owner_player_id = Some(0);
    objects.admit(seeker.id, seeker);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    g.bind_query_occupants(objects.read(), Some(ObjectId(50)));
    let start = GridPos::new(4, 4);
    let layer = PathfindLayerEnum::Ground;
    assert!(
        g.attack_step_occupancy(GridPos::new(5, 5), start, false, true, layer)
        .is_none(),
        "uncrushable enemy-fixed must skip"
    );
    assert_eq!(
        g.attack_step_occupancy(GridPos::new(6, 6), start, false, true, layer),
        Some(3 * 14),
        "ally-fixed +3*DIAG"
    );
    assert_eq!(
        g.attack_step_occupancy(GridPos::new(8, 8), start, false, true, layer),
        Some(3 * 10),
        "ally-goal vehicle +3*ORTHO"
    );
    assert_eq!(
        g.attack_step_occupancy(GridPos::new(8, 8), start, false, false, layer),
        Some(10),
        "ally-goal infantry +ORTHO"
    );
}

/// hq-d38ae: vehicle strip-back walks parent chain and retreats off congestion.
#[test]
fn attack_vehicle_strip_back_retreats_off_busy_ally() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut masks = [0u16; 16];
    masks[0] = 1u16 << 0 | 1u16 << 1;
    masks[1] = 1u16 << 0 | 1u16 << 1;
    sys.grid.set_player_ally_masks(masks);

    let mut objects = HostObjectStore::new();
    let mut tank_t = ThingTemplate::new("Crusader");
    tank_t.add_kind_of(KindOf::Vehicle);
    tank_t.add_kind_of(KindOf::AttackNeedsLineOfSight);
    tank_t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    tank_t.geometry.geometry_info.major_radius = 8.0;
    tank_t.geometry.geometry_info.authored = true;
    let mut tank = Object::new(tank_t, ObjectId(1), Team::USA);
    tank.set_position(Vec3::new(20.0, 0.0, 50.0));
    tank.owner_player_id = Some(0);
    tank.display.selection_radius = 8.0;
    tank.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    objects.admit(tank.id, tank);

    let mut ally_t = ThingTemplate::new("Humvee");
    ally_t.add_kind_of(KindOf::Vehicle);
    sphere(&mut ally_t, 1.0);
    let mut ally = Object::new(ally_t, ObjectId(2), Team::China);
    // Parked, not idle: ally-fixed on the approach parent chain.
    ally.set_position(Vec3::new(70.0, 0.0, 50.0));
    ally.owner_player_id = Some(1);
    ally.restore_ai_state(crate::game_logic::AIState::Attacking);
    stamp_fixed(&mut sys.grid, &ally, (-1, -1));
    objects.admit(ally.id, ally);

    let path = sys.find_attack_firing_position(
        Vec3::new(20.0, 0.0, 50.0),
        Vec3::new(150.0, 0.0, 50.0),
        80.0,
        PathQuery::new(objects.read(), Some(ObjectId(1)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        false,
    );
    if let Some(p) = path {
        let ally_cell = sys.grid.world_to_grid(Vec3::new(70.0, 0.0, 50.0));
        let end = sys.grid.world_to_grid(*p.last().unwrap());
        assert_ne!(
            end, ally_cell,
            "vehicle strip-back must not park on the busy ally, path={p:?}"
        );
    }
}

/// hq-vp531: findAttackPath binds leftover seeker from the mover.
#[test]
fn find_attack_path_binds_leftover_seeker() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);

    let players = game_engine::common::fast_hash::FxHashMap::from_iter([
        (
            0,
            crate::game_logic::Player::new(0, Team::USA, "Human", true),
        ),
        (
            2,
            crate::game_logic::Player::new(2, Team::GLA, "Computer", false),
        ),
    ]);
    let mut objects = HostObjectStore::new();
    let mut inf_t = ThingTemplate::new("Ranger");
    inf_t.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(inf_t, ObjectId(1), Team::USA);
    inf.set_position(Vec3::new(20.0, 0.0, 20.0));
    inf.owner_player_id = Some(0);
    inf.display.selection_radius = 1.0;
    inf.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    objects.admit(inf.id, inf);

    // Stale infantry seeker from a prior pathfind.
    sys.bind_seeker_from_mover(objects.read().with_players(&players), Some(ObjectId(1)));
    sys.apply_seeker_human_flag(objects.read().with_players(&players));
    assert!(sys.seeker_is_infantry);
    assert!(sys.seeker_is_human);
    assert!(sys.seeker_center_in_cell);

    let mut tank_t = ThingTemplate::new("Crusader");
    tank_t.add_kind_of(KindOf::Vehicle);
    tank_t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    tank_t.geometry.geometry_info.major_radius = 8.0;
    tank_t.geometry.geometry_info.authored = true;
    let mut tank = Object::new(tank_t, ObjectId(2), Team::GLA);
    tank.set_position(Vec3::new(20.0, 0.0, 50.0));
    tank.owner_player_id = Some(2);
    tank.display.selection_radius = 8.0;
    tank.motion.locomotor.locomotor_surfaces = SURFACE_GROUND | SURFACE_WATER;
    objects.admit(tank.id, tank);

    let path = sys.find_attack_firing_position(
        Vec3::new(20.0, 0.0, 50.0),
        Vec3::new(150.0, 0.0, 50.0),
        80.0,
        PathQuery::new(objects.read().with_players(&players), Some(ObjectId(2)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        false,
    );
    assert_eq!(
        sys.seeker_id,
        Some(ObjectId(2)),
        "must bind the attacking tank"
    );
    assert!(
        !sys.seeker_is_infantry,
        "tank must not keep infantry occupancy"
    );
    assert_eq!(sys.seeker_player, Some(2));
    assert!(
        !sys.seeker_is_human,
        "AI tank (player 2) must not clamp like a human"
    );
    assert!(
        !sys.seeker_center_in_cell,
        "even-diameter vehicle must use leftover +0.05 inset"
    );
    if let Some(p) = path {
        let goal = *p.last().unwrap();
        let cell = sys.grid.world_to_grid(goal);
        let expected = sys.grid.adjust_coord_to_cell(
            cell,
            false,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        assert!(
            (goal.x - expected.x).abs() < 0.25 && (goal.z - expected.z).abs() < 0.25,
            "bound vehicle goal must be leftover adjustCoordToCell, goal={goal:?} expected={expected:?}"
        );
    }
}

/// hq-wwbt9: findAttackPath range-tests leftover adjustCoordToCell, not cell corners.
#[test]
fn find_attack_path_range_tests_adjust_coord_to_cell() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let size = sys.grid.grid_size();

    let mut objects = HostObjectStore::new();
    let mut inf_t = ThingTemplate::new("Ranger");
    inf_t.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(inf_t, ObjectId(1), Team::USA);
    inf.set_position(Vec3::new(20.0, 0.0, 50.0));
    inf.owner_player_id = Some(0);
    inf.display.selection_radius = 1.0;
    inf.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    objects.admit(inf.id, inf);

    let path = sys
        .find_attack_firing_position(
            Vec3::new(20.0, 0.0, 50.0),
            Vec3::new(150.0, 0.0, 50.0),
            80.0,
            PathQuery::new(objects.read(), Some(ObjectId(1)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
            false,
        )
        .expect("infantry attack path").coords();
    let goal = *path.last().unwrap();
    let cell = sys.grid.world_to_grid(goal);
    let origin = sys.grid.grid_to_world(
        cell,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let expected = sys.grid.adjust_coord_to_cell(
        cell,
        true,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        (goal.x - expected.x).abs() < 0.25 && (goal.z - expected.z).abs() < 0.25,
        "infantry firing cell must be leftover cell center, goal={goal:?} expected={expected:?}"
    );
    assert!(
        (goal.x - origin.x - size * 0.5).abs() < 0.25
            && (goal.z - origin.z - size * 0.5).abs() < 0.25,
        "infantry must not range-test the cell-origin corner, goal={goal:?} origin={origin:?}"
    );

    let plant = sys.snap_closest_goal_position(
        Vec3::new(35.0, 0.0, 45.0),
        SURFACE_GROUND,
        false,
        8.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let plant_cell = sys.grid.world_to_grid(plant);
    let plant_origin = sys.grid.grid_to_world(
        plant_cell,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        (plant.x - plant_origin.x - size * 0.05).abs() < 0.25
            && (plant.z - plant_origin.z - size * 0.05).abs() < 0.25,
        "vehicle snapClosestGoalPosition must use leftover +0.05, plant={plant:?} origin={plant_origin:?}"
    );
    assert!(
        (plant.x - plant_origin.x).abs() > 0.2 || (plant.z - plant_origin.z).abs() > 0.2,
        "vehicle snap must not stay on the cell-origin corner"
    );
}

#[test]
fn attack_path_backs_out_of_minimum_range_instead_of_turning_back() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};

    let mut system = PathfindingSystem::new(400.0, 400.0);
    let mut objects = HostObjectStore::new();
    let start = Vec3::new(155.0, 0.0, 155.0);
    let target = Vec3::new(195.0, 0.0, 155.0);
    let mut template = ThingTemplate::new("GuardVehicle");
    template.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(template, ObjectId(1), Team::USA);
    unit.set_position(start);
    unit.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    unit.armament.weapon = Some(Weapon {
        range: 175.0,
        min_range: 70.0,
        ..Weapon::default()
    });
    let mut other = Object::new(ThingTemplate::new("MovingTarget"), ObjectId(2), Team::GLA);
    other.set_position(target);
    let radius = unit.geometry_info().bounding_circle_radius()
        + other.geometry_info().bounding_circle_radius();
    objects.admit(unit.id, unit);
    objects.admit(other.id, other);
    let path = system.find_attack_firing_position_for_target(
        start,
        target,
        Some(ObjectId(2)),
        175.0,
        PathQuery::new(objects.read(), Some(ObjectId(1)), &PathfindingGround::Flat(0.0)),
        false,
    ).expect("valid space to back up");
    let end = *path.last().unwrap();
    assert!(end.distance(target) >= 70.0 + radius, "bad approach {end:?}");
    assert!(end.distance(target) <= 175.0 + radius);
}

/// Batch C2: attack firing-position search charges the C++ cell budget and
/// the generation-stamped scratch reproduces identical paths across calls.
#[test]
fn attack_firing_position_charges_budget_and_repeats_identically() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};

    let mut system = PathfindingSystem::new(400.0, 400.0);
    let mut objects = HostObjectStore::new();
    let start = Vec3::new(155.0, 0.0, 155.0);
    let target = Vec3::new(195.0, 0.0, 155.0);
    let mut template = ThingTemplate::new("GuardVehicle");
    template.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(template, ObjectId(1), Team::USA);
    unit.set_position(start);
    unit.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    unit.armament.weapon = Some(Weapon {
        range: 175.0,
        min_range: 70.0,
        ..Weapon::default()
    });
    let mut other = Object::new(ThingTemplate::new("MovingTarget"), ObjectId(2), Team::GLA);
    other.set_position(target);
    objects.admit(unit.id, unit);
    objects.admit(other.id, other);
    let ground = PathfindingGround::Flat(0.0);

    let first = system.find_attack_firing_position_for_target(
        start,
        target,
        Some(ObjectId(2)),
        175.0,
        PathQuery::new(objects.read(), Some(ObjectId(1)), &ground),
        false,
    );
    let allocated_after_first = system.cumulative_cells_allocated();
    assert!(
        allocated_after_first > 0,
        "C++ cleanOpenAndClosedLists must charge the attack search cells"
    );
    let second = system.find_attack_firing_position_for_target(
        start,
        target,
        Some(ObjectId(2)),
        175.0,
        PathQuery::new(objects.read(), Some(ObjectId(1)), &ground),
        false,
    );
    assert!(
        system.cumulative_cells_allocated() > allocated_after_first,
        "the repeated search must charge again (no stale free reuse)"
    );
    let coords = |route: &Option<PathRoute>| route.as_ref().map(|r| r.coords());
    assert_eq!(
        coords(&first),
        coords(&second),
        "scratch reuse must reproduce the identical path"
    );
    assert!(first.is_some(), "fixture must produce a firing position");
}
