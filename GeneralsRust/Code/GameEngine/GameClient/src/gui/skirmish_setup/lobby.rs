//! The receiving client's offline options lobby and its C++ v4 snapshot.
use game_engine::common::system::skirmish_game_info::MatchExtras;
use game_engine::System::{CHALLENGE_MAX_SLOTS, ChallengeGameInfoXfer, ChallengeSlotXfer};
use serde::{Deserialize, Serialize};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_arch = "wasm32")]
use web_time::{SystemTime, UNIX_EPOCH};

pub const PLAYERTEMPLATE_RANDOM: i32 = -1;
pub const PLAYERTEMPLATE_OBSERVER: i32 = -2;
pub const PLAYERTEMPLATE_MIN: i32 = PLAYERTEMPLATE_OBSERVER;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SlotState {
    Open = 0,
    Closed = 1,
    EasyAI = 2,
    MedAI = 3,
    BrutalAI = 4,
    Player = 5,
}

impl SlotState {
    pub fn from_ordinal(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Open),
            1 => Some(Self::Closed),
            2 => Some(Self::EasyAI),
            3 => Some(Self::MedAI),
            4 => Some(Self::BrutalAI),
            5 => Some(Self::Player),
            _ => None,
        }
    }

    fn is_ai(self) -> bool {
        matches!(self, Self::EasyAI | Self::MedAI | Self::BrutalAI)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LobbySlot {
    fields: ChallengeSlotXfer,
    ip: u32,
    #[serde(skip)]
    map_missing: bool,
    #[serde(skip)]
    muted: bool,
}

impl Default for LobbySlot {
    fn default() -> Self {
        Self {
            fields: ChallengeSlotXfer::closed(),
            ip: 0,
            map_missing: false,
            muted: false,
        }
    }
}

impl LobbySlot {
    pub fn is_observer(&self) -> bool {
        self.fields.player_template == PLAYERTEMPLATE_OBSERVER
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }
    pub fn set_state(&mut self, state: SlotState, name: String, ip: u32) {
        // C++ GameSlot::setState keeps assignments when only AI difficulty changes.
        let label = match state {
            SlotState::Open => Some("GUI:Open"),
            SlotState::Closed => Some("GUI:Closed"),
            SlotState::EasyAI => Some("GUI:EasyAI"),
            SlotState::MedAI => Some("GUI:MediumAI"),
            SlotState::BrutalAI => Some("GUI:HardAI"),
            SlotState::Player => None,
        };
        if let Some(label) = label {
            if !(self.is_ai() && state.is_ai()) {
                self.fields.color = -1;
                self.fields.start_pos = -1;
                self.fields.player_template = PLAYERTEMPLATE_RANDOM;
                self.fields.team_number = -1;
            }
            self.fields.is_accepted = true;
            self.map_missing = false;
            self.fields.name = label.to_owned();
        } else {
            *self = Self::default();
            self.fields.name = name;
        }
        self.fields.state = state as i32;
        self.ip = ip;
    }

    pub fn get_state(&self) -> SlotState {
        SlotState::from_ordinal(self.fields.state).unwrap_or(SlotState::Closed)
    }

    pub fn is_human(&self) -> bool {
        self.fields.is_human()
    }

    pub fn is_occupied(&self) -> bool {
        self.fields.is_occupied()
    }

    pub fn is_ai(&self) -> bool {
        self.get_state().is_ai()
    }

    pub fn is_player_by_ip(&self, ip: u32) -> bool {
        self.is_human() && self.ip == ip
    }

    pub fn get_ip(&self) -> u32 {
        self.ip
    }

    pub fn get_name(&self) -> &str {
        &self.fields.name
    }

    pub fn set_name(&mut self, name: String) {
        self.fields.name = name;
    }

    pub fn get_color(&self) -> i32 {
        self.fields.color
    }

    pub fn set_color(&mut self, color: i32) {
        self.fields.color = color;
    }

    pub fn get_start_pos(&self) -> i32 {
        self.fields.start_pos
    }

    pub fn set_start_pos(&mut self, start_pos: i32) {
        self.fields.start_pos = start_pos;
    }

    pub fn get_player_template(&self) -> i32 {
        self.fields.player_template
    }

    pub fn set_player_template(&mut self, player_template: i32) {
        self.fields.player_template = player_template;
        if player_template <= PLAYERTEMPLATE_MIN {
            self.fields.start_pos = -1;
        }
    }

    pub fn get_team_number(&self) -> i32 {
        self.fields.team_number
    }

    pub fn set_team_number(&mut self, team_number: i32) {
        self.fields.team_number = team_number;
    }

    pub fn has_map(&self) -> bool {
        !self.map_missing
    }

    pub fn set_map_availability(&mut self, available: bool) {
        if self.is_human() {
            self.map_missing = !available;
        }
    }

    pub(crate) fn is_accepted(&self) -> bool {
        self.fields.is_accepted
    }

    #[cfg(any(feature = "legacy_menus", test))]
    pub(crate) fn set_accept(&mut self) {
        self.fields.is_accepted = true;
    }

    #[cfg(any(feature = "legacy_menus", test))]
    pub(crate) fn un_accept(&mut self) {
        if self.is_human() {
            self.fields.is_accepted = false;
        }
    }

    pub fn save_off_original_info(&mut self) {
        self.fields.orig_color = self.fields.color;
        self.fields.orig_start_pos = self.fields.start_pos;
        self.fields.orig_player_template = self.fields.player_template;
    }

    pub fn snapshot(&self) -> ChallengeSlotXfer {
        self.fields.clone()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LobbyPreferences {
    slots: [LobbySlot; CHALLENGE_MAX_SLOTS],
    crc_interval: i32,
    map_mask: i32,
    old_factions_only: bool,
}

#[derive(Debug, Clone)]
pub struct SkirmishLobby {
    slots: [LobbySlot; CHALLENGE_MAX_SLOTS],
    map_name: String,
    map_crc: u32,
    map_size: u32,
    map_mask: i32,
    seed: i32,
    crc_interval: i32,
    preorder_mask: i32,
    local_ip: u32,
    starting_cash: u32,
    superweapon_restriction: u16,
    extras: MatchExtras,
    old_factions_only: bool,
    in_game: bool,
    in_progress: bool,
    game_id: i32,
}

impl Default for SkirmishLobby {
    fn default() -> Self {
        // C++ GameInfo.cpp:298: reset initializes m_startingCash from GlobalData default (10000).
        let default_starting_cash = game_engine::common::ini::get_global_data()
            .map(|data| data.read().balance.default_starting_cash.max(0) as u32)
            .filter(|&cash| cash > 0)
            .unwrap_or(10_000);
        Self {
            slots: Default::default(),
            map_name: "NOMAP".into(),
            map_crc: 0,
            map_size: 0,
            map_mask: 0,
            seed: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i32,
            crc_interval: 100,
            preorder_mask: 0,
            local_ip: 0,
            starting_cash: default_starting_cash,
            superweapon_restriction: 0,
            extras: MatchExtras::default(),
            old_factions_only: false,
            in_game: false,
            in_progress: false,
            game_id: 0,
        }
    }
}

impl SkirmishLobby {
    pub fn reset(&mut self) {
        *self = Self {
            local_ip: self.local_ip,
            ..Self::default()
        };
    }

    pub fn enter_game(&mut self) {
        self.reset();
        self.set_in_game();
    }

    pub fn set_in_game(&mut self) {
        self.in_game = true;
    }

    pub fn is_in_game(&self) -> bool {
        self.in_game
    }

    pub fn is_game_in_progress(&self) -> bool {
        self.in_progress
    }

    pub fn start_game(&mut self, game_id: i32) {
        self.game_id = game_id;
        for slot in &mut self.slots {
            if !slot.is_occupied() {
                slot.set_state(SlotState::Closed, String::new(), 0);
            }
            // GameLogic.cpp:1209-1212. The offline host resolves random
            // choices after this fresh launch snapshot. Restores bypass Start.
            slot.save_off_original_info();
        }
        self.in_progress = true;
    }

    pub fn get_slot(&self, index: usize) -> Option<&LobbySlot> {
        self.slots.get(index)
    }

    pub fn get_slot_mut(&mut self, index: usize) -> Option<&mut LobbySlot> {
        self.slots.get_mut(index)
    }

    pub fn get_num_players(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_occupied()).count()
    }

    pub fn get_local_slot_num(&self) -> i32 {
        if self.in_game {
            self.slots
                .iter()
                .position(|slot| slot.is_player_by_ip(self.local_ip))
                .map_or(-1, |index| index as i32)
        } else {
            -1
        }
    }

    pub fn am_i_host(&self) -> bool {
        self.get_local_slot_num() == 0
    }

    pub fn get_local_ip(&self) -> u32 {
        self.local_ip
    }

    pub fn set_local_ip(&mut self, ip: u32) {
        self.local_ip = ip;
    }

    pub fn get_map(&self) -> &str {
        &self.map_name
    }

    pub fn set_map(&mut self, map: String) {
        self.map_name = map;
    }

    pub fn set_map_crc(&mut self, crc: u32) {
        self.map_crc = crc;
    }

    pub fn set_map_size(&mut self, size: u32) {
        self.map_size = size;
    }

    pub fn set_map_contents_mask(&mut self, mask: i32) {
        self.map_mask = mask;
    }

    pub fn get_map_contents_mask(&self) -> i32 {
        self.map_mask
    }

    /// True when every occupied human slot has accepted current game options
    /// (C++ LanGameOptionsMenu.cpp:323-342).
    pub fn all_humans_accepted(&self) -> bool {
        self.slots
            .iter()
            .filter(|slot| slot.is_human())
            .all(|slot| slot.is_accepted())
    }

    pub fn set_seed(&mut self, seed: i32) {
        self.seed = seed;
    }

    pub fn get_starting_cash(&self) -> u32 {
        self.starting_cash
    }

    pub fn set_starting_cash(&mut self, cash: u32) {
        self.starting_cash = cash;
    }

    pub fn get_superweapon_restriction(&self) -> u16 {
        self.superweapon_restriction
    }

    pub fn set_superweapon_restriction(&mut self, restriction: u16) {
        self.superweapon_restriction = restriction;
    }

    pub fn extras(&self) -> MatchExtras {
        self.extras
    }

    pub fn set_extras(&mut self, extras: MatchExtras) {
        self.extras = extras;
    }

    pub fn old_factions_only(&self) -> bool {
        self.old_factions_only
    }

    pub fn mark_player_as_preorder(&mut self, index: usize) {
        if index < self.slots.len() {
            self.preorder_mask |= 1 << index;
        }
    }

    pub fn is_color_taken(&self, color: i32, ignore: i32) -> bool {
        self.slots
            .iter()
            .enumerate()
            .any(|(i, slot)| i as i32 != ignore && slot.get_color() == color)
    }

    pub fn is_start_position_taken(&self, position: i32, ignore: i32) -> bool {
        self.slots
            .iter()
            .enumerate()
            .any(|(i, slot)| i as i32 != ignore && slot.get_start_pos() == position)
    }

    #[cfg(any(feature = "legacy_menus", test))]
    pub(crate) fn reset_accepted(&mut self) {
        self.slots[0].set_accept();
        for slot in &mut self.slots[1..] {
            slot.un_accept();
        }
    }

    pub fn reset_start_spots(&mut self) {
        for slot in &mut self.slots {
            slot.set_start_pos(-1);
        }
    }

    pub fn adjust_slots_for_map(&mut self, max_players: i32) {
        if max_players <= 0 {
            return;
        }
        let mut open = (max_players as usize).saturating_sub(self.get_num_players());
        for slot in self.slots.iter_mut().filter(|slot| !slot.is_occupied()) {
            let state = if open > 0 {
                open -= 1;
                SlotState::Open
            } else {
                SlotState::Closed
            };
            *slot = LobbySlot::default();
            slot.set_state(state, String::new(), 0);
        }
    }

    pub fn is_sandbox(&self) -> bool {
        let local = self.get_local_slot_num();
        let Some(player) = self.get_slot(local as usize) else {
            return false;
        };
        let team = player.get_team_number();
        self.slots.iter().enumerate().all(|(index, slot)| {
            index as i32 == local
                || !slot.is_occupied()
                || (team >= 0 && slot.get_team_number() == team)
        })
    }

    pub fn is_skirmish(&self) -> bool {
        let local = self.get_local_slot_num();
        let Some(player) = self.get_slot(local as usize) else {
            return false;
        };
        let team = player.get_team_number();
        let mut saw_enemy = false;
        for (index, slot) in self.slots.iter().enumerate() {
            if index as i32 == local || !slot.is_occupied() {
                continue;
            }
            if slot.is_human()
                || (team >= 0 && slot.get_team_number() == team)
                || player.fields.orig_player_template == PLAYERTEMPLATE_OBSERVER
            {
                return false;
            }
            saw_enemy = true;
        }
        saw_enemy
    }

    pub(crate) fn preferences(&self) -> LobbyPreferences {
        LobbyPreferences {
            slots: self.slots.clone(),
            crc_interval: self.crc_interval,
            map_mask: self.map_mask,
            old_factions_only: self.old_factions_only,
        }
    }

    pub(crate) fn restore_preferences(&mut self, preferences: LobbyPreferences) {
        // ParseAsciiStringToGameInfo rejects the complete saved slot list when
        // an occupied slot carries a team outside C++'s four-team range.
        let max_teams = (CHALLENGE_MAX_SLOTS / 2) as i32;
        if preferences.slots.iter().any(|slot| {
            slot.is_occupied()
                && (slot.get_team_number() < -1 || slot.get_team_number() >= max_teams)
        }) {
            return;
        }
        self.slots = preferences.slots;
        // C++ GameInfo::setSlot automatically accepts slot zero.
        self.slots[0].fields.is_accepted = true;
        self.crc_interval = preferences.crc_interval;
        self.map_mask = preferences.map_mask;
        self.old_factions_only = preferences.old_factions_only;
    }

    pub fn snapshot(&self) -> ChallengeGameInfoXfer {
        ChallengeGameInfoXfer {
            preorder_mask: self.preorder_mask,
            crc_interval: self.crc_interval,
            in_game: self.in_game,
            in_progress: self.in_progress,
            surrendered: false,
            game_id: self.game_id,
            slots: std::array::from_fn(|index| self.slots[index].snapshot()),
            local_ip: self.local_ip,
            map_name: self.map_name.clone(),
            map_crc: self.map_crc,
            map_size: self.map_size,
            map_mask: self.map_mask,
            seed: self.seed,
            superweapon_restriction: self.extras.pack(self.superweapon_restriction != 0),
            starting_cash: self.starting_cash,
        }
    }

    /// Convert this lobby into a GENREP `ReplayGameInfo` + local slot index,
    /// matching C++ `Recorder.cpp:586-599` (`GameInfoToAsciiString(TheLAN->GetMyGame())`
    /// and local IP slot match).
    pub fn to_replay_game_info(&self) -> (game_engine::common::recorder::ReplayGameInfo, i32) {
        use game_engine::common::recorder::{ReplayGameInfo, ReplaySlot};

        let mut info = ReplayGameInfo::new();
        info.map = self.map_name.clone();
        info.seed = self.seed as u32;
        info.crc_interval = if self.crc_interval > 0 {
            self.crc_interval as u32
        } else {
            100
        };
        info.local_ip = self.local_ip;
        info.in_game = self.in_game;
        info.in_progress = self.in_progress;
        info.map_crc = self.map_crc;
        info.map_size = self.map_size;
        info.map_contents_mask = self.map_mask as u32;
        info.superweapon_restriction = u32::from(self.extras.pack(self.superweapon_restriction != 0));
        info.starting_cash = self.starting_cash;
        info.old_factions_only = self.old_factions_only;

        for (index, slot) in self.slots.iter().enumerate() {
            let Some(dest) = info.slots.get_mut(index) else {
                break;
            };
            let state = slot.get_state();
            let occupied = slot.is_occupied();
            let human = slot.is_human();
            let template = slot.get_player_template();
            *dest = ReplaySlot {
                name: slot.get_name().to_string(),
                ip: slot.get_ip(),
                is_human: human,
                is_observer: occupied && template == PLAYERTEMPLATE_OBSERVER,
                is_occupied: occupied,
                color: slot.get_color(),
                player_template: template,
                start_pos: slot.get_start_pos(),
                team: slot.get_team_number(),
                nat: 0,
                port: 0,
                accepted: slot.is_accepted(),
                has_map: slot.has_map(),
                ai_difficulty: match state {
                    SlotState::EasyAI => 1,
                    SlotState::MedAI => 2,
                    SlotState::BrutalAI => 3,
                    _ => 0,
                },
                is_open: state == SlotState::Open,
            };
        }

        // C++ Recorder.cpp:591-598: match slot IP against game->getLocalIP().
        let mut local_index = -1;
        if self.local_ip != 0 {
            for (index, slot) in self.slots.iter().enumerate() {
                if slot.is_occupied() && slot.get_ip() == self.local_ip {
                    local_index = index as i32;
                    break;
                }
            }
        }
        if local_index < 0 {
            let fallback = self.get_local_slot_num();
            if fallback >= 0 {
                local_index = fallback;
            }
        }

        (info, local_index)
    }
}

#[cfg(test)]
mod replay_game_info_tests {
    use super::*;

    #[test]
    fn fresh_start_remembers_fixed_and_random_choices_before_resolution() {
        crate::test_support::ensure_ambient_host();
        let mut lobby = SkirmishLobby::default();
        for (index, choice) in [(1, 3), (4, -1)] {
            let slot = lobby.get_slot_mut(index).unwrap();
            slot.set_state(SlotState::MedAI, "CPU".into(), 0);
            slot.set_player_template(choice);
            slot.set_color(choice);
            slot.set_start_pos(choice);
        }
        lobby.start_game(0);
        let random = lobby.get_slot_mut(4).unwrap();
        random.set_player_template(2);
        random.set_color(1);
        random.set_start_pos(0);
        let snapshot = lobby.snapshot();
        for (index, choice) in [(1, 3), (4, -1)] {
            let slot = &snapshot.slots[index];
            assert_eq!((slot.orig_player_template, slot.orig_color, slot.orig_start_pos),
                (choice, choice, choice));
        }
    }

    #[test]
    fn lan_lobby_to_replay_game_info_preserves_slots_observer_and_local_index() {
        crate::test_support::ensure_ambient_host();
        let mut lobby = SkirmishLobby::default();
        lobby.enter_game();
        lobby.set_map("Maps\\TournamentDesert\\TournamentDesert.map".into());
        lobby.set_seed(7777);
        lobby.set_starting_cash(15000);
        lobby.set_superweapon_restriction(1);
        lobby.set_local_ip(0x0A00_0002);

        let host = lobby.get_slot_mut(0).unwrap();
        host.set_state(SlotState::Player, "Host".into(), 0x0A00_0001);
        host.set_color(2);
        host.set_player_template(3);
        host.set_start_pos(1);
        host.set_team_number(0);

        let guest = lobby.get_slot_mut(1).unwrap();
        guest.set_state(SlotState::Player, "Guest".into(), 0x0A00_0002);
        guest.set_color(4);
        guest.set_player_template(5);
        guest.set_start_pos(2);
        guest.set_team_number(1);

        let obs = lobby.get_slot_mut(2).unwrap();
        obs.set_state(SlotState::Player, "Spec".into(), 0x0A00_0003);
        obs.set_color(1);
        obs.set_player_template(PLAYERTEMPLATE_OBSERVER);
        obs.set_team_number(-1);

        lobby
            .get_slot_mut(3)
            .unwrap()
            .set_state(SlotState::Open, String::new(), 0);

        let (info, local_index) = lobby.to_replay_game_info();
        assert_eq!(local_index, 1, "local_index must match local_ip slot");
        assert_eq!(info.map, "Maps\\TournamentDesert\\TournamentDesert.map");
        assert_eq!(info.seed, 7777);
        assert_eq!(info.starting_cash, 15000);
        assert_eq!(info.superweapon_restriction, 1);

        assert!(info.slots[0].is_occupied && info.slots[0].is_human);
        assert_eq!(info.slots[0].name, "Host");
        assert_eq!(info.slots[0].ip, 0x0A00_0001);
        assert_eq!(info.slots[0].color, 2);
        assert_eq!(info.slots[0].player_template, 3);
        assert_eq!(info.slots[0].start_pos, 1);
        assert_eq!(info.slots[0].team, 0);

        assert!(info.slots[1].is_occupied && info.slots[1].is_human);
        assert_eq!(info.slots[1].name, "Guest");
        assert_eq!(info.slots[1].ip, 0x0A00_0002);
        assert_eq!(info.slots[1].color, 4);
        assert_eq!(info.slots[1].player_template, 5);
        assert_eq!(info.slots[1].start_pos, 2);
        assert_eq!(info.slots[1].team, 1);

        assert!(info.slots[2].is_occupied && info.slots[2].is_human && info.slots[2].is_observer);
        assert_eq!(info.slots[2].name, "Spec");
        assert_eq!(info.slots[2].player_template, PLAYERTEMPLATE_OBSERVER);
        assert_eq!(info.slots[2].color, 1);
        assert_eq!(info.slots[2].team, -1);

        assert!(!info.slots[3].is_occupied && info.slots[3].is_open);
        assert!(!info.slots[4].is_occupied && !info.slots[4].is_open);
    }
}
