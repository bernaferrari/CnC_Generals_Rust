//! Control-bar observer helpers.
//!
//! Ported from `ControlBarObserver.cpp`.

use super::ControlBarContext;
use super::control_bar::ControlBar;
use crate::game_text::GameText;
use crate::gui::game_window::{Image, WindowStatus};
use crate::gui::{GameWindow, WindowMessage, WindowMsgHandled};
use game_engine::common::name_key_generator::NameKeyGenerator;
use gamelogic::helpers::{ClientVisualHandle, TheGameLogic};
use gamelogic::player::{PlayerType, player_list as logic_player_list};

const MAX_OBSERVER_BUTTONS: usize = 8;

/// KindOf bits matching C++ KindOf.h (`ALLOW_SURRENDER` off) used by
/// `populateObserverInfoWindow`.
const KINDOF_SCORE: u128 = 1u128 << 35;
const KINDOF_STRUCTURE: u128 = 1u128 << 7;
const KINDOF_SCORE_CREATE: u128 = 1u128 << 36;
const KINDOF_SCORE_DESTROY: u128 = 1u128 << 37;

/// Populate observer-specific commands.
///
/// The legacy C++ observer UI primarily drives a player-list window; command buttons are sourced
/// from an observer command set when present.
pub(super) fn populate_observer_commands(
    context: &mut ControlBarContext,
    bar: &ControlBar,
) -> Result<(), Box<dyn std::error::Error>> {
    // Ownerless-harness fallback gate: an unbound bar never populates, even
    // when its canonical catalog is bound without the world bridge.
    if bar.control_bar_bridge().is_none() {
        return Ok(());
    }
    let Some(definitions) = bar.command_definitions() else {
        return Ok(());
    };

    let observer_set_names = [
        "Observer",
        "OBSERVER",
        "MultiPlayerObserver",
        "MULTIPLAYEROBSERVER",
    ];

    for set_name in observer_set_names {
        // C++ `TheControlBar->findCommandSet` exact lookup against this
        // engine's own parsed catalog (the four names cover the authored
        // case variants); slot contents apply this bar's synced overrides.
        let Some(set) = definitions.find_command_set(set_name) else {
            continue;
        };

        for slot in 0..set.buttons.len() {
            let Some(name) = bar.receiving_command_slot(&set, slot) else {
                continue;
            };
            // C++ rejects missing slot buttons at parse time; a name with no
            // authored definition contributes nothing rather than a degraded
            // fallback button.
            if let Some(definition) = definitions.find_command_button(name) {
                ControlBar::push_command_if_missing(
                    context,
                    ControlBar::command_from_definition(&definition),
                );
            }
        }
        break;
    }

    Ok(())
}

/// C++ `ControlBar::initObserverControls` — cache list/info windows after ControlBar.wnd load.
pub fn init_observer_controls(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        let _ = receiving_manager.find_window_by_name("ControlBar.wnd:ObserverPlayerInfoWindow");
        let _ = receiving_manager.find_window_by_name("ControlBar.wnd:ObserverPlayerListWindow");
        for i in 0..MAX_OBSERVER_BUTTONS {
            let _ =
                receiving_manager.find_window_by_name(&format!("ControlBar.wnd:ButtonPlayer{i}"));
            let _ = receiving_manager
                .find_window_by_name(&format!("ControlBar.wnd:StaticTextPlayer{i}"));
        }
        let _ = receiving_manager.find_window_by_name("ControlBar.wnd:StaticTextNumberOfUnits");
        let _ = receiving_manager.find_window_by_name("ControlBar.wnd:StaticTextNumberOfBuildings");
        let _ =
            receiving_manager.find_window_by_name("ControlBar.wnd:StaticTextNumberOfUnitsKilled");
        let _ = receiving_manager.find_window_by_name("ControlBar.wnd:StaticTextNumberOfUnitsLost");
        let _ = receiving_manager.find_window_by_name("ControlBar.wnd:StaticTextPlayerName");
        let _ = receiving_manager.find_window_by_name("ControlBar.wnd:WinFlag");
        let _ = receiving_manager.find_window_by_name("ControlBar.wnd:WinGeneralPortrait");
        let _ = NameKeyGenerator::name_to_key("ControlBar.wnd:ButtonCancel");
        for i in 0..MAX_OBSERVER_BUTTONS {
            let _ = NameKeyGenerator::name_to_key(&format!("ControlBar.wnd:ButtonPlayer{i}"));
        }
    })(receiving_manager);
}

