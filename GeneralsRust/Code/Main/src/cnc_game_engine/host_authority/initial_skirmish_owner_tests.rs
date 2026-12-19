//! Real startup/archive/map-stage, requiring the installed retail map data.
use super::*;
use crate::game_logic::{GameLogic, GameMode};
use crate::save_load::{GameDifficulty, SaveFileType, SnapshotBuilder, WorldSnapshot};
use crate::skirmish_config::{apply_skirmish_config, golden_skirmish_config};
fn isolated(name: &str, run: impl FnOnce()) {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), name, run);
}
fn map() -> String {
    std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT")
        .and_then(|root| crate::parallel_harness::explicit_retail_install(std::path::Path::new(&root)).ok())
        .and_then(|install| crate::parallel_harness::explicit_retail_map(&install).ok())
        .or_else(|| crate::game_logic::script_loader::find_map_file("Lone Eagle"))
        .expect("licensed Lone Eagle required")
        .to_string_lossy()
        .into_owned()
}
/// The definitions C++ GameEngine::init loads before any game
/// (GameEngine.cpp:428-458): PlayerTemplate, Multiplayer palette, Object INI.
fn retail_definitions() -> crate::parallel_harness::RetailWorldDefinitions {
    crate::parallel_harness::RetailWorldDefinitions::load()
        .expect("licensed retail boot definitions required")
}
fn retail_world() -> GameLogic {
    retail_world_from(&retail_definitions())
}
fn retail_world_from(definitions: &crate::parallel_harness::RetailWorldDefinitions) -> GameLogic {
    // GameEngine::init mounts TheFileSystem before GameLogic; the Skirmish
    // side preparation opens Data\\Scripts\\SkirmishScripts.scb through it
    // (SidesList.cpp:487), which adds the AI factions' script Teams.
    let _ = crate::subsystem_manager::SubsystemInterface::init(
        &mut crate::subsystem_manager::FileSystemSubsystem::new(),
    );
    let mut world = GameLogic::new();
    world
        .with_own_services_mut(|world| definitions.admit(world))
        .expect("admit retail boot definitions");
    // Stand in for the real app's private retail GameData admission, not a
    // loader fallback or a process-global rule read.
    world.admit_camera_application_movement(
        game_engine::common::ini::ini_game_data::CameraMovementRules::default()
            .overlay_ini_text("GameData\n PartitionCellSize = 40\nEnd\n")
            .unwrap(),
    );
    world
}
fn world() -> GameLogic {
    let mut w = retail_world();
    let map = map();
    // Slot template indices name the world's own PlayerTemplate catalog
    // (GameLogic.cpp:1318-1319).
    let config = crate::skirmish_config::lobby_definition_tests::slot_config(
        &w,
        &golden_skirmish_config(&map),
    );
    apply_skirmish_config(&mut w, &config).unwrap();
    assert!(w.load_map(&map));
    w
}
#[cfg(feature = "game_client")]
fn assert_skirmish_restart(restored: &GameLogic) {
    use crate::cnc_game_engine::{replay_window, start_game};
    let expected = restored.initial_skirmish_admission.as_deref().unwrap();
    let request = replay_window::skirmish_restart_request(restored, 30).unwrap();
    assert_eq!(request.mode, GameMode::Skirmish);
    assert_eq!(request.map, expected.config.map);
    let dispatch = request.recorder_dispatch.unwrap();
    assert_eq!((dispatch.game_mode_code, dispatch.max_fps), (2, Some(30)));
    let mut restarted = retail_world();
    apply_skirmish_config(&mut restarted, request.skirmish.as_ref().unwrap()).unwrap();
    if let Some(local) = request.restart_local_slot {
        start_game::restore_restart_local_slot(&mut restarted, local).unwrap();
    }
    assert_eq!(restarted.local_player_id(), restored.local_player_id());
    assert_eq!(restarted.initial_skirmish_admission.as_deref(), Some(expected));
}

