impl CnCGameEngine {
    pub(super) fn update_minimap_viewport(&self, ui_state: &mut GameUIState) {
        // Prefer last_presentation_frame.world_bounds_vec3 via presentation_world_bounds.
        // Boot residual without a frame still uses host GameLogic bounds.
        let (world_min, world_max) = self.presentation_world_bounds();
        let world_extent_x = (world_max.x - world_min.x).max(1.0);
        let world_extent_z = (world_max.z - world_min.z).max(1.0);

        let Some(corners) = self.tactical_view_box_world_corners() else {
            return;
        };

        let mut norm = [crate::ui::UiPos2::ZERO; 4];
        let mut min_x = f32::MAX;
        let mut max_x = f32::MIN;
        let mut min_y = f32::MAX;
        let mut max_y = f32::MIN;
        for (index, world) in corners.iter().enumerate() {
            let nx = ((world.x - world_min.x) / world_extent_x).clamp(0.0, 1.0);
            let ny = ((world.z - world_min.z) / world_extent_z).clamp(0.0, 1.0);
            norm[index] = crate::ui::UiPos2::new(nx, ny);
            min_x = min_x.min(nx);
            max_x = max_x.max(nx);
            min_y = min_y.min(ny);
            max_y = max_y.max(ny);
        }

        ui_state.minimap_view_box = norm;
        ui_state.minimap_viewport = crate::ui::normalized_minimap_rect(min_x, min_y, max_x, max_y);
    }

    /// C++ `W3DRadar::reconstructViewBox` / `View::getScreenCornerWorldPointsAtZ`:
    /// unproject the tactical view's four screen corners onto the terrain plane.
    /// Order is UL, UR, LR, LL so the radar box rotates with camera yaw.
    fn tactical_view_box_world_corners(&self) -> Option<[glam::Vec3; 4]> {
        crate::graphics::radar_view::RadarCamera::capture(
            &self.game_logic.session_view,
            self.game_logic.radar().terrain_average_z(),
        )
        .corners()
    }

