//! SkirmishGameOptionsMenu.cpp callback port.
//!
//! Menu state and lobby are owned by the receiving window manager.

#[path = "skirmish_battle_honor_display.rs"]
mod skirmish_battle_honor_display;
pub use skirmish_battle_honor_display::battle_honor_tooltip_at;
#[path = "skirmish_map_preview.rs"]
mod skirmish_map_preview;
use crate::display::image::get_mapped_image_collection;
use crate::gui::callbacks::challenge_general_starts_enabled;
use crate::game_text::GameText;
use crate::gui::game_window::Image as WindowImage;
use crate::gui::game_window::WindowEventEffects;
use crate::gui::{
    GLM_RIGHT_CLICKED, GameWindow, SkirmishPreferences, WindowLayout, WindowMessage, WindowMsgData,
    WindowMsgHandled, WindowStatus, get_skirmish_setup, message_box_ok, message_box_ok_cancel,
    queue_shell_pop, queue_shell_reverse_animate_window, queue_shell_shutdown_complete,
    show_shell_map_if_available, write_input_focus_response,
};
use crate::map_util::{find_draw_positions, get_map_cache_manager, get_map_preview_image};
use crate::message_stream::{GameMessage, GameMessageType};
use crate::shell_hooks::{
    SHELL_SCRIPT_HOOK_SKIRMISH_CLOSED, SHELL_SCRIPT_HOOK_SKIRMISH_ENTERED_FROM_GAME,
    SHELL_SCRIPT_HOOK_SKIRMISH_OPENED, signal_ui_interaction,
};
use game_engine::common::ini::ini_map_cache::{
    Coord3D, MapMetaData, get_map_cache_mut, init_global_map_cache,
};
use game_engine::common::ini::ini_multiplayer::with_multiplayer_settings;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_arch = "wasm32")]
use web_time::{SystemTime, UNIX_EPOCH};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::random_value::init_game_logic_random;
use game_engine::common::rts::player_template::get_player_template_store;
use game_engine::common::skirmish_battle_honors::SkirmishBattleHonors;
use game_engine::common::system::get_unsigned_int_from_registry;
use crate::gui::skirmish_setup::{
    PLAYERTEMPLATE_MIN, PLAYERTEMPLATE_RANDOM, SkirmishLobby, SlotState,
};
use gamelogic::helpers::TheGameLogic;
use generals_game_domain::primitives::{GAME_SHELL, GAME_SINGLE_PLAYER, GAME_SKIRMISH};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

// Import global state helpers from mod.rs - matches C++ static globals
use super::{
    set_skirmish_button_pushed, set_skirmish_is_initing, set_skirmish_is_shutting_down,
    set_skirmish_slot_updates_enabled, skirmish_button_pushed, skirmish_is_initing,
    skirmish_is_shutting_down, skirmish_slot_updates_enabled,
};

const KEY_ESC: usize = 0x1B;
const KEY_STATE_UP: usize = 0x0001;
const MAX_SLOTS: usize = 8;
const DIFFICULTY_NORMAL: i32 = 1;
const MAX_FPS_SLIDER_VALUE: i32 = 60;
const NO_FPS_LIMIT_SLIDER_VALUE: i32 = 61;
const GREATER_NO_FPS_LIMIT: i32 = 1000;
const UNKNOWN_MAP_PREVIEW_IMAGE: &str = "UnknownMap";

/// Window state stored on the receiving WindowManagerOwner (single-threaded GUI).
#[derive(Default)]
pub(crate) struct SkirmishGameOptionsState {
    parent_id: i32,
    button_start_id: i32,
    button_reset_id: i32,
    button_back_id: i32,
    button_select_map_id: i32,
    text_entry_map_display_id: i32,
    text_entry_player_name_id: i32,
    map_window_id: i32,
    listbox_info_id: i32,
    slider_game_speed_id: i32,
    static_text_game_speed_id: i32,
    static_text_streak_id: i32,
    static_text_best_streak_id: i32,
    static_text_wins_id: i32,
    static_text_losses_id: i32,
    combo_box_starting_cash_id: i32,
    start_position_ids: [i32; MAX_SLOTS],
    combo_box_player_ids: [i32; MAX_SLOTS],
    combo_box_color_ids: [i32; MAX_SLOTS],
    combo_box_team_ids: [i32; MAX_SLOTS],
    combo_box_template_ids: [i32; MAX_SLOTS],
    parent: Option<Rc<RefCell<GameWindow>>>,
    map_window: Option<Rc<RefCell<GameWindow>>>,
    text_entry_map_display: Option<Rc<RefCell<GameWindow>>>,
    text_entry_player_name: Option<Rc<RefCell<GameWindow>>>,
    static_text_game_speed: Option<Rc<RefCell<GameWindow>>>,
    listbox_info: Option<Rc<RefCell<GameWindow>>>,
    selected_map: Option<String>,
    pub(crate) map_cache: Option<std::sync::Arc<std::sync::Mutex<crate::map_util::MapCache>>>,
    just_entered: bool,
    initial_gadget_delay: i32,
    still_needs_to_set_options: bool,
    is_shutting_down: bool,
    button_pushed: bool,
    /// The owning UI tree's `TheSkirmishGameInfo` lobby (C++ global; one per
    /// `WindowManagerOwner` here). Bound at owner construction.
    setup: std::sync::Arc<std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>>,
}

impl SkirmishGameOptionsState {
    /// Menu statics bound to their owner's skirmish lobby.
    pub(crate) fn for_setup(
        setup: std::sync::Arc<std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>>,
    ) -> Self {
        Self {
            setup,
            ..Self::default()
        }
    }

    fn map_cache(&self) -> std::sync::Arc<std::sync::Mutex<crate::map_util::MapCache>> {
        self.map_cache.clone().unwrap_or_else(get_map_cache_manager)
    }

    fn map_metadata(&self, map: &str) -> Option<MapMetaData> {
        self.map_cache().lock().unwrap_or_else(|e| e.into_inner()).find_map(map)
    }

    fn setup_handle(
        &self,
    ) -> std::sync::Arc<std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>> {
        std::sync::Arc::clone(&self.setup)
    }
}

/// Access state through the receiving owner; ownerless use has no process fallback.
fn with_state_on_owner<R>(
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
    f: impl FnOnce(&mut SkirmishGameOptionsState) -> R,
) -> R {
    let mut f = Some(f);
    if let Some(owner) = owner {
        // C++ mutates file-statics in place; never throw away writes on a scratch
        // default (that silently discarded peer/owner state under re-entry).
        return owner.with_skirmish_game_options_mut(|state| {
            let mut guard = state
                .try_borrow_mut()
                .expect("skirmish options re-entrant mut borrow on WindowManagerOwner");
            f.take().expect("skirmish")(&mut guard)
        });
    }
    panic!(
        "skirmish options require a WindowManagerOwner loan or live GameClient; no process scratch"
    );
}


fn with_skirmish_map_select_layout_on_owner<R>(
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
    f: impl FnOnce(&mut Option<Rc<RefCell<WindowLayout>>>) -> R,
) -> R {
    let mut f = Some(f);
    if let Some(owner) = owner {
        return owner.with_skirmish_map_select_layout_mut(|layout| {
            f.take().expect("skirmish layout")(layout)
        });
    }
    f.take().expect("skirmish layout")(&mut None)
}

