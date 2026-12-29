use chrono::Local;
use std::fs::OpenOptions;
use std::io::Write;

use super::codec::{
    replay_type_id, set_replay_camera_file_args, write_fixed_width_time_t,
    write_system_time_to_file,
};
use super::game_info::format_replay_game_info;
use super::{GAME_NONE, GAME_SHELL, GAME_SINGLE_PLAYER, Recorder, RecorderMode};
use crate::common::ini::ini_game_data::get_global_data;
use crate::common::message_stream::{
    GameMessage, GameMessageArgumentDataType, GameMessageArgumentType, GameMessageType,
    MessageSerializer,
};
use crate::common::version::get_version;

impl Recorder {
    /// Update for recording mode
    /// Matches C++ RecorderClass::updateRecord() from Recorder.cpp:455-503
    pub(super) fn update_record(&mut self) {
        let messages = if self.owner_inputs.is_some() {
            Vec::new()
        } else {
            self.command_source
                .as_ref()
                .map(|source| source())
                .unwrap_or_default()
        };
        self.update_record_messages(messages);
    }

    pub(super) fn update_record_messages(&mut self, messages: Vec<GameMessage>) {
        let mut need_flush = false;
        {
            for msg in messages {
                match msg.get_type() {
                    GameMessageType::NewGame => {
                        let mode = match msg.get_argument(0) {
                            Some(GameMessageArgumentType::Integer(value)) => *value,
                            _ => GAME_NONE,
                        };

                        if mode != GAME_SHELL && mode != GAME_SINGLE_PLAYER && mode != GAME_NONE {
                            let difficulty = match msg.get_argument(1) {
                                Some(GameMessageArgumentType::Integer(value)) => *value,
                                _ => 0,
                            };
                            let rank_points = match msg.get_argument(2) {
                                Some(GameMessageArgumentType::Integer(value)) => *value,
                                _ => 0,
                            };
                            let max_fps = match msg.get_argument(3) {
                                Some(GameMessageArgumentType::Integer(value)) => *value,
                                _ => 0,
                            };

                            if let Err(err) =
                                self.start_recording(difficulty, mode, rank_points, max_fps)
                            {
                                log::error!("Failed to start replay recording: {}", err);
                            }
                        }
                    }
                    GameMessageType::ClearGameData => {
                        if self.file.is_some() {
                            if let Err(err) = self.write_to_file(&msg) {
                                log::error!("Failed to write replay command: {}", err);
                            }
                            self.stop_recording();
                        }
                        self.filename.clear();
                    }
                    _ => {
                        if self.file.is_some()
                            && (self.is_network_message(&msg)
                                || matches!(msg.get_type(), GameMessageType::ReplayProductionV1))
                        {
                            if let Err(err) = self.write_to_file(&msg) {
                                log::error!("Failed to write replay command: {}", err);
                            }
                            need_flush = true;
                        }
                    }
                }
            }
        }

        if need_flush {
            if let Some(file) = self.file.as_mut() {
                if let Err(err) = file.flush() {
                    log::error!("Failed to flush replay file: {}", err);
                }
            }
        }
    }

