// Mechanical extract from game_logic.rs
// `mod skirmish_starting_unit_tests` (L134760-L134824).
// Child module of game_logic.rs via `#[path]`.

use super::*;

// Mirrors the synthesized faction templates used by these startup fixtures.
// A starting builder is a real dozer: AIUpdate, a locomotor and DozerAIUpdate
// (C++ Object::isMobile / DozerAIUpdate), not a KindOf alone.
fn starting_unit_fixtures() -> Vec<crate::fixture_content::FixtureObject> {
    use crate::fixture_content::FixtureObject;
    let center = |name: &str| {
        FixtureObject::new(name)
            .kind_of("STRUCTURE COMMANDCENTER SELECTABLE SCORE")
            .build_cost(2000)
            .field("VisionRange = 300")
            .field("ShroudClearingRange = 300")
            // A retail Command Center authors a large footprint; the start
            // yard search (GameLogic.cpp:578) rings 0.7-1.3x its radius.
            .field("Geometry = BOX")
            .field("GeometryMajorRadius = 40")
            .field("GeometryMinorRadius = 40")
            .field("GeometryHeight = 30")
            .health(2000.0)
    };
    vec![
        center("AmericaCommandCenter"),
        center("ChinaCommandCenter"),
        FixtureObject::new("AmericaVehicleDozer")
            .kind_of("VEHICLE DOZER SELECTABLE SCORE")
            .build_cost(1000)
            .field("VisionRange = 200")
            .health(300.0)
            .walker()
            .dozer(),
        FixtureObject::new("ChinaVehicleDozer")
            .kind_of("VEHICLE DOZER SELECTABLE")
            .build_cost(1000)
            .health(350.0)
            .walker()
            .dozer(),
        FixtureObject::new("SpawnedBuilderScaffold")
            .kind_of("STRUCTURE IMMOBILE ALWAYS_VISIBLE")
            .build_cost(300)
            .health(1000.0),
    ]
}

/// C++ placeNetworkBuildingsForPlayer requires Player_N_Start waypoints;
/// install them as parsed map metadata for the mapless fixture world.
fn install_fixture_start_waypoints(logic: &mut GameLogic, starts: &[(u32, f32, f32)]) {
    let mut metadata = super::script_loader::MapMetadata::default();
    metadata.start_waypoints = starts
        .iter()
        .map(|(idx1, x, z)| {
            (
                format!("Player_{idx1}_Start"),
                generals_sim::scripting::program::Coord3D::new(*x, *z, 0.0),
            )
        })
        .collect();
    logic.scenario.map_load.last_map_settings = Some(std::sync::Arc::new(
        super::script_loader::InstalledMapSettings::new(metadata),
    ));
}

