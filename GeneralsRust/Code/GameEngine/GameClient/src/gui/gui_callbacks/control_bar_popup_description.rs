//! ControlBarPopupDescription.cpp port.

use crate::game_text::GameText;
use crate::gui::control_bar::{CommandButton as LiveCommandButton, MAX_BUILD_QUEUE_BUTTONS};
use crate::gui::{
    AnimateWindowManager, AnimationType, GWS_PUSH_BUTTON, GWS_STATIC_TEXT, GWS_USER_WINDOW,
    GameFont, GameWindow, WindowLayout, WindowManager, WindowMsgHandled,
    get_display_string_manager,
};

use crate::message_stream::place_event_confirm::can_make_unit_for_place;
use game_engine::common::ini::command_definitions::CommandDefinitions;
use game_engine::common::ini::ini_command_button::CommandButton as IniCommandButton;
use game_engine::common::ini::ini_game_data::get_global_data;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::rts::get_science_store;
use game_engine::common::system::build_assistant::CanMakeType as BuildCanMakeType;
use game_engine::common::thing::module::Thing;
use game_engine::common::thing::thing_factory::get_thing_factory;
use gamelogic::commands::selection::get_selection_manager;
use gamelogic::helpers::TheThingFactory;
use gamelogic::object::registry::OBJECT_REGISTRY;
use gamelogic::player::Player;
use gamelogic::player::player_list;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use crate::ClientInstant as Instant;

mod upgrade_observer;
pub use upgrade_observer::{UpgradeTooltipObservation, UpgradeTooltipSource};

const TOOLTIP_LAYOUT_NAME: &str = "ControlBarPopupDescription.wnd";

#[derive(Default)]
pub(crate) struct TooltipState {
    layout: Option<Rc<RefCell<WindowLayout>>>,
    animate_manager: Option<AnimateWindowManager>,
    prev_window_id: Option<i32>,
    wait_start: Option<Instant>,
    wait_initialized: bool,
    show_layout: bool,
    use_animation: bool,
}

fn format_template(template: &str, values: &[String]) -> String {
    let mut result = template.to_string();
    for value in values {
        if let Some(pos) = result.find('%') {
            if pos + 1 < result.len() {
                let spec = result.as_bytes()[pos + 1] as char;
                if matches!(spec, 'd' | 's' | 'f') {
                    result.replace_range(pos..pos + 2, value);
                    continue;
                }
            }
            result.replace_range(pos..pos + 1, value);
        } else if result.is_empty() {
            result = value.clone();
        } else {
            result = format!("{result} {value}");
        }
    }
    result
}

fn resolve_local_player() -> Option<Arc<std::sync::RwLock<Player>>> {
    let __arc_bind = player_list();

    let list = __arc_bind.read().ok()?;
    list.get_local_player().cloned()
}

/// C++ TheControlBar->findCommandButton on the hovered bar's own catalog
/// (ControlBarPopupDescription.cpp populateBuildTooltipLayout). A window with
/// no bound owner resolves nothing from any other instance.
fn instance_ini_command_button(
    definitions: Option<&CommandDefinitions>,
    name: &str,
) -> Option<IniCommandButton> {
    definitions?.find_command_button(name)
}

fn resolve_command_button(
    window: &GameWindow,
    definitions: Option<&CommandDefinitions>,
) -> Option<(IniCommandButton, Option<u32>)> {
    if let Some(button) = window.get_user_data::<IniCommandButton>() {
        return Some((button.clone(), None));
    }
    if let Some(button) = window.get_user_data::<Arc<IniCommandButton>>() {
        return Some(((**button).clone(), None));
    }
    if let Some(button) = window.get_user_data::<LiveCommandButton>() {
        if let Some(ini) = instance_ini_command_button(definitions, &button.command_name) {
            return Some((ini, button.presentation_can_make_status));
        }
        let mut ini = IniCommandButton::default();
        ini.name = button.command_name.clone();
        ini.object = button.object.clone();
        ini.upgrade = button.upgrade.clone();
        ini.text_label = button.text_label.clone();
        ini.descriptive_text = button.descriptive_text.clone();
        ini.button_image = button.button_image.clone();
        ini.sciences_ids = button.sciences_ids.clone();
        ini.conflicting_label = button.conflicting_element.clone();
        return Some((ini, button.presentation_can_make_status));
    }
    if let Some(name) = window.get_user_data::<String>() {
        return instance_ini_command_button(definitions, name).map(|ini| (ini, None));
    }
    None
}