    /// Process UI events emitted by UIManager and apply to engine/game state.
    pub(super) fn process_ui_events(&mut self) -> Result<(), String> {
        while !self.is_quitting()
            && let Some(event) = self.ui_manager.pop_event()
        {
            if ui_event_requires_gameplay_input(&event) && !self.lookat_input_enabled() {
                debug!("discarded gameplay UI event while input is disabled");
                continue;
            }
            match event {
                UIEvent::StartGame {
                    mode,
                    faction,
                    map,
                    skirmish,
                } => {
                    self.start_game_from_ui(HostStartRequest::without_player_template(
                        mode, faction, map, skirmish,
                    ))?;
                }
                UIEvent::LoadGame(slot) => {
                    if slot == "quicksave" {
                        self.quick_load_from_hotkey("UI quick-load");
                    } else {
                        #[cfg(gpui_menu_native)]
                        if self.queue_gpui_restore(&slot, None) {
                            break;
                        }
                        let _ = self.load_game_from_ui(&slot);
                    }
                }
                UIEvent::SaveGame { slot, display_name } => {
                    if slot == "quicksave" {
                        self.quick_save_from_hotkey("UI quick-save");
                    } else {
                        let _ = self.save_game_from_ui(&slot, &display_name);
                    }
                }
                UIEvent::RestartMission => {
                    self.restart_mission_from_ui()?;
                }
                UIEvent::PlayGuiClick => {
                    #[cfg(feature = "game_client")]
                    self.with_receiving_menu_effects(|effects| {
                        effects.play_menu_audio("GUIClick");
                    })?;
                    #[cfg(not(feature = "game_client"))]
                    self.queue_receiving_audio_event(crate::game_logic::AudioEventRequest::new("GUIClick"));
                }
                UIEvent::TogglePause => {
                    self.toggle_pause()?;
                }
                UIEvent::ExitToMenu => {
                    info!("UI requested exit to menu");
                    self.return_to_main_menu_after_match()?;
                }
                UIEvent::ExitGame => {
                    info!("UI requested exit");
                    self.request_state_change(GameState::Exiting);
                }
                UIEvent::ChangeScreen(screen) => {
                    if screen == Screen::Loading
                        && matches!(self.current_state, GameState::Menu | GameState::Loading)
                    {
                        self.ensure_shell_loading_overlay()?;
                        self.update_shell_loading_progress(0.0, Some("Loading assets..."))?;
                        self.ui_manager.suspend_for_shell_overlay();
                        self.set_runtime_ui_state_projection(Screen::Loading);
                        continue;
                    }

                    if self.current_state == GameState::Menu && screen.is_shell_owned_pregame() {
                        self.route_shell_owned_screen_change(screen)?;
                        continue;
                    }

                    self.ui_manager.transition_to_screen(screen);
                    match screen {
                        Screen::MainMenu => self.set_runtime_ui_state_projection(Screen::MainMenu),
                        Screen::Loading => self.set_runtime_ui_state_projection(Screen::Loading),
                        Screen::GameHUD => self.set_runtime_ui_state_projection(Screen::GameHUD),
                        Screen::PauseMenu => {
                            self.set_runtime_ui_state_projection(Screen::PauseMenu)
                        }
                        Screen::Victory => self.set_runtime_ui_state_projection(Screen::Victory),
                        _ => {}
                    }
                }
                UIEvent::FocusCamera(world_pos) => {
                    // C++ HUD/minimap lookAt — cancel scripted rotate/path/lock.
                    self.host_player_look_at(world_pos);
                }
                UIEvent::QueueUnitProduction {
                    template_name,
                    quantity,
                } => {
                    // C++ ControlBar: Shift queues five; Ctrl queues to factory max residual.
                    let mut qty = quantity.max(1);
                    let shift = self.keys_pressed.contains(&Key::Named(NamedKey::Shift));
                    let ctrl = self.keys_pressed.contains(&Key::Named(NamedKey::Control));
                    if ctrl {
                        qty = 9; // DEFAULT_PRODUCTION_QUEUE_LIMIT residual fill
                    } else if shift {
                        qty = qty.saturating_mul(5).max(5);
                    }
                    self.queue_unit_production_from_ui(&template_name, qty);
                }
                UIEvent::CancelUnitProduction {
                    template_name,
                    production_id,
                    queue_index,
                } => {
                    self.cancel_unit_production_from_ui(&template_name, production_id, queue_index);
                }
                UIEvent::CancelUpgradeProduction {
                    upgrade_name,
                    production_id,
                    queue_index,
                } => {
                    self.cancel_upgrade_production_from_ui(
                        &upgrade_name,
                        production_id,
                        queue_index,
                    );
                }
                UIEvent::IssueCommand { command_name } => {
                    self.issue_named_command_from_ui(&command_name);
                }
                UIEvent::BeginStructurePlacement { template_name } => {
                    self.begin_structure_placement_from_ui(&template_name);
                }
                UIEvent::PlaceStructureAt {
                    template_name,
                    location,
                } => {
                    self.place_structure_from_ui(&template_name, location);
                }
                UIEvent::CancelStructurePlacement => {
                    self.cancel_structure_placement_from_ui();
                }
                UIEvent::ShowOptions => {
                    // Retail OPTIONS residual from pause menu / shell.
                    if matches!(self.current_state, GameState::InGame) {
                        self.request_state_change(GameState::Paused);
                    }
                    self.ui_manager
                        .transition_to_screen(crate::ui::Screen::Options);
                    info!("UI requested options menu residual");
                }
                UIEvent::SettingsChanged => {
                    if let Some(v) = self.ui_manager.options_bool("game.show_health_bars") {
                        self.show_health_bars = v;
                        self.game_hud_mut().set_show_selection_health(v);
                        info!("Settings: show_health_bars={v}");
                    }
                    if let Some(v) = self.ui_manager.options_bool("game.show_fps") {
                        self.show_fps = v;
                        info!("Settings: show_fps={v}");
                    }
                }
            }
        }
        Ok(())
    }

    /// C++ ControlBar production cameo → QueueUnitCreate residual.
    /// Route the frozen presentation snapshot to the sole host gameplay HUD.

    /// C++ TheEva residual → chat EVA lines when honesty counters advance.
    pub(super) fn sync_eva_messages_from_logic(&mut self) {
        // Prefer presentation-frozen EVA counters when a frame is installed
        // (no live GameLogic dual-read mid-HUD apply).
        if let Some(pres) = self.last_presentation_frame.clone() {
            self.sync_eva_messages_from_presentation(&pres);
            return;
        }
        // Wave 583: boot residual EVA counters via helper bundle.
        let (lp, funds, base, ally) = self.boot_eva_counter_bundle_from_host();
        self.sync_eva_messages_from_host_counts(lp, funds, base, ally);
    }

