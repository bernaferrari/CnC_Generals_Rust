//! Native replay notifications finish synchronously on their receiving engine.
use super::*;
use game_client::gui::callbacks::replay_menu::ingress::ReplayMenuReceiver;

// QuitMenu.cpp:175-226 captures the mission before clearGameData(false).
// Continue and Load can replace the world without a matching shell NewGame.
// Capture the pristine map and selected side from this world, even if a
// different campaign or Challenge was previously launched in this process.
fn mission_restart_request(
    world: &crate::game_logic::GameLogic,
    fps: i32,
    challenge_cash: Option<u32>,
) -> Result<HostStartRequest, String> {
    let map = world
        .scenario.map_load.map_definition_source
        .as_deref()
        .filter(|source| !source.trim().is_empty())
        .unwrap_or_else(|| world.get_current_map_name());
    if map.trim().is_empty() {
        return Err("Restart Mission requires a source map".into());
    }
    let local = world
        .local_player_id()
        .ok_or("Restart Mission requires a local player")?;
    let template = world.player_template_identity(local).cloned();
    let team = world
        .player_team(local)
        .ok_or("Restart Mission requires a local faction")?;
    let challenge = world.is_challenge_session();
    if challenge && template.as_ref().and_then(|t| t.template_index).is_none() {
        return Err("Restart Mission lost the selected Challenge general".into());
    }
    let mut request = HostStartRequest::without_player_template(
        GameMode::SinglePlayer,
        team.get_name().to_owned(),
        map.to_owned(),
        None,
    );
    request.player_template = template;
    request.is_campaign_session = world.has_campaign_session();
    request.is_challenge_session = challenge;
    request.game_info_starting_cash = if challenge { challenge_cash } else { None };
    Ok(with_restart_dispatch(
        world,
        fps,
        request,
        gamelogic::system::game_logic::GAME_SINGLE_PLAYER,
    ))
}

// The last shell launch can belong to a completely different game after Load.
// Use the original match setup, never the embedded save map or surviving units.
pub(super) fn skirmish_restart_request(
    world: &crate::game_logic::GameLogic,
    fps: i32,
) -> Result<HostStartRequest, String> {
    let initial = world
        .definitions.player_setup.initial_skirmish_admission
        .as_deref()
        .ok_or("Restart requires the original skirmish setup")?;
    initial.validate()?;
    let mut config = initial.config.clone();
    let faction = config
        .slots
        .iter()
        .find(|slot| Some(slot.slot_index as u32) == initial.local_slot)
        .map(|slot| slot.faction.clone())
        .unwrap_or_else(|| crate::skirmish_config::local_faction_from_config(&config));
    if let Some(info) = &initial.source {
        config.source_game_info =
            Some((info.clone(), initial.local_slot.map_or(-1, |id| id as i32)));
    }
    let mut request = HostStartRequest::without_player_template(
        GameMode::Skirmish,
        faction,
        config.map.clone(),
        Some(config),
    );
    // Native archives can preserve the client selection without a complete
    // original GameInfo. Do not fabricate that record for a later save.
    if initial.local_slot_from_client && initial.source.is_none() {
        request.restart_local_slot = initial.local_slot;
    }
    Ok(with_restart_dispatch(
        world,
        fps,
        request,
        gamelogic::system::game_logic::GAME_SKIRMISH,
    ))
}

fn with_restart_dispatch(
    world: &crate::game_logic::GameLogic,
    fps: i32,
    mut request: HostStartRequest,
    game_mode_code: i32,
) -> HostStartRequest {
    let difficulty_code = world.score_screen_session_difficulty().unwrap_or(1);
    request.difficulty_code = Some(difficulty_code);
    request.recorder_dispatch = Some(StartupNewGameDispatch {
        game_mode_code,
        game_mode: request.mode,
        difficulty_code,
        difficulty: CnCGameEngine::legacy_game_difficulty_from_new_game_code(difficulty_code),
        rank_points: world.rank_points_to_add_at_game_start(),
        max_fps: Some(fps),
    });
    request
}

