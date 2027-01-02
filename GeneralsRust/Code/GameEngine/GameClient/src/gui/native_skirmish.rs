//! Non-window skirmish admission for a native shell. The lobby and map cache
//! remain the receiving client's so NewGame can use the normal callback path.
use super::{
    SkirmishPreferences,
    gadgets::{ListBox, ListBoxItemData},
    game_window::WindowEventEffects,
    skirmish_setup::{SkirmishSetup, SlotState, snapshot_skirmish_lobby},
    window_manager::WindowManagerOwner,
};
use crate::game_text::GameText;
use crate::map_util::{MapCache, append_cached_maps};
use crate::message_stream::{GameMessage, GameMessageType};
use game_engine::common::{
    ini::ini_multiplayer::with_multiplayer_settings, message_stream::ClientSkirmishLaunch,
    skirmish_battle_honors::SkirmishBattleHonors, system::get_unsigned_int_from_registry,
};
use generals_game_domain::primitives::{GAME_SINGLE_PLAYER, GAME_SKIRMISH};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

const DIFFICULTY_NORMAL: i32 = 1;
const MAX_FPS: i32 = 60;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// SkirmishGameOptionsMenu.cpp's entry path, without a layout or widget tree.
pub fn open(owner: &WindowManagerOwner, cache: &Arc<Mutex<MapCache>>) {
    let prefs = SkirmishPreferences::new();
    let (path, meta) = {
        let mut cache = lock(cache);
        let path = prefs.preferred_map_in(&mut cache);
        let meta = cache.find_map(&path);
        (path, meta)
    };
    let name = prefs.get_user_name();
    let wins = SkirmishBattleHonors::new().get_wins();
    {
        let handle = owner.skirmish_setup();
        let mut setup = lock(&handle);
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
            game_engine::common::clock::wall_time()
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
    select_map(&owner.skirmish_setup(), &path);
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

/// The map both the page and the match use.
pub fn select_map(setup: &Mutex<SkirmishSetup>, map: &str) {
    let mut setup = lock(setup);
    setup.set_selected_map(map.to_owned());
    setup.lobby_mut().set_map(map.to_owned());
}

/// Why Start did not launch a match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    NoMap,
    MapNotFound(String),
    TooManyPlayers { limit: usize },
    GameDataUnavailable,
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoMap => f.write_str("Choose a battlefield first."),
            Self::MapNotFound(_) => f.write_str("Map unavailable. Choose another battlefield."),
            Self::TooManyPlayers { limit } => {
                write!(f, "This map supports up to {limit} players.")
            }
            Self::GameDataUnavailable => {
                f.write_str("Game data unavailable. Check the installation and try again.")
            }
        }
    }
}

/// SkirmishGameOptionsMenu.cpp `startPressed`: validate the lobby, save the
/// player's choices and queue NewGame with a frozen copy of the lobby.
pub fn start(
    cache: &Mutex<MapCache>,
    effects: &mut WindowEventEffects<'_>,
) -> Result<(), StartError> {
    let handle = effects
        .window_manager_owner
        .expect("skirmish start requires its receiving client")
        .skirmish_setup();
    let mut setup = lock(&handle);
    seat_default_players(&mut setup);
    let (map, meta) = {
        let cache = lock(cache);
        let map = launch_map(&setup, &cache).ok_or(StartError::NoMap)?;
        let meta = cache
            .find_map(&map)
            .ok_or_else(|| StartError::MapNotFound(map.clone()))?;
        (map, meta)
    };
    let limit = meta.num_players.max(0) as usize;
    if setup.lobby().get_num_players() > limit {
        return Err(StartError::TooManyPlayers { limit });
    }
    if !crate::cd_check::is_first_cd_present() {
        return Err(StartError::GameDataUnavailable);
    }

    if effects.menu_world().in_game {
        effects
            .emitted_messages
            .push(GameMessage::new(GameMessageType::ClearGameData));
    }
    let lobby = setup.lobby_mut();
    lobby.set_map(map.clone());
    lobby.start_game(0);
    save_preferences(&setup);

    let lobby = setup.lobby();
    let game_mode_code = if meta.is_multiplayer {
        GAME_SKIRMISH
    } else {
        GAME_SINGLE_PLAYER
    };
    let mut message = GameMessage::new(GameMessageType::NewGame);
    message.append_integer_argument(game_mode_code);
    message.append_integer_argument(DIFFICULTY_NORMAL);
    message.append_integer_argument(0);
    message.append_integer_argument(MAX_FPS);
    log::info!("Skirmish start: map={map} mode={game_mode_code}");
    // The retained seed travels with this exact NewGame. Native admission runs
    // it after the preceding ClearGameData and before preparation callbacks.
    message.set_skirmish_launch(ClientSkirmishLaunch {
        map,
        game_info: snapshot_skirmish_lobby(&setup),
        local_slot: lobby.get_local_slot_num(),
        old_factions_only: lobby.old_factions_only(),
        fog_of_war: with_multiplayer_settings(|settings| settings.is_shroud_in_multiplayer),
        game_mode_code,
        max_fps: MAX_FPS,
    });
    effects.emitted_messages.push(message);
    Ok(())
}

