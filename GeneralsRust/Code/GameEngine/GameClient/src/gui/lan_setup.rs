//! Shared LAN setup state for menu coordination.

use crate::gui::skirmish_setup::SkirmishLobby;
use std::sync::{Arc, Mutex};

#[derive(Debug, Default)]
pub struct LanSetup {
    selected_map: String,
    use_system_maps: bool,
    game_info: SkirmishLobby,
}

impl LanSetup {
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

    pub fn game_info(&self) -> &SkirmishLobby {
        &self.game_info
    }

    pub fn game_info_mut(&mut self) -> &mut SkirmishLobby {
        &mut self.game_info
    }
}

#[cfg(test)]
thread_local! {
    static TEST_LAN_SETUP: std::cell::RefCell<Option<Arc<Mutex<LanSetup>>>> =
        const { std::cell::RefCell::new(None) };
}

/// Owner-less unit-test lobby (paired with the options-menu test state).
#[cfg(test)]
pub(crate) fn test_lan_setup_handle() -> Arc<Mutex<LanSetup>> {
    TEST_LAN_SETUP.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| Arc::new(Mutex::new(LanSetup::default())))
            .clone()
    })
}

/// This client's `TheLANGameInfo` lobby.
///
/// Callers holding their UI tree pass its `WindowManagerOwner` (window
/// handlers: `effects.window_manager_owner`; hosts: the owning
/// `GameClient::lan_setup()`). A missing owner is a lifecycle bug and fails loudly instead of handing out a scratch
/// lobby whose writes would be silently discarded.
pub fn get_lan_setup(
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
) -> Arc<Mutex<LanSetup>> {
    if let Some(owner) = owner {
        return owner.lan_setup();
    }
    #[cfg(test)]
    {
        return test_lan_setup_handle();
    }
    #[cfg(not(test))]
    {
        panic!("LAN setup requires a WindowManagerOwner; no process scratch");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::skirmish_setup::SlotState;
    use crate::gui::window_manager::WindowManagerOwner;

    #[test]
    fn each_owner_has_its_own_lobby_and_menu_state_edits_it() {
        let a = WindowManagerOwner::new();
        let b = WindowManagerOwner::new();
        // The options menu bound to owner `a` writes through to a's lobby only.
        a.with_lan_game_options_mut(|state| {
            let handle = state.borrow().setup_handle();
            let mut setup = handle.lock().unwrap();
            setup.set_selected_map("Maps\\Alpha".into());
            let lobby = setup.game_info_mut();
            lobby.enter_game();
            lobby.set_local_ip(17);
            lobby
                .get_slot_mut(0)
                .unwrap()
                .set_state(SlotState::Player, "Host".into(), 17);
            let guest = lobby.get_slot_mut(1).unwrap();
            guest.set_state(SlotState::Player, "Guest".into(), 18);
            guest.set_accept();
            guest.set_map_availability(false);
            lobby.reset_accepted();
        });
        assert_eq!(
            get_lan_setup(Some(&a)).lock().unwrap().selected_map(),
            "Maps\\Alpha"
        );
        assert_eq!(get_lan_setup(Some(&b)).lock().unwrap().selected_map(), "");
        assert!(Arc::ptr_eq(&get_lan_setup(Some(&a)), &a.lan_setup()));
        let setup_a = a.lan_setup();
        let setup_b = b.lan_setup();
        let owned = setup_a.lock().unwrap();
        let peer = setup_b.lock().unwrap();
        assert_eq!(owned.game_info().get_local_slot_num(), 0);
        assert!(owned.game_info().get_slot(0).unwrap().is_accepted());
        let guest = owned.game_info().get_slot(1).unwrap();
        assert!(!guest.is_accepted());
        assert!(!guest.has_map());
        assert_eq!(peer.game_info().get_local_slot_num(), -1);
        assert!(!peer.game_info().get_slot(1).unwrap().is_occupied());
        assert!(peer.game_info().get_slot(1).unwrap().has_map());
    }
}
