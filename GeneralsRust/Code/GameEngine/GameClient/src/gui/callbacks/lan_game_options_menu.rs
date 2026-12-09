//! LanGameOptionsMenu.cpp callback port.
//!
//! Menu state and lobby are owned by the receiving window manager.

use crate::display::image::get_mapped_image_collection;
use crate::game_text::GameText;
use crate::gui::game_window::Image as WindowImage;
use crate::gui::skirmish_setup::{
    PLAYERTEMPLATE_OBSERVER, PLAYERTEMPLATE_RANDOM, SkirmishLobby, SlotState,
};
use crate::gui::{
    GLM_RIGHT_CLICKED, GameWindow, WindowLayout, WindowMessage, WindowMsgData, WindowMsgHandled,
    WindowStatus, get_lan_setup, show_shell_map_if_available,
};
use crate::map_util::{find_draw_positions, get_map_cache_manager, get_map_preview_image};
use game_engine::common::ini::ini_map_cache::MapMetaData;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_network::matchmaking::slots::PlayerColor;
use gamelogic::helpers::TheGameLogic;
use generals_game_domain::primitives::GAME_LAN;
use std::cell::RefCell;
use std::rc::Rc;

// Import global state helpers from mod.rs - matches C++ static globals
use super::{
    lan_button_pushed, lan_is_initing, lan_is_shutting_down, lan_slot_updates_enabled,
    set_lan_button_pushed, set_lan_is_initing, set_lan_is_shutting_down,
    set_lan_slot_updates_enabled,
};

const KEY_ESC: usize = 0x1B;
const KEY_STATE_UP: usize = 0x0001;
const MAX_SLOTS: usize = 8;

/// Window state stored on the receiving WindowManagerOwner (single-threaded GUI).
#[derive(Default)]
pub(crate) struct LanGameOptionsState {
    /// The owning UI tree's `TheLANGameInfo` lobby, bound at owner construction.
    setup: Option<std::sync::Arc<std::sync::Mutex<crate::gui::lan_setup::LanSetup>>>,
    parent_id: i32,
    button_start_id: i32,
    button_back_id: i32,
    button_select_map_id: i32,
    button_emote_id: i32,
    button_accept_ids: [i32; MAX_SLOTS],
    text_entry_chat_id: i32,
    text_entry_map_display_id: i32,
    listbox_chat_id: i32,
    map_window_id: i32,
    checkbox_limit_superweapons_id: i32,
    combo_box_starting_cash_id: i32,
    start_position_ids: [i32; MAX_SLOTS],
    combo_box_player_ids: [i32; MAX_SLOTS],
    combo_box_color_ids: [i32; MAX_SLOTS],
    combo_box_team_ids: [i32; MAX_SLOTS],
    combo_box_template_ids: [i32; MAX_SLOTS],
    parent: Option<Rc<RefCell<GameWindow>>>,
    map_window: Option<Rc<RefCell<GameWindow>>>,
    text_entry_map_display: Option<Rc<RefCell<GameWindow>>>,
    listbox_chat: Option<Rc<RefCell<GameWindow>>>,
    selected_map: Option<String>,
}

impl LanGameOptionsState {
    /// Menu statics bound to their owner's LAN lobby.
    pub(crate) fn for_setup(
        setup: std::sync::Arc<std::sync::Mutex<crate::gui::lan_setup::LanSetup>>,
    ) -> Self {
        Self {
            setup: Some(setup),
            ..Self::default()
        }
    }

    pub(crate) fn setup_handle(&self) -> std::sync::Arc<std::sync::Mutex<crate::gui::lan_setup::LanSetup>> {
        std::sync::Arc::clone(
            self.setup
                .as_ref()
                .expect("LAN options state is bound to its owner's lobby"),
        )
    }
}

fn with_state_on_owner<R>(
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
    f: impl FnOnce(&mut LanGameOptionsState) -> R,
) -> R {
    let mut f = Some(f);
    if let Some(owner) = owner {
        return owner.with_lan_game_options_mut(|state| f.take().expect("lan")(&mut state.borrow_mut()));
    }
    panic!("LAN options menu requires a WindowManagerOwner or live GameClient");
}

fn with_state<R>(f: impl FnOnce(&mut LanGameOptionsState) -> R, owner: Option<&crate::gui::window_manager::WindowManagerOwner>) -> R {
    with_state_on_owner(owner, f)
}

fn with_state_ref<R>(f: impl FnOnce(&LanGameOptionsState) -> R, owner: Option<&crate::gui::window_manager::WindowManagerOwner>) -> R {
    with_state(|state| f(state), owner)
}

fn with_lan_map_select_layout_on_owner<R>(
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
    f: impl FnOnce(&mut Option<Rc<RefCell<WindowLayout>>>) -> R,
) -> R {
    let mut f = Some(f);
    if let Some(owner) = owner {
        return owner.with_lan_map_select_layout_mut(|layout| f.take().expect("lan layout")(layout));
    }
    f.take().expect("lan layout")(&mut None)
}

fn with_lan_map_select_layout<R>(f: impl FnOnce(&mut Option<Rc<RefCell<WindowLayout>>>) -> R, owner: Option<&crate::gui::window_manager::WindowManagerOwner>) -> R {
    with_lan_map_select_layout_on_owner(owner, f)
}

fn name_to_id(name: &str) -> i32 {
    NameKeyGenerator::name_to_key(name) as i32
}

fn set_window_image(win: &Option<Rc<RefCell<GameWindow>>>, image_name: &str) {
    let Some(win) = win else {
        return;
    };
    if image_name.is_empty() {
        return;
    }

    let (width, height) = if let Some(collection) = get_mapped_image_collection().try_read() {
        if let Some(found) = collection.find_image_by_name(image_name) {
            let size = found.get_image_size();
            (size.x, size.y)
        } else {
            (0, 0)
        }
    } else {
        (0, 0)
    };
    let image = WindowImage {
        name: image_name.to_string(),
        width,
        height,
    };

    let mut win_guard = win.borrow_mut();
    if win_guard.set_enabled_image(0, image).is_ok() {
        win_guard.set_status(WindowStatus::IMAGE);
    }
}

fn map_start_waypoint_name(index: usize) -> String {
    format!("Player_{}_Start", index + 1)
}

fn format_game_text_number(key: &str, value: i32) -> String {
    let template = GameText::fetch(key);
    if template.contains("%d") {
        template.replace("%d", &value.to_string())
    } else {
        format!("{} {}", template, value)
    }
}