fn ensure_layout(
    state: &mut TooltipState,
    manager: &mut WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> Option<Rc<RefCell<WindowLayout>>> {
    if let Some(layout) = &state.layout {
        return Some(layout.clone());
    }

    let info = manager
        .create_windows_from_script(TOOLTIP_LAYOUT_NAME, effects)
        .ok()?;
    let layout = info.windows.first()?.borrow().get_layout()?;
    layout.borrow_mut().hide(manager, true);
    state.layout = Some(layout.clone());
    Some(layout)
}

fn update_animation(state: &mut TooltipState, manager: &mut WindowManager) {
    let Some(layout) = state.layout.as_ref() else {
        return;
    };
    let Some(animate) = state.animate_manager.as_mut() else {
        return;
    };

    if !state.show_layout && !animate.is_reversed() {
        animate.reverse_animate_window();
    } else if !state.show_layout {
        layout.borrow_mut().hide(manager, true);
        state.animate_manager = None;
        return;
    }

    let was_finished = animate.is_finished();
    animate.update();
    if animate.is_finished() && !was_finished && animate.is_reversed() {
        layout.borrow_mut().hide(manager, true);
        state.animate_manager = None;
    }
}

fn update_description_window(
    layout: &Rc<RefCell<WindowLayout>>,
    description: &str,
    manager: &mut WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let description_id =
        NameKeyGenerator::name_to_key("ControlBarPopupDescription.wnd:StaticTextDescription")
            as i32;
    let win = manager.get_window_by_id(description_id);
    let Some(win) = win else {
        return;
    };

    // Measure under a short-lived borrow. Hierarchy lookups and set_size must
    // not run while any tree window is already mutably (or immutably) held —
    // get_window_by_id walks roots with window.borrow().
    let (width, height, font) = {
        let win_ref = win.borrow();
        (win_ref.get_size().0, win_ref.get_size().1, win_ref.get_font().cloned())
    };
    let mut display_manager = get_display_string_manager();
    let display = display_manager.new_display_string();
    if let Some(font) = font.as_ref() {
        let font_desc = font.to_font_desc();
        let font_ref = {
            let font_library = crate::gui::get_font_library();
            let mut guard = match font_library.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.get_font(&font_desc).ok()
        };
        if let Some(font_ref) = font_ref {
            display.borrow_mut().set_font(font_ref);
        }
    }
    display.borrow_mut().set_word_wrap(width.saturating_sub(10));
    display.borrow_mut().set_text(description.to_string());
    let (_, new_height) = display.borrow_mut().get_size();
    display_manager.free_display_string(display);

    let diff = new_height - height;
    let parent = layout.borrow().get_first_window();
    let Some(parent) = parent else {
        return;
    };

    // Retail WND coordinates put the popup bottom at 401 and the bar top
    // at 416 on a 600-high screen. Resolve that gap from the current bar
    // each time, even if the bar moved while a parent was lent to dispatch.
    let (screen_w, screen_h) = manager.screen_size();
    let bar_top = manager
        .find_window_by_name("ControlBar.wnd:ControlBarParent")
        .and_then(|bar| bar.try_borrow().ok().map(|bar| bar.get_screen_position().1))
        .filter(|&y| y > 0)
        .unwrap_or(screen_h * 416 / 600);
    let (parent_width, parent_height) = parent.borrow().get_size();
    let bottom = (bar_top - screen_h * 15 / 600).clamp(0, screen_h);
    let popup_height = (parent_height + diff).max(102).min(screen_h);
    let adjusted_diff = popup_height - parent_height;
    let x = parent.borrow().get_position().0.clamp(0, (screen_w - parent_width).max(0));
    let mut popup = parent.borrow_mut();
    let _ = popup.set_size(parent_width, popup_height, effects);
    let _ = popup.set_position(x, (bottom - popup_height).max(0));
    drop(popup);

    let (desc_width, desc_height) = win.borrow().get_size();
    {
        let mut win_ref = win.borrow_mut();
        win_ref
            .set_size(desc_width, desc_height + adjusted_diff, effects)
            .ok();
        let _ = win_ref.set_text(description);
    }
}

fn leftover_append_line(description: &mut String, extra: &str) {
    if extra.is_empty() {
        return;
    }
    if !description.is_empty() {
        description.push('\n');
    }
    description.push_str(extra);
}

fn leftover_requires_list(
    prereq: &game_engine::common::rts::production_prerequisite::ProductionPrerequisite,
    player: &Player,
) -> String {
    let mut parts = Vec::new();
    for unit in prereq.get_unit_prereqs() {
        if unit.name.is_empty() {
            continue;
        }
        parts.push(unit.name.clone());
    }
    if prereq
        .get_science_prereqs()
        .iter()
        .any(|st| !player.has_science(*st))
    {
        parts.push(GameText::fetch("CONTROLBAR:GeneralsPromotion"));
    }
    parts.join("\n")
}

fn resolve_command_button_from_source(
    window: &GameWindow,
    source: UpgradeTooltipSource<'_>,
    definitions: Option<&CommandDefinitions>,
) -> Option<(IniCommandButton, Option<u32>)> {
    match source {
        UpgradeTooltipSource::Standalone => resolve_command_button(window, definitions),
        UpgradeTooltipSource::Receiving(observe) => {
            // Native windows bind the exact live command name. Missing receiving
            // catalog data is authoritative and never selects a global definition.
            let button = window.get_user_data::<LiveCommandButton>()?;
            let observed = observe(&button.command_name, &button.upgrade);
            observed
                .command
                .map(|command| (command, button.presentation_can_make_status))
        }
    }
}

fn leftover_first_selected_object_id() -> Option<u32> {
    let __arc_bind = player_list();

    let list = __arc_bind.read().ok()?;
    let index = list.get_local_player_index();
    if index < 0 {
        return None;
    }
    let manager = get_selection_manager();
    let manager = manager.read().ok()?;
    manager
        .get_player_selection_ref(index)
        .and_then(|selection| selection.get_selected_objects().first().copied())
}

fn leftover_append_presentation_can_make(
    description: &mut String,
    command_button: &IniCommandButton,
    presentation_can_make_status: Option<u32>,
) {
    if command_button.object.is_empty() {
        return;
    }
    let Some(status) = presentation_can_make_status else {
        return;
    };
    // C++ CanMakeType ordinals (BuildAssistant.h).
    const CANMAKE_NO_MONEY: u32 = 2;
    const CANMAKE_QUEUE_FULL: u32 = 4;
    const CANMAKE_PARKING_PLACES_FULL: u32 = 5;
    const CANMAKE_MAXED_OUT_FOR_PLAYER: u32 = 6;
    let key = match status {
        CANMAKE_NO_MONEY => Some("TOOLTIP:TooltipNotEnoughMoneyToBuild"),
        CANMAKE_QUEUE_FULL => Some("TOOLTIP:TooltipCannotPurchaseBecauseQueueFull"),
        CANMAKE_PARKING_PLACES_FULL => Some("TOOLTIP:TooltipCannotBuildUnitBecauseParkingFull"),
        CANMAKE_MAXED_OUT_FOR_PLAYER => {
            let is_struct = TheThingFactory::find_template(&command_button.object)
                .is_some_and(|t| t.is_kind_of(generals_sim::kind_of::classic::KindOf::Structure));
            Some(if is_struct {
                "TOOLTIP:TooltipCannotBuildBuildingBecauseMaximumNumber"
            } else {
                "TOOLTIP:TooltipCannotBuildUnitBecauseMaximumNumber"
            })
        }
        _ => None,
    };
    if let Some(key) = key {
        leftover_append_line(description, &format!("\n{}", GameText::fetch(key)));
    }
}

#[cfg(test)]
pub(crate) fn presentation_input_owner_tooltip_text(
    window: &GameWindow,
    definitions: Option<&CommandDefinitions>,
) -> String {
    let mut description = String::new();
    if let Some((command, status)) = resolve_command_button(window, definitions) {
        leftover_append_presentation_can_make(&mut description, &command, status);
    }
    description
}

fn leftover_append_can_make_and_overcharge(
    description: &mut String,
    command_button: &IniCommandButton,
    player: &Player,
    presentation_can_make_status: Option<u32>,
) {
    let Some(obj_id) = leftover_first_selected_object_id() else {
        leftover_append_presentation_can_make(
            description,
            command_button,
            presentation_can_make_status,
        );
        return;
    };
    let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
        leftover_append_presentation_can_make(
            description,
            command_button,
            presentation_can_make_status,
        );
        return;
    };
    let Ok(obj) = obj_arc.read() else {
        return;
    };
    if command_button
        .command
        .eq_ignore_ascii_case("TOGGLE_OVERCHARGE")
    {
        let active = obj
            .with_overcharge_behavior_interface(|overcharge| overcharge.is_overcharge_active())
            .unwrap_or(false);
        leftover_append_line(
            description,
            &GameText::fetch(if active {
                "TOOLTIP:TooltipNukeReactorOverChargeIsOn"
            } else {
                "TOOLTIP:TooltipNukeReactorOverChargeIsOff"
            }),
        );
        return;
    }
    if !command_button.object.is_empty() {
        if let Some(template) = TheThingFactory::find_template(&command_button.object) {
            match can_make_unit_for_place(&obj, template.as_ref(), None) {
                BuildCanMakeType::NoMoney => leftover_append_line(
                    description,
                    &format!(
                        "\n{}",
                        GameText::fetch("TOOLTIP:TooltipNotEnoughMoneyToBuild")
                    ),
                ),
                BuildCanMakeType::QueueFull => leftover_append_line(
                    description,
                    &format!(
                        "\n{}",
                        GameText::fetch("TOOLTIP:TooltipCannotPurchaseBecauseQueueFull")
                    ),
                ),
                BuildCanMakeType::ParkingPlacesFull => leftover_append_line(
                    description,
                    &format!(
                        "\n{}",
                        GameText::fetch("TOOLTIP:TooltipCannotBuildUnitBecauseParkingFull")
                    ),
                ),
                BuildCanMakeType::MaxedOutForPlayer => {
                    let key = if template.is_kind_of(generals_sim::kind_of::classic::KindOf::Structure) {
                        "TOOLTIP:TooltipCannotBuildBuildingBecauseMaximumNumber"
                    } else {
                        "TOOLTIP:TooltipCannotBuildUnitBecauseMaximumNumber"
                    };
                    leftover_append_line(description, &format!("\n{}", GameText::fetch(key)));
                }
                _ => {}
            }
        }
    } else if !command_button.upgrade.is_empty()
        && (command_button
            .command
            .eq_ignore_ascii_case("PLAYER_UPGRADE")
            || command_button
                .command
                .eq_ignore_ascii_case("OBJECT_UPGRADE"))
    {
        let queue_full = leftover_production_count_for_obj(&obj)
            .is_some_and(|count| count == MAX_BUILD_QUEUE_BUTTONS);
        if queue_full {
            leftover_append_line(
                description,
                &format!(
                    "\n{}",
                    GameText::fetch("TOOLTIP:TooltipCannotPurchaseBecauseQueueFull")
                ),
            );
        } else if !player
            .get_money()
            .can_afford(leftover_upgrade_cost(&command_button.upgrade))
        {
            leftover_append_line(
                description,
                &format!(
                    "\n{}",
                    GameText::fetch("TOOLTIP:TooltipNotEnoughMoneyToBuild")
                ),
            );
        }
    }
}

