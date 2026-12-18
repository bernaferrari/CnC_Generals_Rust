#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

/// Last campaign/Challenge NewGame identity so Restart Mission can re-post
/// PlayerTemplate + difficulty + rank (QuitMenu.cpp:197-216).
#[derive(Clone, Debug)]
pub(super) struct LastNewGameIdentity {
    pub(super) dispatch: StartupNewGameDispatch,
    pub(super) player_template: Option<crate::game_logic::PlayerTemplateIdentity>,
    pub(super) game_info_starting_cash: Option<u32>,
    pub(super) faction: String,
    pub(super) map: String,
}

impl CnCGameEngine {
    pub(super) fn resolve_application_new_game_map(
        mode: GameMode,
        campaign_map: Option<String>,
        owned_map: Option<String>,
        prepared_map: Option<String>,
        fallback_map: Option<String>,
    ) -> String {
        campaign_map
            .filter(|map| !map.trim().is_empty())
            .or_else(|| owned_map.filter(|map| !map.trim().is_empty()))
            .or_else(|| prepared_map.filter(|map| !map.trim().is_empty()))
            .or_else(|| fallback_map.filter(|map| !map.trim().is_empty()))
            .unwrap_or_else(|| {
                if mode == GameMode::Shell {
                    String::new()
                } else {
                    DEFAULT_SKIRMISH_MAP.to_string()
                }
            })
    }

    pub(super) fn record_last_new_game_identity(&mut self, identity: LastNewGameIdentity) {
        self.last_new_game_identity = Some(identity);
    }

    pub(super) fn last_new_game_identity(&self) -> Option<LastNewGameIdentity> {
        self.last_new_game_identity.clone()
    }

    pub(super) fn update_last_new_game_dispatch(&mut self, dispatch: StartupNewGameDispatch) {
        if let Some(identity) = self.last_new_game_identity.as_mut() {
            identity.dispatch = dispatch;
        }
    }
}

impl CnCGameEngine {
    pub(super) fn append_message_argument_to_common_stream(
        target: &mut game_engine::common::message_stream::GameMessage,
        arg: &game_engine::common::message_stream::GameMessageArgumentType,
    ) {
        use game_engine::common::message_stream::GameMessageArgumentType;
        match arg {
            GameMessageArgumentType::Integer(v) => target.append_integer_argument(*v),
            GameMessageArgumentType::Real(v) => target.append_real_argument(*v),
            GameMessageArgumentType::Boolean(v) => target.append_boolean_argument(*v),
            GameMessageArgumentType::ObjectID(v) => target.append_object_id_argument(*v),
            GameMessageArgumentType::DrawableID(v) => target.append_drawable_id_argument(*v),
            GameMessageArgumentType::TeamID(v) => target.append_team_id_argument(*v),
            GameMessageArgumentType::SquadID(v) => target.append_team_id_argument(*v),
            GameMessageArgumentType::Location(v) => target.append_location_argument(v.clone()),
            GameMessageArgumentType::Pixel(v) => target.append_pixel_argument(v.clone()),
            GameMessageArgumentType::PixelRegion(v) => {
                target.append_pixel_region_argument(v.clone())
            }
            GameMessageArgumentType::Timestamp(v) => target.append_timestamp_argument(*v),
            GameMessageArgumentType::WideChar(v) => target.append_wide_char_argument(*v),
            GameMessageArgumentType::String(v) => target.append_string_argument(v.clone()),
        }
    }

    pub(super) fn append_common_message_to_stream(
        stream: &mut game_engine::common::message_stream::MessageStream,
        message: &game_engine::common::message_stream::GameMessage,
    ) {
        let forwarded = stream.append_message(message.get_type().clone());
        if let Some(descriptor) = message.shell_map_launch() {
            forwarded.set_shell_map_launch(descriptor.clone());
        }
        if let Some(descriptor) = message.campaign_launch() {
            forwarded.set_campaign_launch(descriptor.clone());
        }
        if let Some(descriptor) = message.skirmish_launch() {
            forwarded.set_skirmish_launch(descriptor.clone());
        }
        if let Some(map) = message.owned_new_game_map() {
            forwarded.set_owned_new_game_map(map.to_string());
        }
        for arg in message.get_arguments() {
            Self::append_message_argument_to_common_stream(forwarded, &arg.data);
        }
    }

    pub(super) fn legacy_game_mode_from_new_game_code(mode: i32) -> Option<GameMode> {
        match mode {
            0 => Some(GameMode::SinglePlayer), // GAME_SINGLE_PLAYER
            1 => Some(GameMode::Multiplayer),  // GAME_LAN
            2 => Some(GameMode::Skirmish),     // GAME_SKIRMISH
            3 => Some(GameMode::Replay),       // GAME_REPLAY
            4 => Some(GameMode::Shell),        // GAME_SHELL
            _ => None,
        }
    }

    pub(super) fn legacy_game_difficulty_from_new_game_code(difficulty: i32) -> GameDifficulty {
        match difficulty {
            0 => GameDifficulty::Easy,
            1 => GameDifficulty::Medium,
            2 => GameDifficulty::Hard,
            _ => GameDifficulty::Medium,
        }
    }

    pub(super) fn startup_new_game_dispatch_from_message(
        message: &game_engine::common::message_stream::GameMessage,
    ) -> Option<StartupNewGameDispatch> {
        use game_engine::common::message_stream::GameMessageArgumentType;

        if !matches!(
            message.get_type(),
            game_engine::common::message_stream::GameMessageType::NewGame
        ) {
            return None;
        }

        let mode_code = match message.get_argument(0) {
            Some(GameMessageArgumentType::Integer(mode_code)) => *mode_code,
            _ => return None,
        };
        let game_mode = Self::legacy_game_mode_from_new_game_code(mode_code)?;

        let difficulty_code = match message.get_argument(1) {
            Some(GameMessageArgumentType::Integer(value)) => *value,
            _ => 1,
        };
        let difficulty = Self::legacy_game_difficulty_from_new_game_code(difficulty_code);

        let rank_points = match message.get_argument(2) {
            Some(GameMessageArgumentType::Integer(value)) => *value,
            _ => 0,
        };

        let max_fps = match message.get_argument(3) {
            Some(GameMessageArgumentType::Integer(value)) => Some(*value),
            _ => None,
        };

        Some(StartupNewGameDispatch {
            game_mode_code: mode_code,
            game_mode,
            difficulty_code,
            difficulty,
            rank_points,
            max_fps,
        })
    }

    pub(super) fn startup_new_game_dispatch_from_messages(
        messages: &[game_engine::common::message_stream::GameMessage],
    ) -> Option<StartupNewGameDispatch> {
        let mut resolved = None;
        for message in messages {
            if let Some(dispatch) = Self::startup_new_game_dispatch_from_message(message) {
                resolved = Some(dispatch);
            }
        }
        resolved
    }

    pub(super) fn admit_startup_simulation_inputs(
        world: &mut crate::game_logic::GameLogic,
        dispatch: Option<StartupNewGameDispatch>,
    ) {
        if let Some(dispatch) = dispatch {
            world.prepare_native_command_difficulty(dispatch.difficulty_code);
            world.set_rank_points_to_add_at_game_start(dispatch.rank_points);
        }
    }

    pub(super) fn apply_application_new_game_dispatch(
        dispatch: StartupNewGameDispatch,
    ) -> Option<String> {
        Self::take_application_new_game_map()
    }

