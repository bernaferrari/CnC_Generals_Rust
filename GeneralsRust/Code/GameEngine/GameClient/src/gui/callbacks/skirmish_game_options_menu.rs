//! SkirmishGameOptionsMenu.cpp callback port.
//!
//! Menu state and lobby are owned by the receiving window manager.

#[path = "skirmish_battle_honor_display.rs"]
mod skirmish_battle_honor_display;
pub use skirmish_battle_honor_display::battle_honor_tooltip_at;
#[path = "skirmish_map_preview.rs"]
mod skirmish_map_preview;
mod controls;
mod launch;
mod map_view;
mod match_options;
#[cfg(test)]
mod tests;

pub use launch::skirmish_capacity_warning;
pub use match_options::{
    SKIRMISH_DEFAULT_STARTING_CASH, SKIRMISH_GAME_SPEED_NO_LIMIT, SKIRMISH_GAME_SPEED_SLIDER_MAX,
      SKIRMISH_STARTING_CASH_AMOUNTS,
    drive_os_wnd_skirmish_start_like_cpp, set_skirmish_menu_selected_map_on,
    simulate_skirmish_apply_default_rules, simulate_skirmish_configure_slot_ai,
    simulate_skirmish_default_human_and_medium_ai, simulate_skirmish_prepare_match_options,
    simulate_skirmish_set_starting_cash, simulate_skirmish_start_button_gadget_selected,
    skirmish_slot_combo_control_names, 
};

use crate::game_text::GameText;
use crate::gui::game_window::WindowEventEffects;
use crate::gui::{
    GLM_RIGHT_CLICKED, GameWindow, SkirmishPreferences, WindowLayout, WindowMessage, WindowMsgData,
    WindowMsgHandled, queue_shell_pop, queue_shell_reverse_animate_window,
    queue_shell_shutdown_complete, show_shell_map_if_available, write_input_focus_response,
};
use crate::map_util::get_map_cache_manager;
use crate::shell_hooks::{
    SHELL_SCRIPT_HOOK_SKIRMISH_CLOSED, SHELL_SCRIPT_HOOK_SKIRMISH_ENTERED_FROM_GAME,
    SHELL_SCRIPT_HOOK_SKIRMISH_OPENED, signal_ui_interaction,
};
use game_engine::common::ini::ini_map_cache::MapMetaData;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::skirmish_battle_honors::SkirmishBattleHonors;
use gamelogic::helpers::TheGameLogic;
use generals_game_domain::primitives::GAME_SHELL;
use std::cell::RefCell;
use std::rc::Rc;

// Import global state helpers from mod.rs - matches C++ static globals
use super::{
    set_skirmish_button_pushed, set_skirmish_is_initing, set_skirmish_is_shutting_down,
    set_skirmish_slot_updates_enabled, skirmish_button_pushed,
};

const KEY_ESC: usize = 0x1B;
const KEY_STATE_UP: usize = 0x0001;
const MAX_SLOTS: usize = 8;
const NO_FPS_LIMIT_SLIDER_VALUE: i32 = 61;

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
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
) -> R {
    with_skirmish_map_select_layout_on_owner(owner, f)
}

fn name_to_id(name: &str) -> i32 {
    NameKeyGenerator::name_to_key(name) as i32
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
            map_view::update_map_preview(state, receiving_manager, effects);
            map_view::sync_map_to_game_info(state);
            controls::update_skirmish_game_options(state, receiving_manager, effects);
            controls::skirmish_update_slot_list(state, receiving_manager, None, effects);
            return;
        }

        if !game_info_map.is_empty() {
            // C++ parity: map-select back/restore still repaints start spots and map label
            // from the active skirmish game info map, even without an explicit setup selection.
            state.selected_map = Some(game_info_map);
            map_view::update_map_preview(state, receiving_manager, effects);
            controls::update_skirmish_game_options(state, receiving_manager, effects);
            controls::skirmish_update_slot_list(state, receiving_manager, None, effects);
        }
    });
}

/// Run after both the selected gadget and its owner have been released.
pub(crate) struct PendingSkirmishStart {
    owner: crate::gui::window_manager::WindowManagerOwner,
}

impl PendingSkirmishStart {
    pub(crate) fn complete(self, effects: &mut WindowEventEffects<'_>) {
        launch::complete_skirmish_start(&self.owner, effects);
    }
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

