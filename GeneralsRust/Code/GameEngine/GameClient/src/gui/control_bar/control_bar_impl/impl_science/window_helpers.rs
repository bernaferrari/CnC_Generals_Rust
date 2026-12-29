//! Window lookup, geometry fallback, and widget helper functions for the control bar.

use super::*;

/// C++ `setDefaultControlBarConfig` (ControlBar.cpp:3001-3014) does
/// `m_contextParent[CP_MASTER]->winHide(FALSE)`. CommandWindow is authored
/// `STATUS = ENABLED+HIDDEN+SEE_THRU` (ControlBar.wnd); C++ then shows it and
/// the 14 `ButtonCommand` children from `switchToContext(CB_CONTEXT_COMMAND)`
/// (ControlBar.cpp:2177-2188) + `populateCommand` (ControlBarCommand.cpp:317).
/// Live InGame DEFAULT is that dozer/command-set context, so clear the bits.
/// CP_OBSERVER_INFO is authored visible (ControlBar.wnd has no HIDDEN flag on
/// ObserverPlayerInfoWindow) and C++ only hides it from
/// `switchToContext` (ControlBar.cpp:2136-2137 hide it in every non-observer
/// context) — mirror that here so the DEFAULT stage can never leak the
/// observer "Units / Buildings" tab labels over the command grid.
// Existing context adapters share the same matrix; the WND route supplies
// its receiving receiving_manager directly instead of entering this service wrapper.
pub(super) fn reveal_ingame_command_window(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
    (ControlBar::reveal_ingame_command_window_owned)(receiving_manager);
}

/// C++ `switchToContext(CB_CONTEXT_NONE)` hide matrix (ControlBar.cpp:2128-2137):
/// no selection means every right-side context parent is hidden, including
/// CP_COMMAND (CommandWindow) and CP_BUILD_QUEUE (ProductionQueueWindow).
/// Retail shows no command grid until a real context owns it.
pub(super) fn apply_none_context_hide(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
    // switchToContext starts with setPortraitByObject(NULL) ->
    // setPortraitByImage(NULL): the unit-selected parent (its
    // W3DCommandBarGridDraw lines) hides with no selection (ControlBar.cpp
    // :2549-2554).
    leftover_hide_window("ControlBar.wnd:WinUnitSelected", true, receiving_manager);
    leftover_hide_window("ControlBar.wnd:CommandWindow", true, receiving_manager);
    leftover_hide_window(
        "ControlBar.wnd:ProductionQueueWindow",
        true,
        receiving_manager,
    );
    leftover_hide_window("ControlBar.wnd:BeaconWindow", true, receiving_manager);
    leftover_hide_window(
        "ControlBar.wnd:UnderConstructionWindow",
        true,
        receiving_manager,
    );
    leftover_hide_window("ControlBar.wnd:OCLTimerWindow", true, receiving_manager);
    leftover_hide_window(
        "ControlBar.wnd:ObserverPlayerInfoWindow",
        true,
        receiving_manager,
    );
    leftover_hide_window(
        "ControlBar.wnd:ObserverPlayerListWindow",
        true,
        receiving_manager,
    );
}

pub(super) fn leftover_find_window(
    name: &str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> Option<std::rc::Rc<std::cell::RefCell<GameWindow>>> {
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        receiving_manager.find_window_by_name(name)
    })(receiving_manager)
}

pub(super) fn leftover_hide_window(
    name: &str,
    hidden: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if let Some(win) = leftover_find_window(name, receiving_manager) {
        let _ = receiving_manager.hide_window(&win, hidden);
    }
}

pub(super) fn leftover_enable_window(
    name: &str,
    enabled: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if let Some(win) = leftover_find_window(name, receiving_manager) {
        let _ = win.borrow_mut().enable(enabled);
    }
}

