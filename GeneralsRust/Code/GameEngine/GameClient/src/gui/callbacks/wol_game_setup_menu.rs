//! WOLGameSetupMenu.cpp callback port.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::game_text::GameText;
use crate::gamespy_game::{
    push_gamespy_game_options, with_gamespy_game_info, with_gamespy_game_info_mut,
};
use crate::gamespy_overlay::{
    GameSpyOverlayType, close_all_overlays, close_overlay, gs_message_box_ok, raise_gs_message_box,
    toggle_overlay,
};
use crate::gui::callbacks::online_callback_support::{
    challenge_general_starts_enabled, combo_item_data_eq, lookup_window_image, packed_ui_color,
};
use crate::gui::game_window::Image;

use crate::gui::gadgets::ComboBoxItem;
use crate::gui::game_window::WindowInstanceData;
use crate::gui::{
    GameWindow, WindowLayout, WindowMessage, WindowMsgData, WindowMsgHandled, WindowStatus,
    get_shell,
};
use crate::map_util::{
    find_draw_positions, get_map_cache_manager, get_map_preview_image,
    get_supply_and_tech_image_locations,
};
use game_engine::common::ini::ini_map_cache::MapMetaData;
use game_engine::common::ini::ini_multiplayer::with_multiplayer_settings;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::preferences::CustomMatchPreferences;
use game_engine::common::rts::player_template::get_player_template_store;
use game_network::gamespy::buddy_thread::get_buddy_message_queue;
use game_network::gamespy::peer_defs::{
    BuddyMessage, GameSpyColor, PlayerInfo, default_gamespy_colors, get_gamespy_info,
};
use game_network::gamespy::peer_thread::{
    PeerRequest, PeerRequestType, PeerResponseType, get_peer_message_queue,
};
use game_network::gamespy::persistent_storage_thread::{
    PSPlayerStats, PSRequest, PSRequestType, PSResponseType, get_ps_message_queue,
};
use game_network::{
    FirewallBehaviorType, GameInfo, MAX_SLOTS, Money, PLAYERTEMPLATE_MIN, PLAYERTEMPLATE_OBSERVER,
    PLAYERTEMPLATE_RANDOM, SlotState, parse_ascii_string_to_game_info,
};

mod controls;
mod launch_and_chat;
mod lifecycle;
mod map_and_tooltips;
mod network_update;

pub use lifecycle::{
    wol_game_setup_menu_init, wol_game_setup_menu_input, wol_game_setup_menu_shutdown,
    wol_game_setup_menu_system,
};
pub use network_update::wol_game_setup_menu_update;

use controls::{
    handle_color_selection, handle_limit_superweapons_click, handle_start_position_selection,
    handle_starting_cash_selection, handle_team_selection, handle_template_selection,
    populate_color_combo, populate_starting_cash_combo, populate_team_combo,
    populate_template_combo, update_slot_list,
};
use launch_and_chat::{
    first_selectable_player, handle_slash_command, next_selectable_player,
    send_stats_to_other_players, start_pressed,
};
use map_and_tooltips::{
    game_accept_tooltip, map_selector_tooltip, ping_tooltip, player_tooltip, update_map_preview,
};
use network_update::firewall_behavior_from_int;

const KEY_ESC: usize = 0x1B;
const KEY_STATE_UP: usize = 0x0001;
const SUPPLY_TECH_SIZE: i32 = 15;

fn slot_state_from_int(value: i32) -> SlotState {
    match value {
        0 => SlotState::Open,
        1 => SlotState::Closed,
        2 => SlotState::EasyAI,
        3 => SlotState::MedAI,
        4 => SlotState::BrutalAI,
        5 => SlotState::Player,
        _ => SlotState::Open,
    }
}

#[derive(Default)]
pub(crate) struct WolGameSetupState {
    parent_id: i32,
    button_back_id: i32,
    button_start_id: i32,
    button_emote_id: i32,
    button_select_map_id: i32,
    button_communicator_id: i32,
    text_entry_chat_id: i32,
    text_entry_map_display_id: i32,
    listbox_chat_id: i32,
    map_window_id: i32,
    map_select_preview_id: i32,
    checkbox_use_stats_id: i32,
    checkbox_limit_superweapons_id: i32,
    combo_box_starting_cash_id: i32,
    checkbox_limit_armies_id: i32,
    combo_box_player_ids: [i32; MAX_SLOTS],
    static_text_player_ids: [i32; MAX_SLOTS],
    button_accept_ids: [i32; MAX_SLOTS],
    combo_box_color_ids: [i32; MAX_SLOTS],
    combo_box_template_ids: [i32; MAX_SLOTS],
    combo_box_team_ids: [i32; MAX_SLOTS],
    button_map_start_position_ids: [i32; MAX_SLOTS],
    generic_ping_ids: [i32; MAX_SLOTS],
    parent: Option<Rc<RefCell<GameWindow>>>,
    button_back: Option<Rc<RefCell<GameWindow>>>,
    button_start: Option<Rc<RefCell<GameWindow>>>,
    button_emote: Option<Rc<RefCell<GameWindow>>>,
    button_select_map: Option<Rc<RefCell<GameWindow>>>,
    text_entry_chat: Option<Rc<RefCell<GameWindow>>>,
    text_entry_map_display: Option<Rc<RefCell<GameWindow>>>,
    listbox_chat: Option<Rc<RefCell<GameWindow>>>,
    map_window: Option<Rc<RefCell<GameWindow>>>,
    checkbox_use_stats: Option<Rc<RefCell<GameWindow>>>,
    checkbox_limit_superweapons: Option<Rc<RefCell<GameWindow>>>,
    combo_box_starting_cash: Option<Rc<RefCell<GameWindow>>>,
    checkbox_limit_armies: Option<Rc<RefCell<GameWindow>>>,
    wol_map_select_layout: Option<Rc<RefCell<WindowLayout>>>,
    ping_images: [Option<Image>; 3],
    next_screen: Option<String>,
    is_shutting_down: bool,
    button_pushed: bool,
    raise_message_boxes: bool,
    launch_game_next: bool,
    init_done: bool,
    last_slotlist_time: u128,
    enter_time: u128,
    initial_accept_enable: bool,
    slotlist_updates_enabled: bool,
}