fn position_start_buttons(
    state: &mut LanGameOptionsState,
    meta: Option<&MapMetaData>,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    let Some(map_window) = state.map_window.as_ref() else {
        return;
    };
    let map_guard = map_window.borrow();
    let (map_x, map_y) = map_guard.get_screen_position();
    let (map_w, map_h) = map_guard.get_size();

    let extent = meta.map(|meta| meta.extent).unwrap_or_default();
    let (ul, lr) = find_draw_positions(map_x, map_y, map_w, map_h, extent);
    let extent_width = (extent.hi.x - extent.lo.x).max(1.0);
    let extent_height = (extent.hi.y - extent.lo.y).max(1.0);

    for i in 0..MAX_SLOTS {
        let Some(button) = (|manager: &mut crate::gui::window_manager::WindowManager| {
            manager.get_window_by_id(state.start_position_ids[i])
        })(receiving_manager) else {
            continue;
        };
        let mut button_guard = button.borrow_mut();
        let waypoint = meta.and_then(|meta| meta.get_waypoint(&map_start_waypoint_name(i)));
        if let Some(coord) = waypoint {
            let ratio_x = (coord.x - extent.lo.x) / extent_width;
            let ratio_y = (extent.hi.y - coord.y) / extent_height;
            let draw_x = ul.x as f32 + (lr.x - ul.x) as f32 * ratio_x;
            let draw_y = ul.y as f32 + (lr.y - ul.y) as f32 * ratio_y;
            let (btn_w, btn_h) = button_guard.get_size();
            let new_x = draw_x.round() as i32 - btn_w / 2 - map_x;
            let new_y = draw_y.round() as i32 - btn_h / 2 - map_y;
            let _ = button_guard.set_position(new_x, new_y);
            let _ = button_guard.hide(false, receiving_manager);
            let _ = button_guard.enable(true);
        } else {
            let _ = button_guard.hide(true, receiving_manager);
            let _ = button_guard.enable(false);
        }
    }
}

fn update_map_start_spots(
    state: &mut LanGameOptionsState,
    meta: Option<&MapMetaData>,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    for button_id in state.start_position_ids {
        if let Some(button) = (|manager: &mut crate::gui::window_manager::WindowManager| {
            manager.get_window_by_id(button_id)
        })(receiving_manager)
        {
            let mut guard = button.borrow_mut();
            let _ = guard.set_text("");
            guard.set_tooltip(&GameText::fetch("TOOLTIP:StartPosition"));
        }
    }

    let Some(meta) = meta else {
        return;
    };
    let max_players = meta.num_players.max(0);
    let setup_handle = state.setup_handle();

    let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.game_info();
    for i in 0..MAX_SLOTS {
        let Some(slot) = info.get_slot(i) else {
            continue;
        };
        let pos = slot.get_start_pos();
        if pos >= 0 && pos < max_players && slot.get_player_template() > PLAYERTEMPLATE_OBSERVER {
            let button_id = state.start_position_ids[pos as usize];
            if let Some(button) = (|manager: &mut crate::gui::window_manager::WindowManager| {
                manager.get_window_by_id(button_id)
            })(receiving_manager)
            {
                let mut guard = button.borrow_mut();
                let number_key = format!("NUMBER:{}", i + 1);
                let label = GameText::fetch(&number_key);
                let _ = guard.set_text(&label);
                let tooltip = format_game_text_number("TOOLTIP:StartPositionN", (i + 1) as i32);
                guard.set_tooltip(&tooltip);
            }
        }
    }
}

fn map_display_name(map_name: &str, meta: Option<&MapMetaData>) -> String {
    if let Some(meta) = meta {
        if !meta.display_name.is_empty() {
            return meta.display_name.as_str().to_string();
        }
    }
    map_name
        .rsplit('/')
        .next()
        .unwrap_or(map_name)
        .trim_end_matches(".map")
        .to_string()
}

fn update_map_preview(
    state: &mut LanGameOptionsState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    let Some(map_name) = state.selected_map.clone() else {
        return;
    };
    let preview_name = get_map_preview_image(&map_name).unwrap_or_default();
    set_window_image(&state.map_window, &preview_name);
    let cache = get_map_cache_manager();
    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let meta = cache_guard.find_map(&map_name);
    position_start_buttons(state, meta.as_ref(), receiving_manager);
    update_map_start_spots(state, meta.as_ref(), receiving_manager);
    if let Some(text_entry) = state.text_entry_map_display.as_ref() {
        if let Some(widget) = text_entry.borrow_mut().static_text_mut() {
            let label = map_display_name(&map_name, meta.as_ref());
            widget.set_text(label);
        }
    }
}

fn sync_map_metadata(state: &LanGameOptionsState, map_name: &str) {
    let cache = get_map_cache_manager();
    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let setup_handle = state.setup_handle();

    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.game_info_mut();
    if let Some(meta) = cache_guard.find_map(map_name) {
        info.set_map_crc(meta.crc);
        info.set_map_size(meta.filesize);
        info.set_map_contents_mask(compute_map_contents_mask(map_name));
        info.adjust_slots_for_map(meta.num_players);
    } else {
        info.set_map_crc(0);
        info.set_map_size(0);
        info.set_map_contents_mask(0);
    }
}

/// C++ GameInfo.cpp:489-587: compute companion-file contents mask so peers
/// transfer map.ini / map.str / solo.ini / assetusage.txt / readme.txt / preview.
fn compute_map_contents_mask(map_name: &str) -> i32 {
    let map_path = std::path::Path::new(map_name);
    let Some(dir) = map_path.parent() else {
        return 0;
    };
    let stem = map_path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let mut mask = 0i32;
    if !stem.is_empty() && dir.join(format!("{stem}.tga")).is_file() {
        mask |= 1 << 0; // preview TGA
    }
    if dir.join("map.ini").is_file() {
        mask |= 1 << 1;
    }
    if dir.join("map.str").is_file() {
        mask |= 1 << 2;
    }
    if dir.join("solo.ini").is_file() {
        mask |= 1 << 3;
    }
    if dir.join("assetusage.txt").is_file() {
        mask |= 1 << 4;
    }
    if dir.join("readme.txt").is_file() {
        mask |= 1 << 5;
    }
    mask
}

fn sync_map_to_game_info(state: &LanGameOptionsState) {
    if let Some(map) = state.selected_map.as_ref() {
        {
            let setup_handle = state.setup_handle();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            let info = setup.game_info_mut();
            info.set_map(map.clone());
            info.reset_start_spots();
        }
        sync_map_metadata(state, map);
    }
}