pub(super) fn leftover_window_is_hidden(
    name: &str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> bool {
    leftover_find_window(name, receiving_manager)
        .map(|win| win.borrow().is_hidden())
        .unwrap_or(true)
}

pub(super) fn leftover_mapped_image(name: &str) -> Option<crate::gui::game_window::Image> {
    let collection = crate::display::image::get_mapped_image_collection();
    let guard = collection.try_read()?;
    let found = guard.find_image_by_name(name)?;
    let size = found.get_image_size();
    Some(crate::gui::game_window::Image {
        name: name.to_string(),
        width: size.x,
        height: size.y,
    })
}

pub(super) fn leftover_set_enabled_image(
    window_name: &str,
    image_name: &str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    let Some(image) = leftover_mapped_image(image_name) else {
        return;
    };
    if let Some(win) = leftover_find_window(window_name, receiving_manager) {
        let _ = win.borrow_mut().set_enabled_image(0, image);
    }
}

pub(super) fn leftover_set_progress(
    window_name: &str,
    progress: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if let Some(win) = leftover_find_window(window_name, receiving_manager) {
        let mut win = win.borrow_mut();
        if let Some(bar) = win.progress_bar_mut() {
            bar.set_progress(progress.clamp(0, 100) as f32);
        }
    }
}

pub(super) fn leftover_set_button_text(
    window_name: &str,
    text: &str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if let Some(win) = leftover_find_window(window_name, receiving_manager) {
        let _ = win.borrow_mut().set_text(text);
    }
}

fn leftover_animate_windows_enabled() -> bool {
    game_engine::common::ini::ini_game_data::get_global_data()
        .map(|data| data.read().display.animate_windows)
        .unwrap_or(true)
}

pub(super) fn leftover_transition_group(
    group: &'static str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> bool {
    // C++ ControlBar.cpp:2929-2930 gates GenExpFade on m_animateWindows.
    // ControlBarArrow (1658) only needs TheTransitionHandler + input enabled.
    if group == "GenExpFade" && !leftover_animate_windows_enabled() {
        return false;
    }
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        receiving_manager.transition_set_group(group, false, None)
    })(receiving_manager);
    true
}

/// Retail ControlBar.wnd authored screen rects for the windows C++
/// ControlBar::init binds by name (ControlBar.cpp:1054-1225), in the 800x600
/// creation-resolution space as `UPPERLEFT`/`BOTTOMRIGHT` pairs. Bottom-right
/// is exclusive (WindowManager parse convention: size = LR - UL), matching
/// window_script.rs:604-609. These are fail-closed fallbacks used only when
/// the retail layout did not load: a table hit is created at authored
/// geometry scaled by logical_h/600 and SHOWN, instead of the blind
/// (0,0,200,200) hidden stub. Names retail authors HIDDEN (CommandWindow,
/// ButtonSmall/Medium, the context parents) are deliberately absent — their
/// visibility belongs to switchToContext, not the fallback.
const LEFTOVER_AUTHORED_WINDOW_RECTS: &[(&str, (i32, i32, i32, i32))] = &[
    // Command grid 7x2 (C++ MAX_COMMANDS_PER_SET ButtonCommand01..14).
    ("ControlBar.wnd:ButtonCommand01", (223, 494, 273, 538)),
    ("ControlBar.wnd:ButtonCommand02", (223, 545, 273, 589)),
    ("ControlBar.wnd:ButtonCommand03", (278, 494, 328, 538)),
    ("ControlBar.wnd:ButtonCommand04", (278, 545, 328, 589)),
    ("ControlBar.wnd:ButtonCommand05", (333, 494, 383, 538)),
    ("ControlBar.wnd:ButtonCommand06", (333, 545, 383, 589)),
    ("ControlBar.wnd:ButtonCommand07", (388, 494, 438, 538)),
    ("ControlBar.wnd:ButtonCommand08", (388, 545, 438, 589)),
    ("ControlBar.wnd:ButtonCommand09", (443, 494, 493, 538)),
    ("ControlBar.wnd:ButtonCommand10", (443, 545, 493, 589)),
    ("ControlBar.wnd:ButtonCommand11", (498, 494, 548, 538)),
    ("ControlBar.wnd:ButtonCommand12", (498, 545, 548, 589)),
    ("ControlBar.wnd:ButtonCommand13", (553, 494, 603, 538)),
    ("ControlBar.wnd:ButtonCommand14", (553, 545, 603, 589)),
    // Build-queue right column (C++ MAX_BUILD_QUEUE_BUTTONS ButtonQueue01..09).
    ("ControlBar.wnd:ButtonQueue01", (622, 484, 666, 517)),
    ("ControlBar.wnd:ButtonQueue02", (668, 484, 713, 517)),
    ("ControlBar.wnd:ButtonQueue03", (715, 484, 761, 517)),
    ("ControlBar.wnd:ButtonQueue04", (622, 519, 666, 553)),
    ("ControlBar.wnd:ButtonQueue05", (668, 519, 713, 553)),
    ("ControlBar.wnd:ButtonQueue06", (715, 519, 761, 553)),
    ("ControlBar.wnd:ButtonQueue07", (622, 555, 666, 591)),
    ("ControlBar.wnd:ButtonQueue08", (668, 555, 713, 591)),
    ("ControlBar.wnd:ButtonQueue09", (715, 555, 761, 591)),
    // Right HUD cluster (C++ m_rightHUDWindow / unit-selected parents).
    ("ControlBar.wnd:RightHUD", (621, 483, 760, 592)),
    ("ControlBar.wnd:WinUnitSelected", (621, 483, 762, 592)),
    ("ControlBar.wnd:CameoWindow", (622, 484, 713, 553)),
    ("ControlBar.wnd:UnitUpgrade1", (715, 484, 761, 517)),
    ("ControlBar.wnd:UnitUpgrade2", (715, 519, 761, 553)),
    ("ControlBar.wnd:UnitUpgrade3", (715, 555, 761, 591)),
    ("ControlBar.wnd:UnitUpgrade4", (668, 555, 713, 591)),
    ("ControlBar.wnd:UnitUpgrade5", (622, 555, 666, 591)),
    ("ControlBar.wnd:ProductionQueueWindow", (621, 483, 762, 592)),
    // Master parent + HUD chrome bound in the same C++ init range.
    ("ControlBar.wnd:ControlBarParent", (0, 416, 799, 599)),
    ("ControlBar.wnd:LeftHUD", (7, 443, 174, 595)),
    ("ControlBar.wnd:WinUAttack", (77, 416, 122, 461)),
    ("ControlBar.wnd:ButtonGeneral", (736, 433, 792, 474)),
    ("ControlBar.wnd:ButtonLarge", (666, 445, 714, 473)),
    ("ControlBar.wnd:GeneralsExp", (769, 503, 782, 590)),
    ("ControlBar.wnd:MoneyDisplay", (360, 437, 439, 456)),
    ("ControlBar.wnd:PowerWindow", (261, 473, 544, 480)),
];

