//! Aircraft reservations are owned by the driving match's registered goals.
use super::super::*;
use crate::game_logic::pathfinding::AttackEnvelope;
use crate::game_logic::{GameLogic, KindOf, Object, ObjectId, ObjectType, Team, ThingTemplate};

fn aircraft(id: u32, appearance: LocomotorAppearance, goal: Vec3) -> Object {
    let mut template = ThingTemplate::new("GoalAircraft");
    template.add_kind_of(KindOf::Aircraft);
    template.add_kind_of(KindOf::Vehicle);
    let mut object = Object::new(template, ObjectId(id), Team::USA);
    object.identity.object_type = ObjectType::Aircraft;
    object.motion.locomotor.loco_appearance = appearance;
    object.motion.locomotor.cur_locomotor_name = Some("GoalAirLocomotor".into());
    object.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    object.display.selection_radius = 8.0;
    object.movement.target_position = Some(goal);
    object.motion.navigation.pathfind_goal_cell = (
        (goal.x / 10.0 + 0.5).floor() as i32,
        (goal.z / 10.0 + 0.5).floor() as i32,
    );
    object
}

fn stamp_fixture_goals(grid: &mut PathfindingGrid, objects: HostObjectRead<'_>) {
    grid.clear_dynamic_blocks();
    for object in objects.registered_values().rev() {
        grid.stamp_aircraft_goal_from_object(object);
    }
}

fn set_goal(world: &mut GameLogic, id: ObjectId, goal: Option<Vec3>) {
    world.objects.get_mut(&id).unwrap().movement.target_position = goal;
    if let Some(goal) = goal {
        world.register_path_goal(id, goal);
    } else {
        world.remove_registered_path_goal(id);
    }
}

fn adjusted(world: &GameLogic, seeker: ObjectId, dest: Vec3) -> Vec3 {
    world.pathfinding_system.adjust_target_destination(
        seeker.0,
        world.objects.read(),
        dest,
        AttackEnvelope { target_pos: dest + Vec3::new(60.0, 0.0, 0.0), source_radius: 8.0, target_radius: 0.0, attack_range: 200.0, min_range: 0.0 },
        8.0,
        &PathfindingGround::Flat(0.0),
    )
}

#[test]
fn aircraft_move_to_adjusts_claims_and_clips_the_spiral_seed_like_cpp() {
    let mut grid = PathfindingGrid::new(400.0, 400.0, 10.0);
    grid.set_logical_extent(GridPos::new(2, 2), GridPos::new(35, 35));
    let ground = PathfindingGround::Flat(20.0);
    let requested = Vec3::new(82.0, 300.0, 82.0);
    let centered = Vec3::new(85.0, 20.0, 85.0);
    let seeker = ObjectId(1);
    let unit = aircraft(seeker.0, LocomotorAppearance::Wings, requested);
    let mut objects = registered_path_fixture([(seeker, unit)]);
    let adjust = |grid: &PathfindingGrid, objects: HostObjectRead<'_>, goal| {
        grid.adjust_destination_for_object(&objects[&seeker], objects, goal, &ground)
            .unwrap()
    };
    assert_eq!(adjust(&grid, objects.read(), requested), centered);
    grid.stamp_aircraft_goal_cell(GridPos::new(8, 8), seeker.0);
    assert_eq!(adjust(&grid, objects.read(), requested), centered);

    grid.stamp_aircraft_goal_cell(GridPos::new(8, 8), 2);
    grid.set_cell_type(GridPos::new(9, 8), PathfindCellType::Obstacle);
    assert_eq!(
        adjust(&grid, objects.read(), requested),
        Vec3::new(95.0, 20.0, 85.0)
    );
    grid.set_cell_type(GridPos::new(9, 8), PathfindCellType::Cliff);
    assert_eq!(
        adjust(&grid, objects.read(), requested),
        Vec3::new(95.0, 20.0, 95.0)
    );
    assert_eq!(
        adjust(&grid, objects.read(), Vec3::new(-800.0, 300.0, 82.0)),
        Vec3::new(25.0, 20.0, 75.0)
    );

    grid.stamp_aircraft_goal_cell(GridPos::new(8, 8), 0);
    let unit = objects.get_mut(&seeker).unwrap();
    let mut shape = *unit.geometry_info();
    shape.major_radius = 8.0;
    unit.set_geometry_shape(shape);
    assert_eq!(
        adjust(&grid, objects.read(), Vec3::new(86.0, 300.0, 86.0)),
        Vec3::new(90.5, 20.0, 90.5)
    );
}

#[test]
fn aircraft_goal_projection_uses_half_cell_footprints_on_the_driving_grid() {
    let mut grid =
        PathfindingGrid::new_with_origin(Vec3::new(-40.0, 0.0, -30.0), 200.0, 200.0, 10.0);
    let goal = Vec3::new(36.0, 40.0, 46.0);
    let mut object = aircraft(7, LocomotorAppearance::Hover, goal);
    let mut shape = *object.geometry_info();
    shape.major_radius = 8.0;
    object.set_geometry_shape(shape);
    let cell = grid.cell_for_unit_position(goal, false);
    object.motion.navigation.pathfind_goal_cell = (cell.x, cell.y);
    assert_eq!(PathfindingGrid::radius_and_center(8.0, 10.0), (1, false));
    let mut objects = registered_path_fixture([(object.id, object)]);
    stamp_fixture_goals(&mut grid, objects.read());
    let claims = grid.aircraft_goal_claims(objects.read(), 8);
    let expected = HashSet::from([
        GridPos::new(7, 7),
        GridPos::new(7, 8),
        GridPos::new(8, 7),
        GridPos::new(8, 8),
    ]);
    assert_eq!(claims, expected);
    grid.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    for cell in expected {
        assert_eq!(grid.goal_aircraft(cell), 7);
    }
    assert_eq!(grid.goal_aircraft(GridPos::new(6, 6)), 0);
    let object = objects.get_mut(&ObjectId(7)).unwrap();
    object.display.selection_radius = 2.0;
    let mut shape = *object.geometry_info();
    shape.major_radius = 2.0;
    object.set_geometry_shape(shape);
    stamp_fixture_goals(&mut grid, objects.read());
    assert_eq!(
        grid.aircraft_goal_claims(objects.read(), 8),
        HashSet::from([GridPos::new(8, 8)])
    );
    assert!(
        grid.aircraft_goal_claims(objects.read(), 7).is_empty(),
        "own reservation is allowed"
    );
}