impl CnCGameEngine {
    pub(super) fn receiving_replay_menu_inputs(
        &mut self,
    ) -> game_client::gui::shell::replay_menu::ReplayMenuInputs {
        let (inputs, replay_extension, last_replay_filename) = {
            let recorder = self.game_logic.timing.replay_pending.recorder_owned();
            (
                recorder
                    .owner_inputs()
                    .expect("receiving Recorder inputs")
                    .clone(),
                recorder.replay_extension().to_owned(),
                recorder.last_replay_filename().to_owned(),
            )
        };
        let version = game_engine::common::version::get_version();
        let map_cache = self.ensure_receiving_map_cache();
        game_client::gui::shell::replay_menu::ReplayMenuInputs {
            replay_directory: inputs.replay_directory.clone(),
            replay_extension,
            last_replay_filename,
            current_version: version.get_unicode_version(),
            current_version_number: version.get_version_number(),
            current_exe_crc: inputs.exe_crc,
            current_ini_crc: inputs.ini_crc,
            metadata: self.shell.replay_menu_metadata.clone(),
            map_cache,
        }
    }

    /// Complete application content/localization admission only. Ordinary world
    /// reset/save replacement retains this snapshot because definitions/text
    /// have not changed. Any future runtime reload must use this same boundary.
    pub(super) fn admit_replay_menu_application_metadata(&mut self) {
        self.shell.replay_menu_metadata =
            game_client::gui::shell::replay_menu::ReplayMenuMetadataPolicy::capture_application();
        self.configure_receiving_replay_menu();
    }

    pub(super) fn configure_receiving_replay_menu(&mut self) {
        let inputs = self.receiving_replay_menu_inputs();
        self.control.game_client
            .window_manager_owner()
            .with_manager(|manager| manager.configure_replay_menu_owned(inputs));
    }

    pub(super) fn initialize_receiving_replay_controls(&mut self) {
        let hidden = self
            .game_logic
            .timing.replay_pending
            .initialize_replay_controls_owned();
        self.control.game_client.admit_replay_control_visibility(hidden);
    }

    /// Same source message-stream phase used by EOF/stop, not an end-frame effect queue.
    pub(super) fn dispatch_receiving_recorder_lifecycle(&mut self) -> Result<bool, String> {
        let messages = self
            .game_logic
            .timing.replay_pending
            .take_lifecycle_messages_owned();
        let handled = !messages.is_empty();
        for message in messages {
            if matches!(
                message.get_type(),
                game_engine::common::message_stream::GameMessageType::ClearGameData
            ) {
                let show_score = !matches!(
                    self.game_logic.game_mode(),
                    GameMode::Shell | GameMode::None
                );
                self.clear_receiving_game_data(true)?;
                if self.is_quitting() {
                    return Ok(handled);
                }
                // The clear already reset the receiving world. Do not reset
                // again and destroy the source score/shell windows.
                self.transition_to_state(GameState::Menu)?;
                if show_score {
                    self.set_runtime_host_ui_screen_override(Some("ScoreScreen"));
                }
                continue;
            }
            let Some(dispatch) = Self::startup_new_game_dispatch_from_message(&message) else {
                continue;
            };
            // A menu drain between fixed ticks defers every lifecycle message,
            // not only the Recorder's. Those starts own their map and lobby.
            if dispatch.game_mode != GameMode::Replay {
                self.prepare_receiving_source_new_game(&message)?;
                if self.is_quitting() {
                    return Ok(handled);
                }
                continue;
            }
            let Some(request) = self.receiving_recorded_start_request(dispatch) else {
                continue;
            };
            self.host_start_game_from_ui(request)?;
            if self.is_quitting() {
                return Ok(handled);
            }
        }
        Ok(handled)
    }
}