#[test]
fn skirmish_starter_adjusts_dozer_footprint_and_reserves_ground_goal() {
    use crate::fixture_content::{FixtureObject, admit_fixture_objects};
    use generals_sim::pathfinding::PathfindLayerEnum;

    let mut world = GameLogic::new();
    admit_fixture_objects(
        &mut world,
        &[
            FixtureObject::new("ChinaCommandCenter")
                .kind_of("STRUCTURE IMMOBILE COMMANDCENTER SELECTABLE")
                .field("Geometry = BOX")
                .field("GeometryMajorRadius = 40")
                .field("GeometryMinorRadius = 40")
                .field("GeometryHeight = 30")
                .field("GeometryIsSmall = No")
                .field("PlacementViewAngle = 0")
                .health(2000.0),
            FixtureObject::new("ChinaVehicleDozer")
                .kind_of("VEHICLE DOZER SELECTABLE")
                .field("Geometry = CYLINDER")
                .field("GeometryMajorRadius = 14")
                .field("GeometryHeight = 10")
                .field("GeometryIsSmall = Yes")
                .health(350.0)
                .walker()
                .dozer(),
        ],
    );
    world.add_player(Player::new(0, Team::China, "Human", true));
    // Align the yard walls with grid edges away from the fixture map boundary.
    let base = world.pathfinding_system.grid.origin() + glam::Vec3::new(260.0, 0.0, 260.0);
    let yard = world
        .create_skirmish_starter("ChinaCommandCenter", 0, base, true, &mut Default::default())
        .unwrap()
        .unwrap();
    // Six units from the wall clears PartitionManager's five-unit probe,
    // but the actual dozer would start inside the command center.
    let requested = base + glam::Vec3::X * 46.0;
    let id = world
        .create_skirmish_starter(
            "ChinaVehicleDozer",
            0,
            requested,
            false,
            &mut Default::default(),
        )
        .unwrap()
        .unwrap();
    let center = world.host_object(yard).unwrap();
    let dozer = world.host_object(id).unwrap();
    let overlaps = |position| {
        crate::game_logic::partition_geometry::object_would_collide_2d(
            position,
            dozer.geometry_info(),
            dozer.get_orientation(),
            center.get_position(),
            center.geometry_info(),
            center.get_orientation(),
        )
    };
    assert_eq!(center.get_position(), base);
    assert!(overlaps(requested));
    assert!(!overlaps(dozer.get_position()));
    assert!(world.vehicle_dock_clear(id, dozer.get_position()));
    assert!(!world.at_clear_dozer_dock(id, requested, 14., dozer.get_position()));
    assert_eq!(dozer.motion.navigation.pathfind_goal_layer, PathfindLayerEnum::Ground as u8);
    assert!(dozer.motion.navigation.pathfind_goal_on_ground);
    let placed = dozer.get_position();
    let cell = world.pathfinding_system.grid.world_to_grid(placed);
    assert_eq!(dozer.motion.navigation.pathfind_goal_cell, (cell.x, cell.y));
    assert_eq!(world.pathfinding_ground_goal(cell), Some(id));

    // The first render snapshot must expose the adjusted pose immediately,
    // before AI or locomotion gets a chance to correct an overlapping start.
    let frame =
        crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(
        frame.objects.iter().find(|o| o.id == id).unwrap().position,
        placed
    );
}

#[test]
fn skirmish_starter_keeps_the_dozer_clear_of_a_rotated_yard_across_spawn_angles() {
    use crate::game_logic::{HostGeometryInfo, HostGeometryType};
    let mut world = GameLogic::new();
    let center = world.pathfinding_system.grid.origin() + glam::Vec3::new(260., 0., 260.);
    let shape = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        major_radius: 60.,
        minor_radius: 63.,
        height: 36.,
        is_small: false,
        authored: true,
    };
    let mut yard = ThingTemplate::new("Yard");
    yard.add_kind_of(KindOf::Structure).set_health(1000.);
    yard.geometry.geometry_info = shape;
    world.definitions.templates.insert("Yard".into(), yard);
    let mut unit = ThingTemplate::new("Builder");
    unit.add_kind_of(KindOf::Vehicle).set_health(350.);
    unit.geometry.geometry_info = HostGeometryInfo {
        major_radius: 17.,
        minor_radius: 10.,
        height: 15.,
        ..shape
    };
    world.definitions.templates.insert("Builder".into(), unit);
    let id = world.create_object("Yard", Team::China, center).unwrap();
    let yaw = -135_f32.to_radians();
    let (object, partition) = world.host_object_and_partition_mut(id).unwrap();
    object.set_orientation_with_partition_owner(yaw, partition);
    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
    let radius = shape.bounding_sphere_radius();
    let origin = center - glam::Vec3::Z * (radius * 0.5);
    let undo = glam::Quat::from_rotation_y(-yaw);
    for _ in 0..128 {
        let point = world.find_owned_starting_unit_position(origin, radius, "Builder").unwrap();
        let delta = undo * (point - center);
        let x = (delta.x.abs() - 60.).max(0.);
        let z = (delta.z.abs() - 63.).max(0.);
        assert!(x.hypot(z) >= 17_f32.hypot(10.) + 1.999, "{point:?}");
    }
}

#[test]
fn ordinary_dozer_creation_preserves_off_grid_position() {
    let mut world = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(&mut world, &starting_unit_fixtures());
    world.add_player(Player::new(0, Team::China, "Human", true));
    let requested = glam::Vec3::new(37.25, 0.0, 58.75);
    let id = world
        .create_object("ChinaVehicleDozer", Team::China, requested)
        .unwrap();
    assert_eq!(world.host_object(id).unwrap().get_position(), requested);
}

