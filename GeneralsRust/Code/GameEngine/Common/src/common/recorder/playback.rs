use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use super::codec::{arg_data_type_from_u8, decode_replay_type_id, keep_command_during_playback};
use super::header;
use super::stats::CrcInfo;
use super::{Recorder, RecorderMode, ReplayHeader};
use crate::common::ini::ini_game_data::get_global_data;
use crate::common::message_stream::{
    GameMessage, GameMessageArgumentDataType, GameMessageArgumentType, GameMessageType,
};
use crate::common::random_value::{init_game_logic_random, init_random_with_seed};
use crate::common::version::get_version;

impl Recorder {
    /// Update for playback mode
    /// Matches C++ RecorderClass::updatePlayback() from Recorder.cpp:415-432
    pub(super) fn update_playback(&mut self) {
        // Cull bad commands that user shouldn't execute during playback
        self.cull_bad_commands();

        if self.next_frame == -1 {
            // No more commands to execute
            return;
        }

        // Current frame comes from the frame provider when available
        let cur_frame = if self.doing_analysis {
            self.next_frame as u32
        } else {
            self.get_current_frame()
        };

        // While there are commands to queue for this frame, do it
        while self.next_frame == cur_frame as i32 {
            self.append_next_command();
            self.read_next_frame();
        }
    }

    /// Prevent user from giving commands during playback
    /// Matches C++ RecorderClass::cullBadCommands() from Recorder.cpp:1436-1454
    fn cull_bad_commands(&mut self) {
        if self.doing_analysis {
            return;
        }

        if let Some(cull) = self
            .command_cull
            .as_ref()
            .filter(|_| self.owner_inputs.is_none())
        {
            cull();
        }
        self.pending_commands.retain(keep_command_during_playback);
    }

    /// Append next command from file to command list
    /// Matches C++ RecorderClass::appendNextCommand() from Recorder.cpp:1212-1316
    pub(super) fn append_next_command(&mut self) {
        let parsed = {
            let Some(file) = self.file.as_mut() else {
                return;
            };

            let mut buf4 = [0u8; 4];
            let mut buf1 = [0u8; 1];

            if file.read_exact(&mut buf4).is_err() {
                None
            } else {
                let message_type_id = u32::from_le_bytes(buf4);
                let player_index = if file.read_exact(&mut buf4).is_err() {
                    None
                } else {
                    Some(i32::from_le_bytes(buf4))
                };
                let num_types = if file.read_exact(&mut buf1).is_err() {
                    None
                } else {
                    Some(buf1[0] as usize)
                };

                match (player_index, num_types) {
                    (Some(player_index), Some(num_types)) => {
                        let mut type_headers: Vec<(GameMessageArgumentDataType, u8)> =
                            Vec::with_capacity(num_types);
                        let mut headers_ok = true;
                        for _ in 0..num_types {
                            if file.read_exact(&mut buf1).is_err() {
                                headers_ok = false;
                                break;
                            }
                            let data_type = match arg_data_type_from_u8(buf1[0]) {
                                Ok(value) => value,
                                Err(err) => {
                                    log::error!("Invalid argument type in replay: {}", err);
                                    headers_ok = false;
                                    break;
                                }
                            };
                            if file.read_exact(&mut buf1).is_err() {
                                headers_ok = false;
                                break;
                            }
                            type_headers.push((data_type, buf1[0]));
                        }
                        if !headers_ok {
                            None
                        } else {
                            let mut args: Vec<GameMessageArgumentType> = Vec::new();
                            let mut args_ok = true;
                            for (data_type, count) in type_headers {
                                for _ in 0..count {
                                    match Self::read_argument(file, data_type) {
                                        Ok(arg) => args.push(arg),
                                        Err(err) => {
                                            log::error!("Failed to read replay argument: {}", err);
                                            args_ok = false;
                                        }
                                    }
                                    if !args_ok {
                                        break;
                                    }
                                }
                                if !args_ok {
                                    break;
                                }
                            }
                            if args_ok {
                                Some((message_type_id, player_index, args))
                            } else {
                                None
                            }
                        }
                    }
                    _ => None,
                }
            }
        };

        let Some((message_type_id, player_index, args)) = parsed else {
            self.next_frame = -1;
            self.stop_playback();
            return;
        };

        let (message_type, consumed) = match decode_replay_type_id(message_type_id, &args) {
            Ok(value) => value,
            Err(err) => {
                log::error!("Failed to decode replay message type: {}", err);
                self.next_frame = -1;
                self.stop_playback();
                return;
            }
        };

        let mut msg = GameMessage::with_player(message_type, player_index);
        for arg in args.into_iter().skip(consumed) {
            self.append_argument_to_message(&mut msg, arg);
        }

        if let GameMessageType::LogicCRC(crc) = msg.get_type() {
            let crc = *crc;
            // File-sourced MSG_LOGIC_CRC is the recorded value (Recorder.cpp:957-964 fromPlayback).
            self.handle_crc_message(crc, player_index, true);
        }
        if matches!(msg.get_type(), &GameMessageType::ClearGameData) {
            return;
        }

        if self.doing_analysis {
            return;
        }

        if let Some(sink) = self
            .command_sink
            .as_ref()
            .filter(|_| self.owner_inputs.is_none())
        {
            sink(msg);
        } else {
            self.pending_commands.push(msg);
        }
    }

