use serde::{Deserialize, Serialize};
use std::time::SystemTime;

use crate::common::multiplayer_settings::PLAYERTEMPLATE_OBSERVER;
use crate::game_network::game_info::{GameInfo, SlotState};

/// Replay game information
/// Matches C++ ReplayGameInfo from Recorder.h:10-21
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayGameInfo {
    pub map: String,
    pub seed: u32,
    pub crc_interval: u32,
    pub slots: Vec<ReplaySlot>,
    #[serde(default)]
    pub local_ip: u32,
    #[serde(default)]
    pub in_game: bool,
    #[serde(default)]
    pub in_progress: bool,
    /// C++ GameInfo::getUseStats / m_useStats.
    #[serde(default)]
    pub use_stats: i32,
    /// C++ GameInfo map CRC / size / contents mask.
    #[serde(default)]
    pub map_crc: u32,
    #[serde(default)]
    pub map_size: u32,
    #[serde(default)]
    pub map_contents_mask: u32,
    /// C++ GameInfo::getSuperweaponRestriction.
    #[serde(default)]
    pub superweapon_restriction: u32,
    /// C++ GameInfo::getStartingCash().countMoney().
    #[serde(default)]
    pub starting_cash: u32,
    /// C++ GameInfo::oldFactionsOnly.
    #[serde(default)]
    pub old_factions_only: bool,
}

impl Default for ReplayGameInfo {
    fn default() -> Self {
        Self::new()
    }
}

impl ReplayGameInfo {
    pub fn new() -> Self {
        const MAX_SLOTS: usize = 8;
        Self {
            map: String::new(),
            seed: 0,
            crc_interval: 100, // REPLAY_CRC_INTERVAL from Recorder.cpp:30
            slots: vec![ReplaySlot::default(); MAX_SLOTS],
            local_ip: 0,
            in_game: false,
            in_progress: false,
            use_stats: 0,
            map_crc: 0,
            map_size: 0,
            map_contents_mask: 0,
            superweapon_restriction: 0,
            starting_cash: 0,
            old_factions_only: false,
        }
    }

    pub fn reset(&mut self) {
        self.map.clear();
        self.seed = 0;
        self.slots
            .iter_mut()
            .for_each(|s| *s = ReplaySlot::default());
        self.local_ip = 0;
        self.in_game = false;
        self.in_progress = false;
        self.use_stats = 0;
        self.map_crc = 0;
        self.map_size = 0;
        self.map_contents_mask = 0;
        self.superweapon_restriction = 0;
        self.starting_cash = 0;
        self.old_factions_only = false;
    }

    pub fn set_map(&mut self, map: String) {
        self.map = map;
    }

    pub fn get_map(&self) -> &str {
        &self.map
    }

    pub fn set_seed(&mut self, seed: u32) {
        self.seed = seed;
    }

    pub fn get_seed(&self) -> u32 {
        self.seed
    }

    pub fn set_crc_interval(&mut self, interval: u32) {
        self.crc_interval = interval;
    }

    pub fn get_crc_interval(&self) -> u32 {
        self.crc_interval
    }

    pub fn clear_slot_list(&mut self) {
        self.slots
            .iter_mut()
            .for_each(|s| *s = ReplaySlot::default());
    }

    pub fn enter_game(&mut self) {
        self.in_game = true;
    }

    pub fn start_game(&mut self, _timestamp: u64) {
        self.in_game = true;
        self.in_progress = true;
    }

    pub fn end_game(&mut self) {
        self.in_game = false;
        self.in_progress = false;
    }

    pub fn get_slot(&self, index: usize) -> Option<&ReplaySlot> {
        self.slots.get(index)
    }

    pub fn get_slot_mut(&mut self, index: usize) -> Option<&mut ReplaySlot> {
        self.slots.get_mut(index)
    }

    pub fn set_local_ip(&mut self, ip: u32) {
        self.local_ip = ip;
    }

    pub fn get_local_ip(&self) -> u32 {
        self.local_ip
    }

    pub fn apply_network_info(&mut self, info: &GameInfo) {
        self.map = info.get_map().to_string();
        self.seed = info.get_seed().max(0) as u32;
        self.crc_interval = info.get_crc_interval().max(0) as u32;

        for slot_index in 0..self.slots.len() {
            if let Some(net_slot) = info.get_slot(slot_index) {
                let replay_slot = &mut self.slots[slot_index];
                replay_slot.name = net_slot.get_name().to_string();
                replay_slot.ip = net_slot.get_ip();
                replay_slot.is_human = net_slot.is_human();
                replay_slot.is_occupied = net_slot.is_occupied();
                replay_slot.player_template = net_slot.get_player_template();
                replay_slot.is_observer = replay_slot.player_template == PLAYERTEMPLATE_OBSERVER;
            } else if let Some(slot) = self.slots.get_mut(slot_index) {
                *slot = ReplaySlot::default();
            }
        }
    }

