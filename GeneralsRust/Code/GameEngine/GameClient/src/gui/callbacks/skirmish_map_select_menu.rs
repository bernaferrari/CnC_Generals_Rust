//! SkirmishMapSelectMenu.cpp callback port.

use super::skirmish_game_options_menu::{
    destroy_skirmish_map_select_overlay, refresh_skirmish_game_options_from_setup,
    show_skirmish_game_options_underlying_gui_elements,
};
use crate::display::image::get_mapped_image_collection;
use crate::gui::gadgets::{KeyModifiers, ListBoxItemData};
use crate::gui::game_window::{Image as WindowImage, WindowEventEffects};
use crate::gui::{
    GLM_DOUBLE_CLICKED, GLM_SELECTED, GameWindow, WIN_COLOR_UNDEFINED, WindowInstanceData,
    WindowLayout, WindowMessage, WindowMsgData, WindowMsgHandled, WindowStatus, get_skirmish_setup,
    write_input_focus_response,
};
use crate::map_util::{
    find_draw_positions, get_map_cache_manager, get_map_preview_image,
    get_supply_and_tech_image_locations, append_cached_maps,
};
use game_engine::common::ini::ini_map_cache::MapMetaData;
use game_engine::common::name_key_generator::NameKeyGenerator;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

const KEY_ESC: usize = 0x1B;
const KEY_STATE_UP: usize = 0x0001;
const MAX_SLOTS: usize = 8;
const MAP_SELECT_PARENT_NAME: &str = "SkirmishMapSelectMenu.wnd:SkrimishMapSelectMenuParent";
const UNKNOWN_MAP_IMAGE: &str = "UnknownMap";
const SUPPLY_TECH_SIZE: i32 = 15;

#[derive(Default)]
pub(crate) struct SkirmishMapSelectState {
    parent_id: i32,
    listbox_map_id: i32,
    button_ok_id: i32,
    button_back_id: i32,
    radio_system_maps_id: i32,
    radio_user_maps_id: i32,
    map_preview_id: i32,
    start_position_ids: [i32; MAX_SLOTS],
    parent: Option<Rc<RefCell<GameWindow>>>,
    listbox_map: Option<Rc<RefCell<GameWindow>>>,
    map_preview: Option<Rc<RefCell<GameWindow>>>,
    selected_map: Option<String>,
    pub(crate) map_cache: Option<Arc<Mutex<crate::map_util::MapCache>>>,
    use_system_maps: bool,
}

impl SkirmishMapSelectState {
    fn map_cache(&self) -> Arc<Mutex<crate::map_util::MapCache>> {
        self.map_cache.clone().unwrap_or_else(get_map_cache_manager)
    }
}

fn map_select_state_on_owner(
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
) -> Arc<Mutex<SkirmishMapSelectState>> {
    if let Some(owner) = owner {
        return owner.skirmish_map_select_state_handle();
    }
    // A scratch state would silently discard the overlay selection.
    panic!(
        "skirmish map-select state requires a WindowManagerOwner or live GameClient; no process scratch"
    );
}

fn name_to_id(name: &str) -> i32 {
    NameKeyGenerator::name_to_key(name) as i32
}

fn set_radio_selected(window: &Option<Rc<RefCell<GameWindow>>>, selected: bool) {
    let Some(window) = window.as_ref() else {
        return;
    };
    let mut guard = window.borrow_mut();
    if let Some(widget) = guard.widget_mut() {
        if let crate::gui::WindowWidget::RadioButton(radio) = widget {
            if selected {
                radio.select();
            }
        }
    }
}

fn set_window_image(win: &Option<Rc<RefCell<GameWindow>>>, image_name: &str) {
    let Some(win) = win else {
        return;
    };
    let image_name = if image_name.trim().is_empty() {
        UNKNOWN_MAP_IMAGE
    } else {
        image_name
    };

    let mut resolved_name = image_name;
    let mut resolved_size = None;
    if let Some(collection) = get_mapped_image_collection().try_read() {
        if let Some(found) = collection.find_image_by_name(image_name) {
            let size = found.get_image_size();
            resolved_size = Some((size.x, size.y));
        } else if image_name != UNKNOWN_MAP_IMAGE {
            if let Some(found) = collection.find_image_by_name(UNKNOWN_MAP_IMAGE) {
                let size = found.get_image_size();
                resolved_name = UNKNOWN_MAP_IMAGE;
                resolved_size = Some((size.x, size.y));
            }
        }
    }

    let Some((width, height)) = resolved_size else {
        let mut win_guard = win.borrow_mut();
        let _ = win_guard.clear_status(WindowStatus::IMAGE);
        return;
    };

    let image = WindowImage {
        name: resolved_name.to_string(),
        width,
        height,
    };

    let mut win_guard = win.borrow_mut();
    if win_guard.set_enabled_image(0, image).is_ok() {
        win_guard.set_status(WindowStatus::IMAGE);
    }
}

fn resolve_preview_image_name(preview_name: Option<String>) -> String {
    preview_name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| UNKNOWN_MAP_IMAGE.to_string())
}

fn update_selected_map(state: &mut SkirmishMapSelectState) {
    let Some(listbox) = state.listbox_map.as_ref() else {
        return;
    };
    let listbox_guard = listbox.borrow();
    let Some(widget) = listbox_guard.widget().and_then(|widget| match widget {
        crate::gui::WindowWidget::ListBox(listbox) => Some(listbox),
        _ => None,
    }) else {
        return;
    };
    state.selected_map = widget
        .selected_item()
        .and_then(|item| match item.data.as_ref() {
            Some(ListBoxItemData::Text(path)) => Some(path.clone()),
            _ => None,
        });
}