    /// Read next frame number from file
    /// Matches C++ RecorderClass::readNextFrame() from Recorder.cpp:1200-1207
    pub(super) fn read_next_frame(&mut self) {
        let Some(ref mut file) = self.file else {
            self.next_frame = -1;
            return;
        };

        let mut buf4 = [0u8; 4];
        if file.read_exact(&mut buf4).is_err() {
            self.next_frame = -1;
            self.stop_playback();
            return;
        }

        self.next_frame = u32::from_le_bytes(buf4) as i32;
    }

    /// Start playback from file
    /// Matches C++ RecorderClass::playbackFile() from Recorder.cpp:1029-1138
    pub fn playback_file(&mut self, filename: String) -> Result<bool, std::io::Error> {
        self.playback_file_with_in_game(filename, self.is_current_game_in_game())
    }

    pub(super) fn playback_file_with_in_game(
        &mut self,
        filename: String,
        in_game: bool,
    ) -> Result<bool, std::io::Error> {
        // Adapter parity: stale queued commands must not survive a new playback session.
        self.pending_commands.clear();

        if !self.doing_analysis && in_game {
            // C++ clears live game data only when playback starts from an active game.
            self.emit_lifecycle(GameMessage::new(GameMessageType::ClearGameData));
        }

        self.mode = RecorderMode::Playback;

        // Read replay header
        let mut header = ReplayHeader::default();
        header.for_playback = true;
        header.filename = filename.clone();

        if !self.read_replay_header(&mut header)? {
            return Ok(false);
        }

        // Validate magic number
        // Already done in read_replay_header

        if self.owner_inputs.is_some() {
            self.owner_effects.pending_map = Some(self.game_info.get_map().to_string());
        } else if let Some(data) = get_global_data() {
            data.write().pending_file = self.game_info.get_map().to_string();
        }

        // Initialize CRC info
        self.crc_info = Some(CrcInfo::new());
        if let Some(ref mut crc) = self.crc_info {
            crc.set_local_player(header.local_player_index as u32);
        }

        let mut difficulty = 0i32;
        let mut rank_points = 0i32;
        let mut max_fps = 0i32;

        if let Some(ref mut file) = self.file {
            let mut buf4 = [0u8; 4];
            file.read_exact(&mut buf4)?;
            difficulty = i32::from_le_bytes(buf4);

            file.read_exact(&mut buf4)?;
            self.original_game_mode = i32::from_le_bytes(buf4);

            file.read_exact(&mut buf4)?;
            rank_points = i32::from_le_bytes(buf4);

            file.read_exact(&mut buf4)?;
            max_fps = i32::from_le_bytes(buf4);
        }

        // Read next frame
        self.read_next_frame();

        // C++ parity: playback header controls replay CRC cadence.
        if self.owner_inputs.is_some() {
            self.owner_effects.crc_interval = Some(self.game_info.get_crc_interval() as i32);
        } else {
            crate::common::crc_debug::set_replay_crc_interval(
                self.game_info.get_crc_interval() as i32
            );
        }

        // Send MSG_NEW_GAME message
        if !self.doing_analysis {
            const GAME_REPLAY: i32 = 3;
            let mut msg = GameMessage::new(GameMessageType::NewGame);
            msg.append_integer_argument(GAME_REPLAY);
            msg.append_integer_argument(difficulty);
            msg.append_integer_argument(rank_points);
            if max_fps != 0 {
                msg.append_integer_argument(max_fps);
            }
            // C++ Recorder.cpp:1123-1134 TheMessageStream->appendMessage(MSG_NEW_GAME).
            self.emit_lifecycle(msg);
            if self.owner_inputs.is_some() {
                self.owner_effects.admitted_seed = Some(self.game_info.get_seed());
            } else {
                init_game_logic_random(self.game_info.get_seed());
                init_random_with_seed(self.game_info.get_seed());
            }
        }

        self.current_replay_filename = filename;
        self.current_replay_frame_count = header.frame_duration;
        if self.owner_inputs.is_none() {
            self.init_controls();
        }
        Ok(true)
    }