    pub fn to_game_info(&self) -> GameInfo {
        let mut info = GameInfo::new();
        info.set_map(self.map.clone());
        info.set_seed(self.seed as i32);
        info.set_crc_interval(self.crc_interval as i32);
        info.set_local_ip(self.local_ip);

        for (slot_index, slot) in self.slots.iter().enumerate() {
            if let Some(game_slot) = info.get_slot_mut(slot_index) {
                if slot.is_occupied {
                    let state = if slot.is_human {
                        SlotState::Player
                    } else {
                        SlotState::MedAI
                    };
                    let name = if slot.is_human {
                        slot.name.clone()
                    } else {
                        String::new()
                    };
                    game_slot.set_state(state, name, slot.ip);
                    game_slot.set_player_template(if slot.is_observer {
                        PLAYERTEMPLATE_OBSERVER
                    } else {
                        slot.player_template
                    });
                } else {
                    game_slot.set_state(SlotState::Closed, String::new(), 0);
                }
            }
        }

        info
    }
}

/// Replay slot information
/// Matches C++ GameSlot data used in ReplayGameInfo
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplaySlot {
    pub name: String,
    pub ip: u32,
    pub is_human: bool,
    pub is_observer: bool,
    pub is_occupied: bool,
    /// C++ GameSlot::m_color, or -1 for random.
    #[serde(default = "replay_slot_unset")]
    pub color: i32,
    /// C++ GameSlot::m_playerTemplate.
    #[serde(default = "replay_slot_unset")]
    pub player_template: i32,
    /// C++ GameSlot::m_startPos, or -1 for random.
    #[serde(default = "replay_slot_unset")]
    pub start_pos: i32,
    /// C++ GameSlot::m_teamNumber, or -1 for none.
    #[serde(default = "replay_slot_unset")]
    pub team: i32,
    /// C++ GameSlot::m_NATBehavior.
    #[serde(default)]
    pub nat: i32,
    /// C++ GameSlot port.
    #[serde(default)]
    pub port: u32,
    #[serde(default)]
    pub accepted: bool,
    #[serde(default)]
    pub has_map: bool,
    /// 0 none, 1 easy, 2 medium, 3 hard — C++ SLOT_EASY_AI / MED / BRUTAL.
    #[serde(default)]
    pub ai_difficulty: i32,
    /// Open (not closed) when unoccupied. C++ SLOT_OPEN vs SLOT_CLOSED.
    #[serde(default)]
    pub is_open: bool,
}

fn replay_slot_unset() -> i32 {
    -1
}

impl Default for ReplaySlot {
    fn default() -> Self {
        Self {
            name: String::new(),
            ip: 0,
            is_human: false,
            is_observer: false,
            is_occupied: false,
            color: -1,
            player_template: -1,
            start_pos: -1,
            team: -1,
            nat: 0,
            port: 0,
            accepted: false,
            has_map: false,
            ai_difficulty: 0,
            is_open: false,
        }
    }
}

impl ReplaySlot {
    pub fn get_name(&self) -> &str {
        &self.name
    }

    pub fn get_ip(&self) -> u32 {
        self.ip
    }

    pub fn is_human(&self) -> bool {
        self.is_human
    }

    pub fn is_observer(&self) -> bool {
        self.is_observer
    }

    pub fn is_occupied(&self) -> bool {
        self.is_occupied
    }
}

/// Replay header structure
/// Matches C++ RecorderClass::ReplayHeader from Recorder.h:61-80
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayHeader {
    pub filename: String,
    pub for_playback: bool,
    pub replay_name: String,
    pub time_val: SystemTime,
    pub version_string: String,
    pub version_time_string: String,
    pub version_number: u32,
    pub exe_crc: u32,
    pub ini_crc: u32,
    pub start_time: u64,
    pub end_time: u64,
    pub frame_duration: u32,
    pub quit_early: bool,
    pub desync_game: bool,
    pub player_discons: [bool; 8], // MAX_SLOTS
    pub game_options: String,
    pub local_player_index: i32,
}

impl Default for ReplayHeader {
    fn default() -> Self {
        Self {
            filename: String::new(),
            for_playback: false,
            replay_name: String::new(),
            time_val: SystemTime::now(),
            version_string: env!("CARGO_PKG_VERSION").to_string(),
            version_time_string: String::new(),
            version_number: 1,
            exe_crc: 0,
            ini_crc: 0,
            start_time: 0,
            end_time: 0,
            frame_duration: 0,
            quit_early: false,
            desync_game: false,
            player_discons: [false; 8],
            game_options: String::new(),
            local_player_index: -1,
        }
    }
}
