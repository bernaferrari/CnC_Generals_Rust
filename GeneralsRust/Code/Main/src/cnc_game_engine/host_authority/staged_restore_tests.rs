use super::*;

#[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
#[path = "../map_native_admission/ambient_tests.rs"]
mod map_ambient;
use crate::ai::AIDifficulty;
use crate::game_logic::{GameLogic, GameMode, Player, Team};
use crate::save_load::{GameDifficulty, SaveFileManager, SaveFileType};
use std::time::SystemTime;

use crate::fixture_content::retail_lone_eagle as retail_map_path_for_test;

// GameStateMap restores resolved initial participants before loading map sides.
// Admit a real native configuration once instead of guessing a source roster
// after map creation (which fabricates unmatched default team prototypes).
/// The retail map's Objects and the China AI's PlayerTemplate are the
/// application boot's definitions (GameEngine.cpp:428-458). A fixture that
/// overrides a boot rule (GameData energy, AIData) admits the boot first.
fn admit_retail_boot(source: &mut GameLogic) {
    let definitions = crate::parallel_harness::RetailWorldDefinitions::load()
        .expect("retail boot definitions for staged restore");
    source
        .with_own_services_mut(|source| definitions.admit(source))
        .expect("admit retail boot definitions");
}

fn admit_skirmish_fixture(source: &mut GameLogic, map_name: &str, human: &str, china_ai: bool) {
    // GameEngine::init mounts TheFileSystem (local + BIG) before GameLogic
    // (GameEngine.cpp:281-329); SidesList::prepareForMP_or_Skirmish opens
    // Data\\Scripts\\SkirmishScripts.scb through it (SidesList.cpp:487), which
    // is what adds the AI factions' script Teams to the saved roster.
    let _ = crate::subsystem_manager::SubsystemInterface::init(
        &mut crate::subsystem_manager::FileSystemSubsystem::new(),
    );
    if source.definitions.object_content.receiving_module_content.is_none() {
        admit_retail_boot(source);
    } else if source.definitions.player_setup.player_template_definitions.is_none() {
        // The fixture authored its own Object content; the slots still name
        // retail factions, so admit only the retail lobby catalogs.
        crate::parallel_harness::RetailWorldDefinitions::load()
            .expect("retail lobby catalogs for staged restore")
            .admit_lobby_catalogs(source)
            .expect("admit retail lobby catalogs");
    }
    // Real staged-map fixtures include the app's admitted retail grid policy.
    let rules = source
        .view.session_view
        .camera
        .movement_policy
        .current()
        .overlay_ini_text("GameData\n PartitionCellSize = 40\nEnd\n")
        .unwrap();
    source.admit_camera_application_movement(rules);
    let mut config = crate::skirmish_config::golden_skirmish_config(map_name);
    config.slots[0].player_name = human.into();
    if china_ai {
        config.slots[1].player_name = "Computer".into();
        config.slots[1].faction = "China".into();
        config.slots[1].player_template =
            crate::skirmish_config::SkirmishPlayerTemplateSelection::exact_template_name(
                "FactionChina",
            );
        config.slots[1].ai_difficulty = Some("Hard".into());
    } else {
        config.slots.truncate(1);
    }
    // Slot template indices name the world's own PlayerTemplate catalog
    // (GameLogic.cpp:1318-1319), here the admitted retail boot definitions.
    let config = crate::skirmish_config::lobby_definition_tests::slot_config(source, &config);
    crate::skirmish_config::apply_skirmish_config(source, &config)
        .expect("admit exact initial native Skirmish participants");
}

fn save_info(slot: &str, map_name: String) -> SaveGameInfo {
    SaveGameInfo {
        pristine_map_name: None,
        filename: slot.to_string(),
        display_name: slot.to_string(),
        description: "staged restore test".to_string(),
        map_name,
        campaign_side: None,
        mission_number: None,
        save_date: SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").to_string(),
        play_time: std::time::Duration::ZERO,
        difficulty: GameDifficulty::Medium,
        save_type: SaveFileType::Normal,
    }
}

#[cfg(feature = "game_client")]
pub(super) struct StagedNativeGpuScope(ww3d_engine::SharedEngine);
#[cfg(feature = "game_client")]
pub(super) fn staged_native_fixture_gpu() -> (StagedNativeGpuScope, GraphicsSystem, RenderPipeline) {
    let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
        width: 32,
        height: 32,
        ..Default::default()
    })
    .unwrap();
    // One guard for these reads: separate lock() temporaries in one call
    // keep the first guard until the statement ends (non-reentrant Mutex).
    let (device, queue, color_format, depth_format) = {
        let engine = engine.lock();
        (
            engine.device(),
            engine.queue(),
            engine.color_format(),
            engine.depth_format(),
        )
    };
    let graphics = GraphicsSystem::new(device, queue, color_format, depth_format)
        .unwrap();
    let pipeline = RenderPipeline::initialize(engine.clone(), &graphics).unwrap();
    (StagedNativeGpuScope(engine), graphics, pipeline)
}
#[cfg(feature = "game_client")]
pub(super) fn discard_staged_native_fixture(
    candidate: &mut super::super::map_native_admission::NativeMapCandidate,
    graphics: &mut GraphicsSystem,
    pipeline: &mut RenderPipeline,
) {
    use crate::game_logic::NativeMapAdmission;
    let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
    let mut attempt = candidate
        .attempt(
            pipeline.borrow_native_draw_services(),
            graphics,
            0,
            super::super::native_view_effects::receiving_native_drawable_policy(),
            &mut retirement,
            None,
        )
        .unwrap();
    attempt.discard_attempt().unwrap();
}

#[path = "staged_restore_tests/detached_candidate_lifetime.rs"]
mod detached_candidate_lifetime;

#[path = "staged_restore_tests/restore_admission.rs"]
mod restore_admission;
#[path = "staged_restore_tests/saved_world_installation.rs"]
mod saved_world_installation;
#[path = "staged_restore_tests/service_lifetime.rs"]
mod service_lifetime;
#[path = "staged_restore_tests/native_initialization.rs"]
mod native_initialization;
