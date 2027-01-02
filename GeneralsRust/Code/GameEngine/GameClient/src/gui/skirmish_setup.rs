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

/// This client's `TheSkirmishGameInfo` lobby.
///
/// Callers holding their UI tree pass its `UiOwner` (window
/// handlers: `effects.ui_owner`; hosts: the owning
/// `GameClient::ui_owner()`). A missing owner is a lifecycle
/// bug and fails loudly instead of handing
/// out a scratch lobby whose writes would be silently discarded.
pub fn get_skirmish_setup(
    owner: Option<&crate::gui::ui_state::UiOwner>,
) -> Arc<Mutex<SkirmishSetup>> {
    if let Some(owner) = owner {
        return owner.skirmish_setup();
    }
    panic!("skirmish setup requires a UiOwner; no process scratch");
}

/// Live lobby → C++ `SkirmishGameInfo::xfer` v4 fields (GameInfo.cpp:1488).
pub fn snapshot_skirmish_lobby(setup: &SkirmishSetup) -> ChallengeGameInfoXfer {
    setup.lobby().snapshot()
}