    /// Start recording to file
    /// Matches C++ RecorderClass::startRecording() from Recorder.cpp:509-673
    pub fn start_recording(
        &mut self,
        difficulty: i32,
        original_game_mode: i32,
        rank_points: i32,
        max_fps: i32,
    ) -> Result<(), std::io::Error> {
        if self
            .owner_inputs
            .as_ref()
            .is_some_and(|owner| owner.replay_directory.as_os_str().is_empty())
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "receiving replay directory was not admitted",
            ));
        }
        if self.file.is_some() {
            log::error!("Starting to record game while game is in progress.");
            return Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "Already recording",
            ));
        }
        let captured_lobby = if let Some(provider) = self
            .lobby_info_provider
            .as_ref()
            .filter(|_| self.owner_inputs.is_none())
        {
            provider()
        } else if let Some(info) = self.pending_lobby.take() {
            Some((info, self.pending_local_index.unwrap_or(-1)))
        } else {
            None
        };

        let selected_match = self.pending_recording_match.take();
        self.reset();
        self.mode = RecorderMode::Record;
        if let Some((mut lobby, local_idx)) = captured_lobby {
            if lobby.map.is_empty() {
                lobby.map = self.game_info.map.clone();
            }
            if lobby.seed == 0 {
                lobby.seed = self.game_info.seed;
            }
            if lobby.crc_interval == 0 {
                lobby.set_crc_interval(100);
            }
            self.game_info = lobby;
            self.pending_local_index = Some(local_idx);
        } else {
            self.game_info.set_crc_interval(100);
            self.pending_local_index = None;
        }

        if let Some((seed, enhanced)) = selected_match {
            self.game_info.set_seed(seed);
            self.game_info.set_enhanced_rules(enhanced);
        }

        // Get replay directory
        let mut filepath = self.get_replay_dir();

        // Create directory if it doesn't exist
        std::fs::create_dir_all(&filepath)?;

        // Build filename
        self.filename = format!(
            "{}{}",
            self.get_last_replay_filename(),
            self.get_replay_extension()
        );
        filepath.push(&self.filename);

        // Open file for writing
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&filepath)?;

        // Write "GENREP" header (matches Recorder.cpp:529)
        file.write_all(b"GENREP")?;

        // Reserve space for stats (Recorder.cpp:531-549)
        // Start time
        write_fixed_width_time_t(&mut file, 0)?;
        // End time
        write_fixed_width_time_t(&mut file, 0)?;
        // Frame duration
        file.write_all(&0u32.to_le_bytes())?;
        // Desync flag
        file.write_all(&[0u8])?;
        // Quit early flag
        file.write_all(&[0u8])?;
        // Player disconnect flags (MAX_SLOTS = 8)
        for _ in 0..8 {
            file.write_all(&[0u8])?;
        }

        // Write replay name (Recorder.cpp:552-555: TheGameText->fetch("GUI:LastReplay"))
        let replay_name = Self::resolve_last_replay_name();
        self.write_unicode_string(&mut file, &replay_name)?;

        // Write system time (Recorder.cpp:557-560)
        write_system_time_to_file(&mut file, Local::now())?;

        // Write version info (Recorder.cpp:562-572)
        let version = get_version();
        let version_string = version.get_unicode_version();
        let version_time_string = version.get_unicode_build_time();
        let version_number: u32 = version.get_version_number();
        let (exe_crc, ini_crc): (u32, u32) = self
            .owner_inputs
            .as_ref()
            .map(|owner| (owner.exe_crc, owner.ini_crc))
            .or_else(|| {
                get_global_data().map(|data| {
                    let g = data.read();
                    (g.files.exe_crc, g.files.ini_crc)
                })
            })
            .unwrap_or((0, 0));

        self.write_unicode_string(&mut file, &version_string)?;
        self.write_unicode_string(&mut file, &version_time_string)?;
        file.write_all(&version_number.to_le_bytes())?;
        file.write_all(&exe_crc.to_le_bytes())?;
        file.write_all(&ini_crc.to_le_bytes())?;

        // Write slot list (Recorder.cpp:581-628) using C++ GameInfoToAsciiString layout.
        let slot_list = format_replay_game_info(&self.game_info);
        self.write_ascii_string(&mut file, &slot_list)?;

        // Write local index (LAN IP match / GameSpy slot / skirmish 0 / SP -1).
        let local_index = self
            .pending_local_index
            .unwrap_or_else(|| self.resolve_local_slot_index());
        self.write_ascii_string(&mut file, &local_index.to_string())?;

        // Write game difficulty (Recorder.cpp:652-653)
        file.write_all(&difficulty.to_le_bytes())?;

        // Write original game mode (Recorder.cpp:655-656)
        file.write_all(&original_game_mode.to_le_bytes())?;

        // Write rank points (Recorder.cpp:658-659)
        file.write_all(&rank_points.to_le_bytes())?;

        // Write max FPS (Recorder.cpp:661-662)
        file.write_all(&max_fps.to_le_bytes())?;

        file.flush()?;
        self.file = Some(file);
        self.log_game_start(slot_list);
        self.original_game_mode = original_game_mode;

        log::info!("Started recording to {}", filepath.display());
        if self.owner_inputs.is_none() {
            self.init_controls();
        }
        Ok(())
    }

    /// C++ `RecorderClass::startRecording` (`Recorder.cpp:552-555`):
    /// `TheGameText->fetch("GUI:LastReplay")`. Falls back to `"LastReplay"`
    /// only when no localized entry for `"GUI:LastReplay"` is loaded.
    fn resolve_last_replay_name() -> String {
        if let Some(localized) =
            crate::common::ini::ini_map_cache::lookup_game_text("GUI:LastReplay")
        {
            if !localized.is_empty() && localized != "GUI:LastReplay" {
                return localized;
            }
        }
        let localized = crate::common::language::Language::get_localized_string("GUI:LastReplay");
        if !localized.is_empty() && localized != "GUI:LastReplay" {
            return localized;
        }
        "LastReplay".to_string()
    }

    /// Stop recording and close file
    /// Matches C++ RecorderClass::stopRecording() from Recorder.cpp:679-695
    pub fn stop_recording(&mut self) {
        self.log_game_end();

        // C++ Recorder.cpp:681-688 — only when TheNetwork && m_wasDesync.
        if self.is_multiplayer() {
            if self.was_desync {
                self.cleanup_replay_file();
            }
            self.was_desync = false;
        }

        if self.file.is_some() {
            // File closed on drop
            self.file = None;
        }
        self.filename.clear();
    }

    /// Write a game message to the recording file
    /// Matches C++ RecorderClass::writeToFile() from Recorder.cpp:700-760
    pub fn write_to_file(&mut self, msg: &GameMessage) -> Result<(), std::io::Error> {
        let frame = self.get_current_frame();
        let Some(ref mut file) = self.file else {
            return Ok(());
        };

        let message_type_id = replay_type_id(msg.get_type())?;

        file.write_all(&frame.to_le_bytes())?;

        file.write_all(&message_type_id.to_le_bytes())?;
        file.write_all(&msg.get_player_index().to_le_bytes())?;

        let mut args = match msg.get_type() {
            GameMessageType::SetReplayCamera(coord, angle, zoom) => {
                set_replay_camera_file_args(msg, coord, *angle, *zoom)
            }
            _ => {
                // GameLogicDispatch.cpp:1509-1578 reads the selection before
                // subsequent orders. The dense serializer omits these payloads.
                use GameMessageArgumentType as Arg;
                use GameMessageType as Msg;
                let mut args = match msg.get_type() {
                    Msg::CreateSelectedGroup(replace, ids)
                    | Msg::CreateSelectedGroupNoSound(replace, ids) => {
                        std::iter::once(Arg::Boolean(*replace))
                            .chain(ids.iter().copied().map(Arg::ObjectID))
                            .collect()
                    }
                    Msg::RemoveFromSelectedGroup(ids) => {
                        ids.iter().copied().map(Arg::ObjectID).collect()
                    }
                    Msg::DestroySelectedGroup(team) | Msg::SelectedGroupCommand(team) => {
                        vec![Arg::TeamID(*team)]
                    }
                    ty => MessageSerializer::encode_message_arguments(ty),
                };
                for arg in msg.get_arguments() {
                    args.push(arg.data.clone());
                }
                args
            }
        };
        if matches!(msg.get_type(), GameMessageType::LogicCRC(_))
            && !args
                .iter()
                .any(|arg| matches!(arg, GameMessageArgumentType::Boolean(_)))
        {
            // C++ GameLogic.cpp:3644 — second argument is fromPlayback.
            args.push(GameMessageArgumentType::Boolean(false));
        }

        let mut type_groups: Vec<(GameMessageArgumentDataType, u8)> = Vec::new();
        let mut last_type: Option<GameMessageArgumentDataType> = None;

        for arg in &args {
            let arg_type = GameMessageArgumentDataType::from(arg);
            if let Some(last) = last_type {
                if last == arg_type {
                    if let Some((_, count)) = type_groups.last_mut() {
                        if *count == u8::MAX {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                "Too many arguments in replay group",
                            ));
                        }
                        *count += 1;
                    }
                } else {
                    if type_groups.len() == u8::MAX as usize {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "Too many argument groups in replay",
                        ));
                    }
                    type_groups.push((arg_type, 1));
                    last_type = Some(arg_type);
                }
            } else {
                type_groups.push((arg_type, 1));
                last_type = Some(arg_type);
            }
        }

        if type_groups.len() > u8::MAX as usize {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Too many argument groups in replay",
            ));
        }
        file.write_all(&[type_groups.len() as u8])?;
        for (data_type, count) in &type_groups {
            file.write_all(&[Self::arg_data_type_to_u8(*data_type)?])?;
            file.write_all(&[*count])?;
        }

        for arg in &args {
            Self::write_argument(file, arg)?;
        }

        file.flush()?;
        Ok(())
    }
}
