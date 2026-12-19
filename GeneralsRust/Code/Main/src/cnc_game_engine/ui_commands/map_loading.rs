impl CnCGameEngine {
    /// Load the requested map or the default fallback, returning only an
    /// identity that actually reached GameLogic's successful map-load tail.
    /// `None` means neither map could be loaded and callers must not enter a
    /// match state.
    #[inline]
    pub(super) fn host_load_map_or_default(
        &mut self,
        map_name: &str,
        preloaded_chunky: Option<crate::game_logic::script_loader::OwnedChunkyMapPreload>,
    ) -> Option<String> {
        if let Err(reason) = self.rejected_native_worlds.validate_admission() {
            warn!("Cannot admit map after native failure: {reason}");
            return None;
        }

        // Wave 579/871/918/922: load_map_or_fallback residual (single authority boundary).
        // A warm residual alone is not proof that a world exists: a previous
        // failed map attempt may have been interrupted between Loading and its
        // cleanup. Skip only when the authoritative map is also playable and
        // agrees with that identity.
        if self.host_match_map_name.as_deref() == Some(map_name)
            && self.game_logic.isInGame()
            && self.game_logic.get_current_map_name() == map_name
        {
            return Some(map_name.to_string());
        }
        if let Err(error) = self.game_logic.validate_map_replacement_preflight() {
            warn!("Cannot replace outgoing map: {error}");
            return None;
        }
        // The old engine loan owns outgoing Objects; the new candidate below
        // owns only its subsequent attempt. Never discard old Client first.
        if let Err(error) = self.with_native_camera_input_effects(|world, effects, _| {
            world.destroy_all_objects_immediate_with_effects_checked(effects)
        }) {
            warn!("Cannot retire outgoing map Objects: {error}");
            return None;
        }
        // Clear stale match residuals before map identity changes.
        self.host_clear_match_residuals();
        #[cfg(feature = "game_client")]
        let active_load_screen = if self.loading_overlay_active {
            self.active_load_screen
        } else {
            None
        };
        #[cfg(feature = "game_client")]
        let mut last_load_screen_progress = None::<(f32, String)>;

        let epoch = self.next_native_world_epoch();
        // This existing direct route is intentionally non-atomic. Retire old
        // Client before the loader clears its still-valid old logical objects.
        // A failed requested+fallback load leaves an empty, unplayable world.
        #[cfg(feature = "game_client")]
        if let Err(error) = self.game_client.retire_native_drawable_world_for_replace() {
            warn!("Cannot retire previous native map before direct load: {error}");
            return None;
        }
        self.render_pipeline.invalidate_world_visual_state();
        let mut native_candidate =
            super::map_native_admission::NativeMapCandidate::with_epoch(epoch);
        #[cfg(feature = "game_client")]
        let policy =
            super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
        #[cfg(feature = "game_client")]
        let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
        #[cfg(feature = "game_client")]
        let map_text = self.game_client.ensure_game_text_store();
        #[cfg(feature = "game_client")]
        let game_client = std::cell::RefCell::new(&mut self.game_client);
        #[cfg(feature = "game_client")]
        let control_bar = &mut self.control_bar;
        #[cfg(feature = "game_client")]
        let mut rank_ui = |event| {
            super::map_native_admission::deliver_map_rank_ui(&game_client, control_bar, event)
        };
        #[cfg(feature = "game_client")]
        let (draw_services, mut load_surface) = self
            .render_pipeline
            .borrow_native_draw_services_and_load_surface();
        #[cfg(feature = "game_client")]
        let mut attempt = match native_candidate.attempt(
            draw_services,
            &mut self.graphics_system,
            self.current_player_id,
            policy,
            &mut retirement,
            super::map_native_admission::receiving_candidate_audio(&self.subsystem_manager),
        ) {
            Ok(attempt) => attempt.with_pristine_bones(self.application_assets.as_ref())
                .with_game_text(map_text)
                .with_rank_ui(&mut rank_ui),
            Err(error) => {
                warn!("Cannot lend native map admission: {error}");
                return None;
            }
        };
        #[cfg(feature = "game_client")]
        self.game_logic.require_native_drawable_owner();
        #[cfg(feature = "game_client")]
        let native = Some(&mut attempt as &mut dyn crate::game_logic::NativeMapAdmission);
        #[cfg(not(feature = "game_client"))]
        let native = None;
        #[cfg(feature = "game_client")]
        let audio_locality = self.game_logic.receiving_audio_locality_for_player(-1);
        #[cfg(feature = "game_client")]
        let audio_view = super::audio_view::CompletedAudioView::capture(&self.game_logic);
        #[cfg(feature = "game_client")]
        if let Err(error) = self.menu_audio.require_bound() {
            warn!("Native map load audio unavailable: {error}");
            return None;
        }
        #[cfg(feature = "game_client")]
        let menu_audio = &mut self.menu_audio;
        #[cfg(feature = "game_client")]
        if game_client.borrow().ui_renderer().is_none() {
            warn!("Native map load has no receiving UI renderer");
            return None;
        }
        #[cfg(gpui_menu_native)]
        let gpui_menu = &mut self.gpui_menu;
        #[cfg(gpui_menu_native)]
        let game_window = &self.window;
        #[cfg(feature = "game_client")]
        let mut present_load =
            |services: game_client::gui::load_screen::LoadScreenDrawServices<'_>| {
                #[cfg(gpui_menu_native)]
                if let (Some(menu), Some(kind)) = (gpui_menu.as_mut(), active_load_screen) {
                    if menu.native_loading.is_some() {
                        return Ok(());
                    }
                    menu.show_map_loading(game_window, services.windows, kind);
                }
                let renderer = services
                    .renderer
                    .ok_or_else(|| "native load screen has no receiving UI renderer".to_owned())?;
                let mut draw = crate::graphics::ui_render_pass::NativeUiDraw::new(
                    renderer,
                    services.windows,
                    services.display.fx().draw_facts(),
                    services.mouse,
                    services.ime,
                )
                .for_load_screen();
                load_surface.present(&mut |frame, radar| draw.flush(frame, radar))
            };
        #[cfg(feature = "game_client")]
        let mut load_screen_presentation_pump =
            game_client::gui::load_screen::LoadScreenPresentationPump::for_native(
                &mut present_load,
            );
        let requested_campaign_context = self
            .campaign_manager
            .map_context_for(map_name)
            .with_base_victory_rules(Arc::clone(&self.map_victory_rules));
        let fallback_campaign_context = self
            .campaign_manager
            .map_context_for(DEFAULT_SKIRMISH_MAP)
            .with_base_victory_rules(Arc::clone(&self.map_victory_rules));
        if let Some(preload) = preloaded_chunky {
            self.game_logic
                .install_owned_chunky_map_preload(map_name, preload);
        }
        let loaded = if self.game_logic.game_mode() == GameMode::Shell {
            self.game_logic
                .load_map_with_campaign_context_and_progress_and_native_checked(
                    map_name,
                    requested_campaign_context,
                    |_, _, _, _| Ok(()),
                    native,
                )
                .map(|accepted| accepted.then(|| map_name.to_owned()))
        } else if self.game_logic.game_mode() == GameMode::Replay {
            self.game_logic
                .load_map_with_campaign_context_and_progress_and_native_checked(
                    map_name,
                    requested_campaign_context,
                    |audio_random, audio_policy, progress, phase| {
                        #[cfg(feature = "game_client")]
                        if let Some(kind) = active_load_screen {
                            let progress = progress.clamp(0.0, 1.0);
                            let mut audio = menu_audio.lend(
                                audio_random,
                                audio_policy,
                                audio_locality,
                                audio_view,
                            );
                            let mut client = game_client.borrow_mut();
                            let (mut load_owner, _default_pump) =
                                client.split_load_screen_services(&mut audio);
                            Self::pump_cpp_load_screen_progress(
                                &mut load_screen_presentation_pump,
                                kind,
                                progress,
                                load_owner.runtime_mut(),
                            )?;
                            last_load_screen_progress = Some((progress, phase.to_string()));
                        }
                        #[cfg(not(feature = "game_client"))]
                        let _ = (progress, phase);
                        Ok(())
                    },
                    native,
                )
                .map(|accepted| accepted.then(|| map_name.to_owned()))
        } else {
            #[cfg(feature = "game_client")]
            {
                if let Some(kind) = active_load_screen {
                    self.game_logic
                        .load_map_or_fallback_with_campaign_contexts_and_progress_and_native_checked(
                            map_name,
                            DEFAULT_SKIRMISH_MAP,
                            requested_campaign_context,
                            fallback_campaign_context,
                            |audio_random, audio_policy, progress, phase| {
                                let progress = progress.clamp(0.0, 1.0);
                                let mut audio = menu_audio.lend(
                                    audio_random,
                                    audio_policy,
                                    audio_locality,
                                    audio_view,
                                );
                                let mut client = game_client.borrow_mut();
                                let (mut load_owner, _default_pump) =
                                    client.split_load_screen_services(&mut audio);
                                Self::pump_cpp_load_screen_progress(
                                    &mut load_screen_presentation_pump,
                                    kind,
                                    progress,
                                    load_owner.runtime_mut(),
                                )?;
                                last_load_screen_progress = Some((progress, phase.to_string()));
                                Ok(())
                            },
                            native,
                        )
                } else {
                    self.game_logic
                        .load_map_or_fallback_with_campaign_contexts_and_progress_and_native_checked(
                            map_name,
                            DEFAULT_SKIRMISH_MAP,
                            requested_campaign_context,
                            fallback_campaign_context,
                            |_, _, _, _| Ok(()),
                            native,
                        )
                }
            }
            #[cfg(not(feature = "game_client"))]
            {
                self.game_logic
                    .load_map_or_fallback_with_campaign_contexts_and_progress_and_native_checked(
                        map_name,
                        DEFAULT_SKIRMISH_MAP,
                        requested_campaign_context,
                        fallback_campaign_context,
                        |_, _, _, _| Ok(()),
                        native,
                    )
            }
        };

        let loaded = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                // The loader already attempted ordered logical/native cleanup.
                // Never replay failed destructor callbacks through raw discard.
                #[cfg(feature = "game_client")]
                drop(attempt);
                if !native_candidate.retirement_complete() {
                    self.rejected_native_worlds
                        .retain(None, native_candidate, error.clone());
                }
                warn!("Direct native map admission failed: {error}");
                return None;
            }
        };
        #[cfg(feature = "game_client")]
        drop(attempt);
        #[cfg(feature = "game_client")]
        drop(rank_ui);
        #[cfg(feature = "game_client")]
        drop(game_client);

        #[cfg(feature = "game_client")]
        drop(load_screen_presentation_pump);
        #[cfg(feature = "game_client")]
        drop(present_load);
        #[cfg(feature = "game_client")]
        drop(load_surface);

        #[cfg(feature = "game_client")]
        if let Some((progress, phase)) = last_load_screen_progress {
            // The map callback has already updated and drawn the .wnd screen.
            // Only synchronize host-owned status after releasing the mutable
            // GameLogic borrow; calling update_shell_loading_progress here
            // would issue a duplicate final frame pump.
            self.startup_last_reported_progress = progress;
            if !phase.trim().is_empty() {
                self.startup_loading_phase = phase;
            }
        }

        let Some(loaded) = loaded else {
            warn!(
                "Failed to load requested map '{}' and fallback '{}'",
                map_name, DEFAULT_SKIRMISH_MAP
            );
            return None;
        };
        // The new logical world is now authoritative. Prime exact source W3D
        // topology before a post-load combat tick can accept a shot; failure
        // remains cache-miss/one-barrel fail-closed rather than doing I/O from
        // `Weapon::privateFireWeapon`'s Rust equivalent.
        self.prewarm_host_weapon_barrel_topologies_for_loaded_world();
        // The old native world was retired before this in-place load.
        // Move the successfully admitted candidate owners into the receiver,
        // then commit their reserved identity. Failure cannot restore the old
        // logical world; this direct route is intentionally non-atomic.
        #[cfg(feature = "game_client")]
        let pending_audio = match native_candidate
            .install_owned_worlds(&mut self.game_client, &mut self.render_pipeline)
        {
            Ok(audio) => audio,
            Err((error, mut rejected)) => {
                let cleanup = (|| -> Result<(), String> {
                    use crate::game_logic::NativeMapAdmission;
                    let policy = super::native_view_effects::receiving_native_drawable_policy_for(
                        &self.game_logic,
                    );
                    let mut retirement =
                        game_client::core::game_client::NativeParticleRetirementService;
                    let mut attempt = rejected
                        .attempt(
                            self.render_pipeline.borrow_native_draw_services(),
                            &mut self.graphics_system,
                            self.current_player_id,
                            policy,
                            &mut retirement,
                            super::map_native_admission::receiving_candidate_audio(
                                &self.subsystem_manager,
                            ),
                        )?
                        .with_pristine_bones(self.application_assets.as_ref());
                    self.game_logic
                        .destroy_all_objects_immediate_with_effects_checked(&mut attempt.effects())
                        .map_err(|error| error.to_string())?;
                    attempt.discard_attempt()
                })();
                if let Err(reason) = &cleanup {
                    self.rejected_native_worlds
                        .retain(None, rejected, reason.clone());
                }
                warn!("Cannot install direct native map: {error}; cleanup={cleanup:?}");
                return None;
            }
        };
        #[cfg(not(feature = "game_client"))]
        let pending_audio = native_candidate.install_visuals(&mut self.render_pipeline);
        self.commit_native_world_epoch(epoch);
        if let Err(error) = pending_audio.admit_to_live(
            super::native_audio_effects::NativeAudioService::receiving(&mut self.subsystem_manager)
                .as_mut(),
        ) {
            // This existing direct loader is non-atomic: the world is already
            // installed. Surface a terminal admission failure; do not claim a
            // successful map result or discard its concrete diagnostic.
            error!("Cannot complete direct native map audio admission: {error}");
            return None;
        }
        self.invalidate_presentation_terrain_cache();
        if loaded != map_name {
            warn!(
                "Failed to load requested map '{}'; loaded fallback '{}'",
                map_name, loaded
            );
        }
        self.host_match_map_name = Some(loaded.clone());
        self.host_stamp_sim_timing_residuals();
        Some(loaded)
    }

    pub(super) fn host_center_camera_and_request_focus(
        &mut self,
        world_pos: glam::Vec3,
    ) -> glam::Vec3 {
        self.host_player_look_at(world_pos);
        if matches!(self.current_state, GameState::InGame | GameState::Paused) {
            self.update_mouse_world_position();
            self.sync_context_mouse_cursor();
        }
        self.game_logic.session_view.target
    }

    /// Wave 577: host start-new-game residual with faction team (optional skirmish AI).
    #[inline]
    pub(super) fn host_start_new_game_with_faction(
        &mut self,
        mode: crate::game_logic::GameMode,
        faction_team: crate::game_logic::Team,
        setup_skirmish_ai: bool,
    ) -> Result<(), String> {
        self.host_start_new_game_with_faction_in_session(
            mode,
            faction_team,
            setup_skirmish_ai,
            false,
            false,
        )
    }

    pub(super) fn host_start_new_game_with_faction_in_session(
        &mut self,
        mode: crate::game_logic::GameMode,
        faction_team: crate::game_logic::Team,
        setup_skirmish_ai: bool,
        is_campaign: bool,
        is_challenge: bool,
    ) -> Result<(), String> {
        // Wave 577/871/921/933: start_new_game via session-control authority.
        // Clear prior match residuals; stamp mode/team immediately for peels.
        self.host_clear_match_residuals();
        let player_id = self.current_player_id;
        let op = crate::game_logic::SessionControlOp::StartNewGameInCampaignSession {
            mode,
            player_id,
            faction_team,
            setup_skirmish_ai,
            player_template: None,
            is_campaign,
            is_challenge,
        };
        if !self.with_native_camera_input_effects(|world, effects, _| {
            world.apply_session_control_op_with_effects(op, effects)
        })? {
            return Err("Faction session startup was rejected".into());
        }
        self.host_match_game_mode = Some(mode);
        self.host_match_local_team = Some(faction_team);
        self.host_match_local_player_id = Some(self.current_player_id);
        self.host_stamp_sim_timing_residuals();
        Ok(())
    }

    /// Start a Campaign/Challenge session from its exact C++ PlayerTemplate.
    ///
    /// This intentionally has a separate authority payload from the legacy
    /// Team-only helper above: no-template skirmish/runtime callers therefore
    /// cannot inherit a stale selected General.
    #[inline]
    pub(super) fn host_start_new_game_with_player_template(
        &mut self,
        mode: crate::game_logic::GameMode,
        faction_team: crate::game_logic::Team,
        player_template: crate::game_logic::PlayerTemplateIdentity,
        is_challenge: bool,
    ) -> Result<bool, String> {
        self.host_clear_match_residuals();
        let player_id = self.current_player_id;
        let op = crate::game_logic::SessionControlOp::StartNewGameInCampaignSession {
            mode,
            player_id,
            player_template: Some(player_template),
            faction_team,
            setup_skirmish_ai: false,
            is_campaign: true,
            is_challenge,
        };
        let accepted = self.with_native_camera_input_effects(|world, effects, _| {
            world.apply_session_control_op_with_effects(op, effects)
        })?;
        if !accepted || self
            .game_logic
            .player_template_identity(player_id)
            .is_none()
        {
            // The identity was generation/index validated before this call,
            // but the Common store is still checked at the GameLogic boundary.
            // Do not let a late invalidation proceed into map load as a generic
            // base-faction match.
            log::error!(
                "Rejecting host Campaign/Challenge start: PlayerTemplate binding for player {} did not survive session reset",
                player_id
            );
            return Ok(false);
        }
        self.host_match_game_mode = Some(mode);
        self.host_match_local_team = Some(faction_team);
        self.host_match_local_player_id = Some(self.current_player_id);
        self.host_stamp_sim_timing_residuals();
        Ok(true)
    }
}