fn definitions(w: &GameLogic) -> Vec<(String, u32)> {
    w.team_factory
        .lock()
        .unwrap()
        .list_team_prototypes_in_admission_order()
        .iter()
        .map(|p| (p.get_name().to_string(), p.get_id()))
        .collect()
}
fn persisted(w: &GameLogic) -> serde_json::Value {
    let mut s = SnapshotBuilder::new().create_world_snapshot(w).unwrap();
    s.timestamp = std::time::UNIX_EPOCH;
    serde_json::to_value(s).unwrap()
}
fn save(m: &mut SaveFileManager, slot: &str, w: &GameLogic) {
    let info = SaveGameInfo {
        pristine_map_name: None,
        filename: slot.into(),
        display_name: slot.into(),
        description: "initial admission".into(),
        map_name: w.get_current_map_name().into(),
        campaign_side: None,
        mission_number: None,
        save_date: std::time::SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").into(),
        play_time: std::time::Duration::ZERO,
        difficulty: GameDifficulty::Medium,
        save_type: SaveFileType::Normal,
    };
    #[cfg(feature = "game_client")]
    {
        let mut client = game_client::core::game_client::GameClient::new().unwrap();
        client.bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
            &w.world_services,
        )));
        client.set_frame(23);
        m.save(crate::save_load::SaveRequest::new(slot, w, &info).with_client(&mut client))
            .unwrap();
    }
    #[cfg(not(feature = "game_client"))]
    m.save_game(slot, w, &info).unwrap();
}
fn stage(
    m: &mut SaveFileManager,
    slot: &str,
    w: &GameLogic,
) -> Result<StagedRestoreWorld, RestoreStagingFailure> {
    CnCGameEngine::stage_saved_world_for_restore(
        m,
        slot,
        GameMode::Skirmish,
        std::sync::Arc::new(crate::game_logic::victory_conditions::MapVictoryRules::default()),
        RestoreTemplateCatalog::from_world(w),
        &w.weapon_definition_base,
        &w.projectile_definitions,
        &w.ocl_application_definitions(),
        w.ai_definitions.baseline(),
        w.production_energy_baseline(),
        w.combat_system.historic_damage_limit(),
        w.physics_rules_baseline(),
        w.effective_terrain_definitions(),
        w.current_armor_definitions(),
        w.session_view.camera.settings,
        w.session_view.camera.clip_policy,
        w.session_view.camera.shake_policy,
        w.session_view.camera.movement_policy,
        w.session_view.camera.input_policy,
        &w.world_services,
    )
}
/// [`stage`] for a client save: its CHUNK_ParticleSystem companion needs the
/// detached native presentation owner the application stages with (the same
/// GPU receiver `staged_restore_tests` builds). Release its presentation
/// resources before the fixture installs the staged logic world.
#[cfg(feature = "game_client")]
fn stage_native(
    m: &mut SaveFileManager,
    slot: &str,
    w: &GameLogic,
) -> Result<StagedRestoreWorld, RestoreStagingFailure> {
    let (_gpu, mut graphics, mut pipeline) = super::staged_restore_tests::staged_native_fixture_gpu();
    let mut native = super::super::map_native_admission::NativeMapCandidate::with_epoch(906);
    let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
    let mut attempt = native
        .attempt(
            pipeline.borrow_native_draw_services(),
            &mut graphics,
            0,
            super::super::native_view_effects::receiving_native_drawable_policy(),
            &mut retirement,
            None,
        )
        .unwrap();
    let result = CnCGameEngine::stage_saved_world_for_restore_with_native(
        m,
        slot,
        GameMode::Skirmish,
        crate::save_load::CampaignMapContext::default().with_base_victory_rules(
            std::sync::Arc::new(crate::game_logic::victory_conditions::MapVictoryRules::default()),
        ),
        RestoreTemplateCatalog::from_world(w),
        &w.weapon_definition_base,
        &w.projectile_definitions,
        &w.ocl_application_definitions(),
        w.ai_definitions.baseline(),
        w.production_energy_baseline(),
        w.combat_system.historic_damage_limit(),
        w.physics_rules_baseline(),
        w.effective_terrain_definitions(),
        w.current_armor_definitions(),
        w.session_view.camera.settings,
        w.session_view.camera.clip_policy,
        w.session_view.camera.shake_policy,
        w.session_view.camera.movement_policy,
        w.session_view.camera.input_policy,
        &w.world_services,
        Some(&mut attempt as &mut dyn crate::game_logic::NativeMapAdmission),
    );
    drop(attempt);
    let mut staged = result?;
    staged.native_map = native;
    super::staged_restore_tests::discard_staged_native_fixture(
        &mut staged.native_map,
        &mut graphics,
        &mut pipeline,
    );
    Ok(staged)
}
#[cfg(not(feature = "game_client"))]
fn stage_native(
    m: &mut SaveFileManager,
    slot: &str,
    w: &GameLogic,
) -> Result<StagedRestoreWorld, RestoreStagingFailure> {
    stage(m, slot, w)
}