    pub(super) fn sync_eva_messages_from_presentation(
        &mut self,
        pres: &crate::presentation_frame::PresentationFrame,
    ) {
        // Wave 536/537: EvaAlert first (full matrix). Classic counter path runs after and
        // only fills gaps when no matching alert advanced last_* this frame (no double chat).
        self.apply_presentation_eva_alerts(pres);
        self.sync_eva_messages_from_host_counts(
            pres.eva_low_power_count,
            pres.eva_insufficient_funds_count,
            pres.eva_base_under_attack_count,
            pres.eva_ally_under_attack_count,
        );
    }

    /// Wave 536/537: map presentation `EvaAlert` names onto chat/HUD and GameClient Eva.
    ///
    /// Names arrive as `EVA_` + C++ `TheEvaMessageNames` token from `host_eva_log`.
    /// Client `EvaMessage::from_name` expects table tokens (`LOWPOWER`, …).
    /// Wave 538/539: presentation-only radar ping + GUIMessageReceived SFX.
    /// Fail-closed: does not dual-write GameLogic mid-frame.
    /// Wave 606: via `host_notify_presentation_ui_message`.
    pub(super) fn notify_presentation_ui_message(&mut self, message: &str) {
        // Wave 606: thin wrapper — presentation UI notify via host helper.
        self.host_notify_presentation_ui_message(message);
    }

    /// Wave 606: host presentation UI message residual.
    ///
    /// Wave 536/537/538/539: presentation-only radar ping + GUIMessageReceived SFX.
    /// Fail-closed: does not dual-write GameLogic mid-frame.
    pub(super) fn host_notify_presentation_ui_message(&mut self, message: &str) {
        // Wave 606: host presentation UI notify residual.
        self.game_hud_mut()
            .add_radar_message(message, None, crate::ui::RadarPingKind::Generic);
        let req =
            crate::game_logic::AudioEventRequest::new("GUIMessageReceived").with_priority(150);
        self.queue_receiving_audio_event(req);
    }

    /// Wave 566/603: boot residual radar + GUIMessageReceived via host GameLogic.
    /// Presentation freeze must use `notify_presentation_ui_message` instead
    /// (no mid-frame GameLogic dual-write).
    pub(super) fn notify_boot_ui_message(
        &mut self,
        message: &str,
        team: Option<crate::game_logic::Team>,
    ) {
        // Wave 603: thin wrapper.
        self.host_notify_boot_ui_message(message, team);
    }

    /// Wave 603: host boot UI message residual (radar queue + GUIMessageReceived).
    pub(super) fn host_notify_boot_ui_message(
        &mut self,
        message: &str,
        team: Option<crate::game_logic::Team>,
    ) {
        // Wave 603/869/900: always route through presentation UI residual
        // (HUD radar + audio subsystem) — no GameLogic dual-write.
        let _ = team;
        self.host_notify_presentation_ui_message(message);
    }

    /// Retired dual-path residual: presentation events map to AudioManager via
    /// `PresentationFrame::dispatch_audio_events_direct`. Kept for call-site
    /// source tests; no-op so engine SFX does not double-play.
    /// Retired dual-path residual: presentation events map to AudioManager via
    /// `PresentationFrame::dispatch_audio_events_direct`. No-op so engine SFX
    /// does not double-play construction/production/upgrade cues.
    pub(super) fn play_presentation_event_sfx(
        &mut self,
        _frame: &crate::presentation_frame::PresentationFrame,
    ) {
        let _ = self;
    }

    pub(super) fn apply_presentation_to_huds(
        &mut self,
        pres: &crate::presentation_frame::PresentationFrame,
        selection: Vec<crate::ui::UnitDisplayInfo>,
    ) {
        // One HUD receives each snapshot apply; events are applied once per LogicFrame.
        // Resources/minimap/selection re-sync every render; events apply once
        // per LogicFrame inside apply_events_to_game_hud (same freeze is reused).
        let world_epoch = self.host_direct_visual_world_epoch;
        self.game_hud_mut().prepare_presentation_world(world_epoch);
        pres.apply_to_game_hud_with_selection(self.game_hud_mut(), selection);
    }
}
