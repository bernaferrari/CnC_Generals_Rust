//! Campaign-owned Challenge lobby defaults, from GameInfo.cpp and ChallengeMenu.cpp.

use game_engine::System::{ChallengeGameInfoXfer, ChallengeSlotXfer};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_arch = "wasm32")]
use web_time::{SystemTime, UNIX_EPOCH};

pub(super) fn new_challenge_game_info() -> ChallengeGameInfoXfer {
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i32;
    ChallengeGameInfoXfer {
        crc_interval: 100,
        in_game: true,
        slots: std::array::from_fn(|_| ChallengeSlotXfer::closed()),
        map_name: "NOMAP".into(),
        seed,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use crate::gui::campaign_manager::CampaignManager;
    use game_engine::System::CampaignManagerXferState;

}
