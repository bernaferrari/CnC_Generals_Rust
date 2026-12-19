use std::io::{Seek, SeekFrom, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use super::codec::write_fixed_width_time_t;
use super::{
    REPLAY_DESYNC_OFFSET, REPLAY_END_TIME_OFFSET, REPLAY_FRAME_DURATION_OFFSET,
    REPLAY_PLAYER_DISCONNECTS_OFFSET, REPLAY_STATS_OFFSET, Recorder,
};
#[cfg(debug_assertions)]
use super::owner::stats_directory_from_config;
#[cfg(debug_assertions)]
use crate::common::ini::ini_game_data::get_global_data;

/// CRC information for sync validation
/// Matches C++ CRCInfo from Recorder.cpp:903-956
#[derive(Debug, Clone)]
pub(super) struct CrcInfo {
    local_player: u32,
    saw_crc_mismatch: bool,
    _skipped_one: bool,
    data: Vec<u32>,
}

impl CrcInfo {
    pub(super) fn new() -> Self {
        Self {
            local_player: u32::MAX,
            saw_crc_mismatch: false,
            _skipped_one: false,
            data: Vec::new(),
        }
    }

    pub(super) fn add_crc(&mut self, val: u32) {
        self.data.push(val);
    }

    pub(super) fn read_crc(&mut self) -> u32 {
        if self.data.is_empty() {
            return 0;
        }
        self.data.remove(0)
    }

    pub(super) fn set_local_player(&mut self, index: u32) {
        self.local_player = index;
    }

    pub(super) fn get_local_player(&self) -> u32 {
        self.local_player
    }

    pub(super) fn set_saw_crc_mismatch(&mut self) {
        self.saw_crc_mismatch = true;
    }

    pub(super) fn saw_crc_mismatch(&self) -> bool {
        self.saw_crc_mismatch
    }
}

impl Recorder {
    /// Log game start
    /// Matches C++ RecorderClass::logGameStart() from Recorder.cpp:43-97
    pub fn log_game_start(&mut self, _options: String) {
        if self.file.is_none() {
            return;
        }

        let start_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        // Seek to start time offset (Recorder.cpp:49-55)
        // const startTimeOffset = 6
        if let Some(ref mut file) = self.file {
            let _ = file.seek(SeekFrom::Start(REPLAY_STATS_OFFSET));
            let _ = write_fixed_width_time_t(file, start_time);
            // Seek back to end
            let _ = file.seek(SeekFrom::End(0));
            let _ = file.flush();
        }

        // Would also write to stats file in DEBUG/INTERNAL builds
    }

    /// Log game end
    /// Matches C++ RecorderClass::logGameEnd() from Recorder.cpp:195-250
    pub(super) fn log_game_end(&mut self) {
        if self.file.is_none() {
            return;
        }

        let end_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let duration: u32 = self.get_current_frame();

        // Seek and write end time at the build-native sizeof(time_t) offset.
        if let Some(ref mut file) = self.file {
            let _ = file.seek(SeekFrom::Start(REPLAY_END_TIME_OFFSET));
            let _ = write_fixed_width_time_t(file, end_time);

            // Write frame duration after both build-native time fields.
            let _ = file.seek(SeekFrom::Start(REPLAY_FRAME_DURATION_OFFSET));
            let _ = file.write_all(&duration.to_le_bytes());

            // Seek back to end
            let _ = file.seek(SeekFrom::End(0));
            let _ = file.flush();
        }

        // Would also write to stats file in DEBUG/INTERNAL builds
    }

    /// Log player disconnect
    /// Matches C++ RecorderClass::logPlayerDisconnect() from Recorder.cpp:99-147
    pub fn log_player_disconnect(&mut self, _player: &str, slot: i32) {
        if self.file.is_none() {
            return;
        }

        if slot < 0 || slot >= 8 {
            log::error!("Attempting to disconnect invalid slot {}", slot);
            return;
        }

        // Seek to disconnect offset (6 + 4 + 4 + 4 + 1 + 1 = 20, then + slot)
        let offset = REPLAY_PLAYER_DISCONNECTS_OFFSET + slot as u64;
        if let Some(ref mut file) = self.file {
            let _ = file.seek(SeekFrom::Start(offset));
            let _ = file.write_all(&[1u8]); // true
            let _ = file.seek(SeekFrom::End(0));
            let _ = file.flush();
        }
    }

    /// Log CRC mismatch (desync)
    /// Matches C++ RecorderClass::logCRCMismatch() from Recorder.cpp:149-193
    pub fn log_crc_mismatch(&mut self) {
        if self.file.is_none() {
            return;
        }

        // Seek to desync offset (6 + 4 + 4 + 4 = 18)
        if let Some(ref mut file) = self.file {
            let _ = file.seek(SeekFrom::Start(REPLAY_DESYNC_OFFSET));
            let _ = file.write_all(&[1u8]); // true
            let _ = file.seek(SeekFrom::End(0));
            let _ = file.flush();
        }

        // C++ Recorder.cpp:169-172 — m_wasDesync only in DEBUG/INTERNAL + m_saveStats.
        #[cfg(debug_assertions)]
        {
            if self
                .owner_inputs
                .as_ref()
                .map(|owner| owner.save_stats)
                .unwrap_or_else(|| {
                    get_global_data()
                        .map(|data| data.read().save_stats)
                        .unwrap_or(false)
                })
            {
                self.was_desync = true;
            }
        }
        log::error!("CRC mismatch recorded");
    }

    /// Handle CRC message for validation
    /// Matches C++ RecorderClass::handleCRCMessage() from Recorder.cpp:957-994
    pub fn handle_crc_message(&mut self, new_crc: u32, player_index: i32, from_playback: bool) {
        let name_key = self
            .player_name_key_provider
            .as_ref()
            .filter(|_| self.owner_inputs.is_none())
            .and_then(|provider| provider(player_index));
        self.handle_crc_message_with_name_key(new_crc, from_playback, name_key.as_deref());
    }

    /// Receiving player attribution, without a retained player-list callback.
    pub fn handle_crc_message_with_name_key(
        &mut self,
        new_crc: u32,
        from_playback: bool,
        name_key: Option<&str>,
    ) {
        let frame = self.get_current_frame();
        let crc_info = match &mut self.crc_info {
            Some(info) => info,
            None => return,
        };

        if from_playback {
            crc_info.add_crc(new_crc);
            return;
        }

        let local_player_index = crc_info.get_local_player() as i32;
        // C++ Recorder.cpp:968-972 — same player if !p or name key == "player{localSlot}".
        let expected_key = format!("player{}", local_player_index);
        let same_player = name_key.map(|key| key == expected_key).unwrap_or(true);
        if same_player || local_player_index < 0 {
            let playback_crc = crc_info.read_crc();

            if frame > 0 && new_crc != playback_crc && !crc_info.saw_crc_mismatch() {
                crc_info.set_saw_crc_mismatch();
                log::error!(
                    "Replay desync at frame {}: recorded 0x{:08X}, current 0x{:08X}",
                    frame,
                    playback_crc,
                    new_crc
                );
            }
        }
    }

    /// Cleanup replay file after desync
    /// Matches C++ RecorderClass::cleanUpReplayFile() from Recorder.cpp:265-330
    pub(super) fn cleanup_replay_file(&mut self) {
        // C++ Recorder.cpp:265-330 — DEBUG/INTERNAL + m_saveStats copies the
        // .rep into m_baseStatsDir. It never deletes the original.
        #[cfg(debug_assertions)]
        {
            if self.filename.is_empty() {
                return;
            }
            let (save_stats, stats_directory) = if let Some(owner) = &self.owner_inputs {
                (owner.save_stats, owner.stats_directory.clone())
            } else {
                let Some(global) = get_global_data() else {
                    return;
                };
                let data = global.read();
                (
                    data.save_stats,
                    stats_directory_from_config(&data.base_stats_dir),
                )
            };
            if !save_stats || stats_directory.as_os_str().is_empty() {
                return;
            }
            let src = self.get_replay_dir().join(&self.filename);
            if !src.exists() {
                return;
            }
            let dest = stats_directory.join(&self.filename);
            if let Some(parent) = dest.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(err) = std::fs::copy(&src, &dest) {
                log::warn!(
                    "Failed to copy replay to stats dir {}: {}",
                    dest.display(),
                    err
                );
            }
        }
    }
}
