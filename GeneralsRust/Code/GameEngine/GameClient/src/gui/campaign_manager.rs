// FILE: campaign_manager.rs
// Ported from: CampaignManager.cpp/h
// Author: Chris Huybregts (original C++), Rust port 2025
// Purpose: Campaign flow management and mission tracking

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use game_engine::common::ini::ini_misc_audio::AudioEventRTS;
use game_engine::common::ini::{
    self, Campaign as IniCampaign, INI, INILoadType, Mission as IniMission, get_campaign_store,
    get_campaign_store_mut, init_campaign_store,
};

pub const MAX_OBJECTIVE_LINES: usize = 5;
pub const MAX_DISPLAYED_UNITS: usize = 3;
pub const INVALID_MISSION_NUMBER: i32 = -1;

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameDifficulty {
    Easy = 0,
    #[default]
    Normal = 1,
    Hard = 2,
}

#[derive(Debug, Clone)]
pub struct Mission {
    pub name: String,
    pub map_name: String,
    pub next_mission: String,
    pub movie_label: String,
    pub mission_objectives_label: [String; MAX_OBJECTIVE_LINES],
    pub briefing_voice: AudioEventRTS,
    pub location_name_label: String,
    pub unit_names: [String; MAX_DISPLAYED_UNITS],
    pub voice_length: i32,
    pub general_name: String,
}

impl Default for Mission {
    fn default() -> Self {
        Self::new()
    }
}

impl Mission {
    pub fn new() -> Self {
        Self {
            name: String::new(),
            map_name: String::new(),
            next_mission: String::new(),
            movie_label: String::new(),
            mission_objectives_label: Default::default(),
            briefing_voice: AudioEventRTS::default(),
            location_name_label: String::new(),
            unit_names: Default::default(),
            voice_length: 0,
            general_name: String::new(),
        }
    }

    pub fn with_name(name: String) -> Self {
        let mut mission = Self::new();
        mission.name = name.to_lowercase();
        mission
    }
}

#[derive(Debug, Clone)]
pub struct Campaign {
    pub name: String,
    pub first_mission: String,
    pub campaign_name_label: String,
    pub missions: Vec<Mission>,
    pub final_movie_name: String,
    pub is_challenge_campaign: bool,
    pub player_faction_name: String,
}

impl Default for Campaign {
    fn default() -> Self {
        Self::new()
    }
}

impl Campaign {
    pub fn new() -> Self {
        Self {
            name: String::new(),
            first_mission: String::new(),
            campaign_name_label: String::new(),
            missions: Vec::new(),
            final_movie_name: String::new(),
            is_challenge_campaign: false,
            player_faction_name: String::new(),
        }
    }

    pub fn with_name(name: String) -> Self {
        let mut campaign = Self::new();
        campaign.name = name.to_lowercase();
        campaign
    }

    pub fn new_mission(&mut self, name: String) -> &mut Mission {
        let name_lower = name.to_lowercase();

        self.missions.retain(|m| m.name != name_lower);

        let index = self.missions.len();
        self.missions.push(Mission::with_name(name_lower));
        &mut self.missions[index]
    }

    pub fn get_mission(&self, mission_name: &str) -> Option<&Mission> {
        if mission_name.is_empty() {
            return None;
        }

        let mission_name_lower = mission_name.to_lowercase();
        self.missions.iter().find(|m| m.name == mission_name_lower)
    }

    pub fn get_next_mission(&self, current: Option<&Mission>) -> Option<&Mission> {
        let name = if let Some(current_mission) = current {
            &current_mission.next_mission
        } else {
            &self.first_mission
        };

        if name.is_empty() {
            return None;
        }

        let name_lower = name.to_lowercase();
        self.missions.iter().find(|m| m.name == name_lower)
    }

    pub fn get_final_victory_movie(&self) -> &str {
        &self.final_movie_name
    }

    pub fn is_challenge_campaign(&self) -> bool {
        self.is_challenge_campaign
    }
}

impl From<&IniCampaign> for Campaign {
    fn from(c: &IniCampaign) -> Self {
        Self {
            name: c.name.clone(),
            first_mission: c.first_mission.clone(),
            campaign_name_label: c.campaign_name_label.clone(),
            missions: c.missions.iter().map(Mission::from).collect(),
            final_movie_name: c.final_movie_name.clone(),
            is_challenge_campaign: c.is_challenge_campaign,
            player_faction_name: c.player_faction_name.clone(),
        }
    }
}

impl From<&IniMission> for Mission {
    fn from(m: &IniMission) -> Self {
        Self {
            name: m.name.clone(),
            map_name: m.map_name.clone(),
            next_mission: m.next_mission.clone(),
            movie_label: m.movie_label.clone(),
            mission_objectives_label: m.mission_objectives_label.clone(),
            briefing_voice: m.briefing_voice.clone(),
            location_name_label: m.location_name_label.clone(),
            unit_names: m.unit_names.clone(),
            voice_length: m.voice_length,
            general_name: m.general_name.clone(),
        }
    }
}

const XFER_VERSION: u16 = 5;

pub struct CampaignManager {
    campaign_list: Vec<Campaign>,
    current_campaign: Option<usize>,
    current_mission: Option<usize>,
    challenge_game_info: Option<game_engine::System::ChallengeGameInfoXfer>,
    victorious: bool,
    current_rank_points: i32,
    difficulty: GameDifficulty,
    xfer_challenge_generals_player_template_num: i32,
}