fn restore_fixture_native(
    saves: &mut SaveFileManager,
    slot: &str,
    live: &mut Box<GameLogic>,
) -> Box<GameLogic> {
    let StagedRestoreWorld {
        mut logic,
        runtime_world,
        ..
    } = stage_native(saves, slot, live).unwrap();
    logic.finish_saved_snapshot_admission().unwrap();
    runtime_world
        .preflight_native(&logic.world_services)
        .unwrap()
        .publish_services();
    std::mem::replace(live, Box::new(logic))
}

fn rewrite_logic(path: &std::path::Path, change: impl FnOnce(&mut WorldSnapshot)) {
    crate::save_load::save_file::rewrite_versioned_save_archive(path, |archive| {
        change(&mut archive.snapshot)
    });
}

#[cfg(feature = "game_client")]
fn append_original_map_suffix(
    path: &std::path::Path,
    original: &game_engine::common::system::skirmish_game_info::SkirmishGameInfo,
) {
    crate::save_load::save_file::rewrite_versioned_save_archive(path, |archive| {
        archive
            .map
            .as_mut()
            .expect("structured map admission")
            .source_game_info = Some(original.clone());
    });
}

#[test]
fn direct_config_archive_rebuilds_saved_initial_foundation_before_strict_map_coverage() {
    isolated(
        "direct_config_archive_rebuilds_saved_initial_foundation_before_strict_map_coverage",
        || {
            let mut source = Box::new(world());
            let initial = source.initial_skirmish_admission.as_ref().unwrap().clone();
            // Exercise the real SnapshotBuilder SINI branch with a nonunit
            // Drawable scale, not merely a default WorldSnapshot version tag.
            // The retail-booted world spawns only admitted Objects (proxy
            // templates cannot be created), so the scaled Drawable is a real
            // retail vehicle carrying the per-instance scale a special power
            // sets at runtime (special_powers.rs drawable_instance_scale).
            let scaled = source
                .create_object_for_player(
                    "AmericaVehicleDozer",
                    0,
                    glam::Vec3::new(100.0, 0.0, 100.0),
                )
                .unwrap();
            source
                .host_object_mut(scaled)
                .unwrap()
                .drawable_instance_scale = 2.0;
            assert_eq!(
                source.host_object(scaled).unwrap().drawable_instance_scale,
                2.0
            );
            let built = SnapshotBuilder::new()
                .create_world_snapshot(&source)
                .unwrap();
            assert!(
                crate::save_load::snapshot::initial_skirmish::read(&built)
                    .unwrap()
                    .is_some()
            );

            assert!(initial.source.is_none());
            source.get_player_mut(0).unwrap().name = "Changed after admission".into();
            source.get_player_mut(0).unwrap().resources.supplies = 123;
            assert_ne!(
                initial.config.slots[0].player_name,
                source.get_player(0).unwrap().name
            );
            let dir = tempfile::tempdir().unwrap();
            let mut saves = SaveFileManager::with_save_directory(dir.path());
            saves.init().unwrap();
            save(&mut saves, "direct", &source);
            let crate::save_load::DecodedGameSave { snapshot, .. } =
                saves.load_game_snapshot("direct").unwrap();
            assert_eq!(
                crate::save_load::snapshot::initial_skirmish::read(&snapshot)
                    .unwrap()
                    .as_deref(),
                Some(initial.as_ref())
            );
            let expected_definitions = definitions(&source);
            assert!(expected_definitions
                .iter()
                .any(|(name, _)| name == "teamSkirmishGLA1"));
            // The detached token owns TeamFactory until the same checked
            // commit that installs the restored GameLogic.
            let previous = restore_fixture_native(&mut saves, "direct", &mut source);
            let restored = source.as_ref();
            assert_eq!(
                restored
                    .host_object(scaled)
                    .unwrap()
                    .drawable_instance_scale,
                2.0,
                "SINI save/restore must not admit an absolute scale as an old multiplier"
            );

            assert_eq!(definitions(restored), expected_definitions);
            assert_eq!(definitions(&previous), expected_definitions);
            for (id, player) in previous.get_players() {
                let loaded = restored.get_player(*id).unwrap();
                assert_eq!(loaded.color_rgb, player.color_rgb);
                assert_eq!(loaded.color_night_rgb, player.color_night_rgb);
                assert_eq!(loaded.start_position, player.start_position);
                assert_eq!(loaded.alliance_team, player.alliance_team);
                assert_eq!(
                    loaded.map_side.map_player_name,
                    player.map_side.map_player_name
                );
                assert_eq!(loaded.map_side.role, player.map_side.role);
                assert_eq!(restored.is_local_player(*id), previous.is_local_player(*id));
            }
            assert_eq!(
                restored.host_objects().registered_len(),
                previous.host_objects().registered_len()
            );
            assert_eq!(
                restored.get_player(0).unwrap().name,
                "Changed after admission"
            );
            assert_eq!(
                restored.get_player(0).unwrap().resources.supplies,
                123
            );
            assert_eq!(
                restored.initial_skirmish_admission.as_deref(),
                Some(initial.as_ref())
            );
            assert_eq!(
                previous.initial_skirmish_admission.as_deref(),
                Some(initial.as_ref())
            );
        },
    );
}

