//! Match launch validation, capacity warning, CD check retry, and `NewGame`
//! emission for `SkirmishGameOptionsMenu.cpp`.

use super::controls::{ensure_default_slots, write_skirmish_preferences};
use super::map_view::{choose_default_map, ensure_map_meta_registered};
use super::super::set_skirmish_button_pushed;
use super::{SkirmishGameOptionsState, with_state_on_owner};
use crate::gui::game_window::WindowEventEffects;
use crate::gui::message_box_ok;
use crate::message_stream::{GameMessage, GameMessageType};
use generals_game_domain::primitives::{GAME_SINGLE_PLAYER, GAME_SKIRMISH};

const DIFFICULTY_NORMAL: i32 = 1;
const MAX_FPS_SLIDER_VALUE: i32 = 60;
const GREATER_NO_FPS_LIMIT: i32 = 1000;

enum SkirmishStartResult {
    Done,
    MissingMap,
    TooManyPlayers(i32),
    CheckCd,
}

pub(super) fn skirmish_cd_retry() -> crate::cd_check::GameStartCallback {
    Box::new(|effects| {
        let owner = effects.window_manager_owner.expect("skirmish CD retry requires receiving owner");
        complete_skirmish_start(owner, effects);
    })
}

fn player_limit_message(manager: &crate::gui::window_manager::WindowManager, limit: i32) -> String {
    let text = manager.fetch_game_text("GUI:TooManyPlayers");
    if text.is_empty() || text.starts_with("MISSING:") {
        format!("This map supports up to {limit} players.")
    } else if text.contains("%d") {
        text.replace("%d", &limit.to_string())
    } else {
        format!("{text} {limit}")
    }
}

/// Preview the same limit as SkirmishGameOptionsMenu.cpp:500. Preserve
/// every opponent so returning to a larger map restores the original setup.
pub fn skirmish_capacity_warning(
    owner: &crate::gui::window_manager::WindowManagerOwner,
    manager: &crate::gui::window_manager::WindowManager,
) -> Option<String> {
    with_state_on_owner(Some(owner), |state| {
        let map = state.selected_map.as_deref()?;
        let limit = state.map_cache.as_ref()?.lock().unwrap_or_else(|e| e.into_inner())
            .player_limit(map)?;
        let occupied = state.setup.lock().unwrap_or_else(|e| e.into_inner()).lobby().get_num_players();
        (limit > 0 && occupied > limit as usize).then(|| player_limit_message(manager, limit))
    })
}

pub(super) fn complete_skirmish_start(
    owner: &crate::gui::window_manager::WindowManagerOwner,
    effects: &mut WindowEventEffects<'_>,
) {
    let result = with_state_on_owner(Some(owner), |state| start_skirmish_game(state, effects));
    match result {
        SkirmishStartResult::Done => {}
        SkirmishStartResult::MissingMap | SkirmishStartResult::TooManyPlayers(_) => {
            effects.with_manager(|manager, effects| {
                let localized = |key: &str, fallback: &str| {
                    let text = manager.fetch_game_text(key);
                    if text.is_empty() || text.starts_with("MISSING:") {
                        fallback.to_owned()
                    } else {
                        text
                    }
                };
                let title = localized("GUI:ErrorStartingGame", "Couldn’t start the game");
                let body = if let SkirmishStartResult::TooManyPlayers(limit) = result {
                    player_limit_message(manager, limit)
                } else {
                    localized("GUI:CantFindMap", "Map unavailable. Select another map and try again.")
                };
                message_box_ok(&title, &body, None, manager, effects)
            });
        }
        SkirmishStartResult::CheckCd => {
            crate::cd_check::check_for_cd_at_game_start(
                skirmish_cd_retry(),
                effects,
            );
        }
    }
}