impl ReplayMenuReceiver for CnCGameEngine {
    fn confirm_older(
        &mut self,
        playback: game_client::gui::callbacks::replay_menu::ingress::ReplayPlayback,
    ) -> Result<(), String> {
        self.with_receiving_menu_effects(|effects| {
            effects.with_manager(|manager, effects| {
                game_client::gui::callbacks::message_box::message_box_replay_confirmation(
                    playback, manager, effects,
                )
            })
        })?;
        Ok(())
    }
    fn no_selection(&mut self) -> Result<(), String> {
        let title = self.receiving_game_text("GUI:NoFileSelected").0;
        let body = self.receiving_game_text("GUI:PleaseSelectAFile").0;
        self.with_receiving_menu_effects(|effects| {
            effects.with_manager(|manager, effects| {
                let _ = game_client::gui::callbacks::message_box::message_box_ok(
                    &title, &body, None, manager, effects,
                );
            })
        })?;
        Ok(())
    }
    fn confirm_restart(&mut self) -> Result<(), String> {
        self.with_receiving_menu_effects(|effects| {
            effects.with_manager(|manager, effects| {
                game_client::gui::callbacks::message_box::message_box_restart_confirmation(
                    manager, effects,
                )
            })
        })?;
        Ok(())
    }

    fn version_differs(&mut self, filename: &str) -> bool {
        self.game_logic
            .timing.replay_pending
            .replay_version_differs_owned(filename.to_owned())
            .unwrap_or(false)
    }

    fn playback_file(&mut self, filename: String) -> Result<(), String> {
        self.require_native_world_boundary("Recorder playback")
            .map_err(|error| error.to_string())?;
        // Filename survives actual clear/reset; no Recorder/world borrow crosses it.
        let in_game = self.game_logic.game_mode() != GameMode::None;
        let admission = self
            .game_logic
            .timing.replay_pending
            .prepare_playback_owned(filename, in_game);
        if admission.requires_clear() && !self.clear_receiving_game_data(true)? {
            return Err("Replay source clear failed on receiving native world".into());
        }
        match self.game_logic.admit_prepared_replay_owned(admission) {
            Ok((true, seed)) => {
                if let Some(seed) = seed {
                    self.control.game_client.seed_presentation_random(seed);
                    self.control.game_client
                        .particle_systems_mut()
                        .seed_presentation_random(seed);
                }
                // C++ playbackFile appends NewGame to the message stream. Leave it
                // pending until the receiving client/message phase: the native WND
                // continuation must hide its source parent before NewGame starts.
            }
            // The native library remains open on failure. The authored WND
            // continuation still hides its source parent in either case.
            Ok((false, _)) if self.control.game_client.host_presents_startup() && self.transition.current_state == GameState::Menu => {
                return Err("This replay could not be opened. The recording may be incomplete.".into());
            }
            Err(error) if self.control.game_client.host_presents_startup() && self.transition.current_state == GameState::Menu => {
                return Err(format!("Could not open replay: {error}"));
            }
            Ok((false, _)) => warn!("Replay header rejected after receiving clear"),
            Err(error) => warn!("Replay admission failed after receiving clear: {error}"),
        }
        // WND continuation hides the captured source parent after both success/error.
        Ok(())
    }

    fn restart(&mut self) -> Result<(), String> {
        self.require_native_world_boundary("Recorder restart")
            .map_err(|error| error.to_string())?;
        self.with_receiving_menu_effects(|effects| {
            game_client::gui::callbacks::quit_menu::destroy_quit_menu(effects)
        })?;
        let filename = self
            .game_logic
            .timing.replay_pending
            .recorder_owned()
            .get_current_replay_filename()
            .to_owned();
        let restart = match (filename.is_empty(), self.game_logic.game_mode()) {
            (true, GameMode::Skirmish) => Some(skirmish_restart_request(
                &self.game_logic,
                self.clock.fps_limiter.rate(),
            )?),
            (true, GameMode::SinglePlayer) => Some(mission_restart_request(
                &self.game_logic,
                self.clock.fps_limiter.rate(),
                self.control.game_client
                    .campaign_manager()
                    .challenge_game_info()
                    .map(|info| info.starting_cash),
            )?),
            _ => None,
        };
        // Validate before stopping the recorder or clearing the current world.
        let restart = restart
            .map(|request| {
                let dispatch = request
                    .recorder_dispatch
                    .ok_or("Restart requires a captured NewGame dispatch")?;
                Ok::<_, String>((request, dispatch))
            })
            .transpose()?;
        let identity = self.last_new_game_identity();
        if self
            .game_logic
            .timing.replay_pending
            .recorder_owned()
            .is_recording()
        {
            self.game_logic.timing.replay_pending.stop_recording_owned();
        }
        // QuitMenu.cpp203 clears without a score screen even for replay.
        // playback_file now observes GAME_NONE and must not clear a second time.
        let had_world = self.game_logic.game_mode() != GameMode::None;
        if !self.clear_receiving_game_data(false)? && had_world {
            return Err("Restart source clear failed on receiving native world".into());
        }
        if self.is_quitting() {
            return Ok(());
        }
        if self.transition.pending_state == Some(GameState::Exiting) {
            self.transition.pending_state = None;
        }
        if !filename.is_empty() {
            self.playback_file(filename)?;
        } else if let Some((request, dispatch)) = restart {
            self.record_last_new_game_identity(super::dispatch::LastNewGameIdentity {
                dispatch,
                player_template: request.player_template.clone(),
                game_info_starting_cash: request.game_info_starting_cash,
                faction: request.faction.clone(),
                map: request.map.clone(),
            });
            self.start_game_from_ui(request)?;
        } else if let Some(identity) = identity {
            self.host_restart_mission_from_dispatch(identity.dispatch)?;
        } else {
            warn!("Cannot restart without owned NewGame identity");
        }
        // The receiving client's quiet flag and its world radar agree at the
        // same replay-restart boundary; another client's UI is never selected.
        self.control.game_client
            .in_game_ui_subsystem_mut()
            .ok_or("Cannot quiet the restarted game without the receiving InGameUI")?
            .set_client_quiet(true);
        self.game_logic.set_radar_client_quiet(true);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, Player, PlayerTemplateIdentity, Team};

