use super::*;

#[test]
fn illegal_placement_lbc_message_nonempty() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OBJECTS_IN_THE_WAY, LBC_OK, lbc_help_message,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut t = ThingTemplate::new("AmericaBarracks");
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Immobile)
        .set_health(1000.0);
    // C++ BuildAssistant.cpp:705: an immobile, overlapping footprint blocks.
    t.geometry.geometry_info.authored = true;
    t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Cylinder;
    t.geometry.geometry_info.major_radius = 20.0;
    t.geometry.geometry_info.minor_radius = 20.0;
    logic.definitions.templates.insert("AmericaBarracks".into(), t);
    // Place blocking structure at origin.
    let blocker = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("blocker");
    let _ = blocker;
    let code = logic.legal_build_code_at(Team::USA, glam::Vec3::ZERO, "AmericaBarracks");
    assert_ne!(code, LBC_OK, "stacking should fail residual");
    let msg = lbc_help_message(code);
    assert!(
        !msg.is_empty(),
        "illegal LBC needs help residual, code={code}"
    );
    // objects-in-way is the expected residual class when stacking.
    if code == LBC_OBJECTS_IN_THE_WAY {
        assert!(msg.to_ascii_lowercase().contains("objects"));
    }
}

/// An enemy wreck neither forbids a building nor survives it.
#[test]
fn a_wreck_does_not_stand_in_the_way_of_a_building() {
    use crate::game_logic::host_production_buildable_command_residual::LBC_OK;
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    let mut pad = crate::game_logic::ThingTemplate::new("WreckPad");
    pad.add_kind_of(KindOf::Structure).add_kind_of(KindOf::Immobile).set_health(500.0);
    logic.definitions.templates.insert("WreckPad".into(), pad);
    let mut wreck = crate::game_logic::ThingTemplate::new("LyingWreck");
    wreck.add_kind_of(KindOf::Hulk).add_kind_of(KindOf::Immobile).set_health(1.0);
    logic.definitions.templates.insert("LyingWreck".into(), wreck);
    logic.create_object("LyingWreck", Team::GLA, glam::Vec3::ZERO).expect("wreck");
    assert_eq!(logic.legal_build_code_at(Team::USA, glam::Vec3::ZERO, "WreckPad"), LBC_OK);
    assert!(logic.move_objects_for_construction_with_candidates_with_effects(
        "WreckPad", glam::Vec3::ZERO, 0., None, None, &mut Default::default(),
    ));
}