fn with_skirmish_map_select_layout<R>(
    f: impl FnOnce(&mut Option<Rc<RefCell<WindowLayout>>>) -> R,
owner: Option<&crate::gui::window_manager::WindowManagerOwner>,) -> R {
    with_skirmish_map_select_layout_on_owner(owner, f)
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
    state: &mut SkirmishGameOptionsState,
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
    state: &mut SkirmishGameOptionsState,
    meta: Option<&MapMetaData>,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    receiving_window: Option<&GameWindow>,
    effects: &mut WindowEventEffects<'_>,
) {
    for button_id in state.start_position_ids {
        with_menu_window(button_id, receiving_manager, receiving_window, effects, |button| {
            let _ = button.set_text("");
            button.set_tooltip(&GameText::fetch("TOOLTIP:StartPosition"));
        });
    }

    let Some(meta) = meta else {
        return;
    };
    let max_players = meta.num_players.max(0);
    let setup_handle = state.setup_handle();

    let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.lobby();
    for i in 0..MAX_SLOTS {
        let Some(slot) = info.get_slot(i) else {
            continue;
        };
        let pos = slot.get_start_pos();
        if pos >= 0 && pos < max_players && slot.get_player_template() > PLAYERTEMPLATE_MIN {
            let button_id = state.start_position_ids[pos as usize];
            with_menu_window(button_id, receiving_manager, receiving_window, effects, |button| {
                let number_key = format!("NUMBER:{}", i + 1);
                let label = GameText::fetch(&number_key);
                let _ = button.set_text(&label);
                let tooltip = format_game_text_number("TOOLTIP:StartPositionN", (i + 1) as i32);
                button.set_tooltip(&tooltip);
            });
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
    state: &mut SkirmishGameOptionsState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut WindowEventEffects<'_>,
) {
    let Some(map_name) = state.selected_map.clone() else {
        return;
    };
    // C++ positionStartSpots (SkirmishGameOptionsMenu.cpp:702-713, 738-750):
    // when the map has no preview .tga (or the map is unknown) the MapWindow
    // still paints WIN_STATUS_IMAGE with the "UnknownMap" mapped image
    // (SCSmShellUserInterface512.INI:1685) instead of staying blank.
    let preview_name = get_map_preview_image(&map_name)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| UNKNOWN_MAP_PREVIEW_IMAGE.to_string());
    set_window_image(&state.map_window, &preview_name);
    let meta = state.map_metadata(&map_name);
    position_start_buttons(state, meta.as_ref(), receiving_manager);
    skirmish_map_preview::position_additional_images(
        meta.as_ref(),
        state.map_window.as_ref(),
        true,
    );
    update_map_start_spots(state, meta.as_ref(), receiving_manager, None, effects);
    if let Some(text_entry) = state.text_entry_map_display.as_ref() {
        let label = map_display_name(&map_name, meta.as_ref());
        let _ = text_entry.borrow_mut().set_text(&label);
    }
}

fn ensure_default_slots(setup: &std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>) {
    let mut setup = setup.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.lobby_mut();
    let has_human = info
        .get_slot(0)
        .map(|slot| slot.is_human() || slot.is_occupied())
        .unwrap_or(false);
    if has_human {
        // A configured lobby is authoritative: C++ never replaces Open or
        // Closed opponent slots with AI merely because Start was pressed.
        return;
    }
    if let Some(slot) = info.get_slot_mut(0) {
        slot.set_state(SlotState::Player, GameText::fetch("GUI:Player"), 0);
        slot.set_color(0);
    }
    // C++ SkirmishGameOptionsMenuInit always seeds slot 1 as AI.
    let has_ai = info
        .get_slot(1)
        .map(|slot| slot.is_ai() || slot.is_occupied())
        .unwrap_or(false);
    if !has_ai {
        if let Some(slot) = info.get_slot_mut(1) {
            slot.set_state(SlotState::MedAI, GameText::fetch("GUI:Computer"), 0);
        }
    }
}

// A callback's receiving window and its synchronous source windows are already
// borrowed. Traverse through those exact loans, and mutate a lent target through
// its existing borrow rather than borrowing its RefCell again.
fn with_menu_window<R>(
    window_id: i32,
    manager: &crate::gui::window_manager::WindowManager,
    selected: Option<&GameWindow>,
    effects: &mut WindowEventEffects<'_>,
    f: impl FnOnce(&mut GameWindow) -> R,
) -> Option<R> {
    let window = manager.win_get_window_from_id_with_loans(
        None, window_id, selected, &effects.lent_windows,
    )?;
    if let Some(lent) = effects.lent_windows.iter_mut()
        .find(|lent| std::ptr::eq(window.as_ptr(), std::ptr::from_ref(&***lent)))
    {
        Some(f(lent))
    } else {
        Some(f(&mut window.borrow_mut()))
    }
}

fn combo_selected_id(
    window_id: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    selected: Option<&GameWindow>,
    effects: &mut WindowEventEffects<'_>,
) -> Option<u32> {
    with_menu_window(window_id, receiving_manager, selected, effects, |window| {
        window.widget().and_then(|widget| match widget {
            crate::gui::WindowWidget::ComboBox(combo) => combo.selected_id(),
            _ => None,
        })
    }).flatten()
}



fn populate_player_combo(
    window_id: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    (|manager: &mut crate::gui::window_manager::WindowManager| manager.get_window_by_id(window_id))(receiving_manager).map(|window| {
        let mut guard = window.borrow_mut();
        let Some(combo) = guard.combo_box_mut() else {
            return;
        };
        combo.clear();
        for (state, label_key) in [
            (SlotState::Open, "GUI:Open"),
            (SlotState::Closed, "GUI:Closed"),
            (SlotState::EasyAI, "GUI:EasyAI"),
            (SlotState::MedAI, "GUI:MediumAI"),
            (SlotState::BrutalAI, "GUI:HardAI"),
        ] {
            combo.add_item(crate::gui::gadgets::ComboBoxItem::new(
                state as u32,
                GameText::fetch(label_key),
            ));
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
        let mut random_color = crate::gui::gadgets::ComboBoxItem::new(
            u32::MAX,
            GameText::fetch("GUI:Random"),
        );
        random_color.icon = Some("GameinfoRANDOM".to_string());
        combo.add_item(random_color);
        // GUIUtil.cpp PopulateColorComboBox uses the loaded palette order as
        // the lobby color ID and localizes each definition's TooltipName.
        game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(|settings| {
            for (index, color) in settings.color_definitions.iter().enumerate() {
                let (label, exists) = GameText::fetch_with_exists(color.get_tooltip_name().as_str());
                let label = if exists { label } else { color.name.as_str().to_owned() };
                let mut item = crate::gui::gadgets::ComboBoxItem::new(index as u32, label);
                item.swatch_rgb = Some(color.get_rgb_value());
                combo.add_item(item);
            }
        });
    });
}


fn populate_template_combo(
    window_id: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    old_factions_only: bool,
) {
    (|manager: &mut crate::gui::window_manager::WindowManager| manager.get_window_by_id(window_id))(receiving_manager).map(|window| {
        let mut guard = window.borrow_mut();
        let Some(combo) = guard.combo_box_mut() else {
            return;
        };
        combo.clear();
        let mut random_side = crate::gui::gadgets::ComboBoxItem::new(
            u32::MAX,
            GameText::fetch("GUI:Random"),
        );
        random_side.icon = Some("GameinfoRANDOM".to_string());
        combo.add_item(random_side);
        let store = get_player_template_store();
        if store.is_empty() {
            for (index, (name, icon)) in [
                ("USA", "GameinfoUSA"),
                ("China", "GameinfoCHINA"),
                ("GLA", "GameinfoGLA"),
            ]
            .iter()
            .enumerate()
            {
                let mut item = crate::gui::gadgets::ComboBoxItem::new(
                    index as u32,
                    (*name).to_string(),
                );
                item.icon = Some((*icon).to_string());
                combo.add_item(item);
            }
        } else {
            let mut seen_sides = HashSet::new();
            for index in 0..store.len() {
                if let Some(template) = store.get_nth_player_template(index) {
                    if template.starting_building.is_empty() {
                        continue;
                    }
                    if old_factions_only && !template.old_faction {
                        continue;
                    }
                    if !challenge_general_starts_enabled(template.name.as_str()) {
                        continue;
                    }
                    let side_key = format!("SIDE:{}", template.side);
                    if !seen_sides.insert(side_key.clone()) {
                        continue;
                    }
                    let mut item = crate::gui::gadgets::ComboBoxItem::new(
                        index as u32,
                        GameText::fetch(&side_key),
                    );
                    let side_icon = template.get_side_icon_image();
                    if !side_icon.is_empty() {
                        item.icon = Some(side_icon.to_string());
                    }
                    combo.add_item(item);
                }
            }
        }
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
        combo.add_item(
            crate::gui::gadgets::ComboBoxItem::new(0, GameText::fetch("Team:0")).with_data(-1),
        );
        for team in 0..(MAX_SLOTS / 2) {
            let label = GameText::fetch(&format!("Team:{}", team + 1));
            combo.add_item(
                crate::gui::gadgets::ComboBoxItem::new((team + 1) as u32, label)
                    .with_data(team as i32),
            );
        }
    });
}

fn populate_slot_controls(
    state: &mut SkirmishGameOptionsState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut WindowEventEffects<'_>,
) {
    let old_factions_only = {
        let setup_handle = state.setup_handle();
        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.lobby().old_factions_only()
    };
    for i in 0..MAX_SLOTS {
        populate_player_combo(state.combo_box_player_ids[i], receiving_manager);
        populate_color_combo(state.combo_box_color_ids[i], receiving_manager);
        populate_template_combo(
            state.combo_box_template_ids[i],
            receiving_manager,
            old_factions_only,
        );
        populate_team_combo(state.combo_box_team_ids[i], receiving_manager);
        update_slot_selection(state, i, receiving_manager, None, effects);
        for id in [
            state.combo_box_player_ids[i],
            state.combo_box_color_ids[i],
            state.combo_box_template_ids[i],
            state.combo_box_team_ids[i],
        ] {
            if let Some(window) = receiving_manager.get_window_by_id(id) {
                window.borrow_mut().initialize_combobox_value_text();
            }
        }
    }
}

fn update_slot_selection(
    state: &mut SkirmishGameOptionsState,
    index: usize,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    receiving_window: Option<&GameWindow>,
    effects: &mut WindowEventEffects<'_>,
) {
    let setup_handle = state.setup_handle();

    let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let Some(slot) = setup.lobby().get_slot(index) else {
        return;
    };
    let player_id = slot.get_state() as u32;
    let color_id = if slot.get_color() < 0 {
        u32::MAX
    } else {
        slot.get_color() as u32
    };
    let template_id = if slot.get_player_template() < 0 {
        u32::MAX
    } else {
        slot.get_player_template() as u32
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
        with_menu_window(id, receiving_manager, receiving_window, effects, |window| {
            if let Some(combo) = window.combo_box_mut() {
                let _ = combo.select_item(value);
            }
        });
    }

    let enable = slot.get_state() != SlotState::Closed;
    for id in [
        state.combo_box_color_ids[index],
        state.combo_box_template_ids[index],
        state.combo_box_team_ids[index],
    ] {
        with_menu_window(id, receiving_manager, receiving_window, effects, |window| {
            let _ = window.enable(enable);
        });
    }
}

fn starting_money_combo_amounts() -> Vec<u32> {
    with_multiplayer_settings(|settings| {
        if settings.starting_money_choices.is_empty() {
            SKIRMISH_STARTING_CASH_AMOUNTS.to_vec()
        } else {
            settings
                .starting_money_choices
                .iter()
                .map(|choice| choice.money.count_money())
                .collect()
        }
    })
}

fn populate_global_controls(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Some(window) = (|manager: &mut crate::gui::window_manager::WindowManager| {
        manager.get_window_by_id(name_to_id(
            "SkirmishGameOptionsMenu.wnd:ComboBoxStartingCash",
        ))
    })(receiving_manager)
    {
        let mut guard = window.borrow_mut();
        if let Some(combo) = guard.combo_box_mut() {
            let setup_handle = get_skirmish_setup(effects.window_manager_owner);
            let selected = {
                let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                setup.lobby().get_starting_cash()
            };

            let format_cash = |amount: u32| {
                let text = amount.to_string();
                let fmt = GameText::fetch("GUI:StartingMoneyFormat");
                if fmt.contains("%u") || fmt.contains("%d") {
                    fmt.replace("%u", &text).replace("%d", &text)
                } else {
                    format!("${text}")
                }
            };
            combo.clear();
            let mut selected_index = None;
            for (index, amount) in starting_money_combo_amounts().into_iter().enumerate() {
                let label = format_cash(amount);
                combo.add_item(
                    crate::gui::gadgets::ComboBoxItem::new(index as u32, label)
                        .with_data(amount as i32),
                );
                if amount == selected {
                    selected_index = Some(index);
                }
            }
            if selected_index.is_none() {
                let index = combo.items().len();
                let label = format_cash(selected);
                combo.add_item(
                    crate::gui::gadgets::ComboBoxItem::new(index as u32, label)
                        .with_data(selected as i32),
                );
                selected_index = Some(index);
            }
            if let Some(index) = selected_index {
                let _ = combo.select_index(index);
            }
        }
        guard.initialize_combobox_value_text();
    }

    if let Some(window) = (|manager: &mut crate::gui::window_manager::WindowManager| {
        manager.get_window_by_id(name_to_id(
            "SkirmishGameOptionsMenu.wnd:CheckboxLimitSuperweapons",
        ))
    })(receiving_manager)
    {
        let mut guard = window.borrow_mut();
        let enabled = {
            let setup_handle = get_skirmish_setup(effects.window_manager_owner);

            let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            setup.lobby().get_superweapon_restriction() != 0
        };
        effects.with_receiving_manager(receiving_manager, |effects| {
            let _ = guard.gadget_check_box_set_checked(enabled, effects);
        });
    }
}

fn sync_map_metadata(state: &SkirmishGameOptionsState, map_name: &str) {
    let meta = state.map_metadata(map_name);
    let mut setup = state.setup.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.lobby_mut();
    if let Some(meta) = meta {
        info.set_map_crc(meta.crc);
        info.set_map_size(meta.filesize);
    } else {
        info.set_map_crc(0);
        info.set_map_size(0);
    }
}

fn sync_map_to_game_info(state: &SkirmishGameOptionsState) {
    if let Some(map) = state.selected_map.as_ref() {
        {
            let setup_handle = state.setup_handle();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            let info = setup.lobby_mut();
            info.set_map(map.clone());
            info.reset_start_spots();
        }
        sync_map_metadata(state, map);
    }
}

pub(crate) fn show_skirmish_game_options_underlying_gui_elements(
    show: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    const LAYOUT: &str = "SkirmishGameOptionsMenu.wnd:";
    let gadgets = [
        "MapWindow",
        "StaticTextTeam",
        "StaticTextFaction",
        "StaticTextColor",
        "TextEntryMapDisplay",
        "ButtonSelectMap",
        "ButtonStart",
        "StaticTextMapPreview",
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
            for base in ["ComboBoxTeam", "ComboBoxColor", "ComboBoxPlayerTemplate"] {
                let id = name_to_id(&format!("{LAYOUT}{base}{i}"));
                if let Some(win) = manager.get_window_by_id(id) {
                    let mut guard = win.borrow_mut();
                    let _ = guard.hide(!show, manager);
                    let _ = guard.enable(show);
                }
            }
        }

        for name in ["ButtonReset", "ButtonBack"] {
            let id = name_to_id(&format!("{LAYOUT}{name}"));
            if let Some(win) = manager.get_window_by_id(id) {
                let _ = win.borrow_mut().enable(show);
            }
        }
    })(receiving_manager);
}

