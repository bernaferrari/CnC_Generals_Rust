use super::*;

#[cfg(all(any(test, feature = "internal"), feature = "game_client"))]
use crate::lock_or_recover;

impl CnCGameEngine {
    #[cfg(feature = "game_client")]
    pub(super) fn admit_pending_native_terrain_trees(&mut self) {
        let (mut poses, terrain) = self.render_pipeline.borrow_native_installed_poses_and_terrain();
        if let Some(terrain) = terrain {
            let mut random = super::super::native_frame_receiver::ReceivingTreeRandom(
                &mut self.game_logic.session_view.client_random,
            );
            poses.admit_pending_native_trees(terrain, &mut random);
        }
    }

    pub(in crate::cnc_game_engine) fn host_save_game_authority(
        &mut self,
        slot: &str,
        save_info: &SaveGameInfo,
    ) -> Result<(), String> {
        // DrawEvents marks chirps once before saving. Rendering sends immutable
        // receipts; admit them to this session before serializing soundPlayed.
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
            super::super::run_loop::admit_radar_presentations(
                &mut self.game_logic,
                ui.take_radar_acknowledgments(),
            );
        }
        // C++ Drawable transform changes have already registered trees when
        // save runs. Finish the receiving queue even before the first draw.
        #[cfg(feature = "game_client")]
        self.admit_pending_native_terrain_trees();
        // Wave 928: single save authority boundary.
        // Capture the renderer-owned Drawable companion at the same host
        // authority boundary as the logical snapshot.  The pipeline method
        // is renderer-local and immutable here; an empty/unresolved cache is
        // intentionally a valid fail-closed companion.
        let camera = crate::save_load::snapshot::CameraPersist {
            angle: self.game_logic.session_view.camera.camera_yaw_radians,
            position: self
                .game_logic
                .session_view
                .camera
                .camera_position
                .to_array(),
            target: self.game_logic.session_view.target.to_array(),
            zoom: self.game_logic.session_view.camera.camera_zoom,
        };
        let client_save = crate::save_load::snapshot::ClientSaveState {
            camera: Some(camera),
            camera_continuation: Some(self.capture_native_camera_continuation()?),
            control_groups: None,
        };
        let visual_world = gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
            &self.game_logic.world_services,
        ));
        let client_drawables = self
            .render_pipeline
            .capture_client_drawable_snapshot(&visual_world);
        let save_path = self.save_file_manager.get_save_path(slot);
        #[cfg(feature = "game_client")]
        let native_terrain = self.render_pipeline.native_terrain();
        #[cfg(feature = "game_client")]
        let result = self
            .save_file_manager
            .save(
                crate::save_load::SaveRequest::new(slot, &self.game_logic, save_info)
                    .with_client_drawables(client_drawables)
                    .with_session_state(client_save)
                    .with_client(&mut self.game_client)
                    .with_terrain(native_terrain),
            )
            .map_err(|e| format!("{e}"));
        #[cfg(not(feature = "game_client"))]
        let result = self
            .save_file_manager
            .save(
                crate::save_load::SaveRequest::new(slot, &self.game_logic, save_info)
                    .with_client_drawables(client_drawables)
                    .with_session_state(client_save),
            )
            .map_err(|error| error.to_string());
        // C++ GameState::saveGame (GameState.cpp:547-597): HUD
        // GUI:GameSaveComplete on success; MessageBoxOk(GUI:Error,
        // GUI:ErrorSavingGame) after a write failure.
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        if result.is_ok() {
            self.publish_save_preview(&save_path, save_info);
            #[cfg(gpui_menu_native)]
            self.save_pending_plans(&save_path, save_info.save_date);
        }
        self.surface_save_game_ui_feedback(&save_path, &result);
        result
    }

    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_save_campaign_checkpoint(
        &mut self,
        checkpoint: game_client::gui::campaign_launch_host_bridge::CampaignCheckpoint,
    ) -> bool {
        let (path, result) = self.save_file_manager.save_campaign_checkpoint(
            &checkpoint.next_map,
            &checkpoint.description,
            &checkpoint.state,
        );
        let result = result.map_err(|error| error.to_string());
        if let Err(error) = &result {
            log::warn!("Mission checkpoint failed for '{}': {error}", path.display());
        }
        self.surface_save_game_ui_feedback(&path, &result);
        result.is_ok()
    }

    /// C++ `GameState::saveGame` user feedback (`GameState.cpp:547-597`).
    fn surface_save_game_ui_feedback(
        &mut self,
        save_path: &std::path::Path,
        result: &Result<(), String>,
    ) {
        #[cfg(feature = "game_client")]
        match result {
            Ok(()) => {
                let message = self.receiving_game_text("GUI:GameSaveComplete").0;
                self.game_client
                    .push_hud_message_at(message, self.game_logic.get_frame());
            }
            Err(_) => {
                let filepath = save_path.display().to_string();
                let template = self.receiving_game_text("GUI:ErrorSavingGame").0;
                let body = if template.contains("%s") {
                    template.replacen("%s", &filepath, 1)
                } else {
                    format!("{template} {filepath}")
                };
                if self.game_client.host_presents_startup() {
                    self.game_client.push_hud_message_at(body, self.game_logic.get_frame());
                    return;
                }
                let title = self.receiving_game_text("GUI:Error").0;
                let facts = self.receiving_menu_world_facts();
                self.game_client
                    .with_window_event_effects(Some(facts), |effects| {
                        effects.with_manager(|manager, effects| {
                            game_client::gui::message_box_ok(&title, &body, None, manager, effects)
                        });
                    });
            }
        }
        #[cfg(not(feature = "game_client"))]
        let _ = (save_path, result);
    }

    /// Wave 928: single load authority boundary.
    pub(in crate::cnc_game_engine) fn host_load_game_authority(
        &mut self,
        slot: &str,
    ) -> Result<SaveGameInfo, HostLoadFailure> {
        self.host_try_load_game_authority(slot, SaveLoadEntry::Authority)
    }

    pub(super) fn validate_staged_native_fade(
        logic: &crate::game_logic::GameLogic,
    ) -> Result<(), HostLoadFailure> {
        logic.script_interpreter().ok_or_else(|| HostLoadFailure::Staging(
            "Cannot freeze restored native camera fade: receiving interpreter is unavailable or lent".into(),
        ))?;
        Ok(())
    }

    fn host_try_load_game_authority(
        &mut self,
        slot: &str,
        entry: SaveLoadEntry,
    ) -> Result<SaveGameInfo, HostLoadFailure> {
        let save_info = self
            .save_file_manager
            .get_save_info(slot)
            .map_err(|err| HostLoadFailure::Staging(format!("{err}")))?;
        if save_info.save_type == SaveFileType::Mission {
            return self
                .host_restart_mission_from_save(slot, save_info)
                .map_err(HostLoadFailure::Staging);
        }
        let campaign_context = self
            .campaign_manager
            .map_context_for(&save_info.map_name)
            .with_base_victory_rules(Arc::clone(&self.map_victory_rules));

        // Keep the current world untouched until the save metadata, exact map,
        // and snapshot all restore successfully in a staging world.
        // CHUNK_Campaign stays with the staged archive; apply only after commit so
        // a failed load cannot leave half-applied campaign on the live match
        // (C++ GameState.cpp:695-712 clearGameData).
        self.rejected_native_worlds
            .validate_admission()
            .map_err(HostLoadFailure::Staging)?;
        let active_mode = self.game_logic.game_mode();
        let template_catalog = self.game_logic.templates.clone();

        #[cfg(feature = "game_client")]
        let staged_result = (|| -> Result<StagedRestoreWorld, String> {
            use crate::game_logic::NativeMapAdmission;
            let policy =
                super::super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
            let mut candidate = super::super::map_native_admission::NativeMapCandidate::with_epoch(
                self.next_native_world_epoch(),
            );
            let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
            let mut attempt = candidate
                .attempt(
                    self.render_pipeline.borrow_native_draw_services(),
                    &mut self.graphics_system,
                    self.current_player_id,
                    policy,
                    &mut retirement,
                    super::super::map_native_admission::receiving_candidate_audio(&self.subsystem_manager),
                )?
                .with_pristine_bones(self.application_assets.as_ref());
            let result = Self::stage_saved_world_for_restore_with_native(
                &mut self.save_file_manager,
                slot,
                active_mode,
                campaign_context.clone(),
                RestoreTemplateCatalog {
                    templates: &template_catalog,
                    ..RestoreTemplateCatalog::from_world(&self.game_logic)
                },
                &self.game_logic.weapon_definition_base,
                &self.game_logic.projectile_definitions,
                &self.game_logic.ocl_application_definitions(),
                self.game_logic.ai_definitions.baseline(),
                self.game_logic.production_energy_baseline(),
                self.game_logic.combat_system.historic_damage_limit(),
                self.game_logic.physics_rules_baseline(),
                self.game_logic.effective_terrain_definitions(),
                self.game_logic.current_armor_definitions(),
                self.game_logic.session_view.camera.settings,
                self.game_logic.session_view.camera.clip_policy,
                self.game_logic.session_view.camera.shake_policy,
                self.game_logic.session_view.camera.movement_policy,
                self.game_logic.session_view.camera.input_policy,
                &self.game_logic.world_services,
                Some(&mut attempt),
            );
            // Staging errors retire/discard before their logical owner drops;
            // do not replay an already failed candidate destructor here.
            drop(attempt);
            let mut staged = match result {
                Ok(staged) => staged,
                Err(failure) => return Err(self.retain_staging_failure(failure, candidate)),
            };
            staged.native_map = candidate;
            Ok(staged)
        })();
        #[cfg(not(feature = "game_client"))]
        let staged_result = Self::stage_saved_world_for_restore_with_native(
            &mut self.save_file_manager,
            slot,
            active_mode,
            campaign_context,
            RestoreTemplateCatalog {
                templates: &template_catalog,
                ..RestoreTemplateCatalog::from_world(&self.game_logic)
            },
            &self.game_logic.weapon_definition_base,
            &self.game_logic.projectile_definitions,
            &self.game_logic.ocl_application_definitions(),
            self.game_logic.ai_definitions.baseline(),
            self.game_logic.production_energy_baseline(),
            self.game_logic.combat_system.historic_damage_limit(),
            self.game_logic.physics_rules_baseline(),
            self.game_logic.effective_terrain_definitions(),
            self.game_logic.current_armor_definitions(),
            self.game_logic.session_view.camera.settings,
            self.game_logic.session_view.camera.clip_policy,
            self.game_logic.session_view.camera.shake_policy,
            self.game_logic.session_view.camera.movement_policy,
            self.game_logic.session_view.camera.input_policy,
            &self.game_logic.world_services,
            None,
        )
        .map_err(|failure| self.retain_staging_failure(failure, Default::default()));
        let staged = match staged_result {
            Ok(staged) => staged,
            Err(err) => {
                return Err(HostLoadFailure::Staging(err));
            }
        };

        let mut staged = staged;
        if let Err(failure) = Self::validate_staged_native_fade(&staged.logic) {
            if let Err(cleanup) =
                self.reject_receiving_world_candidate(staged.logic, staged.native_map)
            {
                return Err(HostLoadFailure::Staging(format!(
                    "{failure:?}; rejecting saved native candidate: {cleanup}"
                )));
            }
            return Err(failure);
        }
        #[cfg(feature = "game_client")]
        if let Some(state) = staged.campaign_state.as_ref() {
            if let Err(reason) = self
                .game_client
                .campaign_manager()
                .validate_logic_chunk_state(state)
            {
                if let Err(cleanup) =
                    self.reject_receiving_world_candidate(staged.logic, staged.native_map)
                {
                    return Err(HostLoadFailure::Staging(format!(
                        "{reason}; rejecting campaign candidate: {cleanup}"
                    )));
                }
                return Err(HostLoadFailure::Staging(reason));
            }
        }
        #[cfg(not(feature = "game_client"))]
        if staged
            .campaign_state
            .as_ref()
            .is_some_and(crate::save_load::campaign_state_requires_owner)
        {
            let reason = "campaign save requires a receiving campaign owner".to_string();
            if let Err(cleanup) =
                self.reject_receiving_world_candidate(staged.logic, staged.native_map)
            {
                return Err(HostLoadFailure::Staging(format!(
                    "{reason}; rejecting campaign candidate: {cleanup}"
                )));
            }
            return Err(HostLoadFailure::Staging(reason));
        }
        let save_info = staged.info.clone();
        if let Err(err) = self.host_replace_staged_restore_world(staged, entry) {
            return Err(HostLoadFailure::Committed(err));
        }
        #[cfg(feature = "game_client")]
        {
            let source = self.game_logic.map_definition_source.as_deref()
                .unwrap_or_else(|| self.game_logic.get_current_map_name());
            let contents = self.game_logic.read_receiving_map_text(source);
            game_client::core::GameClient::admit_map_text_to_store_from_contents(
                self.game_client.game_text_store(),
                contents.as_deref(),
            );
        }
        info!(
            "Game loaded successfully from slot '{}' on map '{}'",
            slot,
            self.game_logic.get_current_map_name()
        );
        Ok(save_info)
    }

    /// C++ `GameState::loadGame` user feedback (`GameState.cpp:695-712`).
    fn surface_load_game_ui_feedback(&mut self, save_path: &std::path::Path) {
        #[cfg(feature = "game_client")]
        {
            #[cfg(gpui_menu_native)]
            let save_path = if self.gpui_menu.as_ref().is_some_and(|host| host.restore.is_some()) {
                save_path.file_name().map(std::path::Path::new).unwrap_or(save_path)
            } else {
                save_path
            };
            let filepath = save_path.display().to_string();
            let (title, body) = crate::save_load::format_error_loading_game(&filepath, |key| {
                self.receiving_game_text(key).0
            });
            let facts = self.receiving_menu_world_facts();
            self.game_client
                .with_window_event_effects(Some(facts), |effects| {
                    effects.with_manager(|manager, effects| {
                        game_client::gui::message_box_ok(&title, &body, None, manager, effects)
                    });
                });
        }
        #[cfg(not(feature = "game_client"))]
        let _ = save_path;
    }

    /// C++ `GameState::loadGame` (`GameState.cpp:706-742`) for
    /// `SAVE_FILE_TYPE_MISSION`: xfer CHUNK_Campaign, InitRandom(0),
    /// pendingFile = mission map, MSG_NEW_GAME(GAME_SINGLE_PLAYER,
    /// TheCampaignManager->getGameDifficulty(), getRankPoints()).
    fn host_restart_mission_from_save(
        &mut self,
        slot: &str,
        mut save_info: SaveGameInfo,
    ) -> Result<SaveGameInfo, String> {
        let mut rank_points = 0;
        let mut is_campaign_session = false;
        let mut is_challenge_session = false;
        if let Ok(state) = self.save_file_manager.read_campaign_state(slot) {
            #[cfg(not(feature = "game_client"))]
            if crate::save_load::campaign_state_requires_owner(&state) {
                return Err("mission campaign save requires a receiving campaign owner".into());
            }
            #[cfg(feature = "game_client")]
            self.game_client
                .campaign_manager()
                .validate_logic_chunk_state(&state)?;
            save_info.difficulty = match state.difficulty {
                0 => GameDifficulty::Easy,
                2 => GameDifficulty::Hard,
                _ => GameDifficulty::Medium,
            };
            if !state.campaign.is_empty() {
                save_info.campaign_side = Some(state.campaign.clone());
            }
            rank_points = state.rank_points;
            is_campaign_session = crate::save_load::campaign_state_requires_owner(&state);
            is_challenge_session = state.is_challenge;
            #[cfg(feature = "game_client")]
            self.game_client
                .campaign_manager_mut()
                .apply_logic_chunk_state(state);
        }
        #[cfg(feature = "game_client")]
        {
            self.game_logic.seed_fx_random(0);
            self.game_client
                .particle_systems_mut()
                .seed_presentation_random(0);
        }
        self.host_game_logic_mut().set_logic_random_seed(0);
        {
            let mut global = game_engine::common::global_data::write();
            global.pending_file = save_info.map_name.clone();
        }
        let difficulty = match save_info.difficulty {
            GameDifficulty::Easy => 0,
            GameDifficulty::Medium => 1,
            GameDifficulty::Hard => 2,
        };
        #[cfg(feature = "game_client")]
        {
            let msg = self
                .game_client
                .message_stream_mut()
                .append_message(game_engine::common::message_stream::GameMessageType::NewGame);
            msg.append_integer_argument(0);
            msg.append_integer_argument(difficulty);
            msg.append_integer_argument(rank_points);
        }
        #[cfg(not(feature = "game_client"))]
        if let Ok(mut stream) = game_engine::common::message_stream::get_message_stream().write() {
            let msg = stream
                .append_message(game_engine::common::message_stream::GameMessageType::NewGame);
            msg.append_integer_argument(0); // GAME_SINGLE_PLAYER
            msg.append_integer_argument(difficulty);
            msg.append_integer_argument(rank_points);
        }
        let faction = save_info
            .campaign_side
            .clone()
            .filter(|side| !side.trim().is_empty())
            .unwrap_or_else(|| "USA".to_string());
        let mut request = HostStartRequest::without_player_template(
            crate::game_logic::GameMode::SinglePlayer,
            faction,
            save_info.map_name.clone(),
            None,
        );
        request.is_campaign_session = is_campaign_session;
        request.is_challenge_session = is_challenge_session;
        self.start_game_from_ui(request)?;
        info!(
            "Mission save '{}' restarts map '{}' instead of restoring mid-world",
            save_info.filename, save_info.map_name
        );
        Ok(save_info)
    }

    /// Wave 928: single skirmish-config authority boundary.
    #[inline]
    pub(in crate::cnc_game_engine) fn host_apply_skirmish_config_authority(
        &mut self,
        config: &crate::skirmish_config::SkirmishMatchConfig,
    ) -> Result<(), String> {
        // Wave 928: single skirmish-config authority boundary.

        self.with_native_camera_effects(|world, effects| {
            crate::skirmish_config::apply_skirmish_config_for_mode_with_effects(
                world,
                config,
                crate::game_logic::GameMode::Skirmish,
                effects,
            )
        })?;
        // GameInfo's explicit local slot may be a later human. Commands and
        // presentation must use the player admitted by this receiving world.
        if let Some(local) = self.game_logic.local_player_id() {
            self.current_player_id = local;
        }
        Ok(())
    }

    #[cfg(all(any(test, feature = "internal"), feature = "game_client"))]
    pub(in crate::cnc_game_engine) fn probe_skirmish_local_command_owner(&mut self) -> Result<(), String> {
        // Exercise the actual native admission boundary, not a second selector.
        game_engine::common::ini::ensure_player_templates_loaded();
        let store = game_engine::common::rts::player_template::get_player_template_store();
        let usa = store
            .find_template_index("FactionAmerica")
            .ok_or("missing FactionAmerica template")? as i32;
        let gla = store
            .find_template_index("FactionGLA")
            .ok_or("missing FactionGLA template")? as i32;
        drop(store);
        {
            let setup_handle = self.game_client.skirmish_setup();

            let mut setup = lock_or_recover(&setup_handle);
            setup.set_selected_map("Lone Eagle".into());
            let gi = setup.lobby_mut();
            gi.reset();
            gi.set_map("Lone Eagle".into());
            gi.set_seed(713);
            gi.set_starting_cash(19000);
            for (i, tpl, ip) in [(0, usa, 1), (1, gla, 2)] {
                let slot = gi
                    .get_slot_mut(i)
                    .ok_or_else(|| format!("missing skirmish slot {i}"))?;
                slot.set_state(
                    game_client::gui::skirmish_setup::SlotState::Player,
                    format!("Owner Human {i}"),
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
        let config = crate::skirmish_config::config_from_client_skirmish_setup_with_definitions(
            &lock_or_recover(&self.game_client.skirmish_setup()),
            None,
            self.game_logic.player_template_definitions.as_ref(),
            self.game_logic.multiplayer_definitions.as_deref().ok_or("receiving world has no multiplayer settings")?,
        )
            .ok_or("actual two-human Client setup did not produce a native configuration")?;
        self.current_player_id = 0;
        self.host_apply_skirmish_config_authority(&config)?;
        assert_eq!(self.game_logic.local_player_id(), Some(1));
        assert_eq!(
            self.current_player_id, 1,
            "Engine command owner follows admitted local slot"
        );
        let direct = crate::skirmish_config::golden_skirmish_config("Lone Eagle");
        self.host_apply_skirmish_config_authority(&direct)?;
        assert_eq!(self.game_logic.local_player_id(), Some(0));
        assert_eq!(
            self.current_player_id, 0,
            "direct native local admission remains unchanged"
        );
        Ok(())
    }

    pub(in crate::cnc_game_engine) fn host_quick_save_from_hotkey(&mut self, source: &str) {
        // Wave 611: host residual helper.
        // Prefer presentation game_mode residual when installed.
        let mode = self.presentation_or_live_game_mode();
        if !matches!(mode, GameMode::SinglePlayer | GameMode::Skirmish) {
            info!(
                "{} ignored: quick save is only available in single-player or skirmish (mode={:?})",
                source, mode
            );
            return;
        }

        info!("{} requested quick save", source);
        let save_info = self.build_save_info(
            "quicksave",
            "Quick Save",
            "Quick Save",
            SaveFileType::QuickSave,
        );

        if let Err(err) = self.host_save_game_authority("quicksave", &save_info) {
            warn!("Quick save failed for 'quicksave': {}", err);
        } else {
            info!("Quick save stored in slot 'quicksave'");
        }
    }

    pub(in crate::cnc_game_engine) fn quick_load_from_hotkey(&mut self, source: &str) {
        let restore_screen = match self.current_state {
            GameState::Paused => Some(Screen::PauseMenu),
            GameState::InGame => Some(Screen::GameHUD),
            _ => None,
        };
        // Prefer presentation game_mode residual when installed.
        let mode = self.presentation_or_live_game_mode();
        if !matches!(mode, GameMode::SinglePlayer | GameMode::Skirmish) {
            info!(
                "{} ignored: quick load is only available in single-player or skirmish (mode={:?})",
                source, mode
            );
            if self.ui_manager.current_screen() == Some(Screen::Loading) {
                if let Some(screen) = restore_screen {
                    self.ui_manager.transition_to_screen(screen);
                }
            }
            return;
        }

        if !self.save_file_manager.save_exists("quicksave") {
            warn!(
                "{} requested quick load, but no 'quicksave' slot exists",
                source
            );
            if self.ui_manager.current_screen() == Some(Screen::Loading) {
                if let Some(screen) = restore_screen {
                    self.ui_manager.transition_to_screen(screen);
                }
            }
            return;
        }

        info!("{} requested quick load from slot 'quicksave'", source);
        #[cfg(gpui_menu_native)]
        if self.queue_gpui_restore("quicksave", None) {
            return;
        }
        let _ = self.load_game_from_ui("quicksave");
    }

    /// Wave 611: via `host_save_game_from_ui`.
    pub(in crate::cnc_game_engine) fn save_game_from_ui(&mut self, slot: &str, display_name: &str) -> Result<(), String> {
        // Wave 611: thin wrapper — residual via host helper.
        self.host_save_game_from_ui(slot, display_name)
    }

    pub(in crate::cnc_game_engine) fn host_save_game_from_ui(&mut self, slot: &str, display_name: &str) -> Result<(), String> {
        // Wave 611: host residual helper.
        let slot = slot.trim();
        if slot.is_empty() {
            return Err("save slot is empty".into());
        }

        // C++ GameState::missionSave uses GUI:MissionSave. PopupSaveLoad
        // setEditDescription never invents "Save {slot}".
        let description = if display_name.trim().is_empty() {
            self.default_ui_save_description(&self.presentation_or_boot_map_name())
        } else {
            display_name.to_string()
        };
        let save_info =
            self.build_save_info(slot, &description, &description, SaveFileType::Normal);

        let result = self.host_save_game_authority(slot, &save_info);
        if let Err(err) = &result {
            warn!("Save failed for '{}': {}", slot, err);
        } else {
            info!("Saved game to slot '{}'", slot);
        }
        result
    }

    /// Empty UI names: `GUI:MissionSave` while a campaign is live, else
    /// C++ `setEditDescription` map-leaf / campaign+number.
    pub(in crate::cnc_game_engine) fn default_ui_save_description(&mut self, map_name: &str) -> String {
        #[cfg(feature = "game_client")]
        let campaign_state = Some(
            self.game_client
                .campaign_manager()
                .capture_logic_chunk_state(),
        );
        #[cfg(not(feature = "game_client"))]
        let campaign_state = None;
        let mission = crate::save_load::current_mission_save_description(
            campaign_state.as_ref(),
            |key| self.receiving_game_text(key),
        );
        if !mission.is_empty() && !mission.contains("MISSING:") {
            return mission;
        }
        crate::save_load::default_save_edit_description(map_name, campaign_state.as_ref())
    }

    /// Wave 611: via `host_load_game_from_ui`.
    pub(in crate::cnc_game_engine) fn load_game_from_ui(&mut self, slot: &str) -> Result<(), String> {
        self.host_load_game_from_ui(slot)
    }

    /// A staged load has not changed the live world until
    /// `host_replace_game_logic` succeeds.  Failed staging must therefore
    /// return an active match to its prior UI state rather than calling the
    /// match-reset/menu path, which would discard its renderer/presentation
    /// state despite the failed transaction.
    pub(super) fn staged_load_failure_return_state(prior_state: GameState) -> GameState {
        match prior_state {
            GameState::InGame | GameState::Paused => prior_state,
            _ => GameState::Menu,
        }
    }

    // Shared by the actual UI load path and its native main-thread regression.
    pub(super) fn host_handle_load_failure(
        &mut self,
        slot: &str,
        prior_state: GameState,
        failure: HostLoadFailure,
    ) -> Result<(), String> {
        let committed = failure.requires_match_reset();
        let err = failure.into_message();
        warn!("Load failed for '{}': {}", slot, err);
        if let Some(retirement) = self.game_logic.object_retirement_error() {
            // Retain the failed outgoing session/native owner pair. Earlier
            // destructor callbacks may already have completed; no reset/retry.
            error!("Load left an unrecoverable native owner: {retirement}");
            self.transition_to_state(GameState::Exiting)?;
            return Err(err);
        }
        if committed && self.rejected_native_worlds.validate_admission().is_err() {
            // Detached failed owners prohibit subsystem reset too. A staging
            // rejection may preserve its healthy old world; after committed
            // failure that rollback is no longer guaranteed.
            error!("Load cannot reset while a failed native candidate remains retained");
            self.transition_to_state(GameState::Exiting)?;
            return Err(err);
        }
        if committed {
            // C++ GameState::loadGame clears GameLogic data and resets
            // GameEngine on a post-process failure. The staged Rust
            // path can preserve an old match before commit, but once
            // a nested Drawable Xfer fails it must not expose the
            // partly installed world as a playable InGame state.
            self.return_to_main_menu_after_match()?;
        } else {
            let return_state = Self::staged_load_failure_return_state(prior_state);
            if self.current_state != return_state {
                self.transition_to_state(return_state)?;
            }
        }
        // C++ GameState.cpp:695-712 resets the engine before showing
        // GUI:ErrorLoadingGame. A committed failure's menu teardown
        // would otherwise destroy a dialog created beforehand.
        let save_path = self.save_file_manager.get_save_path(slot);
        self.surface_load_game_ui_feedback(&save_path);
        Err(err)
    }

    pub(in crate::cnc_game_engine) fn host_load_game_from_ui(&mut self, slot: &str) -> Result<(), String> {
        // Wave 611: host residual helper.
        let slot = slot.trim();
        if slot.is_empty() {
            return Err("empty save slot".into());
        }

        // Detached archive/map validation leaves the live UI and mixer in
        // place. The accepted swap chooses the loading screen from the save.
        let prior_state = self.current_state;

        // Headless host residual: skip load-screen SFX / GPU rebinds that block the
        // control loop for many seconds after snapshot restore.
        let headless_host = self.runtime_host_headless;

        match self.host_try_load_game_authority(slot, SaveLoadEntry::UserInterface) {
            Ok(save_info) => {
                self.autosave_clock.resumed(&self.save_file_manager.get_save_path(slot));
                #[cfg(gpui_menu_native)]
                self.restore_pending_plans(&self.save_file_manager.get_save_path(slot), save_info.save_date);
                // A camera continuation includes the physical keys held at
                // capture (e.g. Ctrl+S). Their releases belong to the old
                // session. Only live UI loads discard that keyboard state.
                if !headless_host {
                    self.keys_pressed.clear();
                    #[cfg(feature = "game_client")]
                    self.game_client.reset_keyboard_keys();
                }
                if self.pending_match_start.is_some() {
                    // Mission save posted MSG_NEW_GAME and parked startNewGame.
                    // Stay on Loading so complete_parked_match_start loads the
                    // next map clean instead of installing a mid-world snapshot.
                    info!(
                        "Mission save '{}' queued a fresh start on '{}'",
                        slot, save_info.map_name
                    );
                    return Ok(());
                }
                info!(
                    "Loaded save '{}' (map={}, name={})",
                    slot, save_info.map_name, save_info.display_name
                );

                // The staged authority has installed a freshly decoded map.
                // Drop every prior presentation/residual snapshot before the
                // first post-load frame so UI, terrain, and WGPU cannot retain
                // the map that was active before the load attempt.
                let loaded_map_name = self.game_logic.get_current_map_name().to_string();
                // The staging authority has already validated this world. Keep
                // its authoritative mode so clearing stale presentation state
                // cannot turn a successfully restored offline match into an
                // unclassified session. Failed staged loads return before this
                // point and preserve the prior active world instead.
                let loaded_match_mode = self.game_logic.game_mode();
                self.host_clear_match_residuals();
                self.host_match_game_mode = Some(loaded_match_mode);
                self.host_match_map_name = Some(loaded_map_name.clone());
                if !loaded_map_name.trim().is_empty() {
                    self.application_map_fallback = Some(loaded_map_name.clone());
                }
                self.last_presentation_frame = None;
                self.last_tick_meta = None;
                self.sim_feedback.clear();
                self.last_ui_state = None;
                self.render_pipeline.set_presentation_frame(None);

                self.host_set_paused(false);
                self.match_over = false;
                self.victory_summary = None;
                self.selected_objects.clear();

                if !headless_host {
                    // Wave 455: seed presentation env then apply presentation-only heightmap/skybox hints.
                    // Wave 455: seed presentation env then apply presentation-only hints.
                    self.ensure_presentation_env_seeded()?;
                    Self::apply_heightmap_hint(&mut self.render_pipeline);
                    Self::apply_skybox_hint(&mut self.render_pipeline);
                    self.ensure_presentation_env_seeded()?;
                    Self::sync_render_terrain_visual(
                        &mut self.game_logic,
                        &mut self.render_pipeline,
                        &self.graphics_system,
                        &self.application_assets,
                        loaded_map_name.as_str(),
                    );
                    if let Err(err) = self.reinitialize_minimap_renderer() {
                        warn!(
                            "Failed to reinitialize minimap renderer after load: {}",
                            err
                        );
                    }
                    self.ensure_presentation_env_seeded()?;
                    Self::apply_map_lighting(&mut self.graphics_system, &mut self.render_pipeline);
                }

                // Seed presentation before first InGame render (units/HUD identity).
                self.seed_presentation_after_match_start()?;
                self.transition_to_state(GameState::InGame)?;
                Ok(())
            }
            Err(failure) => self.host_handle_load_failure(slot, prior_state, failure),
        }
    }
}