/// Record the observed player on the receiving `InGameUISubsystem` (when the
/// caller holds it) and on the standalone Core ingress.
pub fn set_observer_look_at_player(
    ui: Option<&mut crate::core::subsystems::InGameUISubsystem>,
    index: Option<i32>,
) {
    let mut published_to_world = false;
    if let Some(ui) = ui {
        ui.control_bar_observer_look_at = index;
        if let Some(world) = ui.logic_world() {
            ClientVisualHandle::new(world)
                .observer_target_port()
                .set_observer_look_at(index);
            published_to_world = true;
        }
    }
    if !published_to_world {
        crate::helpers::set_legacy_core_control_bar_observer_look_at(index);
    }
}

pub fn observer_look_at_player_index(
    ui: Option<&crate::core::subsystems::InGameUISubsystem>,
) -> Option<i32> {
    if let Some(ui) = ui {
        return ui.control_bar_observer_look_at;
    }
    // Standalone Core / callers without the receiving UI: legacy ingress.
    crate::helpers::TheControlBar::get_observer_look_at_player_index()
}

/// C++ ControlBar.cpp switchToContext hide matrix (2135-2137, 2186-2188,
/// 2229-2231, 2250-2252, 2272-2274): every non-observer context keeps both
/// observer context parents hidden, so the StaticTextObs "Units / Buildings /
/// Units Lost" observer labels never show during normal play.
pub fn hide_observer_context_windows(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    hide_named(
        "ControlBar.wnd:ObserverPlayerInfoWindow",
        true,
        receiving_manager,
    );
    hide_named(
        "ControlBar.wnd:ObserverPlayerListWindow",
        true,
        receiving_manager,
    );
}

/// Same as `hide_observer_context_windows` plus the OCL timer window
/// (C++ ControlBar.cpp:2135, 2186, 2229, 2250, 2272 — CB_CONTEXT_NONE through
/// CB_CONTEXT_MULTI_SELECT all hide CP_OCL_TIMER as well). Used by contexts
/// that do not own the OCL timer display.
pub fn hide_observer_and_ocl_context_windows(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    hide_observer_context_windows(receiving_manager);
    hide_named("ControlBar.wnd:OCLTimerWindow", true, receiving_manager);
}

fn hide_named(
    name: &str,
    hidden: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        if let Some(win) = receiving_manager.find_window_by_name(name) {
            let _ = win.borrow_mut().hide(hidden, receiving_manager);
        }
    })(receiving_manager);
}

fn set_named_text(
    name: &str,
    text: &str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        if let Some(win) = receiving_manager.find_window_by_name(name) {
            let _ = win.borrow_mut().set_text(text);
        }
    })(receiving_manager);
}
fn pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn apply_enabled_image(
    name: &str,
    image_name: &str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if image_name.is_empty() {
        return;
    }
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        let Some(image) = receiving_manager.win_find_image(image_name) else {
            return;
        };
        if let Some(win) = receiving_manager.find_window_by_name(name) {
            let _ = win.borrow_mut().set_enabled_image(0, image);
            win.borrow_mut().set_status(WindowStatus::IMAGE);
        }
    })(receiving_manager);
}