    /// Load replay header from file without entering playback mode.
    pub fn load_replay_header(&mut self, filename: String) -> Result<ReplayHeader, std::io::Error> {
        let mut header = ReplayHeader::default();
        header.for_playback = false;
        header.filename = filename;

        if !self.read_replay_header(&mut header)? {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Invalid replay header",
            ));
        }

        Ok(header)
    }

    /// Start replay analysis mode (C++ `analyzeReplay`).
    pub fn analyze_replay(&mut self, filename: String) -> Result<bool, std::io::Error> {
        self.doing_analysis = true;
        self.playback_file(filename)
    }

    /// Check whether replay analysis is still running (C++ `isAnalysisInProgress`).
    pub fn is_analysis_in_progress(&self) -> bool {
        self.mode == RecorderMode::Playback && self.next_frame != -1
    }

    /// Read replay header from file
    /// Matches C++ RecorderClass::readReplayHeader() from Recorder.cpp:792-878
    fn read_replay_header(&mut self, header: &mut ReplayHeader) -> Result<bool, std::io::Error> {
        let filepath = self.get_replay_dir().join(&header.filename);
        let mut file = File::open(&filepath)?;
        if !header::decode_replay_header(&mut file, header, &mut self.game_info)? {
            return Ok(false);
        }
        if header.for_playback {
            self.current_file_position = file.seek(SeekFrom::Current(0))?;
            self.file = Some(file);
        }
        Ok(true)
    }

    /// Stop playback
    /// Matches C++ RecorderClass::stopPlayback() from Recorder.cpp:438-449
    pub fn stop_playback(&mut self) {
        if self.file.is_some() {
            self.file = None;
        }
        self.filename.clear();

        if !self.doing_analysis {
            self.emit_lifecycle(GameMessage::new(GameMessageType::ClearGameData));
        }
    }

    /// Test if replay version matches current version
    /// Matches C++ RecorderClass::testVersionPlayback() from Recorder.cpp:999-1023
    pub fn test_version_playback(&mut self, filename: String) -> Result<bool, std::io::Error> {
        let mut header = ReplayHeader::default();
        header.for_playback = true;
        header.filename = filename;

        if !self.read_replay_header(&mut header)? {
            return Ok(false);
        }

        let version = get_version();
        let version_string_diff = header.version_string != version.get_unicode_version();
        let version_time_string_diff =
            header.version_time_string != version.get_unicode_build_time();
        let version_number_diff = header.version_number != version.get_version_number();
        let (exe_crc, ini_crc): (u32, u32) = self
            .owner_inputs
            .as_ref()
            .map(|owner| (owner.exe_crc, owner.ini_crc))
            .or_else(|| {
                get_global_data().map(|data| {
                    let g = data.read();
                    (g.exe_crc, g.ini_crc)
                })
            })
            .unwrap_or((0, 0));
        let exe_different = version_string_diff
            || version_time_string_diff
            || version_number_diff
            || header.exe_crc != exe_crc;
        let ini_different = header.ini_crc != ini_crc;

        Ok(exe_different || ini_different)
    }
}
