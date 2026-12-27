use super::*;

#[test]
fn staged_load_failure_keeps_only_an_active_match_state() {
    assert_eq!(
        CnCGameEngine::staged_load_failure_return_state(GameState::InGame),
        GameState::InGame
    );
    assert_eq!(
        CnCGameEngine::staged_load_failure_return_state(GameState::Paused),
        GameState::Paused
    );
    for shell_state in [
        GameState::Initializing,
        GameState::Menu,
        GameState::Loading,
        GameState::Victory,
        GameState::Defeat,
        GameState::Exiting,
    ] {
        assert_eq!(
            CnCGameEngine::staged_load_failure_return_state(shell_state),
            GameState::Menu
        );
    }
}

#[test]
fn staged_load_error_branch_preserves_live_world_contract() {
    assert!(!HostLoadFailure::Staging("bad map".into()).requires_match_reset());
    assert!(HostLoadFailure::Committed("bad drawable".into()).requires_match_reset());
}

#[test]
fn offline_restore_prefers_saved_skirmish_over_live_campaign() {
    let mode = CnCGameEngine::offline_restore_mode_for_save(
        GameMode::SinglePlayer,
        &save_info("slot", "Maps\\Alpine.map".into()),
        Some(2),
    )
    .expect("saved skirmish must restore");
    assert_eq!(mode, GameMode::Skirmish);
    let mode = CnCGameEngine::offline_restore_mode_for_save(
        GameMode::Skirmish,
        &save_info("slot", "Maps\\Alpine.map".into()),
        Some(0),
    )
    .expect("saved campaign must restore");
    assert_eq!(mode, GameMode::SinglePlayer);
}

#[test]
fn staged_restore_rejects_unavailable_map_before_snapshot_restore() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "staged_restore_rejects_unavailable_map_before_snapshot_restore",
        || {
            let temp = tempfile::tempdir().expect("temporary save directory");
            let mut saves = SaveFileManager::with_save_directory(temp.path());
            saves.init().expect("initialize temporary save directory");

            // This deliberately needs no retail assets: map identity is validated
            // before a staging world is started or any snapshot state is restored.
            let mut source = GameLogic::new();
            source.admit_object_ini_sources(std::iter::empty()).unwrap();
            source.start_new_game(GameMode::SinglePlayer).unwrap();
            let catalog = source.templates.clone();
            saves
                .save_game(
                    "missing_map",
                    &source,
                    &save_info("missing_map", "Not A Retail Map".to_string()),
                )
                .expect("write invalid-map save metadata");

            let err = match CnCGameEngine::stage_saved_world_for_restore(
                &mut saves,
                "missing_map",
                GameMode::Shell,
                std::sync::Arc::new(crate::game_logic::victory_conditions::MapVictoryRules::default()),
                RestoreTemplateCatalog {
                    templates: &catalog,
                    session_sell_percentage: 1.0,
                    max_beacons_per_player: 0,
                    static_lod_level: None,
                    dynamic_debris_skip_mask: 0,
                    ..RestoreTemplateCatalog::from_world(&source)
                },
                &source.weapon_definition_base,
                &source.projectile_definitions,
                &source.ocl_application_definitions(),
                source.ai_definitions.baseline(),
                source.production_energy_baseline(),
                source.combat_system.historic_damage_limit(),
                source.physics_rules_baseline(),
                source.effective_terrain_definitions(),
                source.current_armor_definitions(),
                source.session_view.camera.settings,
                source.session_view.camera.clip_policy,
                source.session_view.camera.shake_policy,
                source.session_view.camera.movement_policy,
                source.session_view.camera.input_policy,
                &source.world_services,
            ) {
                Ok(_) => panic!("missing saved map must reject before a false InGame restore"),
                Err(err) => err,
            };
            assert!(
                err.as_str().contains("is unavailable"),
                "unexpected error: {err}"
            );
        },
    );
}