/// The chosen map, or the first multiplayer map when nothing was chosen. The
/// menu's background battle is never a valid choice.
fn launch_map(setup: &SkirmishSetup, cache: &MapCache) -> Option<String> {
    let playable = |map: &str| {
        let map = map.trim().to_ascii_lowercase();
        !map.is_empty() && map != "default map" && !map.contains("shellmap")
    };
    [setup.selected_map(), setup.lobby().get_map()]
        .into_iter()
        .find(|map| playable(map))
        .map(|map| map.trim().to_owned())
        .or_else(|| {
            cache
                .iter_maps()
                .into_iter()
                .filter(|(name, meta)| meta.is_multiplayer && playable(name))
                .map(|(name, _)| name)
                .min()
        })
}

/// A lobby nobody opened still needs the local player and one opponent. A
/// configured lobby is authoritative: open and closed slots stay as they are.
fn seat_default_players(setup: &mut SkirmishSetup) {
    let lobby = setup.lobby_mut();
    if lobby.get_slot(0).is_some_and(|slot| slot.is_occupied()) {
        return;
    }
    if let Some(slot) = lobby.get_slot_mut(0) {
        slot.set_state(SlotState::Player, GameText::fetch("GUI:Player"), 0);
        slot.set_color(0);
    }
    if let Some(slot) = lobby.get_slot_mut(1)
        && !slot.is_occupied()
    {
        slot.set_state(SlotState::MedAI, GameText::fetch("GUI:Computer"), 0);
    }
}

/// Back and Start both persist the page's choices.
pub fn save_preferences(setup: &SkirmishSetup) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::ini_map_cache::MapMetaData;

    fn maps_for(entries: &[(&str, i32)]) -> Mutex<MapCache> {
        let mut cache = MapCache::new_owned();
        for (name, players) in entries {
            let mut meta = MapMetaData::default();
            meta.num_players = *players;
            meta.is_multiplayer = true;
            cache.insert_map_metadata_for_tests((*name).to_owned(), meta);
        }
        Mutex::new(cache)
    }

    fn press_start(
        owner: &WindowManagerOwner,
        cache: &Mutex<MapCache>,
    ) -> (Result<(), StartError>, Vec<GameMessage>) {
        let mut messages = Vec::new();
        let result = {
            let mut effects = WindowEventEffects::new(&mut messages);
            effects.window_manager_owner = Some(owner);
            effects.menu_world = Some(Default::default());
            start(cache, &mut effects)
        };
        (result, messages)
    }

    #[test]
    fn start_queues_the_receiving_clients_lobby() {
        crate::test_support::ensure_ambient_host();
        let (owner, peer) = (WindowManagerOwner::new(), WindowManagerOwner::new());
        let cache = maps_for(&[("maps/a.map", 4), ("maps/b.map", 4)]);
        select_map(&owner.skirmish_setup(), "maps/b.map");
        select_map(&peer.skirmish_setup(), "maps/a.map");

        let (result, messages) = press_start(&owner, &cache);

        assert_eq!(result, Ok(()));
        let launch = messages
            .iter()
            .find_map(|message| message.skirmish_launch())
            .expect("NewGame carries the launch");
        assert_eq!(launch.map, "maps/b.map");
        assert_eq!(lock(&owner.skirmish_setup()).lobby().get_num_players(), 2);
        assert_eq!(lock(&peer.skirmish_setup()).selected_map(), "maps/a.map");
    }

    #[test]
    fn a_crowded_or_missing_map_is_refused_without_changing_the_lobby() {
        crate::test_support::ensure_ambient_host();
        let owner = WindowManagerOwner::new();
        let cache = maps_for(&[("maps/small.map", 2)]);
        let handle = owner.skirmish_setup();
        for index in 0..3 {
            let mut setup = lock(&handle);
            let slot = setup.lobby_mut().get_slot_mut(index).unwrap();
            slot.set_state(SlotState::MedAI, format!("CPU {index}"), 0);
        }

        select_map(&handle, "maps/small.map");
        let (result, messages) = press_start(&owner, &cache);
        assert_eq!(result, Err(StartError::TooManyPlayers { limit: 2 }));
        assert!(messages.is_empty());

        select_map(&handle, "maps/gone.map");
        let (result, messages) = press_start(&owner, &cache);
        assert_eq!(result, Err(StartError::MapNotFound("maps/gone.map".into())));
        assert!(messages.is_empty());
        assert_eq!(lock(&handle).lobby().get_num_players(), 3);
    }

    #[test]
    fn the_background_battle_is_never_launched() {
        crate::test_support::ensure_ambient_host();
        let owner = WindowManagerOwner::new();
        let cache = maps_for(&[("maps/b.map", 4), ("maps/a.map", 4)]);
        select_map(&owner.skirmish_setup(), "Maps/ShellMapMD/ShellMapMD.map");
        let (result, messages) = press_start(&owner, &cache);
        assert_eq!(result, Ok(()));
        assert_eq!(messages.last().unwrap().skirmish_launch().unwrap().map, "maps/a.map");
    }
}