#[test]
fn skirmish_starter_scores_once_in_the_receiving_world() {
    let make_world = || {
        let mut world = GameLogic::new();
        crate::fixture_content::admit_fixture_objects(&mut world, &starting_unit_fixtures());
        world.add_player(Player::new(0, Team::USA, "Human", true));
        world
    };
    let mut owner = make_world();
    let mut peer = make_world();
    peer.timing.frame = 20;

    for world in [&mut owner, &mut peer] {
        let initial_cash = world.get_player(0).unwrap().resources.supplies;
        world.create_skirmish_starter(
            "AmericaCommandCenter", 0, glam::Vec3::ZERO, true, &mut Default::default(),
        ).unwrap().unwrap();
        world.create_skirmish_starter(
            "AmericaVehicleDozer", 0, glam::Vec3::new(100.0, 0.0, 100.0), false,
            &mut Default::default(),
        ).unwrap().unwrap();
        let player = world.get_player(0).unwrap();
        assert_eq!(player.statistics.structures_built(), 1);
        assert_eq!(player.statistics.units_built(), 1);
        assert_eq!(player.statistics.resources_spent(), 2000);
        assert_eq!(player.resources.supplies, initial_cash);
    }
    assert_eq!(owner.get_player(0).unwrap().statistics.units_built(), 1);
}

#[test]
fn spawn_skirmish_starting_units_spawns_missing_builder() {
    let mut logic = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(&mut logic, &starting_unit_fixtures());
    logic.start_new_game(GameMode::Skirmish).unwrap();
    logic.clear_all_players();
    // Human USA with a structure but no dozer.
    let mut p0 = Player::new(0, Team::USA, "Human", true);
    p0.is_alive = true;
    logic.add_player(p0);
    let mut p1 = Player::new(1, Team::China, "AI", false);
    p1.is_alive = true;
    logic.add_player(p1);
    // C++ places the yard at Player_N_Start even when the map pre-placed a
    // command center; the starting dozer then rings that fresh yard.
    install_fixture_start_waypoints(&mut logic, &[(1, 100.0, 100.0), (2, 180.0, 180.0)]);
    // Structures present for both teams (retail map supplies bases).
    let _ = logic.create_object(
        "AmericaCommandCenter",
        Team::USA,
        glam::Vec3::new(100.0, 0.0, 100.0),
    );
    let _ = logic.create_object(
        "ChinaCommandCenter",
        Team::China,
        glam::Vec3::new(180.0, 0.0, 180.0),
    );
    let before = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.team == Team::USA && o.is_mobile())
        .count();
    logic.spawn_skirmish_starting_units();
    let after = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.team == Team::USA && o.is_mobile())
        .count();
    assert!(
        after > before,
        "USA should gain a starting dozer/worker residual (before={before} after={after})"
    );
    let china_mobile = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.team == Team::China && o.is_mobile())
        .count();
    assert!(
        china_mobile >= 1,
        "China AI should gain starting builder residual"
    );
}

