use super::*;

/// GameLogic::loadMapINI uses pristineMapName for companions, while the
/// extracted GameStateMap remains the authoritative saved geometry.
#[test]
fn embedded_saved_map_restores_original_ai_companions_without_replacing_geometry() {
    // Core compatibility script globals remain process-owned; each fixture
    // runs independently while the parent harness stays parallel.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "embedded_saved_map_restores_original_ai_companions_without_replacing_geometry",
        || {
            fn map_bytes(ambient: [f32; 3]) -> Vec<u8> {
                let mut out = game_engine::common::system::DataChunkOutput::new();
                out.open_data_chunk("GlobalLighting", 1);
                out.write_int(2); // Afternoon
                for _ in 0..4 {
                    for _ in 0..2 {
                        for value in ambient {
                            out.write_real(value);
                        }
                        for value in [0.8, 0.8, 0.8, 0.0, 0.0, -1.0] {
                            out.write_real(value);
                        }
                    }
                }
                out.close_data_chunk();
                out.into_ckmp_bytes()
            }
            struct CreatedDirectories(Vec<std::path::PathBuf>);
            impl Drop for CreatedDirectories {
                fn drop(&mut self) {
                    for directory in &self.0 {
                        // Only remove directories this fixture created, and only
                        // if empty; concurrent/user content is never removed.
                        let _ = std::fs::remove_dir(directory);
                    }
                }
            }
            for bare_lookup in [false, true] {
                let temp = tempfile::tempdir().unwrap();
                let retail_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../../windows_game/extracted_big_files/MapsZH/Maps");
                let mut created = Vec::new();
                if bare_lookup {
                    let mut path = retail_root.as_path();
                    while !path.exists() {
                        created.push(path.to_path_buf());
                        path = path.parent().unwrap();
                    }
                    std::fs::create_dir_all(&retail_root).unwrap();
                }
                let _created_directories = CreatedDirectories(created);
                let retail_dir = bare_lookup.then(|| {
                    tempfile::Builder::new()
                        .prefix("Hq2umeiBare")
                        .tempdir_in(&retail_root)
                        .unwrap()
                });
                let original_dir = retail_dir.as_ref().map_or_else(
                    || temp.path().join("authored"),
                    |dir| dir.path().to_path_buf(),
                );
                std::fs::create_dir_all(&original_dir).unwrap();
                let bare_name = original_dir.file_name().unwrap().to_str().unwrap();
                let original_map = original_dir.join(if bare_lookup {
                    format!("{bare_name}.map")
                } else {
                    "OwnedSavedMap.map".to_string()
                });
                let saved_geometry = map_bytes([0.1, 0.2, 0.3]);
                std::fs::write(&original_map, &saved_geometry).unwrap();
                std::fs::write(
                    original_dir.join("Map.ini"),
                    "AIData\n WallHeight = 31\n GuardEnemyScanRate = 1500\n End\nGameData\n MinLowEnergyProductionSpeed=.7\n MaxLineBuildObjects=7\n End\n",
                )
                .unwrap();
                std::fs::write(
                    original_dir.join("Solo.ini"),
                    "AIData\n GuardEnemyScanRate = 2500\n AttackUsesLineOfSight = No\n End\nGameData\n MaxLowEnergyProductionSpeed=.75\n MaxLineBuildObjects=3\n End\n",
                )
                .unwrap();
                let resolved_source = original_map.to_str().unwrap().to_string();
                let map_name = if bare_lookup {
                    bare_name.to_string()
                } else {
                    resolved_source.clone()
                };
                let resolved_source = crate::game_logic::script_loader::find_map_file(&map_name)
                    .expect("qualified and bare fixture must resolve actual authored map")
                    .to_string_lossy()
                    .into_owned();
                assert_eq!(
                    std::path::Path::new(&resolved_source)
                        .canonicalize()
                        .unwrap(),
                    original_map.canonicalize().unwrap()
                );
                let mut source = GameLogic::new();
                admit_retail_boot(&mut source);
                let application_assets = (!bare_lookup).then(|| {
                    Arc::new(std::sync::Mutex::new(crate::assets::AssetManager::new().unwrap()))
                });
                if let Some(assets) = &application_assets {
                    source.bind_application_assets(Arc::clone(assets));
                }

                let mut base = source.ai_definitions.baseline().clone();
                base.resources_poor = 4321;
                base.guard_enemy_scan_rate = 15;
                base.wall_height = 21.0;
                source.set_ai_definition_base(base);
                source.admit_production_energy_base(game_engine::common::ini::ini_game_data::ProductionEnergyRules::default().overlay_ini_text("GameData\nLowEnergyPenaltyModifier=1\nMinLowEnergyProductionSpeed=.5\nMaxLowEnergyProductionSpeed=.8\nMaxLineBuildObjects=50\nEnd").unwrap());
                admit_skirmish_fixture(&mut source, &map_name, "MovementSavedOwner", false);
                assert!(source.load_map(&map_name));
                assert_eq!(
                    source.get_current_map_name(),
                    map_name,
                    "resolved companion identity must not replace the logical map name"
                );
                assert_eq!(source.host_guard_enemy_scan_rate(), 75);
                assert_eq!(source.ai_definitions.data().wall_height, 31.0);
                assert!(!source.ai_definitions.data().attack_uses_line_of_sight);
                assert_eq!(
                    source.last_parsed_map_settings().unwrap().ambient_color,
                    Some([0.1, 0.2, 0.3])
                );
                let source_definitions = source.ai_definitions.snapshot();
                // The mover is an Object of the admitted retail boot content
                // (GameEngine.cpp:428-458), not a template inserted after it.
                let mover_id = source
                    .create_object("AmericaInfantryRanger", Team::USA, glam::Vec3::ZERO)
                    .expect("retail Ranger in the admitted boot content");
                let saved_destination = glam::Vec3::new(23.0, 0.0, 24.0);
                let frame = source.frame;
                let (object, mut writer) = source
                    .host_object_and_movement_events_mut(mover_id)
                    .unwrap();
                object.set_destination(
                    saved_destination,
                    frame,
                    &mut writer,
                    &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                );
                let _ = source.movement_events.drain_for_host_boundary();
                let source_movement_session = source.movement_events.session().clone();
                let source_movement_receipts = source.movement_events.snapshot_completed().to_vec();
                let catalog = source.templates.clone();
                let mut saves = SaveFileManager::with_save_directory(temp.path().join("save"));
                saves.init().unwrap();
                saves
                    .save_game(
                        "owned_companions",
                        &source,
                        &save_info("owned_companions", map_name.clone()),
                    )
                    .unwrap();
                // Original map geometry now differs. Its companions intentionally remain.
                let changed_geometry = map_bytes([0.7, 0.8, 0.9]);
                std::fs::write(&original_map, &changed_geometry).unwrap();
                std::fs::remove_file(&original_map).unwrap();
                assert!(
                    !original_map.exists(),
                    "embedded restore must not require original geometry"
                );
                let foreign = gamelogic::system::engine_stores::new_for_world();
                {
                    let mut data = foreign.ai_data().write().unwrap();
                    data.ensure_base();
                    data.get_active_mut().unwrap().wall_height = 999.0;
                    data.get_active_mut().unwrap().guard_enemy_scan_rate = 777;
                }
                gamelogic::system::engine_stores::with_active_stores(&foreign, || {
                    let crate::save_load::DecodedGameSave {
                        snapshot,
                        save_info: info,
                        saved_game_mode,
                        ..
                    } = saves.load_game_snapshot("owned_companions").unwrap();
                    let extracted = std::path::Path::new(&info.map_name);
                    assert_ne!(extracted, original_map);
                    assert_eq!(std::fs::read(extracted).unwrap(), saved_geometry);
                    assert_ne!(std::fs::read(extracted).unwrap(), changed_geometry);
                    let pristine = info
                        .pristine_map_name
                        .as_deref()
                        .expect("native pristine identity");
                    assert_eq!(pristine, resolved_source);
                    assert_eq!(
                        source.map_definition_source.as_deref(),
                        Some(resolved_source.as_str())
                    );
                    let mut staged = CnCGameEngine::stage_decoded_saved_world_for_restore(
                        &snapshot,
                        info,
                        saved_game_mode,
                        None,
                        None,
                        None, // no paired TerrainVisual in this direct staging fixture
                        None,
                        "owned_companions",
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
                        |snapshot, candidate| {
                            saves
                                .restore_game_snapshot(snapshot, candidate)
                                .map_err(|err| err.to_string())
                        },
                    )
                    .unwrap();
                    if let Some(assets) = &application_assets {
                        let restored_assets = staged.logic.application_assets().unwrap();
                        assert!(Arc::ptr_eq(&restored_assets, assets));
                    }
                    assert_eq!(
                        staged
                            .logic
                            .last_parsed_map_settings()
                            .unwrap()
                            .ambient_color,
                        Some([0.1, 0.2, 0.3]),
                        "decode saved geometry, never reread changed original geometry"
                    );
                    assert_eq!(
                        format!("{:?}", staged.logic.ai_definitions.data()),
                        format!("{:?}", source_definitions),
                        "rebuild original engine + Map.ini + Solo.ini definitions"
                    );
                    assert_eq!(staged.logic.ai_definitions.baseline().resources_poor, 4321);
                    assert_eq!(staged.logic.production_energy_baseline().min_speed, 0.5);
                    assert_eq!(staged.logic.production_energy_rules().min_speed, 0.7);
                    assert_eq!(staged.logic.production_energy_rules().max_speed, 0.75);
                    assert_eq!(
                        staged
                            .logic
                            .production_energy_baseline()
                            .max_line_build_objects,
                        50
                    );
                    assert_eq!(
                        staged.logic.line_build_object_limit(),
                        3,
                        "saved-map candidate applies Map.ini then Solo.ini over its admitted baseline"
                    );
                    assert_eq!(
                        staged
                            .logic
                            .host_object(mover_id)
                            .unwrap()
                            .movement
                            .target_position,
                        Some(saved_destination),
                        "saved movement state survives without replaying transient movement observations"
                    );
                    assert_ne!(
                        staged.logic.movement_events.session(),
                        &source_movement_session
                    );
                    assert!(staged.logic.movement_events.snapshot_pending().is_empty());
                    assert!(staged.logic.movement_events.snapshot_completed().is_empty());
                    assert_eq!(
                        source.movement_events.snapshot_completed(),
                        source_movement_receipts
                    );
                    let restored_movement_session = staged.logic.movement_events.session().clone();
                    let frame = staged.logic.frame;
                    let (object, mut writer) = staged
                        .logic
                        .host_object_and_movement_events_mut(mover_id)
                        .unwrap();
                    object.set_destination(
                        glam::Vec3::new(43.0, 0.0, 44.0),
                        frame,
                        &mut writer,
                        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                    );
                    let _ = staged.logic.movement_events.drain_for_host_boundary();
                    assert_eq!(staged.logic.movement_events.snapshot_completed().len(), 1);
                    assert_eq!(
                        staged.logic.movement_events.snapshot_completed()[0].session,
                        restored_movement_session
                    );
                    assert_eq!(
                        source.movement_events.snapshot_completed(),
                        source_movement_receipts,
                        "the same-ID restored world's first command cannot consume source output"
                    );
                    assert_eq!(
                        foreign
                            .ai_data()
                            .read()
                            .unwrap()
                            .get_active()
                            .unwrap()
                            .wall_height,
                        999.0
                    );
                    assert!(Arc::ptr_eq(
                        &source_definitions,
                        &source.ai_definitions.snapshot()
                    ));
                    // Re-save the extracted map, retaining its original companion identity.
                    saves
                        .save_game(
                            "owned_resave",
                            &staged.logic,
                            &save_info("owned_resave", staged.info.map_name.clone()),
                        )
                        .unwrap();
                    let crate::save_load::DecodedGameSave {
                        save_info: resaved_info,
                        ..
                    } = saves.load_game_snapshot("owned_resave").unwrap();
                    assert_eq!(
                        resaved_info.pristine_map_name,
                        staged.info.pristine_map_name
                    );
                    let mut ordinary = staged.logic;
                    ordinary.reset();
                    assert!(ordinary.map_definition_source.is_none());
                    std::fs::write(&original_map, &changed_geometry).unwrap();
                    assert!(ordinary.load_map(&map_name));
                    assert_eq!(
                        ordinary.map_definition_source.as_deref(),
                        Some(resolved_source.as_str())
                    );
                    assert_eq!(
                        ordinary.last_parsed_map_settings().unwrap().ambient_color,
                        Some([0.7, 0.8, 0.9])
                    );
                });
            }
        },
    );
}