#[test]
fn structure_placement_rejects_no_clear_path() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_NO_CLEAR_PATH, LBC_OK,
    };
    use crate::game_logic::pathfinding::GridPos;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::pathfinding::PathfindCellType;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(400.0, 400.0);
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    let mut dozer_t = ThingTemplate::new("TestPathDozer");
    dozer_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Worker)
        .set_health(250.0);
    logic.definitions.templates.insert("TestPathDozer".into(), dozer_t);
    let mut bar = ThingTemplate::new("TestPathBarracks");
    bar.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("TestPathBarracks".into(), bar);

    let dozer = logic
        .create_object(
            "TestPathDozer",
            Team::USA,
            glam::Vec3::new(-100.0, 0.0, 0.0),
        )
        .expect("dozer");
    // C++ BuildAssistant.cpp:987 CLEAR_PATH → ai->isQuickPathAvailable
    // (AIUpdate.cpp:2080-2091) → Pathfinder::clientSafeQuickDoesPathExistForUI
    // (AIPathfind.cpp:8055-8103): compares TERRAIN zones only. terrain()
    // (AIPathfind.cpp:1782-1791) folds CELL_OBSTACLE into CELL_CLEAR, so
    // structure walls merge zones (applyZone ladder :2636-2666).
    // Crossing other terrain depends on the builder's locomotor set.
    let start = logic
        .pathfinding_system
        .grid
        .world_to_grid(glam::Vec3::new(-100.0, 0.0, 0.0));
    let goal = logic
        .pathfinding_system
        .grid
        .world_to_grid(glam::Vec3::new(100.0, 0.0, 0.0));
    let mid_x = (start.x + goal.x) / 2;
    // The seal must span the full grid height or the zones flow around it.
    let grid_h = logic.pathfinding_system.grid.height();
    for gy in 0..grid_h {
        logic
            .pathfinding_system
            .grid
            .set_cell_type(GridPos::new(mid_x, gy), PathfindCellType::Impassable);
    }
    logic.pathfinding_system.grid.rebuild_path_zones();
    let pad = glam::Vec3::new(100.0, 0.0, 0.0);
    assert_eq!(
        logic.legal_build_code_at_for_builder(Team::USA, pad, "TestPathBarracks", Some(dozer)),
        LBC_NO_CLEAR_PATH
    );
    // Without builder residual, CLEAR_PATH is not required.
    assert_eq!(
        logic.legal_build_code_at(Team::USA, pad, "TestPathBarracks"),
        LBC_OK
    );
    // The same destination across a river is available to an amphibious builder.
    for gy in 0..grid_h {
        logic.pathfinding_system.grid.set_cell_type(
            GridPos::new(mid_x, gy),
            PathfindCellType::Water,
        );
    }
    logic.pathfinding_system.grid.rebuild_path_zones();
    let original = logic.objects.get(&dozer).unwrap().motion.locomotor.locomotor_surfaces;
    use generals_sim::pathfinding::{SURFACE_GROUND, SURFACE_WATER};
    for (surfaces, expected) in [
        (SURFACE_GROUND, LBC_NO_CLEAR_PATH),
        (SURFACE_GROUND | SURFACE_WATER, LBC_OK),
    ] {
        logic.objects.get_mut(&dozer).unwrap().motion.locomotor.locomotor_surfaces = surfaces;
        assert_eq!(
            logic.legal_build_code_at_for_builder(Team::USA, pad, "TestPathBarracks", Some(dozer)),
            expected
        );
    }
    logic.objects.get_mut(&dozer).unwrap().motion.locomotor.locomotor_surfaces = original;
    // Clear wall → path residual OK.
    for gy in 0..grid_h {
        logic
            .pathfinding_system
            .grid
            .set_cell_type(GridPos::new(mid_x, gy), PathfindCellType::Clear);
    }
    logic.pathfinding_system.grid.rebuild_path_zones();
    assert_eq!(
        logic.legal_build_code_at_for_builder(Team::USA, pad, "TestPathBarracks", Some(dozer)),
        LBC_OK
    );
    let without_movement_interface = logic
        .create_object(
            "TestPathBarracks",
            Team::USA,
            glam::Vec3::new(-100.0, 0.0, 80.0),
        )
        .expect("structure without a movement interface");
    assert_eq!(
        logic.legal_build_code_at_for_builder(
            Team::USA,
            pad,
            "TestPathBarracks",
            Some(without_movement_interface),
        ),
        LBC_NO_CLEAR_PATH
    );
    // C++ structure-blind parity: a full CELL_OBSTACLE wall must NOT reject —
    // terrain zones merge across it (AIPathfind.cpp:1782-1791), the ForUI gate
    // stays OK, and AIPlayer.cpp:596-602 teleports the AI dozer if walk fails.
    for gy in 0..grid_h {
        logic
            .pathfinding_system
            .grid
            .set_blocked(GridPos::new(mid_x, gy), true);
    }
    logic.pathfinding_system.grid.rebuild_path_zones();
    assert_eq!(
        logic.legal_build_code_at_for_builder(Team::USA, pad, "TestPathBarracks", Some(dozer)),
        LBC_OK
    );
}