#[test]
fn aircraft_goal_projection_excludes_non_reserving_runtime_states() {
    let goal = Vec3::new(80.0, 40.0, 80.0);
    let mut object = aircraft(1, LocomotorAppearance::Hover, goal);
    let claims = |object: &Object| {
        let objects = registered_path_fixture([(object.id, object.clone())]);
        let mut grid = PathfindingGrid::new(200.0, 200.0, 10.0);
        stamp_fixture_goals(&mut grid, objects.read());
        grid.aircraft_goal_claims(objects.read(), 2)
    };
    assert!(!claims(&object).is_empty());
    object.motion.locomotor.cur_locomotor_name = None;
    assert!(claims(&object).is_empty());
    object.motion.locomotor.cur_locomotor_name = Some("GoalAirLocomotor".into());
    object.motion.locomotor.loco_appearance = LocomotorAppearance::Thrust;
    assert!(claims(&object).is_empty());
    object.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    object.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    assert!(
        claims(&object).is_empty(),
        "ground locomotor reserves a ground goal"
    );
    object.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    object.active_body_ledger.health.current = 0.0;
    assert!(
        claims(&object).is_empty(),
        "dead objects do not reserve goals"
    );
    object.active_body_ledger.health.current = object.active_body_ledger.health.maximum;
    object.template_mut().add_kind_of(KindOf::Immobile);
    assert!(claims(&object).is_empty());
}