    #[test]
    fn mission_restart_captures_the_restored_world_before_clear() {
        let mut world = GameLogic::new();
        world.scenario.map_load.map_definition_source = Some("Maps/MD_CHI02/MD_CHI02.map".into());
        world.add_player(Player::new(7, Team::China, "Commander", true));
        assert!(world.select_local_player(Some(7)));
        world.admit_campaign_session(true, false);
        world.admit_session_difficulty(2);
        world.set_rank_points_to_add_at_game_start(4);
        let request = mission_restart_request(&world, 30, Some(9000)).unwrap();
        world.clear_all_players();
        assert_eq!(request.map, "Maps/MD_CHI02/MD_CHI02.map");
        assert_eq!(request.faction, "China");
        assert!(request.is_campaign_session && !request.is_challenge_session);
        assert_eq!(request.game_info_starting_cash, None);
        assert_eq!(request.difficulty_code, Some(2));
        let dispatch = request.recorder_dispatch.unwrap();
        assert_eq!(dispatch.game_mode, GameMode::SinglePlayer);
        assert_eq!(
            (
                dispatch.difficulty_code,
                dispatch.rank_points,
                dispatch.max_fps
            ),
            (2, 4, Some(30))
        );
        assert!(mission_restart_request(&world, 30, None).is_err());
    }

    #[test]
    fn mission_restart_keeps_the_selected_general_and_challenge_cash() {
        let mut world = GameLogic::new();
        world.scenario.map_load.map_definition_source = Some("Maps/Challenge/Exact.map".into());
        world.admit_campaign_session(true, true);
        world.add_player(Player::new(2, Team::China, "General", true));
        assert!(world.select_local_player(Some(2)));
        assert!(mission_restart_request(&world, 30, Some(5000)).is_err());
        let mut store = game_engine::common::rts::player_template::PlayerTemplateStore::new_owned();
        store.apply_source(
            "PlayerTemplate FactionChinaTankGeneral\n Side = ChinaTankGeneral\n BaseSide = China\nEnd\n",
            game_engine::common::ini::INILoadType::Overwrite,
        ).unwrap();
        let name = "FactionChinaTankGeneral";
        let index = store.find_template_index(name).unwrap() as i32;
        let template =
            PlayerTemplateIdentity::from_exact_indexed_name_in(name, index, &store).unwrap();
        world.admit_player_template_definitions(store).unwrap();
        assert!(world.install_restored_player_template_identity(2, template.clone()));
        let request = mission_restart_request(&world, 30, Some(5000)).unwrap();
        assert_eq!(request.player_template, Some(template));
        assert!(request.is_campaign_session && request.is_challenge_session);
        assert_eq!(request.game_info_starting_cash, Some(5000));
    }
}