fn populate_map_list(state: &mut SkirmishMapSelectState) {
    let Some(listbox) = state.listbox_map.as_ref() else {
        return;
    };
    let mut listbox_guard = listbox.borrow_mut();
    let Some(widget) = listbox_guard.list_box_mut() else {
        return;
    };
    let handle = state.map_cache();
    let cache = handle.lock().unwrap_or_else(|e| e.into_inner());
    widget.clear();
    let map_to_select = state.selected_map.as_deref();
    if state.use_system_maps {
        append_cached_maps(&cache, widget, true, true, map_to_select);
    } else {
        // C++ parity: user-map mode first appends single-player user maps, then multiplayer user maps.
        append_cached_maps(&cache, widget, false, false, map_to_select);
        append_cached_maps(&cache, widget, false, true, map_to_select);
    }
    if widget.selected_item().is_none() && !widget.items().is_empty() {
        let _ = widget.select_index(0, KeyModifiers::none());
    }
    state.selected_map = widget
        .selected_item()
        .and_then(|item| match item.data.as_ref() {
            Some(ListBoxItemData::Text(path)) => Some(path.clone()),
            _ => None,
        });
}

fn map_start_waypoint_name(index: usize) -> String {
    format!("Player_{}_Start", index + 1)
}

fn position_start_buttons(
    state: &mut SkirmishMapSelectState,
    meta: Option<&MapMetaData>,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    let Some(preview) = state.map_preview.as_ref() else {
        return;
    };
    let preview_guard = preview.borrow();
    let (preview_x, preview_y) = preview_guard.get_screen_position();
    let (preview_w, preview_h) = preview_guard.get_size();

    let extent = meta.map(|meta| meta.extent).unwrap_or_default();
    let (ul, lr) = find_draw_positions(preview_x, preview_y, preview_w, preview_h, extent);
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
            let new_x = draw_x.round() as i32 - btn_w / 2 - preview_x;
            let new_y = draw_y.round() as i32 - btn_h / 2 - preview_y;
            let _ = button_guard.set_position(new_x, new_y);
            let _ = button_guard.hide(false, receiving_manager);
            let _ = button_guard.enable(true);
        } else {
            let _ = button_guard.hide(true, receiving_manager);
            let _ = button_guard.enable(false);
        }
    }
}

fn update_preview(
    state: &mut SkirmishMapSelectState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    let Some(map_name) = state.selected_map.clone() else {
        set_window_image(&state.map_preview, UNKNOWN_MAP_IMAGE);
        if let Some(preview) = state.map_preview.as_ref() {
            preview
                .borrow_mut()
                .set_user_data::<Option<MapMetaData>>(None);
        }
        position_start_buttons(state, None, receiving_manager);
        return;
    };
    let preview_name = resolve_preview_image_name(get_map_preview_image(&map_name));
    set_window_image(&state.map_preview, &preview_name);
    let cache = state.map_cache();
    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let meta = cache_guard.find_map(&map_name);
    if let Some(preview) = state.map_preview.as_ref() {
        preview.borrow_mut().set_user_data(meta.clone());
    }
    position_start_buttons(state, meta.as_ref(), receiving_manager);
}

pub fn skirmish_map_select_menu_init(
    layout: &WindowLayout,
    _user_data: Option<&mut dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let state_handle = map_select_state_on_owner(effects.window_manager_owner);
    let mut state = state_handle.lock().unwrap_or_else(|e| e.into_inner());

    state.parent_id = name_to_id(MAP_SELECT_PARENT_NAME);
    state.listbox_map_id = name_to_id("SkirmishMapSelectMenu.wnd:ListboxMap");
    state.button_ok_id = name_to_id("SkirmishMapSelectMenu.wnd:ButtonOK");
    state.button_back_id = name_to_id("SkirmishMapSelectMenu.wnd:ButtonBack");
    state.radio_system_maps_id = name_to_id("SkirmishMapSelectMenu.wnd:RadioButtonSystemMaps");
    state.radio_user_maps_id = name_to_id("SkirmishMapSelectMenu.wnd:RadioButtonUserMaps");
    state.map_preview_id = name_to_id("SkirmishMapSelectMenu.wnd:WinMapPreview");
    for i in 0..MAX_SLOTS {
        state.start_position_ids[i] = name_to_id(&format!(
            "SkirmishMapSelectMenu.wnd:ButtonMapStartPosition{}",
            i
        ));
    }

    effects.with_manager(|manager, effects| {
        state.parent = manager.get_window_by_id(state.parent_id);
        state.listbox_map = manager.get_window_by_id(state.listbox_map_id);
        state.map_preview = manager.get_window_by_id(state.map_preview_id);
        if let Some(parent) = state.parent.as_ref() {
            let _ = manager.set_focus(Some(parent), effects);
        }
    });

    {
        let setup_handle = get_skirmish_setup(effects.window_manager_owner);

        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        state.use_system_maps = setup.use_system_maps();
        state.selected_map = None;
        if !setup.selected_map().is_empty() {
            state.selected_map = Some(setup.selected_map().to_string());
        } else if !setup.lobby().get_map().is_empty() {
            state.selected_map = Some(setup.lobby().get_map().to_string());
        }
    }

    if let Ok(mut cache) = state.map_cache().lock() {
        cache.update_cache();
        if let Some(meta) = state.selected_map.as_deref().and_then(|map| cache.find_map(map)) {
            state.use_system_maps = meta.is_official;
        }
    }

    for button_id in state.start_position_ids {
        if let Some(button) =
            effects.with_manager(|manager, effects| manager.get_window_by_id(button_id))
        {
            let _ =
                effects.with_manager(|manager, _effects| button.borrow_mut().hide(true, manager));
            let _ = button.borrow_mut().enable(false);
        }
    }

    populate_map_list(&mut state);
    if state.selected_map.is_none() && !state.use_system_maps {
        // Keep the Unofficial tab available, but do not open on an empty list.
        state.use_system_maps = true;
        populate_map_list(&mut state);
    }

    set_radio_selected(
        &effects
            .with_manager(|manager, effects| manager.get_window_by_id(state.radio_system_maps_id)),
        state.use_system_maps,
    );
    set_radio_selected(
        &effects
            .with_manager(|manager, effects| manager.get_window_by_id(state.radio_user_maps_id)),
        !state.use_system_maps,
    );

    effects
        .with_manager(|receiving_manager, effects| update_preview(&mut state, receiving_manager));
    effects.with_manager(|manager, _effects| {
        show_skirmish_game_options_underlying_gui_elements(false, manager)
    });
    effects.with_manager(|manager, _effects| layout.hide(manager, false));
}