#[test]
fn aircraft_attack_query_uses_current_goals_instead_of_old_occupancy() {
    let mut world = GameLogic::new();
    world.pathfinding_system = PathfindingSystem::new(300.0, 300.0);
    let dest = Vec3::new(75.0, 40.0, 75.0);
    world.objects.admit(
        ObjectId(1),
        aircraft(1, LocomotorAppearance::Hover, Vec3::new(180.0, 40.0, 180.0)),
    );
    world
        .objects
        .admit(ObjectId(2), aircraft(2, LocomotorAppearance::Wings, dest));
    stamp_fixture_goals(&mut world.pathfinding_system.grid, world.objects.read());
    ({
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
        world
            .pathfinding_system
            .grid
            .update_dynamic_obstacles(world.objects.read(), &ground_source)
    });
    let blocked = adjusted(&world, ObjectId(1), dest);
    set_goal(&mut world, ObjectId(2), None);
    let clear = adjusted(&world, ObjectId(1), dest);
    assert_ne!(
        blocked, clear,
        "clearing a live goal takes effect before another occupancy refresh"
    );
    let mut fresh = PathfindingSystem::new(300.0, 300.0);
    fresh.grid.update_dynamic_obstacles(
        world.objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(
        clear,
        fresh.adjust_target_destination(
            1,
            world.objects.read(),
            dest,
            AttackEnvelope { target_pos: dest + Vec3::new(60.0, 0.0, 0.0), source_radius: 8.0, target_radius: 0.0, attack_range: 200.0, min_range: 0.0 },
            8.0,
            &PathfindingGround::Flat(0.0),
        )
    );
}

#[test]
fn aircraft_search_includes_the_last_turn_and_stops_before_the_next_one() {
    let grid = PathfindingGrid::new(500.0, 500.0, 10.0);
    let dest = Vec3::new(205.0, 50.0, 205.0);
    let ground = PathfindingGround::Flat(3.0);
    let mut out = dest;
    // Turns 1, 3, ... 19 consume 420 steps. The 400-cell check happens
    // after the final southward leg, ten cells west and south of the seed.
    let last = Vec3::new(105.0, 3.0, 105.0);
    assert!(grid.adjust_target_destination(&mut out, 2.0, &HashSet::new(), &ground, |p| p == last));
    assert_eq!(out, last);
    let mut out = dest;
    let next = Vec3::new(115.0, 3.0, 105.0);
    assert!(!grid.adjust_target_destination(&mut out, 2.0, &HashSet::new(), &ground, |p| p == next));
    assert_eq!(out, dest);
}

#[test]
fn landing_finishes_each_turn_before_testing_the_search_budget() {
    let mut grid = PathfindingGrid::new(120.0, 120.0, 10.0);
    let seed = GridPos::new(5, 5);
    let layer = PathfindLayerEnum::Ground;
    for (x, y) in [(5, 5), (6, 5), (6, 6), (5, 6), (4, 6), (4, 5), (4, 4)] {
        let expected = GridPos::new(x, y);
        assert_eq!(grid.adjust_to_landing_destination(seed, 1, layer), Some(expected));
        grid.set_cell_type(expected, PathfindCellType::Obstacle);
    }
    assert_eq!(grid.adjust_to_landing_destination(seed, 6, layer), None);
    assert_eq!(grid.adjust_to_landing_destination(seed, 7, layer), Some(GridPos::new(5, 4)));
}

#[test]
fn aircraft_attack_spiral_preserves_original_candidate_order_and_failure() {
    let mut grid = PathfindingGrid::new(200.0, 200.0, 10.0);
    let dest = Vec3::new(75.0, 40.0, 75.0);
    let claims = HashSet::from([GridPos::new(7, 7)]);
    grid.set_cell_type(GridPos::new(8, 7), PathfindCellType::Water);
    let mut out = dest;
    assert!(grid.adjust_target_destination(
        &mut out, 2.0, &claims, &PathfindingGround::Flat(0.0), |_| true,
    ));
    assert_eq!(
        out,
        Vec3::new(85.0, 0.0, 75.0),
        "right first, aircraft may occupy water"
    );
    let mut impossible = dest;
    assert!(!grid.adjust_target_destination(
        &mut impossible, 2.0, &claims, &PathfindingGround::Flat(0.0), |_| false,
    ));
    assert_eq!(
        impossible, dest,
        "failed range search does not mutate the goal"
    );
    let mut off_map = Vec3::new(205.0, 40.0, 75.0);
    let before = off_map;
    assert!(!grid.adjust_target_destination(
        &mut off_map, 8.0, &HashSet::new(), &PathfindingGround::Flat(0.0), |_| true,
    ));
    assert_eq!(off_map, before);
}

#[test]
fn aircraft_attack_approach_uses_receiving_ground_and_cell_sized_inset() {
    fn world(height: f32) -> GameLogic {
        let mut world = GameLogic::new();
        world.pathfinding_system = PathfindingSystem::new(200.0, 200.0);
        let width = world.pathfinding_system.grid.width() as u32;
        let height_cells = world.pathfinding_system.grid.height() as u32;
        assert!(world.restore_terrain_heights_from_grid(
            width,
            height_cells,
            &vec![height; (width * height_cells) as usize],
        ));
        world.objects.admit(
            ObjectId(1),
            aircraft(1, LocomotorAppearance::Hover, Vec3::new(150.0, 40.0, 150.0)),
        );
        world
    }

    let low = world(12.0);
    let high = world(37.0);
    let dest = Vec3::new(75.0, 90.0, 75.0);
    let target = Vec3::new(100.0, 0.0, 80.5);
    // With the quarter-cell range adjustment, the 80.5 candidate is in
    // range but the old 80.05 candidate is not.
    let range = 21.25;
    assert_eq!(
        low.adjust_aircraft_attack_approach(ObjectId(1), dest, target, range, 0.0),
        Vec3::new(80.5, 12.0, 80.5),
    );
    assert_eq!(
        high.adjust_aircraft_attack_approach(ObjectId(1), dest, target, range, 0.0),
        Vec3::new(80.5, 37.0, 80.5),
    );
    assert_eq!(
        low.adjust_aircraft_attack_approach(ObjectId(1), dest, target, 2.5, 10000.0),
        dest,
        "an exhausted search must not modify the original destination",
    );
}

// Only the foreign Core sentinel and authored INI catalogs need isolation.
// The ordinary projection/spiral tests above have no global synchronization.
fn isolated(name: &str) -> bool {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    const MARKER: &str = "GENERALS_AIRCRAFT_GOAL_OWNER_TEST";
    let module = module_path!().split_once("::").unwrap().1;
    let name = format!("{module}::{name}");
    if std::env::var(MARKER).as_deref() == Ok(name.as_str()) {
        return false;
    }
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([&name, "--exact", "--test-threads=1", "--nocapture"])
        .env(MARKER, &name)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().unwrap()),
        Box::new(child.stderr.take().unwrap()),
    ];
    let readers = pipes.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).unwrap();
            bytes
        })
    });
    let deadline = Instant::now() + Duration::from_secs(25);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            panic!("{name} exceeded deadline");
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let output =
        readers.map(|reader| String::from_utf8_lossy(&reader.join().unwrap()).into_owned());
    assert!(status.success(), "{name}: {output:?}");
    assert!(
        output[0].contains("1 passed; 0 failed"),
        "exact child ran no regression: {output:?}"
    );
    true
}

