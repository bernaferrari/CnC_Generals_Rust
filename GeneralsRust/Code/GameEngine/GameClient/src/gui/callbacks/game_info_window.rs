//! GameInfoWindow.cpp callback port.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

#[cfg(feature = "network")]
use crate::gui::{Color, gadgets::ListBoxItemData};
use crate::gui::{
    GameWindow, WindowLayout, WindowMessage, WindowMsgData, WindowMsgHandled,
    write_input_focus_response,
};
#[cfg(feature = "network")]
use crate::map_util::get_map_cache_manager;
#[cfg(feature = "network")]
use game_engine::common::ini::ini_multiplayer::with_multiplayer_settings;
use game_engine::common::name_key_generator::NameKeyGenerator;
#[cfg(feature = "network")]
use game_engine::common::rts::player_template::get_player_template_store;
#[cfg(feature = "network")]
use game_network::{GameInfo, MAX_SLOTS, PLAYERTEMPLATE_OBSERVER, SlotState};

#[derive(Default)]
pub(crate) struct GameInfoWindowState {
    parent_id: i32,
    static_text_game_name_id: i32,
    static_text_map_name_id: i32,
    list_box_players_id: i32,
    win_crates_id: i32,
    win_super_weapons_id: i32,
    win_free_for_all_id: i32,
    layout: Option<Rc<RefCell<WindowLayout>>>,
    parent: Option<Rc<RefCell<GameWindow>>>,
    static_text_game_name: Option<Rc<RefCell<GameWindow>>>,
    static_text_map_name: Option<Rc<RefCell<GameWindow>>>,
    list_box_players: Option<Rc<RefCell<GameWindow>>>,
}

// THREAD: main thread only — the state owns `Rc` window handles (already
// `!Send`); the cell replaces the lock-wrapped `Arc` around it.
#[cfg(test)]
thread_local! {
    static TEST_GAME_INFO_STATE: RefCell<GameInfoWindowState> =
        RefCell::new(GameInfoWindowState::default());
}

fn with_game_info_state_on_owner<R>(
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
    f: impl FnOnce(&mut GameInfoWindowState) -> R,
) -> R {
    let mut f = Some(f);
    if let Some(owner) = owner {
        return owner.with_game_info_window_state_mut(|state| f.take().expect("game info")(state));
    }
    #[cfg(test)]
    {
        return TEST_GAME_INFO_STATE.with(|slot| f.take().expect("game info")(&mut slot.borrow_mut()));
    }
    #[cfg(not(test))]
    {
        f.take().expect("game info")(&mut GameInfoWindowState::default())
    }
}

fn name_to_id(name: &str) -> i32 {
    NameKeyGenerator::name_to_key(name) as i32
}

#[cfg(feature = "network")]
fn color_from_rgb(rgb: u32) -> Color {
    Color::new(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
        255,
    )
}

#[cfg(feature = "network")]
fn map_display_name(map_name: &str) -> String {
    if map_name.is_empty() {
        return String::new();
    }
    let cache = get_map_cache_manager();
    let mut cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    cache_guard.update_cache();

    let lookup = map_name.to_lowercase();
    if let Some(meta) = cache_guard.find_map(&lookup) {
        let display = meta.display_name.as_str().to_string();
        if !display.is_empty() {
            return display;
        }
    }

    let leaf = map_name.rsplit(['\\', '/']).next().unwrap_or(map_name);
    leaf.to_string()
}

pub fn create_lan_game_info_window(
    size_and_pos_window: &GameWindow,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let needs_layout = { with_game_info_state_on_owner(effects.window_manager_owner, |state| state.layout.is_none()) };

    if needs_layout {
        if let Some(layout) = (|manager: &mut crate::gui::window_manager::WindowManager| {
            manager
                .create_layout_with_windows("Menus/GameInfoWindow.wnd", effects)
                .ok()
                .map(|(layout, _)| layout)
        })(receiving_manager)
        {
            layout.borrow().run_init(None);
            layout.borrow_mut().bring_forward(receiving_manager);
            layout.borrow_mut().hide(receiving_manager, true);
            with_game_info_state_on_owner(effects.window_manager_owner, |state| state.layout = Some(layout));
        }
    }

    let parent = with_game_info_state_on_owner(effects.window_manager_owner, |state| {
        if state.parent.is_none() {
            (|manager: &mut crate::gui::window_manager::WindowManager| {
                state.parent = manager.get_window_by_id(state.parent_id);
            })(receiving_manager);
        }
        state.parent.clone()
    });

    let Some(parent) = parent.as_ref() else {
        return;
    };
    let (x, y) = size_and_pos_window.get_screen_position();
    let (width, height) = size_and_pos_window.get_size();
    let mut parent_guard = parent.borrow_mut();
    let _ = parent_guard.set_position(x, y);
    let _ = parent_guard.set_size(width, height, effects);
}

pub fn destroy_game_info_window(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    with_game_info_state_on_owner(effects.window_manager_owner, |state| {
        if let Some(layout) = state.layout.take() {
            (|manager: &mut crate::gui::window_manager::WindowManager| {
                manager.destroy_layout(&layout, effects)
            })(receiving_manager);
        }
        state.parent = None;
        state.static_text_game_name = None;
        state.static_text_map_name = None;
        state.list_box_players = None;
    });
}