impl Default for CampaignManager {
    fn default() -> Self {
        Self::new()
    }
}

impl CampaignManager {
    pub fn new() -> Self {
        Self {
            campaign_list: Vec::new(),
            current_campaign: None,
            current_mission: None,
            challenge_game_info: None,
            victorious: false,
            current_rank_points: 0,
            difficulty: GameDifficulty::Normal,
            xfer_challenge_generals_player_template_num: 0,
        }
    }

    /// Load Campaign.ini via INI parsing.
    /// Matches C++ CampaignManager::init() which calls:
    ///   ini.load( AsciiString( "Data\\INI\\Campaign.ini" ), INI_LOAD_OVERWRITE, NULL );
    pub fn init(&mut self) {
        self.challenge_game_info = None;
        init_campaign_store();
        ensure_campaign_filesystem_backends();

        let sources = discover_campaign_ini_files();
        if sources.is_empty() {
            let mut ini = INI::new();
            // Prefer the retail archive member when the loose extract is a
            // head-cut / non-authoritative paste (common on repacked INIZH).
            if load_campaign_ini_with_recovery(
                &mut ini,
                Path::new("Data/INI/Campaign.ini"),
                INILoadType::Overwrite,
            ) {
                let _ = load_campaign_ini_with_recovery(
                    &mut ini,
                    Path::new("Data/INI/Default/Campaign.ini"),
                    INILoadType::MultiFile,
                );
                self.sync_from_store();
            }
            return;
        }

        {
            let mut store = get_campaign_store_mut();
            store.clear();
        }

        let mut ini = INI::new();
        for (idx, source) in sources.iter().enumerate() {
            let load_type = if idx == 0 {
                INILoadType::Overwrite
            } else {
                INILoadType::MultiFile
            };
            if !load_campaign_ini_with_recovery(&mut ini, source, load_type) {
                log::warn!(
                    "CampaignManager::init: failed to load '{}'",
                    source.display()
                );
            }
        }

        self.sync_from_store();
    }

    /// Pull all parsed campaigns from the global CampaignStore into our local list.
    fn sync_from_store(&mut self) {
        let store = get_campaign_store();
        self.install_definitions(&store);
    }

    /// Install the startup campaign definitions selected by this application.
    pub(crate) fn install_definitions(
        &mut self,
        store: &game_engine::common::ini::ini_campaign::CampaignStore,
    ) {
        // Reloading a mod can reorder both vectors. A retained index could silently
        // switch a running campaign (or its next checkpoint) to an unrelated map.
        let active = self.get_current_campaign().map(|campaign| {
            (
                campaign.name.clone(),
                campaign.is_challenge_campaign,
                self.get_current_mission().map(|mission| mission.name.clone()),
            )
        });
        self.campaign_list = store
            .campaign_names()
            .iter()
            .filter_map(|name| store.get_campaign(name).map(Campaign::from))
            .collect();
        if let Some((name, challenge, mission)) = active {
            let Some(index) = self.campaign_list.iter().position(|campaign| {
                campaign.name == name && campaign.is_challenge_campaign == challenge
            }) else {
                self.set_campaign("");
                return;
            };
            self.current_campaign = Some(index);
            self.current_mission = mission.as_ref().and_then(|name| {
                self.campaign_list[index].missions.iter().position(|m| &m.name == name)
            });
            if mission.is_some() && self.current_mission.is_none() {
                self.set_campaign("");
            }
        }
    }

    /// Find a campaign by name (case-insensitive).
    /// Matches C++ CampaignManager::findCampaign behavior (linear scan).
    pub fn find_campaign(&self, campaign_name: &str) -> Option<&Campaign> {
        if campaign_name.is_empty() {
            return None;
        }
        let name_lower = campaign_name.to_lowercase();
        self.campaign_list.iter().find(|c| c.name == name_lower)
    }

    /// Set campaign difficulty. Matches C++ CampaignManager::setDifficulty().
    pub fn set_difficulty(&mut self, difficulty: GameDifficulty) {
        self.difficulty = difficulty;
    }

    /// Alias for set_difficulty() - used by existing callers.
    pub fn set_game_difficulty(&mut self, difficulty: GameDifficulty) {
        self.set_difficulty(difficulty);
    }

    pub fn get_game_difficulty(&self) -> GameDifficulty {
        self.difficulty
    }

    /// Get the next mission in the current campaign progression.
    /// Matches C++ CampaignManager::getNextMission() - returns NULL at end.
    pub fn get_next_mission(&self) -> Option<&Mission> {
        let campaign = self.get_current_campaign()?;
        // Campaign::get_next_mission(None) means *start* a campaign.
        // At the end of a run, peeking must agree with goto_next_mission.
        campaign.get_next_mission(Some(self.get_current_mission()?))
    }

    /// Advance to the next mission. Matches C++ CampaignManager::gotoNextMission().
    pub fn goto_next_mission(&mut self) -> Option<&Mission> {
        let (Some(campaign_idx), Some(current_mission_idx)) =
            (self.current_campaign, self.current_mission)
        else {
            return None;
        };

        let next_idx = self.campaign_list.get(campaign_idx).and_then(|campaign| {
            let current_mission = campaign.missions.get(current_mission_idx)?;
            let next_name = &current_mission.next_mission;
            if next_name.is_empty() {
                return None;
            }
            let next_lower = next_name.to_lowercase();
            campaign
                .missions
                .iter()
                .position(|mission| mission.name == next_lower)
        });

        // C++ always assigns `m_currentMission = getNextMission(...)`, including NULL.
        self.current_mission = next_idx;
        next_idx.and_then(|idx| {
            self.campaign_list
                .get(campaign_idx)
                .and_then(|campaign| campaign.missions.get(idx))
        })
    }

