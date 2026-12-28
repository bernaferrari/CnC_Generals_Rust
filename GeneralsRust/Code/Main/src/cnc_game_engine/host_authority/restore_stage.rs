use super::*;

use crate::lock_or_recover;
use crate::save_load::load_profile::LoadProfile;
use crate::save_load::snapshot::world_runtime_persist::{
    CameraPersist, TacticalViewPersist, WorldRuntimeSnapshot,
};

/// Only client data still needed after the logical restore. The script engine,
/// pending commands and physical world already belong to the candidate.
pub(super) struct StagedView {
    camera: Option<CameraPersist>,
    tactical_view_camera: Option<TacticalViewPersist>,
    #[cfg(feature = "game_client")]
    drawable_xfer: Vec<crate::save_load::snapshot::world_runtime_persist::DrawableXferPersist>,
}

impl From<&WorldRuntimeSnapshot> for StagedView {
    fn from(runtime: &WorldRuntimeSnapshot) -> Self {
        Self {
            camera: runtime.camera,
            tactical_view_camera: runtime.tactical_view_camera,
            #[cfg(feature = "game_client")]
            drawable_xfer: runtime.drawable_xfer.clone(),
        }
    }
}

#[cfg(feature = "game_client")]
use crate::read_or_recover;

impl CnCGameEngine {
    /// Admission is the sole native map-definition handoff. Candidates never
    /// reroll or reset the receiving Client's physical snow during parsing.
    fn host_admit_snow_for_world(&mut self) {
        #[cfg(feature = "game_client")]
        {
            self.game_client.admit_base_snow_definition();
            for definition in &self.game_logic.weather_definition_updates {
                self.game_client.admit_snow_definition(
                    &game_client::snow::WeatherSetting::from_common(definition),
                );
            }
            self.game_client
                .snow_mut()
                .set_visible(self.game_logic.weather_state().visible);
        }
    }

    /// Startup's worker owns admitted rules and script/filter results; the app
    /// retains its actual view pose/HAG owner until subsequent map bootstrap.
    pub(super) fn admit_startup_candidate_view(
        previous: &mut crate::presentation_frame::SessionView,
        candidate: &mut crate::presentation_frame::SessionView,
    ) {
        let (candidate_visibility, candidate_visibility_delivered) =
            candidate.take_letterbox_visibility_output();
        let candidate_focus_previous = candidate.pending_focus_previous_target;
        let candidate_camera_settings = candidate.camera.settings;
        let candidate_camera_clip = candidate.camera.clip_policy;
        let candidate_camera_shake = candidate.camera.shake_policy;
        let candidate_camera_movement = candidate.camera.movement_policy;
        let candidate_camera_input = candidate.camera.input_policy;
        let candidate_scripted = std::mem::take(&mut candidate.scripted);
        let candidate_client_random = candidate.client_random.clone();
        inherit_window_view(previous, candidate);
        candidate.pending_letterbox_visibility = candidate_visibility;
        candidate.letterbox_visibility_delivered_since_present = candidate_visibility_delivered;
        candidate.pending_focus_previous_target = candidate_focus_previous;
        candidate.camera.settings = candidate_camera_settings;
        candidate.camera.clip_policy = candidate_camera_clip;
        candidate.camera.shake_policy = candidate_camera_shake;
        candidate.camera.movement_policy = candidate_camera_movement;
        candidate.camera.input_policy = candidate_camera_input;
        candidate.scripted = candidate_scripted;
        candidate.client_random = candidate_client_random;
    }