    pub(super) fn prepare_application_new_game_map(
        owned_map: Option<&str>,
        receiving: bool,
        dispatch: StartupNewGameDispatch,
    ) -> Option<String> {
        if owned_map.map(str::trim).is_some_and(|map| !map.is_empty()) {
            // The request already owns its map. Do not inspect, consume, or
            // mirror the process pending-file slot for this request.
            return None;
        }
        if receiving {
            Self::take_application_new_game_map()
        } else {
            Self::apply_application_new_game_dispatch(dispatch)
        }
    }

    pub(super) fn select_new_game_request_map(
        mode: GameMode,
        campaign_map: Option<String>,
        owned_map: Option<String>,
        receiving: bool,
        dispatch: StartupNewGameDispatch,
        fallback_map: Option<String>,
    ) -> String {
        let explicit_map = campaign_map
            .as_deref()
            .filter(|map| !map.trim().is_empty())
            .or_else(|| owned_map.as_deref().filter(|map| !map.trim().is_empty()));
        let prepared_map =
            Self::prepare_application_new_game_map(explicit_map, receiving, dispatch);
        Self::resolve_application_new_game_map(
            mode,
            campaign_map,
            owned_map,
            prepared_map,
            fallback_map,
        )
    }

    pub(super) fn take_application_new_game_map() -> Option<String> {
        let mut prepared_map_name = None;
        let mut global = game_engine::common::global_data::write();
        if !global.pending_file.trim().is_empty() {
            let pending_file = global.pending_file.clone();
            global.writable.map_name = pending_file.clone();
            global.pending_file.clear();
            prepared_map_name = Some(pending_file);
        }

        prepared_map_name
    }

    pub(super) fn resolve_startup_mode_from_dispatch(
        start_in_menu: &mut bool,
        map_to_load: &mut Option<String>,
        startup_new_game: Option<StartupNewGameDispatch>,
        replay_startup_requested: bool,
    ) -> GameMode {
        if *start_in_menu {
            return GameMode::Shell;
        }

        if let Some(dispatch) = startup_new_game {
            debug!(
                "Startup NewGame dispatch: mode_code={} difficulty_code={} rank_points={} max_fps={:?}",
                dispatch.game_mode_code,
                dispatch.difficulty_code,
                dispatch.rank_points,
                dispatch.max_fps
            );
            // The production caller builds this dispatch only from a map
            // initial-file message or from a Recorder that accepted its
            // replay; both paths set this candidate's `map_to_load` first.
            // Configured shell maps stay on the menu branch above. Do not
            // consume the process pending-file slot here: it may belong to a
            // different receiving session.
            return dispatch.game_mode;
        }

        warn!(
            "Startup map/replay launch requested without a queued NewGame message; falling back to menu startup"
        );
        *start_in_menu = true;
        *map_to_load = None;

        if replay_startup_requested {
            warn!("Startup replay launch is deferred because recorder did not queue NewGame");
        }

        GameMode::Shell
    }

    pub(super) fn host_message_stream(&self) -> &game_engine::common::message_stream::MessageStream {
        #[cfg(feature = "game_client")]
        {
            self.game_client.message_stream()
        }
        #[cfg(not(feature = "game_client"))]
        {
            &self.host_message_stream
        }
    }

    pub(super) fn host_message_stream_mut(&mut self) -> &mut game_engine::common::message_stream::MessageStream {
        #[cfg(feature = "game_client")]
        {
            self.game_client.message_stream_mut()
        }
        #[cfg(not(feature = "game_client"))]
        {
            &mut self.host_message_stream
        }
    }

    /// Decode MSG_NEW_GAME from the common stream without discarding it.
    /// Host start still consumes the payload; `propagate_messages` can deliver
    /// the same message to crate GameLogic (C++ `logicMessageDispatcher`).
    pub(super) fn take_pending_new_game_start_request(&mut self) -> Option<HostStartRequest> {
        if Self::new_game_drain_waits_for_owned_launch(
            self.host_message_stream().get_messages(),
        ) {
            // Preserve all source commands when an owned Shell launch is queued;
            // a later match start must not overtake its preceding clear.
            return None;
        }
        let mut last_any = None;
        let mut last_match = None;
        for message in self.host_message_stream().get_messages().iter() {
            if message.shell_map_launch().is_some() || message.skirmish_launch().is_some() {
                // Source Shell commands must reach the ordered native command cursor;
                // peeking NewGame here would skip an earlier ClearGameData.
                continue;
            }
            if let Some(dispatch) = Self::startup_new_game_dispatch_from_message(message) {
                last_any = Some((dispatch, message.clone()));
                if !matches!(dispatch.game_mode, GameMode::Shell) {
                    last_match = Some((dispatch, message.clone()));
                }
            }
        }
        let (dispatch, message) = last_match.or(last_any)?;
        let owned_map = message.owned_new_game_map().map(str::to_owned);
        self.build_start_request_from_pending_globals_at_source_with_map(
            Some(dispatch),
            false,
            message.campaign_launch(),
            owned_map,
        )
    }

    pub(super) fn new_game_drain_waits_for_owned_launch(
        messages: &game_engine::common::message_stream::GameMessageList,
    ) -> bool {
        messages.iter().any(|message| {
            message.shell_map_launch().is_some() || message.skirmish_launch().is_some()
        })
    }

    /// Inspect every `NewGame` on the common stream without removing it.
    /// Prefers the last non-Shell NewGame so leftover GAME_SHELL from
    /// showShellMap cannot hide a later GAME_SKIRMISH Start.
    pub(super) fn peek_new_game_dispatch_from_common_stream(
        stream: &game_engine::common::message_stream::MessageStream,
    ) -> Option<StartupNewGameDispatch> {
        let mut last_any = None;
        let mut last_match = None;
        let mut n = 0u32;
        for message in stream.get_messages().iter() {
            if let Some(d) = Self::startup_new_game_dispatch_from_message(message) {
                n += 1;
                last_any = Some(d);
                if !matches!(d.game_mode, GameMode::Shell) {
                    last_match = Some(d);
                }
            }
        }
        let dispatch = last_match.or(last_any);
        if n > 0 {
            log::info!(
                "peek NewGame count={n} last_mode={:?}",
                dispatch.as_ref().map(|d| d.game_mode)
            );
        }
        dispatch
    }

    /// Remove every `NewGame` message from the common stream, keeping others.
    /// Returns the last NewGame dispatch (C++ prefers the latest enqueue).
    pub(super) fn take_new_game_dispatch_from_common_stream(
        stream: &mut game_engine::common::message_stream::MessageStream,
    ) -> Option<StartupNewGameDispatch> {
        let messages: Vec<_> = stream.get_messages().iter().cloned().collect();
        if messages.is_empty() {
            return None;
        }

        let mut dispatch = None;
        let mut kept = Vec::with_capacity(messages.len());
        for message in messages {
            if let Some(d) = Self::startup_new_game_dispatch_from_message(&message) {
                // Prefer the last NewGame (matches startup_new_game_dispatch_from_messages).
                dispatch = Some(d);
            } else {
                kept.push(message);
            }
        }

        let Some(dispatch) = dispatch else {
            return None;
        };

        // Drop leftover NewGame after host start if pump did not consume it.
        stream.clear_messages();
        for message in &kept {
            Self::append_common_message_to_stream(stream, message);
        }
        Some(dispatch)
    }