#[cfg(feature = "game_client")]
#[test]
fn malformed_client_chunk_rejects_candidate_before_touching_live_client() {
    // Core compatibility script globals remain process-owned; each fixture
    // runs independently while the parent harness stays parallel.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "malformed_client_chunk_rejects_candidate_before_touching_live_client",
        || {
            let mut live =
                Box::new(game_client::core::game_client::GameClient::new().expect("client"));
            live.mark_initialized();
            live.set_frame(777);
            let logic = GameLogic::new();
            let catalog = logic.templates.clone();
            let mut malformed_drawable = game_client::drawable::drawable::BasicDrawableArchive::default();
            malformed_drawable.drawable_id = 91;
            malformed_drawable.object_id = 7;
            let invalid_chunk = game_client::core::game_client::GameClientArchive {
                frame: 0,
                next_drawable_id: 1,
                drawables: vec![game_client::core::game_client::GameClientDrawableArchive {
                    template_name: "MalformedFixture".into(),
                    object_id: 8,
                    drawable: malformed_drawable,
                }],
                briefing_history: Vec::new(),
                named_timer_flash: None,
            };
            let err = CnCGameEngine::stage_decoded_saved_world_for_restore(
                &crate::save_load::WorldSnapshot::default(),
                save_info("corrupt_client", "Not A Retail Map".to_string()),
                None,
                None,
                Some(invalid_chunk),
                None, // no paired TerrainVisual in this direct staging fixture
                None,
                "corrupt_client",
                GameMode::SinglePlayer,
                RestoreTemplateCatalog {
                    templates: &catalog,
                    session_sell_percentage: 1.0,
                    max_beacons_per_player: 0,
                    static_lod_level: None,
                    dynamic_debris_skip_mask: 0,
                    ..RestoreTemplateCatalog::from_world(&logic)
                },
                &logic.weapon_definition_base,
                &logic.projectile_definitions,
                &logic.ocl_application_definitions(),
                logic.ai_definitions.baseline(),
                logic.production_energy_baseline(),
                logic.combat_system.historic_damage_limit(),
                logic.physics_rules_baseline(),
                logic.effective_terrain_definitions(),
                logic.current_armor_definitions(),
                logic.session_view.camera.settings,
                logic.session_view.camera.clip_policy,
                logic.session_view.camera.shake_policy,
                logic.session_view.camera.movement_policy,
                logic.session_view.camera.input_policy,
                &logic.world_services,
                |_snapshot, _staged| panic!("invalid client chunk must fail before stage restore"),
            )
            .err()
            .expect("reject malformed client chunk");
            assert!(err.as_str().contains("invalid CHUNK_GameClient"), "{err}");
            assert_eq!(live.get_frame(), 777);
        },
    );
}

