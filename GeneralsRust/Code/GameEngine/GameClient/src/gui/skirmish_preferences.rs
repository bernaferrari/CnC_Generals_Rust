//! Skirmish preference storage (Skirmish.ini).

use game_engine::common::system::skirmish_game_info::MatchExtras;
use super::skirmish_setup::{LobbyPreferences, PLAYERTEMPLATE_MIN, PLAYERTEMPLATE_RANDOM};
use crate::map_util::{MapCache, get_map_cache_manager};
use game_engine::common::ini::get_global_data;
use game_engine::common::ini::ini_multiplayer::with_multiplayer_settings;
use game_engine::common::preferences::default_starting_cash;
use game_engine::common::rts::player_template::get_player_template_store;
use super::menu_preferences;
use std::collections::HashMap;
use std::path::PathBuf;

const SLOT_LIST_KEY: &str = "LobbySlots";
const COLOR_KEY: &str = "Color";
const PLAYER_TEMPLATE_KEY: &str = "PlayerTemplate";
const USE_SYSTEM_MAP_DIR_KEY: &str = "UseSystemMapDir";
const MAP_KEY: &str = "Map";
const AIR_DROPS_KEY: &str = "AirDrops";
const REVEAL_LAST_BASES_KEY: &str = "RevealLastBases";
const SUPERWEAPON_RESTRICTION_KEY: &str = "SuperweaponRestrict";
const STARTING_CASH_KEY: &str = "StartingCash";

#[derive(Debug, Default)]
pub struct SkirmishPreferences {
    data: HashMap<String, String>,
}

impl SkirmishPreferences {
    pub fn new() -> Self {
        Self {
            data: menu_preferences::read(&preferences_file()),
        }
    }

    pub fn write(&self) {
        menu_preferences::write(&preferences_file(), &self.data);
    }

    pub(crate) fn lobby_slots(&self) -> Option<LobbyPreferences> {
        serde_json::from_str(self.data.get(SLOT_LIST_KEY)?).ok()
    }

    pub(crate) fn set_lobby_slots(&mut self, value: &LobbyPreferences) {
        if let Ok(record) = serde_json::to_string(value) {
            self.data.remove("SlotList");
            self.data.insert(SLOT_LIST_KEY.to_owned(), record);
        }
    }

    pub fn get_user_name(&self) -> String {
        menu_preferences::user_name(&self.data)
    }

    pub fn set_user_name(&mut self, value: String) {
        menu_preferences::set_user_name(&mut self.data, &value);
    }

    pub fn get_preferred_color(&self) -> i32 {
        let mut value = self
            .data
            .get(COLOR_KEY)
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(-1);
        let max_colors = with_multiplayer_settings(|settings| settings.get_num_colors());
        if value < -1 || value >= max_colors {
            value = -1;
        }
        value
    }

    pub fn set_preferred_color(&mut self, value: i32) {
        self.data.insert(COLOR_KEY.to_string(), value.to_string());
    }

    pub fn get_preferred_faction(&self) -> i32 {
        let parsed = self
            .data
            .get(PLAYER_TEMPLATE_KEY)
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(PLAYERTEMPLATE_RANDOM);
        if parsed < PLAYERTEMPLATE_MIN {
            return PLAYERTEMPLATE_RANDOM;
        }
        let store = get_player_template_store();
        if parsed >= store.len() as i32 {
            PLAYERTEMPLATE_RANDOM
        } else if parsed >= 0 {
            store
                .get_nth_player_template(parsed as usize)
                .filter(|template| !template.starting_building.is_empty())
                .filter(|template| {
                    game_engine::common::ini::get_authored_general_by_template_name(
                        template.get_name(),
                    )
                    .map(|general| general.is_starting_enabled())
                    .unwrap_or(true)
                })
                .map(|_| parsed)
                .unwrap_or(PLAYERTEMPLATE_RANDOM)
        } else {
            parsed
        }
    }

    pub fn set_preferred_faction(&mut self, value: i32) {
        self.data
            .insert(PLAYER_TEMPLATE_KEY.to_string(), value.to_string());
    }

    pub fn uses_system_map_dir(&self) -> bool {
        self.data
            .get(USE_SYSTEM_MAP_DIR_KEY)
            .map(|value| value.eq_ignore_ascii_case("yes"))
            .unwrap_or(true)
    }

    pub fn set_use_system_map_dir(&mut self, value: bool) {
        self.data.insert(
            USE_SYSTEM_MAP_DIR_KEY.to_string(),
            if value { "yes" } else { "no" }.to_string(),
        );
    }

    pub fn get_preferred_map(&self) -> String {
        let cache = get_map_cache_manager();
        let mut cache = match cache.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        self.preferred_map_in(&mut cache)
    }