    /// Set campaign and optionally a specific mission.
    /// Matches C++ CampaignManager::setCampaignAndMission().
    pub fn set_campaign_and_mission(&mut self, campaign_name: &str, mission_name: &str) {
        if mission_name.is_empty() {
            self.set_campaign(campaign_name);
            return;
        }

        let campaign_name_lower = campaign_name.to_lowercase();

        for (camp_idx, campaign) in self.campaign_list.iter().enumerate() {
            if campaign.name == campaign_name_lower {
                self.current_campaign = Some(camp_idx);
                let mission_name_lower = mission_name.to_lowercase();
                // C++ always assigns `m_currentMission = camp->getMission(mission)`
                // (NULL when the name is missing).
                self.current_mission = campaign
                    .missions
                    .iter()
                    .position(|mission| mission.name == mission_name_lower);
                return;
            }
        }
    }

    /// Set the current campaign and advance to its first mission.
    /// Matches C++ CampaignManager::setCampaign() - resets state if campaign not found.
    pub fn set_campaign(&mut self, campaign_name: &str) {
        let name_lower = campaign_name.to_lowercase();

        for (idx, campaign) in self.campaign_list.iter().enumerate() {
            if campaign.name == name_lower {
                self.current_campaign = Some(idx);
                if !campaign.is_challenge_campaign {
                    self.challenge_game_info = None;
                }

                if !campaign.first_mission.is_empty() {
                    let first_lower = campaign.first_mission.to_lowercase();
                    for (miss_idx, mission) in campaign.missions.iter().enumerate() {
                        if mission.name == first_lower {
                            self.current_mission = Some(miss_idx);
                            return;
                        }
                    }
                }
                self.current_mission = None;
                return;
            }
        }

        self.current_campaign = None;
        self.current_mission = None;
        self.victorious = false;
        self.current_rank_points = 0;
        self.difficulty = GameDifficulty::Normal;
        self.challenge_game_info = None;
    }

    pub fn new_campaign(&mut self, name: String) -> &mut Campaign {
        let name_lower = name.to_lowercase();

        if let Some(removed) = self.campaign_list.iter().position(|c| c.name == name_lower) {
            self.campaign_list.remove(removed);
            match self.current_campaign {
                Some(index) if index == removed => self.set_campaign(""),
                Some(index) if index > removed => self.current_campaign = Some(index - 1),
                _ => {}
            }
        }

        let index = self.campaign_list.len();
        self.campaign_list.push(Campaign::with_name(name_lower));
        &mut self.campaign_list[index]
    }

    /// Current session classification used when Main admits Challenge starts or restarts.
    pub fn is_current_challenge(&self) -> bool {
        self.get_current_campaign()
            .is_some_and(Campaign::is_challenge_campaign)
    }

    pub fn get_current_campaign(&self) -> Option<&Campaign> {
        self.current_campaign
            .and_then(|idx| self.campaign_list.get(idx))
    }

    pub fn get_current_campaign_mut(&mut self) -> Option<&mut Campaign> {
        self.current_campaign
            .and_then(move |idx| self.campaign_list.get_mut(idx))
    }

    pub fn get_current_mission(&self) -> Option<&Mission> {
        if let Some(campaign_idx) = self.current_campaign {
            if let Some(mission_idx) = self.current_mission {
                return self
                    .campaign_list
                    .get(campaign_idx)
                    .and_then(|campaign| campaign.missions.get(mission_idx));
            }
        }
        None
    }

    pub fn get_current_mission_mut(&mut self) -> Option<&mut Mission> {
        if let Some(campaign_idx) = self.current_campaign {
            if let Some(mission_idx) = self.current_mission {
                return self
                    .campaign_list
                    .get_mut(campaign_idx)
                    .and_then(move |campaign| campaign.missions.get_mut(mission_idx));
            }
        }
        None
    }

    pub fn get_campaign(&self, campaign_name: &str) -> Option<&Campaign> {
        if campaign_name.is_empty() {
            return None;
        }

        let name_lower = campaign_name.to_lowercase();
        self.campaign_list.iter().find(|c| c.name == name_lower)
    }

    pub fn get_campaign_mut(&mut self, campaign_name: &str) -> Option<&mut Campaign> {
        if campaign_name.is_empty() {
            return None;
        }

        let name_lower = campaign_name.to_lowercase();
        self.campaign_list.iter_mut().find(|c| c.name == name_lower)
    }

    pub fn set_current_mission(&mut self, mission_name: &str) {
        if let Some(campaign_idx) = self.current_campaign {
            if let Some(mission_idx) = self.campaign_list.get(campaign_idx).and_then(|campaign| {
                campaign
                    .missions
                    .iter()
                    .position(|m| m.name == mission_name.to_lowercase())
            }) {
                self.current_mission = Some(mission_idx);
            }
        }
    }

    pub fn get_current_map(&self) -> Option<String> {
        self.get_current_mission()
            .map(|mission| mission.map_name.clone())
    }