fn admitted_aircraft_world() -> GameLogic {
    let mut locomotors =
        game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors.apply_source(
        r#"
Locomotor HqAwymHover
  Surfaces = AIR
  Speed = 30
  Appearance = HOVER
End
Locomotor HqAwymWings
  Surfaces = AIR
  Speed = 30
  Appearance = WINGS
End
Locomotor HqOccupancyGround
  Surfaces = GROUND
  Speed = 30
  Appearance = FOUR_WHEELS
End
"#,
    )
    .expect("authored flight locomotors");
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "hq_awym_aircraft.ini".into(),
        r#"
Object AmericaVehicleComanche
  KindOf = VEHICLE AIRCRAFT PRODUCED_AT_HELIPAD
  Geometry = CYLINDER
  GeometryMajorRadius = 8
  GeometryHeight = 12
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 220
    InitialHealth = 220
  End
  Behavior = AIUpdateInterface ModuleTag_AI
  End
  Locomotor = SET_NORMAL HqAwymHover
End
Object HqAwymWingAircraft
  KindOf = VEHICLE AIRCRAFT
  Geometry = CYLINDER
  GeometryMajorRadius = 8
  GeometryHeight = 12
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 220
    InitialHealth = 220
  End
  Behavior = JetAIUpdate ModuleTag_AI
    NeedsRunway = Yes
  End
  Locomotor = SET_NORMAL HqAwymWings
End
Object HqOccupancyVehicle
  KindOf = VEHICLE
  Geometry = CYLINDER
  GeometryMajorRadius = 3
  GeometryHeight = 12
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 220
    InitialHealth = 220
  End
  Behavior = AIUpdateInterface ModuleTag_AI
  End
  Locomotor = SET_NORMAL HqOccupancyGround
End
Object WideCollector
  KindOf = VEHICLE
  Geometry = CYLINDER
  GeometryMajorRadius = 8
  GeometryHeight = 12
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 220
    InitialHealth = 220
  End
  Behavior = AIUpdateInterface ModuleTag_AI
  End
  Locomotor = SET_NORMAL HqOccupancyGround
End
"#
        .into(),
    )])
    .expect("paired authored aircraft definitions");
    let mut world = GameLogic::new();
    world.admit_locomotor_definitions(locomotors).unwrap();
    world
        .admit_receiving_module_content(content)
        .expect("receiving aircraft module and host definitions");
    for name in ["AmericaVehicleComanche", "HqAwymWingAircraft"] {
        assert_eq!(
            world.definitions.templates[name].authored_ai_update_interface(),
            Some(true)
        );
        assert!(world.definitions.templates[name].modules.receiving_object_definition.is_some());
    }
    world
}

fn authored_world(goal: Vec3) -> (GameLogic, ObjectId, ObjectId) {
    let mut world = admitted_aircraft_world();
    let hover = world
        .create_object("AmericaVehicleComanche", Team::USA, goal)
        .unwrap();
    let wings = world
        .create_object(
            "HqAwymWingAircraft",
            Team::USA,
            goal + Vec3::new(60.0, 0.0, 0.0),
        )
        .unwrap();
    world.override_world_size(600.0, 600.0);
    let wings_goal = goal + Vec3::new(60.0, 0.0, 0.0);
    for (id, unit_goal) in [(hover, goal), (wings, wings_goal)] {
        let object = world.objects.get_mut(&id).unwrap();
        assert_eq!(
            object.active_body_ledger.health.current, 220.0,
            "authored InitialHealth owns liveness"
        );
        assert_eq!(
            object.active_body_ledger.health.maximum, 220.0,
            "MaxHealth is a separate definition"
        );
        assert_eq!(
            object.display.selection_radius, 8.0,
            "authored geometry owns the footprint radius"
        );
        object.movement.target_position = Some(unit_goal);
        assert!(PathfindingGrid::is_aircraft_that_adjusts_destination(
            object
        ));
        assert!(!PathfindingGrid::is_doing_ground_movement(object));
    }
    for (id, unit_goal) in [(hover, goal), (wings, wings_goal)] {
        world.register_path_goal(id, unit_goal);
    }
    assert_eq!(
        world.objects[&hover].motion.locomotor.loco_appearance,
        LocomotorAppearance::Hover
    );
    assert_eq!(
        world.objects[&wings].motion.locomotor.loco_appearance,
        LocomotorAppearance::Wings
    );
    (world, hover, wings)
}

#[test]
fn authored_same_id_matches_keep_aircraft_goals_independent() {
    if isolated("authored_same_id_matches_keep_aircraft_goals_independent") {
        return;
    }
    // Exercise a real third match with the same IDs and overlapping
    // destinations. The retired Core facade has no occupancy storage.
    let (mut foreign, sentinel, blocker) = authored_world(Vec3::new(45., 40., 45.));
    set_goal(&mut foreign, blocker, Some(Vec3::new(75., 40., 75.)));
    stamp_fixture_goals(&mut foreign.pathfinding_system.grid, foreign.objects.read());
    let foreign_goal = || {
        let grid = &foreign.pathfinding_system.grid;
        let objects = foreign.objects.read();
        (grid.aircraft_goal_claims(objects, blocker.0), grid.aircraft_goal_claims(objects, sentinel.0))
    };
    let before = foreign_goal();
    assert!(!before.0.is_empty() && !before.1.is_empty());
    assert_ne!(before.0, before.1);
    let dest = Vec3::new(75.0, 40.0, 75.0);
    let (mut first, hover, wings) = authored_world(dest);
    let reference = adjusted(&first, hover, dest);
    let (mut second, hover_b, wings_b) = authored_world(Vec3::new(175.0, 40.0, 175.0));
    assert_eq!((hover, wings), (hover_b, wings_b));
    assert_eq!(foreign_goal(), before, "constructors are inert");
    ({
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
        first
            .pathfinding_system
            .grid
            .update_dynamic_obstacles(first.objects.read(), &ground_source)
    });
    assert_eq!(
        foreign_goal(),
        before,
        "owned occupancy cannot publish to another match"
    );
    ({
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
        second
            .pathfinding_system
            .grid
            .update_dynamic_obstacles(second.objects.read(), &ground_source)
    });
    let _ = ({
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
        second.pathfinding_system.adjust_landing_destination_for(
            hover_b.0,
            second.objects.read(),
            Vec3::ZERO,
            dest,
            &ground_source,
        )
    });
    assert_eq!(adjusted(&first, hover, dest), reference);
    assert_eq!(foreign_goal(), before);
    set_goal(&mut second, wings_b, Some(dest));
    ({
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
        second
            .pathfinding_system
            .grid
            .update_dynamic_obstacles(second.objects.read(), &ground_source)
    });
    assert_eq!(adjusted(&first, hover, dest), reference);
    second.reset();
    drop(second);
    assert_eq!(adjusted(&first, hover, dest), reference);
    assert_eq!(
        foreign_goal(),
        before,
        "reset/drop cannot overwrite another match’s goals"
    );
    foreign.reset();
    assert_eq!(
        adjusted(&first, hover, dest),
        reference,
        "clearing another match’s goals cannot change attack placement"
    );
    let object = first.objects.get_mut(&hover).unwrap();
    object.status.disabled.unmanned = true;
    assert!(PathfindingGrid::is_doing_ground_movement(object));
    first.remove_registered_path_goal(hover);
    assert!(
        first
            .pathfinding_system
            .grid
            .aircraft_goal_claims(first.objects.read(), wings.0)
            .is_empty()
    );
}