fn leftover_production_count_for_obj(obj: &gamelogic::object::Object) -> Option<usize> {
    let mut behavior = obj.get_production_update_interface()?;
    let mut guard = behavior.access().ok()?;
    let pu = guard.get_production_update_interface()?;
    Some(pu.get_queue_size())
}

fn leftover_upgrade_cost(upgrade_name: &str) -> i32 {
    gamelogic::upgrade::center::with_upgrade_center(|center| {
        center
            .find_upgrade(upgrade_name)
            .map(|template| template.get_cost())
            .unwrap_or(0)
    })
}

fn bound_build_cost(window: &GameWindow, command: &IniCommandButton) -> Option<u32> {
    let button = window.get_user_data::<LiveCommandButton>()?;
    if !button.object.eq_ignore_ascii_case(&command.object) {
        return None;
    }
    button.presentation_build_cost
}

fn populate_layout_for_command(
    layout: &Rc<RefCell<WindowLayout>>,
    command_button: &IniCommandButton,
    presentation_can_make_status: Option<u32>,
    presentation_build_cost: Option<u32>,
    manager: &mut WindowManager,
    upgrade_source: UpgradeTooltipSource<'_>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let mut name = String::new();
    let mut cost = String::new();
    let mut description = String::new();
    let mut cost_value: i32 = 0;

    let is_player_upgrade = command_button
        .command
        .eq_ignore_ascii_case("PLAYER_UPGRADE");
    let is_object_upgrade = command_button
        .command
        .eq_ignore_ascii_case("OBJECT_UPGRADE");
    let is_purchase_science = command_button
        .command
        .eq_ignore_ascii_case("PURCHASE_SCIENCE");

    let receiving_promotion = is_purchase_science
        && matches!(upgrade_source, UpgradeTooltipSource::Receiving(_));
    let player = if receiving_promotion { None } else { resolve_local_player() };
    let player_guard = player.as_ref().and_then(|player| player.read().ok());
    if receiving_promotion {
        // Science.ini may have been admitted before or after CSF publication.
        // Resolve labels still present, preserving already translated strings.
        let science_text = |value: &str| {
            let (text, found) = GameText::fetch_with_exists(value);
            if found { text } else { value.to_owned() }
        };
        name = science_text(&command_button.text_label);
        description = science_text(&command_button.descriptive_text);
        cost_value = command_button.purchase_cost;
        if cost_value > 0 {
            cost = format_template(&GameText::fetch("TOOLTIP:ScienceCost"), &[cost_value.to_string()]);
        }
    } else {
        if !command_button.descriptive_text.is_empty() {
            description = GameText::fetch(&command_button.descriptive_text);
        }
        if !command_button.text_label.is_empty() {
            name = GameText::fetch(&command_button.text_label);
        }
    }

    let mut fire_science_button = false;
    let mut science = None;
    if !receiving_promotion && !is_player_upgrade && !is_object_upgrade {
        if command_button.sciences_ids.len() > 1 {
            for (idx, st) in command_button.sciences_ids.iter().enumerate() {
                let missing = player_guard
                    .as_ref()
                    .map(|guard| !guard.has_science(*st))
                    .unwrap_or(false);
                if !is_purchase_science && missing && idx > 0 {
                    science = Some(command_button.sciences_ids[idx - 1]);
                    fire_science_button = true;
                    break;
                } else if is_purchase_science && missing {
                    science = Some(*st);
                    break;
                }
            }
        } else if let Some(st) = command_button.sciences_ids.first().copied() {
            science = Some(st);
            fire_science_button = !is_purchase_science;
        }
    }

    if !receiving_promotion && !command_button.descriptive_text.is_empty() {
        if let Some(player_guard) = player_guard.as_ref() {
            leftover_append_can_make_and_overcharge(
                &mut description,
                command_button,
                player_guard,
                presentation_can_make_status,
            );
        } else {
            // C++ ControlBarPopupDescription.cpp:318-354 appends the selected
            // producer's CanMake result. The live host freezes that result in
            // this command window instead of allocating a legacy crate Player.
            leftover_append_presentation_can_make(
                &mut description,
                command_button,
                presentation_can_make_status,
            );
        }
    }

    if let Some(science_id) = science.filter(|_| !fire_science_button) {
        if let Some(store) = get_science_store() {
            if let Some((science_name, science_desc)) = store.get_name_and_description(science_id) {
                name = science_name;
                description = science_desc;
                cost_value = store.get_science_purchase_cost(science_id);
                if cost_value > 0 {
                    let template = GameText::fetch("TOOLTIP:ScienceCost");
                    cost = format_template(&template, &[cost_value.to_string()]);
                }
            }
        }
    } else if !command_button.object.is_empty() && !is_purchase_science {
        // The driving world already quoted this template for its local player.
        // A zero quote is authoritative. Only standalone fixtures need the
        // legacy player/template cost calculation.
        cost_value = presentation_build_cost.unwrap_or(0).min(i32::MAX as u32) as i32;
        if let Some(player_guard) = player_guard.as_ref() {
            if let Ok(factory_guard) = get_thing_factory() {
                if let Some(template) = factory_guard.as_ref()
                    .and_then(|factory| factory.find_template(&command_button.object, true))
                {
                    if presentation_build_cost.is_none() && matches!(upgrade_source, UpgradeTooltipSource::Standalone) {
                        cost_value = template.calc_cost_to_build(Some(&**player_guard as &dyn Thing));
                    }
                    let mut requires = String::new();
                    for prereq in template.get_prereqs() {
                        let list = leftover_requires_list(prereq, player_guard);
                        if list.is_empty() {
                            continue;
                        }
                        if !requires.is_empty() {
                            requires.push_str(", ");
                        }
                        requires.push_str(&list);
                    }
                    if !requires.is_empty() {
                        let req_template = GameText::fetch("CONTROLBAR:Requirements");
                        leftover_append_line(
                            &mut description,
                            &format_template(&req_template, &[requires]),
                        );
                    }
                }
            }
        }
        if cost_value > 0 {
            let template_text = GameText::fetch("TOOLTIP:Cost");
            cost = format_template(&template_text, &[cost_value.to_string()]);
        }
    } else if !command_button.upgrade.is_empty() {
        // Receiving observation is selected before any formatter/GUI callback.
        // Its same-operation catalog lookup has released its service guard.
        let observed = match upgrade_source {
            UpgradeTooltipSource::Receiving(observe) => observe(
                command_button.name.as_str(),
                command_button.upgrade.as_str(),
            ),
            UpgradeTooltipSource::Standalone => {
                let template = gamelogic::upgrade::center::with_upgrade_center(|center| {
                    center.find_upgrade(command_button.upgrade.as_str())
                });
                let completed = template.as_ref().is_some_and(|template| {
                    player_guard
                        .as_ref()
                        .is_some_and(|guard| guard.has_upgrade_complete(template.as_ref()))
                });
                let selected = (!completed)
                    .then(leftover_first_selected_object_id)
                    .flatten()
                    .and_then(|id| OBJECT_REGISTRY.get_object(id));
                let object = selected.as_ref().and_then(|object| object.read().ok());
                let object_completed = template.as_ref().is_some_and(|template| {
                    object
                        .as_ref()
                        .is_some_and(|object| object.has_upgrade(template))
                });
                let object_affected = template.as_ref().and_then(|template| {
                    object
                        .as_ref()
                        .map(|object| object.affected_by_upgrade(template))
                });
                UpgradeTooltipObservation {
                    command: None,
                    template,
                    completed,
                    object_completed,
                    object_affected,
                }
            }
        };
        if let Some(template) = observed.template {
            // Source422–470: only after Player mask misses, inspect the first
            // selected Object; an OBJECT conflict is !affectedByUpgrade.
            let has_upgrade = observed.completed || observed.object_completed;
            let conflicting =
                !observed.completed && is_object_upgrade && observed.object_affected == Some(false);
            let missing_science = player_guard.as_ref().is_some_and(|guard| {
                command_button
                    .sciences_ids
                    .iter()
                    .any(|st| !guard.has_science(*st))
            });
            if conflicting && !has_upgrade {
                description = GameText::fetch(if command_button.conflicting_label.is_empty() {
                    "TOOLTIP:HasConflictingUpgradeDefault"
                } else {
                    &command_button.conflicting_label
                });
            } else if has_upgrade && (is_player_upgrade || is_object_upgrade) {
                if !command_button.purchased_label.is_empty() {
                    description = GameText::fetch(&command_button.purchased_label);
                } else {
                    description = GameText::fetch("TOOLTIP:AlreadyUpgradedDefault");
                }
            } else if !has_upgrade {
                // C++ upgradeTemplate->calcCostToBuild(player) == m_cost.
                cost_value = template.get_cost();
                if cost_value > 0 {
                    let template_text = GameText::fetch("TOOLTIP:Cost");
                    cost = format_template(&template_text, &[cost_value.to_string()]);
                }
                if missing_science {
                    let req_template = GameText::fetch("CONTROLBAR:Requirements");
                    leftover_append_line(
                        &mut description,
                        &format_template(
                            &req_template,
                            &[GameText::fetch("CONTROLBAR:GeneralsPromotion")],
                        ),
                    );
                }
            }
        }
    }

    let name_id =
        NameKeyGenerator::name_to_key("ControlBarPopupDescription.wnd:StaticTextName") as i32;
    let cost_id =
        NameKeyGenerator::name_to_key("ControlBarPopupDescription.wnd:StaticTextCost") as i32;

    {
        if let Some(win) = manager.get_window_by_id(name_id) {
            let _ = win.borrow_mut().set_text(&name);
        }
        if let Some(win) = manager.get_window_by_id(cost_id) {
            if cost_value > 0 {
                let _ = win.borrow_mut().show();
                let _ = win.borrow_mut().set_text(&cost);
            } else {
                let _ = win.borrow_mut().hide_without_manager_side_effects(true);
                manager.window_hiding(&win);
            }
        }
    }

    update_description_window(layout, &description, manager, effects);
}

