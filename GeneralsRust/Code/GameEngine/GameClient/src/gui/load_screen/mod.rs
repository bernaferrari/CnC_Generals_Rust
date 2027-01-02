//! Loading screens (`LoadScreen.cpp`): which one a game start uses, what it
//! shows, and the movie and audio that run with it. The host draws them.

mod mission;
mod multiplayer;
#[cfg(test)]
mod tests;

pub use mission::{MissionCommander, MissionDeployment, MissionMovieFrame, PreludeStep};
pub use multiplayer::{
    load_screen_init_context_from_lobby, multiplayer_template_display_name,
    set_multiplayer_load_screen_general,
};

use super::campaign_manager::CampaignManager;
use super::challenge_generals::ChallengeGenerals;
use super::load_movies::LoadMovies;
use super::menu_audio::MenuAudioEffects;

pub const SHELL_GAME_LEGAL_HOLD_MILLIS: u32 = 3_000;
const MAX_LOAD_SCREEN_SLOTS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadScreenGameMode {
    SinglePlayer,
    Skirmish,
    Multiplayer,
    Replay,
    Internet,
    Lan,
    Shell,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadScreenKind {
    ShellGame,
    SinglePlayer,
    Challenge,
    Multiplayer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadScreenRequest {
    pub mode: LoadScreenGameMode,
    pub loading_save_game: bool,
    pub has_current_campaign: bool,
    pub current_campaign_is_challenge: bool,
}

pub fn select_load_screen(request: LoadScreenRequest) -> Option<LoadScreenKind> {
    match request.mode {
        LoadScreenGameMode::Shell | LoadScreenGameMode::Replay => Some(LoadScreenKind::ShellGame),
        LoadScreenGameMode::SinglePlayer => {
            if request.loading_save_game || !request.has_current_campaign {
                Some(LoadScreenKind::ShellGame)
            } else if request.current_campaign_is_challenge {
                Some(LoadScreenKind::Challenge)
            } else {
                Some(LoadScreenKind::SinglePlayer)
            }
        }
        LoadScreenGameMode::Skirmish
        | LoadScreenGameMode::Lan
        | LoadScreenGameMode::Multiplayer
        | LoadScreenGameMode::Internet => Some(LoadScreenKind::Multiplayer),
        LoadScreenGameMode::None => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadScreenInitContext {
    pub local_player_name: String,
    pub local_side_name: String,
    pub local_template_name: String,
    pub local_general_name: String,
    pub local_general_features: String,
    pub local_general_portrait: Option<String>,
    pub local_load_screen_music: String,
    pub local_team_number: i32,
    pub map_name: Option<String>,
    pub start_positions: Vec<Option<usize>>,
    pub slots: Vec<LoadScreenSlotInitContext>,
}

impl Default for LoadScreenInitContext {
    fn default() -> Self {
        Self {
            local_player_name: "Player".to_string(),
            local_side_name: "USA".to_string(),
            local_template_name: "FactionAmerica".to_string(),
            local_general_name: "USA".to_string(),
            local_general_features: "USA".to_string(),
            local_general_portrait: None,
            local_load_screen_music: String::new(),
            local_team_number: 0,
            map_name: None,
            start_positions: Vec::new(),
            slots: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadScreenSlotInitContext {
    pub player_id: i32,
    pub player_name: String,
    pub side_name: String,
    pub team_number: i32,
    pub apparent_color: Option<i32>,
    pub apparent_text_color: Option<u32>,
    pub is_ai: bool,
    pub has_map: bool,
    pub visible: bool,
}

/// One client's loading state, kept between frames.
#[derive(Default)]
pub struct LoadScreenState {
    mission: mission::MissionLoad,
    pub(crate) movies: LoadMovies,
}

/// A client's loading screen together with the services it uses.
pub struct LoadScreen<'a> {
    pub(crate) state: &'a mut LoadScreenState,
    pub(crate) campaign: &'a CampaignManager,
    pub(crate) generals: &'a ChallengeGenerals,
    pub(crate) audio: &'a mut dyn MenuAudioEffects,
}