#[test]
fn structure_placement_rejects_not_flat_enough() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_NOT_FLAT_ENOUGH, LBC_OK, footprint_height_delta,
    };
    use crate::game_logic::host_structure_economy::ALLOWED_HEIGHT_VARIATION_FOR_BUILDING;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    assert!((ALLOWED_HEIGHT_VARIATION_FOR_BUILDING - 10.0).abs() < 0.01);
    assert!((footprint_height_delta(&[0.0, 12.0]) - 12.0).abs() < 0.01);

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(400.0, 400.0);
    // Fog off residual so shroud does not interfere.
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    let mut t = ThingTemplate::new("TestFlatBarracks");
    t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("TestFlatBarracks".into(), t);

    // Install synthetic height cache with a steep ridge.
    let w = logic.pathfinding_system.grid.width().max(1) as u32;
    let h = logic.pathfinding_system.grid.height().max(1) as u32;
    let mut heights = vec![0.0_f32; (w * h) as usize];
    // Raise half the grid by 12 (> AllowedHeightVariation 10). Keep the step
    // below C++ WorldHeightMap::setCellCliffFlagFromHeights raw slope limit
    // (maxZ-minZ > 9.8 raw u8 samples): sentinel max 400 makes the 12-unit
    // step ~7.7 raw, so the boundary stays Clear (not Cliff) and the
    // footprint height-variation residual (NOT_FLAT) is the deciding check.
    let max_h = 400.0_f32;
    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            if x == 0 {
                heights[idx] = max_h;
            } else if x as f32 > w as f32 * 0.5 {
                heights[idx] = 12.0;
            }
        }
    }
    assert!(logic.restore_terrain_heights_from_grid(w, h, &heights));

    // Placement straddling the ridge residual should be not flat.
    let ridge = glam::Vec3::new(0.0, 0.0, 0.0);
    // Center may be flat-ish depending on grid origin; sample near world origin
    // which maps into mid-grid after override_world_size.
    let code = logic.legal_build_code_at(Team::USA, ridge, "TestFlatBarracks");
    // If samples all same side of ridge, may still be OK — force by checking
    // a point near the world x midpoint where cells change.
    let mid = glam::Vec3::new(5.0, 0.0, 0.0);
    let code_mid = logic.legal_build_code_at(Team::USA, mid, "TestFlatBarracks");
    assert!(
        code == LBC_NOT_FLAT_ENOUGH || code_mid == LBC_NOT_FLAT_ENOUGH,
        "expected not-flat residual, got {code}/{code_mid}"
    );

    // Flat far-left pad.
    let flat = glam::Vec3::new(-80.0, 0.0, 0.0);
    assert_eq!(
        logic.legal_build_code_at(Team::USA, flat, "TestFlatBarracks"),
        LBC_OK
    );
    assert!(
        logic
            .create_object_under_construction("TestFlatBarracks", Team::USA, flat)
            .is_ok()
    );
}

#[test]
fn structure_placement_checks_fine_samples_inside_the_rotated_footprint() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OK, LBC_RESTRICTED_TERRAIN,
    };
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Team, ThingTemplate};
    use generals_sim::pathfinding::PathfindCellType;

    let mut world = GameLogic::new();
    ensure_test_player_for_team(&mut world, Team::USA);
    world.override_world_size(400.0, 400.0);
    world.set_skirmish_rules(false, true, false, true, 1.0);
    let mut template = ThingTemplate::new("PlacementRectangle");
    template.add_kind_of(KindOf::Structure).set_health(1000.0);
    template.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height: 10.0,
        major_radius: 30.0,
        minor_radius: 5.0,
        authored: true,
    };
    world.definitions.templates.insert(template.name.clone(), template);

    // This cell intersects a fine sample on the long side and misses every
    // coarse sample. A quarter turn moves the rectangle clear of the cell.
    let grid = &mut world.pathfinding_system.grid;
    let cell = grid.world_to_grid(glam::Vec3::new(20.0, 0.0, -5.0));
    grid.set_cell_type(cell, PathfindCellType::Impassable);
    let check = |world: &GameLogic, angle| {
        world.legal_build_code_at_angle_for_builder_ex(
            Team::USA,
            glam::Vec3::ZERO,
            "PlacementRectangle",
            angle,
            None,
            0,
        )
    };
    assert_eq!(check(&world, 0.0), LBC_RESTRICTED_TERRAIN);
    assert_eq!(check(&world, std::f32::consts::FRAC_PI_2), LBC_OK);

    // A quarter turn alone cannot detect a mirrored rectangle. Sample a
    // point on the rotated long side that the opposite yaw leaves clear.
    let yaw = std::f32::consts::FRAC_PI_4;
    let sample = glam::Mat4::from_rotation_y(yaw)
        .transform_point3(glam::Vec3::new(20.0, 0.0, -5.0));
    let grid = &mut world.pathfinding_system.grid;
    grid.set_cell_type(cell, PathfindCellType::Clear);
    let diagonal = grid.world_to_grid(sample);
    grid.set_cell_type(diagonal, PathfindCellType::Impassable);
    assert_eq!(check(&world, yaw), LBC_RESTRICTED_TERRAIN);
    assert_eq!(check(&world, -yaw), LBC_OK);
}

