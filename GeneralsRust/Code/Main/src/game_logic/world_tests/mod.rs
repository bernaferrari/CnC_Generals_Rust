//! Host GameLogic unit tests (child of `game_logic.rs` via `#[path]`).
#![allow(unused_imports, non_snake_case, unused_variables, dead_code)]
use super::*;

mod body_order_tests;
mod connected_session;
mod damage_reaction_tests;
mod direct_destroy_owner;
mod factory_frame_tests;
mod factory_exit_owner_tests;
mod frame_publication_tests;
mod health_receipt_tests;
mod object_frame_tests;
mod object_publication_tests;
mod helpers;
use helpers::*;

const VICTORY_FIXTURE_OBJECTS: &str = "Object TestInfantry\n KindOf = INFANTRY SELECTABLE SCORE\n BuildCost = 100\n Body = ActiveBody Body\n  MaxHealth = 80\n  InitialHealth = 80\n End\nEnd\nObject TestBuilding\n KindOf = STRUCTURE MP_COUNT_FOR_VICTORY SELECTABLE\n BuildCost = 500\n EnergyProduction = -1\n Body = ActiveBody Body\n  MaxHealth = 1200\n  InitialHealth = 1200\n End\nEnd\n";

mod base_defenses;
mod cave_bridge;
mod combat_particles_and_economy;
mod crates_and_salvage;
mod hud_feedback_chains;
mod match_start_radar_tests;
mod move_receipt_tests;
mod network_and_scripts;
mod ocl_and_bombs;
mod parachute_and_rebuild;
mod phase3_produce;
mod pilots_and_movement;
mod player_economy_tests;
mod production_and_mobs;
mod projectile_publication_tests;
mod projectiles_air;
mod radar_owner;
mod scatter_and_chain;
mod science_and_upgrades;
mod sale_and_refund_tests;
mod upgrade_completion_owner;
mod world_scenarios;
mod ordinary_frame_tests;
mod shells_and_missiles;
mod slow_death_definition_owner;
mod strategy_and_stealth;
mod special_power_timer_tests;
mod superweapon_initiate_at_location;
mod superweapons_and_plans;
mod team_factory_owner_red;
mod unit_residuals;
mod vehicles_and_lasers;
mod weapon_and_movement_frame_tests;

#[test]
fn fast_chunky_sync_fail_opens_when_legacy_globals_are_busy() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "fast_chunky_sync_fail_opens_when_legacy_globals_are_busy",
        fast_chunky_sync_fail_opens_when_legacy_globals_are_busy_case,
    );
}

fn fast_chunky_sync_fail_opens_when_legacy_globals_are_busy_case() {
    // Abandoned startup workers can still hold THE_TERRAIN_LOGIC / SidesList /
    // PlayerList / TeamFactory after generation bump. start_game_from_ui is
    // synchronous, so blocking writes hang Loading. Fail-open must return.
    let mut logic = GameLogic::new();

    let mut toc = std::collections::HashMap::new();
    toc.insert(1, "HeightMapData".to_string());
    let mut bytes = b"CkMp".to_vec();
    bytes.extend_from_slice(&1i32.to_le_bytes());
    bytes.push(13);
    bytes.extend_from_slice(b"HeightMapData");
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&13i32.to_le_bytes());
    bytes.extend_from_slice(&1i32.to_le_bytes());
    bytes.extend_from_slice(&1i32.to_le_bytes());
    bytes.extend_from_slice(&1i32.to_le_bytes());
    bytes.push(0);
    let chunky = crate::game_logic::script_loader::ChunkyMap {
        source: std::path::PathBuf::from("synthetic-busy-locks.map"),
        toc,
        body_offset: 4 + 4 + 1 + 13 + 4,
        bytes,
    };
    let terrain_logic = gamelogic::terrain::get_terrain_logic();
    let _terrain = terrain_logic.write().expect("hold THE_TERRAIN_LOGIC");
    let sides_list = gamelogic::system::engine_stores::active_services();
    let _sides = sides_list.sides().write().expect("hold THE_SIDES_LIST");
    let player_list = gamelogic::player::ThePlayerList();
    let _players = player_list.write().expect("hold ThePlayerList");
    let team_factory = gamelogic::team::get_team_factory();
    let _teams = team_factory.lock().expect("hold THE_TEAM_FACTORY");
    let file_system = game_engine::common::system::file_system::get_file_system();
    let _fs = file_system.lock().expect("hold FileSystem");

    // The exact child watchdog detects a blocking call: all five guards stay
    // held on this thread until sync returns. This is not a frame-time benchmark.
    logic.sync_legacy_runtime_from_fast_chunky(chunky.source.as_path(), &chunky);
    // Explicitly release every held global guard after the operation. The
    // isolated child proves the sync returns while all five remain held, while
    // keeping a lock failure local to this test process.
    drop(_fs);
    drop(_teams);
    drop(_players);
    drop(_sides);
    drop(_terrain);
}