// ControlBarPopupDescription.cpp:551–565 uses the same local or observed
// player's Energy as the bar. Keep that pair on its owning WND so a tooltip
// never has to parse localized text or consult a different game instance.
#[derive(Clone, Copy)]
struct PowerTooltip {
    produced: i32,
    consumed: i32,
}

pub(crate) fn bind_power_tooltip(window: &mut GameWindow, produced: i32, consumed: i32) {
    let snapshot = PowerTooltip { produced, consumed };
    if let Some(current) = window.get_user_data_mut::<PowerTooltip>() {
        *current = snapshot;
    } else {
        window.set_user_data(snapshot);
    }
}

pub(crate) fn power_tooltip_description(window: &GameWindow, template: &str) -> String {
    let (produced, consumed) = if let Some(power) = window.get_user_data::<PowerTooltip>() {
        (power.produced, power.consumed)
    } else {
        // Standalone WND callbacks may run before the first bar update.
        resolve_local_player()
            .as_ref()
            .and_then(|player| player.read().ok())
            .map(|guard| {
                let energy = guard.get_energy();
                (energy.production(), energy.consumption())
            })
            .unwrap_or((0, 0))
    };
    format_template(template, &[produced.to_string(), consumed.to_string()])
}

fn populate_layout_for_window(
    layout: &Rc<RefCell<WindowLayout>>,
    tooltip_window: &GameWindow,
    _state: &mut TooltipState,
    manager: &mut WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let mut name = String::new();
    let mut description = String::new();

    let money_id = NameKeyGenerator::name_to_key("ControlBar.wnd:MoneyDisplay") as i32;
    let power_id = NameKeyGenerator::name_to_key("ControlBar.wnd:PowerWindow") as i32;
    let exp_id = NameKeyGenerator::name_to_key("ControlBar.wnd:GeneralsExp") as i32;

    if tooltip_window.get_id() == money_id {
        name = GameText::fetch("CONTROLBAR:Money");
        description = GameText::fetch("CONTROLBAR:MoneyDescription");
    } else if tooltip_window.get_id() == power_id {
        name = GameText::fetch("CONTROLBAR:Power");
        description = power_tooltip_description(
            tooltip_window,
            &GameText::fetch("CONTROLBAR:PowerDescription"),
        );
    } else if tooltip_window.get_id() == exp_id
        || tooltip_window.get_name() == "ControlBar.wnd:ExpBarForeground"
    {
        name = GameText::fetch("CONTROLBAR:GeneralsExp");
        description = GameText::fetch("CONTROLBAR:GeneralsExpDescription");
    } else {
        return;
    }

    let name_id =
        NameKeyGenerator::name_to_key("ControlBarPopupDescription.wnd:StaticTextName") as i32;
    let cost_id =
        NameKeyGenerator::name_to_key("ControlBarPopupDescription.wnd:StaticTextCost") as i32;

    {
        if let Some(win) = manager.get_window_by_id(name_id) {
            let _ = win.borrow_mut().set_text(&name);
        }
        if let Some(win) = manager.get_window_by_id(cost_id) {
            let _ = win.borrow_mut().hide_without_manager_side_effects(true);
            manager.window_hiding(&win);
        }
    }

    update_description_window(layout, &description, manager, effects);
}