    /// Number of campaigns loaded from Campaign.ini.
    pub fn campaign_count(&self) -> usize {
        self.campaign_list.len()
    }

    pub fn get_current_mission_number(&self) -> Option<i32> {
        self.current_mission.map(|idx| idx as i32)
    }

    pub fn set_victorious(&mut self, victorious: bool) {
        self.victorious = victorious;
    }

    pub fn is_victorious(&self) -> bool {
        self.victorious
    }

    pub fn set_rank_points(&mut self, points: i32) {
        self.current_rank_points = points;
    }

    /// C++ `CampaignManager::getRankPoints` always returns 0. Campaign and
    /// Challenge maps were not designed with rank persistence; starting rank
    /// on map load is forced to 0. `set_rank_points` still stores the value
    /// for xfer, but gameplay start uses this getter.
    pub fn get_rank_points(&self) -> i32 {
        let _ = self.current_rank_points;
        0
    }

    pub fn set_xfer_challenge_generals_player_template_num(&mut self, num: i32) {
        self.xfer_challenge_generals_player_template_num = num;
    }

    pub fn get_xfer_challenge_generals_player_template_num(&self) -> i32 {
        self.xfer_challenge_generals_player_template_num
    }

    pub fn challenge_game_info(&self) -> Option<&game_engine::System::ChallengeGameInfoXfer> {
        self.challenge_game_info.as_ref()
    }

    pub fn challenge_game_info_mut(&mut self) -> Option<&mut game_engine::System::ChallengeGameInfoXfer> {
        self.challenge_game_info.as_mut()
    }

    pub fn challenge_local_slot_index(&self) -> Option<usize> {
        let info = self.challenge_game_info.as_ref()?;
        // Challenge slots have no network endpoint. Original getLocalSlotNum
        // selects the first human with the local IP, which is zero here.
        if !info.in_game || info.local_ip != 0 {
            return None;
        }
        info.slots.iter().position(|slot| slot.is_human())
    }

    pub fn init_challenge_game_info(&mut self) {
        self.challenge_game_info = Some(super::challenge_game_info::new_challenge_game_info());
    }

    pub fn clear_challenge_game_info(&mut self) {
        self.challenge_game_info = None;
    }

    pub fn set_challenge_slot0_and_map(
        &mut self,
        map: String,
        display_name: String,
        template_num: i32,
    ) {
        let info = self.challenge_game_info.get_or_insert_with(
            super::challenge_game_info::new_challenge_game_info,
        );
        let mut slot = game_engine::System::ChallengeSlotXfer::human(display_name, template_num);
        slot.is_accepted = true;
        info.slots[0] = slot;
        info.map_name = map;
    }

    /// C++ `CampaignManager::xfer` fields written inside `GameLogic::xfer`.
    pub fn capture_logic_chunk_state(&self) -> game_engine::System::CampaignManagerXferState {
        let campaign = self
            .get_current_campaign()
            .map(|campaign| campaign.name.clone())
            .unwrap_or_default();
        let mission = self
            .get_current_mission()
            .map(|mission| mission.name.clone())
            .unwrap_or_default();
        let is_challenge = self
            .get_current_campaign()
            .map(|campaign| campaign.is_challenge_campaign)
            .unwrap_or(false);
        let challenge_info =
            is_challenge.then(|| self.challenge_game_info.clone().unwrap_or_default());
        // The challenge template is retained on this receiving manager when
        // selection is admitted; capture must not sample another session.
        let generals_template = self.xfer_challenge_generals_player_template_num;
        let campaign_label = self
            .get_current_campaign()
            .map(|campaign| campaign.campaign_name_label.clone())
            .unwrap_or_default();
        game_engine::System::CampaignManagerXferState {
            campaign,
            campaign_label,
            mission,
            mission_number: self.get_current_mission_number(),
            rank_points: self.current_rank_points,
            difficulty: self.difficulty as i32,
            is_challenge,
            challenge_info,
            generals_template,
        }
    }

    /// Validate an archived campaign payload against this receiving client's
    /// campaign definitions before any live world commit. Applying a validated
    /// payload below is then infallible at the admission boundary.
    pub fn validate_logic_chunk_state(
        &self,
        state: &game_engine::System::CampaignManagerXferState,
    ) -> Result<(), String> {
        if state.campaign.trim().is_empty() {
            if state.mission.trim().is_empty() && !state.is_challenge {
                return Ok(());
            }
            return Err("campaign payload has mission state without a campaign".into());
        }
        let campaign_name = state.campaign.to_lowercase();
        let campaign = self
            .campaign_list
            .iter()
            .find(|campaign| campaign.name == campaign_name)
            .ok_or_else(|| {
                format!(
                    "campaign '{}' is unavailable to the receiving client",
                    state.campaign
                )
            })?;
        if !state.mission.trim().is_empty()
            && !campaign
                .missions
                .iter()
                .any(|mission| mission.name == state.mission.to_lowercase())
        {
            return Err(format!(
                "mission '{}' is unavailable in campaign '{}'",
                state.mission, state.campaign
            ));
        }
        if state.is_challenge != campaign.is_challenge_campaign {
            return Err(format!(
                "campaign '{}' challenge classification does not match receiving definitions",
                state.campaign
            ));
        }
        if state.is_challenge && state.challenge_info.is_none() {
            return Err("challenge campaign payload is missing challenge game info".into());
        }
        Ok(())
    }