#[test]
fn authored_aircraft_save_load_continues_owned_goal_changes() {
    if isolated("authored_aircraft_save_load_continues_owned_goal_changes") {
        return;
    }
    let dest = Vec3::new(75.0, 40.0, 75.0);
    let (mut source, hover, wings) = authored_world(dest);
    let mut audio = crate::game_logic::SessionAudio::default();
    let frame = source.timing.frame;
    for id in [hover, wings] {
        source.objects.get_mut(&id).unwrap().set_ai_state(
            crate::game_logic::AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut audio),
        );
        assert!(source.objects[&id].host_ai_is_moving());
    }
    ({
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
        source
            .pathfinding_system
            .grid
            .update_dynamic_obstacles(source.objects.read(), &ground_source)
    });
    // These are mutable locomotor values, different from the authored defaults.
    // Reconstructing immutable appearance must not reapply an entire binding.
    {
        let object = source.objects.get_mut(&wings).unwrap();
        object.movement.max_speed = 0.5;
        object.motion.locomotor.braking = 3.0;
        object.motion.locomotor.wander_angle_offset = 0.37;
        object.motion.locomotor.is_braking = true;
    }
    let dir = tempfile::TempDir::new().unwrap();
    let mut manager = crate::save_load::SaveFileManager::with_save_directory(dir.path());
    manager.init().unwrap();
    manager
        .quick_save(&source)
        .expect("actual Common named-chunk writer");
    let crate::save_load::DecodedGameSave {
        snapshot: decoded, ..
    } = manager
        .load_game_snapshot("quicksave")
        .expect("actual save decoder");
    let mut restored = admitted_aircraft_world();
    // Common saves transfer runtime into an already prepared map candidate.
    // This synthetic open map has the same known extent on both instances.
    restored.override_world_size(600.0, 600.0);
    manager
        .restore_game_snapshot(&decoded, &mut restored)
        .expect("actual detached restore route");
    assert_eq!(restored.world_bounds(), source.world_bounds());
    for id in [hover, wings] {
        let loaded = &restored.objects[&id];
        let original = &source.objects[&id];
        assert_eq!(loaded.display.selection_radius, original.display.selection_radius);
        assert_eq!(loaded.motion.locomotor.cur_locomotor_name, original.motion.locomotor.cur_locomotor_name);
        assert_eq!(
            loaded.motion.locomotor.loco_appearance, original.motion.locomotor.loco_appearance,
            "current immutable locomotor definition must be resolved after load"
        );
        assert_ne!(original.motion.navigation.pathfind_goal_cell, (-1, -1));
        assert_eq!(
            loaded.motion.navigation.pathfind_goal_cell, original.motion.navigation.pathfind_goal_cell,
            "loading a wide aircraft must preserve the exact goal anchor",
        );
    }
    let loaded = &restored.objects[&wings];
    assert_eq!(loaded.movement.max_speed, 0.5);
    assert_eq!(loaded.motion.locomotor.braking, 3.0);
    assert_eq!(loaded.motion.locomotor.wander_angle_offset, 0.37);
    assert!(
        loaded.motion.locomotor.is_braking,
        "saved runtime flags are not definition defaults"
    );
    assert_eq!(
        restored.objects[&wings].movement.target_position,
        source.objects[&wings].movement.target_position
    );
    assert_eq!(
        adjusted(&restored, hover, dest),
        adjusted(&source, hover, dest)
    );
    for next in [Some(dest + Vec3::new(60.0, 0.0, 0.0)), None, Some(dest)] {
        set_goal(&mut source, wings, next);
        set_goal(&mut restored, wings, next);
        ({
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
            source
                .pathfinding_system
                .grid
                .update_dynamic_obstacles(source.objects.read(), &ground_source)
        });
        ({
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
            restored
                .pathfinding_system
                .grid
                .update_dynamic_obstacles(restored.objects.read(), &ground_source)
        });
        assert_eq!(
            adjusted(&restored, hover, dest),
            adjusted(&source, hover, dest),
            "continuation observes the same current goal"
        );
    }
    let reference = adjusted(&source, hover, dest);
    restored.reset();
    ({
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
        restored
            .pathfinding_system
            .grid
            .update_dynamic_obstacles(restored.objects.read(), &ground_source)
    });
    assert!(
        restored
            .pathfinding_system
            .grid
            .aircraft_goal_claims(restored.objects.read(), hover.0)
            .is_empty()
    );
    assert_eq!(
        adjusted(&source, hover, dest),
        reference,
        "reset cannot clear the other world's goals"
    );
}