        controls::apply_skirmish_preferences(state);
        controls::ensure_default_slots(&state.setup);
        effects.with_manager(|receiving_manager, effects| {
            controls::populate_slot_controls(state, receiving_manager, effects)
        });
        effects.with_manager(|receiving_manager, effects| {
            controls::populate_global_controls(receiving_manager, effects)
        });
        map_view::choose_default_map(state);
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

        map_view::sync_map_to_game_info(state);

        // C++ SkirmishGameOptionsMenu.cpp:1354 (SkirmishGameOptionsMenuInit) runs
        // skirmishPositionStartSpots → updateSkirmishGameOptions (1188-1193 →
        // 1225-1240), which writes the map display name and syncs gadget
        // visibility during init. The Rust slot-list refresh is gated while
        // initing, so run the update here or the authored WND literals
        // ("Static Text") and default visibility persist on first open.
        effects.with_manager(|receiving_manager, effects| {
            controls::update_skirmish_game_options(state, receiving_manager, effects)
        });
        effects.with_manager(|receiving_manager, effects| {
            map_view::update_map_preview(state, receiving_manager, effects)
        });
        effects.with_manager(|receiving_manager, effects| {
            controls::skirmish_update_slot_list(state, receiving_manager, None, effects)
        });
        effects.with_manager(|manager, _effects| {
            controls::populate_skirmish_battle_honors(state, manager, _effects)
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
                controls::set_fps_text(state, slider_pos);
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
    let (game_mode, logic_frame) = if let Some(port) = effects.session_port() {
        (port.get_game_mode(), port.logic_frame())
    } else {
        (TheGameLogic::get_game_mode(), TheGameLogic::get_frame())
    };
    if game_mode == GAME_SHELL && logic_frame == 1 {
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

        let loading_map = effects
            .session_port()
            .map(|port| port.is_loading_map())
            .unwrap_or_else(TheGameLogic::is_loading_map);
        if state.still_needs_to_set_options && !loading_map {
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
                map_view::update_map_preview(state, receiving_manager, effects)
            });
            map_view::sync_map_to_game_info(state);
            effects.with_manager(|receiving_manager, effects| {
                controls::update_skirmish_game_options(state, receiving_manager, effects)
            });
            effects.with_manager(|receiving_manager, effects| {
                controls::skirmish_update_slot_list(state, receiving_manager, None, effects)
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
                controls::write_skirmish_preferences(state, Some(_window), effects);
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
                    controls::populate_skirmish_battle_honors(state, manager, _effects)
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
                controls::handle_combo_selection(state, control_id, receiving_manager, Some(_window), effects)
            }) {
                // The combo's button or listbox can still be borrowed while
                // its selection bubbles to this callback. Refresh the whole
                // slot list after those loans end, in the same input dispatch.
                effects.queue_window_operation(|manager, effects| {
                    with_state_on_owner(effects.window_manager_owner, |state| {
                        controls::skirmish_update_slot_list(state, manager, None, effects)
                    });
                });
                handled = true;
                return;
            }
            if controls::handle_start_position_click(state, control_id) {
                effects.with_manager(|receiving_manager, effects| {
                    controls::skirmish_update_slot_list(state, receiving_manager, Some(_window), effects)
                });
                handled = true;
            }
        }
        WindowMessage::GadgetValueChanged | WindowMessage::User(crate::gui::GCM_SELECTED) => {
            let control_id = data1 as i32;
            if effects.with_manager(|receiving_manager, effects| {
                controls::handle_combo_selection(state, control_id, receiving_manager, Some(_window), effects)
            }) {
                effects.queue_window_operation(|manager, effects| {
                    with_state_on_owner(effects.window_manager_owner, |state| {
                        controls::skirmish_update_slot_list(state, manager, None, effects)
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
            if controls::handle_start_position_right_click(state, control_id) {
                effects.with_manager(|receiving_manager, effects| {
                    controls::skirmish_update_slot_list(state, receiving_manager, Some(_window), effects)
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
mod ownership_isolation_tests {
    use super::launch::skirmish_cd_retry;
    use super::*;
    use crate::gui::skirmish_setup::SlotState;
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
        use super::map_view::path_is_official_map;
        assert!(path_is_official_map(std::path::Path::new(
            "Maps/Alpine Assault/Alpine Assault.map"
        )));
        assert!(!path_is_official_map(std::path::Path::new(
            "UserData/Maps/MyMap/MyMap.map"
        )));
    }
}
