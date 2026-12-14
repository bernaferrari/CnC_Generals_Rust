//! Receiving replay file and command phases; no Core publication or singleton lookup.
use super::*;
use game_engine::common::recorder::{RecorderOwnerEffects, RecorderOwnerInputs, ReplayHeader};

impl GameLogic {
    pub(crate) fn record_input_command(&mut self, command: &GameCommand) {
        if let Some(message) =
            game_command_to_message_in(command, self.receiving_module_content.as_ref())
        {
            self.replay_pending.recorded_messages.push(message);
        }
    }

    /// Dispatch one non-lifecycle source message at the borrowed command cursor.
    pub(crate) fn dispatch_admitted_message_owned(
        &mut self,
        message: &GameMessage,
    ) -> Vec<GameCommand> {
        assert!(
            !matches!(
                message.get_type(),
                GameMessageType::ClearGameData | GameMessageType::NewGame
            ),
            "lifecycle requires the driving Engine command boundary"
        );
        apply_replay_messages_in(
            &mut self.replay_pending,
            std::slice::from_ref(message),
            self.receiving_module_content.as_ref(),
        );
        let mut commands = std::mem::take(&mut self.replay_pending.commands);
        // GameLogicDispatch.cpp resolves the issuing player's selected AI group
        // at this cursor. A selection earlier in this very frame may have changed
        // it. Keep explicit sources and player-wide operations independent.
        use GameMessageType::*;
        if !matches!(
            message.get_type(),
            CreateSelectedGroup(..)
                | CreateSelectedGroupNoSound(..)
                | RemoveFromSelectedGroup(..)
                | DestroySelectedGroup(..)
                | EnableRetaliationMode(..)
                | PurchaseScience(..)
                | PlaceBeacon(..)
                | RemoveBeacon(..)
                | SetBeaconText(..)
        ) {
            for command in &mut commands {
                if command.selected_units.is_empty() {
                    command.selected_units = self.player_selected_objects(command.player_id);
                }
            }
        }
        commands
    }

    /// Open the startup replay and apply its seed to this candidate immediately.
    pub(crate) fn playback_replay_owned(
        &mut self,
        filename: String,
    ) -> std::io::Result<(bool, Option<u32>)> {
        let admitted = self.replay_pending.playback_file_owned(filename, false)?;
        let seed = if admitted { self.admit_replay_random_seed() } else { None };
        Ok((admitted, seed))
    }

    /// Complete UI playback admission after the old world has been cleared.
    pub(crate) fn admit_prepared_replay_owned(
        &mut self,
        admission: game_engine::common::recorder::RecorderPlaybackAdmission,
    ) -> std::io::Result<(bool, Option<u32>)> {
        let admitted = self.replay_pending.admit_prepared_playback_owned(admission)?;
        let seed = if admitted { self.admit_replay_random_seed() } else { None };
        Ok((admitted, seed))
    }
}

impl ReplayPendingState {
    pub(crate) fn recorder_owned(&self) -> &game_engine::common::recorder::Recorder {
        &self.recorder
    }

    /// Engine reset/save commit only. GameLogic transient clear deliberately
    /// leaves the admitted file/reader alive, as C++ GameLogic::reset does.
    pub(crate) fn reset_recorder_owned(&mut self, inputs: RecorderOwnerInputs) {
        self.clear();
        self.recorder.reset_owned(inputs);
    }

    /// GameLogic.cpp2010: after preload/default camera, before start-position focus.
    pub(crate) fn initialize_replay_controls_owned(&mut self) -> bool {
        self.recorder.init_controls();
        self.recorder
            .take_controls_visibility_owned()
            .expect("explicit Recorder controls effect")
    }

    pub(crate) fn take_recorder_effects_owned(&mut self) -> RecorderOwnerEffects {
        self.recorder.take_owner_effects()
    }

    /// A script ending the match uses the same host boundary as a Recorder clear.
    pub(crate) fn enqueue_script_clear_game_data(&mut self) {
        self.lifecycle_messages
            .push(GameMessage::new(GameMessageType::ClearGameData));
    }

    pub(crate) fn take_lifecycle_messages_owned(&mut self) -> Vec<GameMessage> {
        std::mem::take(&mut self.lifecycle_messages)
    }

    /// Worker-local reader moves with GameLogic through StartupLoadResult.
    pub(crate) fn playback_file_owned(
        &mut self,
        filename: String,
        in_game: bool,
    ) -> std::io::Result<bool> {
        let admitted = self.recorder.playback_file_owned(filename, in_game);
        let output = self.recorder.drain_pending_commands();
        apply_replay_messages(self, &output);
        admitted
    }

    pub(crate) fn load_replay_header_owned(
        &mut self,
        filename: String,
    ) -> std::io::Result<ReplayHeader> {
        self.recorder.load_replay_header(filename)
    }