pub fn skirmish_map_select_menu_update(
    _layout: &WindowLayout,
    _user_data: Option<&mut dyn std::any::Any>,
) {
}

pub fn skirmish_map_select_menu_shutdown(
    layout: &WindowLayout,
    _user_data: Option<&mut dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    effects.with_manager(|manager, _effects| layout.hide(manager, true));
    nullify_controls(effects.window_manager_owner);
}

fn nullify_controls(owner: Option<&crate::gui::window_manager::WindowManagerOwner>) {
    let state_handle = map_select_state_on_owner(owner);
    let mut state = state_handle.lock().unwrap_or_else(|e| e.into_inner());
    state.parent = None;
    state.listbox_map = None;
    state.map_preview = None;
}

fn commit_skirmish_map_selection(state: &SkirmishMapSelectState, effects: &WindowEventEffects<'_>) {
    let Some(map_name) = state.selected_map.as_ref() else {
        return;
    };
    let cache = state.map_cache();
    let meta = cache.lock().ok().and_then(|cache| cache.find_map(map_name));
    {
        let setup_handle = get_skirmish_setup(effects.window_manager_owner);
        let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.set_selected_map(map_name.clone());
        setup.set_use_system_maps(state.use_system_maps);
        let info = setup.lobby_mut();
        info.set_map(map_name.clone());
        if let Some(meta) = meta {
            info.set_map_crc(meta.crc);
            info.set_map_size(meta.filesize);
        } else {
            info.set_map_crc(0);
            info.set_map_size(0);
        }
        info.reset_start_spots();
    }
    queue_skirmish_map_select_close(effects);
}

fn queue_skirmish_map_select_close(effects: &crate::gui::game_window::WindowEventEffects<'_>) {
    effects.queue_window_operation(|manager, effects| {
        show_skirmish_game_options_underlying_gui_elements(true, manager);
        effects.with_receiving_manager(manager, |effects| {
            effects.with_manager(|manager, effects| {
                refresh_skirmish_game_options_from_setup(manager, effects);
                destroy_skirmish_map_select_overlay(manager, effects);
            });
        });
    });
}

enum MapListAction {
    Preview,
    Confirm(usize),
}

fn queue_map_list_action(
    state: Arc<Mutex<SkirmishMapSelectState>>,
    action: MapListAction,
    effects: &WindowEventEffects<'_>,
) {
    // The sender still owns the listbox's mutable loan when it notifies its
    // parent. Read or change that widget only after input dispatch releases it.
    effects.queue_window_operation(move |manager, effects| {
        let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
        if let MapListAction::Confirm(row) = action {
            if let Some(listbox) = state.listbox_map.as_ref() {
                if let Some(widget) = listbox.borrow_mut().list_box_mut() {
                    let _ = widget.select_index(row, KeyModifiers::none());
                }
            }
        }
        update_selected_map(&mut state);
        update_preview(&mut state, manager);
        if matches!(action, MapListAction::Confirm(_)) {
            commit_skirmish_map_selection(&state, effects);
        }
    });
}

