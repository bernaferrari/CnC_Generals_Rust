use super::*;
use crate::game_logic::pathfinding::DestinationRules;

/// hq-zjbin: parked/taxiing aircraft do not stamp UNIT_PRESENT.
#[test]
fn grounded_aircraft_do_not_stamp_unit_present() {
    use crate::game_logic::{KindOf, Object, ObjectId, ObjectType, Team, ThingTemplate};
    let mut g = open_grid(16, 16);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("AmericaJetRaptor");
    tmpl.add_kind_of(KindOf::Aircraft);
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut jet = Object::new(tmpl, ObjectId(7), Team::USA);
    jet.identity.object_type = ObjectType::Aircraft;
    jet.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    jet.motion.locomotor.cur_locomotor_name = Some("TestWingLocomotor".into());
    jet.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    jet.status.airborne_target = false;
    jet.set_position(Vec3::new(55.0, 0.0, 55.0));
    jet.owner_player_id = Some(0);
    objects.admit(jet.id, jet);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let center = g.world_to_grid(Vec3::new(55.0, 0.0, 55.0));
    assert!(
        !g.is_blocked(center),
        "C++ updatePos never stamps air-movement UNIT_PRESENT"
    );
}

/// CPP AIUpdate.cpp:2339-2380: no current locomotor, HELD, and airborne
/// allow-to-fall each make an object ineligible for ground path occupancy.
#[test]
fn ground_movement_requires_live_ground_locomotor_and_not_held_or_falling() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};

    let mut mover = Object::new(ThingTemplate::new("TestMover"), ObjectId(70), Team::USA);
    mover.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    assert!(
        !PathfindingGrid::is_doing_ground_movement(&mover),
        "CPP isDoingGroundMovement returns false when m_curLocomotor is null"
    );

    mover.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
    assert!(PathfindingGrid::is_doing_ground_movement(&mover));

    mover.status.disabled.held = true;
    assert!(
        !PathfindingGrid::is_doing_ground_movement(&mover),
        "CPP HELD objects are not doing ground movement"
    );
    mover.status.disabled.held = false;

    mover.motion.physics_motion.allow_to_fall = true;
    mover.set_position(Vec3::new(20.0, 5.0, 20.0));
    assert!(mover.is_above_terrain());
    assert!(
        !PathfindingGrid::is_doing_ground_movement(&mover),
        "CPP airborne allow-to-fall objects are not doing ground movement"
    );

    // AIUpdate.cpp:2342-2345 special-cases an unmanned helicopter produced
    // at a helipad before checking current locomotor/surface state.
    let mut heli_template = ThingTemplate::new("AmericaHelicopterComanche");
    heli_template.add_kind_of(crate::game_logic::KindOf::ProducedAtHelipad);
    let mut parked_heli = Object::new(
        heli_template,
        ObjectId(71),
        Team::USA,
    );
    parked_heli.status.disabled.unmanned = true;
    assert!(
        PathfindingGrid::is_doing_ground_movement(&parked_heli),
        "CPP grounds an unmanned helipad-produced helicopter without a current locomotor"
    );
}

/// hq-2pdvs: invented Structure+radius>=20 set must not detour aircraft.
#[test]
fn tall_building_detour_requires_aircraft_path_around() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("WideBarracks");
    tmpl.add_kind_of(KindOf::Structure);
    let mut bldg = Object::new(tmpl, ObjectId(3), Team::USA);
    bldg.set_position(Vec3::new(50.0, 0.0, 0.0));
    bldg.display.selection_radius = 30.0;
    objects.admit(bldg.id, bldg);
    let from = Vec3::new(0.0, 40.0, 0.0);
    let to = Vec3::new(100.0, 40.0, 0.0);
    let path = PathfindingSystem::detour_path_around_tall_buildings(&[from, to], objects.read());
    assert_eq!(
        path.len(),
        2,
        "without AIRCRAFT_PATH_AROUND, no invented tall detour"
    );
    let adj = PathfindingSystem::circle_clips_tall_building(from, to, 80.0, objects.read(), None);
    assert!(adj.is_none(), "circleClips is AIRCRAFT_PATH_AROUND only");
}