pub fn show_build_tooltip_layout(
    state: &mut TooltipState,
    cmd_button: Rc<RefCell<GameWindow>>,
    definitions: Option<&CommandDefinitions>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    if effects.ui().tooltips_disabled_at(effects.logic_frame()) {
        return WindowMsgHandled::Ignored;
    }
    effects.with_manager(|manager, effects| {
        show_build_tooltip_layout_owned(state, manager, cmd_button, definitions, effects)
    })
}

pub(crate) fn show_build_tooltip_layout_owned(
    state: &mut TooltipState,
    manager: &mut WindowManager,
    cmd_button: Rc<RefCell<GameWindow>>,
    definitions: Option<&CommandDefinitions>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    show_build_tooltip_layout_with_upgrade_source(
        state,
        manager,
        cmd_button,
        UpgradeTooltipSource::Standalone,
        definitions,
        effects,
    )
}

pub(crate) fn show_build_tooltip_layout_with_upgrade_source(
    state: &mut TooltipState,
    manager: &mut WindowManager,
    cmd_button: Rc<RefCell<GameWindow>>,
    upgrade_source: UpgradeTooltipSource<'_>,
    definitions: Option<&CommandDefinitions>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    let layout = match ensure_layout(state, manager, effects) {
        Some(layout) => layout,
        None => return WindowMsgHandled::Ignored,
    };

    let window_id = cmd_button.borrow().get_id();
    let delay_ms = cmd_button.borrow().get_tooltip_delay().max(0) as u64;
    if state.prev_window_id == Some(window_id) {
        state.show_layout = true;
        if !state.wait_initialized {
            if let Some(start) = state.wait_start {
                if start.elapsed() >= Duration::from_millis(delay_ms) {
                    state.wait_initialized = true;
                } else {
                    return WindowMsgHandled::Ignored;
                }
            } else {
                state.wait_start = Some(Instant::now());
                return WindowMsgHandled::Ignored;
            }
        }
    } else if let Some(layout) = state.layout.as_ref() {
        if !layout.borrow().is_hidden() {
            if let Some(manager) = state.animate_manager.as_mut() {
                if !manager.is_reversed() {
                    manager.reverse_animate_window();
                    return WindowMsgHandled::Handled;
                }
            }
            layout.borrow_mut().hide(manager, true);
            state.prev_window_id = None;
            return WindowMsgHandled::Handled;
        }
        // C++ first hover of a new window starts the wait and returns.
        state.prev_window_id = Some(window_id);
        state.wait_start = Some(Instant::now());
        state.wait_initialized = false;
        state.show_layout = true;
        return WindowMsgHandled::Ignored;
    } else {
        state.prev_window_id = Some(window_id);
        state.wait_start = Some(Instant::now());
        state.wait_initialized = false;
        state.show_layout = true;
        return WindowMsgHandled::Ignored;
    }

    state.show_layout = true;
    state.prev_window_id = Some(window_id);

    let is_button = (cmd_button.borrow().get_style() & GWS_PUSH_BUTTON) != 0;
    if is_button {
        if let Some((command_button, status)) =
            resolve_command_button_from_source(&cmd_button.borrow(), upgrade_source, definitions)
        {
            populate_layout_for_command(
                &layout,
                &command_button,
                status,
                bound_build_cost(&cmd_button.borrow(), &command_button),
                manager,
                upgrade_source,
                effects,
            );
        }
    } else if (cmd_button.borrow().get_style() & (GWS_USER_WINDOW | GWS_STATIC_TEXT)) != 0 {
        populate_layout_for_window(&layout, &cmd_button.borrow(), state, manager, effects);
    } else {
        return WindowMsgHandled::Ignored;
    }

    layout.borrow_mut().hide(manager, false);

    let animate = get_global_data()
        .map(|data| data.read().animate_windows)
        .unwrap_or(true);
    if state.use_animation && animate {
        let mut manager = AnimateWindowManager::new();
        manager.reset();
        if let Some(window) = layout.borrow().get_first_window() {
            manager.register_window(window, AnimationType::SlideRightFast, true, 200, 0);
        }
        state.animate_manager = Some(manager);
    }

    WindowMsgHandled::Handled
}