/// C++ `ControlBar::populateObserverList`.
pub fn populate_observer_list(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
    init_observer_controls(receiving_manager);

    hide_named(
        "ControlBar.wnd:ObserverPlayerInfoWindow",
        true,
        receiving_manager,
    );
    hide_named(
        "ControlBar.wnd:ObserverPlayerListWindow",
        false,
        receiving_manager,
    );
    hide_named("ControlBar.wnd:CommandWindow", true, receiving_manager);
    hide_named("ControlBar.wnd:BeaconWindow", true, receiving_manager);
    hide_named(
        "ControlBar.wnd:UnderConstructionWindow",
        true,
        receiving_manager,
    );
    hide_named("ControlBar.wnd:OCLTimerWindow", true, receiving_manager);

    let multiplayer = TheGameLogic::is_in_multiplayer_game();
    let mut current_button = 0usize;
    let player_list = logic_player_list();
    let player_count = player_list
        .read()
        .map(|list| list.get_player_count())
        .unwrap_or(0);

    for i in 0..player_count {
        if current_button >= MAX_OBSERVER_BUTTONS {
            break;
        }
        let player_arc = player_list
            .read()
            .ok()
            .and_then(|list| list.get_player(i as i32).cloned());
        let Some(player_arc) = player_arc else {
            continue;
        };
        let Ok(player) = player_arc.read() else {
            continue;
        };
        if player.is_player_observer() {
            continue;
        }
        if !multiplayer && player.get_player_type() != PlayerType::Human {
            continue;
        }

        let display_name = player.get_player_display_name().clone();
        let pc = player.get_player_color();
        let color = pack_rgba(pc.r, pc.g, pc.b, pc.a);
        let enabled_image = player
            .get_player_template()
            .map(|template| template.get_enabled_image().to_string())
            .unwrap_or_default();
        let is_ai_player = player.get_player_type() == PlayerType::Computer;
        let team_label = if multiplayer {
            let team = receiving_manager
                .observer_slot_team(current_button)
                .map(|(slot_ai, team_number)| format_observer_team_key(slot_ai, team_number))
                .unwrap_or_else(|| format_observer_team_key(is_ai_player, -1));
            GameText::fetch(&team)
        } else {
            String::new()
        };
        drop(player);

        let button_name = format!("ControlBar.wnd:ButtonPlayer{current_button}");
        let text_name = format!("ControlBar.wnd:StaticTextPlayer{current_button}");
        (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
            if let Some(button) = receiving_manager.find_window_by_name(&button_name) {
                {
                    let mut win = button.borrow_mut();
                    win.set_user_data(i as i32);
                    win.set_tooltip(&display_name);
                    win.set_status(WindowStatus::USE_OVERLAY_STATES);
                    let _ = win.hide(false, receiving_manager);
                }
            }
            if let Some(text) = receiving_manager.find_window_by_name(&text_name) {
                let mut win = text.borrow_mut();
                win.set_enabled_text_colors(color, 0xFF00_0000);
                let label = if multiplayer && !team_label.is_empty() {
                    format_observer_player_label(
                        &GameText::fetch("CONTROLBAR:ObsPlayerLabel"),
                        &display_name,
                        &team_label,
                    )
                } else {
                    display_name.clone()
                };
                let _ = win.set_text(&label);
                let _ = win.hide(false, receiving_manager);
            }
        })(receiving_manager);
        apply_enabled_image(&button_name, &enabled_image, receiving_manager);

        current_button += 1;
        if !multiplayer {
            break;
        }
    }

    for rest in current_button..MAX_OBSERVER_BUTTONS {
        hide_named(
            &format!("ControlBar.wnd:ButtonPlayer{rest}"),
            true,
            receiving_manager,
        );
        hide_named(
            &format!("ControlBar.wnd:StaticTextPlayer{rest}"),
            true,
            receiving_manager,
        );
    }
}

/// C++ `ControlBar::populateObserverInfoWindow`.
pub fn populate_observer_info_window(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    populate_observer_info_window_for_target(observer_look_at_player_index(None), receiving_manager);
}
pub(crate) fn populate_observer_info_window_for_target(
    target: Option<i32>,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    init_observer_controls(receiving_manager);

    let info_hidden = (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        receiving_manager
            .find_window_by_name("ControlBar.wnd:ObserverPlayerInfoWindow")
            .map(|win| win.borrow().is_hidden())
            .unwrap_or(true)
    })(receiving_manager);
    if info_hidden {
        return;
    }

    let Some(index) = target else {
        hide_named(
            "ControlBar.wnd:ObserverPlayerInfoWindow",
            true,
            receiving_manager,
        );
        hide_named(
            "ControlBar.wnd:ObserverPlayerListWindow",
            false,
            receiving_manager,
        );
        populate_observer_list(receiving_manager);
        return;
    };

    let player_list = logic_player_list();
    let player_arc = player_list
        .read()
        .ok()
        .and_then(|list| list.get_player(index).cloned());
    let Some(player_arc) = player_arc else {
        hide_named(
            "ControlBar.wnd:ObserverPlayerInfoWindow",
            true,
            receiving_manager,
        );
        hide_named(
            "ControlBar.wnd:ObserverPlayerListWindow",
            false,
            receiving_manager,
        );
        populate_observer_list(receiving_manager);
        return;
    };
    let Ok(player) = player_arc.read() else {
        return;
    };

    let num_units = player.count_objects_by_kindof(KINDOF_SCORE, KINDOF_STRUCTURE);
    let num_buildings = player.count_objects_by_kindof(KINDOF_SCORE | KINDOF_STRUCTURE, 0)
        + player.count_objects_by_kindof(KINDOF_SCORE_CREATE | KINDOF_STRUCTURE, 0)
        + player.count_objects_by_kindof(KINDOF_SCORE_DESTROY | KINDOF_STRUCTURE, 0);
    let score_keeper = player.get_score_keeper();
    let units_killed = score_keeper.get_total_units_destroyed();
    let units_lost = score_keeper.get_total_units_lost();
    let display_name = player.get_player_display_name().clone();
    let pc = player.get_player_color();
    let color = pack_rgba(pc.r, pc.g, pc.b, pc.a);
    let flag = player
        .get_player_template()
        .map(|template| template.get_flag_water_mark().to_string())
        .unwrap_or_default();
    drop(player);

    set_named_text(
        "ControlBar.wnd:StaticTextNumberOfUnits",
        &num_units.to_string(),
        receiving_manager,
    );
    set_named_text(
        "ControlBar.wnd:StaticTextNumberOfBuildings",
        &num_buildings.to_string(),
        receiving_manager,
    );
    set_named_text(
        "ControlBar.wnd:StaticTextNumberOfUnitsKilled",
        &units_killed.to_string(),
        receiving_manager,
    );
    set_named_text(
        "ControlBar.wnd:StaticTextNumberOfUnitsLost",
        &units_lost.to_string(),
        receiving_manager,
    );
    set_named_text(
        "ControlBar.wnd:StaticTextPlayerName",
        &display_name,
        receiving_manager,
    );
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        if let Some(name_win) =
            receiving_manager.find_window_by_name("ControlBar.wnd:StaticTextPlayerName")
        {
            name_win
                .borrow_mut()
                .set_enabled_text_colors(color, 0xFF00_0000);
        }
        if let Some(portrait) =
            receiving_manager.find_window_by_name("ControlBar.wnd:WinGeneralPortrait")
        {
            let _ = portrait.borrow_mut().hide(false, receiving_manager);
        }
    })(receiving_manager);
    apply_enabled_image("ControlBar.wnd:WinFlag", &flag, receiving_manager);
}