/// C++ keeps RandomValue process-static and no load path reseeds it
/// (GameState.cpp:628-741): the post-load stream continues from wherever
/// the save left it.  This is the run-to-N / save / continue / load /
/// continue comparison in miniature: branch A keeps ticking the live
/// match past the save, branch B stages the save and applies the
/// commit-time reseed, and both must draw the identical sequence.
#[test]
fn staged_restore_continues_logic_rng_stream_from_save_point() {
    // Core compatibility script globals remain process-owned; each fixture
    // runs independently while the parent harness stays parallel.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "staged_restore_continues_logic_rng_stream_from_save_point",
        || {
            // A small authored map keeps this RNG continuation test independent
            // of retail map size while still exercising map load and staged
            // reconstruction through the ordinary save path.
            let map_directory = tempfile::tempdir().unwrap();
            let map_path = map_directory.path().join("RngContinuation.map");
            let mut map = game_engine::common::system::DataChunkOutput::new();
            map.open_data_chunk("HeightMapData", 3);
            for value in [8, 8, 0, 64] {
                map.write_int(value);
            }
            for _ in 0..64 {
                map.write_byte(40);
            }
            map.close_data_chunk();
            map.open_data_chunk("GlobalLighting", 1);
            map.write_int(2);
            for _ in 0..4 {
                for _ in 0..2 {
                    for value in [0.1, 0.2, 0.3, 0.8, 0.8, 0.8, 0.0, 0.0, -1.0] {
                        map.write_real(value);
                    }
                }
            }
            map.close_data_chunk();
            std::fs::write(&map_path, map.into_ckmp_bytes()).unwrap();
            let map_name = map_path.to_str().unwrap().to_string();
            const FRAME_TIMESTEP: f32 = 1.0 / 30.0;

            let temp = tempfile::tempdir().expect("temporary save directory");
            let mut saves = SaveFileManager::with_save_directory(temp.path());
            saves.init().expect("initialize temporary save directory");

            let mut source = GameLogic::new();
            // Keep the participant definitions with this session, as real
            // startup does. Otherwise admission and staged rebinding both scan
            // the entire installation for a global PlayerTemplate.ini.
            let mut player_templates =
                game_engine::common::rts::player_template::PlayerTemplateStore::new_owned();
            player_templates
                .apply_source(
                    "PlayerTemplate FactionAmerica\n Side = America\n BaseSide = America\n StartingBuilding = AmericaCommandCenter\nEnd\n\
                     PlayerTemplate FactionGLA\n Side = GLA\n BaseSide = GLA\n StartingBuilding = GLACommandCenter\nEnd\n\
                     PlayerTemplate FactionObserver\n IsObserver = Yes\n Side = Observer\n BaseSide = Observer\nEnd\n\
                     PlayerTemplate FactionCivilian\n Side = Civilian\n BaseSide = Civilian\nEnd\n",
                    game_engine::common::ini::INILoadType::Overwrite,
                )
                .unwrap();
            let america_index = i32::try_from(
                player_templates.find_template_index("FactionAmerica").unwrap(),
            )
            .unwrap();
            source.admit_player_template_definitions(player_templates).unwrap();
            source
                .admit_receiving_module_content(
                    crate::assets::ReceivingObjectContent::from_sources([(
                        "rng-continuation-objects.ini".to_owned(),
                        r#"
Object AmericaVehicleDozer
 KindOf = VEHICLE DOZER SELECTABLE
 Body = ActiveBody BodyTag
  MaxHealth = 100
  InitialHealth = 100
 End
End
Object AmericaCommandCenter
 KindOf = STRUCTURE COMMANDCENTER IMMOBILE SELECTABLE
 Body = ActiveBody BodyTag
  MaxHealth = 100
  InitialHealth = 100
 End
End
Object RngStealthActor
 KindOf = INFANTRY SELECTABLE
 Body = ActiveBody BodyTag
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = StealthUpdate StealthTag
  InnateStealth = Yes
 End
End
"#
                        .to_owned(),
                    )])
                    .unwrap(),
                )
                .unwrap();
            let rules = source
                .session_view
                .camera
                .movement_policy
                .current()
                .overlay_ini_text("GameData\n PartitionCellSize = 40\nEnd\n")
                .unwrap();
            source.admit_camera_application_movement(rules);
            let config = crate::skirmish_config::SkirmishMatchConfig {
                source_game_info: None,
                recorded_palette: None,
                map: map_name.clone(),
                random_seed: 0,
                old_factions_only: false,
                rules: crate::skirmish_config::GameRulesSnapshot {
                    starting_cash: 10_000,
                    game_speed: 1.0,
                    limit_superweapons: false,
                    allow_tech_buildings: true,
                    crates_enabled: true,
                    fog_of_war: true,
                    extras: Default::default(),
                },
                slots: vec![crate::skirmish_config::SkirmishSlotConfig {
                    slot_index: 0,
                    is_human: true,
                    is_active: true,
                    player_template: crate::skirmish_config::SkirmishPlayerTemplateSelection::Exact {
                        template_name: "FactionAmerica".into(),
                        template_index: america_index,
                    },
                    faction: "USA".into(),
                    color_rgb: (0, 0, 200),
                    team: 0,
                    start_position: 0,
                    player_name: "Human".into(),
                    ai_difficulty: None,
                }],
            };
            crate::skirmish_config::apply_skirmish_config(&mut source, &config)
                .expect("admit owned authored Skirmish participants");
            assert!(source.load_map(&map_name), "load authored map");
            let stealth_id = source
                .create_object("RngStealthActor", Team::USA, glam::Vec3::ZERO)
                .expect("admit authored stealth actor");
            // Admit the source seed explicitly, then advance its owned continuation.
            source.set_logic_random_seed(0x1BAD_B002);
            for _ in 0..8 {
                source.tick_logic_frame(FRAME_TIMESTEP, None, None);
            }
            // Deterministic draws through the driving instance — exactly what a
            // tick's published-owner scope does — so the save-point words
            // provably sit past a fresh re-derivation of the base seed.
            let draw_through_instance = |logic: &mut GameLogic, draws: usize| -> Vec<i32> {
                game_engine::common::random_value::with_session_random(&logic.logic_random, || {
                    (0..draws)
                        .map(|_| {
                            game_engine::common::random_value::get_game_logic_random_value(
                                0, 1_000_000,
                            )
                        })
                        .collect()
                })
            };
            let _ = draw_through_instance(&mut source, 16);
            let saved_words = source.logic_random.seed_words();
            let mut fresh_derivation = game_engine::common::random_value::RandomState::default();
            fresh_derivation.seed_random(0x1BAD_B002);
            assert_ne!(
                saved_words,
                fresh_derivation.seed_words(),
                "pre-save draws must move the instance stream off the fresh derivation"
            );

            let catalog = source.templates.clone();
            saves
                .save_game(
                    "rng_continue",
                    &source,
                    &save_info("rng_continue", map_name.clone()),
                )
                .expect("write RNG continuation save");
            // Cosmetic streams are not in C++ saves. Loading after further
            // play starts from the receiving session, not the save point.
            source.seed_fx_random(0x65a1_2345);
            source.session_view.client_random.next_real(0.0, 1.0);
            source.session_view.audio_random.next_real(0.0, 1.0);
            let client_before_load = source.session_view.client_random.clone();
            let audio_before_load = source.session_view.audio_random.clone();

            // Branch A: the live match continues from the save point.
            let branch_a_draws = draw_through_instance(&mut source, 6);
            let branch_a_words = source.logic_random.seed_words();

            // Branch B: restore the detached candidate's selected seed and exact
            // continuation, then preserve it across presentation commit work.
            let mut staged = CnCGameEngine::stage_saved_world_for_restore(
                &mut saves,
                "rng_continue",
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
            )
            .expect("stage RNG continuation save");
            assert_eq!(
                staged.logic.host_object(stealth_id).unwrap().stealth_update.pulse_phase,
                source.host_object(stealth_id).unwrap().stealth_update.pulse_phase,
                "actual staged restoration overlays the constructor draw with saved phase"
            );
            fn is_continuation(
                mut start: game_engine::common::random_value::RandomState,
                end: [u32; 6],
            ) -> bool {
                for _ in 0..100_000 {
                    if start.seed_words() == end {
                        return true;
                    }
                    start.next_real(0.0, 1.0);
                }
                false
            }
            assert!(is_continuation(
                client_before_load.clone(),
                staged.logic.session_view.client_random.seed_words(),
            ));
            assert!(is_continuation(
                audio_before_load.clone(),
                staged.logic.session_view.audio_random.seed_words(),
            ));
            assert_eq!(source.session_view.client_random.seed_words(), client_before_load.seed_words());
            assert_eq!(source.session_view.audio_random.seed_words(), audio_before_load.seed_words());
            assert_eq!(
                staged.logic_rng_seed_words, saved_words,
                "the snapshot must carry the save-point driving-instance words"
            );
            CnCGameEngine::host_restore_staged_logic_rng(
                &mut staged.logic,
                staged.logic_rng_seed_words,
            );
            assert_eq!(
                staged.logic.logic_random.seed_words(),
                saved_words,
                "commit must reseed the staged instance from the saved words"
            );
            assert_eq!(
                staged.logic.logic_base_seed, 0x1BAD_B002,
                "commit must retain the saved selected seed"
            );
            let branch_b_draws = draw_through_instance(&mut staged.logic, 6);
            assert_eq!(
                branch_b_draws, branch_a_draws,
                "first post-load draws must continue the save-point stream"
            );
            assert_eq!(
                staged.logic.logic_random.seed_words(),
                branch_a_words,
                "post-load stream state must match the unreloaded branch"
            );
        },
    );
}