#[test]
fn spawn_skirmish_starting_units_has_no_fallback_and_preserves_non_selectable_template() {
    // C++ GameLogic.cpp:568-585:
    // - missing starting unit templates never spawn a substitute dozer/worker
    //   (even if StartingUnit0 is empty and StartingUnit1 is missing);
    // - spawned starting units do not have KindOf::Selectable injected.
    let mut logic = GameLogic::new();
    use crate::fixture_content::FixtureObject;
    let fixtures = vec![
        FixtureObject::new("AmericaCommandCenter")
            .kind_of("STRUCTURE COMMANDCENTER SELECTABLE SCORE")
            .build_cost(2000)
            .field("Geometry = BOX")
            .field("GeometryMajorRadius = 40")
            .field("GeometryMinorRadius = 40")
            .field("GeometryHeight = 30")
            .health(2000.0),
        FixtureObject::new("ChinaCommandCenter")
            .kind_of("STRUCTURE COMMANDCENTER SELECTABLE SCORE")
            .build_cost(2000)
            .field("Geometry = BOX")
            .field("GeometryMajorRadius = 40")
            .field("GeometryMinorRadius = 40")
            .field("GeometryHeight = 30")
            .health(2000.0),
        // Intentionally omit SELECTABLE on AmericaVehicleDozer to verify C++
        // does not inject KindOf::Selectable onto mobile starting units.
        FixtureObject::new("AmericaVehicleDozer")
            .kind_of("VEHICLE DOZER SCORE")
            .build_cost(1000)
            .health(300.0)
            .walker()
            .dozer(),
        // Provide China_Dozer (the old Rust-only fallback name) while omitting
        // ChinaVehicleDozer (the actual StartingUnit0) to confirm no fallback fires.
        FixtureObject::new("China_Dozer")
            .kind_of("VEHICLE DOZER SELECTABLE")
            .build_cost(1000)
            .health(350.0)
            .walker()
            .dozer(),
    ];
    crate::fixture_content::admit_fixture_objects(&mut logic, &fixtures);
    logic.start_new_game(GameMode::Skirmish).unwrap();
    logic.clear_all_players();
    let mut p0 = Player::new(0, Team::USA, "Human", true);
    p0.is_alive = true;
    logic.add_player(p0);
    let mut p1 = Player::new(1, Team::China, "AI", false);
    p1.is_alive = true;
    logic.add_player(p1);
    install_fixture_start_waypoints(&mut logic, &[(1, 100.0, 100.0), (2, 220.0, 220.0)]);
    // setup_templates() pre-seeds default KindOf bits onto known names before
    // fixture admission merges on top; strip Selectable and remove ChinaVehicleDozer
    // so this test specifically exercises spawn_skirmish_starting_units().
    logic
        .definitions.templates
        .get_mut("AmericaVehicleDozer")
        .expect("fixture template")
        .kind_of
        .remove(&KindOf::Selectable);
    logic.definitions.templates.remove("ChinaVehicleDozer");
    assert!(
        !logic
            .definitions.templates
            .get("AmericaVehicleDozer")
            .expect("fixture template")
            .is_kind_of(KindOf::Selectable),
        "fixture template must start without KindOf::Selectable"
    );

    logic.spawn_skirmish_starting_units();

    let usa_dozer = logic
        .host_objects()
        .registered_values()
        .find(|o| o.team == Team::USA && o.identity.template_name == "AmericaVehicleDozer")
        .expect("USA StartingUnit0 should spawn");
    assert!(
        !usa_dozer.is_kind_of(KindOf::Selectable),
        "C++ GameLogic.cpp:568-585 must not inject KindOf::Selectable onto starting units"
    );

    let china_mobile = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.team == Team::China && o.is_mobile())
        .count();
    assert_eq!(
        china_mobile, 0,
        "missing StartingUnit0 template must NOT spawn a fallback China_Dozer"
    );
}