#[test]
fn structure_placement_rejects_restricted_base_terrain_on_flat_walkable_ground() {
    use crate::command_executor::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType, GameCommand, ModifierKeys};
    use crate::fixture_content::{FixtureObject, admit_fixture_content_with_actions};
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OK, LBC_RESTRICTED_TERRAIN,
    };
    use crate::game_logic::script_loader::{BlendTileData, BlendTileTextureClass};
    use crate::game_logic::terrain_definitions::parse_application_terrain_sources;

    let mut world = GameLogic::new();
    admit_fixture_content_with_actions(
        &mut world,
        &[
            FixtureObject::new("TileCheckStructure")
                .kind_of("STRUCTURE IMMOBILE SELECTABLE")
                .health(1000.0)
                .field("Geometry = BOX")
                .field("GeometryMajorRadius = 10")
                .field("GeometryMinorRadius = 10"),
            FixtureObject::new("TileCheckDozer")
                .kind_of("VEHICLE DOZER SELECTABLE")
                .health(300.0)
                .field("CommandSet = TileCheckBuildSet")
                .walker()
                .dozer(),
        ],
        &[],
        "CommandButton TileCheckBuild\n Command = DOZER_CONSTRUCT\n Object = TileCheckStructure\nEnd\nCommandSet TileCheckBuildSet\n 1 = TileCheckBuild\nEnd\n",
    );
    ensure_test_player_for_team(&mut world, Team::USA);
    world.override_world_size(400.0, 400.0);
    world.set_skirmish_rules(false, true, false, true, 1.0);
    let (min, max) = world.world_bounds();
    let mut terrain = crate::game_logic::terrain::TerrainData::flat(min, max);
    let definitions = parse_application_terrain_sources(&[(
        "terrain fixture",
        "Terrain Buildable\n RestrictConstruction = No\nEnd\nTerrain Restricted\n RestrictConstruction = Yes\nEnd\n".into(),
    )]).unwrap();
    terrain.admit_construction_restrictions(
        &BlendTileData {
            tile_ndxes: vec![0, 4, 0, 7],
            blend_tile_ndxes: vec![],
            extra_blend_tile_ndxes: vec![],
            cliff_info_ndxes: vec![],
            cliff_info: vec![],
            texture_classes: ["Buildable", "Restricted"]
                .into_iter()
                .enumerate()
                .map(|(tile, name)| BlendTileTextureClass {
                    first_tile: tile as i32,
                    num_tiles: 1,
                    width: 1,
                    name: name.into(),
                })
                .collect(),
            edge_texture_classes: vec![],
            blended_tiles: vec![],
            cell_cliff_state: None,
        },
        &definitions,
    );
    let permitted = glam::Vec3::new(-80.0, 0.0, 80.0);
    let blocked = glam::Vec3::new(80.0, 0.0, 80.0);
    assert!(!terrain.restricts_construction_at(permitted.x, permitted.z));
    assert!(terrain.restricts_construction_at(blocked.x, blocked.z));
    world.battle.terrain = Some(terrain);

    assert_eq!(
        world.legal_build_code_at(Team::USA, permitted, "TileCheckStructure"),
        LBC_OK
    );
    assert_eq!(
        world.legal_build_code_at(Team::USA, blocked, "TileCheckStructure"),
        LBC_RESTRICTED_TERRAIN,
    );
    let constructor = world
        .create_object_for_player("TileCheckDozer", 0, glam::Vec3::new(-20.0, 0.0, 0.0))
        .unwrap();
    let mut construct = |location, command_id| {
        CommandExecutor::new(&mut world, 0)
            .execute_command(GameCommand {
                command_type: CommandType::DozerConstruct {
                    template_name: "TileCheckStructure".into(),
                    location,
                    orientation: 0.0,
                },
                player_id: 0,
                command_id,
                timestamp: std::time::UNIX_EPOCH,
                selected_units: vec![constructor],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap()
    };
    assert_eq!(construct(blocked, 1), CommandResult::InvalidLocation);
    assert_eq!(construct(permitted, 2), CommandResult::Success);
}

#[test]
fn structure_placement_rejects_shrouded_location() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OK, LBC_SHROUD, cell_shroud_blocks_build,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    assert!(cell_shroud_blocks_build(false));
    assert!(!cell_shroud_blocks_build(true));

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(400.0, 400.0);
    logic.set_skirmish_rules(true, true, false, true, 1.0); // fog on
    let mut t = ThingTemplate::new("TestShroudBarracks");
    t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("TestShroudBarracks".into(), t);

    // Init shroud grid residual covering world.
    {
        let shroud_manager = logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.init_shroud_grid(400.0, 400.0);
        // Leave map shrouded (default Hidden) — do not reveal.
    }
    let pos = glam::Vec3::new(0.0, 0.0, 0.0);
    assert_eq!(
        logic.legal_build_code_at(Team::USA, pos, "TestShroudBarracks"),
        LBC_SHROUD
    );
    // C++ DozerAIUpdate.cpp:1648-1670 — createObject is unconditional after
    // the executor LBC gate; the shroud residual above is the placement gate.
    let scaffold = logic.create_object_under_construction("TestShroudBarracks", Team::USA, pos);
    assert!(scaffold.is_ok());
    // Remove the admitted scaffold through the normal deletion boundary:
    // otherwise the next query tests occupied ground, not revealed shroud.
    let _ = logic.destroy_object(scaffold.unwrap().unwrap());
    logic.process_destroy_list();

    // Permanent reveal → CELLSHROUD_CLEAR residual (active lookers).
    // Temporary reveal only leaves FOGGED, which still blocks build residual.
    {
        let shroud_manager = logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        let _ = shroud.reveal_map_for_player_permanently(0);
    }
    assert_eq!(
        logic.legal_build_code_at(Team::USA, pos, "TestShroudBarracks"),
        LBC_OK
    );
    assert!(
        logic
            .create_object_under_construction("TestShroudBarracks", Team::USA, pos)
            .is_ok()
    );

    // fog_of_war off → fail-open even if shrouded again.
    {
        let shroud_manager = logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        let _ = shroud.shroud_map_for_player(0);
    }
    logic.set_skirmish_rules(false, true, false, true, 1.0);
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
            "TestShroudBarracks"
        ),
        LBC_OK
    );
    // Restore this owner only; other worlds have independent shroud grids.
    {
        let shroud_manager = logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        let _ = shroud.reveal_map_for_player_permanently(0);
    }
}