/// Show the observer list context (C++ `CB_CONTEXT_OBSERVER_LIST`).
pub fn reveal_observer_list_window(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    hide_named("ControlBar.wnd:ControlBarParent", false, receiving_manager);
    hide_named("ControlBar.wnd:CommandWindow", true, receiving_manager);
    hide_named(
        "ControlBar.wnd:UnderConstructionWindow",
        true,
        receiving_manager,
    );
    hide_named("ControlBar.wnd:OCLTimerWindow", true, receiving_manager);
    hide_named("ControlBar.wnd:BeaconWindow", true, receiving_manager);
    hide_named(
        "ControlBar.wnd:ObserverPlayerInfoWindow",
        true,
        receiving_manager,
    );
    hide_named(
        "ControlBar.wnd:ObserverPlayerListWindow",
        false,
        receiving_manager,
    );
    populate_observer_list(receiving_manager);
}

/// C++ `ControlBarObserverSystem`.
pub fn control_bar_observer_system(
    _window: &mut GameWindow,
    msg: WindowMessage,
    data1: crate::gui::WindowMsgData,
    _data2: crate::gui::WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    effects.with_manager(|receiving_manager, effects| match msg {
        WindowMessage::Create | WindowMessage::Destroy | WindowMessage::None => {
            WindowMsgHandled::Handled
        }
        WindowMessage::GadgetMouseEntering | WindowMessage::GadgetMouseLeaving => {
            WindowMsgHandled::Handled
        }
        WindowMessage::GadgetSelected | WindowMessage::GadgetRightClick => {
            let control_id = data1 as u32;
            let cancel_id = NameKeyGenerator::name_to_key("ControlBar.wnd:ButtonCancel");
            if control_id == cancel_id {
                set_observer_look_at_player(effects.ui.as_deref_mut(), None);
                hide_named(
                    "ControlBar.wnd:ObserverPlayerInfoWindow",
                    true,
                    receiving_manager,
                );
                hide_named(
                    "ControlBar.wnd:ObserverPlayerListWindow",
                    false,
                    receiving_manager,
                );
                let (exact_bound, exact_roster) =
                    exact_observer_roster_for_ui(effects.ui.as_deref());
                if exact_bound {
                    if let Some(roster) = exact_roster.as_ref() {
                        refresh_observer_windows_in_manager(receiving_manager, roster, None);
                    } else {
                        refresh_observer_windows_empty(receiving_manager);
                    }
                } else {
                    populate_observer_list(receiving_manager);
                }
                return WindowMsgHandled::Handled;
            }
            for i in 0..MAX_OBSERVER_BUTTONS {
                let button_id =
                    NameKeyGenerator::name_to_key(&format!("ControlBar.wnd:ButtonPlayer{i}"));
                if control_id != button_id {
                    continue;
                }
                let player_index =
                    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
                        receiving_manager
                            .find_window_by_name(&format!("ControlBar.wnd:ButtonPlayer{i}"))
                            .and_then(|win| win.borrow().get_user_data::<i32>().copied())
                    })(receiving_manager);
                if let Some(index) = player_index {
                    set_observer_look_at_player(effects.ui.as_deref_mut(), Some(index));
                    hide_named(
                        "ControlBar.wnd:ObserverPlayerInfoWindow",
                        false,
                        receiving_manager,
                    );
                    hide_named(
                        "ControlBar.wnd:ObserverPlayerListWindow",
                        true,
                        receiving_manager,
                    );
                    let (exact_bound, exact_roster) =
                        exact_observer_roster_for_ui(effects.ui.as_deref());
                    if exact_bound {
                        if let Some(roster) = exact_roster.as_ref() {
                            refresh_observer_windows_in_manager(
                                receiving_manager,
                                roster,
                                Some(index),
                            );
                            populate_observer_info_from_roster(roster, index, receiving_manager);
                        } else {
                            refresh_observer_windows_empty(receiving_manager);
                        }
                    } else {
                        populate_observer_info_window(receiving_manager);
                    }
                }
                return WindowMsgHandled::Handled;
            }
            WindowMsgHandled::Handled
        }
        _ => WindowMsgHandled::Ignored,
    })
}