    /// Apply `GameLogic::xfer`'s CampaignManager snapshot after load.
    pub fn apply_logic_chunk_state(
        &mut self,
        state: game_engine::System::CampaignManagerXferState,
    ) {
        // Victory describes the outgoing battle and is not part of the v5 snapshot.
        self.victorious = false;
        self.set_campaign_and_mission(&state.campaign, &state.mission);
        self.current_rank_points = state.rank_points;
        self.difficulty = match state.difficulty {
            0 => GameDifficulty::Easy,
            2 => GameDifficulty::Hard,
            _ => GameDifficulty::Normal,
        };
        self.challenge_game_info = state.is_challenge.then(|| {
            state
                .challenge_info
                .unwrap_or_else(super::challenge_game_info::new_challenge_game_info)
        });
        self.xfer_challenge_generals_player_template_num = state.generals_template;
    }

    /// Xfer (save/load) method.
    /// Matches C++ CampaignManager::xfer() version 5.
    ///
    /// When loading, reconstructs campaign/mission state from the parsed CampaignStore.
    pub fn xfer<X: XferHelper>(&mut self, xfer: &mut X) -> std::io::Result<()> {
        let mut version = XFER_VERSION;
        xfer.xfer_version(&mut version, XFER_VERSION)?;

        let mut current_campaign_name = String::new();
        if let Some(campaign) = self.get_current_campaign() {
            current_campaign_name = campaign.name.clone();
        }
        xfer.xfer_ascii_string(&mut current_campaign_name)?;

        let mut current_mission_name = String::new();
        if let Some(mission) = self.get_current_mission() {
            current_mission_name = mission.name.clone();
        }
        xfer.xfer_ascii_string(&mut current_mission_name)?;

        if version >= 2 {
            xfer.xfer_int(&mut self.current_rank_points)?;
        }

        if version >= 3 {
            // C++ `xferUser(&m_difficulty, sizeof(m_difficulty))` — 4-byte enum.
            xfer.xfer_user(&mut self.difficulty)?;
        }

        if xfer.is_loading() {
            self.victorious = false;
            self.set_campaign_and_mission(&current_campaign_name, &current_mission_name);
        }

        if version >= 4 {
            let mut is_challenge = self
                .get_current_campaign()
                .map(|c| c.is_challenge_campaign)
                .unwrap_or(false);
            xfer.xfer_bool(&mut is_challenge)?;
            if is_challenge {
                let mut info = if xfer.is_loading() {
                    super::challenge_game_info::new_challenge_game_info()
                } else {
                    self.challenge_game_info.clone().unwrap_or_default()
                };
                xfer.xfer_challenge_game_info(&mut info)?;
                if xfer.is_loading() {
                    self.challenge_game_info = Some(info);
                }
            } else if xfer.is_loading() {
                self.clear_challenge_game_info();
            }
        }

        if version >= 5 {
            // The receiving CampaignManager owns the selected Challenge
            // template; never sample a process-global ChallengeGenerals slot.
            let mut player_template_num = self.xfer_challenge_generals_player_template_num;
            xfer.xfer_int(&mut player_template_num)?;
            self.xfer_challenge_generals_player_template_num = player_template_num;
        }

        Ok(())
    }
}

pub trait XferHelper {
    fn xfer_version(&mut self, version: &mut u16, current: u16) -> std::io::Result<()>;
    fn xfer_ascii_string(&mut self, s: &mut String) -> std::io::Result<()>;
    fn xfer_int(&mut self, value: &mut i32) -> std::io::Result<()>;
    fn xfer_bool(&mut self, value: &mut bool) -> std::io::Result<()>;
    fn xfer_user<T>(&mut self, value: &mut T) -> std::io::Result<()>;
    fn is_loading(&self) -> bool;

    fn xfer_unsigned_int(&mut self, value: &mut u32) -> std::io::Result<()> {
        let mut as_i32 = *value as i32;
        self.xfer_int(&mut as_i32)?;
        *value = as_i32 as u32;
        Ok(())
    }

    fn xfer_unsigned_short(&mut self, value: &mut u16) -> std::io::Result<()> {
        let mut as_i32 = i32::from(*value);
        self.xfer_int(&mut as_i32)?;
        *value = as_i32 as u16;
        Ok(())
    }

    fn xfer_unicode_string(&mut self, s: &mut String) -> std::io::Result<()> {
        self.xfer_ascii_string(s)
    }

