// FILE: mod.rs (SaveGame module)
// Author: Ported from C++
// Desc: SaveGame subsystem module exports

use std::path::PathBuf;

mod campaign_state;
pub mod game_state;

pub use game_state::{
    GameState, SaveFileType, SaveLoadLayoutType, format_mission_save_description,
    format_save_list_date_time, format_system_locale_time, normalize_default_save_description_from_map_name,
};

pub use campaign_state::{
    CHALLENGE_MAX_SLOTS, CampaignManagerXferState, ChallengeGameInfoXfer, ChallengeSlotXfer,
};

pub fn get_game_state() -> crate::common::owned_lock::OwnedMutexGuard<GameState> {
    let services = crate::common::common_services::common_services();
    services.system.game_state.lock_arc()
}

pub fn init_game_state(save_directory: PathBuf) {
    let services = crate::common::common_services::common_services();
    let mut state = services.system.game_state.lock();
    state.reset_for_init(save_directory);
}