    pub(crate) fn prepare_playback_owned(
        &mut self,
        filename: String,
        in_game: bool,
    ) -> game_engine::common::recorder::RecorderPlaybackAdmission {
        self.recorder.prepare_playback_owned(filename, in_game)
    }

    pub(crate) fn admit_prepared_playback_owned(
        &mut self,
        admission: game_engine::common::recorder::RecorderPlaybackAdmission,
    ) -> std::io::Result<bool> {
        let result = self.recorder.admit_prepared_playback_owned(admission);
        let output = self.recorder.drain_pending_commands();
        apply_replay_messages(self, &output);
        result
    }

    pub(crate) fn reset_recorder_for_match_owned(&mut self, map: String, seed: u32) {
        let mut inputs = self
            .recorder
            .owner_inputs()
            .expect("native Recorder has explicit inputs")
            .clone();
        inputs.map = map;
        inputs.seed = seed;
        self.reset_recorder_owned(inputs);
    }

    pub(crate) fn recording_lobby_owned(
        &mut self,
        info: game_engine::common::recorder::ReplayGameInfo,
        local_index: i32,
    ) {
        self.recorder.set_recording_lobby(info, local_index);
    }

    pub(crate) fn replay_version_differs_owned(
        &mut self,
        filename: String,
    ) -> std::io::Result<bool> {
        // C++ testVersionPlayback intentionally uses a forPlayback header probe
        // on this Recorder; confirmation retains its actual selected GameInfo.
        self.recorder.test_version_playback(filename)
    }

    pub(crate) fn stop_recording_owned(&mut self) {
        self.recorder.stop_recording();
    }

    pub(crate) fn stop_playback_owned(&mut self) {
        self.recorder.stop_playback();
        let output = self.recorder.drain_pending_commands();
        apply_replay_messages(self, &output);
    }

    #[cfg(test)]
    pub(crate) fn record_command_owned(&mut self, command: &GameCommand) {
        if let Some(message) = game_command_to_message(command) {
            self.recorded_messages.push(message);
        }
    }

    /// Original NewGame payload is admitted by its receiving engine dispatcher,
    /// never reconstructed from Core difficulty/rank/FPS globals.
    pub(crate) fn record_new_game_owned(
        &mut self,
        mode: GameMode,
        seed: u32,
        difficulty: i32,
        rank: i32,
        max_fps: i32,
    ) {
        self.recorder.set_recording_seed(seed);
        let mut message = GameMessage::new(GameMessageType::NewGame);
        for argument in [game_mode_to_new_game_code(mode), difficulty, rank, max_fps] {
            message.append_integer_argument(argument);
        }
        self.recorded_messages.push(message);
    }

    pub(crate) fn record_camera_owned(&mut self, pose: ReplayCameraPose) {
        // All six source observations are supplied, including valid zero cursor/pixel.
        self.recorded_messages.push(replay_camera_to_message(pose));
    }

    pub(crate) fn record_team_slot_owned(
        &mut self,
        player_index: i32,
        slot: u8,
        action: TeamSlotAction<'_>,
    ) {
        if self.recorder.is_playback() {
            return;
        }
        self.recorded_messages
            .push(team_slot_message(player_index, slot, action));
    }

    pub(crate) fn logic_crc_due_owned(&self, frame: u32) -> bool {
        let interval = self.recorder.get_game_info().get_crc_interval();
        // C++ GameLogic.cpp:3629: `(m_frame % TheGameInfo->getCRCInterval()) == 0`
        // (includes frame 0 so initial-state desyncs are caught immediately).
        // AI commands can re-enter this phase in the same frame. The
        // recorder accepts only the first batch, so avoid a second world CRC.
        self.last_recorder_update_frame != Some(frame) && interval > 0 && frame % interval == 0
    }

    /// Complete the current compatibility command phase through the same
    /// receiving admission kernel. Native suspension consumes the batch itself.
    pub(crate) fn flush_owned(
        &mut self,
        frame: u32,
        host_queue: &mut VecDeque<GameCommand>,
        state_crc: u32,
        local_player_index: i32,
        local_player_name_key: Option<&str>,
    ) {
        let Some(mut batch) = self.admit_command_batch_owned(
            frame,
            host_queue,
            state_crc,
            local_player_index,
            local_player_name_key,
        ) else {
            return;
        };
        while let Some(command) = batch.pop_front() {
            match command {
                AdmittedCommand::Queued(command) => host_queue.push_back(command),
                AdmittedCommand::Message(message) => {
                    apply_replay_messages(self, std::slice::from_ref(&message));
                    // C++ processes the single FIFO command list strictly in
                    // order (GameLogic.cpp:2516-2529): a message's effects
                    // complete before any later entry executes. Commands
                    // generated by applying this message therefore take its
                    // sequence position here instead of trailing the whole
                    // batch behind every remaining queued command.
                    host_queue.extend(std::mem::take(&mut self.commands));
                }
            }
        }
        host_queue.extend(std::mem::take(&mut self.commands));
    }