#[test]
fn staged_restore_requires_the_saved_retail_map_before_snapshot_restore() {
    // Core compatibility script globals remain process-owned; each fixture
    // runs independently while the parent harness stays parallel.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "staged_restore_requires_the_saved_retail_map_before_snapshot_restore",
        || {
            let map_name = retail_map_path_for_test();
            let temp = tempfile::tempdir().expect("temporary save directory");
            let mut saves = SaveFileManager::with_save_directory(temp.path());
            saves.init().expect("initialize temporary save directory");

            let mut source = GameLogic::new();
            admit_retail_boot(&mut source);
            let retail_upgrades = source.upgrade_definition_base.clone();
            const CATALOG_PROBE: &str = "Upgrade_HostRestoreCatalogProbe";
            crate::game_logic::host_upgrade_rules::register_test_upgrade(
                &mut source,
                CATALOG_PROBE,
                "PLAYER",
                321,
                7,
            );
            let mut ai_base = source.ai_definitions.baseline().clone();
            ai_base.resources_poor = 3217;
            source.set_ai_definition_base(ai_base);
            source.admit_production_energy_base(game_engine::common::ini::ini_game_data::ProductionEnergyRules::default().overlay_ini_text("GameData\nLowEnergyPenaltyModifier=1\nMinLowEnergyProductionSpeed=.5\nMaxLowEnergyProductionSpeed=.8\nEnd").unwrap());
            // The old70/71 rows were out-of-range lobby IDs. Use actual resolved
            // human0/ChinaAI1 while retaining Hard/activity/base/frame evidence.
            admit_skirmish_fixture(&mut source, &map_name, "Human", true);
            assert!(source.load_map(&map_name), "load source retail map");
            // Seed a save-time FOW state that differs from map-start reveals. The
            // staged candidate must carry these raw counters and the pending
            // expiry queue rather than retaining its map-load singleton state.
            // Bind source's services so the seed lands on the same bag the save
            // serializes (world_services.shroud()), independent of ambient head.
            let expected_shroud = source.with_own_services(|| {
                let shroud_manager = gamelogic::system::shroud_manager::get_shroud_manager();
                let mut shroud = shroud_manager.lock().expect("source shroud lock");
                shroud.do_shroud_reveal(&glam::Vec3::ZERO, 75.0, 1);
                shroud.queue_undo_shroud_reveal(&glam::Vec3::ZERO, 75.0, 1, 41, 321);
                shroud.snapshot_state()
            });
            // Initial config already admitted the actual China AI; mutate
            // that same owner rather than append a second out-of-range player.
            source.set_ai_active(1, false);
            source.relocate_host_ai_base(1, glam::Vec3::new(47.0, 0.0, -31.0));
            source.set_current_frame(321);
            let catalog = source.templates.clone();
            assert_eq!(source.host_ai_difficulty(1), Some(AIDifficulty::Hard));
            assert!(!source.is_host_ai_active(1));
            let client_drawables = crate::save_load::ClientDrawableWorldSnapshot {
                drawables: vec![crate::save_load::ClientDrawableStateSnapshot {
                    object_id: 71,
                    draw_module_index: 2,
                    source_template_name: "SavedDrawableSource".to_string(),
                    model_key: "SavedDrawableModel".to_string(),
                    selected_condition_state_index: 5,
                    last_seen_weapon_discharge_sequence: 19,
                    ..Default::default()
                }],
            };
            #[cfg(feature = "game_client")]
            let save_result = {
                let mut client =
                    game_client::core::game_client::GameClient::new().expect("source client");
                client.bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
                    &source.world_services,
                )));
                client.set_frame(41);
                let info = save_info("valid_map", map_name.clone());
                saves.save(
                    crate::save_load::SaveRequest::new("valid_map", &source, &info)
                        .with_client_drawables(client_drawables.clone())
                        .with_client(&mut client),
                )
            };
            #[cfg(not(feature = "game_client"))]
            let save_result = {
                let info = save_info("valid_map", map_name.clone());
                saves.save(
                    crate::save_load::SaveRequest::new("valid_map", &source, &info)
                        .with_client_drawables(client_drawables.clone()),
                )
            };
            save_result.expect("write valid staged restore save");

            // A host restore receives this application's loaded catalog, not
            // the source save's catalog. Same-name definitions make accidental
            // Core/peer selection visible without adding upgrade data to saves.
            let mut receiving_rules = GameLogic::new();
            receiving_rules.upgrade_definitions = retail_upgrades;
            crate::game_logic::host_upgrade_rules::register_test_upgrade(
                &mut receiving_rules,
                CATALOG_PROBE,
                "OBJECT",
                654,
                19,
            );

            // A client save carries CHUNK_ParticleSystem (GameState.cpp
            // snapshot blocks); the receiving particle manager is the detached
            // native presentation owner the application stages with.
            #[cfg(feature = "game_client")]
            let (_gpu, mut native_graphics, mut native_pipeline) = staged_native_fixture_gpu();
            let mut restored_native =
                super::super::super::map_native_admission::NativeMapCandidate::with_epoch(904);
            #[cfg(feature = "game_client")]
            let mut restored_retirement =
                game_client::core::game_client::NativeParticleRetirementService;
            #[cfg(feature = "game_client")]
            let mut restored_attempt = restored_native
                .attempt(
                    native_pipeline.borrow_native_draw_services(),
                    &mut native_graphics,
                    0,
                    super::super::super::native_view_effects::receiving_native_drawable_policy(),
                    &mut restored_retirement,
                    None,
                )
                .unwrap();
            #[cfg(feature = "game_client")]
            let restored_receiver =
                Some(&mut restored_attempt as &mut dyn crate::game_logic::NativeMapAdmission);
            #[cfg(not(feature = "game_client"))]
            let restored_receiver = None;
            let mut restored = CnCGameEngine::stage_saved_world_for_restore_with_native(
                &mut saves,
                "valid_map",
                GameMode::Shell,
                crate::save_load::CampaignMapContext::default().with_base_victory_rules(
                    std::sync::Arc::new(crate::game_logic::victory_conditions::MapVictoryRules::default()),
                ),
                RestoreTemplateCatalog {
                    templates: &catalog,
                    upgrade_definition_base: &receiving_rules.upgrade_definition_base,
                    session_sell_percentage: 1.0,
                    max_beacons_per_player: 0,
                    static_lod_level: None,
                    dynamic_debris_skip_mask: 0,
                    ..RestoreTemplateCatalog::from_world(&source)
                },
                &source.weapon_definition_base,
                &source.projectile_definitions,
                &source.ocl_application_definitions(),
                source.ai_definitions.baseline(),
                source.production_energy_baseline(),
                source.combat_system.historic_damage_limit(),
                source.physics_rules_baseline(),
                source.effective_terrain_definitions(),
                source.current_armor_definitions(),
                source.session_view.camera.settings,
                source.session_view.camera.clip_policy,
                source.session_view.camera.shake_policy,
                source.session_view.camera.movement_policy,
                source.session_view.camera.input_policy,
                &source.world_services,
                restored_receiver,
            )
            .expect("saved map should load before restore");
            #[cfg(feature = "game_client")]
            drop(restored_attempt);
            restored.native_map = restored_native;
            let restored_probe = restored
                .logic
                .upgrade_definitions
                .find_upgrade(CATALOG_PROBE)
                .expect("staged map retains the receiving application's upgrade");
            assert_eq!(restored_probe.get_cost(), 654);
            assert_eq!(restored_probe.get_build_time(), 19.0);
            assert_eq!(
                restored
                    .logic
                    .upgrade_definition_base
                    .find_upgrade(CATALOG_PROBE)
                    .unwrap()
                    .get_cost(),
                654
            );
            assert_eq!(
                source
                    .upgrade_definitions
                    .find_upgrade(CATALOG_PROBE)
                    .unwrap()
                    .get_cost(),
                321,
                "restore map overrides must not mutate the source session catalog"
            );
            let extracted_map = std::path::Path::new(&restored.info.map_name);
            let expected_leaf = map_name.rsplit(['/', '\\']).next().unwrap();
            assert_eq!(
                extracted_map.file_name().and_then(|name| name.to_str()),
                Some(expected_leaf),
                "C++ GameStateMap.cpp:248-251 extracts the embedded map under the leaf of the resolved map file, extension included; clearScratchPadMaps only reclaims *.map scratch leaves"
            );
            assert_eq!(extracted_map.parent(), Some(temp.path()));
            let (_, bytes) = source
                .with_own_services(|| crate::game_logic::script_loader::read_map_source(&map_name))
                .expect("read original map")
                .expect("retail source still mounted");
            assert!(std::fs::read(extracted_map).expect("read extracted map") == bytes);
            assert_eq!(
                restored.shroud, expected_shroud,
                "staged restore must carry exact saved FOW rather than map-start reveals"
            );
            assert_eq!(
                restored.client_drawables, client_drawables,
                "staged restore must carry the renderer companion to the commit boundary"
            );
            #[cfg(feature = "game_client")]
            crate::save_load::snapshot::validate_game_client_archive(
                restored
                    .game_client_archive
                    .as_ref()
                    .expect("staged client chunk"),
            )
            .expect("staged client chunk remains valid until commit");
            assert!(restored.logic.isInGame());

            assert_eq!(
                restored.logic.ai_definitions.baseline().resources_poor,
                3217
            );
            assert_eq!(
                format!("{:?}", restored.logic.ai_definitions.data()),
                format!("{:?}", source.ai_definitions.data()),
                "saved-map reconstruction uses the source engine baseline and original map/Solo overrides"
            );
            assert_eq!(
                restored.logic.get_current_map_name(),
                restored.info.map_name
            );
            assert_eq!(restored.logic.get_current_frame(), 321);
            assert_eq!(restored.logic.host_ai_player_count(), 1);
            assert_eq!(
                restored.logic.host_ai_difficulty(1),
                Some(AIDifficulty::Hard)
            );
            assert!(!restored.logic.is_host_ai_active(1));
            let restored_ai = restored
                .logic
                .snapshot_host_ai_players_for_save()
                .into_iter()
                .find(|ai| ai.player_id == 1)
                .expect("registered host AI must survive the on-disk restore");
            assert_eq!(
                restored_ai.base_center,
                Some(glam::Vec3::new(47.0, 0.0, -31.0))
            );
            #[cfg(feature = "game_client")]
            discard_staged_native_fixture(
                &mut restored.native_map,
                &mut native_graphics,
                &mut native_pipeline,
            );
        },
    );
}

