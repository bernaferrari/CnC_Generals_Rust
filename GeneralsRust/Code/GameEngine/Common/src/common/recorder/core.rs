use std::path::PathBuf;
use std::sync::Arc;

use super::owner::{RecorderOwnerEffects, RecorderOwnerInputs};
use super::{GAME_NONE, GAME_SHELL, GAME_SINGLE_PLAYER, Recorder, RecorderMode, ReplayGameInfo};
use crate::common::ini::ini_game_data::get_global_data;
use crate::common::message_stream::{GameMessage, is_network_command_message};
use crate::common::random_value::get_game_logic_random_seed;

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

impl Recorder {
    /// Constructor
    /// Matches C++ RecorderClass::RecorderClass() from Recorder.cpp:340-355
    pub fn new() -> Self {
        Self::construct(None)
    }

    /// Construct a detached receiving Recorder without consulting ambient state.
    pub fn new_owned(inputs: RecorderOwnerInputs) -> Self {
        Self::construct(Some(inputs))
    }

    fn construct(owner_inputs: Option<RecorderOwnerInputs>) -> Self {
        let mut recorder = Self {
            owner_inputs,
            owner_effects: RecorderOwnerEffects::default(),
            mode: RecorderMode::Record,
            file: None,
            filename: String::new(),
            current_file_position: 0,
            next_frame: 0,
            original_game_mode: 0, // GAME_NONE
            current_replay_filename: String::new(),
            current_replay_frame_count: 0,
            crc_info: None,
            was_desync: false,
            doing_analysis: false,
            game_info: ReplayGameInfo::new(),
            current_frame: 0,
            frame_provider: None,
            game_mode_provider: None,
            command_source: None,
            command_sink: None,
            command_cull: None,
            pending_commands: Vec::new(),
            pending_lobby: None,
            pending_local_index: None,
            pending_recording_seed: None,
            lobby_info_provider: None,
            replay_control_hook: None,
            replay_controls_hidden: true,
            player_name_key_provider: None,
        };

        recorder.init();
        recorder
    }

    /// Initialize the recorder
    /// Matches C++ RecorderClass::init() from Recorder.cpp:370-385
    pub fn init(&mut self) {
        self.original_game_mode = 0; // GAME_NONE
        self.current_replay_filename.clear();
        self.current_replay_frame_count = 0;
        self.mode = RecorderMode::None;
        self.file = None;
        self.filename.clear();
        self.current_file_position = 0;
        self.game_info.clear_slot_list();
        self.game_info.reset();
        self.pending_commands.clear();
        self.pending_recording_seed = None;

        if let Some(owner) = &self.owner_inputs {
            self.game_info.set_map(owner.map.clone());
        } else if let Some(data) = get_global_data() {
            let data = data.read();
            let map = if !data.pending_file.is_empty() {
                data.pending_file.clone()
            } else {
                data.map_name.clone()
            };
            self.game_info.set_map(map);
        } else {
            self.game_info.set_map(String::new());
        }

        self.game_info.set_seed(match &self.owner_inputs {
            Some(owner) => owner.seed,
            None => get_game_logic_random_seed(),
        });

        self.was_desync = false;
        self.doing_analysis = false;
    }

    /// Set the current frame (used when no frame provider is configured)
    pub fn set_current_frame(&mut self, frame: u32) {
        self.current_frame = frame;
    }

    /// Provide a frame callback for live frame queries
    pub fn set_frame_provider(&mut self, provider: Option<Arc<dyn Fn() -> u32 + Send + Sync>>) {
        self.frame_provider = provider;
    }

    /// Provide a callback for querying the active game mode.
    pub fn set_game_mode_provider(&mut self, provider: Option<Arc<dyn Fn() -> i32 + Send + Sync>>) {
        self.game_mode_provider = provider;
    }

    /// Provide a command source for recording
    pub fn set_command_source(
        &mut self,
        source: Option<Arc<dyn Fn() -> Vec<GameMessage> + Send + Sync>>,
    ) {
        self.command_source = source;
    }

    /// Provide a command sink for playback
    pub fn set_command_sink(&mut self, sink: Option<Arc<dyn Fn(GameMessage) + Send + Sync>>) {
        self.command_sink = sink;
    }

    /// Provide a command culler callback used during playback
    pub fn set_command_cull(&mut self, cull: Option<Arc<dyn Fn() + Send + Sync>>) {
        self.command_cull = cull;
    }