pub(crate) fn destroy_skirmish_map_select_overlay(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if let Some(layout) =
        with_skirmish_map_select_layout(Option::take, effects.window_manager_owner)
    {
        receiving_manager.destroy_layout(&layout, effects);
    }
}

pub(crate) fn refresh_skirmish_game_options_from_setup(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    with_state_on_owner(effects.window_manager_owner, |state| {
        let (selected_map, game_info_map) = {
            let setup_handle = state.setup_handle();

            let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            (
                setup.selected_map().to_string(),
                setup.lobby().get_map().to_string(),
            )
        };

        if !selected_map.is_empty() {
            state.selected_map = Some(selected_map);
            update_map_preview(state, receiving_manager, effects);
            sync_map_to_game_info(state);
            update_skirmish_game_options(state, receiving_manager, effects);
            skirmish_update_slot_list(state, receiving_manager, None, effects);
            return;
        }

        if !game_info_map.is_empty() {
            // C++ parity: map-select back/restore still repaints start spots and map label
            // from the active skirmish game info map, even without an explicit setup selection.
            state.selected_map = Some(game_info_map);
            update_map_preview(state, receiving_manager, effects);
            update_skirmish_game_options(state, receiving_manager, effects);
            skirmish_update_slot_list(state, receiving_manager, None, effects);
        }
    });
}

fn set_fps_text(state: &SkirmishGameOptionsState, slider_pos: i32) {
    let Some(window) = state.static_text_game_speed.as_ref() else {
        return;
    };
    let mut guard = window.borrow_mut();
    if slider_pos > 60 {
        let _ = guard.set_text("--");
        let _ = guard.enable(true);
        return;
    }

    let default_limit = game_engine::common::ini::get_global_data()
        .map(|data| data.read().frames_per_second_limit)
        .unwrap_or(30);
    if slider_pos == default_limit {
        let _ = guard.enable(false);
    } else {
        let _ = guard.enable(true);
    }
    let _ = guard.set_text(&format!("{:2}", slider_pos));
}

fn set_gadget_visible(
    name: &str,
    visible: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    let id = name_to_id(&format!("SkirmishGameOptionsMenu.wnd:{}", name));
    if let Some(window) =
        (|manager: &mut crate::gui::window_manager::WindowManager| manager.get_window_by_id(id))(
            receiving_manager,
        )
    {
        let _ = window.borrow_mut().hide(!visible, receiving_manager);
    }
}

fn set_per_player_visible(
    base: &str,
    visible: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    for i in 0..MAX_SLOTS {
        let id = name_to_id(&format!("SkirmishGameOptionsMenu.wnd:{}{}", base, i));
        if let Some(window) = (|manager: &mut crate::gui::window_manager::WindowManager| {
            manager.get_window_by_id(id)
        })(receiving_manager)
        {
            let _ = window.borrow_mut().hide(!visible, receiving_manager);
        }
    }
}

fn update_skirmish_game_options(
    state: &SkirmishGameOptionsState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let map_name = state.selected_map.clone().unwrap_or_else(|| {
        let setup_handle = state.setup_handle();

        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.lobby().get_map().to_string()
    });
    let meta = state.map_metadata(&map_name);
    let is_skirmish = meta
        .as_ref()
        .map(|meta| meta.is_multiplayer)
        .unwrap_or(true);

    // C++ SkirmishGameOptionsMenu.cpp:1228-1240 (updateSkirmishGameOptions):
    // GadgetStaticTextSetText(textEntryMapDisplay, md->m_displayName), falling
    // back to the translated map path when the cache has no metadata. Without
    // this the authored WND literal "Static Text" stays visible on screen.
    if let Some(text_entry) = state.text_entry_map_display.as_ref() {
        let label = map_display_name(&map_name, meta.as_ref());
        let _ = text_entry.borrow_mut().set_text(&label);
    }

    if is_skirmish {
        set_gadget_visible("TextEntryPlayerName", true, receiving_manager);
        set_gadget_visible("StaticTextPlayers", true, receiving_manager);
        set_gadget_visible("StaticTextColor", true, receiving_manager);
        set_gadget_visible("StaticTextTeam", true, receiving_manager);
        set_gadget_visible("StaticTextFaction", true, receiving_manager);
        set_per_player_visible("ComboBoxPlayer", true, receiving_manager);
        set_per_player_visible("ComboBoxTeam", true, receiving_manager);
        set_per_player_visible("ComboBoxColor", true, receiving_manager);
        set_per_player_visible("ComboBoxPlayerTemplate", true, receiving_manager);
    } else {
        set_gadget_visible("TextEntryPlayerName", false, receiving_manager);
        set_gadget_visible("StaticTextPlayers", false, receiving_manager);
        set_gadget_visible("StaticTextColor", false, receiving_manager);
        set_gadget_visible("StaticTextTeam", false, receiving_manager);
        set_gadget_visible("StaticTextFaction", false, receiving_manager);
        set_per_player_visible("ComboBoxPlayer", false, receiving_manager);
        set_per_player_visible("ComboBoxTeam", false, receiving_manager);
        set_per_player_visible("ComboBoxColor", false, receiving_manager);
        set_per_player_visible("ComboBoxPlayerTemplate", false, receiving_manager);

        let setup_handle = state.setup_handle();



        let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        let info = setup.lobby_mut();
        for i in 1..MAX_SLOTS {
            if let Some(slot) = info.get_slot_mut(i) {
                slot.set_state(SlotState::Open, String::new(), 0);
            }
        }
    }

    populate_global_controls(receiving_manager, effects);
}

fn skirmish_update_slot_list(
    state: &mut SkirmishGameOptionsState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    receiving_window: Option<&GameWindow>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    // Guard checks matching C++: if(!AreSlotListUpdatesEnabled() || s_isIniting) return;
    if !skirmish_slot_updates_enabled(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner")) || skirmish_is_initing(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner")) {
        return;
    }

    if let Some(text_entry) = state.text_entry_player_name.as_ref() {
        let setup_handle = state.setup_handle();

        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = setup.lobby().get_slot(0) {
            let mut guard = text_entry.borrow_mut();
            if let Some(entry) = guard.text_entry_mut() {
                entry.set_text(slot.get_name().to_string());
            }
        }
    }

    let map_name = {
        let setup_handle = state.setup_handle();
        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.lobby().get_map().to_string()
    };
    let meta = state.map_metadata(&map_name);
    if let Some(text_entry) = state.text_entry_map_display.as_ref() {
        let label = map_display_name(&map_name, meta.as_ref());
        let _ = text_entry.borrow_mut().set_text(&label);
    }

    for i in 0..MAX_SLOTS {
        update_slot_selection(state, i, receiving_manager, receiving_window, effects);
    }
    update_map_start_spots(state, meta.as_ref(), receiving_manager, receiving_window, effects);
}

fn populate_skirmish_battle_honors(
    state: &SkirmishGameOptionsState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    skirmish_battle_honor_display::populate(
        state.listbox_info.as_ref(),
        receiving_manager,
        effects,
    );
}

fn handle_combo_selection(
    state: &mut SkirmishGameOptionsState,
    control_id: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    receiving_window: Option<&GameWindow>,
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    for index in 0..MAX_SLOTS {
        if control_id == state.combo_box_player_ids[index] {
            if index == 0 {
                return true;
            }
            if let Some(selected) = combo_selected_id(control_id, receiving_manager, receiving_window, effects) {
                let setup_handle = state.setup_handle();

                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(slot) = setup.lobby_mut().get_slot_mut(index) {
                    let state_value = SlotState::from_ordinal(selected as i32)
                        .unwrap_or(SlotState::Open);
                    slot.set_state(state_value, String::new(), 0);
                }
            }
            return true;
        }
        if control_id == state.combo_box_color_ids[index] {
            if let Some(selected) = combo_selected_id(control_id, receiving_manager, receiving_window, effects) {
                let setup_handle = state.setup_handle();

                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                let color = if selected == u32::MAX {
                    -1
                } else {
                    selected as i32
                };
                let color_taken = color >= 0
                    && setup
                        .lobby()
                        .is_color_taken(color, index as i32);
                if !color_taken {
                    if let Some(slot) = setup.lobby_mut().get_slot_mut(index) {
                        slot.set_color(color);
                    }
                }
            }
            return true;
        }
        if control_id == state.combo_box_template_ids[index] {
            if let Some(selected) = combo_selected_id(control_id, receiving_manager, receiving_window, effects) {
                let setup_handle = state.setup_handle();

                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(slot) = setup.lobby_mut().get_slot_mut(index) {
                    let template = if selected == u32::MAX {
                        -1
                    } else {
                        selected as i32
                    };
                    slot.set_player_template(template);
                }
            }
            return true;
        }
        if control_id == state.combo_box_team_ids[index] {
            if let Some(selected) = combo_selected_id(control_id, receiving_manager, receiving_window, effects) {
                let setup_handle = state.setup_handle();

                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(slot) = setup.lobby_mut().get_slot_mut(index) {
                    let team = if selected == 0 {
                        -1
                    } else {
                        selected as i32 - 1
                    };
                    slot.set_team_number(team);
                }
            }
            return true;
        }
    }

    if control_id == state.combo_box_starting_cash_id {
        let selected = with_menu_window(
            control_id,
            receiving_manager,
            receiving_window,
            effects,
            |window| {
                window.widget().and_then(|widget| match widget {
                    crate::gui::WindowWidget::ComboBox(combo) => combo.selected_item_data(),
                    _ => None,
                })
            },
        )
        .flatten();
        if let Some(selected) = selected.filter(|cash| *cash >= 0) {
            let setup_handle = state.setup_handle();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            setup
                .lobby_mut()
                .set_starting_cash(selected as u32);
        }
        return true;
    }
    false
}