#[cfg(feature = "game_client")]
fn assert_client_setup_has_no_played_record(
    boot: &crate::parallel_harness::RetailWorldDefinitions,
    config: &crate::skirmish_config::SkirmishMatchConfig,
    expected_map: &str,
) {
    let mut world = retail_world_from(boot);
    apply_skirmish_config(&mut world, config).unwrap();
    let initial = world.initial_skirmish_admission.as_ref().unwrap();
    assert!(initial.source.is_none());
    assert!(initial.local_slot_from_client);
    assert_eq!(initial.local_slot, Some(0));
    assert_eq!(initial.config.map, expected_map);
}

#[cfg(feature = "game_client")]
#[test]
fn actual_client_game_info_capture_survives_foreign_setup_and_original_archive_round_trip() {
    isolated(
        "actual_client_game_info_capture_survives_foreign_setup_and_original_archive_round_trip",
        || {
            let boot = retail_definitions();
            let map = map();
            let lobby = std::sync::Arc::new(std::sync::Mutex::new(
                game_client::gui::skirmish_setup::SkirmishSetup::default(),
            ));
            // The lobby selects by index in the receiving world's PlayerTemplate
            // catalog and colors from its Multiplayer palette.
            let mut source = Box::new(retail_world_from(&boot));
            let catalog = source.player_template_definitions.as_ref().unwrap();
            let usa = catalog.find_template_index("FactionAmerica").unwrap() as i32;
            let gla = catalog.find_template_index("FactionGLA").unwrap() as i32;
            let palette = std::sync::Arc::clone(source.multiplayer_definitions.as_ref().unwrap());
            let author = |gi: &mut game_client::gui::skirmish_setup::SkirmishLobby| {
                gi.set_map(map.clone());
                gi.set_seed(317);
                gi.set_starting_cash(19000);
                for (i, state, tpl, name) in [
                    (0, game_client::gui::skirmish_setup::SlotState::Player, usa, "Actual Human"),
                    (1, game_client::gui::skirmish_setup::SlotState::MedAI, gla, "Actual AI"),
                ] {
                    let s = gi.get_slot_mut(i).unwrap();
                    s.set_state(state, name.into(), if i == 0 { 1 } else { 0 });
                    s.set_player_template(tpl);
                    s.set_start_pos(i as i32);
                    s.set_team_number(i as i32);
                    s.set_color(i as i32);
                    s.save_off_original_info();
                }
            };
            {
                let setup_handle = std::sync::Arc::clone(&lobby);

                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                setup.set_selected_map(map.clone());
                let gi = setup.lobby_mut();
                gi.reset();
                author(gi);
            }
            let before_start =
                crate::skirmish_config::config_from_client_skirmish_setup(&lobby.lock().unwrap(), None, &palette).unwrap();
            let observed = &before_start.source_game_info.as_ref().unwrap().0;
            assert!(!observed.in_game && !observed.in_progress);
            assert_client_setup_has_no_played_record(&boot, &before_start, &map);
            {
                let setup_handle = std::sync::Arc::clone(&lobby);

                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                let info = setup.lobby_mut();
                info.enter_game();
                author(info);
                info.set_local_ip(1);
                info.start_game(0);
            }
            let config = crate::skirmish_config::config_from_client_skirmish_setup(&lobby.lock().unwrap(), None, &palette).unwrap();
            let observed = &config.source_game_info.as_ref().unwrap().0;
            assert!(observed.in_game && observed.in_progress);
            // A real native alias override differs from the raw GameInfo path.
            // Exact-agreement is intentionally conservative: keep this valid
            // typed input but do not claim that raw path as original currentMap.
            let overridden =
                crate::skirmish_config::config_from_client_skirmish_setup(&lobby.lock().unwrap(), Some("Lone Eagle"), &palette)
                    .unwrap();
            assert_ne!(
                overridden.map,
                overridden.source_game_info.as_ref().unwrap().0.map_name
            );
            assert_client_setup_has_no_played_record(&boot, &overridden, "Lone Eagle");
            apply_skirmish_config(&mut source, &config).unwrap();
            assert!(source.load_map(&map));
            let initial = source.initial_skirmish_admission.as_ref().unwrap().clone();
            let original = initial.source.clone().unwrap();
            let mut mismatched = initial.as_ref().clone();
            mismatched.config.slots[0].color_rgb.0 ^= 1;
            let error = mismatched
                .validate_definitions(source.player_template_definitions.as_ref())
                .unwrap_err();
            assert!(
                error.contains("receiving palette/RGB disagreement"),
                "{error}"
            );
            assert_eq!(original.slots[0].name, "Actual Human");
            assert_eq!(original.slots[1].orig_color, 1);
            let mut wrong_map = initial.as_ref().clone();
            wrong_map.source.as_mut().unwrap().map_name = "Disagreeing selected map".into();
            assert!(
                wrong_map
                    .validate()
                    .unwrap_err()
                    .contains("admitted map identity")
            );
            {
                let other_handle = std::sync::Arc::clone(&lobby);

                let mut other = other_handle.lock().unwrap_or_else(|e| e.into_inner());
                other.lobby_mut().reset();
                other
                    .lobby_mut()
                    .set_starting_cash(1);
            }
            let dir = tempfile::tempdir().unwrap();
            let mut saves = SaveFileManager::with_save_directory(dir.path());
            saves.init().unwrap();
            source.admit_retail_rank_catalog_for_test();
            let expected_ranks = source.authored_ranks();
            assert_eq!(expected_ranks.rank_level_count(), 5);
            save(&mut saves, "client", &source);
            let expected_definitions = definitions(&source);
            let previous = restore_fixture_native(&mut saves, "client", &mut source);
            assert_eq!(source.authored_ranks(), expected_ranks);
            let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(
                source.as_mut(), 0,
            ).unwrap();
            assert_eq!(frame.local_rank_level, 1);
            assert_eq!(frame.local_rank_progress_percent, 0);
            let restored = source.as_ref();
            assert_skirmish_restart(restored);
            assert_eq!(
                restored.initial_skirmish_admission.as_deref(),
                Some(initial.as_ref())
            );
            assert_eq!(
                restored
                    .initial_skirmish_admission
                    .as_ref()
                    .unwrap()
                    .source
                    .as_ref(),
                Some(&original)
            );
            assert_eq!(definitions(restored), expected_definitions);
            assert_eq!(restored.get_player(0).unwrap().resources.supplies, 19000);
            // The restored world's physical geometry now lives in Save. Re-saving
            // retains the genuine initial logical map rather than recapturing
            // it from that scratch path or silently dropping the source record.
            save(&mut saves, "client_resaved", restored);
            let crate::save_load::DecodedGameSave {
                snapshot: resaved, ..
            } = saves.load_game_snapshot("client_resaved").unwrap();
            let resaved_initial = crate::save_load::snapshot::initial_skirmish::read(&resaved)
                .unwrap()
                .unwrap();
            assert_eq!(resaved_initial.source.as_ref(), Some(&original));
            assert_eq!(resaved_initial.config.map, initial.config.map);
            assert_eq!(resaved_initial.local_slot, initial.local_slot);
            // Keep the actual original GameStateMap suffix, remove only the
            // port-added capsule: receiving definition admission must derive
            // from that genuine record, never the currently published lobby.
            save(&mut saves, "source_only", &previous);
            rewrite_logic(&saves.get_save_path("source_only"), |w| {
                assert!(w.initial_skirmish.take().is_some());
            });
            let crate::save_load::DecodedGameSave {
                snapshot: original_snapshot,
                ..
            } = saves.load_game_snapshot("source_only").unwrap();
            assert!(
                crate::save_load::snapshot::initial_skirmish::read(&original_snapshot)
                    .unwrap()
                    .is_none()
            );
            assert_eq!(
                crate::save_load::snapshot::initial_skirmish::source(&original_snapshot).unwrap(),
                Some(original.clone())
            );
            restore_fixture_native(&mut saves, "source_only", &mut source);
            let imported = source.as_ref();
            assert_eq!(definitions(imported), expected_definitions);
            assert_eq!(
                imported
                    .initial_skirmish_admission
                    .as_ref()
                    .unwrap()
                    .source
                    .as_ref(),
                Some(&original)
            );
            assert_eq!(imported.get_player(0).unwrap().resources.supplies, 19000);
        },
    );
}
#[test]
fn rejected_initial_records_and_unknown_authored_definition_preserve_running_owner_and_peer() {
    isolated(
        "rejected_initial_records_and_unknown_authored_definition_preserve_running_owner_and_peer",
        || {
            let mut source = world();
            let mut peer = world();
            peer.get_player_mut(0).unwrap().resources.supplies = 321;
            let dir = tempfile::tempdir().unwrap();
            let mut saves = SaveFileManager::with_save_directory(dir.path());
            saves.init().unwrap();
            save(&mut saves, "historic", &source);
            save(&mut saves, "malformed", &source);
            rewrite_logic(&saves.get_save_path("historic"), |w| {
                assert!(w.initial_skirmish.take().is_some());
            });
            rewrite_logic(&saves.get_save_path("malformed"), |w| {
                use crate::save_load::snapshot::initial_skirmish::InitialAdmissionRecord;
                let Some(InitialAdmissionRecord::Native(saved)) =
                    w.initial_skirmish.as_deref_mut()
                else {
                    panic!("expected saved native admission");
                };
                saved.config.rules.game_speed = f32::NAN;
            });
            let before = persisted(&source);
            let peer_before = persisted(&peer);
            let error = stage(&mut saves, "historic", &source).err().unwrap();
            assert!(
                error.as_str().contains(
                    "Missing saved initial SkirmishGameInfo and native resolved admission"
                ),
                "{error}"
            );
            assert!(
                stage(&mut saves, "malformed", &source)
                    .err()
                    .unwrap()
                    .as_str()
                    .contains("invalid saved initial Skirmish map/rules")
            );
            assert_eq!(persisted(&source), before);
            assert_eq!(persisted(&peer), peer_before);
            source
                .team_factory
                .lock()
                .unwrap()
                .init_team_owned_with_effects(
                    "UnknownAuthoredDefinition".into(),
                    "player0".into(),
                    false,
                    None,
                    Some(0),
                )
                .unwrap();
            save(&mut saves, "unknown", &source);
            let before = persisted(&source);
            let error = stage(&mut saves, "unknown", &source).err().unwrap();
            assert!(error.as_str().contains("invalid prototype coverage"), "{error}");
            assert!(error.as_str().contains("UnknownAuthoredDefinition"), "{error}");
            assert_eq!(persisted(&source), before);
            assert_eq!(persisted(&peer), peer_before);
        },
    );
}

