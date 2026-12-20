use super::super::*;

fn open_grid(w: i32, h: i32) -> PathfindingGrid {
    PathfindingGrid::new(w as f32 * 10.0, h as f32 * 10.0, 10.0)
}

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

// C++ updatePos/updateGoal are object-lifecycle events, not roster scans.
fn stamp_fixed(grid: &mut PathfindingGrid, object: &crate::game_logic::Object, old: (i32, i32)) -> (i32, i32) {
    let footprint = grid.path_position_footprint(object);
    let radius = footprint.radius;
    let position = object.get_position();
    let cell = grid.update_path_position_cell(&footprint, old, position);
    grid.update_ground_goal_cell(object.id.0, radius, false, old, position);
    cell
}

fn sphere(template: &mut crate::game_logic::ThingTemplate, radius: f32) {
    template.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    template.geometry_info.major_radius = radius;
    template.geometry_info.authored = true;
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
    air.ground_height = 0.0;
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
    atk.weapon = Some(Weapon {
        damage: 10.0,
        range: 100.0,
        ..Weapon::default()
    });
    atk.selection_radius = 5.0;
    let mut victim = Object::new(
        {
            let mut t = ThingTemplate::new("Rebel");
            t.add_kind_of(KindOf::Infantry);
            t
        },
        ObjectId(2),
        Team::GLA,
    );
    victim.selection_radius = 5.0;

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
    turret.weapon = Some(Weapon {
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
    template.geometry_info.geom_type = HostGeometryType::Sphere;
    template.geometry_info.major_radius = 15.0;
    template.geometry_info.authored = true;
    let mut attacker = Object::new(template, ObjectId(1), Team::USA);
    let start = Vec3::new(20.0, 0.0, 50.0);
    attacker.set_position(start);
    attacker.locomotor_surfaces = SURFACE_GROUND;
    objects.admit(attacker.id, attacker);
    // The first quick-step center is clear, but its footprint includes this
    // obstacle (AIPathfind.cpp:10567-10595).
    system.grid.set_cell_obstacle_owned(GridPos::new(3, 6), false, false, 99, None, None);
    let ground = PathfindingGround::Flat(0.0);
    let path = system.find_attack_firing_position(
        start, Vec3::new(150.0, 0.0, 50.0), 130.0, objects.read(),
        false, Some(ObjectId(1)), &ground,
    ).expect("a firing position exists around the obstacle").coords();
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
    atk.selection_radius = 5.0;
    atk.locomotor_surfaces = SURFACE_GROUND;
    atk.weapon = Some(Weapon {
        damage: 10.0,
        range: 90.0,
        ..Weapon::default()
    });
    objects.admit(atk.id, atk);

    let mut tgt_t = ThingTemplate::new("Rebel");
    tgt_t.add_kind_of(KindOf::Infantry);
    let mut tgt = Object::new(tgt_t, ObjectId(2), Team::GLA);
    tgt.set_position(Vec3::new(150.0, 0.0, 50.0));
    tgt.selection_radius = 5.0;
    objects.admit(tgt.id, tgt);

    let path = sys
        .find_attack_firing_position(
            Vec3::new(20.0, 0.0, 50.0),
            Vec3::new(150.0, 0.0, 50.0),
            90.0,
            objects.read(),
            false,
            Some(ObjectId(1)),
            &ground_source,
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
    enemy.crushable_level = 0;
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
    ally.selection_radius = 1.0;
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
    tank_t.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    tank_t.geometry_info.major_radius = 8.0;
    tank_t.geometry_info.authored = true;
    let mut tank = Object::new(tank_t, ObjectId(1), Team::USA);
    tank.set_position(Vec3::new(20.0, 0.0, 50.0));
    tank.owner_player_id = Some(0);
    tank.selection_radius = 8.0;
    tank.locomotor_surfaces = SURFACE_GROUND;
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
        objects.read(),
        false,
        Some(ObjectId(1)),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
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

/// hq-gd0jd: live grid_to_world samples deck / terrain Y, not 0.
#[test]
fn grid_to_world_uses_deck_height() {
    let mut g = open_grid(16, 16);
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
    assert!(
        world.y > 10.0,
        "deck cell must emit layer height, got Y={}",
        world.y
    );
    let layered = g.grid_to_world_on_layer(
        deck,
        g.layer_for_destination(
            Vec3::new(world.x, 20.0, world.z),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        ),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        (layered.y - 20.0).abs() < 2.0 || layered.y > 10.0,
        "on-layer deck Y should track the span, got {}",
        layered.y
    );
}

/// hq-7tj9x: findClosest rebuilds via crate A*, not thin host A* / fail-open line.

/// hq-ajphf: findClosestPath accepts an occupied goal when canPathThroughUnits.
#[test]
fn find_closest_path_accepts_occupied_goal_when_can_path_through_units() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let goal = GridPos::new(12, 5);
    let from = Vec3::new(20.0, 0.0, 50.0);
    let to = sys.grid.grid_to_world(
        goal,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );

    let mut objects = HostObjectStore::new();
    let mut inf_t = ThingTemplate::new("Ranger");
    inf_t.add_kind_of(KindOf::Infantry);
    sphere(&mut inf_t, 1.0);
    let mut seeker = Object::new(inf_t.clone(), ObjectId(1), Team::USA);
    seeker.set_position(from);
    seeker.owner_player_id = Some(0);
    seeker.selection_radius = 1.0;
    seeker.locomotor_surfaces = SURFACE_GROUND;
    seeker.can_path_through_units = false;
    objects.admit(seeker.id, seeker);

    let mut parked = Object::new(inf_t, ObjectId(2), Team::USA);
    parked.set_position(to);
    parked.owner_player_id = Some(0);
    parked.selection_radius = 1.0;
    stamp_fixed(&mut sys.grid, &parked, (-1, -1));
    objects.admit(parked.id, parked);

    sys.grid.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    sys.bind_seeker_from_mover(objects.read(), Some(ObjectId(1)));
    sys.apply_seeker_human_flag(objects.read());

    let without = sys
        .find_closest_path(
            from,
            to,
            SURFACE_GROUND,
            false,
            true,
            0.2,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            objects.read(),
            ObjectId(1),
        )
        .expect("closest without tunnel").coords();
    let without_cell = sys.grid.world_to_grid(*without.last().unwrap());
    assert_ne!(
        without_cell, goal,
        "without canPathThroughUnits must walk to a nearby empty cell, end={without_cell:?}"
    );

    objects
        .get_mut(&ObjectId(1))
        .unwrap()
        .can_path_through_units = true;
    sys.bind_seeker_from_mover(objects.read(), Some(ObjectId(1)));
    assert!(
        sys.seeker_can_path_through_units,
        "bind must copy leftover canPathThroughUnits"
    );
    let with = sys
        .find_closest_path(
            from,
            to,
            SURFACE_GROUND,
            false,
            true,
            0.2,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            objects.read(),
            ObjectId(1),
        )
        .expect("closest with tunnel").coords();
    let with_cell = sys.grid.world_to_grid(*with.last().unwrap());
    assert_eq!(
        with_cell, goal,
        "canPathThroughUnits must accept the occupied goal, end={with_cell:?}"
    );
}

/// hq-7tj9x: closest path around a blocked factory does not walk through it.
#[test]
fn find_closest_path_does_not_cut_through_building() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    for y in 0..12 {
        sys.grid
            .set_cell_type(GridPos::new(8, y), PathfindCellType::Impassable);
    }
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
            SURFACE_GROUND,
            false,
            true,
            0.2,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            super::super::standalone_path_fixture().read(),
            crate::game_logic::ObjectId(1),
        )
        .expect("closest path").coords();
    let crosses = path
        .iter()
        .any(|p| sys.grid.cell_type(sys.grid.world_to_grid(*p)) == PathfindCellType::Impassable);
    assert!(
        !crosses,
        "closest crate rebuild must not stand on Impassable, path={path:?}"
    );
}

#[test]
fn find_closest_path_penalizes_flat_cliff_and_obstacle_cells_like_cpp() {
    use crate::game_logic::pathfinding::PathfindingGround;

    // 1) Flat cliff surcharge (+7*COST_DIAGONAL = +98): a cliff-capable mover
    // on flat terrain prefers a 1-row clear detour (+20..+28) over crossing a
    // flat cliff cell (+98).
    let mut cliff_sys = PathfindingSystem::new(120.0, 120.0);
    cliff_sys
        .grid
        .set_cell_type(GridPos::new(4, 4), PathfindCellType::Cliff);
    let from = cliff_sys
        .grid
        .grid_to_world(GridPos::new(2, 4), &PathfindingGround::Flat(0.0));
    let to = cliff_sys
        .grid
        .grid_to_world(GridPos::new(6, 4), &PathfindingGround::Flat(0.0));
    let cliff_path = cliff_sys
        .find_closest_path(
            from,
            to,
            SURFACE_GROUND | SURFACE_CLIFF,
            false,
            true,
            0.0,
            &PathfindingGround::Flat(0.0),
            super::super::standalone_path_fixture().read(),
            crate::game_logic::ObjectId(1),
        )
        .expect("cliff-capable closest path")
        .coords();
    assert!(
        !cliff_path
            .iter()
            .any(|p| cliff_sys.grid.world_to_grid(*p) == GridPos::new(4, 4)),
        "flat cliff +98 surcharge must make A* detour around (4,4), path={cliff_path:?}"
    );

    // 2) Obstacle surcharge (+100*COST_ORTHOGONAL = +1000): an air-capable mover
    // (for which CELL_OBSTACLE is valid) detours around a single obstacle cell
    // rather than paying +1000.
    let mut obs_sys = PathfindingSystem::new(120.0, 120.0);
    obs_sys
        .grid
        .set_cell_type(GridPos::new(4, 4), PathfindCellType::Obstacle);
    let obs_path = obs_sys
        .find_closest_path(
            from,
            to,
            SURFACE_AIR,
            false,
            true,
            0.0,
            &PathfindingGround::Flat(0.0),
            super::super::standalone_path_fixture().read(),
            crate::game_logic::ObjectId(1),
        )
        .expect("air mover closest path")
        .coords();
    assert!(
        !obs_path
            .iter()
            .any(|p| obs_sys.grid.world_to_grid(*p) == GridPos::new(4, 4)),
        "obstacle +1000 surcharge must make A* detour around (4,4), path={obs_path:?}"
    );
}

#[test]
fn find_closest_path_does_not_stop_at_4000_expansions() {
    use crate::game_logic::pathfinding::PathfindingGround;

    // Build a serpentine corridor of >4,200 cells whose distance to the goal
    // stays well within C++'s 2x screen-distance prune (`distSqr <= 4*closest`),
    // so only an artificial expansion cap (the removed MAX_EXPAND=4000) could
    // stop the search before reaching the goal.
    let mut sys = PathfindingSystem::new(2300.0, 1000.0);
    // Vertical walls at even columns x = 2, 4, ..., 88 (44 walls -> 45 strips
    // of height 96 -> ~4,360 corridor cells before breaking out toward goal).
    let mut wall_x = 2;
    let mut gap_bottom = true;
    while wall_x <= 88 {
        let gap_y = if gap_bottom { sys.grid.height - 2 } else { 1 };
        for y in 0..sys.grid.height {
            if y != gap_y {
                sys.grid
                    .set_cell_type(GridPos::new(wall_x, y), PathfindCellType::Impassable);
            }
        }
        wall_x += 2;
        gap_bottom = !gap_bottom;
    }
    // Keep top/bottom borders closed inside the corridor box x <= 88.
    for x in 0..=88 {
        sys.grid
            .set_cell_type(GridPos::new(x, 0), PathfindCellType::Impassable);
        sys.grid.set_cell_type(
            GridPos::new(x, sys.grid.height - 1),
            PathfindCellType::Impassable,
        );
    }
    let start_cell = GridPos::new(1, 1);
    let goal_cell = GridPos::new(220, 50);
    let from = sys
        .grid
        .grid_to_world(start_cell, &PathfindingGround::Flat(0.0));
    let to = sys
        .grid
        .grid_to_world(goal_cell, &PathfindingGround::Flat(0.0));
    let path = sys
        .find_closest_path(
            from,
            to,
            SURFACE_GROUND,
            false,
            true,
            0.0,
            &PathfindingGround::Flat(0.0),
            super::super::standalone_path_fixture().read(),
            crate::game_logic::ObjectId(1),
        )
        .expect("serpentine path > 4000 expansions must still reach goal")
        .coords();
    let end_cell = sys.grid.world_to_grid(*path.last().expect("end"));
    assert_eq!(
        end_cell, goal_cell,
        "findClosestPath must continue past 4000 popped cells until the open list reaches the goal"
    );
}

/// hq-hy7cu: closest search hops onto a deck cell via checkChangeLayers.
#[test]
fn find_closest_path_hops_connect_layer_onto_deck() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    sys.grid.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let deck = GridPos::new(5, 5);
    let world = sys.grid.grid_to_world(
        deck,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let on_deck = Vec3::new(world.x, 20.0, world.z);
    let layer = sys.grid.layer_for_destination(
        on_deck,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_ne!(
        layer,
        PathfindLayerEnum::Ground,
        "deck click must pick the span"
    );
    let from = sys.grid.grid_to_world(
        GridPos::new(1, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path = sys
        .find_closest_path(
            from,
            on_deck,
            SURFACE_GROUND,
            false,
            true,
            0.2,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            super::super::standalone_path_fixture().read(),
            crate::game_logic::ObjectId(1),
        )
        .expect("closest onto deck").coords();
    let end = *path.last().expect("end");
    let end_layer = sys.grid.layer_for_destination(
        Vec3::new(end.x, end.y.max(20.0), end.z),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        end_layer != PathfindLayerEnum::Ground || end.y > 5.0,
        "closest dest should be the deck cell, end={end:?} layer={end_layer:?}"
    );
}

/// hq-hy7cu: flee search also hops connect-layer.

/// hq-cg5on: snapClosestGoalPosition offsets off an occupied pad cell.
#[test]
fn snap_closest_goal_avoids_fixed_occupant() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    sphere(&mut tmpl, 1.0);
    let mut parked = Object::new(tmpl, ObjectId(7), Team::USA);
    let pad = sys.grid.grid_to_world(
        GridPos::new(8, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    parked.set_position(pad);
    parked.owner_player_id = Some(0);
    parked.selection_radius = 1.0;
    stamp_fixed(&mut sys.grid, &parked, (-1, -1));
    objects.admit(parked.id, parked);
    sys.grid.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    sys.seeker_id = Some(ObjectId(8));
    sys.seeker_player = Some(0);
    let snapped = sys.snap_closest_goal_position(
        pad,
        SURFACE_GROUND,
        false,
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let snapped_cell = sys.grid.world_to_grid(snapped);
    assert_ne!(
        snapped_cell,
        GridPos::new(8, 8),
        "snap must leave the occupied pad, got {snapped:?}"
    );
    let d = (snapped_cell.x - 8).abs() + (snapped_cell.y - 8).abs();
    assert!(d <= 2, "snap should stay in the 3×3, cell={snapped_cell:?}");
}

/// hq-hlj28: processPathfindQueue stops at PATHFIND_CELLS_PER_FRAME.
#[test]
fn process_pathfind_queue_stops_at_cell_budget() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    sys.set_pathfind_cells_per_frame(1);
    let mk = |id: u32, z: f32| PendingHostPath {
        unit_id: ObjectId(id),
        start: Vec3::new(10.0, 0.0, z),
        destination: Vec3::new(80.0, 0.0, z),
        waypoints: Vec::new(),
        aircraft: false,
        surfaces: SURFACE_GROUND,
        is_crusher: false,
        ignore_obstacle: None,
        adjust_destinations: true,
        follow_path_appends: Vec::new(),
    };
    assert!(sys.queue_path(mk(1, 10.0)));
    assert!(sys.queue_path(mk(2, 30.0)));
    assert!(sys.queue_path(mk(3, 50.0)));
    assert_eq!(sys.pending_path_count(), 3);
    let mut objects = HostObjectStore::new();
    for id in 1..=3 {
        let mut template = crate::game_logic::ThingTemplate::new("QueuedRanger");
        template.add_kind_of(crate::game_logic::KindOf::Infantry);
        let mut actor = crate::game_logic::Object::new(template, ObjectId(id), crate::game_logic::Team::USA);
        actor.set_position(Vec3::new(10.0, 0.0, 10.0 + 20.0 * (id - 1) as f32));
        objects.admit(actor.id, actor);
    }
    sys.begin_pathfind_queue_frame();
    let mut processed = 0usize;
    while sys.pathfind_budget_remaining() {
        let Some(req) = sys.pop_pending_path() else {
            break;
        };
        let _ = sys.find_path_ex(
            Vec3::new(10.0, 0.0, 10.0 + 20.0 * (req.unit_id.0 - 1) as f32),
            Vec3::new(80.0, 0.0, 10.0 + 20.0 * (req.unit_id.0 - 1) as f32),
            objects.read(),
            false,
            Some(req.unit_id),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        processed += 1;
        if processed > 8 {
            break;
        }
    }
    assert_eq!(
        processed, 1,
        "budget 1 cell must stop after the first search"
    );
    assert_eq!(
        sys.pending_path_count(),
        2,
        "later waiters stay queued for a later frame"
    );
}

/// hq-xa155: ignoreObstacle footprint cells reach crate A*.
#[test]
fn ignore_obstacle_walks_through_owned_footprint() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(120.0, 80.0);
    for y in 0..8 {
        sys.grid.set_cell_obstacle_owned(
            GridPos::new(5, y),
            false,
            false,
            9,
            Some(0),
            Some(Team::USA),
        );
    }
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(1), Team::USA);
    let start = Vec3::new(20.0, 0.0, 35.0);
    let goal = Vec3::new(90.0, 0.0, 35.0);
    unit.set_position(start);
    unit.owner_player_id = Some(0);
    let mut objects = HostObjectStore::new();
    objects.admit(unit.id, unit);

    let blocked = sys.find_path_ex_surfaces(
        start,
        goal,
        objects.read(),
        false,
        SURFACE_GROUND,
        false,
        Some(ObjectId(1)),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        blocked.is_none()
            || blocked
                .as_ref()
                .is_some_and(|p| { !p.coords().iter().any(|wp| sys.grid.world_to_grid(*wp).x == 5) }),
        "without ignore, factory footprint stays a wall"
    );
    let crosses_owned_footprint = |grid: &PathfindingGrid, path: &[Vec3]| {
        path.windows(2).any(|segment| {
            let from = segment[0];
            let to = segment[1];
            let dx = to.x - from.x;
            let dz = to.z - from.z;
            let distance = (dx * dx + dz * dz).sqrt();
            let steps = (distance / 2.5).ceil().max(1.0) as i32;
            (0..=steps).any(|step| {
                let t = step as f32 / steps as f32;
                let cell = grid.world_to_grid(Vec3::new(from.x + dx * t, 0.0, from.z + dz * t));
                cell.x == 5 && (0..8).contains(&cell.y)
            })
        })
    };
    assert!(
        !blocked
            .as_ref()
            .is_some_and(|path| crosses_owned_footprint(&sys.grid, &path.coords())),
        "without ignore, no optimized segment may cut through the owned footprint: {blocked:?}"
    );

    sys.set_ignore_obstacle(Some(ObjectId(9)));
    let through = sys
        .find_path_ex_surfaces(
            start,
            goal,
            objects.read(),
            false,
            SURFACE_GROUND,
            false,
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("ignoreObstacle must walk the ignored footprint").coords();
    assert!(
        crosses_owned_footprint(&sys.grid, &through),
        "an optimized segment must cross the ignored CELL_OBSTACLE footprint, path={through:?}"
    );
    sys.set_ignore_obstacle(None);
}

/// C++ processPathfindQueue calls doPathfind, which reads getIgnoredObstacleID
/// live. An id written after queueForPath must win over the enqueue snapshot.
#[test]
fn queued_search_uses_ignore_written_after_enqueue() {
    use crate::game_logic::{GameLogic, KindOf, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut mover_t = ThingTemplate::new("LiveIgnoreRanger");
    mover_t.add_kind_of(KindOf::Infantry);
    logic.templates.insert("LiveIgnoreRanger".into(), mover_t);
    let mut wall_t = ThingTemplate::new("LiveIgnoreWall");
    wall_t.add_kind_of(KindOf::Structure);
    logic.templates.insert("LiveIgnoreWall".into(), wall_t);
    let from = Vec3::new(10.0, 0.0, 10.0);
    let goal = Vec3::new(160.0, 0.0, 10.0);
    let wall = logic
        .create_object("LiveIgnoreWall", Team::USA, goal)
        .expect("wall");
    let mover = logic
        .create_object("LiveIgnoreRanger", Team::USA, from)
        .expect("mover");
    if let Some(unit) = logic.host_object_mut(mover) {
        unit.movement.max_speed = 20.0;
    }
    let wall_x = {
        let grid = &logic.pathfinding_system.grid;
        let start_cell = grid.world_to_grid(from);
        let goal_cell = grid.world_to_grid(goal);
        (start_cell.x + goal_cell.x) / 2
    };
    let height = logic.pathfinding_system.grid.height();
    for y in 0..height {
        logic.pathfinding_system.grid.set_cell_obstacle_owned(
            GridPos::new(wall_x, y),
            false,
            false,
            wall.0,
            None,
            None,
        );
    }
    let decoy = ObjectId(wall.0.wrapping_add(1000));
    logic.force_map_loaded_for_path_test(true);
    assert!(logic.assign_unit_path_ignoring(mover, goal, &[], Some(decoy)));
    let queued: Vec<_> = logic
        .snapshot_pending_host_paths()
        .into_iter()
        .map(|req| req.ignore_obstacle)
        .collect();
    assert_eq!(
        queued,
        vec![Some(decoy)],
        "the queued view reflects the current actor"
    );
    if let Some(unit) = logic.host_object_mut(mover) {
        unit.ignored_obstacle_id = Some(wall);
    }
    let _ = logic.process_pathfind_queue();
    let path = logic
        .host_object(mover)
        .expect("mover")
        .movement
        .path
        .clone();
    let xs: Vec<i32> = path
        .iter()
        .map(|wp| logic.pathfinding_system.grid.world_to_grid(*wp).x)
        .collect();
    let crosses = xs.windows(2).any(|w| {
        let lo = w[0].min(w[1]);
        let hi = w[0].max(w[1]);
        lo <= wall_x && wall_x <= hi
    });
    assert!(
        crosses,
        "search must use the ignore written after enqueue, xs={xs:?} wall={wall_x}"
    );
}

/// hq-gsdys: seeker flags come from the mover, not nearest living object.
#[test]
fn find_path_ex_surfaces_uses_mover_not_nearest() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut dozer_t = ThingTemplate::new("AmericaDozer");
    dozer_t.add_kind_of(KindOf::Dozer);
    dozer_t.add_kind_of(KindOf::Vehicle);
    let mut dozer = Object::new(dozer_t, ObjectId(1), Team::USA);
    dozer.set_position(Vec3::new(20.0, 0.0, 20.0));
    dozer.owner_player_id = Some(0);
    objects.admit(dozer.id, dozer);
    let mut inf_t = ThingTemplate::new("Ranger");
    inf_t.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(inf_t, ObjectId(2), Team::USA);
    inf.set_position(Vec3::new(80.0, 0.0, 20.0));
    inf.owner_player_id = Some(0);
    objects.admit(inf.id, inf);

    let hop = Vec3::new(90.0, 0.0, 20.0);
    let goal = Vec3::new(150.0, 0.0, 20.0);
    let _ = sys.find_path_ex_surfaces(
        hop,
        goal,
        objects.read(),
        false,
        SURFACE_GROUND,
        false,
        Some(ObjectId(1)),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(sys.seeker_id, Some(ObjectId(1)));
    assert!(sys.seeker_is_dozer, "mover dozer must keep dozerHack");
    assert!(
        !sys.seeker_is_infantry,
        "nearest infantry must not steal seeker"
    );

    let _ = sys.find_path_ex_surfaces(
        hop,
        goal,
        objects.read(),
        false,
        SURFACE_GROUND,
        false,
        None,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(sys.seeker_id, None, "no mover → no nearest-object steal");
    assert!(!sys.seeker_is_dozer);
    assert!(!sys.seeker_is_infantry);
}

/// hq-0h1vk / hq-hlj28: crate search accounts cells for the queue budget.
#[test]
fn find_path_via_crate_notes_cells_allocated() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let objects = HostObjectStore::new();
    let _ = sys.find_path_ex(
        Vec3::new(10.0, 0.0, 10.0),
        Vec3::new(80.0, 0.0, 10.0),
        objects.read(),
        false,
        None,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        sys.cumulative_cells_allocated() > 0,
        "crate A* must add m_cumulativeCellsAllocated"
    );
}

/// hq-xl5vj: BLAST_CRATER skips the airborne height gate and never unstamps.
#[test]
fn blast_crater_stamps_above_terrain_and_survives_remove() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut crater_t = ThingTemplate::new("ScriptedBlastCrater");
    crater_t.add_kind_of(KindOf::Structure);
    crater_t.add_kind_of(KindOf::BlastCrater);
    let mut crater = Object::new(crater_t, ObjectId(7), Team::Neutral);
    crater.set_position(Vec3::new(80.0, 50.0, 80.0));
    crater.selection_radius = 20.0;
    objects.admit(crater.id, crater);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let cell = sys.grid.world_to_grid(Vec3::new(80.0, 50.0, 80.0));
    assert!(
        sys.grid.is_static_blocked(cell),
        "C++ height gate excepts KINDOF_BLAST_CRATER"
    );

    let mut floating_t = ThingTemplate::new("HoverPad");
    floating_t.add_kind_of(KindOf::Structure);
    let mut floating = Object::new(floating_t, ObjectId(8), Team::USA);
    floating.set_position(Vec3::new(40.0, 50.0, 40.0));
    floating.selection_radius = 20.0;
    objects.admit(floating.id, floating);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let air_cell = sys.grid.world_to_grid(Vec3::new(40.0, 50.0, 40.0));
    assert!(
        !sys.grid.is_static_blocked(air_cell),
        "non-crater airborne structure still skips classify"
    );

    objects.clear();
    sys.grid.clear_static_blocks();
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        sys.grid.is_static_blocked(cell),
        "C++ never removes BLAST_CRATER footprints"
    );
}

/// hq-zqfpa: getAircraftPath first node is dest altitude; detours keep offset Y.
#[test]
fn aircraft_path_first_node_uses_dest_altitude() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let objects = HostObjectStore::new();
    let start = Vec3::new(10.0, 20.0, 10.0);
    let goal = Vec3::new(80.0, 50.0, 90.0);
    let path = sys
        .find_path_ex(
            start,
            goal,
            objects.read(),
            true,
            None,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("aircraft two-node path").coords();
    assert_eq!(path.len(), 2);
    assert!(
        (path[0].x - start.x).abs() < 0.01 && (path[0].z - start.z).abs() < 0.01,
        "first node keeps unit XY"
    );
    assert!(
        (path[0].y - goal.y).abs() < 0.01,
        "C++ pos.z = to->z: first node is dest altitude, got {}",
        path[0].y
    );
    assert!((path[1].y - goal.y).abs() < 0.01);

    let mut objects = HostObjectStore::new();
    let mut jet_t = ThingTemplate::new("Raptor");
    jet_t.add_kind_of(KindOf::Aircraft);
    let mut jet = Object::new(jet_t, ObjectId(1), Team::USA);
    jet.set_position(start);
    jet.loco_appearance = LocomotorAppearance::Wings;
    objects.admit(jet.id, jet);
    let mut bldg_t = ThingTemplate::new("CommandCenter");
    bldg_t.add_kind_of(KindOf::Structure);
    bldg_t.add_kind_of(KindOf::AircraftPathAround);
    let mut bldg = Object::new(bldg_t, ObjectId(2), Team::USA);
    bldg.set_position(Vec3::new(45.0, 0.0, 50.0));
    bldg.selection_radius = 30.0;
    objects.admit(bldg.id, bldg);
    let detoured = sys
        .find_path_ex(
            start,
            goal,
            objects.read(),
            true,
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("wings path").coords();
    assert!(
        (detoured[0].y - goal.y).abs() < 0.01,
        "first node stays dest altitude after detour, got {}",
        detoured[0].y
    );
    if detoured.len() > 2 {
        let mid_ys: Vec<f32> = detoured[1..detoured.len() - 1]
            .iter()
            .map(|p| p.y)
            .collect();
        assert!(
            mid_ys.iter().any(|y| (*y - start.y).abs() > 0.01),
            "detour nodes must not be flattened to start Y, mids={mid_ys:?}"
        );
    }
}

/// hq-wuufk: C++ adjustCoordToCell — infantry cell center, vehicle +0.05 inset.
#[test]
fn adjust_coord_to_cell_centers_infantry_insets_vehicles() {
    let g = open_grid(16, 16);
    let cell = GridPos::new(3, 4);
    let origin = g.grid_to_world(
        cell,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let size = g.grid_size();
    let center = g.adjust_coord_to_cell(
        cell,
        true,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let inset = g.adjust_coord_to_cell(
        cell,
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        (center.x - (origin.x + size * 0.5)).abs() < 0.001
            && (center.z - (origin.z + size * 0.5)).abs() < 0.001,
        "infantry must plant on cell center, got {center:?} origin={origin:?}"
    );
    assert!(
        (inset.x - (origin.x + size * 0.05)).abs() < 0.001
            && (inset.z - (origin.z + size * 0.05)).abs() < 0.001,
        "vehicle must use C++ (cell+0.05)*size, got {inset:?} origin={origin:?}"
    );
    assert!(
        (inset.x - origin.x).abs() > 0.2,
        "vehicle inset must not be the cell-origin corner"
    );
}

/// hq-wuufk: even-diameter dest near a cell boundary seeds the next cell.
#[test]
fn vehicle_adjust_destination_seeds_half_cell() {
    let g = open_grid(20, 20);
    let (_, center) = PathfindingGrid::radius_and_center(8.0, 10.0);
    assert!(
        !center,
        "selection_radius 8 must be even-diameter / !center"
    );
    let dest = Vec3::new(19.9, 0.0, 5.0);
    assert_eq!(
        g.world_to_grid(dest),
        GridPos::new(1, 0),
        "truncate-toward-zero stays in cell 1"
    );
    // C++ updatePos/updateGoal !centerInCell applies
    // REAL_TO_INT_FLOOR(0.5 + coord/CELL) on BOTH axes (AIPathfind.cpp:9748-9753);
    // REAL_TO_INT_FLOOR is a true floor (Lib/BaseType.h:195-226). z=5.0 →
    // floor(0.5 + 0.5) = 1, so the seed advances on y as well as x.
    assert_eq!(
        g.cell_for_unit_position(dest, false),
        GridPos::new(2, 1),
        "C++ half-cell seed must advance past the far cell edge"
    );
    assert_eq!(
        g.cell_for_unit_position(dest, true),
        GridPos::new(1, 0),
        "infantry / centerInCell still truncates"
    );
}

/// hq-wuufk: live crate path emits adjustCoordToCell, not cell origins.
#[test]
fn crate_path_uses_adjust_coord_to_cell_not_corners() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let size = sys.grid.grid_size();
    let start = Vec3::new(20.0, 0.0, 20.0);
    let goal = Vec3::new(80.0, 0.0, 20.0);

    let mut inf_objects = HostObjectStore::new();
    let mut inf_t = ThingTemplate::new("Ranger");
    inf_t.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(inf_t, ObjectId(1), Team::USA);
    inf.set_position(start);
    inf.selection_radius = 1.0;
    inf_objects.admit(inf.id, inf);
    let inf_path = sys
        .find_path_ex(
            start,
            goal,
            inf_objects.read(),
            false,
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("infantry path").coords();
    assert!(inf_path.len() >= 2);
    assert!(
        (inf_path[0].x - start.x).abs() < 0.01 && (inf_path[0].z - start.z).abs() < 0.01,
        "first node stays unit feet"
    );
    for p in &inf_path[1..] {
        let cell = sys.grid.world_to_grid(*p);
        let origin = sys.grid.grid_to_world(
            cell,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        assert!(
            (p.x - origin.x - size * 0.5).abs() < 0.25
                && (p.z - origin.z - size * 0.5).abs() < 0.25,
            "infantry waypoint {p:?} must be cell center, origin={origin:?}"
        );
    }

    let mut veh_objects = HostObjectStore::new();
    let mut veh_t = ThingTemplate::new("CrusaderTank");
    veh_t.add_kind_of(KindOf::Vehicle);
    veh_t.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    veh_t.geometry_info.major_radius = 8.0;
    veh_t.geometry_info.authored = true;
    let mut veh = Object::new(veh_t, ObjectId(2), Team::USA);
    veh.set_position(start);
    veh.selection_radius = 8.0;
    veh_objects.admit(veh.id, veh);
    let veh_path = sys
        .find_path_ex(
            start,
            goal,
            veh_objects.read(),
            false,
            Some(ObjectId(2)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("vehicle path").coords();
    assert!(veh_path.len() >= 2);
    for p in &veh_path[1..] {
        let cell = sys.grid.world_to_grid(*p);
        let origin = sys.grid.grid_to_world(
            cell,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        assert!(
            (p.x - origin.x - size * 0.05).abs() < 0.25
                && (p.z - origin.z - size * 0.05).abs() < 0.25,
            "vehicle waypoint {p:?} must be C++ +0.05 inset, origin={origin:?}"
        );
        assert!(
            (p.x - origin.x).abs() > 0.2 || (p.z - origin.z).abs() > 0.2,
            "vehicle must not walk the cell-origin corner, p={p:?} origin={origin:?}"
        );
    }
}

/// hq-9hwau: patchPath skips occupied suffix nodes (parked allies).
#[test]
fn patch_path_skips_occupied_ally_waypoints() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let from = sys.grid.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mid = sys.grid.grid_to_world(
        GridPos::new(8, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let dest = sys.grid.grid_to_world(
        GridPos::new(16, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mut objects = HostObjectStore::new();
    let mut seeker_t = ThingTemplate::new("Ranger");
    seeker_t.add_kind_of(KindOf::Infantry);
    let mut seeker = Object::new(seeker_t, ObjectId(1), Team::USA);
    seeker.set_position(from);
    seeker.owner_player_id = Some(0);
    objects.admit(seeker.id, seeker);
    let mut parked_t = ThingTemplate::new("Humvee");
    parked_t.add_kind_of(KindOf::Vehicle);
    sphere(&mut parked_t, 4.0);
    let mut parked = Object::new(parked_t, ObjectId(9), Team::USA);
    parked.set_position(dest);
    parked.owner_player_id = Some(0);
    parked.crushable_level = 1;
    parked.selection_radius = 4.0;
    let parked_cell = stamp_fixed(&mut sys.grid, &parked, (-1, -1));
    objects.admit(parked.id, parked);
    assert!(
        sys.patch_path(
            from,
            &PathRoute::from_layered(vec![from, mid, dest], vec![PathfindLayerEnum::Ground as u8; 3]),
            SURFACE_GROUND,
            false,
            objects.read(),
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        )
        .is_none(),
        "C++ returns null when the last node itself is occupied"
    );

    objects.get_mut(&ObjectId(9)).unwrap().set_position(mid);
    stamp_fixed(&mut sys.grid, objects.get(&ObjectId(9)).unwrap(), parked_cell);
    let patched = sys
        .patch_path(
            from,
            &PathRoute::from_layered(vec![from, mid, dest], vec![PathfindLayerEnum::Ground as u8; 3]),
            SURFACE_GROUND,
            false,
            objects.read(),
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("must splice onto a still-clear dest suffix").coords();
    let last_cell = sys.grid.world_to_grid(*patched.last().unwrap());
    let dest_cell = sys.grid.world_to_grid(dest);
    assert_eq!(last_cell, dest_cell, "suffix must still reach dest");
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
    inf.selection_radius = 1.0;
    inf.locomotor_surfaces = SURFACE_GROUND;
    objects.admit(inf.id, inf);

    // Stale infantry seeker from a prior pathfind.
    sys.bind_seeker_from_mover(objects.read().with_players(&players), Some(ObjectId(1)));
    sys.apply_seeker_human_flag(objects.read().with_players(&players));
    assert!(sys.seeker_is_infantry);
    assert!(sys.seeker_is_human);
    assert!(sys.seeker_center_in_cell);

    let mut tank_t = ThingTemplate::new("Crusader");
    tank_t.add_kind_of(KindOf::Vehicle);
    tank_t.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    tank_t.geometry_info.major_radius = 8.0;
    tank_t.geometry_info.authored = true;
    let mut tank = Object::new(tank_t, ObjectId(2), Team::GLA);
    tank.set_position(Vec3::new(20.0, 0.0, 50.0));
    tank.owner_player_id = Some(2);
    tank.selection_radius = 8.0;
    tank.locomotor_surfaces = SURFACE_GROUND | SURFACE_WATER;
    objects.admit(tank.id, tank);

    let path = sys.find_attack_firing_position(
        Vec3::new(20.0, 0.0, 50.0),
        Vec3::new(150.0, 0.0, 50.0),
        80.0,
        objects.read().with_players(&players),
        false,
        Some(ObjectId(2)),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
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
    inf.selection_radius = 1.0;
    inf.locomotor_surfaces = SURFACE_GROUND;
    objects.admit(inf.id, inf);

    let path = sys
        .find_attack_firing_position(
            Vec3::new(20.0, 0.0, 50.0),
            Vec3::new(150.0, 0.0, 50.0),
            80.0,
            objects.read(),
            false,
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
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

/// hq-ykcav: crusher combiners merge fence↔clear so crushers cross fence-divided pockets.
#[test]
fn crusher_zones_join_fence_divided_banks() {
    let mut g = open_grid(8, 8);
    for y in 0..8 {
        g.set_cell_obstacle(GridPos::new(4, y), true, false);
    }
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        !g.quick_path_exists_for(from, to, SURFACE_GROUND),
        "non-crusher must see two zones across a fence line"
    );
    assert!(
        g.quick_path_exists_for_crusher(from, to, SURFACE_GROUND, true),
        "crusher combiners must join fence↔clear banks"
    );
    assert_ne!(
        g.path_zone(GridPos::new(1, 4)),
        g.path_zone(GridPos::new(6, 4)),
        "raw path_zones stay split; only crusher effective zone merges"
    );
}

/// hq-dypfr: adjustToPossibleDestination walks off an impassable seed.
#[test]
fn adjust_to_possible_destination_spirals_off_obstacle() {
    let mut g = open_grid(16, 16);
    g.set_cell_type(GridPos::new(8, 8), PathfindCellType::Obstacle);
    g.rebuild_path_zones();
    let start = g.grid_to_world(
        GridPos::new(2, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mut dest = g.grid_to_world(
        GridPos::new(8, 8),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        super::adjust_fixture(&g,
            start,
            &mut dest,
            SURFACE_GROUND,
            false,
            0.0,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        "must find a same-zone possible cell near the blocked seed"
    );
    let snapped = g.world_to_grid(dest);
    assert_ne!(snapped, GridPos::new(8, 8), "must leave the obstacle cell");
    assert_eq!(
        g.cell_type(snapped),
        PathfindCellType::Clear,
        "snapped dest must be Clear"
    );
}

/// hq-ykcav: crusher findPath crosses a fence line the zone pre-gate used to refuse.
#[test]
fn find_path_crusher_crosses_fence_line() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(160.0, 160.0);
    for y in 0..16 {
        sys.grid.set_cell_obstacle(GridPos::new(8, y), true, false);
    }
    sys.grid.rebuild_path_zones();
    let mut objects = HostObjectStore::new();
    let mut t = ThingTemplate::new("Overlord");
    t.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(t, ObjectId(1), Team::China);
    tank.set_position(Vec3::new(20.0, 0.0, 80.0));
    tank.crusher_level = 3;
    tank.selection_radius = 8.0;
    tank.locomotor_surfaces = SURFACE_GROUND;
    objects.admit(tank.id, tank);
    let path = sys.find_path_ex_surfaces(
        Vec3::new(20.0, 0.0, 80.0),
        Vec3::new(140.0, 0.0, 80.0),
        objects.read(),
        false,
        SURFACE_GROUND,
        true,
        Some(ObjectId(1)),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        path.is_some(),
        "crusher must path across a fence-divided pocket"
    );
}

/// hq-w1rig: createAWall rasters mobile vehicles that classify_object_footprint skips.
#[test]
fn create_wall_from_object_stamps_mobile_vehicle() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut tmpl = ThingTemplate::new("CivilianTrainEngine");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut train = Object::new(tmpl, ObjectId(7), Team::USA);
    train.set_position(Vec3::new(80.0, 0.0, 80.0));
    train.selection_radius = 15.0;
    assert!(
        sys.grid
            .classify_object_footprint(
                &train,
                false,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
            )
            .is_none(),
        "regular classify must still skip mobile vehicles"
    );
    sys.create_wall_from_object(&train);
    let cell = sys.grid.world_to_grid(train.get_position());
    assert!(
        sys.grid.is_static_blocked(cell),
        "createAWall must stamp a locomotive footprint"
    );
    sys.remove_wall_from_object(&train);
    assert!(
        !sys.grid.is_static_blocked(cell),
        "removeWall must undo the locomotive stamp"
    );
}

/// hq-00tq6 / hq-m8gg7: leftover computeQuickPath two-node leftover-installed.
#[test]
fn leftover_compute_quick_path_nodes_are_start_and_dest() {
    let start = Vec3::new(10.0, 3.0, 20.0);
    let dest = Vec3::new(50.0, 8.0, 40.0);
    let path = PathfindingSystem::leftover_compute_quick_path_nodes(start, dest);
    assert_eq!(path.len(), 2);
    assert_eq!(path[0], Vec3::new(10.0, 8.0, 20.0));
    assert_eq!(path[1], dest);
}

#[test]
fn leftover_off_map_start_gate_matches_leftover_ai_path() {
    use glam::Vec3 as Coord3D;
    use gamelogic::object::unit::leftover_should_force_direct_path_for_off_map_start;
    if let Ok(mut terrain) = gamelogic::terrain::get_terrain_logic().write() {
        terrain.reset();
    }
    assert!(leftover_should_force_direct_path_for_off_map_start(
        &Coord3D::new(-100.0, -100.0, 5.0),
        &Coord3D::new(-50.0, -25.0, 9.0),
    ));
    // C++ W3DTerrainLogic::getMaximumPathfindExtent starts at zero and
    // scans loaded boundaries. After reset there are none; Region3D uses
    // strict bounds, so even the origin is outside that empty extent.
    assert!(leftover_should_force_direct_path_for_off_map_start(
        &Coord3D::new(0.0, 0.0, 5.0),
        &Coord3D::new(-50.0, -25.0, 9.0),
    ));
    let sys = PathfindingSystem::new(200.0, 200.0);
    assert!(
        sys.leftover_should_force_direct_path_for_off_map_start(
            Vec3::new(-100.0, 5.0, -100.0),
            Vec3::new(-50.0, 9.0, -25.0),
            &PathfindingGround::Flat(0.0)
        ),
        "off-map start+dest leftover-installs computeQuickPath on live world bounds"
    );
    assert!(
        !sys.leftover_should_force_direct_path_for_off_map_start(
            Vec3::new(10.0, 5.0, 10.0),
            Vec3::new(-50.0, 9.0, -25.0),
            &PathfindingGround::Flat(0.0)
        ),
        "on-map start does not leftover-install off-map computeQuickPath"
    );
}

#[test]
fn leftover_line_passable_non_final_gate_skips_final_goal() {
    let sys = PathfindingSystem::new(200.0, 200.0);
    let start = Vec3::new(10.0, 0.0, 10.0);
    let dest = Vec3::new(80.0, 0.0, 10.0);
    assert!(
        !sys.leftover_should_use_direct_path_for_line_passable_non_final_goal(
            true,
            start,
            dest,
            SURFACE_GROUND,
            None,
        )
    );
    assert!(
        sys.leftover_should_use_direct_path_for_line_passable_non_final_goal(
            false,
            start,
            dest,
            SURFACE_GROUND,
            None,
        )
    );
    // Live host world is often origin-centered; leftover the_ai grid is 0..N.
    let centered = PathfindingSystem::new_with_origin(Vec3::new(-256.0, 0.0, -256.0), 512.0, 512.0);
    assert!(
        centered.leftover_should_use_direct_path_for_line_passable_non_final_goal(
            false,
            Vec3::new(-100.0, 0.0, -100.0),
            Vec3::new(-50.0, 0.0, -50.0),
            SURFACE_GROUND,
            None,
        ),
        "non-final line-passable must leftover-install onto live cells, not leftover the_ai"
    );
    let mut walled = PathfindingSystem::new(200.0, 200.0);
    for y in 0..20 {
        walled
            .grid
            .set_cell_type(GridPos::new(10, y), PathfindCellType::Impassable);
    }
    assert!(
        !walled.leftover_should_use_direct_path_for_line_passable_non_final_goal(
            false,
            Vec3::new(10.0, 0.0, 10.0),
            Vec3::new(180.0, 0.0, 10.0),
            SURFACE_GROUND,
            None,
        ),
        "blocked leftover isLinePassable must not leftover-install computeQuickPath"
    );
}

#[test]
fn assign_unit_path_non_final_line_passable_is_two_node() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.templates.insert("Ranger".into(), tmpl);
    let start = Vec3::new(10.0, 0.0, 10.0);
    let dest = Vec3::new(80.0, 0.0, 10.0);
    let id = logic
        .create_object("Ranger", Team::USA, start)
        .expect("ranger");
    if let Some(u) = logic.host_object_mut(id) {
        u.movement.max_speed = 20.0;
        u.is_safe_path = true;
        u.locomotor_surfaces = SURFACE_GROUND;
    }
    logic.force_map_loaded_for_path_test(true);
    assert!(logic.assign_unit_path_for_test(id, dest, &[]));
    let unit = logic.host_object(id).expect("unit");
    assert_eq!(
        unit.movement.path.len(),
        2,
        "leftover computeQuickPath is two-node start+dest"
    );
    assert!((unit.movement.path[0].x - start.x).abs() < 0.01);
    assert!((unit.movement.path[1].x - dest.x).abs() < 0.01);
}

#[test]
fn assign_unit_path_off_map_start_is_two_node() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    if let Ok(mut terrain) = gamelogic::terrain::get_terrain_logic().write() {
        terrain.reset();
    }
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.templates.insert("Ranger".into(), tmpl);
    // GameLogic::new world is -256..256. Start and dest are off that region.
    let start = Vec3::new(-300.0, 0.0, -300.0);
    let dest = Vec3::new(-280.0, 0.0, -280.0);
    let id = logic
        .create_object("Ranger", Team::USA, start)
        .expect("ranger");
    if let Some(u) = logic.host_object_mut(id) {
        u.movement.max_speed = 20.0;
        u.locomotor_surfaces = SURFACE_GROUND;
    }
    logic.force_map_loaded_for_path_test(true);
    assert!(
        logic.assign_unit_path_for_test(id, dest, &[]),
        "off-map start+dest must leftover-install computeQuickPath, not fail A*"
    );
    let unit = logic.host_object(id).expect("unit");
    assert_eq!(
        unit.movement.path.len(),
        2,
        "off-map computeQuickPath is two-node start+dest"
    );
    assert!((unit.movement.path[0].x - start.x).abs() < 0.01);
    assert!((unit.movement.path[1].x - dest.x).abs() < 0.01);
}

/// C++ `Object::getRelationship` -> `Team::getRelationship` consults the
/// player's per-team override before the player relation (Player.cpp
/// getRelationship(const Team*)), and checkForMovement asks it for every
/// occupant (AIPathfind.cpp:5037). A script team override reaches the very
/// next occupancy check in the overriding world only.
#[test]
fn team_relationship_override_reaches_occupancy_checks_per_world() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let build = || {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Seeker", true));
        world.add_player(Player::new(1, Team::GLA, "Occupant", false));
        let mut template = ThingTemplate::new("OverrideActor");
        template.add_kind_of(KindOf::Vehicle).set_health(100.0);
        world.templates.insert("OverrideActor".into(), template);
        let seeker = world
            .create_object_for_player("OverrideActor", 0, Vec3::new(95.0, 0.0, 95.0))
            .unwrap();
        let occupant = world
            .create_object_for_player("OverrideActor", 1, Vec3::new(55.0, 0.0, 55.0))
            .unwrap();
        for id in [seeker, occupant] {
            let actor = world.host_object_mut(id).unwrap();
            actor.crushable_level = 255;
            actor.crusher_level = 0;
        }
        world.host_object_mut(seeker).unwrap().team_instance_id = None;
        world.host_object_mut(occupant).unwrap().team_instance_id = Some(77);
        let mut grid = PathfindingGrid::new(100.0, 100.0, 10.0);
        let position = Vec3::new(55.0, 0.0, 55.0);
        grid.update_ground_goal_cell(occupant.0, 1.0, false, (-1, -1), position);
        let footprint = grid.path_position_footprint(world.host_object(occupant).unwrap());
        grid.update_path_position_cell(&footprint, (-1, -1), position);
        (world, grid, seeker)
    };
    let (mut overriding, mut overriding_grid, seeker) = build();
    let (peer, mut peer_grid, peer_seeker) = build();
    let cell = GridPos::new(5, 5);
    let cost = |grid: &mut PathfindingGrid, world: &GameLogic, seeker| {
        grid.bind_query_occupants(world.host_objects(), Some(seeker));
        grid.occupancy_extra_cost(cell, false)
    };
    assert_eq!(cost(&mut overriding_grid, &overriding, seeker), u32::MAX / 8);
    overriding
        .get_player_mut(0)
        .unwrap()
        .set_team_relationship_override(77, game_engine::common::game_common::Relationship::Allies);
    assert_eq!(
        cost(&mut overriding_grid, &overriding, seeker),
        3 * 14,
        "the overridden team is an allied fixed occupant"
    );
    assert_eq!(
        cost(&mut peer_grid, &peer, peer_seeker),
        u32::MAX / 8,
        "the same-ID peer world keeps its relationship"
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
    unit.locomotor_surfaces = SURFACE_GROUND;
    unit.weapon = Some(Weapon {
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
        objects.read(),
        false,
        Some(ObjectId(1)),
        &PathfindingGround::Flat(0.0),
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
    unit.locomotor_surfaces = SURFACE_GROUND;
    unit.weapon = Some(Weapon {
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
        start, target, Some(ObjectId(2)), 175.0, objects.read(), false, Some(ObjectId(1)), &ground,
    );
    let allocated_after_first = system.cumulative_cells_allocated();
    assert!(
        allocated_after_first > 0,
        "C++ cleanOpenAndClosedLists must charge the attack search cells"
    );
    let second = system.find_attack_firing_position_for_target(
        start, target, Some(ObjectId(2)), 175.0, objects.read(), false, Some(ObjectId(1)), &ground,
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

/// Batch C2: find_closest_path charges the C++ cell budget.
#[test]
fn find_closest_path_notes_cells_allocated() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let from = sys.grid.grid_to_world(
        GridPos::new(1, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let goal = sys.grid.grid_to_world(
        GridPos::new(15, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let _ = sys.find_closest_path(
        from,
        goal,
        SURFACE_GROUND,
        false,
        true,
        0.2,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        super::super::standalone_path_fixture().read(),
        crate::game_logic::ObjectId(1),
    );
    assert!(
        sys.cumulative_cells_allocated() > 0,
        "C++ cleanOpenAndClosedLists must charge closest-path cells"
    );
}