pub fn repopulate_build_tooltip_layout(
    state: &mut TooltipState,
    definitions: Option<&CommandDefinitions>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    let Some(layout) = state.layout.clone() else {
        return WindowMsgHandled::Ignored;
    };
    let Some(prev_id) = state.prev_window_id else {
        return WindowMsgHandled::Ignored;
    };
    let prev_window = effects.with_manager(|manager, effects| manager.get_window_by_id(prev_id));
    let Some(prev_window) = prev_window else {
        return WindowMsgHandled::Ignored;
    };
    if (prev_window.borrow().get_style() & GWS_PUSH_BUTTON) == 0 {
        return WindowMsgHandled::Ignored;
    }
    if let Some((command_button, status)) = resolve_command_button(&prev_window.borrow(), definitions) {
        effects.with_manager(|manager, effects| {
            populate_layout_for_command(
                &layout,
                &command_button,
                status,
                bound_build_cost(&prev_window.borrow(), &command_button),
                manager,
                UpgradeTooltipSource::Standalone,
                effects,
            )
        });
        return WindowMsgHandled::Handled;
    }
    WindowMsgHandled::Ignored
}

pub fn hide_build_tooltip_layout(
    state: &mut TooltipState,
    manager: &mut WindowManager,
) -> WindowMsgHandled {
    hide_build_tooltip_layout_owned(state, manager)
}
fn hide_build_tooltip_layout_owned(
    state: &mut TooltipState,
    manager: &mut WindowManager,
) -> WindowMsgHandled {
    state.show_layout = false;
    if let Some(manager) = state.animate_manager.as_mut() {
        if manager.is_reversed() {
            return WindowMsgHandled::Handled;
        }
        manager.reverse_animate_window();
        return WindowMsgHandled::Handled;
    }
    if let Some(layout) = state.layout.as_ref() {
        layout.borrow_mut().hide(manager, true);
    }
    state.prev_window_id = None;
    state.animate_manager = None;
    WindowMsgHandled::Handled
}

