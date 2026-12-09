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

    #[test]
    fn challenge_game_info_roundtrips_between_campaign_managers() {
        crate::test_support::ensure_ambient_host();
        let make_campaign = || {
            let mut manager = CampaignManager::new();
            let campaign = manager.new_campaign("Challenge".into());
            campaign.first_mission = "mission".into();
            campaign.is_challenge_campaign = true;
            campaign.new_mission("mission".into());
            manager.set_campaign("Challenge");
            manager
        };
        let mut first = make_campaign();
        let mut second = make_campaign();
        first.set_challenge_slot0_and_map("maps/first.map".into(), "First".into(), 2);
        second.set_challenge_slot0_and_map("maps/second.map".into(), "Second".into(), 5);

        let mut saved = first.capture_logic_chunk_state();
        let info = saved
            .challenge_info
            .as_mut()
            .expect("Challenge save payload");
        assert_eq!(info.map_name, "maps/first.map");
        assert!(info.slots[0].is_human());
        assert!(info.slots[0].is_accepted);
        assert!(!info.slots[1].is_occupied());
        assert_eq!(info.slots[1].player_template, -1);
        info.game_id = 42;
        // GameInfo::endGame clears these flags and retains the completed ID.
        info.in_game = false;
        info.in_progress = false;
        info.slots[0].color = 4;
        info.slots[0].orig_color = -1;
        let restored = info.clone();
        let encoded = generals_save::codec::encode(&saved).expect("write campaign record");
        let saved: CampaignManagerXferState =
            generals_save::codec::decode_exact(&encoded).expect("read campaign record");
        second.apply_logic_chunk_state(saved);
        assert_eq!(
            second.capture_logic_chunk_state().challenge_info,
            Some(restored)
        );
        assert_eq!(first.challenge_game_info().expect("first").game_id, 0);
        first.clear_challenge_game_info();
        assert!(first.challenge_game_info().is_none());
        assert_eq!(second.challenge_game_info().expect("second").game_id, 42);
    }
}