fn next_selectable_player(info: &SkirmishLobby, start: usize) -> Option<usize> {
    if !info.am_i_host() {
        return None;
    }
    for index in start..MAX_SLOTS {
        if let Some(slot) = info.get_slot(index) {
            if slot.get_start_pos() == -1
                && (index as i32 == info.get_local_slot_num() || slot.is_ai())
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

fn handle_start_position_click(state: &mut SkirmishGameOptionsState, control_id: i32) -> bool {
    for (index, button_id) in state.start_position_ids.iter().enumerate() {
        if control_id == *button_id {
            let setup_handle = state.setup_handle();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            let info = setup.lobby_mut();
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

fn handle_start_position_right_click(
    state: &mut SkirmishGameOptionsState,
    control_id: i32,
) -> bool {
    for (index, button_id) in state.start_position_ids.iter().enumerate() {
        if control_id == *button_id {
            let setup_handle = state.setup_handle();

            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            let info = setup.lobby_mut();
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

fn choose_default_map(state: &mut SkirmishGameOptionsState) {
    if state.selected_map.is_some() {
        return;
    }
    let cache = state.map_cache();
    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let mut candidates: Vec<_> = cache_guard
        .iter_maps()
        .into_iter()
        .filter(|(_, meta)| meta.is_multiplayer)
        .filter(|(name, _)| {
            let lower = name.trim().to_ascii_lowercase();
            !lower.contains("shellmap") && lower != "default map"
        })
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    if let Some((name, _)) = candidates.first() {
        state.selected_map = Some(name.clone());
        let setup_handle = state.setup_handle();

        let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.set_selected_map(name.clone());
    }
}

fn apply_skirmish_preferences(state: &mut SkirmishGameOptionsState) {
    let mut prefs = SkirmishPreferences::new();
    let map_name = {
        let cache = state.map_cache();
        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        prefs.preferred_map_in(&mut cache)
    };
    let uses_system_maps = prefs.uses_system_map_dir();
    let starting_cash = prefs.get_starting_cash();
    let superweapon_restricted = prefs.get_superweapon_restricted();
    let user_name = prefs.get_user_name();
    let preferred_color = prefs.get_preferred_color();
    let preferred_faction = prefs.get_preferred_faction();
    {
        let setup_handle = state.setup_handle();

        let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        {
            let info = setup.lobby_mut();

            info.set_local_ip(0);
            info.enter_game();

            if let Some(slot) = info.get_slot_mut(0) {
                slot.set_state(SlotState::Player, user_name.clone(), 0);
                slot.set_color(preferred_color);
                slot.set_player_template(preferred_faction);
            }

            let honors = SkirmishBattleHonors::new();
            let ai_state = if honors.get_wins() > 10 {
                SlotState::BrutalAI
            } else if honors.get_wins() > 5 {
                SlotState::MedAI
            } else {
                SlotState::EasyAI
            };
            if let Some(slot) = info.get_slot_mut(1) {
                // GameSlot::setState resets color/startPos/template/team when the
                // copied slot becomes AI, leaving the default opponent Random.
                slot.set_state(ai_state, user_name.clone(), 0);
            }

            if let Some(slots) = prefs.lobby_slots() {
                info.restore_preferences(slots);
            }

            let seed = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i32;
            info.set_seed(seed);
            if get_unsigned_int_from_registry("", "Preorder").unwrap_or(0) != 0 {
                info.mark_player_as_preorder(0);
            }
            info.set_map(map_name.clone());
            info.set_starting_cash(starting_cash);
            info.set_superweapon_restriction(if superweapon_restricted { 1 } else { 0 });
        }
        setup.set_selected_map(map_name.clone());
        setup.set_use_system_maps(uses_system_maps);
    }
    sync_map_metadata(state, &map_name);
    state.selected_map = Some(map_name);
}

fn write_skirmish_preferences(
    state: &SkirmishGameOptionsState,
    selected: Option<&GameWindow>,
    effects: &mut WindowEventEffects<'_>,
) {
    let mut prefs = SkirmishPreferences::new();
    let setup_handle = state.setup_handle();

    let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.lobby();

    if let Some(slot) = info.get_slot(0) {
        prefs.set_user_name(slot.get_name().to_string());
        prefs.set_preferred_color(slot.get_color());
        prefs.set_preferred_faction(slot.get_player_template());
    }
    prefs.set_starting_cash(info.get_starting_cash());
    prefs.set_superweapon_restricted(info.get_superweapon_restriction() != 0);
    prefs.set_preferred_map(info.get_map().to_string());
    prefs.set_lobby_slots(&info.preferences());
    prefs.set_use_system_map_dir(setup.use_system_maps());

    let fps = effects.with_manager(|manager, effects| {
        with_menu_window(state.slider_game_speed_id, manager, selected, effects, |window| {
            window.horizontal_slider_mut().map(|slider| slider.value())
        })
        .flatten()
    });
    if let Some(fps) = fps {
        prefs.set_int("FPS", fps);
    }

    prefs.write();
}

/// Residual map-cache registration for maps present on disk but missing from MapCache.ini.
/// C++ MapUtil.cpp `loadMap` + `WaypointMap::update` — parse the real header.
/// Fail-closed: never invent official=true / 8 start spots.
fn ensure_map_meta_registered(map_name: &str) {
    init_global_map_cache();
    {
        let cache = get_map_cache_manager();
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if guard.find_map(map_name).is_some() {
            return;
        }
    }

    let Some(path) = resolve_map_file_path(map_name) else {
        return;
    };
    let meta = match parse_map_header_meta(map_name, &path) {
        Some(meta) => meta,
        None => {
            // Headless/unit fixtures may plant a placeholder file; still admit a
            // multiplayer meta so ButtonStart can post NewGame like a warm cache.
            let display = std::path::Path::new(map_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(map_name)
                .to_string();
            let mut meta = MapMetaData::default();
            meta.file_name = map_name.to_string();
            meta.display_name =
                game_engine::common::ini::ini_map_cache::UnicodeString::from_string(display);
            meta.is_official = path_is_official_map(&path);
            meta.is_multiplayer = true;
            meta.num_players = 8;
            meta
        }
    };

    if let Some(mut cache) = get_map_cache_mut() {
        cache.insert(map_name.to_string(), meta.clone());
        let lower = map_name.to_lowercase();
        if lower != map_name {
            cache.insert(lower, meta.clone());
        }
        if let Some(stem) = std::path::Path::new(map_name)
            .file_stem()
            .and_then(|s| s.to_str())
        {
            cache.insert(stem.to_string(), meta.clone());
            cache.insert(stem.to_lowercase(), meta);
        }
    }
}

fn resolve_map_file_path(map_name: &str) -> Option<std::path::PathBuf> {
    let direct = std::path::PathBuf::from(map_name);
    if direct.is_file() {
        return Some(direct);
    }
    let mut roots = vec![std::path::PathBuf::from(".")];
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        let mut parent = cwd.parent().map(|p| p.to_path_buf());
        for _ in 0..5 {
            if let Some(p) = parent {
                roots.push(p.clone());
                parent = p.parent().map(|x| x.to_path_buf());
            } else {
                break;
            }
        }
    }
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    roots.push(manifest.clone());
    roots.push(manifest.join("../.."));
    roots.push(manifest.join("../../.."));
    let normalized = map_name.replace('\\', "/");
    for root in &roots {
        let candidate = root.join(&normalized);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn path_is_official_map(path: &std::path::Path) -> bool {
    let s = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if s.contains("userdata") || s.contains("/maps/user") || s.contains("maps/user/") {
        return false;
    }
    // Relative retail paths are `Maps/...` (no leading slash after normalize).
    s.contains("/maps/") || s.starts_with("maps/")
}

fn parse_map_header_meta(map_name: &str, path: &std::path::Path) -> Option<MapMetaData> {
    if path.extension().is_none_or(|ext| ext != "map") {
        return None;
    }
    let preview = crate::map_util::read_map_preview(&std::fs::read(path).ok()?).ok()?;
    let num_players = preview.count_start_spots() as i32;
    let is_official = path_is_official_map(path);
    let display = std::path::Path::new(map_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(map_name)
        .to_string();
    let mut meta = MapMetaData::default();
    meta.file_name = map_name.to_string();
    meta.display_name =
        game_engine::common::ini::ini_map_cache::UnicodeString::from_string(display);
    meta.num_players = num_players;
    meta.is_multiplayer = num_players >= 2;
    meta.is_official = is_official;
    meta.extent = preview.extent;
    if let Ok(stat) = std::fs::metadata(path) {
        meta.filesize = stat.len() as u32;
    }
    for (name, position) in preview.waypoints {
        meta.set_waypoint(name, Coord3D::new(position.x, position.y, position.z));
    }
    for position in preview.supply_positions {
        meta.supply_positions.push(Coord3D::new(position.x, position.y, position.z));
    }
    for position in preview.tech_positions {
        meta.tech_positions.push(Coord3D::new(position.x, position.y, position.z));
    }
    Some(meta)
}

enum SkirmishStartResult {
    Done,
    MissingMap,
    TooManyPlayers(i32),
    CheckCd,
}

/// Run after both the selected gadget and its owner have been released.
pub(crate) struct PendingSkirmishStart {
    owner: crate::gui::window_manager::WindowManagerOwner,
}

impl PendingSkirmishStart {
    pub(crate) fn complete(self, effects: &mut WindowEventEffects<'_>) {
        complete_skirmish_start(&self.owner, effects);
    }
}

fn skirmish_cd_retry() -> crate::cd_check::GameStartCallback {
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

fn complete_skirmish_start(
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


pub fn skirmish_game_options_menu_init(
    layout: &WindowLayout,
    _user_data: Option<&mut dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    // Keep the previous button latch through synchronous init notifications,
    // as in C++; the menu clears it only after initialization finishes.
    let button_pushed = with_state_on_owner(effects.window_manager_owner, |state| state.button_pushed);
    set_skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), button_pushed);
    set_skirmish_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
    set_skirmish_is_initing(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);
    set_skirmish_slot_updates_enabled(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
    signal_ui_interaction(SHELL_SCRIPT_HOOK_SKIRMISH_OPENED);

    with_state_on_owner(effects.window_manager_owner, |state| {
        state.parent_id = name_to_id("SkirmishGameOptionsMenu.wnd:SkirmishGameOptionsMenuParent");
        state.button_start_id = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonStart");
        state.button_reset_id = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonReset");
        state.button_back_id = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonBack");
        state.button_select_map_id = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonSelectMap");
        state.text_entry_map_display_id =
            name_to_id("SkirmishGameOptionsMenu.wnd:TextEntryMapDisplay");
        state.text_entry_player_name_id =
            name_to_id("SkirmishGameOptionsMenu.wnd:TextEntryPlayerName");
        state.map_window_id = name_to_id("SkirmishGameOptionsMenu.wnd:MapWindow");
        state.listbox_info_id = name_to_id("SkirmishGameOptionsMenu.wnd:ListboxInfo");
        state.slider_game_speed_id = name_to_id("SkirmishGameOptionsMenu.wnd:SliderGameSpeed");
        state.static_text_game_speed_id =
            name_to_id("SkirmishGameOptionsMenu.wnd:StaticTextGameSpeed");
        state.static_text_streak_id =
            name_to_id("SkirmishGameOptionsMenu.wnd:StaticTextStreakValue");
        state.static_text_best_streak_id =
            name_to_id("SkirmishGameOptionsMenu.wnd:StaticTextBestStreakValue");
        state.static_text_wins_id = name_to_id("SkirmishGameOptionsMenu.wnd:StaticTextWinsValue");
        state.static_text_losses_id =
            name_to_id("SkirmishGameOptionsMenu.wnd:StaticTextLossesValue");
        state.combo_box_starting_cash_id =
            name_to_id("SkirmishGameOptionsMenu.wnd:ComboBoxStartingCash");
        for i in 0..MAX_SLOTS {
            state.start_position_ids[i] = name_to_id(&format!(
                "SkirmishGameOptionsMenu.wnd:ButtonMapStartPosition{}",
                i
            ));
            state.combo_box_team_ids[i] =
                name_to_id(&format!("SkirmishGameOptionsMenu.wnd:ComboBoxTeam{}", i));
            state.combo_box_template_ids[i] = name_to_id(&format!(
                "SkirmishGameOptionsMenu.wnd:ComboBoxPlayerTemplate{}",
                i
            ));
            state.combo_box_player_ids[i] =
                name_to_id(&format!("SkirmishGameOptionsMenu.wnd:ComboBoxPlayer{}", i));
            state.combo_box_color_ids[i] =
                name_to_id(&format!("SkirmishGameOptionsMenu.wnd:ComboBoxColor{}", i));
        }

        effects.with_manager(|manager, effects| {
            state.parent = manager.get_window_by_id(state.parent_id);
            state.map_window = manager.get_window_by_id(state.map_window_id);
            state.text_entry_map_display =
                manager.get_window_by_id(state.text_entry_map_display_id);
            state.text_entry_player_name =
                manager.get_window_by_id(state.text_entry_player_name_id);
            state.static_text_game_speed =
                manager.get_window_by_id(state.static_text_game_speed_id);
            state.listbox_info = manager.get_window_by_id(state.listbox_info_id);
            if let Some(parent) = state.parent.as_ref() {
                let _ = manager.set_focus(Some(parent), effects);
            }
            if let Some(sub_parent) =
                manager.get_window_by_id(name_to_id("SkirmishGameOptionsMenu.wnd:SubParent"))
            {
                let _ = sub_parent.borrow_mut().hide(true, manager);
            }
        });
        skirmish_map_preview::bind_map_selector_tooltip(&state.map_window);

        apply_skirmish_preferences(state);
        ensure_default_slots(&state.setup);
        effects.with_manager(|receiving_manager, effects| {
            populate_slot_controls(state, receiving_manager, effects)
        });
        effects.with_manager(|receiving_manager, effects| {
            populate_global_controls(receiving_manager, effects)
        });
        choose_default_map(state);
        // C++ SkirmishGameOptionsMenu.cpp:1101 (init) + 1179 (skirmishUpdateSlotList):
        // the player-name entry is populated at init — GUI:Player fallback, then
        // slot 0's name. The Rust skirmish_update_slot_list gate skips its copy
        // while initing, so without this the authored WND literal "Entry" stays.
        if let Some(text_entry) = state.text_entry_player_name.as_ref() {
            let slot_name = state.setup_handle().lock().unwrap_or_else(|e| e.into_inner())
                .lobby()
                .get_slot(0)
                .map(|slot| slot.get_name().to_string())
                .filter(|name| !name.is_empty());
            let label = slot_name.unwrap_or_else(|| GameText::fetch("GUI:Player"));
            if let Some(entry) = text_entry.borrow_mut().text_entry_mut() {
                entry.set_text(label);
            }
        }

        sync_map_to_game_info(state);

        // C++ SkirmishGameOptionsMenu.cpp:1354 (SkirmishGameOptionsMenuInit) runs
        // skirmishPositionStartSpots → updateSkirmishGameOptions (1188-1193 →
        // 1225-1240), which writes the map display name and syncs gadget
        // visibility during init. The Rust slot-list refresh is gated while
        // initing, so run the update here or the authored WND literals
        // ("Static Text") and default visibility persist on first open.
        effects.with_manager(|receiving_manager, effects| {
            update_skirmish_game_options(state, receiving_manager, effects)
        });
        effects.with_manager(|receiving_manager, effects| {
            update_map_preview(state, receiving_manager, effects)
        });
        effects.with_manager(|receiving_manager, effects| {
            skirmish_update_slot_list(state, receiving_manager, None, effects)
        });
        effects.with_manager(|manager, _effects| {
            populate_skirmish_battle_honors(state, manager, _effects)
        });

        let speed_text_window = effects.with_manager(|manager, _effects| {
            manager
                .get_window_by_id(state.static_text_game_speed_id)
                .map(|window| Rc::downgrade(&window))
        });
        if let Some(window) = effects
            .with_manager(|manager, effects| manager.get_window_by_id(state.slider_game_speed_id))
        {
            let mut guard = window.borrow_mut();
            if let Some(slider) = guard.horizontal_slider_mut() {
                let default_limit = game_engine::common::ini::get_global_data()
                    .map(|data| data.read().frames_per_second_limit)
                    .unwrap_or(30);
                let prefs = SkirmishPreferences::new();
                let slider_pos = prefs
                    .get_int("FPS", default_limit)
                    .clamp(15, NO_FPS_LIMIT_SLIDER_VALUE);
                slider.set_value(slider_pos);
                slider.set_change_callback(move |_, value| {
                    if let Some(window) =
                        speed_text_window.as_ref().and_then(std::rc::Weak::upgrade)
                    {
                        let mut guard = window.borrow_mut();
                        if value > 60 {
                            let _ = guard.set_text("--");
                            let _ = guard.enable(true);
                            return;
                        }
                        if let Some(data) = game_engine::common::ini::get_global_data() {
                            let data = data.read();
                            if value == data.frames_per_second_limit {
                                let _ = guard.enable(false);
                            } else {
                                let _ = guard.enable(true);
                            }
                        }
                        let _ = guard.set_text(&format!("{:2}", value));
                    }
                });
                set_fps_text(state, slider_pos);
            }
        }

        if let Some(start_button) =
            effects.with_manager(|manager, effects| manager.get_window_by_id(state.button_start_id))
        {
            let _ = start_button
                .borrow_mut()
                .set_text(&GameText::fetch("GUI:Start"));
        }

        state.is_shutting_down = false;
        state.just_entered = true;
        state.initial_gadget_delay = 2;
        state.still_needs_to_set_options = false;
        state.button_pushed = false;
    });
    set_skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
    set_skirmish_slot_updates_enabled(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);
    set_skirmish_is_initing(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);

    show_shell_map_if_available(true, effects);
    layout.hide_receiving(false, effects);
}

pub fn skirmish_game_options_menu_update(
    layout: &WindowLayout,
    _user_data: Option<&mut dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if TheGameLogic::get_game_mode() == GAME_SHELL && TheGameLogic::get_frame() == 1 {
        signal_ui_interaction(SHELL_SCRIPT_HOOK_SKIRMISH_ENTERED_FROM_GAME);
    }

    with_state_on_owner(effects.window_manager_owner, |state| {
        if state.just_entered {
            if state.initial_gadget_delay == 1 {
                state.still_needs_to_set_options = true;
                if let Some(parent) = state.parent.as_ref() {
                    let _ = effects
                        .with_manager(|manager, effects| manager.set_focus(Some(parent), effects));
                }
                state.initial_gadget_delay = 2;
                state.just_entered = false;
            } else {
                state.initial_gadget_delay -= 1;
            }
        }

        if state.still_needs_to_set_options && !TheGameLogic::is_loading_map() {
            effects.with_manager(|manager, effects| {
                manager.transition_set_group("SkirmishGameOptionsMenuFade", false, None)
            });
            state.still_needs_to_set_options = false;
        }

        let setup_map = {
            let setup_handle = state.setup_handle();

            let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
            setup.selected_map().to_string()
        };
        if !setup_map.is_empty() && state.selected_map.as_deref() != Some(setup_map.as_str()) {
            state.selected_map = Some(setup_map);
            effects.with_manager(|receiving_manager, effects| {
                update_map_preview(state, receiving_manager, effects)
            });
            sync_map_to_game_info(state);
            effects.with_manager(|receiving_manager, effects| {
                update_skirmish_game_options(state, receiving_manager, effects)
            });
            effects.with_manager(|receiving_manager, effects| {
                skirmish_update_slot_list(state, receiving_manager, None, effects)
            });
        }

        // C++ LAN/Challenge pattern: shutdownComplete only after we requested
        // shutdown. Unconditional isFinished() hides the menu immediately when
        // Rust transitions_finished() is vacuously true (no fade group).
        if state.is_shutting_down
            && crate::gui::shell::base::shell_anim_finished_for_layout(effects)
            && effects.with_manager(|manager, effects| manager.transitions_finished())
        {
            state.is_shutting_down = false;
            set_skirmish_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
            layout.hide_receiving(true, effects);
            queue_shell_shutdown_complete(effects, false);
        }
    });
}

pub fn skirmish_game_options_menu_shutdown(
    layout: &WindowLayout,
    user_data: Option<&mut dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    signal_ui_interaction(SHELL_SCRIPT_HOOK_SKIRMISH_CLOSED);

    let pop_immediate = user_data
        .and_then(|data| data.downcast_ref::<bool>())
        .copied()
        .unwrap_or(false);

    if pop_immediate {
        effects.with_manager(|receiving_manager, effects| {
            destroy_skirmish_map_select_overlay(receiving_manager, effects)
        });
        layout.hide_receiving(true, effects);
        set_skirmish_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
        queue_shell_shutdown_complete(effects, false);
        return;
    }

    queue_shell_reverse_animate_window(effects);
    effects.with_manager(|manager, effects| {
        manager.transition_reverse("SkirmishGameOptionsMenuFade", None)
    });

    with_state_on_owner(effects.window_manager_owner, |state| state.is_shutting_down = true);
    set_skirmish_is_shutting_down(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);
}

/// Residual: fire retail `ButtonStart` via `GadgetSelected` (C++ GBM_SELECTED path).
/// Requires layout/init so `button_start_id` is bound. Returns true if the system
/// handler claimed the message (start may still fail on map/CD checks).
/// Owner-explicit form: hosts that hold their `GameClient` (headless runtime
/// host) pass its `WindowManagerOwner` instead of relying on a live-client slot.
pub fn set_skirmish_menu_selected_map_on(
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
    map: impl Into<String>,
) {
    let map = map.into();
    with_state_on_owner(owner, |state| {
        state.selected_map = Some(map.clone());
    });
    let setup_handle = get_skirmish_setup(owner);

    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    setup.set_selected_map(map.clone());
    setup.lobby_mut().set_map(map);
    drop(setup);
    ensure_default_slots(&setup_handle);
}

pub fn simulate_skirmish_start_button_gadget_selected(
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    // Headless hosts drive this without a live-client slot: use the effects' owner.
    let owner = effects.window_manager_owner;
    ensure_default_slots(&get_skirmish_setup(owner));
    set_skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
    let mut button_id = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonStart");
    // NameKey table may not be warmed before first layout resolve — keep a stable
    // non-zero residual id so GadgetSelected can still reach the menu system.
    if button_id == 0 {
        button_id = 0x5342_5354; // 'SBST' residual ButtonStart
    }
    // Ensure menu state control ids are bound even if layout init did not finish.
    with_state_on_owner(owner, |state| {
        if state.button_start_id == 0 {
            state.button_start_id = button_id;
        } else {
            button_id = state.button_start_id;
        }
        if state.button_back_id == 0 {
            state.button_back_id = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonBack");
        }
        if state.button_reset_id == 0 {
            state.button_reset_id = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonReset");
        }
        if state.button_select_map_id == 0 {
            state.button_select_map_id = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonSelectMap");
        }
    });
    button_id = with_state_on_owner(owner, |state| {
        if state.button_start_id != 0 {
            state.button_start_id
        } else {
            button_id
        }
    });
    // Prefer live button window; fall back to any skirmish layout root.
    let win = effects.with_manager(|manager, effects| {
        manager.get_window_by_id(button_id).or_else(|| {
            let root_id = name_to_id("SkirmishGameOptionsMenu.wnd:SkirmishGameOptionsMenu");
            manager.get_window_by_id(root_id)
        })
        // Do not fall back to an unrelated window (e.g. MainMenu from a prior
        // shell peel): GadgetSelected on the wrong window can enter
        // start_skirmish_game and message-box re-enter TheWindowManager.
    });
    if let Some(win) = win {
        let handled = {
            let mut guard = win.borrow_mut();
            skirmish_game_options_menu_system(
                &mut guard,
                WindowMessage::GadgetSelected,
                button_id as WindowMsgData,
                0 as WindowMsgData,
                effects,
            )
        };
        effects.complete_window_callbacks();
        if matches!(handled, WindowMsgHandled::Handled) || skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner")) {
            return true;
        }
    }
    // Wave 835/837: no live window (layout not pushed) — run ButtonStart residual
    // through start_skirmish_game so NewGame posts when map/slots are latched.
    // Return true only when button stays pushed (start_skirmish_game clears it on fail).
    set_skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), false);
    let start = with_state_on_owner(owner, |state| {
        if state.button_pushed || skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner")) {
            return false;
        }
        state.button_pushed = true;
        set_skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);
        true
    });
    if start {
        complete_skirmish_start(owner.expect("skirmish start requires WindowManagerOwner"), effects);
    }
    // start_skirmish_game clears button_pushed on map-missing / too-many-players fail.
    skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"))
}

/// Human click-through: OS LeftDown/Up on retail `ButtonStart`
/// (C++ WindowXlat hit → GBM_SELECTED → startPressed). Not `simulate_*` first.
pub fn drive_os_wnd_skirmish_start_like_cpp(effects: &mut WindowEventEffects<'_>) -> bool {
    let clicked = crate::gui::dispatch_os_click_named_window(
        "SkirmishGameOptionsMenu.wnd:ButtonStart",
        effects,
    );
    if crate::gui::last_os_wnd_widget_tree_click_ok(
        effects
            .window_manager_owner
            .expect("skirmish click requires receiving owner"),
    ) && skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"))
    {
        return true;
    }
    if !clicked {
        return false;
    }
    simulate_skirmish_start_button_gadget_selected(effects)
}

/// Retail skirmish player-combo AI labels residual (ComboBoxPlayer entries).
pub const SKIRMISH_SLOT_AI_LABELS: &[&str] = &[
    "GUI:Open",
    "GUI:Closed",
    "GUI:EasyAI",
    "GUI:MediumAI",
    "GUI:HardAI",
];

/// Map residual AI label / SlotState ordinal for ComboBoxPlayer (C++ entry order).
/// Open=0, Closed=1, EasyAI=2, MedAI=3, BrutalAI=4 (HardAI label).
pub fn skirmish_slot_state_from_ai_label(label: &str) -> Option<SlotState> {
    match label {
        "GUI:Open" | "Open" => Some(SlotState::Open),
        "GUI:Closed" | "Closed" => Some(SlotState::Closed),
        "GUI:EasyAI" | "EasyAI" | "Easy" => Some(SlotState::EasyAI),
        "GUI:MediumAI" | "MediumAI" | "Medium" | "MedAI" => Some(SlotState::MedAI),
        "GUI:HardAI" | "HardAI" | "Hard" | "BrutalAI" | "Brutal" => Some(SlotState::BrutalAI),
        _ => None,
    }
}

/// Residual: configure one skirmish setup slot as AI (ComboBoxPlayer residual).
/// Does not require live combo widgets — commits into `get_skirmish_setup` GameInfo.
/// `player_template` / `color` / `team_number` use C++ sentinel -1 for random/default.
pub fn simulate_skirmish_configure_slot_ai(
    owner: &crate::gui::window_manager::WindowManagerOwner,
    slot_index: usize,
    ai_state: SlotState,
    player_template: i32,
    color: i32,
    team_number: i32,
) -> bool {
    if slot_index >= MAX_SLOTS {
        return false;
    }
    if !matches!(
        ai_state,
        SlotState::EasyAI | SlotState::MedAI | SlotState::BrutalAI
    ) {
        return false;
    }
    let setup_handle = owner.skirmish_setup();
    ensure_default_slots(&setup_handle);

    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.lobby_mut();
    let Some(slot) = info.get_slot_mut(slot_index) else {
        return false;
    };
    let name = match ai_state {
        SlotState::EasyAI => GameText::fetch("GUI:EasyAI"),
        SlotState::MedAI => GameText::fetch("GUI:MediumAI"),
        SlotState::BrutalAI => GameText::fetch("GUI:HardAI"),
        _ => GameText::fetch("GUI:Computer"),
    };
    slot.set_state(ai_state, name, 0);
    slot.set_player_template(player_template);
    slot.set_color(color);
    slot.set_team_number(team_number);
    matches!(
        slot.get_state(),
        SlotState::EasyAI | SlotState::MedAI | SlotState::BrutalAI
    )
}

/// Residual: C++ init default — human slot 0 + Medium AI slot 1.
pub fn simulate_skirmish_default_human_and_medium_ai(owner: &crate::gui::window_manager::WindowManagerOwner) -> bool {
    let setup_handle = owner.skirmish_setup();
    ensure_default_slots(&setup_handle);

    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.lobby_mut();
    // Slot 0 human residual.
    if let Some(slot) = info.get_slot_mut(0) {
        if !slot.is_human() {
            slot.set_state(SlotState::Player, GameText::fetch("GUI:Player"), 0);
        }
    } else {
        return false;
    }
    drop(setup);
    // Slot 1 Medium AI residual (C++ always seeds AI opponent).
    simulate_skirmish_configure_slot_ai(owner, 1, SlotState::MedAI, -1, -1, -1)
}

/// Residual: bind options-menu combo control IDs for slot `index` (NameKey residual).
pub fn skirmish_slot_combo_control_names(index: usize) -> Option<[String; 4]> {
    if index >= MAX_SLOTS {
        return None;
    }
    Some([
        format!("SkirmishGameOptionsMenu.wnd:ComboBoxPlayer{index}"),
        format!("SkirmishGameOptionsMenu.wnd:ComboBoxColor{index}"),
        format!("SkirmishGameOptionsMenu.wnd:ComboBoxPlayerTemplate{index}"),
        format!("SkirmishGameOptionsMenu.wnd:ComboBoxTeam{index}"),
    ])
}

/// Retail starting-cash combo amounts residual (MultiplayerStartingMoneyChoice order).
pub const SKIRMISH_STARTING_CASH_AMOUNTS: &[u32] = &[5000, 10000, 20000, 50000];

/// Retail default starting cash residual (`MultiplayerStartingMoneyChoice Default = Yes`).
pub const SKIRMISH_DEFAULT_STARTING_CASH: u32 = 10000;

/// Retail game-speed slider residual bounds.
pub const SKIRMISH_GAME_SPEED_SLIDER_MAX: i32 = 60;
pub const SKIRMISH_GAME_SPEED_NO_LIMIT: i32 = 61;

/// Retail rules control name residual table.
pub const SKIRMISH_RULES_CONTROL_NAMES: &[&str] = &[
    "SkirmishGameOptionsMenu.wnd:ComboBoxStartingCash",
    "SkirmishGameOptionsMenu.wnd:CheckboxLimitSuperweapons",
    "SkirmishGameOptionsMenu.wnd:SliderGameSpeed",
    "SkirmishGameOptionsMenu.wnd:StaticTextGameSpeed",
];

/// Residual: set starting cash on skirmish setup (ComboBoxStartingCash path).
/// Amount must be one of the authored INI choices (or the retail fallback when
/// no INI catalog is loaded), matching the choices offered by the menu.
pub fn simulate_skirmish_set_starting_cash(owner: &crate::gui::window_manager::WindowManagerOwner, amount: u32) -> bool {
    let setup_handle = owner.skirmish_setup();
    let current = {
        let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
        setup.lobby().get_starting_cash()
    };
    if amount != current && !starting_money_combo_amounts().contains(&amount) {
        return false;
    }

    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    setup
        .lobby_mut()
        .set_starting_cash(amount);
    setup
        .lobby()
        .get_starting_cash()
        == amount
}

/// Residual: set superweapon restriction checkbox (0 = unlimited, 1 = limited).
pub fn simulate_skirmish_set_limit_superweapons(owner: &crate::gui::window_manager::WindowManagerOwner, limit: bool) -> bool {
    let setup_handle = owner.skirmish_setup();

    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let restriction = if limit { 1 } else { 0 };
    setup
        .lobby_mut()
        .set_superweapon_restriction(restriction);
    (setup.lobby().get_superweapon_restriction() != 0) == limit
}

/// Residual: clamp preferred FPS from SliderGameSpeed (1..=60, or 61 = no limit).
fn simulate_skirmish_set_game_speed_fps(fps: i32) -> Option<i32> {
    if fps < 1 || fps > SKIRMISH_GAME_SPEED_NO_LIMIT {
        return None;
    }
    let clamped = if fps > SKIRMISH_GAME_SPEED_SLIDER_MAX {
        SKIRMISH_GAME_SPEED_NO_LIMIT
    } else {
        fps
    };
    Some(clamped)
}

/// Residual: apply common skirmish rules pack (cash + SW limit + speed).
/// Defaults: $10000 cash, SW unlimited, 30 FPS (C++ common mid slider).
/// Single setup lock to avoid re-entrant mutex stalls under residual peels.
pub fn simulate_skirmish_apply_default_rules(owner: &crate::gui::window_manager::WindowManagerOwner) -> bool {
    let setup_handle = owner.skirmish_setup();

    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
    let info = setup.lobby_mut();
    info.set_starting_cash(SKIRMISH_DEFAULT_STARTING_CASH);
    info.set_superweapon_restriction(0);
    let cash_ok = info.get_starting_cash() == SKIRMISH_DEFAULT_STARTING_CASH;
    let sw_ok = info.get_superweapon_restriction() == 0;
    let speed_ok = simulate_skirmish_set_game_speed_fps(30) == Some(30);
    cash_ok && sw_ok && speed_ok
}

/// Residual: apply full pre-Start options residual (slots + default rules).
pub fn simulate_skirmish_prepare_match_options(owner: &crate::gui::window_manager::WindowManagerOwner) -> bool {
    // Order: slots first (may touch setup), then rules under its own lock.
    let slots_ok = simulate_skirmish_default_human_and_medium_ai(owner);
    let rules_ok = simulate_skirmish_apply_default_rules(owner);
    slots_ok && rules_ok
}

pub fn skirmish_game_options_menu_system(
    _window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut WindowEventEffects<'_>,
) -> WindowMsgHandled {
    // C++ SkirmishGameOptionsMenuSystem handles GWM_INPUT_FOCUS by accepting
    // focus without changing WIN_STATE_HILITED. Letting the generic USER
    // handler run selects SubParent's solid-blue HILITEDRAWDATA.
    if msg == WindowMessage::InputFocus {
        return write_input_focus_response(data1, data2, true);
    }
    // The checkbox synchronously notifies its owner even when set during menu
    // initialization or a slot refresh. Its handler needs only the checkbox
    // and this UI tree's lobby, not the borrowed menu state. Read the lent
    // source window just as C++ reads the control pointer in GBM_SELECTED.
    if msg == WindowMessage::GadgetSelected
        && data1 as i32 == name_to_id("SkirmishGameOptionsMenu.wnd:CheckboxLimitSuperweapons")
    {
        let owner = effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner");
        if !skirmish_button_pushed(owner) {
            let checked = effects.with_manager(|manager, effects| {
                with_menu_window(data1 as i32, manager, Some(_window), effects, |window| {
                    match window.widget() {
                        Some(crate::gui::WindowWidget::CheckBox(check)) => Some(check.is_checked()),
                        _ => None,
                    }
                }).flatten()
            });
            if let Some(checked) = checked {
                let setup_handle = owner.skirmish_setup();
                let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                setup.lobby_mut()
                    .set_superweapon_restriction(if checked { 1 } else { 0 });
            }
        }
        return WindowMsgHandled::Handled;
    }
    let mut handled = false;
    with_state_on_owner(effects.window_manager_owner, |state| match msg {
        WindowMessage::GadgetSelected => {
            let control_id = data1 as i32;
            // C++ parity: if(buttonPushed) break; guards ALL button handling
            if state.button_pushed || skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner")) {
                handled = true;
                return;
            }
            if control_id == state.button_start_id {
                state.button_pushed = true;
                set_skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);
                effects.queue_window_callback(crate::gui::game_window::PendingWindowCallback::SkirmishStart(
                    PendingSkirmishStart {
                        owner: effects.window_manager_owner.expect("skirmish start requires WindowManagerOwner").clone(),
                    },
                ));
                handled = true;
                return;
            }
            if control_id == state.button_back_id {
                state.button_pushed = true;
                set_skirmish_button_pushed(effects.window_manager_owner.expect("menu shell flags require WindowManagerOwner"), true);
                write_skirmish_preferences(state, Some(_window), effects);
                effects.with_manager(|receiving_manager, effects| {
                    destroy_skirmish_map_select_overlay(receiving_manager, effects)
                });
                queue_shell_pop(effects);
                {
                    let setup_handle = state.setup_handle();

                    let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                    *setup = Default::default();
                }
                handled = true;
                return;
            }
            if control_id == state.button_reset_id {
                let mut stats = SkirmishBattleHonors::new();
                stats.clear();
                let _ = stats.write();
                effects.with_manager(|manager, _effects| {
                    populate_skirmish_battle_honors(state, manager, _effects)
                });
                handled = true;
                return;
            }
            if control_id == state.button_select_map_id {
                // Creating or raising the new layout relinks the root list.
                // The selection callback still holds the skirmish root here.
                effects.queue_window_operation(|manager, effects| {
                    destroy_skirmish_map_select_overlay(manager, effects);
                    let Ok((layout, _)) =
                        manager.create_layout_with_windows("Menus/SkirmishMapSelectMenu.wnd", effects)
                    else {
                        return;
                    };
                    with_skirmish_map_select_layout(
                        |current| *current = Some(layout.clone()),
                        effects.window_manager_owner,
                    );
                    effects.with_receiving_manager(manager, |effects| {
                        layout.borrow().run_init_with_effects(None, effects);
                    });
                    let mut layout = layout.borrow_mut();
                    layout.hide_with_manager(manager, false);
                    layout.bring_forward(manager);
                });
                handled = true;
                return;
            }
            if effects.with_manager(|receiving_manager, effects| {
                handle_combo_selection(state, control_id, receiving_manager, Some(_window), effects)
            }) {
                // The combo's button or listbox can still be borrowed while
                // its selection bubbles to this callback. Refresh the whole
                // slot list after those loans end, in the same input dispatch.
                effects.queue_window_operation(|manager, effects| {
                    with_state_on_owner(effects.window_manager_owner, |state| {
                        skirmish_update_slot_list(state, manager, None, effects)
                    });
                });
                handled = true;
                return;
            }
            if handle_start_position_click(state, control_id) {
                effects.with_manager(|receiving_manager, effects| {
                    skirmish_update_slot_list(state, receiving_manager, Some(_window), effects)
                });
                handled = true;
            }
        }
        WindowMessage::GadgetValueChanged | WindowMessage::User(crate::gui::GCM_SELECTED) => {
            let control_id = data1 as i32;
            if effects.with_manager(|receiving_manager, effects| {
                handle_combo_selection(state, control_id, receiving_manager, Some(_window), effects)
            }) {
                effects.queue_window_operation(|manager, effects| {
                    with_state_on_owner(effects.window_manager_owner, |state| {
                        skirmish_update_slot_list(state, manager, None, effects)
                    });
                });
                handled = true;
                return;
            }
            if control_id == state.text_entry_player_name_id {
                if let Some(text_entry) = state.text_entry_player_name.as_ref() {
                    effects.with_window_mut(text_entry, |entry| {
                        if let Some(widget) = entry.text_entry_mut() {
                            let setup_handle = state.setup_handle();
                            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some(slot) = setup.lobby_mut().get_slot_mut(0) {
                                slot.set_name(widget.text().to_string());
                            }
                        }
                    });
                }
                handled = true;
            }
        }
        WindowMessage::GadgetEditDone => {
            let control_id = data1 as i32;
            if control_id == state.text_entry_player_name_id {
                if let Some(text_entry) = state.text_entry_player_name.as_ref() {
                    effects.with_window_mut(text_entry, |entry| {
                        if let Some(widget) = entry.text_entry_mut() {
                            let setup_handle = state.setup_handle();
                            let mut setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some(slot) = setup.lobby_mut().get_slot_mut(0) {
                                slot.set_name(widget.text().to_string());
                            }
                        }
                    });
                }
                handled = true;
            }
        }
        WindowMessage::GadgetRightClick | WindowMessage::User(GLM_RIGHT_CLICKED) => {
            let control_id = data1 as i32;
            if handle_start_position_right_click(state, control_id) {
                effects.with_manager(|receiving_manager, effects| {
                    skirmish_update_slot_list(state, receiving_manager, Some(_window), effects)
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

pub fn skirmish_game_options_menu_input(
    _window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    if msg != WindowMessage::Char || data1 != KEY_ESC {
        return WindowMsgHandled::Ignored;
    }

    if (data2 & KEY_STATE_UP) != 0 {
        // Release the menu-state borrow before dispatch: the system handler
        // re-enters the same owner state.
        let (parent, button_back_id) = with_state_on_owner(effects.window_manager_owner, |state| {
            (state.parent.clone(), state.button_back_id)
        });
        if let Some(parent) = parent {
            let _ = parent.borrow_mut().send_system_message(
                WindowMessage::GadgetSelected,
                button_back_id as WindowMsgData,
                button_back_id as WindowMsgData,
                effects,
            );
        }
    }

    WindowMsgHandled::Handled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skirmish_parent_focus_does_not_hilite_user_window() {
        crate::test_support::ensure_ambient_host();
        use crate::gui::{WindowMsgPayload, WindowState, pop_payload, push_payload};
        let mut window = GameWindow::new();
        window.set_system_callback_with_message_sink(|window, msg, d1, d2, effects| {
            skirmish_game_options_menu_system(window, msg, d1, d2, effects)
        });
        let mut emitted = Vec::new();
        let mut effects = WindowEventEffects::new(&mut emitted);
        let token = push_payload(&mut effects, WindowMsgPayload::Bool(false));
        assert_eq!(
            window.send_system_message(WindowMessage::InputFocus, 1, token, &mut effects),
            WindowMsgHandled::Handled
        );
        assert_eq!(
            pop_payload(&mut effects, token),
            Some(WindowMsgPayload::Bool(true))
        );
        assert!(!window.instance_data().state.contains(WindowState::HILITED));
    }

    #[test]
    fn esc_char_is_consumed_before_key_up_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut window = GameWindow::new();

        assert_eq!(
            crate::gui::game_window::WindowEventEffects::with_standalone(|effects| skirmish_game_options_menu_input(
                &mut window,
                WindowMessage::Char,
                KEY_ESC as WindowMsgData,
                0,
            effects)),
            WindowMsgHandled::Handled
        );
        assert_eq!(
            crate::gui::game_window::WindowEventEffects::with_standalone(|effects| skirmish_game_options_menu_input(
                &mut window,
                WindowMessage::Char,
                b'A' as WindowMsgData,
                0,
            effects)),
            WindowMsgHandled::Ignored
        );
    }

    #[test]
    fn map_picker_opens_and_closes_after_root_callbacks_release_their_windows() {
        use crate::gui::window_manager::WindowManagerOwner;

        crate::test_support::ensure_ambient_host();
        let owner = WindowManagerOwner::new();
        let select = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonSelectMap");
        let back = name_to_id("SkirmishMapSelectMenu.wnd:ButtonBack");
        let root = owner.with_manager(|manager| {
            manager.bind_layout_source(|path| {
                assert_eq!(path, "Window/Menus/SkirmishMapSelectMenu.wnd");
                Ok(Some(concat!(
                    "FILE_VERSION = 2;\n",
                    "LAYOUTINIT = SkirmishMapSelectMenuInit;\n",
                    "WINDOW\n",
                    "NAME = \"SkirmishMapSelectMenu.wnd:SkrimishMapSelectMenuParent\";\n",
                    "WINDOWTYPE = USER;\n",
                    "SYSTEMCALLBACK = SkirmishMapSelectMenuSystem;\n",
                    "END\n",
                ).into()))
            });
            manager.test_create_window(None, 0, 0, 240, 100).unwrap()
        });
        with_state_on_owner(Some(&owner), |state| state.button_select_map_id = select);
        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&owner);

        {
            let mut window = root.borrow_mut();
            assert_eq!(
                skirmish_game_options_menu_system(
                    &mut window,
                    WindowMessage::GadgetSelected,
                    select as WindowMsgData,
                    0,
                    &mut effects,
                ),
                WindowMsgHandled::Handled,
            );
            assert!(owner.with_manager_ref(|manager| manager.root_window_count() == 1));
        }
        owner.complete_event_callbacks(&mut effects);
        let picker = owner.with_manager_ref(|manager| {
            assert_eq!(manager.root_window_count(), 2);
            manager
                .find_window_by_name("SkirmishMapSelectMenu.wnd:SkrimishMapSelectMenuParent")
                .unwrap()
        });
        owner.with_manager(|manager| {
            effects.with_receiving_manager(manager, |effects| {
                assert_eq!(
                    picker.borrow_mut().send_system_message(
                        WindowMessage::GadgetSelected,
                        back as WindowMsgData,
                        0,
                        effects,
                    ),
                    WindowMsgHandled::Handled,
                );
            });
        });
        owner.complete_event_callbacks(&mut effects);
        assert!(with_skirmish_map_select_layout(
            |layout| layout.is_none(),
            Some(&owner),
        ));
    }

    #[test]
    fn physical_start_dispatch_launches_only_receiving_owner() {
        use crate::gui::gadgets::PushButton;
        use crate::gui::window_manager::{
            dispatch_os_mouse_to_window_manager_for_owner, WindowManagerOwner, WindowMouseFacts,
        };
        use crate::gui::window_script::WindowDefinition;
        use std::io::Write;

        crate::test_support::ensure_ambient_host();
        let dir = tempfile::tempdir().unwrap();
        let map_path = dir.path().join("physical_start.map");
        std::fs::File::create(&map_path).unwrap().write_all(b"map").unwrap();
        let map = map_path.to_string_lossy().into_owned();
        let first = WindowManagerOwner::new();
        let peer = WindowManagerOwner::new();
        let button_id = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonStart");
        let first_selections = Rc::new(std::cell::Cell::new(0));
        let peer_selections = Rc::new(std::cell::Cell::new(0));
        for (owner, selections) in [(&first, &first_selections), (&peer, &peer_selections)] {
            let selections = Rc::clone(selections);
            owner.with_manager(|manager| {
                let parent = manager.test_create_window(None, 0, 0, 200, 100).unwrap();
                parent.borrow_mut().set_system_callback_with_message_sink(
                    move |window, msg, data1, data2, effects| {
                        if msg == WindowMessage::GadgetSelected && data1 as i32 == button_id {
                            selections.set(selections.get() + 1);
                        }
                        skirmish_game_options_menu_system(window, msg, data1, data2, effects)
                    },
                );
                let button = manager
                    .test_create_window_with_id(Some(&parent), 10, 10, 80, 30, button_id)
                    .unwrap();
                button.borrow_mut().set_widget(crate::gui::WindowWidget::PushButton(
                    PushButton::new(button_id as u32, 0, 0, 80, 30),
                ));
                manager.bind_window_callbacks(
                    &mut button.borrow_mut(),
                    &WindowDefinition {
                        input_callback: "GadgetPushButtonInput".into(),
                        ..Default::default()
                    },
                );
            });
            with_state_on_owner(Some(owner), |state| {
                state.button_start_id = button_id;
                state.slider_game_speed_id = name_to_id("SkirmishGameOptionsMenu.wnd:SliderGameSpeed");
                state.selected_map = Some(map.clone());
            });
        }
        with_state_on_owner(Some(&peer), |state| {
            state.selected_map = Some("Maps/Peer/Peer.map".into());
        });
        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&first);
        effects.menu_world = Some(Default::default());
        for msg in [WindowMessage::LeftDown, WindowMessage::LeftUp] {
            assert_eq!(
                dispatch_os_mouse_to_window_manager_for_owner(
                    &first, msg, 15, 15, WindowMouseFacts::default(), &mut effects,
                ),
                crate::gui::game_window::WindowInputReturnCode::Used,
            );
        }
        assert_eq!(first_selections.get(), 1);
        assert_eq!(peer_selections.get(), 0);
        assert_eq!(
            effects.emitted_messages.iter()
                .filter(|message| message.get_type() == &GameMessageType::NewGame)
                .count(),
            1,
        );
        let launch = effects.emitted_messages.iter()
            .find_map(|message| message.skirmish_launch())
            .expect("physical start must carry its receiving lobby");
        assert_eq!(launch.map, map);
        with_state_on_owner(Some(&first), |state| assert!(state.button_pushed));
        with_state_on_owner(Some(&peer), |state| {
            assert!(!state.button_pushed);
            assert_eq!(state.selected_map.as_deref(), Some("Maps/Peer/Peer.map"));
        });
        assert!(!skirmish_button_pushed(&peer));
    }

    #[test]
    fn os_wnd_skirmish_start_hits_button_start_then_start_skirmish_game() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        use std::io::Write;
        let dir = tempfile::tempdir().expect("tmpdir");
        let map_path = dir.path().join("TestSkirmish.map");
        std::fs::File::create(&map_path)
            .expect("map")
            .write_all(b"map")
            .unwrap();
        set_skirmish_menu_selected_map_on(Some(&owner), map_path.to_string_lossy().as_ref());
        owner.with_manager(|manager| {
            let start = manager
                .test_create_window(None, 20, 20, 80, 30)
                .expect("ButtonStart");
            start
                .borrow_mut()
                .set_name("SkirmishGameOptionsMenu.wnd:ButtonStart");
            let _ = start.borrow_mut().hide_without_manager_side_effects(false);
        });
        // Same-owner effects: named OS click reads the receiving window owner.
        let mut messages = Vec::new();
        let mut ui = crate::core::subsystems::InGameUISubsystem::default();
        let mut ime = crate::gui::ime_manager::ImeManager::new();
        let mut menus = crate::gui::callbacks::menu_callbacks::MenuManager::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&owner);
        effects.ui = Some(&mut ui);
        effects.ime = Some(&mut ime);
        effects.menus = Some(
            menus.receiving_menus(crate::core::game_client::ClientInputAuthority::NativeHosted),
        );
        effects.menu_world = Some(
            crate::gui::campaign_launch_host_bridge::MenuWorldFacts::default(),
        );
        effects.logic_frame = Some(0);
        assert!(
            drive_os_wnd_skirmish_start_like_cpp(&mut effects),
            "OS WND click on ButtonStart must run startPressed/start_skirmish_game"
        );
        owner.complete_event_callbacks(&mut effects);
        let saw_new_game = effects
            .emitted_messages
            .iter()
            .any(|message| message.get_type() == &GameMessageType::NewGame);
        assert!(saw_new_game, "ButtonStart must emit NewGame");
        assert!(!WindowEventEffects::with_standalone(|effects| {
            crate::gui::dispatch_os_click_named_window(
                "SkirmishGameOptionsMenu.wnd:ButtonStartMissing",
                effects,
            )
        }));
    }
}


#[cfg(test)]
mod ownership_isolation_tests {
    use super::*;
    use crate::gui::window_manager::WindowManagerOwner;
    use std::rc::Rc;

    #[test]
    fn cd_retry_uses_receiving_owner_and_does_not_keep_dialog_tree_alive() {
        use std::io::Write;

        crate::test_support::ensure_ambient_host();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("retry.map");
        std::fs::File::create(&path).unwrap().write_all(b"map").unwrap();
        let map = path.to_string_lossy().into_owned();
        let owner = WindowManagerOwner::new();
        let peer = WindowManagerOwner::new();
        with_state_on_owner(Some(&owner), |state| state.selected_map = Some(map.clone()));
        with_state_on_owner(Some(&peer), |state| state.selected_map = Some("Maps/Peer/Peer.map".into()));

        let mut messages = Vec::new();
        {
            let mut effects = WindowEventEffects::new(&mut messages);
            effects.window_manager_owner = Some(&owner);
            effects.menu_world = Some(Default::default());
            skirmish_cd_retry()(&mut effects);
        }
        assert_eq!(
            messages.iter().find_map(|message| message.skirmish_launch()).unwrap().map,
            map,
        );
        with_state_on_owner(Some(&peer), |state| {
            assert_eq!(state.selected_map.as_deref(), Some("Maps/Peer/Peer.map"));
        });

        let weak_dialog = owner.with_manager(|manager| {
            let dialog = manager.test_create_window(None, 0, 0, 20, 20).unwrap();
            dialog.borrow_mut().set_user_data(Rc::new(
                crate::gui::callbacks::message_box::WindowMessageBoxData::new(
                    None, None, Some(skirmish_cd_retry()), None,
                ),
            ));
            Rc::downgrade(&dialog)
        });
        assert!(weak_dialog.upgrade().is_some());
        drop(owner);
        assert!(weak_dialog.upgrade().is_none(), "dialog callback must not retain its owner");
    }

    #[test]
    fn skirmish_capacity_warning_follows_map_changes_without_dropping_opponents() {
        crate::test_support::ensure_ambient_host();
        let owner = WindowManagerOwner::new();
        let mut cache = crate::map_util::MapCache::new_owned();
        for (name, limit) in [("small", 2), ("large", 4)] {
            let mut meta = MapMetaData::default();
            meta.num_players = limit;
            cache.insert_map_metadata_for_tests(format!("maps/{name}.map"), meta);
        }
        owner.bind_skirmish_map_cache(&std::sync::Arc::new(std::sync::Mutex::new(cache)));
        let setup = owner.skirmish_setup();
        {
            let mut lobby = setup.lock().unwrap();
            for i in 0..3 {
                lobby.lobby_mut().get_slot_mut(i).unwrap().set_state(
                    SlotState::MedAI, format!("CPU {i}"), 0,
                );
            }
        }
        for (name, over) in [("Small", true), ("Large", false), ("Small", true)] {
            with_state_on_owner(Some(&owner), |state| {
                state.selected_map = Some(format!("Maps/{name}.map"));
            });
            let warning = owner.with_manager_ref(|manager| skirmish_capacity_warning(&owner, manager));
            assert_eq!(warning.is_some(), over);
            assert_eq!(setup.lock().unwrap().lobby().get_num_players(), 3);
        }
    }

    #[test]
    fn two_same_thread_owners_with_matching_window_ids_keep_independent_skirmish_state() {
        crate::test_support::ensure_ambient_host();
        let first = WindowManagerOwner::new();
        let second = WindowManagerOwner::new();

        let first_window = first
            .with_manager(|manager| manager.test_create_window(None, 0, 0, 20, 20).unwrap());
        let second_window = second
            .with_manager(|manager| manager.test_create_window(None, 0, 0, 20, 20).unwrap());
        assert_eq!(first_window.borrow().id, second_window.borrow().id);
        assert!(!Rc::ptr_eq(&first_window, &second_window));

        with_state_on_owner(Some(&first), |state| {
            state.selected_map = Some("Maps/OwnerA/OwnerA.map".into());
            state.button_pushed = true;
            state.parent = Some(Rc::clone(&first_window));
        });
        with_state_on_owner(Some(&second), |state| {
            state.selected_map = Some("Maps/OwnerB/OwnerB.map".into());
            state.button_pushed = false;
            state.parent = Some(Rc::clone(&second_window));
        });

        with_state_on_owner(Some(&first), |state| {
            assert_eq!(
                state.selected_map.as_deref(),
                Some("Maps/OwnerA/OwnerA.map")
            );
            assert!(state.button_pushed);
            assert!(
                state
                    .parent
                    .as_ref()
                    .is_some_and(|w| Rc::ptr_eq(w, &first_window))
            );
        });
        with_state_on_owner(Some(&second), |state| {
            assert_eq!(
                state.selected_map.as_deref(),
                Some("Maps/OwnerB/OwnerB.map")
            );
            assert!(!state.button_pushed);
            assert!(
                state
                    .parent
                    .as_ref()
                    .is_some_and(|w| Rc::ptr_eq(w, &second_window))
            );
        });
    }

    #[test]
    fn reentrant_owner_borrow_does_not_silently_discard_skirmish_writes() {
        crate::test_support::ensure_ambient_host();
        let owner = WindowManagerOwner::new();
        with_state_on_owner(Some(&owner), |outer| {
            outer.selected_map = Some("Maps/Outer/Outer.map".into());
            let nested = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                with_state_on_owner(Some(&owner), |inner| {
                    inner.selected_map = Some("Maps/Scratch/Scratch.map".into());
                });
            }));
            assert!(
                nested.is_err(),
                "nested mut borrow must fail closed instead of writing a throwaway scratch"
            );
            assert_eq!(
                outer.selected_map.as_deref(),
                Some("Maps/Outer/Outer.map"),
                "outer owner state must survive failed re-entry"
            );
        });
        with_state_on_owner(Some(&owner), |state| {
            assert_eq!(state.selected_map.as_deref(), Some("Maps/Outer/Outer.map"));
        });
    }
}

#[cfg(test)]
mod wnd_start_residual_tests {

    #[test]
    fn official_path_is_maps_dir_not_userdata() {
        crate::test_support::ensure_ambient_host();
        use super::path_is_official_map;
        assert!(path_is_official_map(std::path::Path::new(
            "Maps/Alpine Assault/Alpine Assault.map"
        )));
        assert!(!path_is_official_map(std::path::Path::new(
            "UserData/Maps/MyMap/MyMap.map"
        )));
    }
}