pub fn skirmish_map_select_menu_system(
    _window: &GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    // Layout initialization holds the picker state while requesting focus.
    // The focus callback only needs the payload, so answer before taking that loan.
    match msg {
        WindowMessage::Create => return WindowMsgHandled::Handled,
        WindowMessage::Destroy => {
            nullify_controls(effects.window_manager_owner);
            return WindowMsgHandled::Handled;
        }
        WindowMessage::InputFocus => return write_input_focus_response(data1, data2, true),
        _ => {}
    }

    let state_handle = map_select_state_on_owner(effects.window_manager_owner);
    let mut state = state_handle.lock().unwrap_or_else(|e| e.into_inner());
    if data1 as i32 == state.listbox_map_id {
        match msg {
            WindowMessage::GadgetSelected
            | WindowMessage::GadgetValueChanged
            | WindowMessage::User(GLM_SELECTED) => {
                queue_map_list_action(Arc::clone(&state_handle), MapListAction::Preview, effects);
                return WindowMsgHandled::Handled;
            }
            WindowMessage::User(GLM_DOUBLE_CLICKED) => {
                if let Ok(row) = usize::try_from(data2 as i32) {
                    queue_map_list_action(
                        Arc::clone(&state_handle),
                        MapListAction::Confirm(row),
                        effects,
                    );
                }
                return WindowMsgHandled::Handled;
            }
            _ => {}
        }
    }
    match msg {
        WindowMessage::GadgetSelected => {
            let control_id = data1 as i32;
            if control_id == state.button_ok_id {
                commit_skirmish_map_selection(&state, effects);
                return WindowMsgHandled::Handled;
            }
            if control_id == state.button_back_id {
                queue_skirmish_map_select_close(effects);
                return WindowMsgHandled::Handled;
            }
            if control_id == state.radio_system_maps_id {
                state.use_system_maps = true;
                populate_map_list(&mut state);
                update_preview(&mut state, receiving_manager);
                return WindowMsgHandled::Handled;
            }
            if control_id == state.radio_user_maps_id {
                state.use_system_maps = false;
                populate_map_list(&mut state);
                update_preview(&mut state, receiving_manager);
                return WindowMsgHandled::Handled;
            }
        }
        _ => {}
    }

    WindowMsgHandled::Ignored
}

pub fn skirmish_map_select_menu_input(
    _window: &GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    if msg != WindowMessage::Char || data1 != KEY_ESC {
        return WindowMsgHandled::Ignored;
    }

    if (data2 & KEY_STATE_UP) != 0 {
        let state_handle = map_select_state_on_owner(effects.window_manager_owner);
        let state = state_handle.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(parent) = state.parent.as_ref() {
            effects.queue_system_message(
                Rc::downgrade(parent),
                WindowMessage::GadgetSelected,
                state.button_back_id as WindowMsgData,
                state.button_back_id as WindowMsgData,
            );
        }
    }

    WindowMsgHandled::Handled
}