    fn xfer_challenge_game_info(
        &mut self,
        info: &mut game_engine::System::ChallengeGameInfoXfer,
    ) -> std::io::Result<()> {
        let mut version: u16 = 4;
        self.xfer_version(&mut version, 4)?;
        self.xfer_int(&mut info.preorder_mask)?;
        self.xfer_int(&mut info.crc_interval)?;
        self.xfer_bool(&mut info.in_game)?;
        self.xfer_bool(&mut info.in_progress)?;
        self.xfer_bool(&mut info.surrendered)?;
        self.xfer_int(&mut info.game_id)?;
        let mut slot_count = game_engine::System::CHALLENGE_MAX_SLOTS as i32;
        self.xfer_int(&mut slot_count)?;
        let slots_to_xfer =
            slot_count.clamp(0, game_engine::System::CHALLENGE_MAX_SLOTS as i32) as usize;
        for slot in info.slots.iter_mut().take(slots_to_xfer) {
            self.xfer_int(&mut slot.state)?;
            if version >= 2 {
                self.xfer_unicode_string(&mut slot.name)?;
            }
            self.xfer_bool(&mut slot.is_accepted)?;
            self.xfer_bool(&mut slot.is_muted)?;
            self.xfer_int(&mut slot.color)?;
            self.xfer_int(&mut slot.start_pos)?;
            self.xfer_int(&mut slot.player_template)?;
            self.xfer_int(&mut slot.team_number)?;
            self.xfer_int(&mut slot.orig_color)?;
            self.xfer_int(&mut slot.orig_start_pos)?;
            self.xfer_int(&mut slot.orig_player_template)?;
        }
        self.xfer_unsigned_int(&mut info.local_ip)?;
        self.xfer_ascii_string(&mut info.map_name)?;
        self.xfer_unsigned_int(&mut info.map_crc)?;
        self.xfer_unsigned_int(&mut info.map_size)?;
        self.xfer_int(&mut info.map_mask)?;
        self.xfer_int(&mut info.seed)?;
        if version >= 3 {
            self.xfer_unsigned_short(&mut info.superweapon_restriction)?;
            let mut money_version: u16 = 1;
            self.xfer_version(&mut money_version, 1)?;
            self.xfer_unsigned_int(&mut info.starting_cash)?;
        }
        Ok(())
    }
}


fn ensure_campaign_filesystem_backends() {
    use game_engine::common::system::big_file_system::BigArchiveBackend;
    use game_engine::common::system::file_system::get_file_system;
    use game_engine::common::system::local_file_system::LocalFileSystem;
    use game_engine::common::system::subsystem_interface::{
        SubsystemInterface as CommonSubsystemInterface, SubsystemState,
    };
    enum CampaignFsRoots {}
    game_engine::common::common_services::once_per_application::<CampaignFsRoots>(|| {
        let fs = get_file_system();
        let Ok(mut fs_guard) = fs.lock() else {
            return;
        };
        {
            let local: &mut LocalFileSystem = fs_guard.ensure_backend(LocalFileSystem::new);
            if let Ok(cwd) = env::current_dir() {
                local.add_search_path(cwd);
            }
        }
        {
            let big: &mut BigArchiveBackend = fs_guard.ensure_backend(BigArchiveBackend::new);
            for root in game_engine::common::system::install_layout::zh_install_roots() {
                big.add_search_path(root);
            }
            for root in game_engine::common::system::install_layout::extracted_asset_roots() {
                big.add_search_path(root);
            }
        }
        if fs_guard.state() != SubsystemState::Running {
            let _ = CommonSubsystemInterface::init(&mut *fs_guard);
        }
    });
}

/// Load Campaign.ini via normal path, falling back to truncated-head recovery
/// and the INIZH.big virtual member when the loose extract is head-cut.
fn load_campaign_ini_with_recovery(ini: &mut INI, path: &Path, load_type: INILoadType) -> bool {
    if ini.load(path, load_type).is_ok() {
        return true;
    }
    // Truncated/head-cut loose extracts (repacked INIZH) still contain intact
    // Campaign blocks after the garbage prefix.
    if ini.load_recovering_truncated_head(path).is_ok() {
        return true;
    }
    // Relative retail name so prep_file can stage the INIZH.big member.
    let retail = if path
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains("default")
    {
        Path::new("Data/INI/Default/Campaign.ini")
    } else {
        Path::new("Data/INI/Campaign.ini")
    };
    if path != retail {
        ini.load(retail, load_type).is_ok() || ini.load_recovering_truncated_head(retail).is_ok()
    } else {
        false
    }
}

