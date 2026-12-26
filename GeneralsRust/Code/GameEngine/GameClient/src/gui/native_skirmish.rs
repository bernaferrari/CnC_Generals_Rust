//! Non-window skirmish admission for a native shell. The lobby and map cache
//! remain the receiving client's so NewGame can use the normal callback path.
use super::{
    SkirmishPreferences,
    callbacks::{self, skirmish_game_options_menu::SkirmishGameOptionsState},
    gadgets::{ListBox, ListBoxItemData},
    skirmish_setup::SlotState,
    window_manager::WindowManagerOwner,
};
use crate::map_util::{MapCache, append_cached_maps};
use game_engine::common::{
    skirmish_battle_honors::SkirmishBattleHonors, system::get_unsigned_int_from_registry,
};
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_arch = "wasm32")]
use web_time::{SystemTime, UNIX_EPOCH};

/// SkirmishGameOptionsMenu.cpp's entry path, without a layout or widget tree.
pub fn open(owner: &WindowManagerOwner, cache: &Arc<Mutex<MapCache>>) {
    let setup = owner.skirmish_setup();
    owner.with_skirmish_game_options_mut(|state| {
        *state.borrow_mut() = SkirmishGameOptionsState::for_setup(setup.clone());
    });
    owner.bind_skirmish_map_cache(cache);
    callbacks::set_skirmish_button_pushed(owner, false);
    let prefs = SkirmishPreferences::new();
    let (path, meta) = {
        let mut cache = match cache.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let path = prefs.preferred_map_in(&mut cache);
        let meta = cache.find_map(&path);
        (path, meta)
    };
    let name = prefs.get_user_name();
    let wins = SkirmishBattleHonors::new().get_wins();
    {
        let mut setup = match setup.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        setup.set_use_system_maps(prefs.uses_system_map_dir());
        let lobby = setup.lobby_mut();
        lobby.set_local_ip(0);
        lobby.enter_game();
        if let Some(player) = lobby.get_slot_mut(0) {
            player.set_state(SlotState::Player, name.clone(), 0);
            player.set_color(prefs.get_preferred_color());
            player.set_player_template(prefs.get_preferred_faction());
        }
        if let Some(opponent) = lobby.get_slot_mut(1) {
            let difficulty = if wins > 10 {
                SlotState::BrutalAI
            } else if wins > 5 {
                SlotState::MedAI
            } else {
                SlotState::EasyAI
            };
            opponent.set_state(difficulty, name.clone(), 0);
        }
        if let Some(slots) = prefs.lobby_slots() {
            lobby.restore_preferences(slots);
        }
        // The separate nickname preference can be newer than the saved roster.
        if let Some(player) = lobby.get_slot_mut(0) {
            player.set_name(name);
        }
        lobby.reset_start_spots();
        lobby.set_seed(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i32,
        );
        if get_unsigned_int_from_registry("", "Preorder").unwrap_or(0) != 0 {
            lobby.mark_player_as_preorder(0);
        }
        lobby.set_starting_cash(prefs.get_starting_cash());
        lobby.set_superweapon_restriction(u16::from(prefs.get_superweapon_restricted()));
        lobby.set_extras(prefs.get_match_extras());
        if let Some(meta) = meta {
            lobby.set_map_crc(meta.crc);
            lobby.set_map_size(meta.filesize);
        }
    }
    callbacks::set_skirmish_menu_selected_map_on(Some(owner), path);
    crate::shell_hooks::signal_ui_interaction(
        crate::shell_hooks::SHELL_SCRIPT_HOOK_SKIRMISH_OPENED,
    );
}

/// MapUtil owns name formatting, banned maps, directory matching and order.
/// Its standalone data model needs no GameWindow or layout registration.
pub fn maps(cache: &MapCache, system: bool) -> Vec<(String, String)> {
    let mut rows = ListBox::new(0, 0, 0, 1, 1);
    if !system {
        append_cached_maps(cache, &mut rows, false, false, None);
    }
    append_cached_maps(cache, &mut rows, system, true, None);
    rows.items()
        .iter()
        .filter_map(|row| {
            let ListBoxItemData::Text(path) = row.data.as_ref()? else {
                return None;
            };
            Some((path.clone(), row.text.clone()))
        })
        .collect()
}

/// Back persists the same choices as Start. The sealed Start callback also
/// saves these values itself immediately before creating ClientSkirmishLaunch.
pub fn save_preferences(setup: &super::skirmish_setup::SkirmishSetup) {
    let mut prefs = SkirmishPreferences::new();
    let lobby = setup.lobby();
    if let Some(player) = lobby.get_slot(0) {
        prefs.set_user_name(player.get_name().to_owned());
        prefs.set_preferred_color(player.get_color());
        prefs.set_preferred_faction(player.get_player_template());
    }
    prefs.set_starting_cash(lobby.get_starting_cash());
    prefs.set_superweapon_restricted(lobby.get_superweapon_restriction() != 0);
    prefs.set_match_extras(lobby.extras());
    prefs.set_preferred_map(lobby.get_map().to_owned());
    prefs.set_lobby_slots(&lobby.preferences());
    prefs.set_use_system_map_dir(setup.use_system_maps());
    prefs.write();
}