    /// Intentional full GameLogic replace boundary (map-load install).
    #[inline]
    pub(in crate::cnc_game_engine) fn host_replace_game_logic(
        &mut self,
        mut logic: crate::game_logic::GameLogic,
        mut native_map: super::super::map_native_admission::NativeMapCandidate,
    ) -> Result<(), String> {
        if let Err(reason) = self.acquire_host_world("install startup world")
            .and_then(|()| self.rejected_native_worlds.validate_admission())
        {
            self.rejected_native_worlds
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
            .install_owned_worlds(&mut self.game_client, &mut self.render_pipeline)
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
            self.render_pipeline.invalidate_world_visual_state();
            native_map.install_visuals(&mut self.render_pipeline)
        };
        if logic
            .session_view
            .camera
            .input_policy
            .map_parsed_game_data()
        {
            self.ui_manager.reload_options_preferences();
        }
        // Do this before replacing GameLogic so the old world's active token,
        // frozen residual, modal WND, and popup-owned pause all disappear as
        // one boundary. Process-lifetime popup tokens then reject any late
        // callback which arrives after the new world is installed.
        #[cfg(feature = "game_client")]
        self.host_invalidate_active_popup_for_world_boundary();

        self.pending_match_start = None;
        self.destroy_source_new_game_background();

        // The receiving application keeps its persistent view until map admission
        // resets it. A detached candidate never publishes or replaces this state.
        Self::admit_startup_candidate_view(
            &mut self.game_logic.session_view,
            &mut logic.session_view,
        );
        #[cfg(feature = "game_client")]
        self.control_bar.discard_pending_command_clicks();
        #[cfg(feature = "game_client")]
        self.game_client.clear_pending_client_messages();
        *self.game_logic.host_mut() = logic;
        if let Some(local) = self.game_logic.local_player_id() {
            self.current_player_id = local;
            self.host_match_local_player_id = Some(local);
        }
        self.ui_manager
            .admit_camera_input_defaults(self.game_logic.camera_input_rules());
        self.host_admit_snow_for_world();
        self.commit_native_world_epoch(epoch);
        #[cfg(feature = "game_client")]
        self.game_client
            .bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
                &self.game_logic.world_services,
            )));

        self.invalidate_presentation_terrain_cache();
        self.draw_module_name_cache.borrow_mut().clear();
        self.kind_name_cache.borrow_mut().clear();
        #[cfg(feature = "game_client")]
        if matches!(
            self.game_logic.game_mode(),
            crate::game_logic::GameMode::Replay
        ) {
            self.set_owned_control_bar_scheme("Observer");
        }
        pending_map_audio.admit_to_live(
            super::super::native_audio_effects::NativeAudioService::receiving(&mut self.subsystem_manager)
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
        logic.logic_random.set_seed_words(seed_words);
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
        if let Err(reason) = self.acquire_host_world("install restored world")
            .and_then(|()| self.rejected_native_worlds.validate_admission())
        {
            self.rejected_native_worlds.retain(
                Some(Box::new(staged.logic)),
                staged.native_map,
                reason.clone(),
            );
            return Err(HostLoadFailure::Staging(reason));
        }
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
        let runtime_world = match runtime_world.preflight_native(&logic.world_services) {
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
        let mut recorder_inputs = self
            .game_logic
            .replay_pending
            .recorder_owned()
            .owner_inputs()
            .expect("receiving native Recorder inputs")
            .clone();
        recorder_inputs.map = logic.get_current_map_name().to_owned();
        recorder_inputs.seed = logic.logic_base_seed;
        logic.replay_pending.reset_recorder_owned(recorder_inputs);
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
            .install_owned_worlds(&mut self.game_client, &mut self.render_pipeline)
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
        let pending_map_audio = native_map.install_visuals(&mut self.render_pipeline);

        #[cfg(feature = "game_client")]
        {
            let common = logic.world_services.common();
            *common.ini.control_bar_scheme_handle().write() = control_bar_scheme;
            if let Some(images) = self.control_bar.fresh_ui_image_collection() {
                let mut slot = lock_or_recover(logic.world_services.client_image_collection());
                *slot = Some(std::sync::Arc::new(parking_lot::RwLock::new(images)));
            }
            let language = *lock_or_recover(&receiving_ui.system.language_current);
            *lock_or_recover(&common.system.language_current) = language;
            // GameText::reset clears map strings, leaving the client CSF intact.
            read_or_recover(self.game_client.game_text_store())
                .publish_legacy_language_strings_in(common);
        }
        runtime_world.publish_services();
        // Only admitted replacement cancels a source prepared start. Failed
        // staging/preflight above retains its live pending owner and windows.
        self.pending_match_start = None;
        self.destroy_source_new_game_background();
        // The staged map starts at the receiving client RNG position.
        // Commit the accepted map's draws even for the pose-only camera path.
        #[cfg(feature = "game_client")]
        let staged_client_random = logic.session_view.client_random.clone();
        admit_staged_session_view(
            &mut self.game_logic.session_view,
            &mut logic.session_view,
            owns_session_camera,
        );
        #[cfg(feature = "game_client")]
        {
            logic.session_view.client_random = staged_client_random;
        }
        // Campaign maps reserve slot zero for neutral. The admitted map
        // has selected its human by now, just as on a fresh campaign start.
        let saved_local = logic
            .initial_skirmish_admission
            .as_ref()
            .and_then(|initial| initial.local_slot)
            .or_else(|| logic.local_player_id());
        #[cfg(feature = "game_client")]
        self.control_bar.discard_pending_command_clicks();
        #[cfg(feature = "game_client")]
        self.game_client.clear_pending_client_messages();
        // Retire the old world's communicator before switching name-key
        // namespaces. A hidden campaign list can otherwise outlive its map
        // and reappear instead of the restored skirmish roster.
        #[cfg(feature = "game_client")]
        if !self.runtime_host_headless && matches!(self.game_logic.game_mode(),
            crate::game_logic::GameMode::SinglePlayer | crate::game_logic::GameMode::Skirmish) {
            self.game_client.with_window_event_effects(None, |effects| {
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
        self.game_logic.movement_events.clear();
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
        self.menu_audio.reset();
        if let Some(audio) = self
            .subsystem_manager
            .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()
        {
            crate::subsystem_manager::SubsystemInterface::reset(audio)
                .map_err(|err| format!("failed to reset receiving audio before restore: {err}")).map_err(HostLoadFailure::Committed)?;
        }
        #[cfg(feature = "game_client")]
        self.game_client.retire_native_direct_audio();
        if let Some(local) = saved_local {
            self.current_player_id = local;
            self.host_match_local_player_id = Some(local);
            #[cfg(feature = "game_client")]
            self.game_client.set_local_player_id(local as i32);
        }
        #[cfg(feature = "game_client")]
        if entry == SaveLoadEntry::UserInterface && !self.runtime_host_headless {
            self.show_accepted_saved_load_screen().map_err(HostLoadFailure::Committed)?;
        }
        self.host_admit_snow_for_world();
        #[cfg(feature = "game_client")]
        self.game_client
            .bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
                &self.game_logic.world_services,
            )));
        Ok(())
    }

    fn restore_client_and_audio(
        &mut self,
        client_persist: &StagedView,
        game_client_archive: Option<&crate::save_load::snapshot::GameClientArchive>,
        pending_map_audio: super::super::native_audio_effects::PendingNativeAudio,
    ) -> Result<(), HostLoadFailure> {
        #[cfg(feature = "game_client")]
        if let Some(archive) = game_client_archive {
            let policy =
                super::super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
            let is_night = matches!(
                policy.time_of_day,
                Some(game_client::system::TimeOfDay::Night)
            );
            let (content, mut color_for_object) = self.game_logic.drawable_restore_inputs(is_night);
            let restore_result = self
                .game_client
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
        #[cfg(feature = "game_client")]
        crate::save_load::snapshot::world_runtime_persist::apply_drawable_xfer_to_client(
            &client_persist.drawable_xfer,
            &self.game_logic,
            &mut self.game_client,
        );
        #[cfg(feature = "game_client")]
        let restore_drawable_postprocess = game_client_archive.is_some();
        #[cfg(feature = "game_client")]
        if restore_drawable_postprocess {
            // XferLoad queues Module loadPostProcess until all chunks are
            // read. This Client chunk can replace the staged Drawable key.
            if !self.game_logic.restored_supply_warehouse_ids().is_empty() {
                use super::super::native_view_effects::NativeRendererViewEffects;
                let policy = super::super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
                let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
                let (_, _, drawables) = self.game_client.split_frame_snow_and_drawable_owner();
                let mut view = NativeRendererViewEffects::new(
                    self.render_pipeline.borrow_native_installed_poses(),
                    &mut self.graphics_system,
                    drawables,
                    self.host_direct_visual_world_epoch,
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
        // XferLoad registers ScriptEngine before GameClient and its
        // Drawables. The saved track is queued before permanent ambient cues.
        pending_map_audio.admit_after_restore(
            &mut self.game_logic,
            super::super::native_audio_effects::NativeAudioService::receiving(&mut self.subsystem_manager)
                .as_mut(),
        ).map_err(HostLoadFailure::Committed)?;
        #[cfg(feature = "game_client")]
        if restore_drawable_postprocess {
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
            self.game_client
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
                    &self.game_logic.session_view.camera,
                ),
                self.game_logic.session_view.camera.rotation,
                self.game_logic
                    .session_view
                    .camera
                    .rotation_registers
                    .capture(),
            )
        });
        // Queued local gestures must not target recycled IDs in the loaded world.
        self.planned_orders = Default::default();
        #[cfg(feature = "game_client")]
        {
            self.production_loops = Default::default();
        }
        #[cfg(gpui_menu_native)]
        {
            self.build_plans = Default::default();
        }
        if let Some(camera) = camera_continuation {
            self.admit_camera_continuation(camera);
            if let Some((owned, timing, registers)) = owned_camera {
                owned.admit(&mut self.game_logic.session_view.camera);
                self.game_logic.session_view.camera.rotation = timing;
                self.game_logic.session_view.camera.rotation_registers =
                    crate::presentation_frame::camera::registers::RotationRegisters::restore(
                        registers,
                    );
            }
        } else if !owns_session_camera && let Some(camera) = client_persist.camera {
            self.game_logic.session_view.target = glam::Vec3::from_array(camera.target);
        } else if !owns_session_camera && let Some(camera) = client_persist.tactical_view_camera {
            self.game_logic.session_view.target =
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
        if let Some(visual) = self.render_pipeline.native_terrain_mut() {
            if let Some(terrain_visual) = terrain_visual {
                // C++ GameState restores TerrainVisual after GameClient.
                // Map admission has already installed the authored tree types.
                let mut random = super::super::native_frame_receiver::ReceivingTreeRandom(
                    &mut self.game_logic.session_view.client_random,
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
        self.last_tick_meta = None;
        self.sim_feedback.clear();
        self.render_pipeline.set_presentation_frame(None);
        self.ensure_presentation_env_seeded().map_err(HostLoadFailure::Committed)?;
        if !has_camera_continuation {
            self.game_logic.session_view.camera.invalidate_constraints();
            (
                self.game_logic.session_view.target,
                self.game_logic.session_view.camera.camera_position,
                self.game_logic.session_view.camera.camera_zoom,
                self.game_logic.session_view.camera.native_camera,
            ) = Self::bootstrap_native_camera_for_loaded_map(
                self.game_logic.isInShellGame(),
                self.current_player_id,
                Self::startup_camera_defaults_for(&self.game_logic),
                self.last_presentation_frame.as_deref(),
            );
            self.game_logic.session_view.camera.camera_pitch_radians = 0.0;
            self.game_logic.session_view.camera.camera_yaw_radians = 0.0;
            self.game_logic
                .session_view
                .camera
                .cancel_scalar_movements();
            if let Some(camera) = client_persist.camera {
                self.game_logic.session_view.camera.camera_position =
                    glam::Vec3::from_array(camera.position);
                self.game_logic.session_view.target = glam::Vec3::from_array(camera.target);
                self.game_logic.session_view.camera.camera_zoom = camera.zoom;
                self.game_logic.session_view.camera.camera_yaw_radians = camera.angle;
                self.sync_orbit_from_camera_transform();
                if let Some(terrain) =
                    self.native_camera_terrain_height_around(self.game_logic.session_view.target)
                {
                    let camera = &mut self.game_logic.host_mut().session_view.camera;
                    camera.native_camera.admit_restored_pose_height(camera.camera_zoom, terrain);
                }
            } else if let Some(camera) = client_persist.tactical_view_camera {
                self.game_logic.session_view.target =
                    glam::Vec3::new(camera.position[0], camera.position[2], camera.position[1]);
                self.game_logic.session_view.camera.camera_yaw_radians = camera.angle;
                self.apply_camera_orbit_transform();
            }
            let (_, render_look) = self
                .game_logic
                .session_view
                .camera
                .native_camera
                .basis()
                .pose(
                    self.game_logic.session_view.target,
                    self.game_logic.session_view.camera.camera_zoom,
                    self.game_logic.session_view.camera.camera_pitch_radians,
                    self.game_logic.session_view.camera.camera_yaw_radians,
                );
            self.game_logic.session_view.camera.view_matrix = glam::Mat4::look_at_rh(
                self.game_logic.session_view.camera.camera_position,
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
        self.render_pipeline
            .queue_client_drawable_restore(client_drawables);
        if self
            .game_logic
            .session_view
            .camera
            .input_policy
            .map_parsed_game_data()
        {
            self.ui_manager.reload_options_preferences();
        }
        self.ui_manager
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
            self.game_client.campaign_manager_mut().apply_logic_chunk_state(state);
        } else {
            let manager = self.game_client.campaign_manager_mut();
            manager.set_campaign("");
            manager.clear_challenge_game_info();
        }
        self.game_logic.admit_campaign_session(needs_owner, challenge);
    }

    /// Select the only offline modes supported by the staged save restore.
    ///
    /// C++ `GameStateMap::xfer` v2 writes `TheGameLogic->getGameMode()` and
    /// load calls `setGameMode` before `startNewGame(TRUE)`. Prefer that saved
    /// mode so a skirmish save loaded from a campaign (or the reverse) rebuilds
    /// the matching player list. Network/replay modes remain rejected.
    pub(super) fn offline_restore_mode_for_save(
        active_mode: crate::game_logic::GameMode,
        save_info: &SaveGameInfo,
        saved_game_mode: Option<i32>,
    ) -> Result<crate::game_logic::GameMode, String> {
        use crate::game_logic::GameMode;

        if matches!(
            active_mode,
            GameMode::Multiplayer | GameMode::Internet | GameMode::Lan | GameMode::Replay
        ) {
            return Err("network and replay save restore is deferred".to_string());
        }

        if let Some(saved) = saved_game_mode.and_then(crate::save_load::decode_saved_game_mode) {
            return match saved {
                GameMode::SinglePlayer | GameMode::Skirmish => Ok(saved),
                GameMode::Multiplayer | GameMode::Internet | GameMode::Lan | GameMode::Replay => {
                    Err("network and replay save restore is deferred".to_string())
                }
                GameMode::Shell | GameMode::None => Self::offline_restore_mode_fallback(save_info),
            };
        }

        match active_mode {
            GameMode::SinglePlayer | GameMode::Skirmish => Ok(active_mode),
            GameMode::Shell | GameMode::None => Self::offline_restore_mode_fallback(save_info),
            GameMode::Multiplayer | GameMode::Internet | GameMode::Lan | GameMode::Replay => {
                Err("network and replay save restore is deferred".to_string())
            }
        }
    }

    fn offline_restore_mode_fallback(
        save_info: &SaveGameInfo,
    ) -> Result<crate::game_logic::GameMode, String> {
        use crate::game_logic::GameMode;
        if matches!(save_info.save_type, SaveFileType::Mission)
            || save_info.mission_number.is_some()
        {
            Ok(GameMode::SinglePlayer)
        } else {
            Ok(GameMode::Skirmish)
        }
    }

    /// Decode, map-load, and restore a save into a disposable world.
    ///
    /// C++ restores a game in the context of its saved map.  The previous Rust
    /// path restored the snapshot directly into the live world, so it could
    /// enter `InGame` with the old map's terrain/scripts or after a failed map
    /// lookup.  This helper is transactional from the caller's perspective:
    /// it never receives the live world and only returns a fully restored,
    /// exact-map world on success.
    pub(super) fn stage_saved_world_for_restore(
        save_file_manager: &mut SaveFileManager,
        slot: &str,
        active_mode: crate::game_logic::GameMode,
        map_victory_rules: Arc<crate::game_logic::victory_conditions::MapVictoryRules>,
        template_catalog: RestoreTemplateCatalog<'_>,
        weapon_catalog: &Option<generals_sim::weapon::WeaponCatalog>,
        projectile_definitions: &crate::game_logic::projectile_definitions::ProjectileDefinitions,
        ocl_application_base: &Arc<generals_sim::object_creation_list::ObjectCreationListDefinitions>,
        ai_definition_base: &game_engine::common::ini::AIData,
        production_energy_base: game_engine::common::ini::ini_game_data::ProductionEnergyRules,
        historic_damage_limit: u32,
        physics_rules_base: game_engine::common::ini::ini_game_data::PhysicsContentRules,
        terrain_definition_seed: &Arc<game_engine::common::ini::ini_terrain::TerrainTypes>,
        armor_definition_seed: Option<&Arc<generals_sim::armor::ArmorDefinitions>>,
        camera_settings: crate::presentation_frame::camera::settings::CameraSettings,
        camera_clip_policy: crate::presentation_frame::camera::clip::CameraClipPolicy,
        camera_shake_policy: crate::presentation_frame::camera::shake_rules::CameraShakePolicy,
        camera_movement_policy: crate::presentation_frame::camera::movement_rules::CameraMovementPolicy,
        camera_input_policy: crate::presentation_frame::camera::input_rules::CameraInputPolicy,
        live_services: &Arc<gamelogic::system::engine_stores::WorldServices>,
    ) -> Result<StagedRestoreWorld, RestoreStagingFailure> {
        Self::stage_saved_world_for_restore_with_native(
            save_file_manager,
            slot,
            active_mode,
            crate::save_load::CampaignMapContext::default()
                .with_base_victory_rules(map_victory_rules),
            template_catalog,
            weapon_catalog,
            projectile_definitions,
            ocl_application_base,
            ai_definition_base,
            production_energy_base,
            historic_damage_limit,
            physics_rules_base,
            terrain_definition_seed,
            armor_definition_seed,
            camera_settings,
            camera_clip_policy,
            camera_shake_policy,
            camera_movement_policy,
            camera_input_policy,
            live_services,
            None,
        )
    }

    pub(super) fn stage_saved_world_for_restore_with_native(
        save_file_manager: &mut SaveFileManager,
        slot: &str,
        active_mode: crate::game_logic::GameMode,
        campaign_context: crate::save_load::CampaignMapContext,
        template_catalog: RestoreTemplateCatalog<'_>,
        weapon_catalog: &Option<generals_sim::weapon::WeaponCatalog>,
        projectile_definitions: &crate::game_logic::projectile_definitions::ProjectileDefinitions,
        ocl_application_base: &Arc<generals_sim::object_creation_list::ObjectCreationListDefinitions>,
        ai_definition_base: &game_engine::common::ini::AIData,
        production_energy_base: game_engine::common::ini::ini_game_data::ProductionEnergyRules,
        historic_damage_limit: u32,
        physics_rules_base: game_engine::common::ini::ini_game_data::PhysicsContentRules,
        terrain_definition_seed: &Arc<game_engine::common::ini::ini_terrain::TerrainTypes>,
        armor_definition_seed: Option<&Arc<generals_sim::armor::ArmorDefinitions>>,
        camera_settings: crate::presentation_frame::camera::settings::CameraSettings,
        camera_clip_policy: crate::presentation_frame::camera::clip::CameraClipPolicy,
        camera_shake_policy: crate::presentation_frame::camera::shake_rules::CameraShakePolicy,
        camera_movement_policy: crate::presentation_frame::camera::movement_rules::CameraMovementPolicy,
        camera_input_policy: crate::presentation_frame::camera::input_rules::CameraInputPolicy,
        live_services: &Arc<gamelogic::system::engine_stores::WorldServices>,
        native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<StagedRestoreWorld, RestoreStagingFailure> {
        let crate::save_load::DecodedGameSave {
            campaign_state,
            snapshot,
            save_info,
            game_client_archive,
            terrain_visual_archive,
            particle_system_archive,
            saved_game_mode,
            map_admission_intent: _,
        } = save_file_manager
            .load_game_snapshot(slot)
            .map_err(|err| format!("{err}"))?;

        let mut staged = Self::stage_decoded_saved_world_for_restore_with_native(
            &snapshot,
            save_info,
            saved_game_mode,
            campaign_state.as_ref(),
            game_client_archive,
            terrain_visual_archive,
            particle_system_archive.as_ref(),
            slot,
            active_mode,
            campaign_context,
            template_catalog,
            weapon_catalog,
            projectile_definitions,
            ocl_application_base,
            ai_definition_base,
            production_energy_base,
            historic_damage_limit,
            physics_rules_base,
            terrain_definition_seed,
            armor_definition_seed,
            camera_settings,
            camera_clip_policy,
            camera_shake_policy,
            camera_movement_policy,
            camera_input_policy,
            live_services,
            |snapshot, staged| {
                save_file_manager
                    .restore_game_snapshot(snapshot, staged)
                    .map_err(|err| format!("{err}"))
            },
            native,
        )?;
        staged.campaign_state = campaign_state;
        Ok(staged)
    }

    /// Direct logical save admission uses the same exact-map candidate kernel
    /// as the native Engine, but has no native renderer/client receiver.
    pub(crate) fn restore_decoded_logical_save(
        manager: &mut SaveFileManager,
        slot: &str,
        decoded: crate::save_load::DecodedGameSave,
        live: &mut crate::game_logic::GameLogic,
    ) -> Result<
        (
            SaveGameInfo,
            Option<crate::save_load::snapshot::PreparedTerrainVisual>,
        ),
        String,
    > {
        manager.validate_logical_restore_admission()?;
        if let Some(error) = live.object_retirement_error() {
            return Err(error.to_string());
        }
        if live.requires_native_drawable_owner() && !live.host_objects().registered_is_empty() {
            return Err("logical-only restore cannot retire a live native Object owner".into());
        }
        if decoded.map_admission_intent == crate::save_load::save_file::MapAdmissionIntent::Mapless {
            return Self::restore_mapless_logical_save(manager, decoded, live);
        }
        let crate::save_load::DecodedGameSave {
            campaign_state,
            snapshot,
            save_info,
            saved_game_mode,
            game_client_archive,
            terrain_visual_archive,
            particle_system_archive,
            map_admission_intent: _,
        } = decoded;
        let staged = Self::stage_decoded_saved_world_for_restore(
            &snapshot,
            save_info,
            saved_game_mode,
            campaign_state.as_ref(),
            game_client_archive,
            terrain_visual_archive,
            particle_system_archive.as_ref(),
            slot,
            live.game_mode(),
            RestoreTemplateCatalog::from_world(live),
            &live.weapon_definition_base,
            &live.projectile_definitions,
            &live.ocl_application_definitions(),
            live.ai_definitions.baseline(),
            live.production_energy_baseline(),
            live.combat_system.historic_damage_limit(),
            live.physics_rules_baseline(),
            live.effective_terrain_definitions(),
            live.current_armor_definitions(),
            live.session_view.camera.settings,
            live.session_view.camera.clip_policy,
            live.session_view.camera.shake_policy,
            live.session_view.camera.movement_policy,
            live.session_view.camera.input_policy,
            &live.world_services,
            |snapshot, candidate| {
                manager
                    .restore_game_snapshot(snapshot, candidate)
                    .map_err(|error| error.to_string())
            },
        )
        .map_err(|failure| {
            if let Some(world) = failure.retained_logic {
                manager.retain_rejected_logical_world(world);
            }
            failure.reason
        })?;
        let StagedRestoreWorld {
            mut logic,
            info,
            runtime_world,
            terrain_visual,
            owns_session_camera,
            ..
        } = staged;
        if let Err(reason) = logic.finish_saved_snapshot_admission() {
            return Err(Self::reject_logical_restore_candidate(
                manager, logic, reason,
            ));
        }
        let checked = match runtime_world.preflight_native(&logic.world_services) {
            Ok(checked) => checked,
            Err(reason) => {
                return Err(Self::reject_logical_restore_candidate(
                    manager, logic, reason,
                ));
            }
        };
        // Nothing can fail beyond this boundary. No native effects are applied
        // by this logical-only API; caller owns the returned optional payload.
        if let Err(error) =
            live.destroy_all_objects_immediate_with_effects_checked(&mut Default::default())
        {
            return Err(Self::reject_logical_restore_candidate(
                manager,
                logic,
                format!("outgoing logical Object retirement: {error}"),
            ));
        }
        checked.publish_services();
        admit_staged_session_view(
            &mut live.session_view,
            &mut logic.session_view,
            owns_session_camera,
        );
        let previous = std::mem::replace(live, logic);
        drop(previous);
        live.admit_campaign_session(
            campaign_state
                .as_ref()
                .is_some_and(crate::save_load::campaign_state_requires_owner),
            campaign_state
                .as_ref()
                .is_some_and(|state| state.is_challenge),
        );
        Ok((info, terrain_visual))
    }

    /// Restores start with the receiving installation's Rank.ini, just like
    /// a fresh skirmish. Map overrides belong to the world being replaced.
    fn new_restore_world(
        live_services: &gamelogic::system::engine_stores::WorldServices,
    ) -> crate::game_logic::GameLogic {
        let mut ranks = live_services.common().ini.gameplay_defs.read().rank.clone();
        ranks.reset();
        let candidate = crate::game_logic::GameLogic::in_application(
            &live_services.common().application,
        );
        candidate.world_services.common().ini.gameplay_defs.write().rank = ranks;
        candidate
    }

    /// Existing logical-only archives may have no authored map. Their checked
    /// saved grid is legitimate logical data, not a guessed native water map.
    fn restore_mapless_logical_save(
        manager: &mut SaveFileManager,
        decoded: crate::save_load::DecodedGameSave,
        live: &mut crate::game_logic::GameLogic,
    ) -> Result<
        (
            SaveGameInfo,
            Option<crate::save_load::snapshot::PreparedTerrainVisual>,
        ),
        String,
    > {
        let chunks = crate::save_load::snapshot::player_team_chunks_from_world(&decoded.snapshot)
            .map_err(|error| error.to_string())?;
        let definition_names = chunks
            .teams
            .as_ref()
            .map(|teams| {
                teams
                    .prototypes
                    .iter()
                    .map(|prototype| prototype.team_name.clone())
                    .collect::<Vec<_>>()
            });
        let definitions = live
            .team_factory
            .detached_definition_catalog(definition_names.as_deref())?;
        let mut candidate = Self::new_restore_world(&live.world_services);
        let stage = HostRuntimeWorldStage::begin(
            &candidate.world_services,
        );
        let preparation = (|| -> Result<_, String> {
            candidate.receiving_module_content = live.receiving_module_content.clone();
            candidate.receiving_object_definitions = live.receiving_object_definitions.clone();
            candidate.receiving_template_baseline = live.receiving_template_baseline_snapshot();
            candidate.start_new_game_for_restore_in_campaign_session(
                live.game_mode(),
                decoded
                    .campaign_state
                    .as_ref()
                    .is_some_and(crate::save_load::campaign_state_requires_owner),
                decoded
                    .campaign_state
                    .as_ref()
                    .is_some_and(|state| state.is_challenge),
            )?;
            candidate.begin_saved_snapshot_admission()?;
            // The receiving loaded catalog owns name/mask allocation order; the
            // snapshot carries purchased/pending state, not UpgradeTemplate INI.
            // Clone the value-owned catalog before admitting that runtime state.
            candidate.upgrade_definitions = live.upgrade_definitions.clone();
            candidate.upgrade_definition_base = live.upgrade_definition_base.clone();
            if let Some(definitions) = &live.player_template_definitions {
                candidate.admit_player_template_definitions(definitions.clone())?;
            }
            candidate.multiplayer_definitions = live.multiplayer_definitions.clone();
            candidate.locomotor_definition_base = live.locomotor_definition_base.clone();
            candidate.locomotor_definitions = live.locomotor_definitions.clone();
            candidate.templates.extend(
                live.templates.iter().map(|(name, template)| (name.clone(), template.clone())),
            );
            candidate.weapon_definition_base = live.weapon_definition_base.clone();
            candidate.weapon_definitions = live.weapon_definition_base.clone();
            candidate.projectile_definitions = live.projectile_definitions.clone();
            candidate.seed_ocl_application_definitions(live.ocl_application_definitions());
            candidate.set_ai_definition_base(live.ai_definitions.baseline().clone());
            candidate.admit_production_energy_base(live.production_energy_baseline());
            candidate.admit_power_bar_base(live.power_bar_baseline());
            candidate.admit_body_auto_particle_baseline(live.body_auto_particle_baseline().clone());
            candidate.admit_historic_damage_limit(live.combat_system.historic_damage_limit());
            candidate.admit_sell_percentage(live.session_sell_percentage);
            candidate.admit_max_beacons_per_player(live.max_beacons_per_player);
            candidate.admit_combat_bonus_baseline(live.combat_bonus_baseline().clone());
            candidate.admit_tunnel_capacity_baseline(live.tunnel_capacity_base);
            candidate.admit_physics_rules_base(live.physics_rules_baseline())?;
            candidate.admit_body_damage_baseline(live.body_damage_baseline());
            candidate.admit_lighting_rules_base(live.lighting_rules_baseline().clone());
            candidate.admit_static_lod_level(live.current_static_lod_level());
            candidate.admit_map_tree_setting(live.current_map_tree_setting());
            candidate.admit_dynamic_debris_skip_mask(live.current_dynamic_debris_skip_mask());
            candidate.admit_terrain_road_definitions(live.terrain_road_baseline().clone())?;
            candidate
                .admit_terrain_definitions(Arc::clone(live.effective_terrain_definitions()))?;
            if let Some(catalog) = live.current_armor_definitions() {
                candidate.admit_armor_definitions(Arc::clone(catalog));
            }
            candidate.session_view.camera.settings = live.session_view.camera.settings.reset_seed();
            candidate.session_view.camera.clip_policy =
                live.session_view.camera.clip_policy.reset_seed();
            candidate.session_view.camera.shake_policy =
                live.session_view.camera.shake_policy.reset_seed();
            candidate.session_view.camera.movement_policy =
                live.session_view.camera.movement_policy.reset_seed();
            candidate.session_view.camera.input_policy =
                live.session_view.camera.input_policy.reset_seed();
            // Definitions only: IDs/order/controllers retained, mutable script
            // caches and Team instances never shared with the running factory.
            drop(
                candidate
                    .team_factory
                    .replace_for_world_boundary(definitions),
            );
            let builder = crate::save_load::SnapshotBuilder::new();
            builder
                .prepare_logical_terrain_for_restore(&decoded.snapshot, &mut candidate)
                .map_err(|error| error.to_string())?;
            let terrain = crate::save_load::snapshot::prepare_receiving_terrain_visual(
                &candidate,
                decoded.terrain_visual_archive.as_ref(),
            )
            .map_err(|error| error.to_string())?;
            // Validate the complete paired payload before object/script restore.
            manager
                .restore_game_snapshot(&decoded.snapshot, &mut candidate)
                .map_err(|error| error.to_string())?;
            candidate.select_admitted_replay_observer_local()?;
            if let Some(terrain) = &terrain {
                crate::save_load::snapshot::admit_receiving_terrain_visual(&mut candidate, terrain)
                    .map_err(|error| error.to_string())?;
            }
            let owns_camera = crate::save_load::snapshot::read_owned_session_camera(
                &decoded.snapshot,
            )
            .map_err(|error| error.to_string())?;
            candidate.finish_saved_snapshot_admission()?;
            Ok((terrain, owns_camera))
        })();
        let (terrain, owns_camera) = match preparation {
            Ok(prepared) => prepared,
            Err(reason) => {
                return Err(Self::reject_logical_restore_candidate(
                    manager, candidate, reason,
                ));
            }
        };
        let staged = stage.finish();
        let checked = match staged.preflight_native(&candidate.world_services) {
            Ok(checked) => checked,
            Err(reason) => {
                return Err(Self::reject_logical_restore_candidate(
                    manager, candidate, reason,
                ));
            }
        };
        if let Err(error) =
            live.destroy_all_objects_immediate_with_effects_checked(&mut Default::default())
        {
            return Err(Self::reject_logical_restore_candidate(
                manager,
                candidate,
                format!("outgoing logical Object retirement: {error}"),
            ));
        }
        checked.publish_services();
        admit_staged_session_view(
            &mut live.session_view,
            &mut candidate.session_view,
            owns_camera,
        );
        let previous = std::mem::replace(live, candidate);
        drop(previous);
        live.admit_campaign_session(
            decoded
                .campaign_state
                .as_ref()
                .is_some_and(crate::save_load::campaign_state_requires_owner),
            decoded
                .campaign_state
                .as_ref()
                .is_some_and(|state| state.is_challenge),
        );
        Ok((decoded.save_info, terrain))
    }

    pub(super) fn stage_decoded_saved_world_for_restore<F>(
        snapshot: &crate::save_load::WorldSnapshot,
        save_info: SaveGameInfo,
        saved_game_mode: Option<i32>,
        campaign_state: Option<&game_engine::System::CampaignManagerXferState>,
        game_client_archive: Option<crate::save_load::snapshot::GameClientArchive>,
        terrain_visual_archive: Option<crate::save_load::snapshot::TerrainVisualArchive>,
        particle_system_archive: Option<&generals_particles::archive::ParticleSystemManagerArchive>,
        slot: &str,
        active_mode: crate::game_logic::GameMode,
        template_catalog: RestoreTemplateCatalog<'_>,
        weapon_catalog: &Option<generals_sim::weapon::WeaponCatalog>,
        projectile_definitions: &crate::game_logic::projectile_definitions::ProjectileDefinitions,
        ocl_application_base: &Arc<generals_sim::object_creation_list::ObjectCreationListDefinitions>,
        ai_definition_base: &game_engine::common::ini::AIData,
        production_energy_base: game_engine::common::ini::ini_game_data::ProductionEnergyRules,
        historic_damage_limit: u32,
        physics_rules_base: game_engine::common::ini::ini_game_data::PhysicsContentRules,
        terrain_definition_seed: &Arc<game_engine::common::ini::ini_terrain::TerrainTypes>,
        armor_definition_seed: Option<&Arc<generals_sim::armor::ArmorDefinitions>>,
        camera_settings: crate::presentation_frame::camera::settings::CameraSettings,
        camera_clip_policy: crate::presentation_frame::camera::clip::CameraClipPolicy,
        camera_shake_policy: crate::presentation_frame::camera::shake_rules::CameraShakePolicy,
        camera_movement_policy: crate::presentation_frame::camera::movement_rules::CameraMovementPolicy,
        camera_input_policy: crate::presentation_frame::camera::input_rules::CameraInputPolicy,
        live_services: &Arc<gamelogic::system::engine_stores::WorldServices>,
        restore_snapshot: F,
    ) -> Result<StagedRestoreWorld, RestoreStagingFailure>
    where
        F: FnOnce(
            &crate::save_load::WorldSnapshot,
            &mut crate::game_logic::GameLogic,
        ) -> Result<(), String>,
    {
        Self::stage_decoded_saved_world_for_restore_with_native(
            snapshot,
            save_info,
            saved_game_mode,
            campaign_state,
            game_client_archive,
            terrain_visual_archive,
            particle_system_archive,
            slot,
            active_mode,
            crate::save_load::CampaignMapContext::default(),
            template_catalog,
            weapon_catalog,
            projectile_definitions,
            ocl_application_base,
            ai_definition_base,
            production_energy_base,
            historic_damage_limit,
            physics_rules_base,
            terrain_definition_seed,
            armor_definition_seed,
            camera_settings,
            camera_clip_policy,
            camera_shake_policy,
            camera_movement_policy,
            camera_input_policy,
            live_services,
            restore_snapshot,
            None,
        )
    }

    fn validate_staged_client(
        snapshot: &crate::save_load::WorldSnapshot,
        game_client_archive: Option<&crate::save_load::snapshot::GameClientArchive>,
    ) -> Result<Option<NativeCameraContinuation>, String> {
        // Decode all camera owner state before map staging can touch shared services.
        let camera_continuation =
            crate::save_load::snapshot::read_native_camera_continuation(snapshot)
                .map_err(|err| format!("{err}"))?;
        // Validate detached view data before map staging can touch shared services.
        if let Some(camera) = snapshot.world_runtime.camera() {
            camera.validate().map_err(|err| format!("{err}"))?;
        }
        if let Some(camera) = snapshot.world_runtime.tactical_view_camera {
            camera.validate().map_err(|err| format!("{err}"))?;
        }
        if let Some(archive) = game_client_archive {
            crate::save_load::snapshot::validate_game_client_archive(archive)
                .map_err(|err| format!("{err}"))?;
        }
        // Validate schema-61 HSQD before staging. The generic Player restore
        // imports it once only when CHUNK_Players predates v9.
        let _ = crate::save_load::snapshot::read_typed_control_groups(
            &snapshot.lifecycle_records,
        )
        .map_err(|err| format!("{err}"))?;
        Ok(camera_continuation)
    }

    pub(super) fn stage_decoded_saved_world_for_restore_with_native<F>(
        snapshot: &crate::save_load::WorldSnapshot,
        save_info: SaveGameInfo,
        saved_game_mode: Option<i32>,
        campaign_state: Option<&game_engine::System::CampaignManagerXferState>,
        game_client_archive: Option<crate::save_load::snapshot::GameClientArchive>,
        terrain_visual_archive: Option<crate::save_load::snapshot::TerrainVisualArchive>,
        particle_system_archive: Option<&generals_particles::archive::ParticleSystemManagerArchive>,
        slot: &str,
        active_mode: crate::game_logic::GameMode,
        campaign_context: crate::save_load::CampaignMapContext,
        template_catalog: RestoreTemplateCatalog<'_>,
        weapon_catalog: &Option<generals_sim::weapon::WeaponCatalog>,
        projectile_definitions: &crate::game_logic::projectile_definitions::ProjectileDefinitions,
        ocl_application_base: &Arc<generals_sim::object_creation_list::ObjectCreationListDefinitions>,
        ai_definition_base: &game_engine::common::ini::AIData,
        production_energy_base: game_engine::common::ini::ini_game_data::ProductionEnergyRules,
        historic_damage_limit: u32,
        physics_rules_base: game_engine::common::ini::ini_game_data::PhysicsContentRules,
        terrain_definition_seed: &Arc<game_engine::common::ini::ini_terrain::TerrainTypes>,
        armor_definition_seed: Option<&Arc<generals_sim::armor::ArmorDefinitions>>,
        camera_settings: crate::presentation_frame::camera::settings::CameraSettings,
        camera_clip_policy: crate::presentation_frame::camera::clip::CameraClipPolicy,
        camera_shake_policy: crate::presentation_frame::camera::shake_rules::CameraShakePolicy,
        camera_movement_policy: crate::presentation_frame::camera::movement_rules::CameraMovementPolicy,
        camera_input_policy: crate::presentation_frame::camera::input_rules::CameraInputPolicy,
        live_services: &Arc<gamelogic::system::engine_stores::WorldServices>,
        restore_snapshot: F,
        mut native: Option<&mut dyn crate::game_logic::NativeMapAdmission>,
    ) -> Result<StagedRestoreWorld, RestoreStagingFailure>
    where
        F: FnOnce(
            &crate::save_load::WorldSnapshot,
            &mut crate::game_logic::GameLogic,
        ) -> Result<(), String>,
    {
        let mut profile = LoadProfile::start();
        let mode = Self::offline_restore_mode_for_save(active_mode, &save_info, saved_game_mode)?;
        if mode != crate::game_logic::GameMode::Skirmish
            && (crate::save_load::snapshot::initial_skirmish::read(snapshot)
                .map_err(|error| error.to_string())?
                .is_some()
                || crate::save_load::snapshot::initial_skirmish::source(snapshot)
                    .map_err(|error| error.to_string())?
                    .is_some())
        {
            return Err("initial Skirmish admission supplied for another game mode".into());
        }
        let initial_skirmish =
            crate::save_load::snapshot::initial_skirmish::read_for_restore_with_settings(
                snapshot,
                template_catalog.player_templates.as_ref(),
                template_catalog.multiplayer_definitions.as_deref(),
            )
            .map_err(|error| error.to_string())?;
        if mode == crate::game_logic::GameMode::Skirmish {
            let initial = initial_skirmish.as_ref().ok_or("Missing saved initial SkirmishGameInfo and native resolved admission; cannot reconstruct participant definitions")?;
            initial.validate_definitions_with_settings(
                template_catalog.player_templates.as_ref(),
                template_catalog.multiplayer_definitions.as_deref(),
            )?;
        } else if initial_skirmish.is_some() {
            return Err("initial Skirmish admission supplied for another game mode".into());
        }
        let camera_continuation = Self::validate_staged_client(snapshot, game_client_archive.as_ref())?;
        // Validation above checks both halves, even for a camera with no native input.
        let owns_session_camera = snapshot.camera_continuation.is_some();
        let saved_map = save_info.map_name.trim();
        if saved_map.is_empty() || saved_map == "-" || saved_map.eq_ignore_ascii_case("unknown") {
            return Err(format!(
                "save '{slot}' has no usable saved map identity ({:?})",
                save_info.map_name
            )
            .into());
        }

        // Resolve before touching a staging GameLogic.  `load_map` permits a
        // couple of development-only maps, but a player save must name an
        // on-disk retail map; accepting a fallback here would make the restored
        // snapshot look playable while its map-specific terrain/scripts differ.
        let application_assets = template_catalog.source_world.application_assets();
        let resolved_map = if let Some(assets) = application_assets.as_ref() {
            let mut assets = lock_or_recover(assets);
            crate::game_logic::script_loader::find_owned_map_file(
                assets.archive_file_system_mut(),
                saved_map,
            )
        } else {
            // Logical worlds mount MapsZH.big on their own application.
            // Resolve before staging without borrowing a different world's mounts.
            template_catalog.source_world.with_own_services(|| {
                crate::game_logic::script_loader::find_map_file(saved_map)
            })
        }
        .ok_or_else(|| format!("saved map '{saved_map}' is unavailable"))?;
        let resolved_map = resolved_map.canonicalize().unwrap_or(resolved_map);
        let resolved_map_name = resolved_map
            .to_str()
            .ok_or_else(|| format!("saved map '{saved_map}' has a non-UTF-8 path"))?
            .to_string();

        profile.mark("saved_map_resolution");
        // The candidate owns map and snapshot state. Hold legacy Core team
        // callbacks on that candidate for the native commit preflight.
        let mut staged = Self::new_restore_world(live_services);
        if let Some(assets) = application_assets {
            staged.lend_application_assets_for_restore(assets);
        }
        let runtime_stage =
            HostRuntimeWorldStage::begin(&staged.world_services);
        // TerrainLogic::enableWaterGrid reads the receiving application's
        // authored GameData. Keep the candidate's copy detached until commit.
        let receiving_game_data = lock_or_recover(&live_services.common().system.global_data)
            .as_ref()
            .map(|data| Arc::new(parking_lot::RwLock::new(data.read().clone())));
        *lock_or_recover(&staged.world_services.common().system.global_data) = receiving_game_data;
        // C++ client/audio random streams outlive a map reload. The detached
        // candidate starts at the receiving world's current position; only a
        // successful candidate commits the draws made while rebuilding it.
        let source_view = &template_catalog.source_world.session_view;
        staged.session_view.client_random = source_view.client_random.clone();
        staged.session_view.audio_random = source_view.audio_random.clone();
        // Match the receiving application's pristine Upgrade.ini catalog before
        // GameLogic startup/reset and saved-map INI parsing. Current is reset to
        // this base, then map-owned definitions are reapplied in original order.
        staged.upgrade_definition_base = template_catalog.upgrade_definition_base.clone();
        staged.upgrade_definitions = staged.upgrade_definition_base.clone();
        if let Some(definitions) = template_catalog.locomotors {
            staged.admit_locomotor_definitions(definitions.clone())?;
        }
        if let Some(definitions) = template_catalog.player_templates {
            staged.admit_player_template_definitions(definitions.clone())?;
        }
        staged.multiplayer_definitions = template_catalog.multiplayer_definitions.clone();
        staged.seed_ocl_application_definitions(Arc::clone(ocl_application_base));
        staged.set_ai_definition_base(ai_definition_base.clone());
        staged.admit_production_energy_base(production_energy_base);
        staged.admit_power_bar_base(template_catalog.power_bar_baseline);
        staged.admit_body_auto_particle_baseline(
            template_catalog.body_auto_particle_baseline.clone(),
        );
        staged.admit_historic_damage_limit(historic_damage_limit);
        staged.admit_sell_percentage(template_catalog.session_sell_percentage);
        staged.admit_max_beacons_per_player(template_catalog.max_beacons_per_player);
        staged.admit_combat_bonus_baseline(template_catalog.combat_bonus_baseline.clone());
        staged.admit_tunnel_capacity_baseline(template_catalog.tunnel_capacity_base);
        staged.admit_physics_rules_base(physics_rules_base)?;
        staged.admit_body_damage_baseline(template_catalog.body_damage_baseline);
        staged.damage_fx_base = template_catalog.damage_fx_base.clone();
        staged.damage_fx_definitions = staged.damage_fx_base.clone();
        #[cfg(feature = "game_client")]
        if let Some(catalog) = template_catalog.fx_baseline {
            staged.admit_fx_baseline(catalog.clone());
        }
        staged.admit_lighting_rules_base(template_catalog.lighting_baseline.clone());
        staged.admit_static_lod_level(template_catalog.static_lod_level);
        staged.admit_map_tree_setting(template_catalog.use_trees);
        staged.admit_dynamic_debris_skip_mask(template_catalog.dynamic_debris_skip_mask);
        staged.admit_terrain_road_definitions(template_catalog.roads_baseline.clone())?;
        staged.admit_terrain_definitions(Arc::clone(terrain_definition_seed))?;
        if let Some(catalog) = armor_definition_seed {
            staged.admit_armor_definitions(Arc::clone(catalog));
        }
        staged.receiving_module_content = template_catalog.modules.clone();
        staged.receiving_object_definitions = template_catalog.object_definitions.clone();
        staged.receiving_template_baseline = template_catalog.baseline.map(|baseline| {
            crate::game_logic::game_logic::ReceivingTemplateBaseline::Snapshot(
                std::sync::Arc::new(baseline.clone()),
            )
        });
        staged.start_new_game_for_restore_in_campaign_session(
            mode,
            campaign_state.is_some_and(crate::save_load::campaign_state_requires_owner),
            campaign_state.is_some_and(|state| state.is_challenge),
        )?;
        staged.begin_saved_snapshot_admission()?;
        #[cfg(feature = "game_client")]
        if native.is_some() {
            staged.require_native_drawable_owner();
        }
        if let Some(initial) = &initial_skirmish {
            // The map's script tables are laid out for the recorded lineup.
            // Restore the branch's controllers only after that foundation exists.
            crate::save_load::snapshot::initial_skirmish::fork_origin(snapshot)
                .unwrap_or(initial)
                .admit(&mut staged)?;
        }
        // Detached receiving seed; no live settings change on failed load.
        staged.session_view.camera.settings = camera_settings.reset_seed();
        staged.session_view.camera.clip_policy = camera_clip_policy.reset_seed();
        staged.session_view.camera.shake_policy = camera_shake_policy.reset_seed();
        staged.session_view.camera.movement_policy = camera_movement_policy.reset_seed();
        staged.session_view.camera.input_policy = camera_input_policy.reset_seed();
        // Map object restoration needs the live INI/template catalog.  Keep
        // custom/mod templates from the source match while retaining the fresh
        // world's standard startup catalog.
        staged.templates.extend(
            template_catalog.templates.iter().map(|(name, template)| (name.clone(), template.clone())),
        );
        staged.weapon_definition_base = weapon_catalog.clone();
        staged.weapon_definitions = weapon_catalog.clone();
        staged.projectile_definitions = projectile_definitions.clone();

        profile.mark("candidate_definitions");
        // Preserve the saved logical identity in `GameLogic::map_name`; the
        // prior resolution above only proves that this exact identity maps to
        // a real on-disk retail file rather than to a development fallback.
        let definition_source = save_info.pristine_map_name.as_deref().unwrap_or(saved_map);
        let preparation = (|| -> Result<_, String> {
            let mut map_water_configuration = None;
            let mut capture_map_water = |state: &generals_sim::terrain::WaterGridState| {
                map_water_configuration = Some(state.clone());
            };
            if !staged.load_map_with_campaign_context_and_definition_source_and_water_delivery_and_native_checked(
                saved_map,
                definition_source,
                campaign_context.clone(),
                Some(&mut capture_map_water),
                native
                    .as_mut()
                    .map(|native| &mut **native as &mut dyn crate::game_logic::NativeMapAdmission),
            )? {
                return Err(format!(
                    "failed to load saved map '{saved_map}' from '{resolved_map_name}'"
                ));
            }
            if !staged.isInGame() || staged.get_current_map_name() != saved_map {
                return Err(format!(
                    "saved map '{saved_map}' did not become the active staged map"
                ));
            }

            profile.mark("saved_map_foundation");
            // Validate the companion against actual map water layout before the
            // logical snapshot can replace it. No native state is touched here.
            let terrain_visual = crate::save_load::snapshot::prepare_receiving_terrain_visual(
                &staged,
                terrain_visual_archive.as_ref(),
            )
            .map_err(|error| error.to_string())?;
            // The saved-map foundation already owns native constructor outputs.
            // Retire those exact Objects through the candidate loan before the
            // detached snapshot can replace frame/players/teams and saved IDs.
            if let Some(native) = native.as_mut() {
                staged
                    .destroy_all_objects_immediate_with_effects_checked(&mut native.effects())
                    .map_err(|error| format!("saved-map foundation retirement: {error}"))?;
            } else {
                staged
                    .destroy_all_objects_immediate_with_effects_checked(&mut Default::default())
                    .map_err(|error| format!("saved-map foundation retirement: {error}"))?;
            }
            profile.mark("foundation_retirement");
            restore_snapshot(snapshot, &mut staged)?;
            profile.mark("snapshot_restore");
            log::debug!(target: "quickload",
                "saved_frame={} restored_frame={} saved_objects={} restored_objects={}",
                snapshot.frame_number, staged.get_frame(), snapshot.objects.len(),
                staged.host_objects().registered_len());
            if let Some(native) = native.as_mut() {
                native.admit_restored_object_drawables(&mut staged, game_client_archive.as_ref())?;
                #[cfg(feature = "game_client")]
                if game_client_archive.is_none() {
                    staged.post_process_restored_supply_warehouses(&mut native.effects())?;
                }
            }
            #[cfg(feature = "game_client")]
            if let Some(archive) = particle_system_archive {
                let native = native
                    .as_mut()
                    .ok_or("particle companion requires a detached native presentation owner")?;
                let mut effects = native.effects();
                let view = effects
                    .view
                    .as_deref_mut()
                    .ok_or("particle companion requires receiving native view")?;
                let manager = view
                    .particle_systems_mut()
                    .ok_or("particle companion requires receiving particle namespace")?;
                manager
                    .admit_effective_definitions()
                    .map_err(|error| error.to_string())?;
                let receipt = manager.restore_archive(archive)?;
                staged
                    .combat_particles_mut()
                    .adopt_loaded_client_systems(manager, &receipt)?;
                staged.adopt_loaded_bone_particle_systems(manager, &receipt)?;
            }
            if let Some(prepared) = &terrain_visual {
                crate::save_load::snapshot::admit_receiving_terrain_visual(&mut staged, prepared)
                    .map_err(|error| error.to_string())?;
            }

            // Publish the restored world's height grid to this same detached
            // native owner. Water, trees, and scorches follow at native commit.
            if let Some(native) = native.as_mut() {
                native.admit_restored_heights(&staged)?;
            }

            profile.mark("restored_native_objects");
            // Snapshot restoration must not turn a successful map load into a
            // false in-game claim.  It currently restores terrain/objects but not
            // GameMode/map identity, so these checks also guard future changes.
            if !staged.isInGame() || staged.get_current_map_name() != saved_map {
                return Err(format!(
                    "saved map '{saved_map}' was lost while restoring the snapshot"
                ));
            }

            Ok((terrain_visual, map_water_configuration))
        })();
        let (terrain_visual, map_water_configuration) = match preparation {
            Ok(prepared) => prepared,
            Err(error) => {
                let cleanup = if let Some(native) = native.as_mut() {
                    staged
                        .destroy_all_objects_immediate_with_effects_checked(&mut native.effects())
                        .map_err(|failure| failure.to_string())
                        .and_then(|()| native.discard_attempt())
                } else {
                    staged
                        .destroy_all_objects_immediate_with_effects_checked(&mut Default::default())
                        .map_err(|failure| failure.to_string())
                };
                let reason = format!("{error}; staged Object cleanup={cleanup:?}");
                return Err(RestoreStagingFailure {
                    reason,
                    retained_logic: cleanup.is_err().then(|| Box::new(staged)),
                });
            }
        };

        // Collect the candidate's callback receipts for preflight.
        let runtime_world = runtime_stage.finish();
        Ok(StagedRestoreWorld {
            campaign_state: None,
            native_map: Default::default(),
            logic: staged,
            info: save_info,
            runtime_world,
            #[cfg(test)]
            shroud: snapshot.shroud.clone(),
            client_drawables: snapshot.client_drawables.clone(),
            game_client_archive,
            terrain_visual,
            map_water_configuration,
            client_persist: StagedView::from(&snapshot.world_runtime),
            camera_continuation,
            owns_session_camera,
            logic_rng_seed_words: snapshot.logic_rng_seed_words,
        })
    }
}