fn discover_campaign_ini_files() -> Vec<PathBuf> {
    let mut roots = std::collections::BTreeSet::new();
    if let Ok(cwd) = env::current_dir() {
        for ancestor in cwd.ancestors() {
            roots.insert(ancestor.to_path_buf());
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(parent) = exe.parent() {
            for ancestor in parent.ancestors() {
                roots.insert(ancestor.to_path_buf());
            }
        }
    }

    let mut seen = HashSet::new();
    let mut files = Vec::new();

    for root in &roots {
        push_ini_file(&mut files, &mut seen, root.join("Data/INI/Campaign.ini"));
        push_ini_file(
            &mut files,
            &mut seen,
            root.join("Data/INI/Default/Campaign.ini"),
        );

        for extracted in [
            root.join("windows_game/extracted_big_files/INIZH"),
            root.join("windows_game/extracted_big_files_v2/INIZH"),
        ] {
            push_ini_file(
                &mut files,
                &mut seen,
                extracted.join("Data/INI/Campaign.ini"),
            );
            push_ini_file(
                &mut files,
                &mut seen,
                extracted.join("Data/INI/Default/Campaign.ini"),
            );
        }
    }

    files
}

fn push_ini_file(files: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>, path: PathBuf) {
    // Authoritative loose files win. Truncated/head-cut extracts are still
    // recorded so `load_campaign_ini_with_recovery` can recover intact blocks
    // or fall through to INIZH.big — skipping them entirely left CampaignManager
    // empty when TheFileSystem was not yet booted in unit tests.
    if path.is_file() {
        let key = fs::canonicalize(&path).unwrap_or(path.clone());
        if seen.insert(key) {
            files.push(path);
        }
    }
}

#[cfg(test)]
static CAMPAIGN_MANAGER_TEST_FIXTURE: std::sync::OnceLock<std::sync::Mutex<CampaignManager>> =
    std::sync::OnceLock::new();

/// Compatibility fixture for legacy tests only. Production callers borrow the
/// receiving `GameClient`'s manager directly.
#[cfg(test)]
pub fn get_campaign_manager() -> std::sync::MutexGuard<'static, CampaignManager> {
    let lock =
        CAMPAIGN_MANAGER_TEST_FIXTURE.get_or_init(|| std::sync::Mutex::new(CampaignManager::new()));
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_campaign_manager_creation() {
        crate::test_support::ensure_ambient_host();
        let manager = CampaignManager::new();
        assert!(manager.get_current_campaign().is_none());
        assert_eq!(manager.get_rank_points(), 0);
        assert_eq!(manager.get_game_difficulty(), GameDifficulty::Normal);
    }

    #[test]
    fn test_campaign_creation_and_retrieval() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();

        manager.new_campaign("TestCampaign".to_string());

        let campaign = manager.get_campaign("TestCampaign").unwrap();
        assert_eq!(campaign.name, "testcampaign");
    }

    #[test]
    fn test_mission_creation() {
        crate::test_support::ensure_ambient_host();
        let mut campaign = Campaign::new();
        let mission = campaign.new_mission("Mission1".to_string());

        assert_eq!(mission.name, "mission1");
        assert!(campaign.get_mission("Mission1").is_some());
    }

    #[test]
    fn test_find_campaign() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();

        manager.new_campaign("China".to_string());
        manager.new_campaign("USA".to_string());
        manager.new_campaign("GLA".to_string());

        assert!(manager.find_campaign("china").is_some());
        assert!(manager.find_campaign("USA").is_some());
        assert!(manager.find_campaign("Gla").is_some());
        assert!(manager.find_campaign("nonexistent").is_none());
        assert!(manager.find_campaign("").is_none());
    }

    #[test]
    fn test_set_difficulty() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();

        assert_eq!(manager.get_game_difficulty(), GameDifficulty::Normal);
        manager.set_difficulty(GameDifficulty::Hard);
        assert_eq!(manager.get_game_difficulty(), GameDifficulty::Hard);
        manager.set_difficulty(GameDifficulty::Easy);
        assert_eq!(manager.get_game_difficulty(), GameDifficulty::Easy);
    }

    #[test]
    fn get_rank_points_always_returns_zero_for_campaign_start() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();
        manager.set_rank_points(250);
        assert_eq!(manager.get_rank_points(), 0);
    }

    #[test]
    fn test_set_campaign_resets_on_not_found() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();

        manager.set_rank_points(100);
        manager.set_difficulty(GameDifficulty::Hard);

        manager.set_campaign("NonExistent");

        assert!(manager.get_current_campaign().is_none());
        assert_eq!(manager.get_rank_points(), 0);
        assert_eq!(manager.get_game_difficulty(), GameDifficulty::Normal);
    }

    #[test]
    fn test_set_campaign_resets_on_empty() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();

        let campaign = manager.new_campaign("Test".to_string());
        campaign.first_mission = "mission1".to_string();
        campaign.new_mission("Mission1".to_string());
        manager.set_campaign("Test");
        assert!(manager.get_current_campaign().is_some());

        manager.set_rank_points(200);
        manager.set_difficulty(GameDifficulty::Hard);
        manager.set_campaign("");

        assert!(manager.get_current_campaign().is_none());
        assert!(manager.get_current_mission().is_none());
        assert_eq!(manager.get_rank_points(), 0);
        assert_eq!(manager.get_game_difficulty(), GameDifficulty::Normal);
    }

    #[test]
    fn test_set_campaign_advances_to_first_mission() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();

        let campaign = manager.new_campaign("Test".to_string());
        campaign.first_mission = "mission1".to_string();
        campaign.new_mission("Mission1".to_string());
        campaign.new_mission("Mission2".to_string());

        manager.set_campaign("Test");

        assert!(manager.get_current_campaign().is_some());
        let mission = manager.get_current_mission().unwrap();
        assert_eq!(mission.name, "mission1");
    }

    #[test]
    fn test_set_campaign_and_mission() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();

        let campaign = manager.new_campaign("Test".to_string());
        campaign.first_mission = "mission1".to_string();
        campaign.new_mission("Mission1".to_string());
        campaign.new_mission("Mission2".to_string());
        campaign.new_mission("Mission3".to_string());

        // With specific mission
        manager.set_campaign_and_mission("Test", "Mission3");
        let mission = manager.get_current_mission().unwrap();
        assert_eq!(mission.name, "mission3");

        // With empty mission falls back to first
        manager.set_campaign_and_mission("Test", "");
        let mission = manager.get_current_mission().unwrap();
        assert_eq!(mission.name, "mission1");

        // Missing mission name clears current mission (C++ getMission returns NULL).
        manager.set_campaign_and_mission("Test", "NoSuchMission");
        assert!(manager.get_current_campaign().is_some());
        assert!(manager.get_current_mission().is_none());
        assert!(manager.get_current_map().unwrap_or_default().is_empty());
    }

    #[test]
    fn test_goto_next_mission() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();

        let campaign = manager.new_campaign("Test".to_string());
        campaign.first_mission = "mission1".to_string();

        let m1 = campaign.new_mission("Mission1".to_string());
        m1.next_mission = "mission2".to_string();

        let m2 = campaign.new_mission("Mission2".to_string());
        m2.next_mission = "mission3".to_string();

        let _m3 = campaign.new_mission("Mission3".to_string());

        manager.set_campaign("Test");
        assert_eq!(manager.get_current_mission().unwrap().name, "mission1");

        assert!(manager.goto_next_mission().is_some());
        assert_eq!(manager.get_current_mission().unwrap().name, "mission2");

        assert!(manager.goto_next_mission().is_some());
        assert_eq!(manager.get_current_mission().unwrap().name, "mission3");

        // End of campaign — C++ assigns NULL so getCurrentMap() is empty.
        assert!(manager.goto_next_mission().is_none());
        assert!(manager.get_current_mission().is_none());
        assert!(manager.get_current_map().unwrap_or_default().is_empty());
    }

    #[test]
    fn campaign_reload_keeps_the_mission_by_name_across_reordering() {
        let mut manager = CampaignManager::new();
        manager.new_campaign("intro".into());
        let usa = manager.new_campaign("USA".into());
        usa.first_mission = "first".into();
        usa.new_mission("first".into());
        usa.new_mission("second".into());
        manager.set_campaign_and_mission("usa", "second");
        manager.new_campaign("intro".into());
        assert_eq!(manager.get_current_mission().unwrap().name, "second");

        let mut store = game_engine::common::ini::ini_campaign::CampaignStore::new();
        store.add_campaign(IniCampaign::with_name("intro".into()));
        let mut usa = IniCampaign::with_name("usa".into());
        usa.first_mission = "first".into();
        usa.new_mission("second".into()).map_name = "remastered.map".into();
        usa.new_mission("first".into());
        store.add_campaign(usa);
        manager.install_definitions(&store);
        assert_eq!(manager.get_current_map().as_deref(), Some("remastered.map"));
        assert_eq!(manager.get_current_mission_number(), Some(0));
        store.get_campaign_mut("usa").unwrap().missions.remove(0);
        manager.install_definitions(&store);
        assert!(manager.get_current_campaign().is_none());
        assert!(manager.get_current_map().is_none());
    }

    #[test]
    fn restored_campaign_forgets_outgoing_victory_and_stops_after_final_mission() {
        let mut manager = CampaignManager::new();
        let usa = manager.new_campaign("USA".into());
        usa.first_mission = "first".into();
        usa.new_mission("first".into()).next_mission = "second".into();
        usa.new_mission("second".into());
        manager.set_campaign_and_mission("usa", "second");
        manager.set_rank_points(71);
        manager.set_difficulty(GameDifficulty::Hard);
        let saved = manager.capture_logic_chunk_state();
        manager.set_campaign("usa");
        manager.set_victorious(true);
        manager.apply_logic_chunk_state(saved);
        assert!(!manager.is_victorious());
        assert_eq!(manager.get_current_mission().unwrap().name, "second");
        assert_eq!(manager.capture_logic_chunk_state().rank_points, 71);
        assert_eq!(manager.get_game_difficulty(), GameDifficulty::Hard);
        assert!(manager.goto_next_mission().is_none());
        assert!(manager.get_next_mission().is_none());
        assert!(manager.get_current_map().is_none());
    }

    #[test]
    fn test_get_next_mission_without_advancing() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();

        let campaign = manager.new_campaign("Test".to_string());
        campaign.first_mission = "mission1".to_string();

        let m1 = campaign.new_mission("Mission1".to_string());
        m1.next_mission = "mission2".to_string();

        campaign.new_mission("Mission2".to_string());

        manager.set_campaign("Test");

        let next = manager.get_next_mission().unwrap();
        assert_eq!(next.name, "mission2");

        // Should not have advanced
        assert_eq!(manager.get_current_mission().unwrap().name, "mission1");
    }

    #[test]
    fn test_get_current_mission_number() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();

        assert_eq!(manager.get_current_mission_number(), None);

        let campaign = manager.new_campaign("Test".to_string());
        campaign.first_mission = "m1".to_string();

        let m1 = campaign.new_mission("M1".to_string());
        m1.next_mission = "m2".to_string();

        let m2 = campaign.new_mission("M2".to_string());
        m2.next_mission = "m3".to_string();

        campaign.new_mission("M3".to_string());

        manager.set_campaign("Test");
        assert_eq!(manager.get_current_mission_number(), Some(0));

        manager.goto_next_mission();
        assert_eq!(manager.get_current_mission_number(), Some(1));

        manager.goto_next_mission();
        assert_eq!(manager.get_current_mission_number(), Some(2));
    }

    #[test]
    fn test_victory_flag() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();
        assert!(!manager.is_victorious());

        manager.set_victorious(true);
        assert!(manager.is_victorious());

        manager.set_victorious(false);
        assert!(!manager.is_victorious());
    }

    #[test]
    fn test_challenge_generals_template_num() {
        crate::test_support::ensure_ambient_host();
        let mut manager = CampaignManager::new();
        assert_eq!(manager.get_xfer_challenge_generals_player_template_num(), 0);

        manager.set_xfer_challenge_generals_player_template_num(42);
        assert_eq!(
            manager.get_xfer_challenge_generals_player_template_num(),
            42
        );
    }
}