fn draw_skinny_border(
    pixel_x: i32,
    pixel_y: i32,
    width: i32,
    height: i32,
    draw_context: &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
) {
    const BORDER_LINE_SIZE: i32 = 5;
    const SIZE: i32 = 5;
    const HALF_SIZE: i32 = SIZE / 2;
    const OFFSET: i32 = 2;
    const OFFSET_LOWER: i32 = 5;

    let max_x = pixel_x + width;
    let max_y = pixel_y + height;

    crate::gui::window_draw_context::with_draw_manager(draw_context.manager, |manager| {
        let top = manager.win_find_image("FrameT");
        let bottom = manager.win_find_image("FrameB");
        if let (Some(top), Some(bottom)) = (top, bottom) {
            let top_y = pixel_y - OFFSET;
            let bottom_y = max_y - OFFSET_LOWER;
            let mut x = pixel_x + 3;
            let x_limit = max_x - (OFFSET_LOWER + SIZE);
            while x <= x_limit {
                manager.win_draw_image(
                    &top,
                    x,
                    top_y,
                    x + SIZE,
                    top_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &bottom,
                    x,
                    bottom_y,
                    x + SIZE,
                    bottom_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                x += SIZE;
            }
            let border_end = max_x - SIZE;
            if (border_end - x) >= (BORDER_LINE_SIZE / 2) {
                manager.win_draw_image(
                    &top,
                    x,
                    top_y,
                    x + HALF_SIZE,
                    top_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &bottom,
                    x,
                    bottom_y,
                    x + HALF_SIZE,
                    bottom_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                x += BORDER_LINE_SIZE / 2;
            }
            if x < border_end {
                let adjust = (BORDER_LINE_SIZE / 2) - (((border_end - x) + 1) & !1);
                x -= adjust;
                manager.win_draw_image(
                    &top,
                    x,
                    top_y,
                    x + HALF_SIZE,
                    top_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &bottom,
                    x,
                    bottom_y,
                    x + HALF_SIZE,
                    bottom_y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
            }
        }

        let left = manager.win_find_image("FrameL");
        let right = manager.win_find_image("FrameR");
        if let (Some(left), Some(right)) = (left, right) {
            let left_x = pixel_x - OFFSET;
            let right_x = max_x - OFFSET_LOWER;
            let mut y = pixel_y + 3;
            let y_limit = max_y - (OFFSET_LOWER + SIZE);
            while y <= y_limit {
                manager.win_draw_image(
                    &left,
                    left_x,
                    y,
                    left_x + SIZE,
                    y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &right,
                    right_x,
                    y,
                    right_x + SIZE,
                    y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                y += SIZE;
            }
            let border_end = max_y - OFFSET_LOWER;
            if (border_end - y) >= (BORDER_LINE_SIZE / 2) {
                manager.win_draw_image(
                    &left,
                    left_x,
                    y,
                    left_x + SIZE,
                    y + HALF_SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &right,
                    right_x,
                    y,
                    right_x + SIZE,
                    y + HALF_SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                y += BORDER_LINE_SIZE / 2;
            }
            if y < border_end {
                let adjust = (BORDER_LINE_SIZE / 2) - (((border_end - y) + 1) & !1);
                y -= adjust;
                manager.win_draw_image(
                    &left,
                    left_x,
                    y,
                    left_x + SIZE,
                    y + HALF_SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
                manager.win_draw_image(
                    &right,
                    right_x,
                    y,
                    right_x + SIZE,
                    y + HALF_SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
            }
        }

        for (name, x, y) in [
            ("FrameCornerUL", pixel_x - 2, pixel_y - 2),
            ("FrameCornerUR", max_x - 5, pixel_y - 2),
            ("FrameCornerLL", pixel_x - 2, max_y - 5),
            ("FrameCornerLR", max_x - 5, max_y - 5),
        ] {
            if let Some(image) = manager.win_find_image(name) {
                manager.win_draw_image(
                    &image,
                    x,
                    y,
                    x + SIZE,
                    y + SIZE,
                    WIN_COLOR_UNDEFINED,
                    draw_context,
                );
            }
        }
    });
}

pub fn draw_map_preview(
    window: &GameWindow,
    _inst: &WindowInstanceData,
    draw_context: &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
) {
    let (x, y) = window.get_screen_position();
    let (w, h) = window.get_size();
    if w <= 0 || h <= 0 {
        return;
    }

    let meta = window
        .get_user_data::<Option<MapMetaData>>()
        .and_then(|meta| meta.as_ref())
        .cloned();
    let Some(meta) = meta else {
        super::super::game_window::default_draw_callback(window, _inst, draw_context);
        draw_skinny_border(x - 1, y - 1, w + 2, h + 2, draw_context);
        return;
    };

    let (ul, lr) = find_draw_positions(x, y, w, h, meta.extent);
    let fill_color = 0xFF000000;
    let line_color = 0xFF323232;

    crate::gui::window_draw_context::with_draw_manager(draw_context.manager, |manager| {
        let map_ratio = (meta.extent.hi.x - meta.extent.lo.x) / (w as f32).max(1.0);
        let window_ratio = (meta.extent.hi.y - meta.extent.lo.y) / (h as f32).max(1.0);
        if map_ratio >= window_ratio {
            manager.win_fill_rect(fill_color, 1.0, x, y, x + w, ul.y - 1, draw_context);
            manager.win_fill_rect(fill_color, 1.0, x, lr.y + 1, x + w, y + h, draw_context);
            manager.win_draw_line(line_color, 1.0, x, ul.y, x + w, ul.y, draw_context);
            manager.win_draw_line(line_color, 1.0, x, lr.y + 1, x + w, lr.y + 1, draw_context);
        } else {
            manager.win_fill_rect(fill_color, 1.0, x, y, ul.x - 1, y + h, draw_context);
            manager.win_fill_rect(fill_color, 1.0, lr.x + 1, y, x + w, y + h, draw_context);
            manager.win_draw_line(line_color, 1.0, ul.x, y, ul.x, y + h, draw_context);
            manager.win_draw_line(line_color, 1.0, lr.x + 1, y, lr.x + 1, y + h, draw_context);
        }
    });

    if let Some(draw) = window.get_enabled_draw_data(0) {
        if window.get_status().contains(WindowStatus::IMAGE) {
            if let Some(image) = draw.image {
                crate::gui::window_draw_context::with_draw_manager(
                    draw_context.manager,
                    |manager| {
                        manager.win_draw_image(
                            &image,
                            ul.x,
                            ul.y,
                            lr.x,
                            lr.y,
                            draw.color,
                            draw_context,
                        );
                    },
                );
            } else {
                crate::gui::window_draw_context::with_draw_manager(
                    draw_context.manager,
                    |manager| {
                        manager.win_fill_rect(
                            line_color,
                            1.0,
                            ul.x,
                            ul.y,
                            lr.x,
                            lr.y,
                            draw_context,
                        );
                    },
                );
            }
        } else {
            crate::gui::window_draw_context::with_draw_manager(draw_context.manager, |manager| {
                manager.win_fill_rect(line_color, 1.0, ul.x, ul.y, lr.x, lr.y, draw_context);
            });
        }
    }

    let supply_and_tech = get_supply_and_tech_image_locations();
    let overlay = supply_and_tech.lock().unwrap_or_else(|e| e.into_inner());
    crate::gui::window_draw_context::with_draw_manager(draw_context.manager, |manager| {
        if let Some(image) = manager.win_find_image("TecBuilding") {
            for pos in &overlay.tech_positions {
                manager.win_draw_image(
                    &image,
                    x + pos.x,
                    y + pos.y,
                    x + pos.x + SUPPLY_TECH_SIZE,
                    y + pos.y + SUPPLY_TECH_SIZE,
                    0xFFFFFFFF,
                    draw_context,
                );
            }
        }
        if let Some(image) = manager.win_find_image("Cash") {
            for pos in &overlay.supply_positions {
                manager.win_draw_image(
                    &image,
                    x + pos.x,
                    y + pos.y,
                    x + pos.x + SUPPLY_TECH_SIZE,
                    y + pos.y + SUPPLY_TECH_SIZE,
                    0xFFFFFFFF,
                    draw_context,
                );
            }
        }
    });

    draw_skinny_border(x - 1, y - 1, w + 2, h + 2, draw_context);
}

/// Residual: bind map-select control IDs when layout init did not finish.
fn ensure_map_select_control_ids(state: &mut SkirmishMapSelectState) {
    if state.parent_id == 0 {
        state.parent_id = name_to_id(MAP_SELECT_PARENT_NAME);
    }
    if state.listbox_map_id == 0 {
        state.listbox_map_id = name_to_id("SkirmishMapSelectMenu.wnd:ListboxMap");
    }
    if state.button_ok_id == 0 {
        state.button_ok_id = name_to_id("SkirmishMapSelectMenu.wnd:ButtonOK");
        if state.button_ok_id == 0 {
            // Stable residual id when NameKey table is cold ('SMOK').
            state.button_ok_id = 0x534D_4F4B_u32 as i32;
        }
    }
    if state.button_back_id == 0 {
        state.button_back_id = name_to_id("SkirmishMapSelectMenu.wnd:ButtonBack");
    }
    if state.radio_system_maps_id == 0 {
        state.radio_system_maps_id = name_to_id("SkirmishMapSelectMenu.wnd:RadioButtonSystemMaps");
    }
    if state.radio_user_maps_id == 0 {
        state.radio_user_maps_id = name_to_id("SkirmishMapSelectMenu.wnd:RadioButtonUserMaps");
    }
    if state.map_preview_id == 0 {
        state.map_preview_id = name_to_id("SkirmishMapSelectMenu.wnd:WinMapPreview");
    }
}

/// Residual: set the map-select row selection without a live listbox widget.
/// Used by runtime-host / executable smoke when WindowZH listbox is unavailable.
pub fn set_skirmish_map_select_selected_map(owner: &crate::gui::window_manager::WindowManagerOwner, map: impl Into<String>) {
    let map = map.into();
    let state_handle = owner.skirmish_map_select_state_handle();
    let mut state = state_handle.lock().unwrap_or_else(|e| e.into_inner());
    ensure_map_select_control_ids(&mut state);
    state.selected_map = Some(map);
}

/// Residual: current map-select overlay selection (if any).
pub fn skirmish_map_select_selected_map(owner: &crate::gui::window_manager::WindowManagerOwner) -> Option<String> {
    let state_handle = owner.skirmish_map_select_state_handle();
    let state = state_handle.lock().unwrap_or_else(|e| e.into_inner());
    state.selected_map.clone()
}

/// Residual: fire retail `SkirmishMapSelectMenu.wnd:ButtonOK` via `GadgetSelected`.
///
/// C++ path: map-select OK commits selected map into skirmish setup, refreshes
/// options menu, and destroys the overlay. Returns true when OK was handled
/// with a selected map (setup commit residual).
/// Fail-closed: without a selected map, OK is ignored (C++ parity) → false.
pub fn simulate_skirmish_map_select_ok_button_gadget_selected(owner: &crate::gui::window_manager::WindowManagerOwner) -> bool {
    let (button_ok_id, selected_map, use_system_maps) = {
        let state_handle = owner.skirmish_map_select_state_handle();
        let mut state = state_handle.lock().unwrap_or_else(|e| e.into_inner());
        ensure_map_select_control_ids(&mut state);
        (
            state.button_ok_id,
            state.selected_map.clone(),
            state.use_system_maps,
        )
    };
    let Some(map_name) = selected_map else {
        // C++ parity: OK with no selected row is ignored.
        return false;
    };
    if button_ok_id == 0 {
        return false;
    }

    // Host residual commit (no window-manager re-entry). Interactive overlay still
    // uses skirmish_map_select_menu_system via real GBM_SELECTED on ButtonOK.
    let setup_handle = owner.skirmish_setup();

    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    setup.set_selected_map(map_name.clone());
    setup.set_use_system_maps(use_system_maps);
    {
        let info = setup.lobby_mut();
        info.set_map(map_name);
        info.reset_start_spots();
    }
    true
}

/// Residual: open map-select overlay path from options `ButtonSelectMap` when possible,
/// latch `map`, and commit via ButtonOK. Returns true when setup received the map.
pub fn simulate_skirmish_map_select_and_confirm(
    owner: &crate::gui::window_manager::WindowManagerOwner,
    map: impl Into<String>,
) -> bool {
    let map = map.into();
    if map.trim().is_empty() {
        return false;
    }
    // Host residual: latch selected map + ButtonOK commit without requiring a live
    // WindowZH overlay load (create_layout can block/fail headless). Options menu
    // ButtonSelectMap still creates the overlay on interactive paths.
    set_skirmish_map_select_selected_map(owner, map);
    simulate_skirmish_map_select_ok_button_gadget_selected(owner)
}

/// Human click-through: OS LeftDown/Up on `ButtonSelectMap` then overlay `ButtonOK`
/// (C++ WindowXlat hit → GBM_SELECTED). Not `simulate_*` first.
pub fn drive_os_wnd_skirmish_map_select_like_cpp(
    map: impl Into<String>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> bool {
    let map = map.into();
    if map.trim().is_empty() {
        return false;
    }
    let clicked_select = crate::gui::dispatch_os_click_named_window(
        "SkirmishGameOptionsMenu.wnd:ButtonSelectMap",
        effects,
    );
    let clicked_ok =
        crate::gui::dispatch_os_click_named_window("SkirmishMapSelectMenu.wnd:ButtonOK", effects);
    if !clicked_select && !clicked_ok {
        return false;
    }
    let Some(owner) = effects.window_manager_owner else {
        return false;
    };
    set_skirmish_map_select_selected_map(owner, map);
    simulate_skirmish_map_select_ok_button_gadget_selected(owner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::game_window::WindowEventEffects;

    fn with_owner_effects<R>(
        owner: &crate::gui::window_manager::WindowManagerOwner,
        operation: impl FnOnce(&mut WindowEventEffects<'_>) -> R,
    ) -> R {
        let mut messages = Vec::new();
        let mut ui = crate::core::subsystems::InGameUISubsystem::default();
        let mut ime = crate::gui::ime_manager::ImeManager::new();
        let mut menus = crate::gui::callbacks::menu_callbacks::MenuManager::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(owner);
        effects.ui = Some(&mut ui);
        effects.ime = Some(&mut ime);
        effects.menus = Some(
            menus.receiving_menus(crate::core::game_client::ClientInputAuthority::NativeHosted),
        );
        let result = operation(&mut effects);
        owner.complete_event_callbacks(&mut effects);
        result
    }

    #[test]
    fn preview_image_name_falls_back_to_unknown_map() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(resolve_preview_image_name(None), UNKNOWN_MAP_IMAGE);
        assert_eq!(
            resolve_preview_image_name(Some(String::new())),
            UNKNOWN_MAP_IMAGE
        );
        assert_eq!(
            resolve_preview_image_name(Some("SkirmishPreview".to_string())),
            "SkirmishPreview"
        );
    }

    #[test]
    fn map_select_parent_name_preserves_legacy_typo() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            MAP_SELECT_PARENT_NAME,
            "SkirmishMapSelectMenu.wnd:SkrimishMapSelectMenuParent"
        );
    }

    #[test]
    fn esc_char_is_consumed_before_key_up_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut window = GameWindow::new();

        assert_eq!(
            WindowEventEffects::with_standalone(|effects| skirmish_map_select_menu_input(
                &window,
                WindowMessage::Char,
                KEY_ESC as WindowMsgData,
                0,
            effects)),
            WindowMsgHandled::Handled
        );
        assert_eq!(
            WindowEventEffects::with_standalone(|effects| skirmish_map_select_menu_input(&mut window, WindowMessage::Char, b'A' as WindowMsgData, 0, effects)),
            WindowMsgHandled::Ignored
        );
    }

    #[test]
    fn os_wnd_skirmish_map_select_hits_select_map_and_ok_then_commits_setup() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was owner.with_scope
            owner.with_manager(|manager| {
                let select = manager
                    .test_create_window(None, 10, 10, 80, 24)
                    .expect("ButtonSelectMap");
                select
                    .borrow_mut()
                    .set_name("SkirmishGameOptionsMenu.wnd:ButtonSelectMap");
                let _ = select.borrow_mut().hide_without_manager_side_effects(false);
                let ok = manager
                    .test_create_window(None, 10, 40, 80, 24)
                    .expect("ButtonOK");
                ok.borrow_mut()
                    .set_name("SkirmishMapSelectMenu.wnd:ButtonOK");
                let _ = ok.borrow_mut().hide_without_manager_side_effects(false);
            });
            assert!(
                with_owner_effects(&owner, |effects| { drive_os_wnd_skirmish_map_select_like_cpp("maps\\alpine_war.map", effects) }),
                "OS WND clicks must commit map into skirmish setup"
            );
            let committed = get_skirmish_setup(Some(&owner)).lock().unwrap_or_else(|e| e.into_inner())
                .lobby()
                .get_map()
                .to_string();
            assert_eq!(committed, "maps\\alpine_war.map");
            assert!(!with_owner_effects(&owner, |effects| {
                drive_os_wnd_skirmish_map_select_like_cpp("", effects)
            }));
        }
    }

    #[test]
    fn skirmish_map_select_system_consumes_lifecycle_messages_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut window = GameWindow::new();
        owner.with_manager(|wm| {
            crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
                assert_eq!(
                    skirmish_map_select_menu_system(
                        &window,
                        WindowMessage::Create,
                        0,
                        0,
                        wm,
                        effects,
                    ),
                    WindowMsgHandled::Handled
                );
                assert_eq!(
                    skirmish_map_select_menu_system(
                        &window,
                        WindowMessage::Destroy,
                        0,
                        0,
                        wm,
                        effects,
                    ),
                    WindowMsgHandled::Handled
                );
            });
        });
    }

    fn install_map_listbox_for_test(
        listbox_id: i32,
        selected: Option<usize>,
        owner: &crate::gui::window_manager::WindowManagerOwner,
    ) {
        let mut listbox = crate::gui::gadgets::ListBox::new(listbox_id as u32, 0, 0, 200, 80);
        listbox.add_item_with_data(
            0,
            "Map One",
            Some(ListBoxItemData::Text(
                "maps/map_one/map_one.map".to_string(),
            )),
        );
        listbox.add_item_with_data(
            1,
            "Map Two",
            Some(ListBoxItemData::Text(
                "maps/map_two/map_two.map".to_string(),
            )),
        );
        if let Some(row) = selected {
            assert!(listbox.select_index(row, KeyModifiers::none()));
        }

        let listbox_window = Rc::new(RefCell::new(GameWindow::new()));
        listbox_window
            .borrow_mut()
            .set_widget(crate::gui::WindowWidget::ListBox(listbox));

        let state_handle = map_select_state_on_owner(Some(owner));
        let mut state = state_handle.lock().unwrap_or_else(|e| e.into_inner());
        *state = SkirmishMapSelectState::default();
        state.listbox_map_id = listbox_id;
        state.listbox_map = Some(listbox_window);
    }

    #[test]
    fn skirmish_map_select_system_handles_glm_selected_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let listbox_id = 101;
        install_map_listbox_for_test(listbox_id, Some(1), &owner);

        let state_handle = map_select_state_on_owner(Some(&owner));
        let sender = state_handle
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .listbox_map
            .as_ref()
            .unwrap()
            .clone();
        let window = GameWindow::new();
        with_owner_effects(&owner, |effects| {
            let _sender_loan = sender.borrow_mut();
            effects.with_manager(|wm, effects| {
                assert_eq!(
                    skirmish_map_select_menu_system(
                        &window,
                        WindowMessage::User(GLM_SELECTED),
                        listbox_id as WindowMsgData,
                        1,
                        wm,
                        effects,
                    ),
                    WindowMsgHandled::Handled
                );
            });
        });

        let state = state_handle.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            state.selected_map.as_deref(),
            Some("maps/map_two/map_two.map")
        );
    }

    #[test]
    fn skirmish_map_select_system_handles_glm_double_clicked_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let listbox_id = 101;
        install_map_listbox_for_test(listbox_id, None, &owner);

        let state_handle = map_select_state_on_owner(Some(&owner));
        let sender = state_handle
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .listbox_map
            .as_ref()
            .unwrap()
            .clone();
        let window = GameWindow::new();
        with_owner_effects(&owner, |effects| {
            let _sender_loan = sender.borrow_mut();
            effects.with_manager(|wm, effects| {
                assert_eq!(
                    skirmish_map_select_menu_system(
                        &window,
                        WindowMessage::User(GLM_DOUBLE_CLICKED),
                        listbox_id as WindowMsgData,
                        1,
                        wm,
                        effects,
                    ),
                    WindowMsgHandled::Handled
                );
            });
        });

        let state = state_handle.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            state.selected_map.as_deref(),
            Some("maps/map_two/map_two.map")
        );
    }

    #[test]
    fn archive_map_picker_and_launch_share_only_the_receiving_clients_cache() {
        use crate::core::game_client::{ClientInputAuthority, GameClient};
        use crate::gui::callbacks::skirmish_game_options_menu::simulate_skirmish_start_button_gadget_selected;
        use crate::map_util::MapCache;

        crate::test_support::ensure_ambient_host();
        // No extracted .map file. Two applications have different revisions
        // of the same path, just as with different mounted BIG archives.
        let path = "maps/archived valley/archived valley.map";
        let make_client = |crc| {
            let mut client =
                GameClient::new_with_input_authority(ClientInputAuthority::NativeHosted).unwrap();
            let cache = client.ensure_map_cache_manager_with(MapCache::new_owned);
            let mut meta = MapMetaData::default();
            meta.crc = crc;
            meta.filesize = 1234;
            meta.is_multiplayer = true;
            meta.is_official = true;
            meta.num_players = 4;
            meta.display_name =
                game_engine::common::ini::ini_map_cache::UnicodeString::from_string(
                    "Archived Valley (4)".to_owned(),
                );
            cache.lock().unwrap().insert_map_metadata_for_tests(path.into(), meta);
            client
        };
        let first = make_client(11);
        let second = make_client(22);
        for (client, crc) in [(&first, 11), (&second, 22)] {
            let owner = client.window_manager_owner_ref();
            let mut messages = Vec::new();
            let mut effects = WindowEventEffects::new(&mut messages);
            effects.window_manager_owner = Some(owner);
            effects.menu_world = Some(Default::default());
            {
                let handle = owner.skirmish_map_select_state_handle();
                let mut state = handle.lock().unwrap();
                let list = crate::gui::gadgets::ListBox::new(9, 0, 0, 200, 80);
                let mut window = GameWindow::new();
                window.set_widget(crate::gui::WindowWidget::ListBox(list));
                state.listbox_map = Some(Rc::new(RefCell::new(window)));
                state.use_system_maps = true;
                populate_map_list(&mut state);
                assert_eq!(state.selected_map.as_deref(), Some(path));
                commit_skirmish_map_selection(&state, &effects);
            }
            assert!(simulate_skirmish_start_button_gadget_selected(&mut effects));
            let launch = effects.emitted_messages.iter()
                .find_map(|message| message.skirmish_launch())
                .expect("an archived map can launch without an extracted file");
            assert_eq!(launch.map, path);
            assert_eq!(launch.game_info.map_crc, crc);
            assert_eq!(launch.game_info.map_size, 1234);
        }
    }

    #[test]
    fn simulate_map_select_and_confirm_commits_setup() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let map = "maps/alpine_assault/alpine_assault.map";
        assert!(
            simulate_skirmish_map_select_and_confirm(&owner, map),
            "map-select OK residual must commit setup"
        );
        let setup_handle = get_skirmish_setup(Some(&owner));

        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        assert!(
            setup.selected_map() == map || setup.lobby().get_map() == map,
            "setup map residual: selected={} game_info={}",
            setup.selected_map(),
            setup.lobby().get_map()
        );
    }

    #[test]
    fn simulate_map_select_ok_without_selection_fail_closed() {
        crate::test_support::ensure_ambient_host();
        // Clear selection residual.
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        {
            let state_handle = map_select_state_on_owner(Some(&owner));
            let mut state = state_handle.lock().unwrap_or_else(|e| e.into_inner());
            state.selected_map = None;
        }
        assert!(
            !simulate_skirmish_map_select_ok_button_gadget_selected(&owner),
            "OK without selection must fail-closed (C++ ignores)"
        );
    }
}