    pub(crate) fn preferred_map_in(&self, cache: &mut MapCache) -> String {
        cache.update_cache();
        let stored = self
            .data
            .get(MAP_KEY)
            .map(|value| menu_preferences::decode(value))
            .unwrap_or_default();
        let trimmed = stored.trim();
        if !trimmed.is_empty() && cache.find_map(trimmed).is_some_and(|meta| meta.is_multiplayer) {
            trimmed.to_string()
        } else {
            cache.default_map(true)
        }
    }

    pub fn set_preferred_map(&mut self, value: String) {
        self.data.insert(MAP_KEY.to_string(), value);
    }

    pub fn get_superweapon_restricted(&self) -> bool {
        self.data
            .get(SUPERWEAPON_RESTRICTION_KEY)
            .map(|value| value.eq_ignore_ascii_case("yes"))
            .unwrap_or(false)
    }

    pub fn set_superweapon_restricted(&mut self, value: bool) {
        self.data.insert(
            SUPERWEAPON_RESTRICTION_KEY.to_string(),
            if value { "yes" } else { "no" }.to_string(),
        );
    }

    /// The added rules start switched on; only a written "no" turns one off.
    pub fn get_match_extras(&self) -> MatchExtras {
        let on = |key| self.data.get(key).is_none_or(|value| !value.eq_ignore_ascii_case("no"));
        MatchExtras { air_drops: on(AIR_DROPS_KEY), reveal_last_bases: on(REVEAL_LAST_BASES_KEY) }
    }

    pub fn set_match_extras(&mut self, extras: MatchExtras) {
        for (key, on) in [(AIR_DROPS_KEY, extras.air_drops), (REVEAL_LAST_BASES_KEY, extras.reveal_last_bases)] {
            self.data.insert(key.to_string(), if on { "yes" } else { "no" }.to_string());
        }
    }

    pub fn get_starting_cash(&self) -> u32 {
        self.data
            .get(STARTING_CASH_KEY)
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or_else(default_starting_cash)
    }

    pub fn set_starting_cash(&mut self, value: u32) {
        self.data
            .insert(STARTING_CASH_KEY.to_string(), value.to_string());
    }

    pub fn get_int(&self, key: &str, default: i32) -> i32 {
        self.data
            .get(key)
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(default)
    }

    pub fn set_int(&mut self, key: &str, value: i32) {
        self.data.insert(key.to_string(), value.to_string());
    }
}

fn preferences_file() -> PathBuf {
    let mut path = get_global_data()
        .map(|data| PathBuf::from(data.read().get_path_user_data()))
        .unwrap_or_else(|| PathBuf::from("UserData/"));
    path.push("Skirmish.ini");
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_lobby_preferences_restore_slots_without_replacing_receiving_map_or_cash() {
        crate::test_support::ensure_ambient_host();
        use crate::gui::skirmish_setup::{SkirmishLobby, SlotState};

        let mut source = SkirmishLobby::default();
        source.enter_game();
        source.set_map("Maps/Source/Source.map".into());
        let source_slot = source.get_slot_mut(0).expect("skirmish player slot");
        source_slot.set_state(SlotState::Player, "Commander; = \"Unicode ü\"".into(), 0);
        source_slot.set_color(3);
        source_slot.set_team_number(1);
        source_slot.set_player_template(2);

        let mut preferences = SkirmishPreferences::default();
        preferences.set_lobby_slots(&source.preferences());
        let mut receiver = SkirmishLobby::default();
        receiver.enter_game();
        receiver.set_map("Maps/Receiving/Receiving.map".into());
        receiver.set_starting_cash(17500);
        receiver.restore_preferences(preferences.lobby_slots().expect("typed slot list"));

        let saved = receiver.snapshot();
        assert_eq!(saved.slots[0].name, "Commander; = \"Unicode ü\"");
        assert_eq!(saved.slots[0].color, 3);
        assert_eq!(saved.slots[0].team_number, 1);
        assert_eq!(saved.slots[0].player_template, 2);
        assert_eq!(saved.map_name, "Maps/Receiving/Receiving.map");
        assert_eq!(saved.starting_cash, 17500);
        assert_eq!(receiver.get_local_slot_num(), 0);

        receiver
            .get_slot_mut(0)
            .expect("receiving player")
            .set_color(7);
        assert_eq!(source.snapshot().slots[0].color, 3);
    }

    #[test]
    fn set_preferred_map_preserves_cpp_raw_value() {
        crate::test_support::ensure_ambient_host();
        let mut prefs = SkirmishPreferences::default();
        prefs.set_preferred_map("Maps\\Official Map".to_string());

        assert_eq!(
            prefs.data.get(MAP_KEY).map(String::as_str),
            Some("Maps\\Official Map")
        );
    }
}