#[test]
fn america_vehicle_dozer_is_retail_starting_builder() {
    let mut logic = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(&mut logic, &starting_unit_fixtures());
    logic.start_new_game(GameMode::Skirmish).unwrap();
    logic.clear_all_players();
    let mut p0 = Player::new(0, Team::USA, "Human", true);
    p0.is_alive = true;
    logic.add_player(p0);
    logic.ensure_ai_faction_templates(Team::USA);
    {
        let shroud = logic.services.world_services.shroud();
        let mut shroud = shroud.lock().expect("receiving fixture shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(512.0, 512.0);
    }
    install_fixture_start_waypoints(&mut logic, &[(1, 100.0, 100.0)]);
    let _ = logic.create_object(
        "AmericaCommandCenter",
        Team::USA,
        glam::Vec3::new(100.0, 0.0, 100.0),
    );
    // Lone Eagle-style maps keep buildings but omit the starting dozer.
    // spawn_skirmish_starting_units is the map/skirmish start path (not spawn_dozer=1).
    assert!(
        !logic.host_objects().registered_values().any(|o| {
            o.team == Team::USA
                && o.is_alive()
                && (o.identity.template_name.eq_ignore_ascii_case("AmericaVehicleDozer")
                    || o.identity.template_name.eq_ignore_ascii_case("USA_Dozer"))
        }),
        "fixture starts without a dozer (map-style)"
    );
    logic.spawn_skirmish_starting_units();
    let has_builder = logic
        .host_objects()
        .registered_values()
        .any(|o| o.team == Team::USA && o.is_alive() && o.is_mobile() && o.can_construct());
    assert!(
        has_builder,
        "USA skirmish start must spawn retail AmericaVehicleDozer/USA_Dozer"
    );
    let builder = logic
        .host_objects()
        .registered_values()
        .find(|o| o.team == Team::USA && o.can_construct())
        .unwrap()
        .id;
    logic.admit_fixture_command_action_source(
        "CommandButton SpawnedBuilderBuildButton\n Command = DOZER_CONSTRUCT\n Object = SpawnedBuilderScaffold\nEnd\nCommandSet SpawnedBuilderBuildSet\n 1 = SpawnedBuilderBuildButton\nEnd\n",
    ).unwrap();
    logic.host_object_mut(builder).unwrap().orders.command_set_override = Some("SpawnedBuilderBuildSet".into());
    logic.get_player_mut(0).unwrap().resources.supplies = 1000;
    let mut scaffold = ThingTemplate::new("SpawnedBuilderScaffold");
    scaffold
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Immobile)
        .set_health(1000.0)
        .set_cost(300, 0);
    scaffold.vision.always_visible = true;
    logic.definitions.templates.insert(scaffold.name.clone(), scaffold);
    // Ordinary construction admission includes source SHROUD_REVEALED and
    // CLEAR_PATH. Drive the receiving vision phase before selecting an actual
    // legal pad; this fixture verifies constructor admission, not an arbitrary
    // unrevealed (250,250) placement. No fog disable or legality bypass.
    logic.update_main_crate_vision();
    let location = [180.0, 220.0, 260.0, 300.0]
        .into_iter()
        .flat_map(|x| {
            [60.0, 100.0, 140.0, 180.0, 220.0]
                .into_iter()
                .map(move |z| glam::Vec3::new(x, 0.0, z))
        })
        .find(|location| {
            logic.is_location_legal_to_build_for_builder(
                Team::USA,
                *location,
                "SpawnedBuilderScaffold",
                Some(builder),
            )
        })
        .expect("receiving spawned constructor must have a revealed legal build pad");
    assert!(logic.is_build_location_shroud_clear(0, location));
    assert!(logic.is_location_legal_to_build_for_builder(
        Team::USA,
        location,
        "SpawnedBuilderScaffold",
        Some(builder)
    ));
    let result = crate::command_executor::CommandExecutor::new(&mut logic, 0)
        .execute_command(crate::command_system::GameCommand {
            command_type: crate::command_system::CommandType::DozerConstruct {
                template_name: "SpawnedBuilderScaffold".into(),
                location,
                orientation: 0.0,
            },
            player_id: 0,
            command_id: 1,
            timestamp: std::time::UNIX_EPOCH,
            selected_units: vec![builder],
            modifier_keys: crate::command_system::ModifierKeys::default(),
        })
        .unwrap();
    assert!(result == crate::command_system::CommandResult::Success, "actual spawned constructor command");
    assert_eq!(logic.get_player(0).unwrap().effective_supplies(), 700);
    let site = logic
        .host_objects()
        .registered_values()
        .find(|o| o.identity.template_name == "SpawnedBuilderScaffold")
        .unwrap();
    assert!(site.status.under_construction);
    assert_eq!(site.work.construction.builder_id, Some(builder));
}

#[test]
fn dozer_template_name_counts_as_mobile() {
    let mut logic = GameLogic::new();
    logic.ensure_ai_faction_templates(Team::USA);
    let id = logic
        .create_object("USA_Dozer", Team::USA, glam::Vec3::ZERO)
        .expect("dozer");
    let o = logic.host_object(id).expect("obj");
    assert!(
        o.is_mobile(),
        "USA_Dozer must be mobile for host select/count"
    );
    assert!(o.is_kind_of(KindOf::Dozer), "dozer must author DOZER");
    assert!(o.can_construct(), "actual starting dozer should construct");
    assert!(o.can_repair(), "actual starting dozer should repair");
}