/// Latch the C++ `ControlBar::m_genArrow` image from the mapped image set
/// (`getArrowImage()` is used by the Close13 GameWindowTransitions).
pub fn ensure_gen_arrow_from_mapped_images(
    gen_arrow: &mut Option<Image>,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if gen_arrow.is_some() {
        return;
    }
    for name in ["GenArrow", "ControlBarArrow", "Arrow"] {
        if let Some(image) = receiving_manager.win_find_image(name) {
            *gen_arrow = Some(image);
            break;
        }
    }
}

/// Residual: C++ `initObserverControls` name latch.
pub fn simulate_init_observer_controls(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> bool {
    init_observer_controls(receiving_manager);
    true
}

/// Residual: C++ `populateObserverList` name latch.
pub fn simulate_populate_observer_list(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> bool {
    populate_observer_list(receiving_manager);
    true
}

/// Residual: C++ `populateObserverInfoWindow` name latch.
pub fn simulate_populate_observer_info_window(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> bool {
    populate_observer_info_window(receiving_manager);
    true
}

/// Immutable receiving roster admitted for one native UI operation. It is never
/// retained by ControlBar or published through the standalone Core observer.
#[derive(Clone, Debug, Default)]
pub struct NativeObserverPlayer {
    pub index: i32,
    pub slot_index: i32,
    pub team_key: Option<String>,
    pub observer: bool,
    pub human: bool,
    pub display_name: String,
    pub color_rgba: u32,
    pub enabled_image: String,
    pub flag_water_mark: String,
    pub money: i32,
    pub power_produced: i32,
    pub power_consumed: i32,
    pub num_units: i32,
    pub num_buildings: i32,
    pub units_killed: i32,
    pub units_lost: i32,
}
#[derive(Clone, Debug)]
pub struct NativeObserverRoster {
    pub players: Vec<NativeObserverPlayer>,
    /// Actual Recorder metadata; GameMode::Replay does not imply multiplayer.
    pub multiplayer: bool,
    pub frame: u32,
}
impl NativeObserverRoster {
    pub fn selectable(&self) -> impl Iterator<Item = &NativeObserverPlayer> {
        self.players
            .iter()
            .filter(|p| !p.observer && (self.multiplayer || p.human))
            .take(if self.multiplayer {
                MAX_OBSERVER_BUTTONS
            } else {
                1
            })
    }
    pub fn contains_target(&self, index: i32) -> bool {
        self.players.iter().any(|p| p.index == index && !p.observer)
    }
}

/// Convert the exact logic-world observer scan into the same immutable
/// presentation roster used by native Main admission. No Player, Object,
/// roster, or world handle crosses into GameClient.
pub(crate) fn native_roster_from_exact_scan(
    scan: &gamelogic::helpers::ClientControlBarObserverRosterScan,
) -> NativeObserverRoster {
    NativeObserverRoster {
        players: scan
            .players
            .iter()
            .map(|player| NativeObserverPlayer {
                index: player.index,
                slot_index: player.index,
                team_key: None,
                observer: player.observer,
                human: player.human,
                display_name: player.display_name.clone(),
                color_rgba: pack_rgba(
                    player.color.r,
                    player.color.g,
                    player.color.b,
                    player.color.a,
                ),
                enabled_image: player.enabled_image.clone(),
                flag_water_mark: player.flag_water_mark.clone(),
                money: player.money,
                power_produced: player.power_produced,
                power_consumed: player.power_consumed,
                num_units: player.num_units,
                num_buildings: player.num_buildings,
                units_killed: player.units_killed,
                units_lost: player.units_lost,
            })
            .collect(),
        multiplayer: scan.multiplayer,
        frame: scan.frame,
    }
}

/// Exact observer roster for a receiving UI's bound world. The boolean is
/// true whenever a world is bound, including when its scan fails closed;
/// ownerless callers use the documented legacy process-active fallback.
pub(crate) fn exact_observer_roster_for_ui(
    ui: Option<&crate::core::subsystems::InGameUISubsystem>,
) -> (bool, Option<NativeObserverRoster>) {
    let Some(world) = ui.and_then(|ui| ui.logic_world()) else {
        return (false, None);
    };
    let scan = gamelogic::helpers::ClientVisualHandle::new(world)
        .control_bar_roster_port()
        .control_bar_observer_roster_scan();
    (true, scan.as_ref().map(native_roster_from_exact_scan))
}

pub(crate) fn refresh_observer_windows_empty(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    let empty = NativeObserverRoster {
        players: Vec::new(),
        multiplayer: false,
        frame: 0,
    };
    refresh_observer_windows_in_manager(receiving_manager, &empty, None);
}

/// Show the observer list using an exact/native roster rather than enumerating
/// the process-active legacy player list.
pub(crate) fn reveal_observer_list_window_from_roster(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    roster: Option<&NativeObserverRoster>,
) {
    hide_named("ControlBar.wnd:ControlBarParent", false, receiving_manager);
    hide_named("ControlBar.wnd:CommandWindow", true, receiving_manager);
    hide_named(
        "ControlBar.wnd:UnderConstructionWindow",
        true,
        receiving_manager,
    );
    hide_named("ControlBar.wnd:OCLTimerWindow", true, receiving_manager);
    hide_named("ControlBar.wnd:BeaconWindow", true, receiving_manager);
    if let Some(roster) = roster {
        refresh_observer_windows_in_manager(receiving_manager, roster, None);
    } else {
        refresh_observer_windows_empty(receiving_manager);
    }
}
pub(crate) fn refresh_observer_windows_in_manager(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    roster: &NativeObserverRoster,
    target: Option<i32>,
) {
    for (name, hidden) in [
        ("ControlBar.wnd:ObserverPlayerInfoWindow", target.is_none()),
        ("ControlBar.wnd:ObserverPlayerListWindow", target.is_some()),
    ] {
        if let Some(window) = receiving_manager.find_window_by_name(name) {
            let _ = window.borrow_mut().hide(hidden, receiving_manager);
        }
    }
    if target.is_none() {
        for name in [
            "ControlBar.wnd:CommandWindow",
            "ControlBar.wnd:BeaconWindow",
            "ControlBar.wnd:UnderConstructionWindow",
            "ControlBar.wnd:OCLTimerWindow",
        ] {
            hide_named(name, true, receiving_manager);
        }
    }
    for slot in 0..MAX_OBSERVER_BUTTONS {
        let player = roster.selectable().nth(slot);
        if let Some(button) =
            receiving_manager.find_window_by_name(&format!("ControlBar.wnd:ButtonPlayer{slot}"))
        {
            let mut button = button.borrow_mut();
            let _ = button.hide(player.is_none(), receiving_manager);
            if let Some(player) = player {
                button.set_user_data(player.index);
                button.set_tooltip(&player.display_name);
                button.set_status(WindowStatus::USE_OVERLAY_STATES);
            }
        }
        if let Some(text) =
            receiving_manager.find_window_by_name(&format!("ControlBar.wnd:StaticTextPlayer{slot}"))
        {
            let mut text = text.borrow_mut();
            let _ = text.hide(player.is_none(), receiving_manager);
            if let Some(player) = player {
                let label = if roster.multiplayer {
                    let team = player
                        .team_key
                        .as_deref()
                        .map(GameText::fetch)
                        .unwrap_or_else(|| {
                            let key = receiving_manager
                                .observer_slot_team(slot)
                                .map(|(slot_ai, team_number)| {
                                    format_observer_team_key(slot_ai, team_number)
                                })
                                .unwrap_or_else(|| format_observer_team_key(!player.human, -1));
                            GameText::fetch(&key)
                        });
                    format_observer_player_label(
                        &GameText::fetch("CONTROLBAR:ObsPlayerLabel"),
                        &player.display_name,
                        &team,
                    )
                } else {
                    player.display_name.clone()
                };
                let _ = text.set_text(&label);
                text.set_enabled_text_colors(player.color_rgba, 0xFF00_0000);
            }
        }
        if let Some(player) = player {
            apply_enabled_image(
                &format!("ControlBar.wnd:ButtonPlayer{slot}"),
                &player.enabled_image,
                receiving_manager,
            );
        }
    }
}

/// Fill the observer information pane from the immutable receiving-session roster.
pub(crate) fn populate_observer_info_from_roster(
    roster: &NativeObserverRoster,
    target: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    init_observer_controls(receiving_manager);
    let hidden = receiving_manager
        .find_window_by_name("ControlBar.wnd:ObserverPlayerInfoWindow")
        .map(|window| window.borrow().is_hidden())
        .unwrap_or(true);
    if hidden {
        return;
    }
    let Some(player) = roster
        .players
        .iter()
        .find(|player| player.index == target && !player.observer)
    else {
        return;
    };
    for (name, value) in [
        ("ControlBar.wnd:StaticTextNumberOfUnits", player.num_units),
        (
            "ControlBar.wnd:StaticTextNumberOfBuildings",
            player.num_buildings,
        ),
        (
            "ControlBar.wnd:StaticTextNumberOfUnitsKilled",
            player.units_killed,
        ),
        (
            "ControlBar.wnd:StaticTextNumberOfUnitsLost",
            player.units_lost,
        ),
    ] {
        set_named_text(name, &value.to_string(), receiving_manager);
    }
    set_named_text(
        "ControlBar.wnd:StaticTextPlayerName",
        &player.display_name,
        receiving_manager,
    );
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        if let Some(name) =
            receiving_manager.find_window_by_name("ControlBar.wnd:StaticTextPlayerName")
        {
            name.borrow_mut()
                .set_enabled_text_colors(player.color_rgba, 0xFF00_0000);
        }
        if let Some(portrait) =
            receiving_manager.find_window_by_name("ControlBar.wnd:WinGeneralPortrait")
        {
            let _ = portrait.borrow_mut().hide(false, receiving_manager);
        }
    })(receiving_manager);
    apply_enabled_image(
        "ControlBar.wnd:WinFlag",
        &player.flag_water_mark,
        receiving_manager,
    );
}

fn format_observer_team_key(is_ai: bool, team_number: i32) -> String {
    // C++ ControlBarObserver.cpp:216-219:
    //   teamStr.format("Team:%d", slot->getTeamNumber() + 1);
    //   if (slot->isAI() && slot->getTeamNumber() == -1)
    //       teamStr = "Team:AI";
    if is_ai && team_number == -1 {
        "Team:AI".to_string()
    } else {
        format!("Team:{}", team_number + 1)
    }
}

fn format_observer_player_label(format: &str, display_name: &str, team: &str) -> String {
    if format.is_empty()
        || format == "CONTROLBAR:ObsPlayerLabel"
        || !format.contains("%s")
    {
        return format!("{display_name} {team}");
    }
    let values = [display_name, team];
    let mut value_index = 0;
    let mut output = String::with_capacity(format.len() + display_name.len() + team.len());
    let mut chars = format.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            output.push(ch);
            continue;
        }
        match chars.peek().copied() {
            Some('%') => {
                chars.next();
                output.push('%');
            }
            Some('s') if value_index < values.len() => {
                chars.next();
                output.push_str(values[value_index]);
                value_index += 1;
            }
            _ => output.push('%'),
        }
    }
    output
}