    /// Drop leftover GAME_SHELL NewGame only. Keep GAME_SKIRMISH / campaign.
    pub(super) fn take_shell_new_game_messages_from_common_stream(
        stream: &mut game_engine::common::message_stream::MessageStream,
    ) {
        let messages: Vec<_> = stream.get_messages().iter().cloned().collect();
        if messages.is_empty() {
            return;
        }
        let mut kept = Vec::with_capacity(messages.len());
        for message in messages {
            match Self::startup_new_game_dispatch_from_message(&message) {
                Some(d)
                    if matches!(d.game_mode, GameMode::Shell)
                        && message.shell_map_launch().is_none()
                        && message.skirmish_launch().is_none() => {}
                _ => kept.push(message),
            }
        }
        stream.clear_messages();
        for message in &kept {
            Self::append_common_message_to_stream(stream, message);
        }
    }

    /// Consume MSG_CLEAR_GAME_DATA from TheMessageStream.
    ///
    /// C++ ScriptEngine.cpp:5514-5518 appends the message when the end-game
    /// timer expires. QuitMenu Exit uses the same message. Main is the only
    /// offline InGame consumer, so scripted VICTORY/DEFEAT and QuitMenu both
    /// end the live match here.
    pub(super) fn take_clear_game_data_from_common_stream(
        stream: &mut game_engine::common::message_stream::MessageStream,
    ) -> bool {
        let messages: Vec<_> = stream.get_messages().iter().cloned().collect();

        let mut found = false;
        let mut kept = Vec::with_capacity(messages.len());
        for message in messages {
            if matches!(
                message.get_type(),
                game_engine::common::message_stream::GameMessageType::ClearGameData
            ) {
                found = true;
            } else {
                kept.push(message);
            }
        }

        if !found {
            return false;
        }

        stream.clear_messages();
        for message in &kept {
            Self::append_common_message_to_stream(stream, message);
        }
        true
    }

    /// C++ GameLogicDispatch leftover MSG_* from TheMessageStream:
    /// SelfDestruct, EnableRetaliationMode, SwitchWeapons, beacon place/remove/text.
    pub(super) fn host_consume_leftover_dispatch_messages(&mut self) {
        if !matches!(self.current_state, GameState::InGame) {
            return;
        }
        let player_id = self.local_player_id_for_ui();
        let selected = self.ui_selected_ids(player_id);
        let commands = crate::command_executor::take_leftover_dispatch_commands_from_common_stream(
            self.host_message_stream_mut(),
            &selected,
        );
        for command in commands {
            self.host_admit_user_command(command);
        }
    }

    /// C++ `GameLogic::clearGameData` (`GameLogicDispatch.cpp:244`):
    /// `(!isInShellGame() || !isInGame()) && showScoreScreen`.
    pub(super) fn clear_game_data_should_push_score_screen(
        in_shell_game: bool,
        in_game: bool,
        show_score_screen: bool,
    ) -> bool {
        (!in_shell_game || !in_game) && show_score_screen
    }

    /// C++ `TheShell->push("Menus/ScoreScreen.wnd"); TheShell->showShell(FALSE)`
    /// (`GameLogicDispatch.cpp:248-249`).
    pub(super) fn host_push_score_screen_like_cpp(
        &mut self,
        end_frame: u32,
        advice: game_engine::common::rts::academy_stats::AcademyAdviceInfo,
        show_advice: bool,
    ) -> Result<(), String> {
        #[cfg(feature = "game_client")]
        {
            let recorded_replay = self
                .game_logic
                .replay_pending
                .recorder_owned()
                .is_recording()
                .then(|| self.receiving_replay_menu_inputs());
            let snapshot = game_client::gui::callbacks::score_screen::ScoreScreenAcademySnapshot {
                end_frame,
                advice,
                show_advice,
                player_roster: Some(self.game_logic.score_screen_player_roster()),
                is_single_player: Some(self.game_logic.score_screen_is_single_player()),
                is_skirmish: Some(self.game_logic.score_screen_is_skirmish()),
                session_difficulty: self.game_logic.score_screen_session_difficulty(),
                skirmish_outcome: self.game_logic.score_screen_skirmish_outcome(),
                replay_multiplayer: (self.game_logic.game_mode() == crate::game_logic::GameMode::Replay)
                    .then(|| self.receiving_observer_multiplayer()),
                map_name: self.presentation_or_boot_map_name(),
                recorded_replay,
            };
            #[cfg(gpui_menu_native)]
            if self.open_native_score(&snapshot)? {
                self.shell_menu_active = true;
                self.set_runtime_host_ui_screen_override(Some("ScoreScreen"));
                return Ok(());
            }
            self.game_client
                .window_manager_owner_ref()
                .try_with_manager(|manager| {
                    manager.transition_set_group("FadeWholeScreen", false, None)
                })
                .ok_or_else(|| {
                    "ScoreScreen requires released receiving WindowManager".to_string()
                })?;
            let facts = self.receiving_menu_world_facts();
            // Score init observes the outgoing world before reset. Host requests
            // stay on the receiving mailbox until the enclosing clear returns;
            // recursively draining here would run lifecycle work during clear.
            self.game_client
                .with_receiving_shell(Some(facts), |shell, effects| {
                    game_client::system::SubsystemInterface::init(shell)?;
                    shell.push_score_screen(snapshot, false, effects)?;
                    shell.show_shell(false, effects)?;
                    Ok::<_, Box<dyn std::error::Error>>(())
                })
                .ok_or_else(|| "ScoreScreen requires released receiving Shell".to_string())?
                .map_err(|error| error.to_string())?;
            self.shell_menu_active = true;
            self.game_client
                .window_manager_owner_ref()
                .try_with_manager(|manager| manager.transition_reverse("FadeWholeScreen", None))
                .ok_or_else(|| {
                    "ScoreScreen requires released receiving WindowManager".to_string()
                })?;
        }
        self.set_runtime_host_ui_screen_override(Some("ScoreScreen"));
        Ok(())
    }

    /// End the live offline match when ScriptEngine or QuitMenu posts
    /// MSG_CLEAR_GAME_DATA. C++ `GameLogic::clearGameData`
    /// (`GameLogicDispatch.cpp:223-253`) pushes ScoreScreen then resets.
    pub(super) fn host_consume_clear_game_data(&mut self) -> Result<bool, String> {
        #[cfg(feature = "game_client")]
        if self.dispatch_receiving_recorder_lifecycle()? {
            return Ok(true);
        }

        if !matches!(
            self.current_state,
            GameState::InGame | GameState::Victory | GameState::Defeat
        ) {
            return Ok(false);
        }
        // Replay stays on the Recorder lifecycle consumer; offline and live
        // multiplayer matches cleanly clear and return to ScoreScreen / Menu.
        if matches!(
            self.host_match_game_mode,
            Some(crate::game_logic::GameMode::Replay)
        ) {
            return Ok(false);
        }
        if !Self::take_clear_game_data_from_common_stream(self.host_message_stream_mut()) {
            return Ok(false);
        }
        let show_score = self.game_logic.game_mode() != GameMode::Shell
            && self.game_logic.game_mode() != GameMode::None;
        self.clear_receiving_game_data(true)?;
        if self.is_quitting() {
            return Ok(true);
        }
        self.transition_to_state(GameState::Menu)?;
        if show_score {
            self.set_runtime_host_ui_screen_override(Some("ScoreScreen"));
        }
        Ok(true)
    }