#[cfg(test)]
thread_local! {
    static TEST_WOL_GAME_SETUP_STATE: std::cell::OnceCell<Rc<RefCell<WolGameSetupState>>> =
        const { std::cell::OnceCell::new() };
}

fn game_setup_state_on_owner(
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
) -> Rc<RefCell<WolGameSetupState>> {
    if let Some(owner) = owner {
        return owner.wol_game_setup_state_handle();
    }
    #[cfg(test)]
    {
        return TEST_WOL_GAME_SETUP_STATE.with(|cell| {
            cell.get_or_init(|| Rc::new(RefCell::new(WolGameSetupState::default())))
                .clone()
        });
    }
    #[cfg(not(test))]
    {
        Rc::new(RefCell::new(WolGameSetupState::default()))
    }
}

fn game_setup_state(owner: Option<&crate::gui::window_manager::WindowManagerOwner>) -> Rc<RefCell<WolGameSetupState>> {
    game_setup_state_on_owner(owner)
}

pub(crate) fn refresh_map_selection_ui(owner: Option<&crate::gui::window_manager::WindowManagerOwner>) {
    let state_slot = game_setup_state(owner);
    let mut state = state_slot.borrow_mut();
    update_slot_list(&mut state);
}

fn name_to_id(name: &str) -> i32 {
    NameKeyGenerator::name_to_key(name) as i32
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn is_host() -> bool {
    get_gamespy_info()
        .and_then(|info| info.lock().ok().map(|guard| guard.am_i_host()))
        .unwrap_or_else(|| with_gamespy_game_info(|game| game.am_i_host()))
}

fn set_window_image(win: &Option<Rc<RefCell<GameWindow>>>, image_name: &str) {
    let Some(win) = win else {
        return;
    };
    if image_name.is_empty() {
        return;
    }

    let Some(image) = lookup_window_image(image_name) else {
        return;
    };
    let mut guard = win.borrow_mut();
    if guard.set_enabled_image(0, image).is_ok() {
        guard.set_status(WindowStatus::IMAGE);
    }
}

fn set_window_tooltip(window: &GameWindow, tooltip: &str) {
    let id = window.get_id() as i32;
    owner.with_manager(|manager| {
        if let Some(win) = manager.get_window_by_id(id) {
            win.borrow_mut().set_tooltip(tooltip);
        }
    });
}

fn combo_box_selected_index(window: &Option<Rc<RefCell<GameWindow>>>) -> Option<usize> {
    let Some(window) = window.as_ref() else {
        return None;
    };
    let guard = window.borrow();
    match guard.widget() {
        Some(crate::gui::WindowWidget::ComboBox(combo)) => combo.selected_index(),
        _ => None,
    }
}

fn set_combo_box_selected_by_data(window: &Option<Rc<RefCell<GameWindow>>>, data: i32) {
    let Some(window) = window.as_ref() else {
        return;
    };
    let mut guard = window.borrow_mut();
    if let Some(combo) = guard.combo_box_mut() {
        if let Some(index) = combo
            .items()
            .iter()
            .position(|item| combo_item_data_eq(item.data, data))
        {
            guard.set_combo_box_selected(index, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_command_ignores_non_slash_text() {
        crate::test_support::ensure_ambient_host();
        assert!(!handle_slash_command("hello"));
        assert!(!handle_slash_command(""));
    }

    #[test]
    fn firewall_behavior_from_int_matches_cpp_bit_values() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(firewall_behavior_from_int(1), FirewallBehaviorType::Simple);
        assert_eq!(
            firewall_behavior_from_int(2),
            FirewallBehaviorType::DumbMangling
        );
        assert_eq!(firewall_behavior_from_int(0), FirewallBehaviorType::Unknown);
    }

    #[test]
    fn game_setup_esc_is_ignored_because_cpp_esc_block_is_dead() {
        crate::test_support::ensure_ambient_host();
        let dummy = GameWindow::new();
        assert_eq!(
            wol_game_setup_menu_input(&dummy, WindowMessage::Char, KEY_ESC, KEY_STATE_UP),
            WindowMsgHandled::Ignored
        );
    }

    #[test]
    fn starting_cash_converts_engine_money_count_to_network_money() {
        crate::test_support::ensure_ambient_host();
        let engine = game_engine::common::rts::money::Money::new_with_amount(7500);
        let network = Money::new(engine.count_money());
        assert_eq!(network.count_money(), 7500);
    }
}