#[test]
fn global_terrain_load_map_data_does_not_deadlock_on_bridge() {
    // C++ TerrainLogic::addBridgeToLogic (TerrainLogic.cpp:1514) registers
    // bridges while loadMap already owns TheTerrainLogic. Rust
    // classify_bridge_cells used to RwLock::read the same singleton and hang
    // Lone Eagle load_map inside Fast legacy terrain write.
    let mut map_data = game_engine::map_data::MapData::new();
    map_data.width = 4;
    map_data.height = 4;
    map_data.heightmap = vec![10; 16];
    map_data
        .bridges
        .push(game_engine::map_data::BridgeData::new(
            glam::Vec3::new(0.0, 0.0, 20.0),
            glam::Vec3::new(40.0, 0.0, 20.0),
            10.0,
            "TestBridge".to_string(),
        ));
    let mut logic = GameLogic::new();
    let started = std::time::Instant::now();
    {
        // Main admits terrain and pathfinder geometry through the same owner.
        let terrain_owner_handle = logic.world_services.terrain().clone();
        let mut terrain = terrain_owner_handle.write().expect("own terrain");
        logic
            .admit_map_bridge_geometry(&mut terrain, map_data)
            .unwrap();
        assert!(
            terrain.get_first_bridge().is_some(),
            "map bridge must still register"
        );
        let layer = terrain
            .get_first_bridge()
            .expect("registered bridge")
            .get_layer() as u8;
        assert!(
            logic
                .pathfinding_system
                .grid
                .admitted_bridge_states()
                .iter()
                .any(|(admitted_layer, _, _, _)| *admitted_layer == layer),
            "terrain bridge layer must be admitted in its owner's grid"
        );
    }
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "load_map_data deadlocked on THE_TERRAIN_LOGIC for {:?}",
        started.elapsed()
    );
}
#[test]
fn process_destroy_list_runs_inside_each_logic_frame() {
    // C++ GameLogic.cpp:3762 processDestroyList is inside every update(),
    // not once after the fixed-step catch-up batch (hq-x4im).
    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let id = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::ZERO)
        .expect("unit");
    let _ = logic.mark_object_for_destruction(id, None);
    assert!(logic.get_object(id).is_some(), "queued, not yet removed");
    logic.update_simulation(1.0 / 30.0);
    assert!(
        logic.get_object(id).is_none(),
        "processDestroyList must run inside update_simulation / each fixed step"
    );
}