#[cfg(feature = "game_client")]
#[test]
fn actual_random_color_client_input_keeps_native_archive_and_nonfirst_local_authority() {
    isolated(
        "actual_random_color_client_input_keeps_native_archive_and_nonfirst_local_authority",
        || {
            let boot = retail_definitions();
            let map = map();
            let lobby = std::sync::Arc::new(std::sync::Mutex::new(
                game_client::gui::skirmish_setup::SkirmishSetup::default(),
            ));
            // The lobby selects by index in the receiving world's PlayerTemplate
            // catalog and colors from its Multiplayer palette.
            let mut source = Box::new(retail_world_from(&boot));
            let catalog = source.player_template_definitions.as_ref().unwrap();
            let usa = catalog.find_template_index("FactionAmerica").unwrap() as i32;
            let gla = catalog.find_template_index("FactionGLA").unwrap() as i32;
            let palette = std::sync::Arc::clone(source.multiplayer_definitions.as_ref().unwrap());
            {
                let setup_handle = std::sync::Arc::clone(&lobby);

                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                setup.set_selected_map(map.clone());
                let gi = setup.lobby_mut();
                gi.reset();
                gi.set_map(map.clone());
                gi.set_seed(713);
                gi.set_starting_cash(19000);
                for (i, tpl, ip) in [(0, usa, 1), (1, gla, 2)] {
                    let slot = gi.get_slot_mut(i).unwrap();
                    slot.set_state(
                        game_client::gui::skirmish_setup::SlotState::Player,
                        format!("Actual Human {i}"),
                        ip,
                    );
                    slot.set_player_template(tpl);
                    slot.set_start_pos(i as i32);
                    slot.set_team_number(i as i32);
                    slot.set_color(-1);
                    slot.save_off_original_info();
                }
                gi.set_local_ip(2);
                gi.set_in_game();
                assert_eq!(gi.get_local_slot_num(), 1);
            }
            let config = crate::skirmish_config::config_from_client_skirmish_setup(&lobby.lock().unwrap(), None, &palette).unwrap();
            let raw = config.source_game_info.as_ref().unwrap().0.clone();
            assert_eq!(config.source_game_info.as_ref().unwrap().1, 1);
            assert_eq!(raw.slots[0].color, -1);
            assert_eq!(raw.slots[1].color, -1);
            apply_skirmish_config(&mut source, &config).unwrap();
            // Random is an authored selection request, not the converter's
            // provisional RGB. Save continuation must retain the value actually
            // admitted by the receiving match (CPP populateRandomSideAndColor).
            let expected_colors = config
                .slots
                .iter()
                .filter(|s| s.is_active)
                .map(|slot| {
                    let id = slot.slot_index as u32;
                    let player = source.get_player(id).unwrap();
                    let accepted = source
                        .initial_skirmish_admission
                        .as_ref()
                        .unwrap()
                        .config
                        .slots
                        .iter()
                        .find(|s| s.slot_index == slot.slot_index)
                        .unwrap();
                    assert_eq!(
                        player.color_rgb, accepted.color_rgb,
                        "initial admission retains actual selected current color"
                    );
                    assert!(
                        palette.color_definitions.iter().any(|definition| {
                            let packed = definition.get_color();
                            (
                                ((packed >> 16) & 255) as u8,
                                ((packed >> 8) & 255) as u8,
                                (packed & 255) as u8,
                            ) == player.color_rgb
                        }),
                        "Random admission must choose an authored palette color"
                    );
                    (id, player.color_rgb, player.color_night_rgb)
                })
                .collect::<Vec<_>>();
            assert_eq!(
                &config.source_game_info.as_ref().unwrap().0,
                &raw,
                "resolution never rewrites the caller's prestart observation"
            );
            assert_eq!(source.local_player_id(), Some(1));
            assert!(!source.is_local_player(0));
            assert!(source.is_local_player(1));
            assert!(source.load_map(&map));
            for (id, color, night) in &expected_colors {
                let player = source.get_player(*id).unwrap();
                assert_eq!(
                    player.color_rgb, *color,
                    "map foundation preserves admitted current color"
                );
                assert_eq!(
                    player.color_night_rgb, *night,
                    "map foundation preserves admitted night color"
                );
            }
            let initial = source.initial_skirmish_admission.as_ref().unwrap();
            assert!(
                initial.source.is_none(),
                "prestart GameInfo must not invent the missing in-progress lifecycle"
            );
            assert!(initial.local_slot_from_client);
            assert_eq!(initial.local_slot, Some(1));
            let peer = world();
            let peer_before = persisted(&peer);
            let dir = tempfile::tempdir().unwrap();
            let mut saves = SaveFileManager::with_save_directory(dir.path());
            saves.init().unwrap();
            save(&mut saves, "random_color", &source);
            let crate::save_load::DecodedGameSave { snapshot, .. } =
                saves.load_game_snapshot("random_color").unwrap();
            assert!(
                crate::save_load::snapshot::initial_skirmish::read(&snapshot)
                    .unwrap()
                    .is_some()
            );
            assert!(
                crate::save_load::snapshot::initial_skirmish::source(&snapshot)
                    .unwrap()
                    .is_none()
            );
            let expected_definitions = definitions(&source);
            let previous = restore_fixture_native(&mut saves, "random_color", &mut source);
            let restored = source.as_ref();
            assert_skirmish_restart(restored);
            assert_eq!(restored.local_player_id(), Some(1));
            assert!(!restored.is_local_player(0));
            assert!(restored.is_local_player(1));
            assert_eq!(
                restored.initial_skirmish_admission.as_deref(),
                previous.initial_skirmish_admission.as_deref()
            );
            for (id, color, night) in expected_colors {
                assert_eq!(restored.get_player(id).unwrap().color_rgb, color);
                assert_eq!(
                    restored.get_player(id).unwrap().color_night_rgb,
                    night,
                    "save continuation preserves admitted night color"
                );
            }
            assert_eq!(definitions(restored), expected_definitions);
            assert_eq!(persisted(&peer), peer_before);
            let before = persisted(&source);
            save(&mut saves, "unresolved_original", &source);
            rewrite_logic(&saves.get_save_path("unresolved_original"), |snapshot| {
                crate::save_load::snapshot::initial_skirmish::append_original_to_world(
                    snapshot,
                    raw.clone(),
                )
                .unwrap();
            });
            append_original_map_suffix(&saves.get_save_path("unresolved_original"), &raw);
            let error = stage(&mut saves, "unresolved_original", &source)
                .err()
                .unwrap();
            assert!(
                error.as_str().contains("unresolved or invalid color index -1"),
                "{error}"
            );
            assert_eq!(persisted(&source), before);
            assert_eq!(persisted(&peer), peer_before);
        },
    );
}