#[test]
fn authored_aircraft_goal_claims_use_the_receiving_bodys_liveness() {
    if isolated("authored_aircraft_goal_claims_use_the_receiving_bodys_liveness") {
        return;
    }
    let dest = Vec3::new(75.0, 40.0, 75.0);
    let (mut driving, hover, wings) = authored_world(dest);
    set_goal(&mut driving, wings, None);
    let foreign_goal = Vec3::new(175.0, 40.0, 175.0);
    let (mut foreign_dead, foreign_hover, foreign_wings) = authored_world(foreign_goal);
    assert_eq!((hover, wings), (foreign_hover, foreign_wings));
    set_goal(&mut foreign_dead, foreign_wings, None);

    let baseline_claims = driving
        .pathfinding_system
        .grid
        .aircraft_goal_claims(driving.objects.read(), wings.0);
    let baseline_attack = adjusted(&driving, wings, dest);
    assert!(!baseline_claims.is_empty());

    foreign_dead
        .objects
        .get_mut(&foreign_hover)
        .unwrap()
        .active_body_ledger.health
        .current = 0.0;
    foreign_dead.remove_registered_path_goal(foreign_hover);
    assert!(!foreign_dead.objects[&foreign_hover].is_alive());
    assert!(
        foreign_dead
            .pathfinding_system
            .grid
            .aircraft_goal_claims(foreign_dead.objects.read(), foreign_wings.0)
            .is_empty()
    );
    assert!(driving.objects[&hover].is_alive());
    assert_eq!(
        driving
            .pathfinding_system
            .grid
            .aircraft_goal_claims(driving.objects.read(), wings.0),
        baseline_claims
    );
    assert_eq!(adjusted(&driving, wings, dest), baseline_attack);
    let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
    driving
        .pathfinding_system
        .grid
        .update_dynamic_obstacles(driving.objects.read(), &ground);
    for cell in &baseline_claims {
        assert_eq!(
            driving.pathfinding_system.grid.goal_aircraft(*cell),
            hover.0
        );
    }

    let (mut foreign_alive, peer_hover, peer_wings) = authored_world(foreign_goal);
    assert_eq!((hover, wings), (peer_hover, peer_wings));
    set_goal(&mut foreign_alive, peer_wings, None);
    driving.objects.get_mut(&hover).unwrap().active_body_ledger.health.current = 0.0;
    driving.remove_registered_path_goal(hover);
    assert!(!driving.objects[&hover].is_alive());
    assert_eq!(foreign_alive.objects[&peer_hover].active_body_ledger.health.current, 220.0);
    assert!(
        !foreign_alive
            .pathfinding_system
            .grid
            .aircraft_goal_claims(foreign_alive.objects.read(), peer_wings.0)
            .is_empty()
    );
    assert_ne!(adjusted(&driving, wings, dest), baseline_attack);
    assert!(
        driving
            .pathfinding_system
            .grid
            .aircraft_goal_claims(driving.objects.read(), wings.0)
            .is_empty()
    );
    driving
        .pathfinding_system
        .grid
        .update_dynamic_obstacles(driving.objects.read(), &ground);
    for cell in &baseline_claims {
        assert_eq!(driving.pathfinding_system.grid.goal_aircraft(*cell), 0);
    }
}

#[test]
fn ground_position_events_are_owned_by_the_receiving_world() {
    if isolated("ground_position_events_are_owned_by_the_receiving_world") {
        return;
    }
    let make_world = || {
        let mut world = admitted_aircraft_world();
        world.override_world_size(600.0, 600.0);
        world.pathfinding_system.map_ready = true;
        world
    };
    let mut first = make_world();
    let mut second = make_world();
    let start = Vec3::new(75.0, 0.0, 75.0);
    let peer_start = Vec3::new(125.0, 0.0, 75.0);
    let first_id = first.create_object("HqOccupancyVehicle", Team::USA, start).unwrap();
    let second_id = second.create_object("HqOccupancyVehicle", Team::USA, peer_start).unwrap();
    assert_eq!(first_id, second_id);
    let at = |world: &GameLogic, position| {
        let grid = &world.pathfinding_system.grid;
        grid.ground_position_unit(grid.world_to_grid(position))
    };
    assert_eq!(at(&first, start), first_id.0);
    assert_eq!(at(&second, start), 0);
    assert_eq!(at(&second, peer_start), second_id.0);

    let destination = Vec3::new(175.0, 0.0, 75.0);
    assert!(first.set_registered_object_position(first_id, destination));
    assert_eq!(at(&first, start), 0);
    assert_eq!(at(&first, destination), first_id.0);
    assert_eq!(at(&second, peer_start), second_id.0);
    assert_eq!(at(&second, destination), 0);
    second.change_owned_containment_world_membership(second_id, false);
    assert_eq!(at(&second, peer_start), 0);
    assert_eq!(at(&first, destination), first_id.0);
    second.change_owned_containment_world_membership(second_id, true);
    let exit = Vec3::new(225.0, 0.0, 75.0);
    assert!(second.set_registered_object_position(second_id, exit));
    assert_eq!(at(&second, exit), second_id.0);
    first.destroy_object(first_id).unwrap();
    // destroyObject queues deletion; Object::~Object removes the footprint
    // when GameLogic::processDestroyList physically retires the actor.
    assert_eq!(at(&first, destination), first_id.0);
    first.process_destroy_list();
    assert_eq!(at(&first, destination), 0);
    assert_eq!(at(&second, exit), second_id.0);
}