#[cfg(feature = "network")]
pub fn refresh_game_info_window(
    game_info: &GameInfo,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
owner: Option<&crate::gui::window_manager::WindowManagerOwner>,) {
    with_game_info_state_on_owner(owner, |state| {
        if state.layout.is_none() || state.parent.is_none() {
            return;
        }

        if let Some(parent) = state.parent.as_ref() {
            let mut parent_guard = parent.borrow_mut();
            let _ = parent_guard.hide(false, receiving_manager);
            let _ = parent_guard.bring_to_front();
        }

        if let Some(static_text) = state.static_text_game_name.as_ref() {
            if let Some(host_slot) = game_info.get_slot(0) {
                let text = host_slot.get_name();
                if let Some(widget) = static_text.borrow_mut().static_text_mut() {
                    widget.set_text(text.to_string());
                }
            }
        }

        if let Some(static_text) = state.static_text_map_name.as_ref() {
            let map_name = map_display_name(game_info.get_map());
            if let Some(widget) = static_text.borrow_mut().static_text_mut() {
                widget.set_text(map_name);
            }
        }

        let Some(listbox_window) = state.list_box_players.as_ref() else {
            return;
        };
        let mut listbox_guard = listbox_window.borrow_mut();
        let Some(listbox) = listbox_guard.list_box_mut() else {
            return;
        };
        listbox.clear();

        for slot_index in 0..MAX_SLOTS {
            let Some(slot) = game_info.get_slot(slot_index) else {
                continue;
            };
            if !slot.is_occupied() {
                continue;
            }
            let text = match slot.get_state() {
                SlotState::Player => slot.get_name().to_string(),
                SlotState::EasyAI => receiving_manager.fetch_game_text("GUI:EasyAI"),
                SlotState::MedAI => receiving_manager.fetch_game_text("GUI:MediumAI"),
                SlotState::BrutalAI => receiving_manager.fetch_game_text("GUI:HardAI"),
                _ => slot.get_name().to_string(),
            };

            let mut text_color = None;
            if let Some(rgb) =
                with_multiplayer_settings(|settings| settings.get_color_value(slot.get_color()))
            {
                text_color = Some(color_from_rgb(rgb));
            }

            let row = if let Some(color) = text_color {
                listbox.add_item_with_color(&text, color)
            } else {
                listbox.add_item(&text);
                listbox.items().len().saturating_sub(1)
            };

            let player_template = slot.get_player_template();
            if player_template == PLAYERTEMPLATE_OBSERVER {
                let _ = listbox.set_item_column_data(
                    row,
                    0,
                    ListBoxItemData::Image {
                        name: "GameinfoOBSRVR".to_string(),
                        width: 22,
                        height: 25,
                        text: None,
                    },
                );
            } else if player_template < 0 {
                let _ = listbox.set_item_column_data(
                    row,
                    0,
                    ListBoxItemData::Image {
                        name: "GameinfoRANDOM".to_string(),
                        width: 22,
                        height: 25,
                        text: None,
                    },
                );
            } else if let Some(template) =
                get_player_template_store().get_nth_player_template(player_template as usize)
            {
                let icon = template.get_side_icon_image();
                if !icon.is_empty() {
                    let _ = listbox.set_item_column_data(
                        row,
                        0,
                        ListBoxItemData::Image {
                            name: icon.to_string(),
                            width: 22,
                            height: 25,
                            text: None,
                        },
                    );
                }
            }
        }
    });
}

pub fn hide_game_info_window(
    hide: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
owner: Option<&crate::gui::window_manager::WindowManagerOwner>,) {
    with_game_info_state_on_owner(owner, |state| {
        if let Some(parent) = state.parent.as_ref() {
            let _ = parent.borrow_mut().hide(hide, receiving_manager);
        }
    });
}

pub fn game_info_window_init(
    layout: &WindowLayout,
    _user_data: Option<&mut dyn std::any::Any>,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
owner: Option<&crate::gui::window_manager::WindowManagerOwner>,) {
    with_game_info_state_on_owner(owner, |state| {
        state.parent_id = name_to_id("GameInfoWindow.wnd:ParentGameInfo");
        state.static_text_game_name_id = name_to_id("GameInfoWindow.wnd:StaticTextGameName");
        state.static_text_map_name_id = name_to_id("GameInfoWindow.wnd:StaticTextMapName");
        state.list_box_players_id = name_to_id("GameInfoWindow.wnd:ListBoxPlayers");
        state.win_crates_id = name_to_id("GameInfoWindow.wnd:WinCrates");
        state.win_super_weapons_id = name_to_id("GameInfoWindow.wnd:WinSuperWeapons");
        state.win_free_for_all_id = name_to_id("GameInfoWindow.wnd:WinFreeForAll");

        (|manager: &mut crate::gui::window_manager::WindowManager| {
            state.parent = manager.get_window_by_id(state.parent_id);
            state.static_text_game_name = manager.get_window_by_id(state.static_text_game_name_id);
            state.static_text_map_name = manager.get_window_by_id(state.static_text_map_name_id);
            state.list_box_players = manager.get_window_by_id(state.list_box_players_id);
        })(receiving_manager);

        if let Some(static_text) = state.static_text_game_name.as_ref() {
            if let Some(widget) = static_text.borrow_mut().static_text_mut() {
                widget.set_text(String::new());
            }
        }
        if let Some(static_text) = state.static_text_map_name.as_ref() {
            if let Some(widget) = static_text.borrow_mut().static_text_mut() {
                widget.set_text(String::new());
            }
        }
        if let Some(listbox) = state.list_box_players.as_ref() {
            if let Some(widget) = listbox.borrow_mut().list_box_mut() {
                widget.clear();
            }
        }

        let _ = layout;
    });
}

pub fn game_info_window_system(
    _window: &GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
) -> WindowMsgHandled {
    match msg {
        WindowMessage::InputFocus => write_input_focus_response(data1, data2, true),
        WindowMessage::Destroy => WindowMsgHandled::Handled,
        WindowMessage::Create => WindowMsgHandled::Handled,
        _ => WindowMsgHandled::Ignored,
    }
}