#[test]
fn victory_conditions_update_inside_each_logic_frame() {
    // C++ GameLogic.cpp:3769 TheVictoryConditions->UPDATE() is inside
    // GameLogic::update, not only PresentationFrame::build (hq-en3j).
    use crate::game_logic::VictoryCondition;
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources([("VictoryFixtures.ini".into(), VICTORY_FIXTURE_OBJECTS.into())]).unwrap();
    logic.start_new_game(GameMode::Skirmish).unwrap();
    ensure_test_infantry_template(&mut logic);
    ensure_test_structure_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    // C++ VictoryConditions.cpp:250-280 hasSinglePlayerBeenDefeated: under
    // skirmish VICTORY_NOBUILDINGS a player survives only while it holds a
    // KINDOF_STRUCTURE + KINDOF_MP_COUNT_FOR_VICTORY building (Team.cpp
    // hasAnyBuildings(mask)). Without one, BOTH players fall on the same
    // frame and C++ yields a draw, so give USA a victory-counting CC.
    let _usa_cc = logic
        .create_object("TestBuilding", Team::USA, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("usa cc");
    let _usa = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("usa");
    let gla = logic
        .create_object("TestInfantry", Team::GLA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("gla");
    let _ = logic.mark_object_for_destruction(gla, None);
    logic.update_simulation(1.0 / 30.0);
    assert!(
        logic.get_object(gla).is_none(),
        "loser unit must be gone before victory UPDATE"
    );
    let outcome = logic.evaluate_victory_condition().unwrap();
    assert!(
        matches!(outcome, Some(VictoryCondition::Winner(_))),
        "victory must be decided on the logic frame that processed destroy, got {outcome:?}"
    );
}

#[test]
fn skirmish_razing_last_enemy_building_defeats_player_with_units_left() {
    // C++ GameLogic.cpp:1606 startNewGame sets VICTORY_NOBUILDINGS.
    // VictoryConditions.cpp:272-277 hasSinglePlayerBeenDefeated: with only
    // that flag, razing every enemy building defeats that player even if
    // units remain (C++ then killPlayer leftover infantry).
    use crate::game_logic::{VictoryCondition, VictoryType};
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources([("VictoryFixtures.ini".into(), VICTORY_FIXTURE_OBJECTS.into())]).unwrap();
    logic.start_new_game(GameMode::Skirmish).unwrap();
    logic.clear_all_players();
    ensure_test_infantry_template(&mut logic);
    ensure_test_structure_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);

    assert_eq!(
        logic.victory_type(),
        VictoryType::NO_BUILDINGS,
        "skirmish must use C++ VICTORY_NOBUILDINGS, not annihilation"
    );

    let _usa_cc = logic
        .create_object("TestBuilding", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("usa building");
    let gla_cc = logic
        .create_object("TestBuilding", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0))
        .expect("gla building");
    let gla_unit = logic
        .create_object("TestInfantry", Team::GLA, glam::Vec3::new(90.0, 0.0, 0.0))
        .expect("gla infantry leftover");

    assert!(
        logic.evaluate_victory_condition().unwrap().is_none(),
        "match must continue while the enemy still has a building"
    );
    // C++ Team::hasAnyBuildings skips isEffectivelyDead / isDestroyed. Host
    // structure topple keeps a sliver of HP so the object stays in the map;
    // victory must still treat that razed building as gone.
    if let Some(obj) = logic.host_object_mut(gla_cc) {
        obj.health.current = 0.0;
        obj.status.effectively_dead = true;
    }
    assert!(
        logic.get_object(gla_cc).is_some_and(|obj| !obj.is_alive()),
        "razed building must be effectively dead for hasAnyBuildings"
    );
    assert!(
        logic.get_object(gla_unit).is_some_and(|obj| obj.is_alive()),
        "leftover enemy units must not block NOBUILDINGS defeat"
    );

    let outcome = logic.evaluate_victory_condition().unwrap();
    assert!(
        matches!(outcome, Some(VictoryCondition::Winner(_))),
        "razing the last enemy building must end the skirmish, got {outcome:?}"
    );
    // C++ VictoryConditions.cpp:196 + Player::killPlayer — leftover army
    // is destroyed and money is withdrawn to 0.
    assert!(
        logic.get_object(gla_unit).is_none()
            || logic
                .get_object(gla_unit)
                .is_some_and(|obj| !obj.is_alive()),
        "killPlayer must destroy leftover army"
    );
    let gla_player = logic.get_player(2).expect("gla player");
    assert_eq!(gla_player.resources.supplies, 0, "killPlayer zeros money");
    assert!(!gla_player.is_alive);
}

#[test]
fn campaign_does_not_run_multiplayer_annihilation() {
    // C++ VictoryConditions.cpp:125 early-return unless isMultiplayer.
    use crate::game_logic::VictoryCondition;
    let mut logic = GameLogic::new();
    logic.admit_object_ini_sources([("VictoryFixtures.ini".into(), VICTORY_FIXTURE_OBJECTS.into())]).unwrap();
    logic.start_new_game(GameMode::SinglePlayer).unwrap();
    logic.clear_all_players();
    ensure_test_infantry_template(&mut logic);
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let _usa = logic
        .create_object("TestInfantry", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("usa");
    assert!(
        logic.evaluate_victory_condition().unwrap().is_none(),
        "campaign must not hard-end via MP annihilation, got {:?}",
        logic.evaluate_victory_condition().unwrap()
    );
    let _ = VictoryCondition::Draw;
}

mod production_timing_parity;