pub(crate) fn show_lan_game_options_underlying_gui_elements(
    show: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    const LAYOUT: &str = "LanGameOptionsMenu.wnd:";
    let gadgets = [
        "MapWindow",
        "TextEntryMapDisplay",
        "ButtonSelectMap",
        "ButtonStart",
        "ButtonEmote",
        "TextEntryChat",
        "ListboxChatWindowLanGame",
        "CheckboxLimitSuperweapons",
        "ComboBoxStartingCash",
    ];

    (|manager: &mut crate::gui::window_manager::WindowManager| {
        for name in gadgets {
            let id = name_to_id(&format!("{LAYOUT}{name}"));
            if let Some(win) = manager.get_window_by_id(id) {
                let mut guard = win.borrow_mut();
                let _ = guard.hide(!show, manager);
                let _ = guard.enable(show);
            }
        }

        for i in 0..MAX_SLOTS {
            for base in [
                "ButtonAccept",
                "ButtonMapStartPosition",
                "ComboBoxPlayer",
                "ComboBoxColor",
                "ComboBoxTeam",
                "ComboBoxPlayerTemplate",
            ] {
                let id = name_to_id(&format!("{LAYOUT}{base}{i}"));
                if let Some(win) = manager.get_window_by_id(id) {
                    let mut guard = win.borrow_mut();
                    let _ = guard.hide(!show, manager);
                    let _ = guard.enable(show);
                }
            }
        }

        if let Some(win) = manager.get_window_by_id(name_to_id("LanGameOptionsMenu.wnd:ButtonBack"))
        {
            let _ = win.borrow_mut().enable(show);
        }
    })(receiving_manager);
}

pub(crate) fn destroy_lan_map_select_overlay(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    with_lan_map_select_layout_on_owner(effects.window_manager_owner, |layout| {
        let Some(layout) = layout.take() else {
            return;
        };
        (|manager: &mut crate::gui::window_manager::WindowManager| {
            manager.destroy_layout(&layout, effects)
        })(receiving_manager);
    });
}

pub(crate) fn refresh_lan_game_options_from_setup(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    owner: &crate::gui::window_manager::WindowManagerOwner,
) {
    with_state_on_owner(Some(owner), |state| {
        let selected_map = {
            let setup_handle = state.setup_handle();

            let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            setup.selected_map().to_string()
        };

        if !selected_map.is_empty() {
            state.selected_map = Some(selected_map);
        }
        update_map_preview(state, receiving_manager);
        sync_map_to_game_info(state);
        lan_update_slot_list(state, receiving_manager, owner);
    });
}

fn ensure_default_slots(state: &LanGameOptionsState) {
    let setup_handle = state.setup_handle();

    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.game_info_mut();
    info.set_in_game();
    // C++ LanGameOptionsMenu.cpp:700-730: preserve network-synchronized slots
    // when joining an existing host's game; only populate default host slot 0
    // for a freshly created local game.
    let any_occupied = (0..MAX_SLOTS).any(|idx| {
        info.get_slot(idx)
            .map(|slot| slot.is_occupied())
            .unwrap_or(false)
    });
    if !any_occupied {
        let local_ip = info.get_local_ip();
        if let Some(slot) = info.get_slot_mut(0) {
            slot.set_state(SlotState::Player, GameText::fetch("GUI:Player"), local_ip);
            slot.set_color(0);
            slot.set_accept();
        }
        for index in 1..MAX_SLOTS {
            if let Some(slot) = info.get_slot_mut(index) {
                slot.set_state(SlotState::Open, String::new(), 0);
            }
        }
    }
}