#[test]
fn ground_position_postload_rebuilds_idle_occupancy_in_receiving_world() {
    if isolated("ground_position_postload_rebuilds_idle_occupancy_in_receiving_world") {
        return;
    }
    let mut source = admitted_aircraft_world();
    source.override_world_size(600.0, 600.0);
    source.pathfinding_system.map_ready = true;
    let position = Vec3::new(75.0, 0.0, 75.0);
    let id = source.create_object("HqOccupancyVehicle", Team::USA, position).unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    let mut manager = crate::save_load::SaveFileManager::with_save_directory(dir.path());
    manager.init().unwrap();
    manager.quick_save(&source).unwrap();
    let crate::save_load::DecodedGameSave { snapshot, .. } =
        manager.load_game_snapshot("quicksave").unwrap();
    let mut restored = admitted_aircraft_world();
    restored.override_world_size(600.0, 600.0);
    restored.pathfinding_system.map_ready = true;
    manager.restore_game_snapshot(&snapshot, &mut restored).unwrap();
    let at = |world: &GameLogic, p| {
        let grid = &world.pathfinding_system.grid;
        grid.ground_position_unit(grid.world_to_grid(p))
    };
    assert_eq!(at(&restored, position), id.0);
    let moved = Vec3::new(125.0, 0.0, 75.0);
    assert!(restored.set_registered_object_position(id, moved));
    assert_eq!(at(&restored, position), 0);
    assert_eq!(at(&restored, moved), id.0);
    assert_eq!(at(&source, position), id.0);
}

#[test]
fn moving_ground_position_postload_preserves_saved_pose_claim_and_raw_cursor() {
    if isolated("moving_ground_position_postload_preserves_saved_pose_claim_and_raw_cursor") {
        return;
    }
    check_ground_position_after_load(crate::game_logic::AIState::Moving);
}

#[test]
fn moving_supply_collector_postload_keeps_occupied_position() {
    if isolated("moving_supply_collector_postload_keeps_occupied_position") {
        return;
    }
    check_ground_position_after_load(crate::game_logic::AIState::Gathering);
    check_ground_position_after_load(crate::game_logic::AIState::ReturningResources);
}

fn check_ground_position_after_load(state: crate::game_logic::AIState) {
    use crate::game_logic::ObjectAudio;
    use crate::save_load::{DecodedGameSave, SaveFileManager};

    let make_world = || {
        let mut world = admitted_aircraft_world();
        world.override_world_size(600.0, 600.0);
        world.pathfinding_system.map_ready = true;
        world
    };
    let mut source = make_world();
    let mut peer = make_world();
    let mut restored = make_world();
    let start = Vec3::new(45.0, 0.0, 75.0);
    let pose = Vec3::new(85.0, 0.0, 75.0);
    let waypoint = Vec3::new(125.0, 0.0, 75.0);
    let goal = Vec3::new(175.0, 0.0, 75.0);
    let peer_pose = Vec3::new(205.0, 0.0, 135.0);
    let id = source
        .create_object("HqOccupancyVehicle", Team::USA, start)
        .unwrap();
    let peer_id = peer
        .create_object("HqOccupancyVehicle", Team::USA, peer_pose)
        .unwrap();
    assert_eq!(id, peer_id);

    let raw_waypoint = Vec3::new(55.0, 0.0, 85.0);
    let mut nodes = PathRoute::from_coords(vec![start, raw_waypoint, waypoint, goal])
        .nodes()
        .to_vec();
    nodes[0].next_optimized = Some(2);
    for node in &mut nodes {
        node.layer = Some(PathfindLayerEnum::Ground as u8);
    }
    let route = PathRoute::from_nodes(nodes, false).unwrap();
    let cursor = route.cursor_from_raw(Some(0), Some(2)).unwrap();
    let frame = source.timing.frame;
    {
        let mover = source.host_object_mut(id).unwrap();
        mover.movement.path = route.clone();
        mover.movement.path_cursor = cursor;
        mover.movement.target_position = Some(waypoint);
        mover.motion.navigation.requested_destination = Some(goal);
        mover.motion.navigation.is_final_goal = true;
        mover.set_ai_state(
            state,
            frame,
            &mut ObjectAudio::record(&mut Vec::new()),
        );
        mover.set_locomotor_goal_position_on_path();
        mover.set_status_moving(true);
    }
    assert!(source.set_registered_object_position(id, pose));
    source.register_path_goal_on_layer(id, goal, PathfindLayerEnum::Ground as u8);

    // The authored radius of three is centered in a single ten-unit cell.
    // The fixture's world-size override keeps a centered origin.
    let cell_at = |position| source.pathfinding_system.grid.world_to_grid(position);
    let pose_cell = cell_at(pose);
    let goal_cell = cell_at(goal);
    let peer_cell = cell_at(peer_pose);
    assert_eq!(source.pathfinding_ground_position(pose_cell), Some(id));
    assert_eq!(source.pathfinding_ground_goal(goal_cell), Some(id));
    assert_eq!(peer.pathfinding_ground_position(peer_cell), Some(id));
    assert_eq!(peer.pathfinding_ground_position(pose_cell), None);

    let dir = tempfile::TempDir::new().unwrap();
    let mut manager = SaveFileManager::with_save_directory(dir.path());
    manager.init().unwrap();
    manager.quick_save(&source).unwrap();
    let DecodedGameSave { snapshot, .. } = manager.load_game_snapshot("quicksave").unwrap();
    manager
        .restore_game_snapshot(&snapshot, &mut restored)
        .unwrap();

    let mover = restored.host_object(id).unwrap();
    assert_eq!(mover.get_position(), pose);
    assert!(mover.host_ai_is_moving());
    assert_eq!(mover.movement.path, route);
    assert_eq!(mover.movement.path_cursor, cursor);
    assert_eq!(mover.movement.target_position, Some(waypoint));
    assert_eq!(mover.motion.navigation.pathfind_cur_cell, (pose_cell.x, pose_cell.y));
    assert_eq!(restored.pathfinding_ground_goal(goal_cell), Some(id));
    // Object::xfer sets the saved pose before restoring the active AI path.
    // The moving AI post-process reinstalls its goal and keeps that pose claim.
    assert_eq!(restored.pathfinding_ground_position(pose_cell), Some(id));
    for clear in [
        cell_at(start),
        cell_at(raw_waypoint),
        cell_at(waypoint),
        goal_cell,
        peer_cell,
    ] {
        assert_eq!(restored.pathfinding_ground_position(clear), None);
    }
    assert_eq!(peer.pathfinding_ground_position(peer_cell), Some(id));
    assert_eq!(peer.pathfinding_ground_position(pose_cell), None);
}