    /// Snapshot used by the next `start_recording` after `reset()` (C++ TheSkirmishGameInfo / TheLAN).
    pub fn set_recording_lobby(&mut self, info: ReplayGameInfo, local_index: i32) {
        self.pending_lobby = Some(info);
        self.pending_local_index = Some(local_index);
    }

    /// Admit the owning match seed for the next recording without reseeding
    /// any stream or depending on a process-global boot seed.
    pub fn set_recording_seed(&mut self, seed: u32) {
        self.pending_recording_seed = Some(seed);
    }

    pub fn set_lobby_info_provider(
        &mut self,
        provider: Option<Arc<dyn Fn() -> Option<(ReplayGameInfo, i32)> + Send + Sync>>,
    ) {
        self.lobby_info_provider = provider;
    }

    pub fn set_replay_control_visibility_hook(
        &mut self,
        hook: Option<Arc<dyn Fn(bool) + Send + Sync>>,
    ) {
        self.replay_control_hook = hook;
    }

    pub fn set_player_name_key_provider(
        &mut self,
        provider: Option<Arc<dyn Fn(i32) -> Option<String> + Send + Sync>>,
    ) {
        self.player_name_key_provider = provider;
    }

    /// Live `MSG_LOGIC_CRC` from GameLogic (GameLogic.cpp:3642-3651 / GameLogicDispatch.cpp:1946).
    /// File-sourced CRCs already enqueued in `append_next_command`; live values compare.
    pub fn notify_logic_crc(&mut self, crc: u32, player_index: i32) {
        self.handle_crc_message(crc, player_index, false);
    }
    pub fn replay_controls_are_hidden(&self) -> bool {
        self.replay_controls_hidden
    }

    pub fn saw_crc_mismatch(&self) -> bool {
        self.crc_info
            .as_ref()
            .map(|info| info.saw_crc_mismatch())
            .unwrap_or(false)
    }

    /// Drain any pending commands captured during playback
    pub fn drain_pending_commands(&mut self) -> Vec<GameMessage> {
        std::mem::take(&mut self.pending_commands)
    }

    pub(super) fn get_current_frame(&self) -> u32 {
        self.frame_provider
            .as_ref()
            .filter(|_| self.owner_inputs.is_none())
            .map(|provider| provider())
            .unwrap_or(self.current_frame)
    }

    pub(super) fn resolve_local_slot_index(&self) -> i32 {
        let local_ip = self.game_info.get_local_ip();
        if local_ip != 0 {
            for (index, slot) in self.game_info.slots.iter().enumerate() {
                if slot.is_occupied && slot.ip == local_ip {
                    return index as i32;
                }
            }
        }

        if self.game_info.slots.iter().any(|slot| slot.is_occupied) {
            return 0;
        }

        -1
    }

    pub(super) fn is_network_message(&self, msg: &GameMessage) -> bool {
        is_network_command_message(msg.get_type())
    }

    pub(super) fn is_current_game_in_game(&self) -> bool {
        // C++ GameLogic::isInGame() is `!(m_gameMode == GAME_NONE)` (GameLogic.h:375).
        // GAME_SHELL is in-game, so playback from the shell map must clear first.
        self.game_mode_provider
            .as_ref()
            .filter(|_| self.owner_inputs.is_none())
            .map(|provider| provider() != GAME_NONE)
            .unwrap_or(false)
    }

    /// Reset the recorder to initialized state
    /// Matches C++ RecorderClass::reset() from Recorder.cpp:390-398
    pub fn reset(&mut self) {
        if self.file.is_some() {
            // File will be closed on drop
            self.file = None;
        }
        self.filename.clear();
        self.init();
    }

    /// General update function
    /// Matches C++ RecorderClass::update() from Recorder.cpp:404-410
    pub fn update(&mut self) {
        match self.mode {
            RecorderMode::Record | RecorderMode::None => {
                self.update_record();
            }
            RecorderMode::Playback => {
                self.update_playback();
            }
        }
    }

    /// Get current recorder mode
    /// Matches C++ RecorderClass::getMode() from Recorder.h:83
    pub fn get_mode(&self) -> RecorderMode {
        self.mode
    }

    /// Check if recorder is in playback mode
    pub fn is_playback(&self) -> bool {
        self.mode == RecorderMode::Playback
    }

    /// Check if recorder is recording
    pub fn is_recording(&self) -> bool {
        self.mode == RecorderMode::Record
    }