#[test]
fn cached_player_start_waypoints_pairs_rally() {
    let mut logic = GameLogic::new();
    let mut meta = super::script_loader::MapMetadata::default();
    meta.start_waypoints = vec![
        (
            "Player_1_Start".into(),
            generals_sim::scripting::program::Coord3D::new(10.0, 20.0, 1.0),
        ),
        (
            "Player_1_Rally".into(),
            generals_sim::scripting::program::Coord3D::new(-120.0, 140.0, 12.0),
        ),
        (
            "Player_2_Start".into(),
            generals_sim::scripting::program::Coord3D::new(30.0, 40.0, 2.0),
        ),
    ];
    logic.scenario.map_load.last_map_settings = Some(std::sync::Arc::new(
        super::script_loader::InstalledMapSettings::new(meta),
    ));
    let starts = logic
        .cached_player_start_waypoints()
        .expect("cached starts");
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[0].0, 0);
    let rally = starts[0].2.expect("Player_1_Rally");
    assert!(
        (rally.x - -120.0).abs() < 0.01 && (rally.y - 140.0).abs() < 0.01,
        "cached rally discarded: {rally:?}"
    );
    assert!(starts[1].2.is_none(), "Player_2 has no rally");
}

#[test]
fn spawn_skirmish_starting_units_uses_player_rally() {
    let mut logic = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(&mut logic, &starting_unit_fixtures());
    logic.start_new_game(GameMode::Skirmish).unwrap();
    logic.clear_all_players();
    let mut p0 = Player::new(0, Team::USA, "Human", true);
    p0.is_alive = true;
    p0.start_position = 0;
    logic.add_player(p0);
    logic.ensure_ai_faction_templates(Team::USA);

    // Terrain and parsed metadata are admitted to this receiving world after
    // new-game reset. Constructing a second world never publishes this map.
    let mut map_data = game_engine::map_data::MapData::new();
    map_data.width = 128;
    map_data.height = 128;
    map_data.heightmap = vec![0; 128 * 128];
    map_data
        .waypoints
        .push(game_engine::map_data::MapWaypoint {
            id: 1,
            name: "Player_1_Rally".to_string(),
            location: glam::Vec3::new(-120.0, 140.0, 12.0),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    logic
        .services.world_services
        .terrain()
        .write()
        .expect("receiving terrain")
        .map_state_mut().admit_geometry(map_data).unwrap();
    let mut metadata = super::script_loader::MapMetadata::default();
    metadata.start_waypoints = vec![
        (
            "Player_1_Start".into(),
            generals_sim::scripting::program::Coord3D::new(100.0, 100.0, 0.0),
        ),
        (
            "Player_1_Rally".into(),
            generals_sim::scripting::program::Coord3D::new(-120.0, 140.0, 12.0),
        ),
    ];
    logic.scenario.map_load.last_map_settings = Some(std::sync::Arc::new(
        super::script_loader::InstalledMapSettings::new(metadata),
    ));
    assert_eq!(
        logic.player_rally_spawn_pos(0),
        Some(glam::Vec3::new(-120.0, 0.0, 140.0))
    );

    // Identical waypoint name on a peer is independent of the driving owner.
    let peer = GameLogic::new();
    let mut peer_map = game_engine::map_data::MapData::new();
    peer_map.width = 128;
    peer_map.height = 128;
    peer_map.heightmap = vec![0; 128 * 128];
    peer_map
        .waypoints
        .push(game_engine::map_data::MapWaypoint {
            id: 1,
            name: "Player_1_Rally".to_string(),
            location: glam::Vec3::new(777.0, 888.0, 12.0),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    peer.services.world_services
        .terrain()
        .write()
        .expect("peer terrain")
        .map_state_mut().admit_geometry(peer_map).unwrap();
    assert_eq!(
        peer.player_rally_spawn_pos(0),
        Some(glam::Vec3::new(777.0, 0.0, 888.0))
    );
    let _ = logic.create_object(
        "AmericaCommandCenter",
        Team::USA,
        glam::Vec3::new(100.0, 0.0, 100.0),
    );
    logic.spawn_skirmish_starting_units();
    let dozer = logic
        .host_objects()
        .registered_values()
        .find(|o| o.team == Team::USA && o.is_alive() && o.is_mobile() && o.can_construct())
        .expect("starting builder");
    let pos = dozer.get_position();
    // GameLogic.cpp:578 findPositionAround(rally, 0.7..1.3 x the starting
    // building's bounding circle radius): the unit lands on that ring.
    let radius = logic
        .host_objects()
        .registered_values()
        .find(|o| o.team == Team::USA && o.identity.template_name == "AmericaCommandCenter")
        .expect("command center")
        .geometry_info()
        .bounding_circle_radius();
    let dist = ((pos.x + 120.0).powi(2) + (pos.z - 140.0).powi(2)).sqrt();
    assert!(
        dist >= radius * 0.7 - 1.0 && dist <= radius * 1.3 + 1.0,
        "starting unit must spawn on the Player_1_Rally ring, got {pos:?} dist={dist} radius={radius}"
    );
    assert_eq!(
        peer.player_rally_spawn_pos(0),
        Some(glam::Vec3::new(777.0, 0.0, 888.0))
    );
}

#[test]
fn installed_map_freezes_first_256_nonempty_placement_names_in_order() {
    use super::script_loader::{InstalledMapSettings, MapMetadata, PlacedObject};
    use std::sync::Arc;

    let mut world = GameLogic::new();
    let names = ["  ", " Tree ", "Tree"]
        .into_iter()
        .map(str::to_owned)
        .chain((0..260).map(|index| format!("Model{index}")));
    let mut metadata = MapMetadata::default();
    for template in names {
        metadata.objects.push(PlacedObject {
            template,
            flags: 0,
            name: None,
            position: Default::default(),
            rotation: None,
            team_name: None,
            player_id: None,
            upgrade: None,
            unsellable: None,
            enabled: None,
            powered: None,
            indestructible: None,
            object_weather: None,
            properties: Default::default(),
        });
    }
    world.scenario.map_load.last_map_settings = Some(Arc::new(InstalledMapSettings::new(metadata)));
    let frozen = world.prewarm_template_names();
    assert!(Arc::ptr_eq(&frozen, &world.prewarm_template_names()));
    assert_eq!(frozen.len(), 256);
    assert_eq!(&frozen[..3], ["Tree", "Tree", "Model0"]);
    assert_eq!(frozen[255], "Model253");
    world.finish_clear_game_data_after_reset();
    assert!(world.prewarm_template_names().is_empty());
    assert_eq!(frozen[255], "Model253");
}

#[test]
fn frozen_road_spans_survive_world_reset_without_reappearing_in_new_frames() {
    use crate::presentation_frame::{PresentationRoadSegment, PresentationWorldEnv};
    use std::sync::Arc;

    let mut world = GameLogic::new();
    world.battle.environment.roads = vec![PresentationRoadSegment {
        template_name: "RoadA".into(),
        from: [9.0, 4.0, 2.0],
        to: [20.0, 4.0, 5.0],
        road_type_id: 17,
        ..Default::default()
    }]
    .into();
    let first = PresentationWorldEnv::from_logic(&world);
    let mut peer = GameLogic::new();
    peer.battle.environment.roads = vec![PresentationRoadSegment {
        template_name: "RoadB".into(),
        road_type_id: 17,
        ..Default::default()
    }]
    .into();
    let second = PresentationWorldEnv::from_logic(&world);
    assert!(Arc::ptr_eq(&first.road_segments, &second.road_segments));
    assert!(Arc::ptr_eq(&first.road_segments, &world.battle.environment.roads));
    world.reset();
    let cleared = PresentationWorldEnv::from_logic(&world);
    assert!(cleared.road_segments.is_empty());
    let peer_frame = PresentationWorldEnv::from_logic(&peer);
    assert_eq!(peer_frame.road_segments[0].template_name, "RoadB");
    assert!(!Arc::ptr_eq(&first.road_segments, &peer_frame.road_segments));
    assert_eq!(first.road_segments[0].template_name, "RoadA");
    assert_eq!(first.road_segments[0].from, [9.0, 4.0, 2.0]);
}

impl GameLogic {
    pub(crate) fn set_fixture_shadow_tint(&mut self, color: Option<u32>) {
        let mut metadata = self.last_parsed_map_settings().unwrap_or_default();
        metadata.shadow_color = color;
        self.scenario.map_load.last_map_settings = Some(std::sync::Arc::new(
            super::script_loader::InstalledMapSettings::new(metadata),
        ));
    }
}