pub fn delete_build_tooltip_layout(
    state: &mut TooltipState,
    manager: &mut WindowManager,
) -> WindowMsgHandled {
    delete_build_tooltip_layout_owned(state, manager)
}
pub(crate) fn delete_build_tooltip_layout_owned(
    state: &mut TooltipState,
    manager: &mut WindowManager,
) -> WindowMsgHandled {
    state.show_layout = false;
    state.prev_window_id = None;
    if let Some(layout) = state.layout.as_ref() {
        layout.borrow_mut().hide(manager, true);
    }
    state.animate_manager = None;
    WindowMsgHandled::Handled
}

/// ControlBar.cpp1286-1288 hides the layout and clears its show flag.
/// The separate tooltip animator and wait/window identity remain unchanged.
pub(crate) fn reset_build_tooltip_layout_owned(
    state: &mut TooltipState,
    manager: &mut WindowManager,
) {
    if let Some(layout) = state.layout.as_ref() {
        layout.borrow_mut().hide(manager, true);
    }
    state.show_layout = false;
}

/// ControlBar.cpp1398 runs the retained layout callback only while visible,
/// then clears the per-update hover observation. No detached/global owner.
pub(crate) fn update_build_tooltip_layout_owned(
    state: &mut TooltipState,
    game_ending: bool,
    manager: &mut WindowManager,
) {
    if !state
        .layout
        .as_ref()
        .is_some_and(|layout| !layout.borrow().is_hidden())
    {
        return;
    }
    if game_ending {
        hide_build_tooltip_layout_owned(state, manager);
    }
    let animate = get_global_data()
        .map(|data| data.read().animate_windows)
        .unwrap_or(true);
    if !state.show_layout && (!animate || !state.use_animation) {
        delete_build_tooltip_layout_owned(state, manager);
    } else {
        update_animation(state, manager);
    }
    state.show_layout = false;
}

pub fn update_build_tooltip_layout(
    state: &mut TooltipState,
    manager: &mut WindowManager,
) -> WindowMsgHandled {
    update_animation(state, manager);
    WindowMsgHandled::Handled
}

#[cfg(test)]
mod presentation_can_make_popup_tests {
    use super::*;
use crate::gui::game_window::WindowEventEffects;

    #[test]
    fn host_popup_shows_bound_denials_without_legacy_player() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was owner.with_scope