    pub(crate) fn admit_command_batch_owned(
        &mut self,
        frame: u32,
        host_queue: &mut VecDeque<GameCommand>,
        state_crc: u32,
        local_player_index: i32,
        local_player_name_key: Option<&str>,
    ) -> Option<AdmittedCommandBatch> {
        if self.last_recorder_update_frame == Some(frame) {
            return None;
        }
        let routed = self.take_incoming();
        let (crc_taps, mut direct_taps): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.recorded_messages)
                .into_iter()
                .partition(|message| matches!(message.get_type(), GameMessageType::LogicCRC(_)));
        direct_taps.extend(routed.iter().cloned());
        direct_taps.extend(crc_taps);
        let playback = self.recorder.is_playback();
        let posted_crc = if self.logic_crc_due_owned(frame) {
            let crc = if self.last_logic_crc_frame == frame {
                self.last_logic_crc
            } else {
                state_crc
            };
            if self.last_logic_crc_frame != frame {
                let mut message =
                    GameMessage::with_player(GameMessageType::LogicCRC(crc), local_player_index);
                message.append_boolean_argument(playback);
                direct_taps.push(message);
                self.last_logic_crc = crc;
                self.last_logic_crc_frame = frame;
            }
            Some(crc)
        } else {
            None
        };
        if playback {
            direct_taps.retain(keep_command_during_playback);
        }
        self.recorder.update_owned(frame, &direct_taps);
        let messages = if playback {
            if let Some(crc) = posted_crc {
                self.recorder
                    .handle_crc_message_with_name_key(crc, false, local_player_name_key);
            }
            host_queue.retain(|command| game_command_to_message(command).is_none());
            // Source command list retains allowed live commands before file commands.
            direct_taps.extend(self.recorder.drain_pending_commands());
            direct_taps
        } else {
            let mut messages = routed;
            messages.extend(self.recorder.drain_pending_commands());
            messages
        };
        self.last_recorder_update_frame = Some(frame);
        let mut queued = std::mem::take(host_queue);
        queued.extend(std::mem::take(&mut self.commands));
        Some(AdmittedCommandBatch::new(queued, messages))
    }
}

#[cfg(test)]
#[path = "owner_tests.rs"]
mod tests;

impl ReplayPendingState {
    /// Source GameLogic.cpp2010 initializes controls after a real World exists,
    /// not while opening the high-level replay directory. Retain its existing
    /// typed owner effect for the actual UI receiver, without a process hook.
    pub(crate) fn initialize_admitted_replay_controls_owned(&mut self) {
        self.recorder.init_controls();
    }
    /// Preserve the existing high-level playback source order: CRC using the
    /// previous Recorder frame, then set frame, then synchronous update.
    pub(crate) fn update_high_level_playback_recorder_owned(&mut self, crc: u32, frame: u32) {
        self.recorder.notify_logic_crc(crc, 0);
        self.recorder.set_current_frame(frame);
        self.recorder.update();
        let output = self.recorder.drain_pending_commands();
        apply_replay_messages(self, &output);
    }
}

#[cfg(feature = "game_client")]
impl ReplayPendingState {
    /// A detached, validated stream for timeline indexing. No lifecycle,
    /// camera, team or simulation messages reach the active replay.
    #[cfg(gpui_menu_native)]
    pub(crate) fn replay_index_reader(
        &self,
    ) -> Result<game_engine::common::recorder::Recorder, String> {
        Ok(self.reopen_for_seek()?.recorder)
    }

    /// Prepare an independent reader from the same profile without consuming
    /// any commands, random state or UI effects on the visible replay.
    pub(crate) fn reopen_for_seek(&self) -> Result<Self, String> {
        let old = self.recorder_owned();
        if !old.is_playback() || old.get_current_replay_filename().is_empty() {
            return Err("There is no active replay to rewind.".into());
        }
        let mut reader = Self::default();
        reader.reset_recorder_owned(old.owner_inputs().ok_or("Replay profile unavailable.")?.clone());
        if !reader.playback_file_owned(old.get_current_replay_filename().to_owned(), false)
            .map_err(|error| format!("Could not reopen the replay: {error}"))?
        {
            return Err("The replay file is no longer readable.".into());
        }
        let new = reader.recorder_owned();
        let a = old.get_game_info();
        let b = new.get_game_info();
        if old.current_replay_frame_count() != new.current_replay_frame_count()
            || old.get_game_mode() != new.get_game_mode()
            || a.seed != b.seed || a.map != b.map || a.map_crc != b.map_crc
        {
            return Err("The replay file has changed. Reopen it from the replay library.".into());
        }
        Ok(reader)
    }
}