#[cfg(feature = "game_client")]
#[test]
fn replay_fork_retail_skirmish_retains_live_roster_and_restores_branch() {
    isolated(
        "replay_fork_retail_skirmish_retains_live_roster_and_restores_branch",
        || {
            use crate::ai::AIDifficulty;
            use crate::cnc_game_engine::replay_fork::take_control;
            let mut source = Box::new(world());
            for _ in 0..15 {
                source.update();
            }
            source.prepare_native_command_mode(GameMode::Replay);
            source.apply_replay_observer_as_local_player();
            let frame = source.frame;
            let bases: Vec<_> = source
                .host_objects()
                .registered_values()
                .filter(|o| {
                    o.owner_player_id == Some(0)
                        && o.is_kind_of(crate::game_logic::KindOf::CommandCenter)
                })
                .map(|o| o.id)
                .collect();
            let count = source.host_objects().registered_len();
            let cash = source.get_player(1).unwrap().effective_supplies();
            assert_eq!(
                take_control(&mut source, Some(1), AIDifficulty::Hard).unwrap(),
                1
            );
            assert_eq!(source.frame, frame);
            assert_eq!(source.host_objects().registered_len(), count);
            assert_eq!(source.get_player(1).unwrap().effective_supplies(), cash);
            assert_eq!(source.local_player_id(), Some(1));
            assert!(!source.ai_manager_contains_player(1));
            assert_eq!(source.host_ai_difficulty(0), Some(AIDifficulty::Hard));
            assert!(source.is_host_ai_active(0));
            assert!(source.get_player(0).unwrap().map_side.is_skirmish_ai);
            for _ in 0..15 {
                source.update();
            }
            assert!(source.ai_manager.ai_players[&0].initialized_on_map());
            assert!(
                bases
                    .iter()
                    .all(|&id| source.host_object(id).is_some_and(|o| o.is_alive()))
            );
            assert!(source.frame > frame);
            let directory = tempfile::tempdir().unwrap();
            let mut saves = SaveFileManager::with_save_directory(directory.path());
            save(&mut saves, "practice", &source);
            let previous = restore_fixture_native(&mut saves, "practice", &mut source);
            assert_eq!(source.frame, previous.frame);
            assert_eq!(source.game_mode(), GameMode::Skirmish);
            assert_eq!(source.local_player_id(), Some(1));
            assert!(source.get_player(1).unwrap().is_human);
            assert!(source.is_host_ai_active(0));
            assert_eq!(source.host_ai_difficulty(0), Some(AIDifficulty::Hard));
        },
    );
}