/// hq-0i8ht: human checkForAdjust / A* stay inside m_logicalExtent.
#[test]
fn human_units_stay_in_logical_extent() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    sys.grid
        .set_logical_extent(GridPos::new(0, 0), GridPos::new(10, 10));
    sys.grid.set_query_is_human(true);

    assert!(sys.grid.in_logical_extent(GridPos::new(5, 5)));
    assert!(!sys.grid.in_logical_extent(GridPos::new(15, 5)));

    let inside = sys.grid.adjust_destination_on_layer(
        GridPos::new(5, 5),
        DestinationRules {
            surfaces: SURFACE_GROUND,
            is_crusher: false,
            seeker_player: Some(0),
            crusher_level: 0,
        },
        8,
        PathfindLayerEnum::Ground,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(inside.is_some(), "human dest inside logical extent is ok");

    let outside = sys.grid.adjust_destination_on_layer(
        GridPos::new(15, 5),
        DestinationRules {
            surfaces: SURFACE_GROUND,
            is_crusher: false,
            seeker_player: Some(0),
            crusher_level: 0,
        },
        4,
        PathfindLayerEnum::Ground,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    if let Some(adj) = outside {
        assert!(
            sys.grid.in_logical_extent(adj),
            "human adjust must not land outside m_logicalExtent"
        );
    }

    sys.grid.set_query_is_human(false);
    let ai = sys.grid.adjust_destination_on_layer(
        GridPos::new(15, 5),
        DestinationRules {
            surfaces: SURFACE_GROUND,
            is_crusher: false,
            seeker_player: Some(1),
            crusher_level: 0,
        },
        4,
        PathfindLayerEnum::Ground,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(ai.is_some(), "computer players may leave the logical map");

    let mut objects = HostObjectStore::new();
    let tmpl = ThingTemplate::new("Ranger");
    let mut unit = Object::new(tmpl, ObjectId(1), Team::USA);
    unit.set_position(Vec3::new(20.0, 0.0, 20.0));
    unit.owner_player_id = Some(0);
    objects.admit(unit.id, unit);
    sys.grid.set_query_is_human(true);
    let path = sys.find_path_ex(
        Vec3::new(20.0, 0.0, 20.0),
        Vec3::new(180.0, 0.0, 20.0),
        objects.read(),
        false,
        Some(ObjectId(1)),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    if let Some(path) = path {
        for p in &path.coords() {
            let cell = sys.grid.world_to_grid(*p);
            assert!(
                sys.grid.in_logical_extent(cell),
                "human A* waypoint {:?} outside logical extent",
                cell
            );
        }
    }
}

/// hq-8kkhs: dozerHack reaches live crate A*.
#[test]
fn dozer_hack_reaches_live_astar() {
    let mut sys = PathfindingSystem::new(120.0, 80.0);
    for y in 0..8 {
        sys.grid
            .set_cell_type(GridPos::new(5, y), PathfindCellType::Impassable);
    }
    sys.grid.set_cell_obstacle_owned(
        GridPos::new(5, 3),
        false,
        false,
        20,
        Some(0),
        Some(Team::USA),
    );

    let mut objects = HostObjectStore::new();
    let mut dozer_t = ThingTemplate::new("AmericaDozer");
    dozer_t.add_kind_of(KindOf::Dozer);
    dozer_t.add_kind_of(KindOf::Vehicle);
    let mut dozer = Object::new(dozer_t, ObjectId(1), Team::USA);
    dozer.set_position(Vec3::new(20.0, 0.0, 35.0));
    dozer.owner_player_id = Some(0);
    objects.admit(dozer.id, dozer);
    // dozerHack resolves the live obstacle object, not cached owner metadata.
    for (id, player, team) in [(20, 0, Team::USA), (21, 2, Team::GLA)] {
        let mut template = ThingTemplate::new("DozerGapOwner");
        template.add_kind_of(KindOf::Structure).set_health(100.0);
        let mut obstacle = Object::new(template, ObjectId(id), team);
        obstacle.owner_player_id = Some(player);
        objects.admit(obstacle.id, obstacle);
    }

    let start = Vec3::new(20.0, 0.0, 35.0);
    let goal = Vec3::new(90.0, 0.0, 35.0);
    let path = sys
        .find_path_ex(
            start,
            goal,
            objects.read(),
            false,
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("dozer must step through non-enemy CELL_OBSTACLE").coords();
    assert!(path.len() >= 2);

    let mut inf_t = ThingTemplate::new("Ranger");
    inf_t.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(inf_t, ObjectId(2), Team::USA);
    inf.set_position(start);
    inf.owner_player_id = Some(0);
    let mut inf_objects = HostObjectStore::new();
    inf_objects.admit(inf.id, inf);
    let blocked = sys.find_path_ex(
        start,
        goal,
        inf_objects.read(),
        false,
        Some(ObjectId(2)),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        blocked.is_none(),
        "non-dozer cannot dozerHack a CELL_OBSTACLE gap"
    );

    sys.grid.set_cell_obstacle_owned(
        GridPos::new(5, 3),
        false,
        false,
        21,
        Some(2),
        Some(Team::GLA),
    );
    let enemy = sys.find_path_ex(
        start,
        goal,
        objects.read(),
        false,
        Some(ObjectId(1)),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        enemy.is_none(),
        "dozer must not dozerHack an ENEMIES obstacle"
    );
}

/// hq-dtquay: dozerHack admits through enemy CELL_OBSTACLE only when seeker or
/// obstacle is an undetected defector (C++ AIPathfind.cpp:6215 / Object.cpp:1548).
#[test]
fn pathfind_cluster_dozer_defector_obstacle_relationship() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};

    fn wall_sys() -> PathfindingSystem {
        let mut sys = PathfindingSystem::new(120.0, 80.0);
        for y in 0..8 {
            sys.grid
                .set_cell_type(GridPos::new(5, y), PathfindCellType::Impassable);
        }
        sys
    }
    fn admit_dozer(objects: &mut HostObjectStore, id: u32, team: Team, player: u32) {
        let mut dozer_t = ThingTemplate::new("AmericaDozer");
        dozer_t.add_kind_of(KindOf::Dozer);
        dozer_t.add_kind_of(KindOf::Vehicle);
        let mut dozer = Object::new(dozer_t, ObjectId(id), team);
        dozer.set_position(Vec3::new(20.0, 0.0, 35.0));
        dozer.owner_player_id = Some(player);
        objects.admit(dozer.id, dozer);
    }
    let start = Vec3::new(20.0, 0.0, 35.0);
    let goal = Vec3::new(90.0, 0.0, 35.0);
    let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);

    // Enemy obstacle blocks ordinary dozer.
    {
        let mut sys = wall_sys();
        sys.grid.set_cell_obstacle_owned(
            GridPos::new(5, 3),
            false,
            false,
            21,
            Some(2),
            Some(Team::GLA),
        );
        let mut objects = HostObjectStore::new();
        admit_dozer(&mut objects, 1, Team::USA, 0);
        let mut enemy_t = ThingTemplate::new("GLABarracks");
        enemy_t.add_kind_of(KindOf::Structure);
        let mut enemy = Object::new(enemy_t, ObjectId(21), Team::GLA);
        enemy.owner_player_id = Some(2);
        objects.admit(enemy.id, enemy);
        assert!(
            sys.find_path_ex(start, goal, objects.read(), false, Some(ObjectId(1)), &ground)
                .is_none(),
            "enemy obstacle must block non-defector dozer"
        );
    }

    // Seeker undetected defector may pass the same enemy obstacle.
    {
        let mut sys = wall_sys();
        sys.grid.set_cell_obstacle_owned(
            GridPos::new(5, 3),
            false,
            false,
            21,
            Some(2),
            Some(Team::GLA),
        );
        let mut objects = HostObjectStore::new();
        admit_dozer(&mut objects, 1, Team::USA, 0);
        objects
            .get_mut(&ObjectId(1))
            .unwrap()
            .begin_undetected_defection(0, 600, false);
        assert!(
            objects.get(&ObjectId(1)).unwrap().is_undetected_defector(),
            "seeker must be undetected defector"
        );
        let mut enemy_t = ThingTemplate::new("GLABarracks");
        enemy_t.add_kind_of(KindOf::Structure);
        let mut enemy = Object::new(enemy_t, ObjectId(21), Team::GLA);
        enemy.owner_player_id = Some(2);
        objects.admit(enemy.id, enemy);
        assert!(
            sys.find_path_ex(start, goal, objects.read(), false, Some(ObjectId(1)), &ground)
                .is_some(),
            "undetected-defector seeker must dozerHack enemy obstacle"
        );
    }

    // Obstacle undetected defector also grants passage.
    {
        let mut sys = wall_sys();
        sys.grid.set_cell_obstacle_owned(
            GridPos::new(5, 3),
            false,
            false,
            21,
            Some(2),
            Some(Team::GLA),
        );
        let mut objects = HostObjectStore::new();
        admit_dozer(&mut objects, 1, Team::USA, 0);
        let mut enemy_t = ThingTemplate::new("GLABarracks");
        enemy_t.add_kind_of(KindOf::Structure);
        let mut enemy = Object::new(enemy_t, ObjectId(21), Team::GLA);
        enemy.owner_player_id = Some(2);
        enemy.begin_undetected_defection(0, 600, false);
        objects.admit(enemy.id, enemy);
        assert!(
            sys.find_path_ex(start, goal, objects.read(), false, Some(ObjectId(1)), &ground)
                .is_some(),
            "undetected-defector obstacle must admit dozerHack"
        );
    }

    // Stale obstacle id (no live object) must not grant passage.
    {
        let mut sys = wall_sys();
        sys.grid.set_cell_obstacle_owned(
            GridPos::new(5, 3),
            false,
            false,
            99,
            Some(2),
            Some(Team::GLA),
        );
        let mut objects = HostObjectStore::new();
        admit_dozer(&mut objects, 1, Team::USA, 0);
        assert!(
            sys.find_path_ex(start, goal, objects.read(), false, Some(ObjectId(1)), &ground)
                .is_none(),
            "missing obstacle object must not admit dozerHack"
        );
    }
}

/// Downhill-only movement rejects a sampled uphill step.
#[test]
fn downhill_only_will_not_step_up_a_sampled_ridge() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(80.0, 40.0);
    let w = sys.grid.width();
    let h = sys.grid.height();
    let mut heights = vec![0.0f32; (w * h) as usize];
    for y in 0..h {
        let idx = (y * w + 3) as usize;
        if let Some(slot) = heights.get_mut(idx) {
            *slot = 20.0;
        }
    }
    let ground_source = crate::game_logic::pathfinding::PathfindingGround::Coarse {
        values: &heights,
        width: w,
        height: h,
        origin: sys.grid.origin(),
        cell_size: sys.grid.grid_size(),
    };
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Ski");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(3), Team::USA);
    unit.motion.locomotor.downhill_only = true;
    unit.motion.locomotor.loco_appearance = crate::game_logic::LocomotorAppearance::LegsTwo;
    objects.admit(unit.id, unit);
    let from = sys.grid.grid_to_world(GridPos::new(1, 1), &ground_source);
    let to = sys.grid.grid_to_world(GridPos::new(5, 1), &ground_source);
    assert!(
        sys.find_path_ex(
            from,
            to,
            objects.read(),
            false,
            Some(ObjectId(3)),
            &ground_source
        )
        .is_none(),
        "downhill-only must not cross a 20-high ridge"
    );
    objects.get_mut(&ObjectId(3)).unwrap().motion.locomotor.downhill_only = false;
    assert!(
        sys.find_path_ex(
            from,
            to,
            objects.read(),
            false,
            Some(ObjectId(3)),
            &ground_source
        )
        .is_some(),
        "the same ridge is walkable when downhill-only is off"
    );
}
