//! Install a prepared world into the native engine after admission.
use super::*;
use super::restore_stage::StagedView;
use crate::{lock_or_recover, read_or_recover};
use crate::save_load::load_profile::LoadProfile;

impl CnCGameEngine {
    /// Admission is the sole native map-definition handoff. Candidates never
    /// reroll or reset the receiving Client's physical snow during parsing.
    fn host_admit_snow_for_world(&mut self) {
        #[cfg(feature = "game_client")]
        {
            self.control.game_client.admit_base_snow_definition();
            for definition in &self.game_logic.scenario.map_load.weather_definition_updates {
                self.control.game_client.admit_snow_definition(
                    &game_client::snow::WeatherSetting::from_common(definition),
                );
            }
            self.control.game_client
                .snow_mut()
                .set_visible(self.game_logic.weather_state().visible);
        }
    }

    /// Intentional full GameLogic replace boundary (map-load install).
    #[inline]
    pub(in crate::cnc_game_engine) fn host_replace_game_logic(
        &mut self,
        mut logic: crate::game_logic::GameLogic,
        mut native_map: super::super::map_native_admission::NativeMapCandidate,
    ) -> Result<(), String> {
        if let Err(reason) = self.acquire_host_world("install startup world")
            .and_then(|()| self.transition.rejected_native_worlds.validate_admission())
        {
            self.transition.rejected_native_worlds
                .retain(Some(Box::new(logic)), native_map, reason.clone());
            return Err(reason);
        }
        #[cfg(feature = "game_client")]
        let epoch = match native_map
            .epoch()
            .filter(|epoch| *epoch == self.next_native_world_epoch())
        {
            Some(epoch) => epoch,
            None => {
                let cleanup = self.reject_receiving_world_candidate(logic, native_map);
                return Err(format!(
                    "accepted native map epoch missing/stale; cleanup={cleanup:?}"
                ));
            }
        };
        if let Err(error) = self.with_native_camera_input_effects(|world, effects, _| {
            world.destroy_all_objects_immediate_with_effects_checked(effects)
        }) {
            #[cfg(feature = "game_client")]
            {
                let cleanup = self.reject_receiving_world_candidate(logic, native_map);
                return Err(format!(
                    "outgoing Object retirement failed: {error}; candidate cleanup={cleanup:?}"
                ));
            }
            #[cfg(not(feature = "game_client"))]
            {
                let cleanup = self.reject_receiving_world_candidate(logic, native_map);
                return Err(format!(
                    "outgoing Object retirement failed: {error}; candidate cleanup={cleanup:?}"
                ));
            }
        }
        // Retire old Client while old GameLogic and visual handle still exist.
        #[cfg(feature = "game_client")]
        let pending_map_audio = match native_map
            .install_owned_worlds(&mut self.control.game_client, &mut self.render.render_pipeline)
        {
            Ok(audio) => audio,
            Err((error, mut rejected)) => {
                let cleanup = self.reject_receiving_world_candidate(logic, rejected);
                return Err(match cleanup {
                    Ok(()) => error,
                    Err(cleanup) => format!("{error}; rejected candidate cleanup: {cleanup}"),
                });
            }
        };
        #[cfg(not(feature = "game_client"))]
        let epoch = self.next_native_world_epoch();
        #[cfg(not(feature = "game_client"))]
        let pending_map_audio = {
            self.render.render_pipeline.invalidate_world_visual_state();
            native_map.install_visuals(&mut self.render.render_pipeline)
        };
        if logic
            .view.session_view
            .camera
            .input_policy
            .map_parsed_game_data()
        {
            self.control.ui_manager.reload_options_preferences();
        }
        // Do this before replacing GameLogic so the old world's active token,
        // frozen residual, modal WND, and popup-owned pause all disappear as
        // one boundary. Process-lifetime popup tokens then reject any late
        // callback which arrives after the new world is installed.
        #[cfg(feature = "game_client")]
        self.host_invalidate_active_popup_for_world_boundary();

        self.transition.pending_match_start = None;
        self.destroy_source_new_game_background();

        // The receiving application keeps its persistent view until map admission
        // resets it. A detached candidate never publishes or replaces this state.
        admit_startup_candidate_view(
            &mut self.game_logic.view.session_view,
            &mut logic.view.session_view,
        );
        #[cfg(feature = "game_client")]
        self.control.control_bar.discard_pending_command_clicks();
        #[cfg(feature = "game_client")]
        self.control.game_client.clear_pending_client_messages();
        *self.game_logic.host_mut() = logic;
        if let Some(local) = self.game_logic.local_player_id() {
            self.current_player_id = local;
            self.match_view.local_player_id = Some(local);
        }
        self.control.ui_manager
            .admit_camera_input_defaults(self.game_logic.camera_input_rules());
        self.host_admit_snow_for_world();
        self.commit_native_world_epoch(epoch);
        #[cfg(feature = "game_client")]
        self.control.game_client
            .bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
                &self.game_logic.services.world_services,
            )));

        self.invalidate_presentation_terrain_cache();
        self.render.draw_module_name_cache.borrow_mut().clear();
        self.render.kind_name_cache.borrow_mut().clear();
        #[cfg(feature = "game_client")]
        if matches!(
            self.game_logic.game_mode(),
            crate::game_logic::GameMode::Replay
        ) {
            self.set_owned_control_bar_scheme("Observer");
        }
        pending_map_audio.admit_to_live(
            super::super::native_audio_effects::NativeAudioService::receiving(&mut self.application.subsystem_manager)
                .as_mut(),
        )?;
        Ok(())
    }

    /// Preserve the candidate's saved continuation after presentation commit
    /// work. The selected seed is already present on this match.
    pub(super) fn host_restore_staged_logic_rng(
        logic: &mut crate::game_logic::GameLogic,
        seed_words: [u32; 6],
    ) {
        logic.timing.logic_random.set_seed_words(seed_words);
    }

    /// Install a fully staged save world and its GameClient companion.
    ///
    /// Retire the outgoing UI and world, then publish the validated beginning
    /// of the replacement's lifetime before installing its matching GameLogic.
    pub(super) fn host_replace_staged_restore_world(
        &mut self,
        staged: StagedRestoreWorld,
        entry: SaveLoadEntry,
    ) -> Result<(), HostLoadFailure> {
        let mut profile = LoadProfile::start();
        // Reject unexplained Core callbacks before invalidating the old UI,
        // replacing its world, or admitting the candidate camera continuation.
        let admission = self
            .acquire_host_world("install restored world")
            .and_then(|()| self.transition.rejected_native_worlds.validate_admission())
            .and_then(|()| {
                self.game_logic
                    .timing
                    .replay_pending
                    .recorder_owned()
                    .owner_inputs()
                    .cloned()
                    .ok_or_else(|| "Restore requires receiving Recorder inputs".to_owned())
            });
        let mut recorder_inputs = match admission {
            Ok(inputs) => inputs,
            Err(reason) => {
                self.transition.rejected_native_worlds.retain(
                    Some(Box::new(staged.logic)),
                    staged.native_map,
                    reason.clone(),
                );
                return Err(HostLoadFailure::Staging(reason));
            }
        };
        let StagedRestoreWorld {
            mut native_map,
            mut logic,
            info: _,
            campaign_state,
            runtime_world,
            #[cfg(test)]
            shroud: _,
            client_drawables,
            game_client_archive,
            terrain_visual,
            map_water_configuration,
            client_persist,
            camera_continuation,
            owns_session_camera,
            logic_rng_seed_words,
        } = staged;
        let runtime_world = match runtime_world.preflight_native(&logic.services.world_services) {
            Ok(world) => world,
            Err(error) => {
                let cleanup = self.reject_receiving_world_candidate(logic, native_map);
                return Err(HostLoadFailure::Staging(format!(
                    "{error}; rejecting saved candidate during preflight: {cleanup:?}"
                )));
            }
        };
        #[cfg(feature = "game_client")]
        let epoch = match native_map
            .epoch()
            .filter(|epoch| *epoch == self.next_native_world_epoch())
        {
            Some(epoch) => epoch,
            None => {
                let cleanup = self.reject_receiving_world_candidate(logic, native_map);
                return Err(HostLoadFailure::Staging(format!(
                    "saved native candidate epoch missing/stale; cleanup={cleanup:?}"
                )));
            }
        };
        #[cfg(not(feature = "game_client"))]
        let epoch = self.next_native_world_epoch();
        // The retail ControlBar keeps its scheme manager through loadGame.
        // Capture the current UI binding before publishing the receiving world.
        #[cfg(feature = "game_client")]
        let receiving_ui = game_engine::common::common_services::common_services();
        #[cfg(feature = "game_client")]
        let control_bar_scheme = receiving_ui.ini.control_bar_scheme_handle().read().clone();
        // Immutable application policy transfers; the old live reader never does.
        // This prepares only the detached candidate and cannot reset the receiver.
        recorder_inputs.map = logic.get_current_map_name().to_owned();
        recorder_inputs.seed = logic.timing.logic_base_seed;
        logic.timing.replay_pending.reset_recorder_owned(recorder_inputs);
        profile.mark("host_preflight");
        if let Err(error) = self.retire_world_for_restore(entry) {
            let cleanup = self.reject_receiving_world_candidate(logic, native_map);
            return Err(HostLoadFailure::Committed(format!(
                "outgoing saved-world retirement failed: {error}; candidate cleanup={cleanup:?}"
            )));
        }
        profile.mark("outgoing_retirement");
        // Destroy the previous client's Drawables while its own world and the
        // C++-style ambient module callbacks still refer to that old world.
        // Some DrawModule destructors consult TheGameClient during teardown.
        #[cfg(feature = "game_client")]
        let pending_map_audio = match native_map
            .install_owned_worlds(&mut self.control.game_client, &mut self.render.render_pipeline)
        {
            Ok(audio) => audio,
            Err((error, mut rejected)) => {
                let cleanup = self.reject_receiving_world_candidate(logic, rejected);
                return Err(HostLoadFailure::Committed(match cleanup {
                    Ok(()) => error,
                    Err(cleanup) => format!("{error}; rejected candidate cleanup: {cleanup}"),
                }));
            }
        };
        #[cfg(not(feature = "game_client"))]
        let pending_map_audio = native_map.install_visuals(&mut self.render.render_pipeline);

        #[cfg(feature = "game_client")]
        {
            let common = logic.services.world_services.common();
            *common.ini.control_bar_scheme_handle().write() = control_bar_scheme;
            if let Some(images) = self.control.control_bar.fresh_ui_image_collection() {
                let mut slot = lock_or_recover(logic.services.world_services.client_image_collection());
                *slot = Some(std::sync::Arc::new(parking_lot::RwLock::new(images)));
            }
            let language = *lock_or_recover(&receiving_ui.system.language_current);
            *lock_or_recover(&common.system.language_current) = language;
            // GameText::reset clears map strings, leaving the client CSF intact.
            read_or_recover(self.control.game_client.game_text_store())
                .publish_legacy_language_strings_in(common);
        }
        runtime_world.publish_services();
        // Only admitted replacement cancels a source prepared start. Failed
        // staging/preflight above retains its live pending owner and windows.
        self.transition.pending_match_start = None;
        self.destroy_source_new_game_background();
        // The staged map starts at the receiving client RNG position.
        // Commit the accepted map's draws even for the pose-only camera path.
        #[cfg(feature = "game_client")]
        let staged_client_random = logic.view.session_view.client_random.clone();
        admit_staged_session_view(
            &mut self.game_logic.view.session_view,
            &mut logic.view.session_view,
            owns_session_camera,
        );
        #[cfg(feature = "game_client")]
        {
            logic.view.session_view.client_random = staged_client_random;
        }
        // Campaign maps reserve slot zero for neutral. The admitted map
        // has selected its human by now, just as on a fresh campaign start.
        let saved_local = logic
            .definitions.player_setup.initial_skirmish_admission
            .as_ref()
            .and_then(|initial| initial.local_slot)
            .or_else(|| logic.local_player_id());
        #[cfg(feature = "game_client")]
        self.control.control_bar.discard_pending_command_clicks();
        #[cfg(feature = "game_client")]
        self.control.game_client.clear_pending_client_messages();
        // Retire the old world's communicator before switching name-key
        // namespaces. A hidden campaign list can otherwise outlive its map
        // and reappear instead of the restored skirmish roster.
        #[cfg(feature = "game_client")]
        if !self.host.headless && matches!(self.game_logic.game_mode(),
            crate::game_logic::GameMode::SinglePlayer | crate::game_logic::GameMode::Skirmish) {
            self.control.game_client.with_window_event_effects(None, |effects| {
                effects.with_manager(|manager, effects| {
                    game_client::gui::callbacks::diplomacy::reset_diplomacy(manager, effects)
                        .map_err(|error| error.to_string())
                })
            }).map_err(HostLoadFailure::Committed)?;
        }
        let old_logic = self.game_logic.replace(logic);
        if let Some(assets) = self.game_logic.application_assets() {
            self.game_logic.bind_application_assets(assets);
        }
        self.commit_native_world_epoch(epoch);
        profile.mark("world_handoff");
        self.activate_restored_world(entry, saved_local)?;
        self.restore_client_and_audio(&client_persist, game_client_archive.as_ref(), pending_map_audio)?;
        profile.mark("client_and_audio");
        let has_camera_continuation = camera_continuation.is_some() || owns_session_camera;
        self.restore_saved_view(&client_persist, camera_continuation, owns_session_camera);
        #[cfg(feature = "game_client")]
        self.restore_terrain_presentation(terrain_visual, map_water_configuration);
        // Movement receipts belong to runtime output, not the save wire. Map
        // admission must not replay movement
        // cues when the newly installed world first publishes presentation.
        self.game_logic.feedback.movement_events.clear();
        drop(old_logic);
        self.reset_receiving_recorder_at_engine_boundary();
        // C++ RandomValue is process-static and no load path reseeds it
        // (GameState.cpp:628-741); only mission saves InitRandom(0) in their
        // message-loop follow-up.  Reseed after all staged map work, including
        // deferred team actions, so the first post-load draw continues the
        // save-point stream.
        Self::host_restore_staged_logic_rng(&mut self.game_logic, logic_rng_seed_words);
        self.invalidate_presentation_terrain_cache();
        self.prepare_restored_presentation(&client_persist, has_camera_continuation, owns_session_camera)?;
        self.resume_saved_controls(client_drawables, campaign_state);
        profile.mark("presentation_and_controls");
        Ok(())
    }

    fn retire_world_for_restore(&mut self, entry: SaveLoadEntry) -> generals_sim::GameLogicResult<()> {
        // Failed staging/preflight leaves the current Engine untouched. An
        // admitted candidate starts a new game, then its saved Native state
        // (when present) restores the replay flag below, in source order.
        self.reset_replay_pacing_for_new_game();
        #[cfg(feature = "game_client")]
        self.host_invalidate_active_popup_for_world_boundary();

        if entry == SaveLoadEntry::UserInterface {
            self.enter_loading_without_screen("Restoring saved game")
                .map_err(generals_sim::GameLogicError::Configuration)?;
        }
        self.with_native_camera_input_effects(|world, effects, _| {
            world.destroy_all_objects_immediate_with_effects_checked(effects)
        })
    }

    fn activate_restored_world(
        &mut self,
        entry: SaveLoadEntry,
        saved_local: Option<u32>,
    ) -> Result<(), HostLoadFailure> {
        // GameState::loadGame resets Miles before restored post-process
        // submissions. Detached staging keeps that reset behind acceptance.
        #[cfg(feature = "game_client")]
        self.sound.menu_audio.reset();
        if let Some(audio) = self
            .application.subsystem_manager
            .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()
        {
            crate::subsystem_manager::SubsystemInterface::reset(audio)
                .map_err(|err| format!("failed to reset receiving audio before restore: {err}")).map_err(HostLoadFailure::Committed)?;
        }
        #[cfg(feature = "game_client")]
        self.control.game_client.retire_native_direct_audio();
        if let Some(local) = saved_local {
            self.current_player_id = local;
            self.match_view.local_player_id = Some(local);
            #[cfg(feature = "game_client")]
            self.control.game_client.set_local_player_id(local as i32);
        }
        #[cfg(feature = "game_client")]
        if entry == SaveLoadEntry::UserInterface && !self.host.headless {
            self.show_accepted_saved_load_screen().map_err(HostLoadFailure::Committed)?;
        }
        self.host_admit_snow_for_world();
        #[cfg(feature = "game_client")]
        self.control.game_client
            .bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
                &self.game_logic.services.world_services,
            )));
        Ok(())
    }

    #[cfg(feature = "game_client")]
    fn restore_client_drawables(
        &mut self,
        client_persist: &StagedView,
        game_client_archive: Option<&crate::save_load::snapshot::GameClientArchive>,
    ) -> Result<(), HostLoadFailure> {
        if let Some(archive) = game_client_archive {
            let policy =
                super::super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
            let is_night = matches!(
                policy.time_of_day,
                Some(game_client::system::TimeOfDay::Night)
            );
            let (content, mut color_for_object) = self.game_logic.drawable_restore_inputs(is_night);
            let restore_result = self
                .control.game_client
                .restore_from_archive_with_receiving_content_and_indicator_colors(
                    archive,
                    content,
                    policy,
                    &mut color_for_object,
                );
            restore_result.map_err(|err| {
                format!("failed to restore CHUNK_GameClient after world commit: {err}")
            }).map_err(HostLoadFailure::Committed)?;
        }
        let archive_loaded = game_client_archive.is_some();
        crate::save_load::snapshot::world_runtime_persist::apply_drawable_xfer_to_client(
            &client_persist.drawable_xfer,
            &self.game_logic,
            &mut self.control.game_client,
            archive_loaded,
        );
        if archive_loaded {
            // XferLoad queues Module loadPostProcess until all chunks are
            // read. This Client chunk can replace the staged Drawable key.
            if !self.game_logic.restored_supply_warehouse_ids().is_empty() {
                use super::super::native_view_effects::NativeRendererViewEffects;
                let policy = super::super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
                let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
                let (_, _, drawables) = self.control.game_client.split_frame_snow_and_drawable_owner();
                let mut view = NativeRendererViewEffects::new(
                    self.render.render_pipeline.borrow_native_installed_poses(),
                    &mut self.render.graphics_system,
                    drawables,
                    self.render.host_direct_visual_world_epoch,
                    self.current_player_id,
                    policy,
                    &mut retirement,
                );
                view.adopt_saved_supply_warehouse_drawables(&self.game_logic).map_err(HostLoadFailure::Committed)?;
                self.game_logic.post_process_restored_supply_warehouses(
                    &mut crate::game_logic::ScriptPresentationEffects {
                        view: Some(&mut view),
                        ..Default::default()
                    },
                ).map_err(HostLoadFailure::Committed)?;
            }
        }
        Ok(())
    }

    fn restore_client_and_audio(
        &mut self,
        client_persist: &StagedView,
        game_client_archive: Option<&crate::save_load::snapshot::GameClientArchive>,
        pending_map_audio: super::super::native_audio_effects::PendingNativeAudio,
    ) -> Result<(), HostLoadFailure> {
        #[cfg(feature = "game_client")]
        self.restore_client_drawables(client_persist, game_client_archive)?;
        // XferLoad registers ScriptEngine before GameClient and its
        // Drawables. The saved track is queued before permanent ambient cues.
        pending_map_audio.admit_after_restore(
            &mut self.game_logic,
            super::super::native_audio_effects::NativeAudioService::receiving(&mut self.application.subsystem_manager)
                .as_mut(),
        ).map_err(HostLoadFailure::Committed)?;
        #[cfg(feature = "game_client")]
        if game_client_archive.is_some() {
            let logic = &self.game_logic;
            let policy = super::super::native_view_effects::receiving_native_drawable_policy_for(logic);
            let mut locality_for_object = |object_id: Option<u32>| {
                let source = object_id
                    .and_then(|id| logic.host_object(crate::game_logic::ObjectId(id)))
                    .and_then(|object| object.owner_player_id)
                    .map(|id| id as i32)
                    .unwrap_or(-1);
                logic.receiving_audio_locality_for_player(source)
            };
            let mut transform_for_object = |object_id: Option<u32>| {
                object_id
                    .and_then(|id| logic.host_object(crate::game_logic::ObjectId(id)))
                    .map(|object| object.get_transform_matrix())
            };
            self.control.game_client
                .load_drawable_post_process_with_native_audio(
                    policy.time_of_day,
                    &mut locality_for_object,
                    &mut transform_for_object,
                )
                .map_err(|err| {
                    format!("failed Drawable loadPostProcess audio after restore: {err}")
                }).map_err(HostLoadFailure::Committed)?;
        }
        Ok(())
    }

    fn restore_saved_view(
        &mut self,
        client_persist: &StagedView,
        camera_continuation: Option<NativeCameraContinuation>,
        owns_session_camera: bool,
    ) {
        // Restore GameClient/View before exposing the candidate world. No
        // Core callback is replayed: native map admission already executed its
        // owned actions before saved continuation replaced runtime state.
        let owned_camera = (owns_session_camera && camera_continuation.is_some()).then(|| {
            (
                crate::presentation_frame::camera::continuation::SessionCameraState::capture(
                    &self.game_logic.view.session_view.camera,
                ),
                self.game_logic.view.session_view.camera.rotation,
                self.game_logic
                    .view.session_view
                    .camera
                    .rotation_registers
                    .capture(),
            )
        });
        // Queued local gestures must not target recycled IDs in the loaded world.
        self.orders.planned_orders = Default::default();
        #[cfg(feature = "game_client")]
        {
            self.orders.production_loops = Default::default();
        }
        #[cfg(gpui_menu_native)]
        {
            self.orders.build_plans = Default::default();
        }
        if let Some(camera) = camera_continuation {
            self.admit_camera_continuation(camera);
            if let Some((owned, timing, registers)) = owned_camera {
                owned.admit(&mut self.game_logic.view.session_view.camera);
                self.game_logic.view.session_view.camera.rotation = timing;
                self.game_logic.view.session_view.camera.rotation_registers =
                    crate::presentation_frame::camera::registers::RotationRegisters::restore(
                        registers,
                    );
            }
        } else if !owns_session_camera && let Some(camera) = client_persist.camera {
            self.game_logic.view.session_view.target = glam::Vec3::from_array(camera.target);
        } else if !owns_session_camera && let Some(camera) = client_persist.tactical_view_camera {
            self.game_logic.view.session_view.target =
                glam::Vec3::new(camera.position[0], camera.position[2], camera.position[1]);
        }
    }

    #[cfg(feature = "game_client")]
    fn restore_terrain_presentation(
        &mut self,
        terrain_visual: Option<crate::save_load::snapshot::PreparedTerrainVisual>,
        map_water_configuration: Option<generals_sim::terrain::WaterGridState>,
    ) {
        // Native map actions already ran at definition admission and saved team
        // state replaced their runtime state. No Core script is replayed here.
        // Native effects follow client/view admission, on this renderer only.
        if terrain_visual.is_some() {
            self.admit_pending_native_terrain_trees();
        }
        if let Some(visual) = self.render.render_pipeline.native_terrain_mut() {
            if let Some(terrain_visual) = terrain_visual {
                // C++ GameState restores TerrainVisual after GameClient.
                // Map admission has already installed the authored tree types.
                let mut random = super::super::native_frame_receiver::ReceivingTreeRandom(
                    &mut self.game_logic.view.session_view.client_random,
                );
                visual.apply_saved_terrain_visual(&terrain_visual, &mut random);
            } else if let Some(configured) = map_water_configuration {
                visual.admit_map_water_configuration(&configured);
            }
        }
    }

    fn prepare_restored_presentation(
        &mut self,
        client_persist: &StagedView,
        has_camera_continuation: bool,
        owns_session_camera: bool,
    ) -> Result<(), HostLoadFailure> {
        // Recreate map defaults only for older pose-only saves. Full native
        // continuation already admitted its fixed basis, HAG goal, pending
        // movements and impulses; rebuilding them here would discard callback FX.
        self.last_presentation_frame = None;
        self.simulation.last_tick_meta = None;
        self.simulation.sim_feedback.clear();
        self.render.render_pipeline.set_presentation_frame(None);
        self.ensure_presentation_env_seeded().map_err(HostLoadFailure::Committed)?;
        if !has_camera_continuation {
            self.game_logic.view.session_view.camera.invalidate_constraints();
            (
                self.game_logic.view.session_view.target,
                self.game_logic.view.session_view.camera.camera_position,
                self.game_logic.view.session_view.camera.camera_zoom,
                self.game_logic.view.session_view.camera.native_camera,
            ) = Self::bootstrap_native_camera_for_loaded_map(
                self.game_logic.isInShellGame(),
                self.current_player_id,
                Self::startup_camera_defaults_for(&self.game_logic),
                self.last_presentation_frame.as_deref(),
            );
            self.game_logic.view.session_view.camera.camera_pitch_radians = 0.0;
            self.game_logic.view.session_view.camera.camera_yaw_radians = 0.0;
            self.game_logic
                .view.session_view
                .camera
                .cancel_scalar_movements();
            if let Some(camera) = client_persist.camera {
                self.game_logic.view.session_view.camera.camera_position =
                    glam::Vec3::from_array(camera.position);
                self.game_logic.view.session_view.target = glam::Vec3::from_array(camera.target);
                self.game_logic.view.session_view.camera.camera_zoom = camera.zoom;
                self.game_logic.view.session_view.camera.camera_yaw_radians = camera.angle;
                self.sync_orbit_from_camera_transform();
                if let Some(terrain) =
                    self.native_camera_terrain_height_around(self.game_logic.view.session_view.target)
                {
                    let camera = &mut self.game_logic.host_mut().view.session_view.camera;
                    camera.native_camera.admit_restored_pose_height(camera.camera_zoom, terrain);
                }
            } else if let Some(camera) = client_persist.tactical_view_camera {
                self.game_logic.view.session_view.target =
                    glam::Vec3::new(camera.position[0], camera.position[2], camera.position[1]);
                self.game_logic.view.session_view.camera.camera_yaw_radians = camera.angle;
                self.apply_camera_orbit_transform();
            }
            let (_, render_look) = self
                .game_logic
                .view.session_view
                .camera
                .native_camera
                .basis()
                .pose(
                    self.game_logic.view.session_view.target,
                    self.game_logic.view.session_view.camera.camera_zoom,
                    self.game_logic.view.session_view.camera.camera_pitch_radians,
                    self.game_logic.view.session_view.camera.camera_yaw_radians,
                );
            self.game_logic.view.session_view.camera.view_matrix = glam::Mat4::look_at_rh(
                self.game_logic.view.session_view.camera.camera_position,
                render_look,
                glam::Vec3::Y,
            );
        }
        if owns_session_camera {
            // The saved matrix retains the completed camera pose, including
            // fast-view continuation, but projection belongs to this display's
            // current viewport. Loading must not restore another window's aspect.
            self.rebuild_tactical_projection();
        }
        Ok(())
    }

    fn resume_saved_controls(
        &mut self,
        client_drawables: crate::save_load::snapshot::ClientDrawableWorldSnapshot,
        campaign_state: Option<game_engine::System::CampaignManagerXferState>,
    ) {
        #[cfg(feature = "game_client")]
        if matches!(
            self.game_logic.game_mode(),
            crate::game_logic::GameMode::Replay
        ) {
            self.set_owned_control_bar_scheme("Observer");
        }
        // Keep the client companion staged until the first complete frozen
        // frame after the successful world replacement. Actual collection
        // validates source identity against that receiving frame and removes
        // each candidate once, so a failed/missing W3D asset cannot replay a
        // stale timeline on a later frame.
        self.render.render_pipeline
            .queue_client_drawable_restore(client_drawables);
        if self
            .game_logic
            .view.session_view
            .camera
            .input_policy
            .map_parsed_game_data()
        {
            self.control.ui_manager.reload_options_preferences();
        }
        self.control.ui_manager
            .admit_camera_input_defaults(self.game_logic.camera_input_rules());
        // Transaction adaptation: only the successful receiving commit may
        // update controls, after its restored/default camera is installed.
        #[cfg(feature = "game_client")]
        self.initialize_receiving_replay_controls();
        // The receiving Recorder policy may have been replaced by this commit.
        // Application definitions remain owned by the existing admitted snapshot.
        #[cfg(feature = "game_client")]
        self.configure_receiving_replay_menu();
        let needs_owner = campaign_state
            .as_ref()
            .is_some_and(crate::save_load::campaign_state_requires_owner);
        let challenge = campaign_state.as_ref().is_some_and(|state| state.is_challenge);
        #[cfg(feature = "game_client")]
        if let Some(state) = campaign_state {
            self.control.game_client.campaign_manager_mut().apply_logic_chunk_state(state);
        } else {
            let manager = self.control.game_client.campaign_manager_mut();
            manager.set_campaign("");
            manager.clear_challenge_game_info();
        }
        self.game_logic.admit_campaign_session(needs_owner, challenge);
    }
}