#[test]
fn structure_placement_rejects_map_edge() {
    use crate::game_logic::host_production_buildable_command_residual::LBC_RESTRICTED_TERRAIN;
    use crate::game_logic::host_structure_economy::MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    assert!((MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD - 30.0).abs() < 0.01);

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    // Authoritative small map.
    logic.override_world_size(200.0, 200.0);
    // Shroud manager is process-global; these residuals are independent of
    // shroud, so pin fog off for deterministic parallel runs.
    logic.set_skirmish_rules(false, true, false, true, 1.0);
    let (min, max) = logic.world_bounds();
    assert!((max.x - min.x - 200.0).abs() < 0.1);

    let mut t = ThingTemplate::new("TestEdgeBarracks");
    t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("TestEdgeBarracks".into(), t);

    // 5 units from +X edge → restricted residual.
    let near_edge = glam::Vec3::new(max.x - 5.0, 0.0, 0.0);
    assert_eq!(
        logic.legal_build_code_at(Team::USA, near_edge, "TestEdgeBarracks"),
        LBC_RESTRICTED_TERRAIN
    );
    // C++ DozerAIUpdate.cpp:1648-1670 — creation itself carries no LBC gate;
    // the restricted-terrain residual above is the placement gate.
    assert!(
        logic
            .create_object_under_construction("TestEdgeBarracks", Team::USA, near_edge)
            .is_ok()
    );

    // Center of map OK.
    let center = glam::Vec3::new(0.0, 0.0, 0.0);
    assert_eq!(
        logic.legal_build_code_at(Team::USA, center, "TestEdgeBarracks"),
        crate::game_logic::host_production_buildable_command_residual::LBC_OK
    );
    assert!(
        logic
            .create_object_under_construction("TestEdgeBarracks", Team::USA, center)
            .is_ok()
    );
}

