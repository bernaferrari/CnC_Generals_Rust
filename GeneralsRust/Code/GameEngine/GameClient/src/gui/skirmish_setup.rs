//! Shared skirmish setup state for menu coordination.

use game_engine::System::{CHALLENGE_MAX_SLOTS, ChallengeGameInfoXfer, ChallengeSlotXfer};
use game_network::{GameSlot, SkirmishGameInfo, SlotState};
use std::sync::{Arc, Mutex};

#[derive(Debug, Default)]
pub struct SkirmishSetup {
    selected_map: String,
    use_system_maps: bool,
    game_info: SkirmishGameInfo,
}

impl SkirmishSetup {
    pub fn selected_map(&self) -> &str {
        &self.selected_map
    }

    pub fn set_selected_map(&mut self, map: String) {
        self.selected_map = map;
    }

    pub fn use_system_maps(&self) -> bool {
        self.use_system_maps
    }

    pub fn set_use_system_maps(&mut self, value: bool) {
        self.use_system_maps = value;
    }

    pub fn game_info(&self) -> &SkirmishGameInfo {
        &self.game_info
    }

    pub fn game_info_mut(&mut self) -> &mut SkirmishGameInfo {
        &mut self.game_info
    }
}

#[cfg(test)]
thread_local! {
    static TEST_SKIRMISH_SETUP: std::cell::RefCell<Option<Arc<Mutex<SkirmishSetup>>>> =
        const { std::cell::RefCell::new(None) };
}

/// Owner-less unit-test lobby (paired with the options-menu test state).
#[cfg(test)]
pub(crate) fn test_skirmish_setup_handle() -> Arc<Mutex<SkirmishSetup>> {
    TEST_SKIRMISH_SETUP.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| Arc::new(Mutex::new(SkirmishSetup::default())))
            .clone()
    })
}

/// This client's `TheSkirmishGameInfo` lobby.
///
/// Callers holding their UI tree pass its `WindowManagerOwner` (window
/// handlers: `effects.window_manager_owner`; hosts: the owning
/// `GameClient::window_manager_owner_ref()`). A missing owner is a lifecycle
/// bug and fails loudly instead of handing
/// out a scratch lobby whose writes would be silently discarded.
pub fn get_skirmish_setup(
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
) -> Arc<Mutex<SkirmishSetup>> {
    if let Some(owner) = owner {
        return owner.skirmish_setup();
    }
    #[cfg(test)]
    {
        return test_skirmish_setup_handle();
    }
    #[cfg(not(test))]
    {
        panic!(
            "skirmish setup requires a WindowManagerOwner; no process scratch"
        );
    }
}

/// Live lobby → C++ `SkirmishGameInfo::xfer` v4 fields (GameInfo.cpp:1488).
pub fn snapshot_skirmish_lobby(setup: &SkirmishSetup) -> ChallengeGameInfoXfer {
    let gi = setup.game_info().game_info();
    let mut slots = std::array::from_fn(|_| ChallengeSlotXfer::default());
    for i in 0..CHALLENGE_MAX_SLOTS {
        if let Some(slot) = gi.get_slot(i) {
            slots[i] = ChallengeSlotXfer {
                state: slot.get_state() as i32,
                name: slot.get_name().to_string(),
                is_accepted: slot.is_accepted(),
                is_muted: slot.is_muted(),
                color: slot.get_color(),
                start_pos: slot.get_start_pos(),
                player_template: slot.get_player_template(),
                team_number: slot.get_team_number(),
                orig_color: slot.get_original_color(),
                orig_start_pos: slot.get_original_start_pos(),
                orig_player_template: slot.get_original_player_template(),
            };
        }
    }
    let mut preorder_mask = 0;
    for i in 0..CHALLENGE_MAX_SLOTS {
        if gi.is_player_preorder(i) {
            preorder_mask |= 1 << i;
        }
    }
    ChallengeGameInfoXfer {
        preorder_mask,
        crc_interval: gi.get_crc_interval(),
        in_game: gi.is_in_game(),
        in_progress: gi.is_game_in_progress(),
        surrendered: gi.have_we_surrendered(),
        game_id: gi.get_game_id(),
        slots,
        local_ip: gi.get_local_ip(),
        map_name: gi.get_map().to_string(),
        map_crc: gi.get_map_crc(),
        map_size: gi.get_map_size(),
        map_mask: gi.get_map_contents_mask(),
        seed: gi.get_seed(),
        superweapon_restriction: gi.get_superweapon_restriction(),
        starting_cash: gi.get_starting_cash().count_money(),
    }
}