                // C++ ControlBarPopupDescription.cpp:318-354 appends the selected
                // producer's CanMake denial to this command's actual description.
                // In the host, those exact facts come from the bound window payload.
                struct RestorePlayers(Option<gamelogic::player::PlayerList>);
                impl Drop for RestorePlayers {
                    fn drop(&mut self) {
                        *player_list().write().unwrap() = self.0.take().unwrap();
                    }
                }
                let saved = std::mem::replace(
                    &mut *player_list().write().unwrap(),
                    gamelogic::player::PlayerList::new(),
                );
                let _restore = RestorePlayers(Some(saved));
                assert_eq!(
                    game_engine::common::thing::thing_factory::load_templates_from_ini_text(
                        "Object OwnerHostPopupTank\n  KindOf = VEHICLE SELECTABLE\nEnd\nObject OwnerHostPopupStructure\n  KindOf = STRUCTURE SELECTABLE\nEnd\n",
                        "OwnedPopupFixture",
                    ),
                    2,
                );
                assert!(
                    !TheThingFactory::find_template("OwnerHostPopupTank")
                        .unwrap()
                        .is_kind_of(generals_sim::kind_of::classic::KindOf::Structure)
                );
                assert!(
                    TheThingFactory::find_template("OwnerHostPopupStructure")
                        .unwrap()
                        .is_kind_of(generals_sim::kind_of::classic::KindOf::Structure)
                );
                let mut owned_windows = None;
                owner.with_manager(|wm| {
                    WindowEventEffects::with_standalone(|effects| wm.destroy_all_windows(effects));
                    let parent = wm.test_create_window(None, 0, 0, 500, 150).unwrap();
                    parent.borrow_mut().set_id(NameKeyGenerator::name_to_key(
                        "ControlBarPopupDescription.wnd:Parent",
                    ) as i32);
                    let description = wm.test_create_window(Some(&parent), 0, 0, 480, 120).unwrap();
                    description
                        .borrow_mut()
                        .set_id(NameKeyGenerator::name_to_key(
                            "ControlBarPopupDescription.wnd:StaticTextDescription",
                        ) as i32);
                    let cost = wm.test_create_window(Some(&parent), 0, 0, 80, 20).unwrap();
                    cost.borrow_mut().set_id(NameKeyGenerator::name_to_key(
                        "ControlBarPopupDescription.wnd:StaticTextCost",
                    ) as i32);
                    owned_windows = Some((parent, description, cost));
                });
                let (parent, description, cost) = owned_windows.unwrap();
                assert_ne!(parent.borrow().get_id(), description.borrow().get_id());
                let layout = Rc::new(RefCell::new(WindowLayout::new(
                    "OwnedPopupFixture".to_owned(),
                )));
                layout.borrow_mut().add_window(parent);
                let mut command_window = GameWindow::new();
                for (object, status, key) in [
                    (
                        "OwnerHostPopupTank",
                        Some(2),
                        Some("TOOLTIP:TooltipNotEnoughMoneyToBuild"),
                    ),
                    (
                        "OwnerHostPopupTank",
                        Some(4),
                        Some("TOOLTIP:TooltipCannotPurchaseBecauseQueueFull"),
                    ),
                    (
                        "OwnerHostPopupTank",
                        Some(5),
                        Some("TOOLTIP:TooltipCannotBuildUnitBecauseParkingFull"),
                    ),
                    (
                        "OwnerHostPopupTank",
                        Some(6),
                        Some("TOOLTIP:TooltipCannotBuildUnitBecauseMaximumNumber"),
                    ),
                    (
                        "OwnerHostPopupStructure",
                        Some(6),
                        Some("TOOLTIP:TooltipCannotBuildBuildingBecauseMaximumNumber"),
                    ),
                    ("OwnerHostPopupTank", Some(0), None),
                    ("OwnerHostPopupTank", None, None),
                ] {
                    command_window.set_user_data(LiveCommandButton {
                        command_name: "OwnerHostPopupBuild".to_owned(),
                        object: object.to_owned(),
                        descriptive_text: "OwnerHostPopupBaseDescription".to_owned(),
                        presentation_can_make_status: status,
                        presentation_build_cost: status.map(|_| 875),
                        ..LiveCommandButton::default()
                    });
                    let (command, frozen_status) = resolve_command_button(&command_window, None).unwrap();
                    owner.with_manager(|manager| {
                        WindowEventEffects::with_standalone(|effects| populate_layout_for_command(
                            &layout,
                            &command,
                            frozen_status,
                            bound_build_cost(&command_window, &command),
                            manager,
                            UpgradeTooltipSource::Standalone,
                        effects))
                    });
                    if status.is_some() {
                        assert!(!cost.borrow().is_hidden());
                        assert_eq!(cost.borrow().get_text(),
                            format_template(&GameText::fetch("TOOLTIP:Cost"), &["875".into()]));
                    } else {
                        assert!(cost.borrow().is_hidden());
                    }
                    let text = description.borrow().get_text().to_owned();
                    if let Some(key) = key {
                        assert!(
                            text.contains(&GameText::fetch(key)),
                            "status {status:?} must reach the actual popup description: {text}"
                        );
                    } else {
                        assert_eq!(text, GameText::fetch("OwnerHostPopupBaseDescription"));
                    }
                }

        }
    }
}

#[cfg(test)]
#[path = "control_bar_popup_description/owner_tests.rs"]
mod owner_tests;