#[test]
fn wide_goal_restore_uses_saved_motion_rules() {
    use crate::save_load::{DecodedGameSave, SaveFileManager};
    use generals_sim::world_rules::MotionRules;

    if isolated("wide_goal_restore_uses_saved_motion_rules") {
        return;
    }
    for (rules, shift) in [(MotionRules::Classic, 1), (MotionRules::Enhanced, 0)] {
        let mut source = admitted_aircraft_world();
        source.rules.motion_rules = rules;
        source.override_world_size(600.0, 600.0);
        source.pathfinding_system.map_ready = true;
        let id = source
            .create_object("WideCollector", Team::USA, Vec3::new(70.0, 0.0, 70.0))
            .unwrap();
        let destination = Vec3::new(120.0, 0.0, 120.0);
        let frame = source.timing.frame;
        let mover = source.host_object_mut(id).unwrap();
        mover.movement.target_position = Some(destination);
        mover.motion.navigation.requested_destination = Some(destination);
        mover.set_ai_state(
            crate::game_logic::AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        mover.set_status_moving(true);
        mover.set_locomotor_goal_position_on_path();
        source.register_path_goal_on_layer(id, destination, PathfindLayerEnum::Ground as u8);
        let (x, y) = source.host_object(id).unwrap().motion.navigation.pathfind_goal_cell;
        assert!(x > 0 && y > 0);

        let dir = tempfile::TempDir::new().unwrap();
        let mut manager = SaveFileManager::with_save_directory(dir.path());
        manager.init().unwrap();
        manager.quick_save(&source).unwrap();
        let DecodedGameSave { snapshot, .. } = manager.load_game_snapshot("quicksave").unwrap();
        let mut restored = admitted_aircraft_world();
        restored.override_world_size(600.0, 600.0);
        restored.pathfinding_system.map_ready = true;
        restored.rules.motion_rules = if rules.enhanced() {
            MotionRules::Classic
        } else {
            MotionRules::Enhanced
        };
        manager.restore_game_snapshot(&snapshot, &mut restored).unwrap();
        assert_eq!(restored.rules.motion_rules, rules);
        assert_eq!(restored.host_object(id).unwrap().motion.navigation.pathfind_goal_cell, (x + shift, y + shift));
        for dx in -1..=1 {
            for dy in -1..=1 {
                let claimed = (shift - 1..=shift).contains(&dx) && (shift - 1..=shift).contains(&dy);
                assert_eq!(
                    restored.pathfinding_ground_goal(GridPos::new(x + dx, y + dy)),
                    claimed.then_some(id),
                    "{rules:?} at ({dx}, {dy})"
                );
            }
        }
    }
}

#[test]
fn moving_ground_position_postload_uses_saved_cell_even_without_a_goal() {
    if isolated("moving_ground_position_postload_uses_saved_cell_even_without_a_goal") {
        return;
    }
    let mut world = admitted_aircraft_world();
    world.override_world_size(600.0, 600.0);
    world.pathfinding_system.map_ready = true;
    let id = world.create_object("WideCollector", Team::USA, Vec3::new(70.0, 0.0, 70.0)).unwrap();
    let frame = world.timing.frame;
    let actor = world.host_object_mut(id).unwrap();
    actor.set_ai_state(
        crate::game_logic::AIState::Gathering,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    actor.set_status_moving(true);
    actor.set_locomotor_goal_position_on_path();
    let (x, y) = actor.motion.navigation.pathfind_cur_cell;
    assert!(x > 0 && y > 0);
    for goal in [(-1, -1), (x + 5, y + 5)] {
        world.host_object_mut(id).unwrap().motion.navigation.pathfind_goal_cell = goal;
        let mut grid = world.pathfinding_system.grid.clone();
        grid.courtesy = world.rules.motion_rules.enhanced();
        grid.clear_dynamic_blocks();
        assert_eq!(grid.ground_position_unit(GridPos::new(x, y)), 0);
        grid.restore_path_goals(world.objects.read(), true);
        for dx in [-1, 0] {
            for dy in [-1, 0] {
                assert_eq!(grid.ground_position_unit(GridPos::new(x + dx, y + dy)), id.0);
            }
        }
        // The saved anchor is the upper corner of the same two-by-two
        // footprint. Check the whole perimeter for a half-cell rounding shift.
        if goal != (-1, -1) {
            for dx in -2..=1 {
                for dy in -2..=1 {
                    let inside = (-1..=0).contains(&dx) && (-1..=0).contains(&dy);
                    let cell = GridPos::new(goal.0 + dx, goal.1 + dy);
                    assert_eq!(grid.ground_goal_unit(cell), if inside { id.0 } else { 0 });
                }
            }
        }
    }
}
