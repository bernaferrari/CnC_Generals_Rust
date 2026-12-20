//! Headless/residual skirmish setup and start-button helpers for
//! `SkirmishGameOptionsMenu.cpp`.

use super::controls::{ensure_default_slots, starting_money_combo_amounts};
use super::launch::complete_skirmish_start;
use super::super::{set_skirmish_button_pushed, skirmish_button_pushed};
use super::{MAX_SLOTS, name_to_id, skirmish_game_options_menu_system, with_state_on_owner};
use crate::game_text::GameText;
use crate::gui::game_window::WindowEventEffects;
use crate::gui::skirmish_setup::SlotState;
use crate::gui::{WindowMessage, WindowMsgData, WindowMsgHandled, get_skirmish_setup};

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