/// C++ `GameStateMap::xfer` moves the exact object-ID counter early in
/// the load (GameStateMap.cpp:372-383), but `GameLogic::loadPostProcess`
/// then rewinds it to the maximum still-live Object plus one
/// (GameLogic.cpp:5001-5011). The ID of an object destroyed before the
/// save is therefore recycled by post-load creation. No retail map needed:
/// the allocator contract lives in the snapshot round trip.
#[test]
fn restored_object_allocator_rewinds_and_reuses_a_dead_object_id() {
    // Core compatibility script globals remain process-owned; each fixture
    // runs independently while the parent harness stays parallel.
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "restored_object_allocator_rewinds_and_reuses_a_dead_object_id",
        || {
            let mut source = GameLogic::new();
            let mut ranger = crate::game_logic::ThingTemplate::new("USARanger");
            ranger
                .add_kind_of(crate::game_logic::KindOf::Infantry)
                .add_kind_of(crate::game_logic::KindOf::Selectable);
            source.templates.insert("USARanger".to_string(), ranger);
            source.add_player(Player::new(0, Team::USA, "USA", true));

            let mut live_ids = Vec::new();
            for index in 0..6 {
                live_ids.push(
                    source
                        .create_object(
                            "USARanger",
                            Team::USA,
                            glam::Vec3::new(10.0 + index as f32, 0.0, 8.0),
                        )
                        .expect("create ranger"),
                );
            }
            let dead_id = *live_ids.last().expect("allocated ids");
            source.destroy_object(dead_id).unwrap();
            // Drain the destruction list so the dead object is gone from the
            // saved world (C++ processes destruction during the logic update).
            for _ in 0..16 {
                source.tick_logic_frame(1.0 / 30.0, None, None);
                if source.host_object(dead_id).is_none() {
                    break;
                }
            }
            assert!(
                source.host_object(dead_id).is_none(),
                "dead object must leave the world before the save"
            );

            let builder = crate::save_load::SnapshotBuilder::new();
            let snapshot = builder
                .create_world_snapshot(&source)
                .expect("snapshot with id gap");
            assert!(
                snapshot.next_object_id > dead_id.0,
                "snapshot must carry the exact allocator counter past the dead id"
            );
            let saved_next = snapshot.next_object_id;
            assert!(!snapshot.objects.contains_key(&dead_id));

            let restore_and_create = |snapshot: &crate::save_load::WorldSnapshot| -> u32 {
                let mut restored = GameLogic::new();
                restored.templates = source.templates.clone();
                // This allocator fixture has no map loader: admit the same
                // receiving player/default-team definition as its source.
                // Strict saved roster validation must remain enabled.
                restored.add_player(Player::new(0, Team::USA, "USA", true));
                builder
                    .restore_from_snapshot(snapshot, &mut restored)
                    .expect("restore");
                restored
                    .create_object("USARanger", Team::USA, glam::Vec3::new(60.0, 0.0, 8.0))
                    .expect("post-load creation must allocate")
                    .0
            };

            assert_eq!(
                restore_and_create(&snapshot),
                dead_id.0,
                "post-load creation must reuse the highest dead object's rewound id"
            );
            assert!(
                dead_id.0 < saved_next,
                "the regression fixture must prove the counter moved backward"
            );
        },
    );
}

#[test]
fn saved_zero_rng_words_survive_restore_and_staged_commit() {
    let mut source = GameLogic::new();
    let seed = 0x1BAD_B002;
    source.set_logic_random_seed(seed);
    source.logic_random.set_seed_words([0; 6]);
    let builder = crate::save_load::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let snapshot = crate::save_load::WorldSnapshot::from_bytes(&bytes).unwrap();
    assert_eq!(snapshot.logic_rng_seed_words, [0; 6]);

    let mut receiving = GameLogic::new();
    builder.restore_from_snapshot(&snapshot, &mut receiving).unwrap();
    assert_eq!(receiving.logic_base_seed, seed);
    assert_eq!(receiving.logic_random.seed_words(), [0; 6]);
    // Commit work may draw in the staged world before installing the saved stream.
    receiving.logic_random.next_u32();
    CnCGameEngine::host_restore_staged_logic_rng(&mut receiving, snapshot.logic_rng_seed_words);
    assert_eq!(receiving.logic_base_seed, seed);
    assert_eq!(receiving.logic_random.seed_words(), [0; 6]);
    assert_eq!(receiving.logic_random.next_u32(), source.logic_random.next_u32());
}