    /// C++ `restartMissionMenu` (QuitMenu.cpp:175-226): re-apply MSG_NEW_GAME
    /// mode/difficulty/rank and keep the last Challenge PlayerTemplate.
    pub(super) fn host_restart_mission_from_dispatch(
        &mut self,
        dispatch: StartupNewGameDispatch,
    ) -> Result<(), String> {
        self.require_native_world_boundary("restart mission dispatch")
            .map_err(|error| error.to_string())?;
        self.update_last_new_game_dispatch(dispatch);
        if let Some(max_fps) = dispatch.max_fps {
            self.fps_limiter.apply_new_game(max_fps);
        }
        let prepared_map = Self::apply_application_new_game_dispatch(dispatch);
        let identity = self.last_new_game_identity();
        let map = prepared_map
            .filter(|name| !name.trim().is_empty())
            .or_else(|| identity.as_ref().map(|id| id.map.clone()))
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| self.presentation_or_boot_map_name());
        let faction = identity
            .as_ref()
            .map(|id| id.faction.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| {
                self.ui_local_player_team_name()
                    .unwrap_or_else(|| "USA".to_string())
            });
        let game_info_starting_cash = identity.as_ref().and_then(|id| id.game_info_starting_cash);
        let is_campaign_session = self.game_logic.has_campaign_session();
        let player_template = identity.and_then(|id| id.player_template);
        let mut request = match player_template {
            Some(player_template) => HostStartRequest::with_player_template(
                dispatch.game_mode,
                faction,
                map,
                None,
                player_template,
            ),
            None => {
                HostStartRequest::without_player_template(dispatch.game_mode, faction, map, None)
            }
        };
        request.game_info_starting_cash = game_info_starting_cash;
        request.is_campaign_session = is_campaign_session;
        request.is_challenge_session = self.game_logic.is_challenge_session();
        request.difficulty_code = Some(dispatch.difficulty_code);
        request.recorder_dispatch = Some(dispatch);
        self.record_last_new_game_identity(LastNewGameIdentity {
            dispatch,
            player_template: request.player_template.clone(),
            game_info_starting_cash: request.game_info_starting_cash,
            faction: request.faction.clone(),
            map: request.map.clone(),
        });
        self.start_game_from_ui(request)?;
        Ok(())
    }

    /// Resolve map/faction/skirmish config after a NewGame dispatch (or helper flag).
    pub(super) fn source_shell_map_start_request(
        &mut self,
        dispatch: StartupNewGameDispatch,
        descriptor: &game_engine::common::message_stream::ClientShellMapLaunch,
    ) -> Result<HostStartRequest, String> {
        if dispatch.game_mode != GameMode::Shell || descriptor.map.trim().is_empty() {
            return Err("Shell NewGame requires its nonempty owned map descriptor".into());
        }
        let mut request = HostStartRequest::without_player_template(
            GameMode::Shell,
            "USA".to_string(),
            descriptor.map.clone(),
            None,
        );
        request.recorder_dispatch = Some(dispatch);
        request.difficulty_code = Some(dispatch.difficulty_code);
        // Shell::showShellMap writes the selected shell map to C++ writable
        // mapName through pendingFile consumption. Retain that later fallback
        // on this receiving application without publishing it process-wide.
        self.application_map_fallback = Some(descriptor.map.clone());
        Ok(request)
    }

    pub(super) fn build_start_request_from_pending_globals(
        &mut self,
        dispatch: Option<StartupNewGameDispatch>,
    ) -> Option<HostStartRequest> {
        self.build_start_request_from_pending_globals_at_source(dispatch, false, None)
    }

    pub(super) fn build_start_request_from_pending_globals_at_source(
        &mut self,
        dispatch: Option<StartupNewGameDispatch>,
        receiving: bool,
        campaign_launch: Option<&game_engine::common::message_stream::ClientCampaignLaunch>,
    ) -> Option<HostStartRequest> {
        self.build_start_request_from_pending_globals_at_source_with_map(
            dispatch,
            receiving,
            campaign_launch,
            None,
        )
    }

    pub(super) fn build_start_request_from_pending_globals_at_source_with_map(
        &mut self,
        dispatch: Option<StartupNewGameDispatch>,
        receiving: bool,
        campaign_launch: Option<&game_engine::common::message_stream::ClientCampaignLaunch>,
        owned_map: Option<String>,
    ) -> Option<HostStartRequest> {
        let dispatch = dispatch.unwrap_or(StartupNewGameDispatch {
            game_mode_code: 2, // GAME_SKIRMISH default when only the helper flag is set
            game_mode: GameMode::Skirmish,
            difficulty_code: 1,
            difficulty: GameDifficulty::Medium,
            rank_points: 0,
            max_fps: None,
        });

        if let Some(descriptor) = campaign_launch {
            if !descriptor.matches_new_game(
                dispatch.game_mode_code,
                dispatch.difficulty_code,
                dispatch.rank_points,
                dispatch.max_fps,
            ) {
                warn!("Rejecting NewGame whose owned campaign descriptor mismatches its payload");
                return None;
            }
        }
        #[cfg(feature = "game_client")]
        let campaign_launch_overrides = match Self::campaign_launch_start_overrides_in(
            dispatch.game_mode,
            campaign_launch,
            self.game_logic.player_template_definitions.as_ref(),
        ) {
            Ok(overrides) => overrides,
            Err(reason) => {
                // A Challenge descriptor carries a selected General slot,
                // not an arbitrary team label.  Starting from a stale HUD
                // faction here would silently launch the wrong General.
                warn!(
                    "Rejecting Challenge MSG_NEW_GAME without a validated selected General: {reason}"
                );
                Self::clear_pending_campaign_start_map();
                return None;
            }
        };
        #[cfg(not(feature = "game_client"))]
        let campaign_launch_overrides = CampaignLaunchStartOverrides::default();

        let CampaignLaunchStartOverrides {
            map: campaign_launch_map,
            faction: campaign_launch_faction,
            player_template,
            game_info_starting_cash,
            is_campaign_session,
            is_challenge_session,
        } = campaign_launch_overrides;

        // Source NewGame dispatch writes the receiving engine limit before
        // pending-map consumption / request preparation. Invalid values use
        // the immutable baseline captured by this engine at construction.
        if let Some(max_fps) = dispatch.max_fps {
            self.fps_limiter.apply_new_game(max_fps);
        }

        // Do not consume pending globals until a typed Challenge selection is
        // known to be valid.  That keeps a rejected/stale descriptor from
        // mutating the next shell launch's map state.
        let mode = dispatch.game_mode;
        let map = Self::select_new_game_request_map(
            mode,
            campaign_launch_map,
            owned_map,
            receiving,
            dispatch,
            self.application_map_fallback.clone(),
        );

        if !map.trim().is_empty() {
            self.application_map_fallback = Some(map.clone());
        }

        let skirmish = if matches!(mode, GameMode::Skirmish) {
            #[cfg(feature = "game_client")]
            {
                crate::skirmish_config::config_from_client_skirmish_setup_with_definitions(
                    &self
                        .game_client
                        .skirmish_setup()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()),
                    Some(map.as_str()),
                    self.game_logic.player_template_definitions.as_ref(),
                    self.game_logic.multiplayer_definitions.as_deref()?,
                )
            }
            #[cfg(not(feature = "game_client"))]
            {
                None
            }
        } else if matches!(mode, GameMode::Lan | GameMode::Multiplayer) {
            #[cfg(feature = "game_client")]
            {
                self.game_logic
                    .multiplayer_definitions
                    .as_deref()
                    .and_then(|mp| {
                        crate::skirmish_config::config_from_client_lan_setup_with_definitions(
                            &self
                                .game_client
                                .lan_setup()
                                .lock()
                                .unwrap_or_else(|e| e.into_inner()),
                            Some(map.as_str()),
                            self.game_logic.player_template_definitions.as_ref(),
                            mp,
                        )
                    })
            }
            #[cfg(not(feature = "game_client"))]
            {
                None
            }
        } else {
            None
        };

        let faction = campaign_launch_faction
            .or_else(|| {
                skirmish
                    .as_ref()
                    .map(crate::skirmish_config::local_faction_from_config)
            })
            .or_else(|| self.ui_local_player_team_name())
            .unwrap_or_else(|| "USA".to_string());

        let mut request = match player_template {
            Some(player_template) => HostStartRequest::with_player_template(
                mode,
                faction,
                map,
                skirmish,
                player_template,
            ),
            None => HostStartRequest::without_player_template(mode, faction, map, skirmish),
        };
        request.game_info_starting_cash = game_info_starting_cash;
        request.is_campaign_session = is_campaign_session;
        request.is_challenge_session = is_challenge_session;
        request.difficulty_code = Some(dispatch.difficulty_code);
        request.recorder_dispatch = Some(dispatch);
        self.record_last_new_game_identity(LastNewGameIdentity {
            dispatch,
            player_template: request.player_template.clone(),
            game_info_starting_cash: request.game_info_starting_cash,
            faction: request.faction.clone(),
            map: request.map.clone(),
        });
        Some(request)
    }

    /// Decode only the receiving command's immutable lobby admission. No live
    /// menu, pending file, Core singleton or peer session can change this start.
    pub(super) fn source_skirmish_start_request(
        &mut self,
        dispatch: StartupNewGameDispatch,
        descriptor: &game_engine::common::message_stream::ClientSkirmishLaunch,
    ) -> Result<HostStartRequest, String> {
        if descriptor.map.trim().is_empty()
            || descriptor.game_mode_code != dispatch.game_mode_code
            || dispatch.difficulty_code != 1
            || dispatch.rank_points != 0
            || dispatch.max_fps != Some(descriptor.max_fps)
        {
            return Err("NewGame mismatches its owned offline lobby admission".into());
        }
        #[cfg(not(feature = "game_client"))]
        {
            return Err("offline lobby admission requires GameClient support".into());
        }
        #[cfg(feature = "game_client")]
        {
            let config = crate::skirmish_config::config_from_skirmish_launch_with_definitions(
                descriptor,
                self.game_logic.player_template_definitions.as_ref(),
                self.game_logic.multiplayer_definitions.as_deref()
                    .ok_or("receiving world has no multiplayer settings")?,
            )
            .ok_or_else(|| "owned offline lobby contains no valid active players".to_string())?;
            let faction = crate::skirmish_config::local_faction_from_config(&config);
            let skirmish = (dispatch.game_mode == GameMode::Skirmish).then_some(config);
            let mut request = HostStartRequest::without_player_template(
                dispatch.game_mode,
                faction,
                descriptor.map.clone(),
                skirmish,
            );
            request.difficulty_code = Some(dispatch.difficulty_code);
            request.recorder_dispatch = Some(dispatch);
            self.record_last_new_game_identity(LastNewGameIdentity {
                dispatch,
                player_template: None,
                game_info_starting_cash: None,
                faction: request.faction.clone(),
                map: request.map.clone(),
            });
            Ok(request)
        }
    }

    /// Extract the Main-owned start fields from a matching typed campaign
    /// descriptor.  Keep the exact PlayerTemplate identity alongside its
    /// compatibility base Team so the session can construct the same General
    /// C++ puts into `SidesList::playerFaction`.
    #[cfg(feature = "game_client")]
    pub(super) fn campaign_launch_start_overrides_in(
        mode: GameMode,
        descriptor: Option<
            &game_client::gui::campaign_launch_host_bridge::HostCampaignLaunchDescriptor,
        >,
        definitions: Option<&game_engine::common::rts::player_template::PlayerTemplateStore>,
    ) -> std::result::Result<CampaignLaunchStartOverrides, &'static str> {
        let Some(descriptor) = descriptor.filter(|_| matches!(mode, GameMode::SinglePlayer)) else {
            return Ok(CampaignLaunchStartOverrides::default());
        };

        let map = (!descriptor.map_name.trim().is_empty()).then(|| descriptor.map_name.clone());
        let from_name = |name: &str| match definitions {
            Some(store) => PlayerTemplateIdentity::from_exact_name_in(name, store),
            None => PlayerTemplateIdentity::from_exact_name(name),
        };
        let from_index = |name: &str, index: i32| match definitions {
            Some(store) => PlayerTemplateIdentity::from_exact_indexed_name_in(name, index, store),
            None => PlayerTemplateIdentity::from_exact_indexed_name(name, index),
        };
        let faction_for = |identity: &PlayerTemplateIdentity| {
            let team = match definitions {
                Some(store) => identity
                    .resolve_in(store)
                    .and_then(PlayerTemplateIdentity::team_for_template),
                None => identity.base_team(),
            };
            team.map(|team| team.get_name().to_string())
        };

        // Challenge C++ selection is an indexed PlayerTemplate.  Pairing the
        // index with its exact selected name protects the host from a stale
        // selection after the shell reorders or replaces its template list.
        // Never fall through to the current HUD/default faction for this
        // branch: that would create a plausible-looking but wrong match.
        if descriptor.is_challenge {
            let player_template = descriptor
                .player_template_name
                .as_deref()
                .zip(descriptor.player_template_index)
                .and_then(|(name, index)| from_index(name, index))
                .ok_or("the selected Challenge PlayerTemplate slot is missing or stale")?;
            let faction = faction_for(&player_template)
                .ok_or("the selected Challenge PlayerTemplate has no supported Main base side")?;
            let map = map.ok_or("the selected Challenge map is empty")?;
            return Ok(CampaignLaunchStartOverrides {
                map: Some(map),
                faction: Some(faction),
                player_template: Some(player_template),
                game_info_starting_cash: Some(
                    descriptor
                        .game_info_starting_cash
                        .ok_or("the selected Challenge GameInfo cash is absent")?,
                ),
                is_campaign_session: true,
                is_challenge_session: true,
            });
        }

        // A normal campaign has no GameSlot index.  Preserve an exact
        // PlayerFaction only when it resolves in the Common store; plain base
        // labels retain the existing no-template map/default behavior.
        let player_template = descriptor
            .player_template_name
            .as_deref()
            .and_then(from_name)
            .or_else(|| from_name(descriptor.campaign_player_faction.as_str()));
        let faction = player_template
            .as_ref()
            .and_then(faction_for)
            .or_else(|| {
                Self::base_faction_from_campaign_faction(
                    descriptor.campaign_player_faction.as_str(),
                )
            })
            .or_else(|| {
                Self::base_faction_from_campaign_faction(descriptor.campaign_name.as_str())
            });
        Ok(CampaignLaunchStartOverrides {
            map,
            faction,
            player_template,
            game_info_starting_cash: None,
            is_campaign_session: !descriptor.campaign_name.trim().is_empty(),
            is_challenge_session: false,
        })
    }

    /// Drop the map writes paired with a rejected typed campaign descriptor.
    /// Challenge publishers intentionally mirror `pending_file` into both
    /// GlobalData residences before queuing NewGame. Leaving either copy after
    /// an invalid selected-General slot would let a later unrelated launch
    /// inherit the rejected Challenge map.
    #[cfg(feature = "game_client")]
    fn clear_pending_campaign_start_map() {
        game_engine::common::global_data::write()
            .pending_file
            .clear();
        if let Some(data) = game_engine::common::ini::get_global_data() {
            data.write().pending_file.clear();
        }
    }

    /// C++ Campaign `PlayerFaction` and PlayerTemplate base-side values use
    /// both plain faction names and `Faction*` identifiers.
    pub(super) fn base_faction_from_campaign_faction(value: &str) -> Option<String> {
        let normalized = value.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "usa" | "us" | "america" | "factionamerica" => Some("USA".to_string()),
            "china" | "factionchina" => Some("China".to_string()),
            "gla" | "factiongla" => Some("GLA".to_string()),
            _ => None,
        }
    }

    pub(super) const MENU_CAUSTIC_WARMUP_DELAY_FRAMES: u64 = 120;
    pub(super) const CAUSTIC_WARMUP_RETRY_INTERVAL: Duration = Duration::from_secs(10);

    pub(super) fn runtime_host_enabled(&self) -> bool {
        self.runtime_host_active
    }

    /// Honest OS-window residual for status.txt.
    ///
    /// True only when this is not a headless host and winit reports visible
    /// (`Some(true)`), or the platform cannot query visibility (`None` →
    /// `unwrap_or(!headless)`). Headless stays false even if the hidden
    /// window later reports `Some(true)`.
    pub(super) fn runtime_host_window_visible(&self) -> bool {
        crate::executable_smoke::ExecutableSmokeResult::window_visible_from_winit_query(
            self.runtime_host_headless,
            self.window.is_visible(),
        )
    }

    /// Visible InGame UI residual for the present-frame gate: ControlBar parent
    /// or any live WindowManager roots. Zero outside gameplay.
    pub(super) fn runtime_host_ingame_ui_window_count(&self) -> u32 {
        if !matches!(self.current_state, GameState::InGame | GameState::Paused) {
            return 0;
        }
        #[cfg(feature = "game_client")]
        {
            self.game_client
                .window_manager_owner()
                .with_manager(|wm| {
                    if wm
                        .find_window_by_name("ControlBar.wnd:ControlBarParent")
                        .is_some()
                    {
                        (wm.window_count() as u32).max(1)
                    } else {
                        wm.window_count() as u32
                    }
                })
        }
        #[cfg(not(feature = "game_client"))]
        {
            0
        }
    }

    /// Physical OS window outer frame for status.txt clicker aim.
    /// Headless always reports zeros — there is no OS window to click.
    /// Coordinates are **points** (CGEvent / Quartz), not retina backing pixels.
    pub(super) fn runtime_host_window_outer_rect(&self) -> (i32, i32, u32, u32) {
        if self.runtime_host_headless {
            return (0, 0, 0, 0);
        }
        let pos = self.window.outer_position().unwrap_or_default();
        let size = self.window.outer_size();
        let scale = self.window.scale_factor().max(0.0001);
        let x = ((pos.x as f64) / scale).round() as i32;
        let y = ((pos.y as f64) / scale).round() as i32;
        let w = ((size.width as f64) / scale).round().max(0.0) as u32;
        let h = ((size.height as f64) / scale).round().max(0.0) as u32;
        (x, y, w, h)
    }

    /// Hittable menu gadget centers (`Name@x,y` OS screen **points**).
    /// Headless publishes none. Geometry-only / hidden / disabled stay omitted.
    /// Client/WND center is offset by `inner_position` so an OS clicker can aim.
    pub(super) fn runtime_host_hittable_gadget_hits(&self) -> Vec<String> {
        if self.runtime_host_headless {
            return Vec::new();
        }
        let origin = self.window.inner_position().unwrap_or_default();
        let scale = self.window.scale_factor().max(0.0001);
        let ox = ((origin.x as f64) / scale).round() as i32;
        let oy = ((origin.y as f64) / scale).round() as i32;
        let mut hits = Vec::new();
        for name in super::runtime::STATUS_GADGET_HIT_NAMES {
            if let Some((x, y)) = self.named_gadget_center_if_hittable(name) {
                // WND centers are already logical/client points (same space as
                // inner_position after /scale). Do not divide again.
                let sx = ox + x;
                let sy = oy + y;
                hits.push(format!("{name}@{sx},{sy}"));
            }
        }
        hits
    }

    pub(super) fn set_runtime_ui_state_projection(&mut self, screen: Screen) {
        self.runtime_host_base_ui_screen = Some(format!("{screen:?}"));
    }

    pub(super) fn set_runtime_host_ui_screen_override(&mut self, screen: Option<&str>) {
        self.runtime_host_ui_screen_override = screen
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(str::to_string);
    }

    /// Samples of the actual radar terrain at clear cells, with the receiving
    /// LeftHUD draw rectangle. Capture verification can compare real pixels
    /// without assuming that a newly started player has explored 20% of a map.
    #[cfg(feature = "game_client")]
    fn runtime_radar_capture_reference(&self) -> String {
        use game_engine::common::system::radar::{radar_draw_positions, CellShroudStatus};
        use std::fmt::Write;
        let radar = self.game_logic.radar();
        if !radar.is_radar_shown() {
            return "radar_not_shown".into();
        }
        let Some((x, y, width, height)) = self.game_client.window_manager_owner()
            .with_manager_ref(|manager| {
                let window = manager.find_window_by_name("ControlBar.wnd:LeftHUD")?;
                let window = window.try_borrow().ok()?;
                if window.is_hidden() { return None; }
                let (x, y) = window.get_screen_position();
                let (width, height) = window.get_size();
                Some((x, y, width, height))
            }) else { return "left_hud_unavailable".into() };
        if width <= 2 || height <= 2 {
            return "left_hud_empty".into();
        }
        let (ul, lr) = radar_draw_positions(x + 1, y + 1, width - 2, height - 2, radar.map_extent());
        if lr.x <= ul.x || lr.y <= ul.y {
            return "radar_extent_empty".into();
        }
        let terrain = radar.get_terrain_texture();
        let grid = radar.get_shroud_grid();
        const SIDE: usize = 128;
        if terrain.len() < SIDE * SIDE * 4 || grid.len() < SIDE * SIDE {
            return "radar_layers_unavailable".into();
        }
        let logical = super::types::logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
        let capture = if self.runtime_host_headless {
            logical
        } else {
            let size = self.window.inner_size();
            (size.width, size.height)
        };
        let [x, y, width, height] = super::types::capture_rect_from_window_points(
            [ul.x, ul.y, lr.x, lr.y],
            logical,
            capture,
        );
        let mut reference = format!("{x},{y},{width},{height}");
        let mut samples = 0;
        'clear_samples: for iy in (2..SIDE - 2).step_by(3) {
            for ix in (2..SIDE - 2).step_by(3) {
                if !(-1..=1).all(|dy| (-1..=1).all(|dx| {
                    let index = ((iy as isize + dy) as usize) * SIDE + (ix as isize + dx) as usize;
                    grid[index] == CellShroudStatus::Clear
                })) {
                    continue;
                }
                let p = (iy * SIDE + ix) * 4;
                if terrain[p].max(terrain[p + 1]).max(terrain[p + 2]) < 32 {
                    continue;
                }
                let _ = write!(reference, ";{},{},{},{},{}", ix, iy, terrain[p], terrain[p + 1], terrain[p + 2]);
                samples += 1;
                if samples == 64 { break 'clear_samples; }
            }
        }
        // A uniformly colored terrain is valid. Its shroud boundary provides
        // independent image identity and rejects an unrelated solid HUD fill.
        for iy in (4..SIDE - 4).step_by(12) {
            for ix in (4..SIDE - 4).step_by(12) {
                if (-2..=2).all(|dy| (-2..=2).all(|dx| {
                    let index = ((iy as isize + dy) as usize) * SIDE + (ix as isize + dx) as usize;
                    grid[index] == CellShroudStatus::Shrouded
                })) {
                    let _ = write!(reference, ";h,{},{}", ix, iy);
                }
            }
        }
        reference
    }

    #[cfg(not(feature = "game_client"))]
    fn runtime_radar_capture_reference(&self) -> String {
        String::new()
    }

    pub(super) fn take_runtime_host_pending_capture(&mut self) -> bool {
        let pending = self.runtime_host_pending_capture;
        self.runtime_host_pending_capture = false;
        pending
    }

    pub(super) fn runtime_host_status_snapshot(&mut self) -> RuntimeHostSnapshot {
        // Wave 556: prefer presentation victory residual when installed (no live
        // re-evaluate dual-read). Boot residual only without freeze.
        let (match_over, victory_label) = self.presentation_or_boot_match_over_label();

        // Wave 546/554: presentation freeze owns host status map residual when
        // installed (even if empty — no host dual-read mid-frame). Empty → "-".
        let map_name = {
            let m = self.presentation_or_boot_map_name();
            let t = m.trim();
            if t.is_empty() {
                "-".to_string()
            } else {
                t.to_string()
            }
        };

        let ui_screen = self
            .runtime_host_ui_screen_override
            .as_ref()
            .or(self.runtime_host_base_ui_screen.as_ref())
            .map(|screen| format!("Some({screen})"))
            .unwrap_or_else(|| format!("{:?}", self.ui_manager.current_screen()));
        if ui_screen.to_ascii_lowercase().contains("skirmish") {
            self.runtime_host_saw_skirmish_menu = true;
        }

        let startup_progress = if matches!(self.current_state, GameState::Loading | GameState::Menu)
        {
            self.startup_last_reported_progress.clamp(0.0, 1.0)
        } else {
            1.0
        };

        // Object-roster stats are presentation-owned when freeze installed (no live
        // get_objects dual-read). Wave 547: selection count prefers engine selection
        // residual first (command authority), then presentation freeze fail-closed
        // (no empty-presentation fallthrough that re-reads a second residual mid-frame).
        // Boot residual without freeze: engine selection only.
        let (local_mobile_units, under_construction, selected_count, sample_unit_pos) =
            if let Some(frame) = self.last_presentation_frame.as_ref() {
                let team = frame.local_team();
                let selected = if !self.selected_objects.is_empty() {
                    self.selected_objects.len() as u32
                } else {
                    // Wave 547: presentation freeze owns selection count residual.
                    frame.count_selected_friendlies(team)
                };
                (
                    frame.count_mobile_friendlies(team),
                    frame.count_under_construction_friendlies(team),
                    selected,
                    frame
                        .first_friendly_sample_label(team)
                        .unwrap_or_else(|| "-".to_string()),
                )
            } else {
                (
                    0u32,
                    0u32,
                    self.selected_objects.len() as u32,
                    "-".to_string(),
                )
            };

        // Use the same frozen frame and friendly/liveness filter as the count.
        // The diagnostic can distinguish a slowly building scaffold from one
        // whose builder never reaches its BUILD action.
        let build_position = self.last_presentation_frame.as_ref().and_then(|frame| {
            frame.objects.iter().find(|o| o.under_construction && !o.destroyed && !o.sold && frame.is_owned_by_local(o))
                .map(|o| format!("{:.2},{:.2}", o.position.x, o.position.z))
        }).unwrap_or_else(|| "-".into());
        let preview = self.game_hud().construction_panel.placement_preview();
        let build_preview = if preview.is_active() {
            format!("{:.2},{:.2}", preview.world_pos.0, preview.world_pos.1)
        } else { "-".into() };
        let construction_sample = self
            .last_presentation_frame
            .as_ref()
            .and_then(|frame| {
                let team = frame.local_team();
                frame
                    .objects
                    .iter()
                    .find(|object| {
                        object.team == team
                            && !object.destroyed
                            && !object.sold
                            && object.under_construction
                    })
                    .map(|object| {
                        format!(
                            "{}:{:.6}",
                            object.template_name, object.construction_percent
                        )
                    })
            })
            .unwrap_or_else(|| "-".to_string());

        {
            let (d, k) = self.host_game_logic().health_events.cumulative_totals();
            self.match_damage_applied = d;
            self.match_kills = k;
        }
        // SLUIROSTER (documented diagnostic, env-gated GENERALS_SLUI_PROBE=1):
        // local-player roster line per status publish for the mid-match
        // save/load windowed-drive verification (positions/health/selection
        // compared pre-save vs post-load). Temp probe for the SaveLoadUiHunt;
        // removed after the drive. Never writes evidence keys.
        struct SluiRosterTicksSlot(std::sync::atomic::AtomicU32);
        static SLUI_ROSTER_TICKS: SluiRosterTicksSlot =
            SluiRosterTicksSlot(std::sync::atomic::AtomicU32::new(0));
        if std::env::var("GENERALS_SLUI_PROBE").as_deref() == Ok("1")
            && SLUI_ROSTER_TICKS.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < u32::MAX
        {
            if let Some(frame) = self.last_presentation_frame.as_ref() {
                let team = frame.local_team();
                let roster: Vec<String> = frame
                    .objects
                    .iter()
                    .filter(|o| o.team == team && !o.destroyed && !o.sold)
                    .take(14)
                    .map(|o| {
                        format!(
                            "id={} {} @({:.1},{:.1},{:.1}) hp={:.0}/{:.0} sel={} dest={}",
                            o.id.0,
                            o.template_name,
                            o.position.x,
                            o.position.y,
                            o.position.z,
                            o.health_current,
                            o.health_max,
                            o.selected,
                            o.move_destination
                                .map(|d| format!("({:.1},{:.1})", d.x, d.y))
                                .unwrap_or_else(|| "-".to_string())
                        )
                    })
                    .collect();
                if !roster.is_empty() {
                    log::warn!(
                        "SLUI f={} lf={} st={:?} paused={} | {}",
                        self.frame_counter,
                        self.presentation_or_boot_logic_frame(),
                        self.current_state,
                        self.game_paused,
                        roster.join(" | ")
                    );
                }
            }
        }

        let (render_size, render_frame_stats) = {
            let renderer = self.ww3d.lock();
            (renderer.surface_size(), renderer.last_frame_stats().to_string())
        };
        let (window_outer_x, window_outer_y, window_outer_w, window_outer_h) =
            self.runtime_host_window_outer_rect();
        let gadget_hits = self.runtime_host_hittable_gadget_hits();

        RuntimeHostSnapshot {
            state: format!("{:?}", self.current_state),
            ui_screen,
            skirmish_menu_ok: self.runtime_host_saw_skirmish_menu,
            paused: self.game_paused,
            fps: self.fps.max(0.0),
            startup_progress,
            startup_phase: self.startup_loading_phase.clone(),
            map: map_name,
            frame: self.frame_counter,
            logic_frame: self.presentation_or_boot_logic_frame(),
            logic_steps: self.presentation_or_boot_logic_steps(),
            under_construction,
            construction_sample,
            build_preview,
            build_position,
            construction: self.runtime_host_construction_status(),
            match_damage_applied: self.match_damage_applied,
            match_kills: self.match_kills,
            selected_count,
            local_mobile_units,
            last_gameplay_cmd: self.runtime_host_last_gameplay_cmd.clone(),
            match_over,
            victory_label,
            presentation_frame_ok: self.last_presentation_frame.is_some(),
            presentation_frame_shared: self
                .last_presentation_frame
                .as_ref()
                .is_some_and(|frame| self.render_pipeline.shares_presentation_frame(frame)),
            presentation_object_count: self
                .last_presentation_frame
                .as_ref()
                .map_or(0, |frame| u32::try_from(frame.objects.len()).unwrap_or(u32::MAX)),
            shell_screen_count: {
                #[cfg(feature = "game_client")]
                {
                    // Honest residual: report actual Shell stack depth only.
                    self.game_client
                        .window_manager_owner()
                        .with_shell_ref(|shell| shell.get_screen_count())
                        .unwrap_or(0) as u32
                }
                #[cfg(not(feature = "game_client"))]
                {
                    0u32
                }
            },
            shell_top_wnd: {
                #[cfg(feature = "game_client")]
                {
                    // Honest residual: report actual Shell stack top only.
                    // Do not invent MainMenu.wnd when the stack is empty.
                    self.game_client
                        .window_manager_owner()
                        .with_shell_ref(|shell| shell.top_filename().map(str::to_owned))
                        .flatten()
                        .unwrap_or_default()
                }
                #[cfg(not(feature = "game_client"))]
                {
                    String::new()
                }
            },
            shell_active: {
                #[cfg(feature = "game_client")]
                {
                    self.game_client
                        .window_manager_owner()
                        .with_shell_ref(|shell| shell.is_shell_active())
                        .unwrap_or(false)
                        || self.shell_menu_active
                }
                #[cfg(not(feature = "game_client"))]
                {
                    false
                }
            },
            presentation_live_fallback_reads: self
                .render_pipeline
                .last_presentation_live_fallback_reads()
                as u32,
            waypoint_mode: self.sticky_waypoint_mode,
            // Snapshot stays false; publish_status ORs a real promoted capture.
            live_frame_ok: false,
            window_visible: self.runtime_host_window_visible(),
            // Only physical window mouse events can latch menu navigation and
            // gameplay evidence; control-file injections share dispatch but
            // cannot satisfy these observations.
            wnd_widget_tree_nav: self.interactive_playability.wnd_menu_to_match_complete(),
            interactive_gameplay: self.interactive_playability.gameplay_complete(),
            physical_build_and_produce: self.interactive_playability.build_and_produce_complete(),
            physical_gather_resources: self.interactive_playability.gather_resources_complete(),
            physical_save_load_continue: self.interactive_playability.save_load_continue_complete(),
            pending_capture: self.runtime_host_pending_capture,
            render_alive_objects: self.render_pipeline.debug_last_alive_objects() as u32,
            render_fow_filtered: self.render_pipeline.debug_last_fow_filtered() as u32,
            render_item_count: self.render_pipeline.debug_render_item_count() as u32,
            render_terrain_chunks: self.render_pipeline.debug_last_terrain_chunks() as u32,
            render_models: self.render_pipeline.debug_model_item_count() as u32,
            render_ui: {
                let pass = self.render_pipeline.debug_ui_pass_item_count() as u32;
                let windows = self.runtime_host_ingame_ui_window_count();
                pass.max(windows)
            },
            render_selection: self.render_pipeline.debug_last_selection_indicators() as u32,
            render_model_missing: self.render_pipeline.debug_last_model_missing() as u32,
            render_frustum_culled: self.render_pipeline.debug_last_frustum_culled() as u32,
            fow_summary: self.render_pipeline.presentation_frame().map_or_else(
                || "no_frame".to_owned(),
                |frame| {
                    let grid = &frame.fow_grid;
                    let mut counts = [0usize; 3];
                    for &cell in grid.cells.iter() {
                        if let Some(count) = counts.get_mut(cell as usize) {
                            *count += 1;
                        }
                    }
                    format!(
                        "player:{} active:{} size:{}x{} hidden:{} fogged:{} clear:{}",
                        frame.local_player_id, grid.active, grid.width, grid.height,
                        counts[0], counts[1], counts[2]
                    )
                },
            ),
            radar_pixels: {
                let tex = self.game_logic.radar().get_terrain_texture();
                let mut n = 0u32;
                for px in tex.chunks_exact(4) {
                    if px[0] | px[1] | px[2] != 0 {
                        n += 1;
                    }
                }
                n
            },
            radar_capture_reference: self.runtime_radar_capture_reference(),
            host_update_ms: 0.0,
            host_update_timings: self.runtime_host_update_timings,
            host_render_ms: 0.0,
            status_build_ms: 0.0,
            present_period_ms: None,
            present_ms: self.render_pipeline.debug_last_present_ms(),
            present_collect_ms: self.render_pipeline.debug_last_collect_ms(),
            present_terrain_ms: self.render_pipeline.debug_last_terrain_ms(),
            present_forward_ms: self.render_pipeline.debug_last_forward_ms(),
            frame_phases_ms: self.render_pipeline.debug_frame_phases_ms(),
            forward_draw_calls: self.render_pipeline.debug_forward_renderer_stats().0,
            render_size,
            render_frame_stats,
            displayed_camera_pos: self.render_limit.last_draw_eye(
                self.game_logic.session_view.camera.camera_position,
            ).to_array(),
            camera_pos: format!(
                "{:.1},{:.1},{:.1}",
                self.game_logic.session_view.camera.camera_position.x,
                self.game_logic.session_view.camera.camera_position.y,
                self.game_logic.session_view.camera.camera_position.z
            ),
            camera_target: format!(
                "{:.1},{:.1},{:.1}",
                self.game_logic.session_view.target.x,
                self.game_logic.session_view.target.y,
                self.game_logic.session_view.target.z
            ),
            camera_constraints: self.game_logic.session_view.camera.constraint_bounds()
                .map(|bounds| format!("{:.1},{:.1},{:.1},{:.1}", bounds.x_min, bounds.x_max, bounds.z_min, bounds.z_max))
                .unwrap_or_else(|| "none".to_owned()),
            camera_local_base: self.game_logic.player_command_center_position(self.current_player_id)
                .map(|pos| format!("{:.1},{:.1},{:.1}", pos.x, pos.y, pos.z))
                .unwrap_or_else(|| "none".to_owned()),
            sample_unit_pos,
            window_outer_x,
            window_outer_y,
            window_outer_w,
            window_outer_h,
            gadget_hits,
        }
    }

    /// Unknown residual-audit host actions fail closed.
    /// Default production builds do not compile residual packs; callers pass `false`.
    #[inline]
    pub(super) fn host_unknown_action_fail_closed(&self, residual_pack_ok: bool) -> bool {
        residual_pack_ok
    }

    pub(super) fn parse_runtime_host_mode(mode: Option<&str>) -> GameMode {
        match mode
            .unwrap_or("skirmish")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "singleplayer" | "single_player" | "single" => GameMode::SinglePlayer,
            "skirmish" => GameMode::Skirmish,
            "multiplayer" | "multi" => GameMode::Multiplayer,
            "internet" | "online" => GameMode::Internet,
            "network" | "lan" => GameMode::Lan,
            "replay" => GameMode::Replay,
            _ => GameMode::Skirmish,
        }
    }
}