fn combo_selected_id(
    window_id: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> Option<u32> {
    (|manager: &mut crate::gui::window_manager::WindowManager| manager.get_window_by_id(window_id))(
        receiving_manager,
    )
    .and_then(|window| {
        let guard = window.borrow();
        guard.widget().and_then(|widget| match widget {
            crate::gui::WindowWidget::ComboBox(combo) => combo.selected_id(),
            _ => None,
        })
    })
}

fn checkbox_is_checked(
    window_id: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> Option<bool> {
    (|manager: &mut crate::gui::window_manager::WindowManager| manager.get_window_by_id(window_id))(
        receiving_manager,
    )
    .and_then(|window| {
        let guard = window.borrow();
        guard.widget().and_then(|widget| match widget {
            crate::gui::WindowWidget::CheckBox(check) => Some(check.is_checked()),
            _ => None,
        })
    })
}

fn populate_player_combo(
    window_id: i32,
    is_local: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    (|manager: &mut crate::gui::window_manager::WindowManager| manager.get_window_by_id(window_id))(receiving_manager).map(|window| {
        let mut guard = window.borrow_mut();
        let Some(combo) = guard.combo_box_mut() else {
            return;
        };
        combo.clear();
        if is_local {
            combo.add_item(crate::gui::gadgets::ComboBoxItem::new(
                SlotState::Player as u32,
                GameText::fetch("GUI:Player"),
            ));
        } else {
            for state in [
                SlotState::Open,
                SlotState::Closed,
                SlotState::EasyAI,
                SlotState::MedAI,
                SlotState::BrutalAI,
            ] {
                let label = match state {
                    SlotState::Open => GameText::fetch("GUI:Open"),
                    SlotState::Closed => GameText::fetch("GUI:Closed"),
                    SlotState::EasyAI => GameText::fetch("GUI:EasyAI"),
                    SlotState::MedAI => GameText::fetch("GUI:MediumAI"),
                    SlotState::BrutalAI => GameText::fetch("GUI:HardAI"),
                    _ => String::new(),
                };
                combo.add_item(crate::gui::gadgets::ComboBoxItem::new(state as u32, label));
            }
        }
    });
}

fn populate_color_combo(
    window_id: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    (|manager: &mut crate::gui::window_manager::WindowManager| manager.get_window_by_id(window_id))(receiving_manager).map(|window| {
        let mut guard = window.borrow_mut();
        let Some(combo) = guard.combo_box_mut() else {
            return;
        };
        combo.clear();
        combo.add_item(crate::gui::gadgets::ComboBoxItem::new(
            u32::MAX,
            GameText::fetch("GUI:Random"),
        ));
        for color in PlayerColor::all() {
            let label = GameText::fetch(&format!("GUI:{}", color.name()));
            let display = if label.starts_with("GUI:") {
                color.name().to_string()
            } else {
                label
            };
            combo.add_item(crate::gui::gadgets::ComboBoxItem::new(
                *color as u32,
                display,
            ));
        }
    });
}

fn populate_template_combo(
    window_id: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    (|manager: &mut crate::gui::window_manager::WindowManager| manager.get_window_by_id(window_id))(receiving_manager).map(|window| {
        let mut guard = window.borrow_mut();
        let Some(combo) = guard.combo_box_mut() else {
            return;
        };
        combo.clear();
        combo.add_item(crate::gui::gadgets::ComboBoxItem::new(
            PLAYERTEMPLATE_RANDOM as u32,
            GameText::fetch("GUI:Random"),
        ));
        // C++ GUIUtil.cpp:214-270: one playable template per unique side,
        // skip empty starting building, and append Observer LAST.
        let store = game_engine::common::rts::player_template::get_player_template_store();
        let mut seen_sides = std::collections::HashSet::new();
        for index in 0..store.len() {
            if let Some(template) = store.get_nth_player_template(index) {
                if !template.playable || template.starting_building.trim().is_empty() {
                    continue;
                }
                let side_key = template.side.to_ascii_lowercase();
                if !side_key.is_empty() && !seen_sides.insert(side_key) {
                    continue;
                }
                combo.add_item(crate::gui::gadgets::ComboBoxItem::new(
                    index as u32,
                    template.get_display_name().to_string(),
                ));
            }
        }
        combo.add_item(crate::gui::gadgets::ComboBoxItem::new(
            PLAYERTEMPLATE_OBSERVER as u32,
            GameText::fetch("GUI:Observer"),
        ));
    });
}

fn populate_team_combo(
    window_id: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    (|manager: &mut crate::gui::window_manager::WindowManager| manager.get_window_by_id(window_id))(receiving_manager).map(|window| {
        let mut guard = window.borrow_mut();
        let Some(combo) = guard.combo_box_mut() else {
            return;
        };
        combo.clear();
        combo.add_item(crate::gui::gadgets::ComboBoxItem::new(
            0,
            "None".to_string(),
        ));
        let base_label = GameText::fetch("GUI:Team");
        for i in 1..=MAX_SLOTS {
            let label = if base_label.starts_with("GUI:") {
                format!("Team {}", i)
            } else {
                format!("{} {}", base_label, i)
            };
            combo.add_item(crate::gui::gadgets::ComboBoxItem::new(i as u32, label));
        }
    });
}

fn populate_slot_controls(
    state: &mut LanGameOptionsState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    let local_slot = {
        let setup_handle = state.setup_handle();
        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        let slot = setup.game_info().get_local_slot_num();
        if slot >= 0 { slot as usize } else { 0 }
    };
    for i in 0..MAX_SLOTS {
        populate_player_combo(
            state.combo_box_player_ids[i],
            i == local_slot,
            receiving_manager,
        );
        populate_color_combo(state.combo_box_color_ids[i], receiving_manager);
        populate_template_combo(state.combo_box_template_ids[i], receiving_manager);
        populate_team_combo(state.combo_box_team_ids[i], receiving_manager);
        update_slot_selection(state, i, receiving_manager);
    }
}

fn update_slot_selection(
    state: &mut LanGameOptionsState,
    index: usize,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    let setup_handle = state.setup_handle();

    let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let Some(slot) = setup.game_info().get_slot(index) else {
        return;
    };
    let player_id = slot.get_state() as u32;
    let color_id = if slot.get_color() < 0 {
        u32::MAX
    } else {
        slot.get_color() as u32
    };
    let template_id = slot.get_player_template();
    let template_id = if template_id < 0 {
        template_id as u32
    } else {
        template_id as u32
    };
    let team_id = if slot.get_team_number() < 0 {
        0
    } else {
        (slot.get_team_number() + 1) as u32
    };

    for (id, value) in [
        (state.combo_box_player_ids[index], player_id),
        (state.combo_box_color_ids[index], color_id),
        (state.combo_box_template_ids[index], template_id),
        (state.combo_box_team_ids[index], team_id),
    ] {
        (|manager: &mut crate::gui::window_manager::WindowManager| manager.get_window_by_id(id))(
            receiving_manager,
        )
        .map(|window| {
            let mut guard = window.borrow_mut();
            if let Some(combo) = guard.combo_box_mut() {
                let _ = combo.select_item(value);
            }
        });
    }

    let is_observer = slot.get_player_template() == PLAYERTEMPLATE_OBSERVER;
    let enable = slot.get_state() != SlotState::Closed && !is_observer;
    for id in [
        state.combo_box_color_ids[index],
        state.combo_box_team_ids[index],
    ] {
        if let Some(window) = (|manager: &mut crate::gui::window_manager::WindowManager| {
            manager.get_window_by_id(id)
        })(receiving_manager)
        {
            let _ = window.borrow_mut().enable(enable);
        }
    }

    if let Some(window) = (|manager: &mut crate::gui::window_manager::WindowManager| {
        manager.get_window_by_id(state.button_accept_ids[index])
    })(receiving_manager)
    {
        let mut guard = window.borrow_mut();
        let label = if slot.is_accepted() {
            GameText::fetch("GUI:Cancel")
        } else {
            GameText::fetch("GUI:Accept")
        };
        let _ = guard.set_text(&label);
    }
}

fn populate_global_controls(
    state: &LanGameOptionsState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Some(window) = (|manager: &mut crate::gui::window_manager::WindowManager| {
        manager.get_window_by_id(name_to_id("LanGameOptionsMenu.wnd:ComboBoxStartingCash"))
    })(receiving_manager)
    {
        let mut guard = window.borrow_mut();
        if let Some(combo) = guard.combo_box_mut() {
            combo.clear();
            // C++ GUIUtil.cpp:310-338: populate from MultiplayerSettings INI list.
            let amounts: Vec<u32> =
                game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(|settings| {
                    settings
                        .starting_money_choices
                        .iter()
                        .map(|choice| choice.money.count_money())
                        .collect()
                });
            let choices = if amounts.is_empty() {
                vec![5000u32, 10000, 20000, 50000]
            } else {
                amounts
            };
            for amount in choices {
                combo.add_item(crate::gui::gadgets::ComboBoxItem::new(
                    amount,
                    format!("${}", amount),
                ));
            }
            let setup_handle = state.setup_handle();

            let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            let selected = setup.game_info().get_starting_cash();
            let _ = combo.select_item(selected);
        }
    }

    if let Some(window) = (|manager: &mut crate::gui::window_manager::WindowManager| {
        manager.get_window_by_id(name_to_id(
            "LanGameOptionsMenu.wnd:CheckboxLimitSuperweapons",
        ))
    })(receiving_manager)
    {
        let mut guard = window.borrow_mut();
        let setup_handle = state.setup_handle();

        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        let enabled = setup.game_info().get_superweapon_restriction() != 0;
        let _ = guard.gadget_check_box_set_checked(enabled, effects);
    }
}

/// Update slot list - matches C++ lanUpdateSlotList with guard checks
fn lan_update_slot_list(
    state: &mut LanGameOptionsState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    owner: &crate::gui::window_manager::WindowManagerOwner,
) {
    // Guard checks matching C++: if(!AreSlotListUpdatesEnabled() || s_isIniting) return;
    if !lan_slot_updates_enabled(owner) || lan_is_initing(owner) {
        return;
    }

    for i in 0..MAX_SLOTS {
        update_slot_selection(state, i, receiving_manager);
    }
    let map_name = {
        let setup_handle = state.setup_handle();

        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.game_info().get_map().to_string()
    };
    let cache = get_map_cache_manager();
    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let meta = cache_guard.find_map(&map_name);
    update_map_start_spots(state, meta.as_ref(), receiving_manager);
}

fn choose_default_map(state: &mut LanGameOptionsState) {
    if state.selected_map.is_some() {
        return;
    }
    let cache = get_map_cache_manager();
    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let mut candidates: Vec<_> = cache_guard
        .iter_maps()
        .into_iter()
        .filter(|(_, meta)| meta.is_multiplayer)
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    if let Some((name, _)) = candidates.first() {
        state.selected_map = Some(name.clone());
        let setup_handle = state.setup_handle();

        let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.set_selected_map(name.clone());
    }
}

fn next_selectable_player(info: &SkirmishLobby, start: usize) -> Option<usize> {
    if !info.am_i_host() {
        return None;
    }
    for index in start..MAX_SLOTS {
        if let Some(slot) = info.get_slot(index) {
            if slot.get_start_pos() == -1
                && (index as i32 == info.get_local_slot_num()
                    || (slot.is_ai() && slot.get_player_template() != PLAYERTEMPLATE_OBSERVER))
            {
                return Some(index);
            }
        }
    }
    None
}

fn set_start_position(info: &mut SkirmishLobby, index: usize, position: i32) {
    let Some(current_pos) = info.get_slot(index).map(|slot| slot.get_start_pos()) else {
        return;
    };
    if position == current_pos {
        return;
    }
    if position >= 0 && info.is_start_position_taken(position, index as i32) {
        return;
    }
    if let Some(slot) = info.get_slot_mut(index) {
        slot.set_start_pos(if position < 0 { -1 } else { position });
    }
}

fn handle_start_position_click(state: &mut LanGameOptionsState, control_id: i32) -> bool {
    for (index, button_id) in state.start_position_ids.iter().enumerate() {
        if control_id == *button_id {
            let setup_handle = state.setup_handle();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            let info = setup.game_info_mut();
            let mut player_in_pos: Option<usize> = None;
            for slot_index in 0..MAX_SLOTS {
                if let Some(slot) = info.get_slot(slot_index) {
                    if slot.get_start_pos() == index as i32 {
                        player_in_pos = Some(slot_index);
                        break;
                    }
                }
            }
            if let Some(player_idx) = player_in_pos {
                let is_local = player_idx as i32 == info.get_local_slot_num();
                let can_move = is_local
                    || (info.am_i_host()
                        && info
                            .get_slot(player_idx)
                            .map(|slot| slot.is_ai())
                            .unwrap_or(false));
                if can_move {
                    let next_player = next_selectable_player(info, player_idx + 1);
                    set_start_position(info, player_idx, -1);
                    if let Some(next) = next_player {
                        set_start_position(info, next, index as i32);
                    }
                }
            } else {
                let mut next_player = next_selectable_player(info, 0);
                if next_player.is_none() {
                    let local = info.get_local_slot_num();
                    if local >= 0 {
                        next_player = Some(local as usize);
                    }
                }
                if let Some(next) = next_player {
                    set_start_position(info, next, index as i32);
                }
            }
            return true;
        }
    }
    false
}

fn handle_start_position_right_click(state: &mut LanGameOptionsState, control_id: i32) -> bool {
    for (index, button_id) in state.start_position_ids.iter().enumerate() {
        if control_id == *button_id {
            let setup_handle = state.setup_handle();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            let info = setup.game_info_mut();
            let mut player_in_pos: Option<usize> = None;
            for slot_index in 0..MAX_SLOTS {
                if let Some(slot) = info.get_slot(slot_index) {
                    if slot.get_start_pos() == index as i32 {
                        player_in_pos = Some(slot_index);
                        break;
                    }
                }
            }
            if let Some(player_idx) = player_in_pos {
                let is_local = player_idx as i32 == info.get_local_slot_num();
                let can_move = is_local
                    || (info.am_i_host()
                        && info
                            .get_slot(player_idx)
                            .map(|slot| slot.is_ai())
                            .unwrap_or(false));
                if can_move {
                    set_start_position(info, player_idx, -1);
                }
            }
            return true;
        }
    }
    false
}

fn handle_combo_selection(
    state: &mut LanGameOptionsState,
    control_id: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> bool {
    for index in 0..MAX_SLOTS {
        if control_id == state.combo_box_player_ids[index] {
            if index == 0 {
                return true;
            }
            if let Some(selected) = combo_selected_id(control_id, receiving_manager) {
                let setup_handle = state.setup_handle();

                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(slot) = setup.game_info_mut().get_slot_mut(index) {
                    let state_value = match selected {
                        x if x == SlotState::Open as u32 => SlotState::Open,
                        x if x == SlotState::Closed as u32 => SlotState::Closed,
                        x if x == SlotState::EasyAI as u32 => SlotState::EasyAI,
                        x if x == SlotState::MedAI as u32 => SlotState::MedAI,
                        x if x == SlotState::BrutalAI as u32 => SlotState::BrutalAI,
                        _ => SlotState::Open,
                    };
                    slot.set_state(state_value, String::new(), 0);
                    setup.game_info_mut().reset_accepted();
                }
                update_slot_selection(state, index, receiving_manager);
            }
            return true;
        }
        if control_id == state.combo_box_color_ids[index] {
            if let Some(selected) = combo_selected_id(control_id, receiving_manager) {
                let setup_handle = state.setup_handle();

                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                let color = if selected == u32::MAX {
                    -1
                } else {
                    selected as i32
                };
                let color_taken =
                    color >= 0 && setup.game_info().is_color_taken(color, index as i32);
                if let Some(slot) = setup.game_info_mut().get_slot_mut(index) {
                    if color_taken {
                        update_slot_selection(state, index, receiving_manager);
                    } else {
                        slot.set_color(color);
                        setup.game_info_mut().reset_accepted();
                    }
                }
            }
            return true;
        }
        if control_id == state.combo_box_template_ids[index] {
            if let Some(selected) = combo_selected_id(control_id, receiving_manager) {
                let setup_handle = state.setup_handle();

                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(slot) = setup.game_info_mut().get_slot_mut(index) {
                    let template = selected as i32;
                    if template != slot.get_player_template() {
                        slot.set_player_template(template);
                        if template == PLAYERTEMPLATE_OBSERVER {
                            slot.set_start_pos(-1);
                            slot.set_color(-1);
                            slot.set_team_number(-1);
                        }
                        setup.game_info_mut().reset_accepted();
                    }
                }
            }
            return true;
        }
        if control_id == state.combo_box_team_ids[index] {
            if let Some(selected) = combo_selected_id(control_id, receiving_manager) {
                let setup_handle = state.setup_handle();

                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(slot) = setup.game_info_mut().get_slot_mut(index) {
                    let team = if selected == 0 {
                        -1
                    } else {
                        selected as i32 - 1
                    };
                    slot.set_team_number(team);
                    setup.game_info_mut().reset_accepted();
                }
            }
            return true;
        }
    }

    if control_id == state.combo_box_starting_cash_id {
        if let Some(selected) = combo_selected_id(control_id, receiving_manager) {
            let setup_handle = state.setup_handle();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            setup.game_info_mut().set_starting_cash(selected);
            setup.game_info_mut().reset_accepted();
        }
        return true;
    }
    if control_id == state.checkbox_limit_superweapons_id {
        if let Some(checked) = checkbox_is_checked(control_id, receiving_manager) {
            let setup_handle = state.setup_handle();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            setup
                .game_info_mut()
                .set_superweapon_restriction(if checked { 1 } else { 0 });
            setup.game_info_mut().reset_accepted();
        }
        return true;
    }

    false
}

fn handle_accept_click(state: &mut LanGameOptionsState, control_id: i32) -> bool {
    for index in 0..MAX_SLOTS {
        if control_id == state.button_accept_ids[index] {
            let setup_handle = state.setup_handle();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(slot) = setup.game_info_mut().get_slot_mut(index) {
                if slot.is_accepted() {
                    slot.un_accept();
                } else {
                    slot.set_accept();
                }
            }
            return true;
        }
    }
    false
}

fn start_lan_game(
    state: &mut LanGameOptionsState,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    // C++ LanGameOptionsMenu.cpp:1222-1238: non-host clients clicking Start
    // toggle Accept and send RequestAccept; only the host may launch the game.
    {
        let setup_handle = state.setup_handle();
        let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        let info = setup.game_info_mut();
        let local_slot = info.get_local_slot_num();
        if local_slot > 0 && !info.am_i_host() {
            let now_accepted = if let Some(slot) = info.get_slot_mut(local_slot as usize) {
                if slot.is_accepted() {
                    slot.un_accept();
                    false
                } else {
                    slot.set_accept();
                    true
                }
            } else {
                return;
            };
            #[cfg(feature = "network")]
            std::thread::spawn(move || {
                let _ = pollster::block_on(async move {
                    let guard = game_network::lan_api::the_lan().lock().await;
                    if let Some(api) = guard.as_ref() {
                        let _ = api.request_accept(now_accepted).await;
                    }
                });
            });
            #[cfg(not(feature = "network"))]
            let _ = now_accepted;
            return;
        }
        // Host marks slot 0 accepted before checking all humans accepted (:323-342).
        if let Some(host_slot) = info.get_slot_mut(0) {
            host_slot.set_accept();
        }
        if !info.all_humans_accepted() {
            return;
        }
    }

    let Some(map_name) = state.selected_map.clone() else {
        return;
    };
    sync_map_to_game_info(state);
    {
        let setup_handle = state.setup_handle();

        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        let info = setup.game_info();
        let mut num_users = 0;
        let mut num_humans = 0;
        for i in 0..MAX_SLOTS {
            if let Some(slot) = info.get_slot(i) {
                if slot.is_occupied() && slot.get_player_template() != PLAYERTEMPLATE_OBSERVER {
                    num_users += 1;
                    if slot.is_human() {
                        num_humans += 1;
                    }
                }
            }
        }
        let min_players = game_engine::common::ini::get_global_data()
            .map(|data| data.read().net_min_players)
            .unwrap_or(2)
            .max(1);
        let cache = get_map_cache_manager();
        let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(meta) = cache_guard.find_map(&map_name) {
            if meta.num_players > 0 && num_users > meta.num_players as usize {
                return;
            }
        }
        if min_players > 0 && num_humans == 0 {
            return;
        }
        if num_users < min_players as usize {
            return;
        }
        let mut teams = std::collections::HashSet::new();
        let mut random_teams = 0;
        for i in 0..MAX_SLOTS {
            if let Some(slot) = info.get_slot(i) {
                if slot.is_occupied() && slot.get_player_template() != PLAYERTEMPLATE_OBSERVER {
                    if slot.get_team_number() >= 0 {
                        teams.insert(slot.get_team_number());
                    } else {
                        random_teams += 1;
                    }
                }
            }
        }
        if (random_teams + teams.len()) < min_players as usize {
            return;
        }
    }
    {
        let setup_handle = state.setup_handle();

        let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        let info = setup.game_info_mut();
        // C++ LanGameOptionsMenu.cpp:346-354: close open slots before starting.
        for i in 0..MAX_SLOTS {
            if let Some(slot) = info.get_slot_mut(i) {
                if slot.get_state() == SlotState::Open {
                    slot.set_state(SlotState::Closed, String::new(), 0);
                }
            }
        }
        info.start_game(0);
        // C++ LANAPICallbacks.cpp:173-185: persist LAN preferences on game start.
        let mut prefs = crate::gui::LanPreferences::new();
        prefs.set_preferred_map(map_name.clone());
        prefs.set_starting_cash(info.get_starting_cash());
        prefs.set_superweapon_restricted(info.get_superweapon_restriction() != 0);
        if let Some(slot0) = info.get_slot(0) {
            prefs.set_preferred_color(slot0.get_color());
            prefs.set_preferred_faction(slot0.get_player_template());
        }
        prefs.write();
    }
    // C++ LANAPI.cpp:775-787: notify LAN peers that the game is starting.
    #[cfg(feature = "network")]
    std::thread::spawn(|| {
        let _ = pollster::block_on(async {
            let guard = game_network::lan_api::the_lan().lock().await;
            if let Some(api) = guard.as_ref() {
                let _ = api.request_game_start().await;
            }
        });
    });
    if let Some(data) = game_engine::common::ini::get_global_data() {
        let mut data = data.write();
        data.pending_file = map_name;
    }
    crate::gui::shell::base::queue_shell_operation_with_effects(effects, |shell, effects| {
        let _ = shell.pop(effects);
        let _ = shell.hide_shell(effects);
    });
    TheGameLogic::prepare_new_game(GAME_LAN, 1, 0);
}

pub fn lan_game_options_menu_init(
    layout: &WindowLayout,
    _user_data: Option<&mut dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    // Set initing flag - matches C++ s_isIniting = TRUE
    set_lan_is_initing(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);
    set_lan_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
    set_lan_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);

    with_state_on_owner(effects.window_manager_owner, |state| {
        state.parent_id = name_to_id("LanGameOptionsMenu.wnd:LanGameOptionsMenuParent");
        state.button_start_id = name_to_id("LanGameOptionsMenu.wnd:ButtonStart");
        state.button_back_id = name_to_id("LanGameOptionsMenu.wnd:ButtonBack");
        state.button_select_map_id = name_to_id("LanGameOptionsMenu.wnd:ButtonSelectMap");
        state.button_emote_id = name_to_id("LanGameOptionsMenu.wnd:ButtonEmote");
        state.text_entry_chat_id = name_to_id("LanGameOptionsMenu.wnd:TextEntryChat");
        state.text_entry_map_display_id = name_to_id("LanGameOptionsMenu.wnd:TextEntryMapDisplay");
        state.listbox_chat_id = name_to_id("LanGameOptionsMenu.wnd:ListboxChatWindowLanGame");
        state.map_window_id = name_to_id("LanGameOptionsMenu.wnd:MapWindow");
        state.checkbox_limit_superweapons_id =
            name_to_id("LanGameOptionsMenu.wnd:CheckboxLimitSuperweapons");
        state.combo_box_starting_cash_id =
            name_to_id("LanGameOptionsMenu.wnd:ComboBoxStartingCash");
        for i in 0..MAX_SLOTS {
            state.start_position_ids[i] = name_to_id(&format!(
                "LanGameOptionsMenu.wnd:ButtonMapStartPosition{}",
                i
            ));
            state.button_accept_ids[i] =
                name_to_id(&format!("LanGameOptionsMenu.wnd:ButtonAccept{}", i));
            state.combo_box_player_ids[i] =
                name_to_id(&format!("LanGameOptionsMenu.wnd:ComboBoxPlayer{}", i));
            state.combo_box_color_ids[i] =
                name_to_id(&format!("LanGameOptionsMenu.wnd:ComboBoxColor{}", i));
            state.combo_box_template_ids[i] = name_to_id(&format!(
                "LanGameOptionsMenu.wnd:ComboBoxPlayerTemplate{}",
                i
            ));
            state.combo_box_team_ids[i] =
                name_to_id(&format!("LanGameOptionsMenu.wnd:ComboBoxTeam{}", i));
        }

        effects.with_manager(|manager, effects| {
            state.parent = manager.get_window_by_id(state.parent_id);
            state.map_window = manager.get_window_by_id(state.map_window_id);
            state.text_entry_map_display =
                manager.get_window_by_id(state.text_entry_map_display_id);
            state.listbox_chat = manager.get_window_by_id(state.listbox_chat_id);
        });

        {
            let setup_handle = state.setup_handle();

            let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            if !setup.selected_map().is_empty() {
                state.selected_map = Some(setup.selected_map().to_string());
            }
        }

        // Disable slot list updates during init - matches C++ EnableSlotListUpdates(FALSE)
        set_lan_slot_updates_enabled(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
        ensure_default_slots(state);
        effects.with_manager(|receiving_manager, effects| {
            populate_slot_controls(state, receiving_manager)
        });
        effects.with_manager(|receiving_manager, effects| {
            populate_global_controls(state, receiving_manager, effects)
        });
        set_lan_slot_updates_enabled(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);

        choose_default_map(state);
        // C++ Menus/LanGameOptionsMenu.cpp:842-884: host restores preferred LAN
        // color/faction/map/cash/superweapon options; clients re-check map cache
        // and announce actual map availability via RequestHasMap.
        let (is_host, local_slot_idx, current_map_name) = {
            let setup_handle = state.setup_handle();
            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            let info = setup.game_info_mut();
            let host = info.am_i_host() || info.get_local_slot_num() <= 0;
            if host {
                let prefs = crate::gui::LanPreferences::new();
                if let Some(pref_map) = prefs.get_preferred_map() {
                    let cache = get_map_cache_manager();
                    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
                    if cache_guard.find_map(&pref_map).is_some() {
                        state.selected_map = Some(pref_map);
                    }
                }
                if let Some(cash) = prefs.get_starting_cash() {
                    info.set_starting_cash(cash);
                }
                info.set_superweapon_restriction(u16::from(prefs.get_superweapon_restricted()));
                if let Some(slot0) = info.get_slot_mut(0) {
                    let pref_color = prefs.get_preferred_color();
                    if pref_color >= 0 {
                        slot0.set_color(pref_color);
                    }
                    let pref_faction = prefs.get_preferred_faction();
                    if pref_faction >= PLAYERTEMPLATE_RANDOM {
                        slot0.set_player_template(pref_faction);
                    }
                }
            }
            (
                host,
                info.get_local_slot_num(),
                state.selected_map.clone().unwrap_or_else(|| info.get_map().to_string()),
            )
        };
        sync_map_to_game_info(state);
        let has_map = {
            let cache = get_map_cache_manager();
            let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
            cache_guard.find_map(&current_map_name).is_some()
        };
        if !is_host && local_slot_idx >= 0 {
            let setup_handle = state.setup_handle();
            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(slot) = setup.game_info_mut().get_slot_mut(local_slot_idx as usize) {
                slot.set_map_availability(has_map);
            }
            #[cfg(feature = "network")]
            std::thread::spawn(move || {
                let _ = pollster::block_on(async move {
                    let guard = game_network::lan_api::the_lan().lock().await;
                    if let Some(api) = guard.as_ref() {
                        let _ = api.request_map_status(has_map).await;
                    }
                });
            });
        }
        effects.with_manager(|receiving_manager, effects| {
            update_map_preview(state, receiving_manager)
        });
        effects.with_manager(|receiving_manager, effects| {
            lan_update_slot_list(state, receiving_manager, effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"))
        });
    });

    effects.with_manager(|manager, _effects| layout.hide(manager, false));

    // Clear initing flag - matches C++ s_isIniting = FALSE
    set_lan_is_initing(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
}

pub fn lan_game_options_menu_update(
    layout: &WindowLayout,
    _user_data: Option<&mut dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    // Check shutdown - matches C++ pattern
    if lan_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"))
        && crate::gui::shell::base::shell_anim_finished_for_layout(effects)
        && effects.with_manager(|manager, effects| manager.transitions_finished())
    {
        // Clear window refs before shutdown complete
        with_state_on_owner(effects.window_manager_owner, |state| {
            state.parent = None;
            state.map_window = None;
            state.text_entry_map_display = None;
            state.listbox_chat = None;
        });
        set_lan_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
        effects.with_manager(|manager, _effects| layout.hide(manager, true));
        crate::gui::shell::base::queue_shell_operation_with_effects(effects, |shell, effects| {
            let _ = shell.shutdown_complete(None, false, effects);
        });
        return;
    }

    // Check for map changes
    let setup_map = {
        let setup_handle = get_lan_setup(effects.window_manager_owner);

        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.selected_map().to_string()
    };

    with_state_on_owner(effects.window_manager_owner, |state| {
        if !setup_map.is_empty() && state.selected_map.as_deref() != Some(setup_map.as_str()) {
            state.selected_map = Some(setup_map);
            effects.with_manager(|receiving_manager, effects| {
                update_map_preview(state, receiving_manager)
            });
            sync_map_to_game_info(state);
            effects.with_manager(|receiving_manager, effects| {
                lan_update_slot_list(state, receiving_manager, effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"))
            });
        }
    });
}

pub fn lan_game_options_menu_shutdown(
    layout: &WindowLayout,
    user_data: Option<&mut dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let pop_immediate = user_data
        .and_then(|data| data.downcast_ref::<bool>())
        .copied()
        .unwrap_or(false);

    if pop_immediate {
        // Clear window refs
        with_state_on_owner(effects.window_manager_owner, |state| {
            state.parent = None;
            state.map_window = None;
            state.text_entry_map_display = None;
            state.listbox_chat = None;
        });
        effects.with_manager(|manager, _effects| layout.hide(manager, true));
        crate::gui::shell::base::queue_shell_operation_with_effects(effects, |shell, effects| {
            let _ = shell.shutdown_complete(None, false, effects);
        });
        return;
    }

    set_lan_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);
    let _ = crate::gui::shell::base::queue_shell_reverse_animate_window(effects);
    effects.with_manager(|manager, effects| manager.transition_reverse("LanGameOptionsFade", None));
}

pub fn lan_game_options_menu_system(
    _window: &GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    let mut handled = false;
    with_state_on_owner(effects.window_manager_owner, |state| match msg {
        WindowMessage::GadgetSelected => {
            let control_id = data1 as i32;
            if control_id == state.button_start_id {
                start_lan_game(state, effects);
                handled = true;
                return;
            }
            if control_id == state.button_back_id {
                crate::gui::shell::base::queue_shell_operation_with_effects(
                    effects,
                    |shell, effects| {
                        let _ = shell.pop(effects);
                    },
                );
                handled = true;
                return;
            }
            if control_id == state.button_select_map_id {
                effects.with_manager(|receiving_manager, effects| {
                    destroy_lan_map_select_overlay(receiving_manager, effects)
                });
                if let Some((layout, _)) = effects.with_manager(|manager, effects| {
                    manager
                        .create_layout_with_windows("Menus/LanMapSelectMenu.wnd", effects)
                        .ok()
                }) {
                    with_lan_map_select_layout_on_owner(effects.window_manager_owner, |current| *current = Some(layout.clone()));
                    layout.borrow().run_init(None);
                    let mut layout_mut = layout.borrow_mut();
                    effects.with_manager(|manager, _effects| layout_mut.hide(manager, false));
                    effects.with_manager(|manager, _effects| layout_mut.bring_forward(manager));
                }
                handled = true;
                return;
            }
            if handle_accept_click(state, control_id) {
                effects.with_manager(|receiving_manager, effects| {
                    lan_update_slot_list(state, receiving_manager, effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"))
                });
                handled = true;
                return;
            }
            if effects.with_manager(|receiving_manager, effects| {
                handle_combo_selection(state, control_id, receiving_manager)
            }) {
                effects.with_manager(|receiving_manager, effects| {
                    lan_update_slot_list(state, receiving_manager, effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"))
                });
                handled = true;
                return;
            }
            if handle_start_position_click(state, control_id) {
                effects.with_manager(|receiving_manager, effects| {
                    lan_update_slot_list(state, receiving_manager, effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"))
                });
                handled = true;
            }
        }
        WindowMessage::GadgetValueChanged => {
            let control_id = data1 as i32;
            if effects.with_manager(|receiving_manager, effects| {
                handle_combo_selection(state, control_id, receiving_manager)
            }) {
                effects.with_manager(|receiving_manager, effects| {
                    lan_update_slot_list(state, receiving_manager, effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"))
                });
                handled = true;
            }
        }
        WindowMessage::GadgetRightClick | WindowMessage::User(GLM_RIGHT_CLICKED) => {
            let control_id = data1 as i32;
            if handle_start_position_right_click(state, control_id) {
                effects.with_manager(|receiving_manager, effects| {
                    lan_update_slot_list(state, receiving_manager, effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"))
                });
                handled = true;
            }
        }
        _ => {}
    });

    if handled {
        WindowMsgHandled::Handled
    } else {
        WindowMsgHandled::Ignored
    }
}

pub fn lan_game_options_menu_input(
    _window: &GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    if msg != WindowMessage::Char || data1 != KEY_ESC {
        return WindowMsgHandled::Ignored;
    }

    if lan_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner")) {
        return WindowMsgHandled::Ignored;
    }

    if (data2 & KEY_STATE_UP) != 0 {
        with_state_on_owner(effects.window_manager_owner, |state| {
            if let Some(parent) = state.parent.as_ref() {
                let _ = parent.borrow_mut().send_system_message(
                    WindowMessage::GadgetSelected,
                    state.button_back_id as WindowMsgData,
                    state.button_back_id as WindowMsgData,
                    effects,
                );
            }
        });
    }

    WindowMsgHandled::Handled
}

#[cfg(test)]
mod tests {
    use super::*;
use crate::gui::game_window::WindowEventEffects;

    #[test]
    fn esc_char_is_consumed_before_key_up_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut window = GameWindow::new();
        set_lan_button_pushed(&owner, false);

        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&owner);
        assert_eq!(
            lan_game_options_menu_input(&mut window, WindowMessage::Char, KEY_ESC as WindowMsgData, 0, &mut effects),
            WindowMsgHandled::Handled
        );
        assert_eq!(
            lan_game_options_menu_input(&mut window, WindowMessage::Char, b'A' as WindowMsgData, 0, &mut effects),
            WindowMsgHandled::Ignored
        );
    }

    #[test]
    fn esc_char_is_ignored_after_button_pushed_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut window = GameWindow::new();
        set_lan_button_pushed(&owner, true);

        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&owner);
        assert_eq!(
            lan_game_options_menu_input(
                &mut window,
                WindowMessage::Char,
                KEY_ESC as WindowMsgData,
                KEY_STATE_UP,
                &mut effects,
            ),
            WindowMsgHandled::Ignored
        );

        set_lan_button_pushed(&owner, false);
    }

    #[test]
    fn glm_right_clicked_routes_start_position_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut window = GameWindow::new();
        with_state_on_owner(Some(&owner), |state| {
            state.start_position_ids[0] = 77;
        });

        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&owner);
        assert_eq!(
            lan_game_options_menu_system(&mut window, WindowMessage::User(GLM_RIGHT_CLICKED), 77, 0, &mut effects),
            WindowMsgHandled::Handled
        );
    }
}
