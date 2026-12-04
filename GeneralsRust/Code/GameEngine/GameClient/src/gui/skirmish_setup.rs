//! Shared skirmish setup state for menu coordination.

use game_engine::System::ChallengeGameInfoXfer;

mod lobby;
pub(crate) use lobby::LobbyPreferences;
pub use lobby::{
    LobbySlot, PLAYERTEMPLATE_MIN, PLAYERTEMPLATE_OBSERVER, PLAYERTEMPLATE_RANDOM, SkirmishLobby,
    SlotState,
};
use std::sync::{Arc, Mutex};

#[derive(Debug, Default)]
pub struct SkirmishSetup {
    selected_map: String,
    use_system_maps: bool,
    lobby: SkirmishLobby,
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

    pub fn lobby(&self) -> &SkirmishLobby {
        &self.lobby
    }

    pub fn lobby_mut(&mut self) -> &mut SkirmishLobby {
        &mut self.lobby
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
        panic!("skirmish setup requires a WindowManagerOwner; no process scratch");
    }
}

/// Live lobby → C++ `SkirmishGameInfo::xfer` v4 fields (GameInfo.cpp:1488).
pub fn snapshot_skirmish_lobby(setup: &SkirmishSetup) -> ChallengeGameInfoXfer {
    setup.lobby().snapshot()
}