fn start_skirmish_game(state: &mut SkirmishGameOptionsState, effects: &mut WindowEventEffects<'_>) -> SkirmishStartResult {
    ensure_default_slots(&state.setup);
    // Wave 837/840: prefer options/map-select residual over a stale shell/default map.
    // ShellMapMD must never beat a non-shell control/setup selection.
    let mut map_name = {
        let setup_handle = state.setup_handle();

        let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        let is_shellish = |m: &str| {
            let t = m.trim();
            if t.is_empty() {
                return true;
            }
            let lower = t.to_ascii_lowercase();
            lower.contains("shellmap") || lower == "default map"
        };
        let options_selected = state
            .selected_map
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let setup_selected = {
            let s = setup.selected_map().trim().to_string();
            if s.is_empty() { None } else { Some(s) }
        };
        let info = setup.lobby_mut();
        let current = info.get_map().to_string();
        let pick = [
            options_selected.clone(),
            setup_selected.clone(),
            Some(current),
        ]
        .into_iter()
        .flatten()
        .find(|m| !is_shellish(m))
        .or(options_selected)
        .or(setup_selected)
        .unwrap_or_default();
        if !pick.is_empty() {
            info.set_map(pick.clone());
        }
        info.get_map().to_string()
    };
    if map_name.is_empty() {
        choose_default_map(state);
        let setup_handle = state.setup_handle();

        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        map_name = setup.selected_map().to_string();
        if map_name.is_empty() {
            map_name = setup.lobby().get_map().to_string();
        }
    }
    if map_name.is_empty() {
        log::warn!("Skirmish Start aborted: no map");
        state.button_pushed = false;
        set_skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
        return SkirmishStartResult::Done;
    }
    log::info!("Skirmish Start map={map_name}");

    // Only headless fixtures lack a client cache. An archived retail map need
    // not have an extracted file, and a live miss must follow the C++ error path.
    if state.map_cache.is_none() {
        ensure_map_meta_registered(&map_name);
    }
    let Some(meta) = state.map_metadata(&map_name) else {
        log::warn!("Skirmish Start cache miss map={map_name}");
        state.button_pushed = false;
        set_skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
        return SkirmishStartResult::MissingMap;
    };

    let player_count = {
        let setup_handle = state.setup_handle();

        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.lobby().get_num_players()
    };
    if player_count > meta.num_players.max(0) as usize {
        state.button_pushed = false;
        set_skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
        return SkirmishStartResult::TooManyPlayers(meta.num_players.max(0));
    }
    if !is_first_cd_present() {
        state.button_pushed = false;
        set_skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
        return SkirmishStartResult::CheckCd;
    }

    let mut max_fps = effects
        .with_manager(|manager, effects| manager.get_window_by_id(state.slider_game_speed_id))
        .and_then(|slider_window| {
            let mut slider_guard = slider_window.borrow_mut();
            slider_guard
                .horizontal_slider_mut()
                .map(|slider| slider.value())
        })
        .unwrap_or(MAX_FPS_SLIDER_VALUE);
    if max_fps > MAX_FPS_SLIDER_VALUE {
        max_fps = GREATER_NO_FPS_LIMIT;
    }
    if max_fps < 15 {
        max_fps = 15;
    }

    let mut is_skirmish = true;
    if !meta.is_multiplayer {
        is_skirmish = false;
    }

    if effects.menu_world().in_game {
        effects
            .emitted_messages
            .push(GameMessage::new(GameMessageType::ClearGameData));
    }

    {
        let setup_handle = state.setup_handle();

        let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.lobby_mut().start_game(0);
    }
    // The retained seed travels with this exact NewGame. Native admission runs
    // it after the preceding ClearGameData and before preparation callbacks.
    write_skirmish_preferences(state, None, effects);

    let (local_slot, old_factions_only) = {
        let setup_handle = state.setup_handle();

        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        let info = setup.lobby();
        (info.get_local_slot_num(), info.old_factions_only())
    };
    let descriptor = game_engine::common::message_stream::ClientSkirmishLaunch {
        map: map_name.clone(),
        game_info: crate::gui::skirmish_setup::snapshot_skirmish_lobby(
            &state.setup.lock().unwrap_or_else(|e| e.into_inner()),
        ),
        local_slot,
        old_factions_only,
        fog_of_war: game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(
            |settings| settings.is_shroud_in_multiplayer,
        ),
        game_mode_code: if is_skirmish {
            GAME_SKIRMISH
        } else {
            GAME_SINGLE_PLAYER
        },
        max_fps,
    };

    let mut msg = GameMessage::new(GameMessageType::NewGame);
    msg.append_integer_argument(if is_skirmish {
        GAME_SKIRMISH
    } else {
        GAME_SINGLE_PLAYER
    });
    msg.append_integer_argument(DIFFICULTY_NORMAL);
    msg.append_integer_argument(0);
    msg.append_integer_argument(max_fps);
    msg.set_skirmish_launch(descriptor);
    effects.emitted_messages.push(msg);
    log::info!("Skirmish Start posted NewGame skirmish={is_skirmish} fps={max_fps} map={map_name}");
    SkirmishStartResult::Done
}

fn is_first_cd_present() -> bool {
    // C++ IsFirstCDPresent in SkirmishGameOptionsMenu.cpp — not copy-protection.
    crate::cd_check::is_first_cd_present()
}