/// Authored 800x600 rect for `name`, or None when the window keeps the stub.
pub(super) fn leftover_authored_rect(name: &str) -> Option<(i32, i32, i32, i32)> {
    LEFTOVER_AUTHORED_WINDOW_RECTS
        .iter()
        .find(|(window, _)| *window == name)
        .map(|(_, rect)| *rect)
}

pub(super) fn leftover_ensure_named_window(
    name: &str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    if leftover_find_window(name, receiving_manager).is_some() {
        return;
    }
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        if let Some(rect) = leftover_authored_rect(name) {
            let authored = crate::gui::window_script::WindowDefinition {
                raw_screen_rect: Some(rect),
                creation_resolution: Some((800, 600)),
                ..Default::default()
            };
            let (x, y, width, height) = receiving_manager.resolve_window_rect(&authored, None);
            if let Ok(win) = receiving_manager.create_window(
                None, x, y, width.max(1), height.max(1), effects,
            ) {
                win.borrow_mut().set_name(name);
                // Authored-visible: positioned, sized, SHOWN (not the stub).
                let _ = win.borrow_mut().hide(false, receiving_manager);
            }
            return;
        }
        if let Ok(win) = receiving_manager.create_window(None, 0, 0, 200, 200, effects) {
            win.borrow_mut().set_name(name);
            let _ = win.borrow_mut().hide(true, receiving_manager);
        }
    })(receiving_manager);
}

pub(super) fn leftover_display_size(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> (i32, i32) {
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        receiving_manager.screen_size()
    })(receiving_manager)
}

pub(super) const GEN_EXP_PARENT: &str = "GeneralsExpPoints.wnd:GenExpParent";
pub(super) const GEN_EXP_PROGRESS: &str = "GeneralsExpPoints.wnd:ProgressBarExperience";
pub(super) const WIN_U_ATTACK: &str = "ControlBar.wnd:WinUAttack";
pub(super) const BUTTON_GENERAL: &str = "ControlBar.wnd:ButtonGeneral";
pub(super) const BUTTON_LARGE: &str = "ControlBar.wnd:ButtonLarge";
pub(super) const CONTROL_BAR_PARENT: &str = "ControlBar.wnd:ControlBarParent";
pub(super) const GEN_EXP_POINTS_AVAILABLE: &str = "GeneralsExpPoints.wnd:StaticTextRankPointsAvailable";
pub(super) const GEN_EXP_TITLE: &str = "GeneralsExpPoints.wnd:StaticTextTitle";