#[test]
fn forced_post_restore_failure_restores_globals_and_tls_effect_queues() {
    // Core compatibility script globals remain process-owned; each fixture
    // runs independently while the parent harness stays parallel.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "forced_post_restore_failure_restores_globals_and_tls_effect_queues",
        || {
            let map_name = retail_map_path_for_test();

            let temp = tempfile::tempdir().expect("temporary save directory");
            let mut saves = SaveFileManager::with_save_directory(temp.path());
            saves.init().expect("initialize temporary save directory");

            let mut source = GameLogic::new();
            admit_retail_boot(&mut source);
            let mut ai_base = source.ai_definitions.baseline().clone();
            ai_base.resources_poor = 7654;
            source.set_ai_definition_base(ai_base);
            source.admit_production_energy_base(game_engine::common::ini::ini_game_data::ProductionEnergyRules::default().overlay_ini_text("GameData\nLowEnergyPenaltyModifier=1\nMinLowEnergyProductionSpeed=.5\nMaxLowEnergyProductionSpeed=.8\nEnd").unwrap());
            admit_skirmish_fixture(&mut source, &map_name, "Human", true);
            assert!(source.load_map(&map_name), "load source retail map");
            // Seed compatibility state independently of match setup. A failed
            // staged restore must leave that state intact; setting up the host's
            // opponents no longer initializes these separate AI representations.
            source.setup_skirmish_ai(0);
            let foreign_core = gamelogic::system::engine_stores::new_for_world();
            let (first_live_ai_group_id, second_live_ai_group_id) = {
                let ai_store = foreign_core.ai();
                let mut ai = ai_store.write().expect("lock live legacy AI");
                let first = ai.create_group();
                let first = first.read().expect("read first live AI group").get_id();
                let second = ai.create_group();
                let second = second.read().expect("read second live AI group").get_id();
                (first, second)
            };
            // C++ AIPlayer.cpp:81 reads its AI owner's teamSeconds at construction.
            // Admit this independent Core fixture under its own store, then restore
            // Main's service selection before testing the real rollback boundary.
            let live_integration_ai_player_count =
                gamelogic::system::engine_stores::with_active_stores(&foreign_core, || {
                    gamelogic::ai::integration::initialize_ai_integration()
                        .expect("initialize independent compatibility AI fixture");
                    gamelogic::ai::integration::with_ai_integration_mut(|manager| {
                        manager.ensure_ai_player(77, false);
                        manager.get_ai_player_count()
                    })
                    .expect("live AI integration manager initialized")
                });
            let catalog = source.templates.clone();
            saves
                .save_game(
                    "forced_stage_failure",
                    &source,
                    &save_info("forced_stage_failure", map_name.clone()),
                )
                .expect("write forced-failure staged restore save");
            let crate::save_load::DecodedGameSave {
                snapshot,
                save_info: info,
                saved_game_mode,
                ..
            } = saves
                .load_game_snapshot("forced_stage_failure")
                .expect("decode forced-failure staged restore save");

            // Capture every singleton family this transaction owns.  The candidate
            // map load is deliberately allowed to mutate them before the injected
            // error; equality below proves the active values were restored, not
            // merely cleared to defaults.
            let global_probe = |source: &GameLogic| {
                let terrain_owner_handle = gamelogic::terrain::get_terrain_logic();
                let terrain = terrain_owner_handle
                    .read()
                    .map(|terrain| terrain.get_source_filename().to_string())
                    .unwrap_or_default();
                let players = gamelogic::player::ThePlayerList()
                    .read()
                    .map(|players| (players.get_player_count(), players.get_local_player_index()))
                    .unwrap_or_default();
                let published_team_factory = gamelogic::team::get_team_factory();
                let teams = published_team_factory
                    .lock()
                    .map(|teams| {
                        (
                            teams.instances().snapshot().len(),
                            teams.get_next_team_id(),
                            teams.get_next_team_prototype_id(),
                        )
                    })
                    .unwrap_or_default();
                let sides = (
                    source.prepared_map_sides().get_num_sides(),
                    source.prepared_map_sides().get_num_teams(),
                );
                let shroud_manager = gamelogic::system::shroud_manager::get_shroud_manager();
                let shroud = shroud_manager
                    .lock()
                    .map(|shroud| shroud.snapshot_state())
                    .unwrap_or_default();
                let mut named = gamelogic::scripting::engine::get_named_object_tracker()
                    .get_all_named_objects()
                    .unwrap_or_default();
                named.sort();
                let mut areas = gamelogic::scripting::engine::get_area_tracker().all_area_aabbs();
                areas.sort_by(|left, right| left.0.cmp(&right.0));
                let script_engine_present = gamelogic::scripting::engine::get_script_engine()
                    .read()
                    .map(|engine| engine.is_some())
                    .unwrap_or(false);
                let ai_store = foreign_core.ai();
                let legacy_ai_groups = ai_store
                    .read()
                    .map(|ai| {
                        (
                            ai.get_group_by_id(first_live_ai_group_id).is_some(),
                            ai.get_group_by_id(second_live_ai_group_id).is_some(),
                        )
                    })
                    .unwrap_or_default();
                let integration_group_count =
                    gamelogic::ai::integration::with_ai_integration(|manager| {
                        manager.get_ai_player_count()
                    })
                    .unwrap_or_default();
                (
                    terrain,
                    players,
                    teams,
                    sides,
                    shroud,
                    named,
                    areas,
                    script_engine_present,
                    legacy_ai_groups,
                    integration_group_count,
                )
            };
            let before = global_probe(&source);

            let sentinel = crate::game_logic::ObjectId(0x00ff_ee11);
            let live_objects = |world: &GameLogic| {
                let mut values: Vec<_> = world
                    .host_objects()
                    .registered()
                    .map(|(id, object)| {
                        (
                            id.0,
                            object.template_name.clone(),
                            object.get_position().to_array(),
                            object.health.current.to_bits(),
                            object.owner_player_id,
                        )
                    })
                    .collect();
                values.sort_by_key(|value| value.0);
                values
            };
            let retained_objects = live_objects(&source);
            assert!(
                !retained_objects.is_empty(),
                "rollback fixture has actual live map Objects"
            );

            #[cfg(feature = "game_client")]
            let mut live_client = {
                let mut client = Box::new(
                    game_client::core::game_client::GameClient::new().expect("live client"),
                );
                client.mark_initialized();
                client.set_frame(777);
                client
            };
            #[cfg(feature = "game_client")]
            let staged_client_bytes = {
                let mut saved = game_client::core::game_client::GameClient::new()
                    .expect("saved client payload");
                saved.set_frame(42);
                Some(saved.capture_archive().expect("valid client archive"))
            };
            #[cfg(not(feature = "game_client"))]
            let staged_client_bytes: Option<game_client::core::game_client::GameClientArchive> = None;

            let retained_ai_definitions = source.ai_definitions.snapshot();
            source
                .movement_events
                .record(source.frame, sentinel, Some([4.0, 5.0, 6.0]));
            let _ = source.movement_events.drain_for_host_boundary();
            source.movement_events.record(source.frame, sentinel, None);
            let retained_moves = source.movement_events.snapshot_completed().to_vec();
            let retained_pending_moves = source.movement_events.snapshot_pending().to_vec();
            let retained_move_session = source.movement_events.session().clone();
            let err = match CnCGameEngine::stage_decoded_saved_world_for_restore(
                &snapshot,
                info,
                saved_game_mode,
                None,
                staged_client_bytes,
                None, // no paired TerrainVisual in this direct staging fixture
                None,
                "forced_stage_failure",
                GameMode::Skirmish,
                RestoreTemplateCatalog {
                    templates: &catalog,
                    session_sell_percentage: 1.0,
                    max_beacons_per_player: 0,
                    static_lod_level: None,
                    dynamic_debris_skip_mask: 0,
                    ..RestoreTemplateCatalog::from_world(&source)
                },
                &source.weapon_definition_base,
                &source.projectile_definitions,
                &source.ocl_application_definitions(),
                source.ai_definitions.baseline(),
                source.production_energy_baseline(),
                source.combat_system.historic_damage_limit(),
                source.physics_rules_baseline(),
                source.effective_terrain_definitions(),
                source.current_armor_definitions(),
                source.session_view.camera.settings,
                source.session_view.camera.clip_policy,
                source.session_view.camera.shake_policy,
                source.session_view.camera.movement_policy,
                source.session_view.camera.input_policy,
                &source.world_services,
                |snapshot, staged| {
                    assert!(staged.isInGame(), "failure is injected after map load");
                    assert_eq!(staged.ai_definitions.baseline().resources_poor, 7654);
                    assert_eq!(staged.production_energy_rules().min_speed, 0.5);
                    assert!(crate::cnc_game_engine::runtime_world_stage::world_runtime_staging_active_in(&staged.world_services));
                    assert!(!crate::cnc_game_engine::runtime_world_stage::world_runtime_staging_active_in(&source.world_services));
                    assert!(
                        staged.host_objects().registered_is_empty(),
                        "map foundation Objects retire before saved Object admission"
                    );
                    assert!(
                        staged.pending_object_removal_snapshot().is_empty(),
                        "foundation retirement completes before the real snapshot restore"
                    );
                    assert!(staged.object_retirement_error().is_none());
                    // Use the real production decoder/builder before injecting
                    // failure; this test previously never restored its snapshot.
                    crate::save_load::SnapshotBuilder::new()
                        .restore_from_snapshot(snapshot, staged)
                        .map_err(|error| error.to_string())?;
                    let candidate = crate::game_logic::ObjectId(retained_objects[0].0);
                    let restored = staged
                        .host_object(candidate)
                        .expect("saved Object ID was admitted by the actual snapshot builder");
                    assert_eq!(restored.get_position().to_array(), retained_objects[0].2);
                    assert_eq!(restored.health.current.to_bits(), retained_objects[0].3);
                    assert!(
                        !Arc::ptr_eq(
                            &restored.visual_draw_identity_token,
                            &source
                                .host_object(candidate)
                                .unwrap()
                                .visual_draw_identity_token
                        ),
                        "restored same-ID Object has a distinct receiving lifetime"
                    );
                    staged
                        .set_fixture_object_position(candidate, glam::Vec3::new(91.0, 92.0, 93.0));
                    assert_eq!(
                        staged.host_object(candidate).unwrap().get_position(),
                        glam::Vec3::new(91.0, 92.0, 93.0)
                    );
                    // Deliberately collide with the live world's numeric ID.
                    assert_ne!(staged.movement_events.session(), &retained_move_session);
                    staged
                        .movement_events
                        .record(staged.frame, sentinel, Some([99.0, 98.0, 97.0]));
                    let _ = staged.movement_events.drain_for_host_boundary();
                    Err("forced failure after staged snapshot restore".to_string())
                },
            ) {
                Ok(_) => {
                    panic!("injected post-restore failure must reject the candidate world")
                }
                Err(err) => err,
            };
            assert!(
                err.as_str().contains("forced failure after staged snapshot restore"),
                "{err}"
            );
            assert!(
                err.retained_logic.is_none(),
                "healthy rollback fully retires the genuinely restored candidate roster"
            );
            assert_eq!(source.movement_events.session(), &retained_move_session);
            assert_eq!(
                source.movement_events.snapshot_pending(),
                retained_pending_moves
            );
            assert_eq!(
                source.movement_events.snapshot_completed(),
                retained_moves,
                "rejected candidate must leave the producing world's completed movements intact"
            );
            assert!(
                Arc::ptr_eq(&retained_ai_definitions, &source.ai_definitions.snapshot()),
                "failed candidate must leave live AI definitions unchanged"
            );

            #[cfg(feature = "game_client")]
            assert_eq!(
                live_client.get_frame(),
                777,
                "failed staging must not deserialize CHUNK_GameClient into the live client"
            );

            assert_eq!(
                global_probe(&source),
                before,
                "rollback must restore live globals"
            );
            let resumed_ai_group_id = {
                let ai_store = foreign_core.ai();
                let mut ai = ai_store.write().expect("lock restored legacy AI");
                let resumed = ai.create_group();
                let resumed_id = resumed
                    .read()
                    .expect("read post-rollback legacy AI group")
                    .get_id();
                resumed_id
            };
            assert_eq!(
                resumed_ai_group_id,
                second_live_ai_group_id.wrapping_add(1),
                "rollback must preserve the legacy AI group-ID allocator"
            );
            assert_eq!(
                gamelogic::system::engine_stores::with_active_stores(&foreign_core, || {
                    gamelogic::ai::integration::with_ai_integration(|manager| {
                        manager.get_ai_player_count()
                    })
                }),
                Some(live_integration_ai_player_count),
                "rollback must preserve the live AI integration manager"
            );
            assert_eq!(
                live_objects(&source),
                retained_objects,
                "candidate Object mutation and destruction cannot alter the live receiving owner"
            );
        },
    );
}