#[test]
fn supply_center_placement_rejects_too_close_to_supplies() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OK, LBC_TOO_CLOSE_TO_SUPPLIES,
    };
    use crate::game_logic::host_structure_economy::SUPPLY_BUILD_BORDER;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    assert!((SUPPLY_BUILD_BORDER - 20.0).abs() < 0.01);

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0); // LegalBuild edge residual room
    // This fixture isolates supply/overlap legality from its own shroud rules.
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    let mut pile = ThingTemplate::new("ArbitraryRetailSupplyIdentity");
    pile.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplySource)
        .add_kind_of(KindOf::Harvestable)
        .add_kind_of(KindOf::Resource)
        .set_health(1.0);
    logic
        .definitions.templates
        .insert("ArbitraryRetailSupplyIdentity".into(), pile);
    // Its spelling is deliberately supply-like, but without the exact C++
    // capability it must not create a CANNOT_BUILD_NEAR_SUPPLIES exclusion.
    let mut name_only = ThingTemplate::new("SupplyWarehouseNamedButNotAuthored");
    name_only.set_health(1.0);
    logic
        .definitions.templates
        .insert("SupplyWarehouseNamedButNotAuthored".into(), name_only);
    let mut sc = ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .add_kind_of(KindOf::CannotBuildNearSupplies)
        .set_health(2000.0);
    logic.definitions.templates.insert("AmericaSupplyCenter".into(), sc);
    // CC for prereq.
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let _ = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(-500.0, 0.0, 0.0),
        )
        .expect("cc");

    let _ = logic
        .create_object(
            "ArbitraryRetailSupplyIdentity",
            Team::Neutral,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("pile");
    let _ = logic
        .create_object(
            "SupplyWarehouseNamedButNotAuthored",
            Team::Neutral,
            glam::Vec3::new(500.0, 0.0, 0.0),
        )
        .expect("name-only lookalike");

    // Outside structure pad clearance (~40) but inside SupplyBuildBorder band
    // so residual returns LBC_TOO_CLOSE_TO_SUPPLIES (not OBJECTS_IN_THE_WAY).
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
            "AmericaSupplyCenter"
        ),
        LBC_TOO_CLOSE_TO_SUPPLIES
    );
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(550.0, 0.0, 0.0),
            "AmericaSupplyCenter"
        ),
        LBC_OK,
        "a Supply-looking basename without KINDOF_SUPPLY_SOURCE is not a retail exclusion source"
    );
    // Non-supply building near pile is OK for this residual (only CANNOT_BUILD_NEAR).
    let mut bar = ThingTemplate::new("TestBarracksNearPile");
    bar.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("TestBarracksNearPile".into(), bar);
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(80.0, 0.0, 0.0),
            "TestBarracksNearPile"
        ),
        LBC_OK
    );
    // C++ DozerAIUpdate.cpp:1648-1670 — creation is unconditional; the
    // too-close residual above is the placement gate.
    assert!(
        logic
            .create_object_under_construction(
                "AmericaSupplyCenter",
                Team::USA,
                glam::Vec3::new(50.0, 0.0, 0.0),
            )
            .is_ok()
    );
    // The unconditional scaffold created above is now an ordinary obstruction;
    // C++ BuildAssistant.cpp:919-941 checks overlap before supply exclusion.
    assert_ne!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(80.0, 0.0, 0.0),
            "TestBarracksNearPile"
        ),
        LBC_OK
    );
    // Far enough.
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(300.0, 0.0, 0.0),
            "AmericaSupplyCenter"
        ),
        LBC_OK
    );
    assert!(
        logic
            .create_object_under_construction(
                "AmericaSupplyCenter",
                Team::USA,
                glam::Vec3::new(300.0, 0.0, 0.0),
            )
            .is_ok()
    );
}

#[test]
fn structure_placement_rejects_objects_in_the_way() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OBJECTS_IN_THE_WAY, LBC_OK,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0); // LegalBuild edge residual room
    // Shroud manager is process-global; these residuals are independent of
    // shroud, so pin fog off for deterministic parallel runs.
    logic.set_skirmish_rules(false, true, false, true, 1.0);
    // Barracks not in prereq table → fail-open prereq residual.
    let mut t = ThingTemplate::new("TestBarracksPad");
    t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("TestBarracksPad".into(), t);

    let a = logic
        .create_object_under_construction(
            "TestBarracksPad",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("first pad").expect("ObjectId");
    assert_eq!(
        logic.legal_build_code_at(Team::USA, glam::Vec3::new(0.0, 0.0, 0.0), "TestBarracksPad"),
        LBC_OBJECTS_IN_THE_WAY
    );
    // C++ DozerAIUpdate.cpp:1648-1670 — creation is unconditional; the
    // stacked-pad residual above is the placement gate.
    assert!(
        logic
            .create_object_under_construction(
                "TestBarracksPad",
                Team::USA,
                glam::Vec3::new(5.0, 0.0, 0.0),
            )
            .is_ok(),
        "stacked pad still places after the executor gate"
    );
    // Far enough.
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(200.0, 0.0, 0.0),
            "TestBarracksPad"
        ),
        LBC_OK
    );
    assert!(
        logic
            .create_object_under_construction(
                "TestBarracksPad",
                Team::USA,
                glam::Vec3::new(200.0, 0.0, 0.0),
            )
            .is_ok()
    );
    let _ = a;
}
