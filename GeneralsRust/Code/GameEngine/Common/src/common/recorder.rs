use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;

use crate::common::message_stream::{GameMessage, GameMessageType};
#[cfg(test)]
use crate::common::message_stream::{Coord3D, ICoord2D};
use crate::common::multiplayer_settings::PLAYERTEMPLATE_OBSERVER;

/// Recorder operating mode
/// Matches C++ RecorderModeType from Recorder.h:23-27
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecorderMode {
    /// Recording gameplay to replay file
    Record,
    /// Playing back a recorded replay
    Playback,
    /// Inactive (shell, saved game, or no replay)
    None,
}

mod codec;
use codec::{read_fixed_width_time_t, read_system_time_from_file};

mod core;

mod game_info;
pub use game_info::{ReplayMenuMetadataLimits, decode_replay_menu_metadata};
use game_info::parse_replay_game_info;

mod header;
pub use header::inspect_replay_header;

mod owner;
pub use owner::{
    RecorderOwnerEffects, RecorderOwnerInputs, RecorderPlaybackAdmission,
    stats_directory_from_config,
};

mod playback;
mod recording;

mod services;
use services::append_game_message_to_the_message_stream;
pub use services::{
    get_recorder, init_recorder, with_recorder, with_recorder_in, with_recorder_mut,
    with_recorder_mut_in,
};

mod stats;
use stats::CrcInfo;

mod types;
pub use types::{ReplayGameInfo, ReplayHeader, ReplaySlot};

/// Recorder class - main replay recording/playback system
/// Matches C++ RecorderClass from Recorder.h:31-131 and Recorder.cpp
pub struct Recorder {
    owner_inputs: Option<RecorderOwnerInputs>,
    owner_effects: RecorderOwnerEffects,
    /// Current mode (record/playback/none)
    mode: RecorderMode,

    /// File handle for reading or writing replay
    file: Option<File>,

    /// Filename of current replay
    filename: String,

    /// Current file position for seeking
    current_file_position: u64,

    /// Next frame number to execute command (playback only)
    next_frame: i32,

    /// Original game mode for replay metadata
    original_game_mode: i32,

    /// Current replay filename (valid during playback)
    current_replay_filename: String,
    current_replay_frame_count: u32,

    /// CRC validation data
    crc_info: Option<CrcInfo>,

    /// Was a desync detected
    was_desync: bool,

    /// Doing offline analysis
    doing_analysis: bool,

    /// Replay game info (slot list, etc.)
    game_info: ReplayGameInfo,

    /// Current frame (if no frame provider is set)
    current_frame: u32,

    /// Optional frame provider for live frame queries
    frame_provider: Option<Arc<dyn Fn() -> u32 + Send + Sync>>,

    /// Optional game-mode provider for multiplayer parity checks.
    game_mode_provider: Option<Arc<dyn Fn() -> i32 + Send + Sync>>,

    /// Optional command source for recording
    command_source: Option<Arc<dyn Fn() -> Vec<GameMessage> + Send + Sync>>,

    /// Optional command sink for playback
    command_sink: Option<Arc<dyn Fn(GameMessage) + Send + Sync>>,

    /// Optional command list culler during playback
    command_cull: Option<Arc<dyn Fn() + Send + Sync>>,

    /// Pending commands when no sink is configured
    pending_commands: Vec<GameMessage>,

    /// Live lobby snapshot used by `startRecording` after `reset()` (C++ TheLAN / TheSkirmishGameInfo).
    pending_lobby: Option<ReplayGameInfo>,
    pending_local_index: Option<i32>,
    /// Selected seed supplied by the owning Main match, including valid zero.
    pending_recording_seed: Option<u32>,
    /// Optional live lobby provider consulted after reset.
    lobby_info_provider: Option<Arc<dyn Fn() -> Option<(ReplayGameInfo, i32)> + Send + Sync>>,
    /// C++ `TheWindowManager->winHide` hook for ReplayControl.wnd.
    replay_control_hook: Option<Arc<dyn Fn(bool) + Send + Sync>>,
    replay_controls_hidden: bool,
    /// C++ `ThePlayerList->getNthPlayer(i)->getPlayerNameKey()` for CRC same-player test.
    player_name_key_provider: Option<Arc<dyn Fn(i32) -> Option<String> + Send + Sync>>,
}

const GAME_SINGLE_PLAYER: i32 = 0;
const GAME_SHELL: i32 = 4;
const GAME_NONE: i32 = 6;
/// Retail 32-bit C++ Generals Zero Hour header writes 4-byte little-endian `time_t`.
const REPLAY_TIME_T_BYTES: u64 = 4;
const REPLAY_SYSTEM_TIME_BYTES: usize = 16;
const REPLAY_STATS_OFFSET: u64 = 6;
const REPLAY_END_TIME_OFFSET: u64 = REPLAY_STATS_OFFSET + REPLAY_TIME_T_BYTES;
const REPLAY_FRAME_DURATION_OFFSET: u64 = REPLAY_END_TIME_OFFSET + REPLAY_TIME_T_BYTES;
const REPLAY_DESYNC_OFFSET: u64 = REPLAY_FRAME_DURATION_OFFSET + 4;
const REPLAY_QUIT_EARLY_OFFSET: u64 = REPLAY_DESYNC_OFFSET + 1;
const REPLAY_PLAYER_DISCONNECTS_OFFSET: u64 = REPLAY_QUIT_EARLY_OFFSET + 1;
const _REPLAY_FIXED_HEADER_SIZE: usize = REPLAY_PLAYER_DISCONNECTS_OFFSET as usize + 8;

#[cfg(test)]
#[path = "recorder/legacy_fixture_isolation.rs"]
mod legacy_fixture_isolation;

#[cfg(test)]
#[path = "recorder/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "recorder/owner_tests.rs"]
mod owner_tests;
