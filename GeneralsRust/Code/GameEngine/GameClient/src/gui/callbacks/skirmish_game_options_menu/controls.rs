//! Lobby slot/global control population, selection handling, and skirmish
//! preferences persistence for `SkirmishGameOptionsMenu.cpp`.

use super::map_view::{map_display_name, sync_map_metadata, update_map_start_spots};
use super::skirmish_battle_honor_display;
use super::super::{skirmish_is_initing, skirmish_slot_updates_enabled};
use super::{
    MAX_SLOTS, SKIRMISH_STARTING_CASH_AMOUNTS, SkirmishGameOptionsState, name_to_id,
    with_menu_window,
};
use crate::game_text::GameText;
use crate::gui::callbacks::challenge_general_starts_enabled;
use crate::gui::game_window::WindowEventEffects;
use crate::gui::skirmish_setup::{SkirmishLobby, SlotState};
use crate::gui::{GameWindow, SkirmishPreferences, get_skirmish_setup};
use game_engine::common::ini::ini_multiplayer::with_multiplayer_settings;
use game_engine::common::rts::player_template::get_player_template_store;
use game_engine::common::skirmish_battle_honors::SkirmishBattleHonors;
use game_engine::common::system::get_unsigned_int_from_registry;
use std::collections::HashSet;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_arch = "wasm32")]
use web_time::{SystemTime, UNIX_EPOCH};

pub(super) fn ensure_default_slots(
    setup: &std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>,
) {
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

pub(super) fn populate_slot_controls(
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

pub(super) fn starting_money_combo_amounts() -> Vec<u32> {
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

pub(super) fn populate_global_controls(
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

pub(super) fn set_fps_text(state: &SkirmishGameOptionsState, slider_pos: i32) {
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

pub(super) fn update_skirmish_game_options(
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

pub(super) fn skirmish_update_slot_list(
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

pub(super) fn populate_skirmish_battle_honors(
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

pub(super) fn handle_combo_selection(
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

pub(super) fn handle_start_position_click(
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

pub(super) fn handle_start_position_right_click(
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

pub(super) fn apply_skirmish_preferences(state: &mut SkirmishGameOptionsState) {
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

pub(super) fn write_skirmish_preferences(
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
