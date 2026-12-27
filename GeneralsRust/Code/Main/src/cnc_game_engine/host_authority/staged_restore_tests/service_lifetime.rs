use super::*;

/// Main map/save boundaries must not borrow or replace an unrelated Core
/// AI runtime. This executes a real CKMP load and native save continuation.
#[test]
fn main_services_start_and_stage_leave_foreign_core_ai_installed() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "main_services_start_and_stage_leave_foreign_core_ai_installed",
        || {
            let _ =
                env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
                    .is_test(true)
                    .try_init();
            #[cfg(feature = "game_client")]
            let (_gpu, mut native_graphics, mut native_pipeline) = staged_native_fixture_gpu();
            let temp = tempfile::tempdir().unwrap();
            let map_path = temp.path().join("OwnedServices.map");
            let mut map = game_engine::common::system::DataChunkOutput::new();
            // Real authored receiving geometry starts at raw40; saved logical
            // continuation below changes one sample to7 before encoding.
            map.open_data_chunk("HeightMapData", 3);
            for value in [8, 8, 0, 64] {
                map.write_int(value);
            }
            for _ in 0..64 {
                map.write_byte(40);
            }
            map.close_data_chunk();
            map.open_data_chunk("ObjectsList", 3);
            map.open_data_chunk("Object", 3);
            for value in [0.0, 0.0, 0.0, 0.0] {
                map.write_real(value);
            }
            map.write_int(0);
            map.write_ascii_string("Waypoint");
            let mut properties = game_engine::common::dict::Dict::new();
            properties.set_int(
                game_engine::common::name_key_generator::NameKeyGenerator::name_to_key(
                    "waypointID",
                ),
                7,
            );
            properties.set_ascii_string(
                game_engine::common::name_key_generator::NameKeyGenerator::name_to_key(
                    "waypointName",
                ),
                "WaveGuide1",
            );
            map.write_dict(&properties);
            map.close_data_chunk();
            // C++ placeNetworkBuildingsForPlayer only births starters at an
            // authored Player_N_Start waypoint; the saved roster this fixture
            // stages must come from that exact spawn, not a fallback position.
            map.open_data_chunk("Object", 3);
            for value in [40.0, 40.0, 0.0, 0.0] {
                map.write_real(value);
            }
            map.write_int(0);
            map.write_ascii_string("Waypoint");
            let mut start_properties = game_engine::common::dict::Dict::new();
            start_properties.set_int(
                game_engine::common::name_key_generator::NameKeyGenerator::name_to_key(
                    "waypointID",
                ),
                1,
            );
            start_properties.set_ascii_string(
                game_engine::common::name_key_generator::NameKeyGenerator::name_to_key(
                    "waypointName",
                ),
                "Player_1_Start",
            );
            map.write_dict(&start_properties);
            map.close_data_chunk();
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
            let foreign = gamelogic::system::engine_stores::new_for_world();
            let integration_count =
                gamelogic::system::engine_stores::with_active_stores(&foreign, || {
                    gamelogic::ai::integration::initialize_ai_integration().unwrap();
                    gamelogic::ai::integration::with_ai_integration_mut(|ai| {
                        ai.ensure_ai_player(77, false);
                        ai.get_ai_player_count()
                    })
                    .unwrap()
                });
            let mut foreign_ai = foreign.ai().write().unwrap();
            let group = foreign_ai.create_group();
            let group_id = group.read().unwrap().get_id();
            let next_id = foreign_ai.create_group().read().unwrap().get_id();
            gamelogic::system::engine_stores::with_active_stores(&foreign, || {
                let foreign_parser = game_engine::common::ini::ini_ai_data::get_ai_data_store();
                let mut source = GameLogic::new();
                // Explicit immutable starting-actor inputs for this world-service
                // fixture, not retail art/health fidelity. Even NoDraw actors
                // require a real admitted receiving template at native birth.
                source
                    .admit_receiving_module_content(
                        crate::assets::ReceivingObjectContent::from_sources([(
                            "owned-services-starting-actors.ini".to_owned(),
                            r#"
Object AmericaVehicleDozer
 KindOf = VEHICLE DOZER SELECTABLE
 Body = ActiveBody OwnedDozerBody
  MaxHealth = 100
  InitialHealth = 100
 End
End
Object AmericaCommandCenter
 KindOf = STRUCTURE COMMANDCENTER IMMOBILE SELECTABLE
 Body = ActiveBody OwnedCommandCenterBody
  MaxHealth = 100
  InitialHealth = 100
 End
End
"#
                            .to_owned(),
                        )])
                        .unwrap(),
                    )
                    .unwrap();
                let terrain_definitions = crate::game_logic::terrain_definitions::parse_application_terrain_sources(&[
                    ("Terrain.ini", "Terrain SavedOwnedTerrain\n Texture = owned-saved.tga\n Class = ROCK\nEnd\n".into())
                ]).unwrap();
                source
                    .admit_terrain_definitions(terrain_definitions)
                    .unwrap();
                assert!(
                    Arc::ptr_eq(&gamelogic::system::engine_stores::active(), &foreign),
                    "constructor is inert"
                );
                assert!(Arc::ptr_eq(
                    &game_engine::common::ini::ini_ai_data::get_ai_data_store(),
                    &foreign_parser
                ));
                admit_skirmish_fixture(&mut source, &map_name, "Human", false);
                // TerrainLogic::newMap -> enableWaterGrid reads the GameData
                // water row through the loading world's own CommonServices,
                // so register this map's settings on that owner, not the
                // ambient scope.
                source.with_own_services(|| {
                    game_engine::common::ini::ini_game_data::init_global_data();
                    let definitions = game_engine::common::ini::get_global_data().unwrap();
                    let mut definitions = definitions.write();
                    definitions.vertex_water_available_maps[0] = map_name.clone();
                    definitions.vertex_water_x_grid_cells[0] = 1;
                    definitions.vertex_water_y_grid_cells[0] = 1;
                    definitions.vertex_water_grid_size[0] = 1.0;
                    definitions.vertex_water_attenuation_a[0] = 1.0;
                    definitions.vertex_water_attenuation_range[0] = 1.0;
                });
                assert!(
                    source.load_map(&map_name),
                    "actual owned map load under foreign Core scope"
                );
                let mut saved_heights = source
                    .world_services
                    .terrain()
                    .read()
                    .unwrap()
                    .height_map()
                    .capture_snapshot()
                    .unwrap()
                    .unwrap();
                assert_eq!(saved_heights.samples[9], 40, "authored map base");
                saved_heights.samples[9] = 7;
                source
                    .world_services
                    .terrain()
                    .write()
                    .unwrap()
                    .height_map_mut().restore_saved(&saved_heights)
                    .unwrap();
                source.set_logic_random_seed(0x5EED_A001);
                let _ = source.logic_random.next_u32();
                let saved_rng = source.logic_random.seed_words();
                let saved_player_count = source.get_players().len();
                let live_terrain = Arc::clone(source.world_services.terrain());
                let live_light = gamelogic::system::engine_stores::with_world_services(
                    &source.world_services,
                    gamelogic::helpers::create_scene_point_light,
                );
                let mut saves = SaveFileManager::with_save_directory(temp.path().join("saves"));
                saves.init().unwrap();
                #[cfg(feature = "game_client")]
                let saved_native_water = {
                    let mut visual = game_client::terrain::terrain_visual::TerrainVisualImpl::new();
                    visual.admit_water_state(
                        source
                            .world_services
                            .terrain()
                            .read()
                            .unwrap()
                            .regions().water_grid_state(),
                    );
                    visual.add_water_velocity(0.0, 0.0, 3.0, 17.0);
                    let observed = visual.capture_water_state();
                    assert!(!observed.mesh_motion.is_empty());
                    assert!(
                        source
                            .world_services
                            .terrain()
                            .read()
                            .unwrap()
                            .regions().water_grid_state()
                            .mesh_motion
                            .is_empty()
                    );
                    let mut client = game_client::core::game_client::GameClient::new().unwrap();
                    client.bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(
                        Arc::clone(&source.world_services),
                    ));
                    let info = save_info("owned_services", map_name.clone());
                    saves
                        .save(
                            crate::save_load::SaveRequest::new("owned_services", &source, &info)
                                .with_client(&mut client)
                                .with_terrain(Some(&visual)),
                        )
                        .unwrap();
                    observed
                };
                #[cfg(not(feature = "game_client"))]
                saves
                    .save_game(
                        "owned_services",
                        &source,
                        &save_info("owned_services", map_name.clone()),
                    )
                    .unwrap();
                let catalog = source.templates.clone();
                let crate::save_load::DecodedGameSave {
                    snapshot,
                    save_info: info,
                    saved_game_mode,
                    particle_system_archive,
                    ..
                } = saves.load_game_snapshot("owned_services").unwrap();
                #[cfg(feature = "game_client")]
                {
                    use crate::game_logic::NativeMapAdmission;
                    // C++ skips lobby starter births on saved map load. Tamper
                    // with the particle stream so cleanup must instead retire
                    // Objects admitted from the actual saved roster.
                    struct RejectSelected {
                        selected: Vec<game_client::core::DrawableId>,
                        empty_discards: usize,
                        service: game_client::core::game_client::NativeParticleRetirementService,
                    }
                    impl game_client::core::game_client::NativeDrawableRetirement for RejectSelected {
                        fn retire(
                            &mut self,
                            owner: &mut game_client::core::game_client::NativeDrawableOwner<'_>,
                            selected: Option<game_client::core::DrawableId>,
                        ) -> game_client::core::GameClientResult<()> {
                            if let Some(id) = selected {
                                self.selected.push(id);
                                return Err(game_client::core::GameClientError::SubsystemError(
                                    "saved-stage selected retirement witness".into(),
                                ));
                            }
                            self.empty_discards += 1;
                            game_client::core::game_client::NativeDrawableRetirement::retire(
                                &mut self.service,
                                owner,
                                None,
                            )
                        }
                    }
                    let source_count = source.get_objects().registered_len();
                    let source_rng = source.logic_random.seed_words();
                    let source_player_count = source.get_players().len();
                    let mut terminal_native =
                        super::super::super::map_native_admission::NativeMapCandidate::with_epoch(900);
                    let mut terminal_retirement = RejectSelected {
                        selected: Vec::new(),
                        empty_discards: 0,
                        service: game_client::core::game_client::NativeParticleRetirementService,
                    };
                    let mut attempt = terminal_native
                        .attempt(
                            native_pipeline.borrow_native_draw_services(),
                            &mut native_graphics,
                            0,
                            super::super::super::native_view_effects::receiving_native_drawable_policy(),
                            &mut terminal_retirement,
                            None,
                        )
                        .unwrap();
                    let tampered_particle_state =
                        generals_particles::archive::ParticleSystemManagerArchive {
                            next_system_id: 1,
                            random_seed: [0; 6],
                            systems: vec![
                                generals_particles::archive::ParticleSystemArchive {
                                    template_name: "MissingSavedStageParticles".into(),
                                    info: Default::default(),
                                    system_id: 1,
                                    attached_drawable_id: 0,
                                    attached_object_id: 0,
                                    is_local_identity: true,
                                    local_transform: glam::Mat3::IDENTITY,
                                    local_translation: Vec3::ZERO,
                                    is_identity: true,
                                    transform: glam::Mat3::IDENTITY,
                                    transform_translation: Vec3::ZERO,
                                    burst_delay_left: 0,
                                    delay_left: 0,
                                    start_timestamp: 0,
                                    system_lifetime_left: 0,
                                    personality_counter: 0,
                                    is_forever: false,
                                    accumulated_size_bonus: 0.0,
                                    is_stopped: false,
                                    vel_coeff: Vec3::ONE,
                                    count_coeff: 1.0,
                                    delay_coeff: 1.0,
                                    size_coeff: 1.0,
                                    position: Vec3::ZERO,
                                    last_position: Vec3::ZERO,
                                    is_first_pos: true,
                                    slave_system: None,
                                    master_system: None,
                                    particles: Vec::new(),
                                },
                            ],
                        };
                    let failure = CnCGameEngine::stage_decoded_saved_world_for_restore_with_native(
                        &snapshot,
                        save_info("terminal-owned-services", map_name.clone()),
                        saved_game_mode,
                        None,
                        None,
                        None,
                        Some(&tampered_particle_state),
                        "terminal-owned-services",
                        GameMode::Skirmish,
                        crate::save_load::CampaignMapContext::default(),
                        RestoreTemplateCatalog::from_world(&source),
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
                            assert!(candidate.host_objects().registered_is_empty());
                            crate::save_load::SnapshotBuilder::new()
                                .restore_from_snapshot(snapshot, candidate)
                                .map_err(|error| error.to_string())
                        },
                        Some(&mut attempt),
                    );
                    drop(attempt);
                    let mut failure = match failure {
                        Err(failure) => failure,
                        Ok(_) => panic!("selected native retirement must reject real saved stage"),
                    };

                    assert!(
                        failure
                            .to_string()
                            .contains("staged Object cleanup=Err"),
                        "{failure}"
                    );
                    assert!(
                        failure.to_string().contains("selected retirement witness"),
                        "{failure}"
                    );
                    assert_eq!(
                        terminal_retirement.empty_discards, 2,
                        "empty setup discards complete before the selected restored Drawable fails"
                    );
                    assert_eq!(
                        terminal_retirement.selected.len(),
                        1,
                        "staged error cleanup cannot replay the failed destructor"
                    );
                    let failed_world = failure.retained_logic.take()
                        .expect("actual failed stage returns the original logical owner, not only a message");
                    assert!(failed_world.object_retirement_error().is_some());
                    let failed_object = failed_world
                        .objects
                        .failed_retirement_object()
                        .expect("physical native failure keeps exact Object outside lookup");
                    let failed_id = failed_object.id;
                    assert!(failed_world.get_objects().lookup(&failed_id).is_none());
                    let failed_binding = terminal_native.drawable_owners().0.binding_key(900, failed_id.0)
                        .expect("failed original native actor stays associated with its matching logical owner");
                    assert_eq!(failed_binding.host_epoch, 900);
                    assert_eq!(failed_binding.object_id, failed_id.0);
                    assert_eq!(failed_binding.drawable_id, terminal_retirement.selected[0]);
                    assert_ne!(failed_binding.binding_generation, 0);
                    assert_ne!(failed_object.visual_object_generation, 0);
                    let retained_token = Arc::downgrade(&failed_object.visual_draw_identity_token);
                    let peer_object = source
                        .host_object(failed_id)
                        .expect("same-ID source peer remains live");
                    assert!(
                        !Arc::ptr_eq(
                            &peer_object.visual_draw_identity_token,
                            &failed_object.visual_draw_identity_token
                        ),
                        "same IDs never select another world's Object lifetime"
                    );
                    assert!(!terminal_native.retirement_complete());
                    assert_eq!(source.get_objects().registered_len(), source_count);
                    assert_eq!(source.get_players().len(), source_player_count);
                    assert_eq!(source.logic_random.seed_words(), source_rng);
                    assert!(Arc::ptr_eq(source.world_services.terrain(), &live_terrain));
                    assert!(Arc::ptr_eq(
                        &gamelogic::system::engine_stores::active(),
                        &foreign
                    ));
                    let retained_services = Arc::downgrade(&failed_world.world_services);
                    let mut rejected =
                        super::super::super::map_native_admission::RejectedNativeWorlds::default();
                    rejected.retain(Some(failed_world), terminal_native, failure.to_string());
                    drop(failure);
                    assert!(
                        retained_services.upgrade().is_some(),
                        "error message disposal does not dispose the failed world"
                    );
                    assert!(
                        retained_token.upgrade().is_some(),
                        "exact failed Object lifetime token remains owned"
                    );
                    assert!(rejected.validate_admission().is_err());
                    // The terminal pair stays owned until fixture/application
                    // teardown. No attempted second native destruction here.
                }
                let mut failed_native =
                    super::super::super::map_native_admission::NativeMapCandidate::with_epoch(901);
                #[cfg(feature = "game_client")]
                let mut failed_retirement =
                    game_client::core::game_client::NativeParticleRetirementService;
                #[cfg(feature = "game_client")]
                let mut failed_attempt = failed_native
                    .attempt(
                        native_pipeline.borrow_native_draw_services(),
                        &mut native_graphics,
                        0,
                        super::super::super::native_view_effects::receiving_native_drawable_policy(),
                        &mut failed_retirement,
                        None,
                    )
                    .unwrap();
                #[cfg(feature = "game_client")]
                let failed_receiver =
                    Some(&mut failed_attempt as &mut dyn crate::game_logic::NativeMapAdmission);
                #[cfg(not(feature = "game_client"))]
                let failed_receiver = None;
                let failure = CnCGameEngine::stage_decoded_saved_world_for_restore_with_native(
                    &snapshot,
                    info,
                    saved_game_mode,
                    None,
                    None,
                    None, // no paired TerrainVisual in this direct staging fixture
                    particle_system_archive.as_ref(),
                    "owned_services",
                    GameMode::Skirmish,
                    crate::save_load::CampaignMapContext::default(),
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
                    |_, candidate| {
                        assert!(candidate.isInGame());
                        assert!(!Arc::ptr_eq(
                            candidate.world_services.terrain(),
                            &live_terrain
                        ));
                        Err("owned-service rollback witness".into())
                    },
                    failed_receiver,
                );
                assert!(
                    matches!(&failure, Err(error) if error.as_str().contains("rollback witness")),
                    "requested late rollback callback was not reached: {:?}",
                    failure.as_ref().err()
                );
                assert!(
                    failure.as_ref().err().unwrap().retained_logic.is_none(),
                    "a healthy rejected stage retires its roster rather than retaining a terminal world"
                );
                #[cfg(feature = "game_client")]
                drop(failed_attempt);
                #[cfg(feature = "game_client")]
                assert_eq!(
                    failed_native.raw_height_for_test(1, 1),
                    None,
                    "successful rejected-stage cleanup retires the candidate terrain too"
                );
                #[cfg(feature = "game_client")]
                assert!(
                    failed_native.retirement_complete(),
                    "clean rejection admits the existing fresh-candidate retry below"
                );

                #[cfg(feature = "game_client")]
                discard_staged_native_fixture(
                    &mut failed_native,
                    &mut native_graphics,
                    &mut native_pipeline,
                );
                assert!(source.isInGame());
                assert!(
                    source
                        .world_services
                        .terrain()
                        .read()
                        .unwrap()
                        .regions().water_grid_state()
                        .mesh_motion
                        .is_empty(),
                    "failed detached stage leaves receiving logical water unchanged"
                );
                assert_eq!(
                    source
                        .world_services
                        .terrain()
                        .read()
                        .unwrap()
                        .logic_height_map_bytes(),
                    saved_heights.samples.as_slice(),
                    "failed staged restore cannot change receiving saved heights"
                );
                assert_eq!(
                    source.logic_random.seed_words(),
                    saved_rng,
                    "failed candidate leaves live continuation intact"
                );
                assert_eq!(source.logic_base_seed, 0x5EED_A001);
                assert_eq!(source.get_current_map_name(), map_name);
                assert!(Arc::ptr_eq(source.world_services.terrain(), &live_terrain));
                assert_eq!(
                    gamelogic::ai::integration::with_ai_integration(|ai| ai.get_ai_player_count()),
                    Some(integration_count)
                );
                let mut accepted_native =
                    super::super::super::map_native_admission::NativeMapCandidate::with_epoch(901);
                #[cfg(feature = "game_client")]
                let mut accepted_retirement =
                    game_client::core::game_client::NativeParticleRetirementService;
                #[cfg(feature = "game_client")]
                let mut accepted_attempt = accepted_native
                    .attempt(
                        native_pipeline.borrow_native_draw_services(),
                        &mut native_graphics,
                        0,
                        super::super::super::native_view_effects::receiving_native_drawable_policy(),
                        &mut accepted_retirement,
                        None,
                    )
                    .unwrap();
                #[cfg(feature = "game_client")]
                let accepted_receiver =
                    Some(&mut accepted_attempt as &mut dyn crate::game_logic::NativeMapAdmission);
                #[cfg(not(feature = "game_client"))]
                let accepted_receiver = None;
                let mut staged = CnCGameEngine::stage_saved_world_for_restore_with_native(
                    &mut saves,
                    "owned_services",
                    GameMode::Skirmish,
                    crate::save_load::CampaignMapContext::default(),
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
                    accepted_receiver,
                )
                .expect("successful native owned-service staging");
                #[cfg(feature = "game_client")]
                drop(accepted_attempt);
                #[cfg(feature = "game_client")]
                {
                    staged.native_map = accepted_native;
                    assert_eq!(
                        staged.native_map.epoch(),
                        failed_native.epoch(),
                        "clean failure did not consume the reserved native world epoch"
                    );
                }
                assert!(staged.logic.isInGame());
                assert_eq!(
                    &**staged.logic.effective_terrain_definitions(),
                    &**source.effective_terrain_definitions(),
                    "actual encoded save staging carries the receiving current immutable Terrain catalog"
                );
                assert_eq!(
                    staged
                        .logic
                        .world_services
                        .terrain()
                        .read()
                        .unwrap()
                        .logic_height_map_bytes(),
                    saved_heights.samples.as_slice()
                );
                #[cfg(feature = "game_client")]
                assert_eq!(
                    staged.native_map.raw_height_for_test(1, 1),
                    Some(7),
                    "same detached native owner must contain final saved raw7, not authored raw40, before install"
                );
                #[cfg(feature = "game_client")]
                assert_eq!(
                    staged
                        .logic
                        .world_services
                        .terrain()
                        .read()
                        .unwrap()
                        .regions().water_grid_state()
                        .mesh_motion,
                    saved_native_water.mesh_motion,
                    "actual native archive retains receiving water motion through map staging"
                );
                assert_eq!(staged.logic.logic_base_seed, 0x5EED_A001);
                assert_eq!(staged.logic.logic_random.seed_words(), saved_rng);
                assert!(!Arc::ptr_eq(
                    staged.logic.world_services.terrain(),
                    &live_terrain
                ));
                assert_eq!(
                    gamelogic::system::engine_stores::with_world_services(
                        &source.world_services,
                        gamelogic::helpers::scene_point_lights,
                    )
                    .len(),
                    1
                );
                assert_eq!(live_light, 1);
                #[cfg(feature = "game_client")]
                discard_staged_native_fixture(
                    &mut staged.native_map,
                    &mut native_graphics,
                    &mut native_pipeline,
                );
                // Publish the checked services at the host replacement boundary.
                let StagedRestoreWorld {
                    logic,
                    runtime_world,
                    ..
                } = staged;
                runtime_world
                    .preflight_native(&logic.world_services)
                    .unwrap()
                    .publish_services();
                let old = std::mem::replace(&mut source, logic);
                drop(old);
                assert!(source.isInGame());
                assert_eq!(source.get_players().len(), saved_player_count);
                assert!(source.get_player(0).unwrap().is_human);
                assert!(gamelogic::system::engine_stores::is_services_active(
                    &source.world_services
                ));
                assert_eq!(
                    gamelogic::ai::integration::with_ai_integration(|ai| ai.get_ai_player_count()),
                    None,
                    "the committed Main world must not adopt Core AI"
                );
                drop(source);
                assert_eq!(
                    gamelogic::ai::integration::with_ai_integration(|ai| ai.get_ai_player_count()),
                    Some(integration_count)
                );
                assert!(Arc::ptr_eq(
                    &gamelogic::system::engine_stores::active(),
                    &foreign
                ));
                assert!(Arc::ptr_eq(
                    &game_engine::common::ini::ini_ai_data::get_ai_data_store(),
                    &foreign_parser
                ));
            });
            assert!(foreign_ai.get_group_by_id(group_id).is_some());
            assert!(foreign_ai.get_group_by_id(next_id).is_some());
            let resumed = foreign_ai.create_group().read().unwrap().get_id();
            assert_eq!(resumed, next_id.wrapping_add(1));
            assert_eq!(
                gamelogic::system::engine_stores::with_active_stores(&foreign, || {
                    gamelogic::ai::integration::with_ai_integration(|ai| ai.get_ai_player_count())
                }),
                Some(integration_count)
            );
        },
    );
}