#[cfg(test)]
mod native_observer_label_tests {
    use super::{
        NativeObserverRoster, format_observer_player_label, refresh_observer_windows_in_manager,
    };

    #[test]
    fn native_observer_label_replaces_cpp_string_arguments_in_order() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            format_observer_player_label("%s — %s", "Alice", "Team:3"),
            "Alice — Team:3"
        );
        assert_eq!(
            format_observer_player_label("%s (%s) %%", "Alice", "Team:3"),
            "Alice (Team:3) %"
        );
    }

    #[test]
    fn native_observer_list_hides_same_non_observer_windows_as_cpp_fallback() {
        crate::test_support::ensure_ambient_host();
        let mut manager = crate::gui::window_manager::WindowManager::new();
        let names = [
            "ControlBar.wnd:ObserverPlayerInfoWindow",
            "ControlBar.wnd:ObserverPlayerListWindow",
            "ControlBar.wnd:CommandWindow",
            "ControlBar.wnd:BeaconWindow",
            "ControlBar.wnd:UnderConstructionWindow",
            "ControlBar.wnd:OCLTimerWindow",
        ];
        for name in names {
            let window = manager.test_create_window(None, 0, 0, 1, 1).unwrap();
            window.borrow_mut().set_name(name);
            let _ = window.borrow_mut().hide(false, &mut manager);
        }
        let roster = NativeObserverRoster {
            players: Vec::new(),
            multiplayer: false,
            frame: 0,
        };
        refresh_observer_windows_in_manager(&mut manager, &roster, None);
        assert!(
            manager
                .find_window_by_name("ControlBar.wnd:ObserverPlayerInfoWindow")
                .unwrap()
                .borrow()
                .is_hidden()
        );
        assert!(
            !manager
                .find_window_by_name("ControlBar.wnd:ObserverPlayerListWindow")
                .unwrap()
                .borrow()
                .is_hidden()
        );
        for name in &names[2..] {
            assert!(
                manager
                    .find_window_by_name(name)
                    .unwrap()
                    .borrow()
                    .is_hidden(),
                "{name} must be hidden in observer-list context"
            );
        }
    }

    #[test]
    fn observer_team_key_uses_slot_team_and_team_ai_never_player_index() {
        use super::{NativeObserverPlayer, format_observer_team_key};
        use crate::gui::skirmish_setup::SlotState;

        crate::test_support::ensure_ambient_host();
        assert_eq!(format_observer_team_key(false, 0), "Team:1");
        assert_eq!(format_observer_team_key(false, -1), "Team:0");
        assert_eq!(format_observer_team_key(true, -1), "Team:AI");
        assert_eq!(format_observer_team_key(true, 1), "Team:2");

        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        {
            let setup = owner.skirmish_setup();
            let mut guard = setup.lock().unwrap();
            let lobby = guard.lobby_mut();
            let s0 = lobby.get_slot_mut(0).unwrap();
            s0.set_state(SlotState::Player, "Alice".into(), 0);
            s0.set_team_number(0);
            let s1 = lobby.get_slot_mut(1).unwrap();
            s1.set_state(SlotState::Player, "Bob".into(), 0);
            s1.set_team_number(0);
            let s2 = lobby.get_slot_mut(2).unwrap();
            s2.set_state(SlotState::EasyAI, "Bot".into(), 0);
            s2.set_team_number(-1);
        }

        let roster = NativeObserverRoster {
            players: vec![
                NativeObserverPlayer {
                    index: 0,
                    slot_index: 0,
                    team_key: None,
                    observer: false,
                    human: true,
                    display_name: "Alice".into(),
                    color_rgba: 0xFFFF_0000,
                    enabled_image: String::new(),
                    flag_water_mark: String::new(),
                    money: 0,
                    power_produced: 0,
                    power_consumed: 0,
                    num_units: 0,
                    num_buildings: 0,
                    units_killed: 0,
                    units_lost: 0,
                },
                NativeObserverPlayer {
                    index: 1,
                    slot_index: 1,
                    team_key: None,
                    observer: false,
                    human: true,
                    display_name: "Bob".into(),
                    color_rgba: 0xFF00_FF00,
                    enabled_image: String::new(),
                    flag_water_mark: String::new(),
                    money: 0,
                    power_produced: 0,
                    power_consumed: 0,
                    num_units: 0,
                    num_buildings: 0,
                    units_killed: 0,
                    units_lost: 0,
                },
                NativeObserverPlayer {
                    index: 2,
                    slot_index: 2,
                    team_key: None,
                    observer: false,
                    human: false,
                    display_name: "Bot".into(),
                    color_rgba: 0xFF00_00FF,
                    enabled_image: String::new(),
                    flag_water_mark: String::new(),
                    money: 0,
                    power_produced: 0,
                    power_consumed: 0,
                    num_units: 0,
                    num_buildings: 0,
                    units_killed: 0,
                    units_lost: 0,
                },
            ],
            multiplayer: true,
            frame: 1,
        };

        owner.with_manager(|manager| {
            for slot in 0..3 {
                let text = manager.test_create_window(None, 0, 0, 1, 1).unwrap();
                text.borrow_mut()
                    .set_name(&format!("ControlBar.wnd:StaticTextPlayer{slot}"));
            }
            refresh_observer_windows_in_manager(manager, &roster, None);

            let t0 = manager
                .find_window_by_name("ControlBar.wnd:StaticTextPlayer0")
                .unwrap()
                .borrow()
                .get_text()
                .to_string();
            let t1 = manager
                .find_window_by_name("ControlBar.wnd:StaticTextPlayer1")
                .unwrap()
                .borrow()
                .get_text()
                .to_string();
            let t2 = manager
                .find_window_by_name("ControlBar.wnd:StaticTextPlayer2")
                .unwrap()
                .borrow()
                .get_text()
                .to_string();

            assert!(t0.contains("Team:1"), "Alice on team 0 must show Team:1, got {t0}");
            assert!(
                t1.contains("Team:1") && !t1.contains("Team:2"),
                "Bob on team 0 must also show Team:1 (not slot index Team:2), got {t1}"
            );
            assert!(
                t2.contains("Team:AI"),
                "AI with team -1 must show Team:AI, got {t2}"
            );
        });
    }
}

#[cfg(test)]
mod owner_isolation_tests {
    use super::*;
    use crate::core::subsystems::InGameUISubsystem;

    #[test]
    fn observer_look_at_is_per_in_game_ui() {
        let mut a = InGameUISubsystem::default();
        let b = InGameUISubsystem::default();
        set_observer_look_at_player(Some(&mut a), Some(3));
        assert_eq!(observer_look_at_player_index(Some(&a)), Some(3));
        assert_eq!(observer_look_at_player_index(Some(&b)), None);
    }
}