    /// True when a host shell (GameClient bridge or Main `record_tap`) feeds
    /// this recorder from its own `TheCommandList` and therefore owns the
    /// per-frame `MSG_LOGIC_CRC` posting plus the `updateRecord` flush
    /// cadence. C++ has exactly one poster (`GameLogic::update`,
    /// GameLogic.cpp:3625-3654) and one consumer (`processCommandList`,
    /// GameLogic.cpp:3669); the GameLogic crate's own `update()` CRC site
    /// must stay silent while an external bridge owns the series, or the
    /// `.rep` stream receives two divergent CRC series.
    pub fn logic_crc_posted_externally(&self) -> bool {
        self.owner_inputs.is_some() || self.command_source.is_some()
    }

    /// Get replay directory path
    /// Matches C++ RecorderClass::getReplayDir() from Recorder.cpp:1459-1466
    pub(super) fn get_replay_dir(&self) -> PathBuf {
        if let Some(owner) = &self.owner_inputs {
            return owner.replay_directory.clone();
        }
        let base = get_global_data()
            .map(|data| data.read().get_path_user_data().to_string())
            .filter(|path| !path.trim().is_empty());

        let mut path = if let Some(base) = base {
            PathBuf::from(base)
        } else {
            let mut exe = std::env::current_exe().unwrap_or_default();
            exe.pop();
            exe
        };
        path.push("Replays");
        path
    }

    /// Get replay file extension
    /// Matches C++ RecorderClass::getReplayExtention() from Recorder.cpp:1471-1473
    pub(super) fn get_replay_extension(&self) -> &str {
        ".rep" // From replayExtention const in Recorder.cpp:32
    }

    /// Get default replay filename
    /// Matches C++ RecorderClass::getLastReplayFileName() from Recorder.cpp:1478-1542
    pub(super) fn get_last_replay_filename(&self) -> &str {
        // In DEBUG/INTERNAL with network, generates descriptive name
        // Otherwise returns "00000000" (Recorder.cpp:33)
        "00000000"
    }

    pub fn replay_dir(&self) -> PathBuf {
        self.get_replay_dir()
    }

    pub fn replay_extension(&self) -> &str {
        self.get_replay_extension()
    }

    pub fn last_replay_filename(&self) -> &str {
        self.get_last_replay_filename()
    }

    /// Initialize replay controls UI
    /// Matches C++ RecorderClass::initControls() from Recorder.cpp:1552-1562
    pub fn init_controls(&mut self) {
        // C++: winHide(getMode() != PLAYBACK) on ReplayControl.wnd:ParentReplayControl
        let hide = self.mode != RecorderMode::Playback;
        self.replay_controls_hidden = hide;
        if self.owner_inputs.is_some() {
            self.owner_effects.controls_hidden = Some(hide);
        } else if let Some(hook) = &self.replay_control_hook {
            hook(hide);
        }
    }

    /// Check if this is a multiplayer game
    /// Matches C++ RecorderClass::isMultiplayer() from Recorder.cpp:1565-1588
    pub fn is_multiplayer(&self) -> bool {
        if self.mode == RecorderMode::Playback {
            // Check if any slots are occupied
            for slot in &self.game_info.slots {
                if slot.is_occupied() {
                    return true;
                }
            }
        }

        let mode = self
            .game_mode_provider
            .as_ref()
            .filter(|_| self.owner_inputs.is_none())
            .map(|provider| provider())
            .unwrap_or(self.original_game_mode);

        self.is_multiplayer_for_game_mode(mode)
    }

    pub fn is_multiplayer_for_game_mode(&self, mode: i32) -> bool {
        if self.mode == RecorderMode::Playback
            && self.game_info.slots.iter().any(|slot| slot.is_occupied())
        {
            return true;
        }
        if mode == GAME_SINGLE_PLAYER || mode == GAME_SHELL {
            return false;
        }

        mode != GAME_NONE
    }

    /// Get original game mode
    pub fn get_game_mode(&self) -> i32 {
        self.original_game_mode
    }

    /// Get game info for playback
    pub fn get_game_info(&self) -> &ReplayGameInfo {
        &self.game_info
    }

    /// Get current replay filename (playback only)
    pub fn get_current_replay_filename(&self) -> &str {
        &self.current_replay_filename
    }

    /// Completed logic frames reported by the active playback header.
    /// Older and unfinished recordings may report zero.
    pub fn current_replay_frame_count(&self) -> u32 {
        self.current_replay_frame_count
    }
}
