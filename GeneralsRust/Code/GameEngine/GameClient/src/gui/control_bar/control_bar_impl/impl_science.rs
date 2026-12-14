// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

/// C++ `COMMAND_BAR_SIZE_OFFSET` (ControlBarScheme.cpp:50-52): Zero Hour
/// authors it as 0 and adds it on EVERY scheme `winSetSize`
/// (ControlBarScheme.cpp:447, 473, 503, 528, 550, 572, 600, 626, 650).
pub(crate) const COMMAND_BAR_SIZE_OFFSET: i32 = 0;

/// Scheme slot size at the scheme res multiplier with the C++ bar
/// offset applied (ControlBarScheme.cpp:432-620 size expressions).
pub(crate) fn scheme_slot_size(
    ul_x: i32,
    ul_y: i32,
    lr_x: i32,
    lr_y: i32,
    mult_x: f32,
    mult_y: f32,
) -> (i32, i32) {
    (
        (((lr_x - ul_x) as f32) * mult_x + COMMAND_BAR_SIZE_OFFSET as f32) as i32,
        (((lr_y - ul_y) as f32) * mult_y + COMMAND_BAR_SIZE_OFFSET as f32) as i32,
    )
}

/// C++ `ControlBar::updateRightHUDImage` (called from ControlBarScheme.cpp:407):
/// `m_rightHUDWindow->winSetEnabledImage(0, image)`. C++ `winSetEnabledImage`
/// also raises WIN_STATUS_IMAGE, which is the only state under which
/// `W3DRightHUDDraw` paints (W3DControlBar.cpp:74-81). The port's window
/// setter does not raise the status bit, so do both here. An empty or
/// unresolvable image name binds nothing, leaving the retail-invisible
/// imageless window (audit: right command panel stayed black without art).
pub(crate) fn apply_scheme_right_hud_image(
    image_name: &str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if image_name.is_empty() {
        return;
    }
    let Some(image) = leftover_mapped_image(image_name) else {
        return;
    };
    if let Some(win) = leftover_find_window("ControlBar.wnd:RightHUD", receiving_manager) {
        let mut guard = win.borrow_mut();
        let _ = guard.set_enabled_image(0, image);
        guard.set_status(crate::gui::game_window::WindowStatus::IMAGE);
    }
}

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
fn reveal_ingame_command_window(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
    (ControlBar::reveal_ingame_command_window_owned)(receiving_manager);
}

/// C++ `switchToContext(CB_CONTEXT_NONE)` hide matrix (ControlBar.cpp:2128-2137):
/// no selection means every right-side context parent is hidden, including
/// CP_COMMAND (CommandWindow) and CP_BUILD_QUEUE (ProductionQueueWindow).
/// Retail shows no command grid until a real context owns it.
fn apply_none_context_hide(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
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

fn leftover_find_window(
    name: &str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> Option<std::rc::Rc<std::cell::RefCell<GameWindow>>> {
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        receiving_manager.find_window_by_name(name)
    })(receiving_manager)
}

fn leftover_hide_window(
    name: &str,
    hidden: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if let Some(win) = leftover_find_window(name, receiving_manager) {
        let _ = receiving_manager.hide_window(&win, hidden);
    }
}

fn leftover_enable_window(
    name: &str,
    enabled: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if let Some(win) = leftover_find_window(name, receiving_manager) {
        let _ = win.borrow_mut().enable(enabled);
    }
}

fn leftover_window_is_hidden(
    name: &str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> bool {
    leftover_find_window(name, receiving_manager)
        .map(|win| win.borrow().is_hidden())
        .unwrap_or(true)
}

fn leftover_mapped_image(name: &str) -> Option<crate::gui::game_window::Image> {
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

fn leftover_set_enabled_image(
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

fn leftover_set_progress(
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

fn leftover_set_button_text(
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
        .map(|data| data.read().animate_windows)
        .unwrap_or(true)
}

fn leftover_transition_group(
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
fn leftover_authored_rect(name: &str) -> Option<(i32, i32, i32, i32)> {
    LEFTOVER_AUTHORED_WINDOW_RECTS
        .iter()
        .find(|(window, _)| *window == name)
        .map(|(_, rect)| *rect)
}

fn leftover_ensure_named_window(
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

fn leftover_display_size(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> (i32, i32) {
    (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
        receiving_manager.screen_size()
    })(receiving_manager)
}

const GEN_EXP_PARENT: &str = "GeneralsExpPoints.wnd:GenExpParent";
const GEN_EXP_PROGRESS: &str = "GeneralsExpPoints.wnd:ProgressBarExperience";
const WIN_U_ATTACK: &str = "ControlBar.wnd:WinUAttack";
const BUTTON_GENERAL: &str = "ControlBar.wnd:ButtonGeneral";
const BUTTON_LARGE: &str = "ControlBar.wnd:ButtonLarge";
const CONTROL_BAR_PARENT: &str = "ControlBar.wnd:ControlBarParent";
const GEN_EXP_POINTS_AVAILABLE: &str = "GeneralsExpPoints.wnd:StaticTextRankPointsAvailable";
const GEN_EXP_TITLE: &str = "GeneralsExpPoints.wnd:StaticTextTitle";

// ControlBarScheme.cpp:653-661. The WND defaults to the China background.
// Scale the mapped region, not the backing texture or the authored window.
fn apply_purchase_science_art(
    name: &str,
    (mult_x, mult_y): (f32, f32),
    manager: &mut WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    let Some(parent) = manager.find_window_by_name(GEN_EXP_PARENT) else {
        return;
    };
    let mut parent = parent.borrow_mut();
    let Some(image) = leftover_mapped_image(name) else {
        let _ = parent.clear_enabled_image(0);
        return;
    };
    let width = (image.width as f32 * mult_x) as i32;
    let height = (image.height as f32 * mult_y) as i32;
    let _ = parent.set_enabled_image(0, image);
    parent.set_status(crate::gui::game_window::WindowStatus::IMAGE);
    let _ = effects.with_receiving_manager(manager, |effects| {
        parent.set_size(width, height, effects)
    });
}

type PurchaseScienceWindow = Option<std::rc::Rc<std::cell::RefCell<GameWindow>>>;

fn purchase_science_window_slot(name: &str) -> Option<(usize, usize)> {
    const PREFIX: &str = "GeneralsExpPoints.wnd:ButtonRank";
    let (prefix, rest) = name.split_at_checked(PREFIX.len())?;
    if !prefix.eq_ignore_ascii_case(PREFIX) {
        return None;
    }
    let (rank, rest) = rest.split_at_checked(1)?;
    let rank = match rank {
        "1" => 0,
        "3" => 1,
        "8" => 2,
        _ => return None,
    };
    let (number, index) = rest.split_at_checked("Number".len())?;
    if !number.eq_ignore_ascii_case("Number")
        || !index.bytes().all(|byte| byte.is_ascii_digit())
        || (index.len() > 1 && index.starts_with('0'))
    {
        return None;
    }
    Some((rank, index.parse().ok()?))
}

fn collect_purchase_science_windows(
    windows: &[std::rc::Rc<std::cell::RefCell<GameWindow>>],
    ranks: &mut [Vec<PurchaseScienceWindow>; 3],
    remaining: &mut usize,
) {
    for window in windows {
        if *remaining == 0 {
            return;
        }
        let value = window.borrow();
        if let Some((rank, index)) = purchase_science_window_slot(value.get_name()) {
            if let Some(slot) = ranks[rank].get_mut(index).filter(|slot| slot.is_none()) {
                *slot = Some(window.clone());
                *remaining -= 1;
            }
        }
        collect_purchase_science_windows(value.children(), ranks, remaining);
    }
}

/// Resolve each authored cameo once. Hiding a button releases mouse capture,
/// so a refresh between mouse-down and mouse-up must leave live slots alone.
fn purchase_science_windows(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) -> [Vec<PurchaseScienceWindow>; 3] {
    let ranks = [
        MAX_PURCHASE_SCIENCE_RANK_1,
        MAX_PURCHASE_SCIENCE_RANK_3,
        MAX_PURCHASE_SCIENCE_RANK_8,
    ];
    let mut remaining = ranks.iter().sum();
    let mut windows = ranks.map(|count| vec![None; count]);
    collect_purchase_science_windows(receiving_manager.get_window_list(), &mut windows, &mut remaining);
    windows
}

/// C++ ControlBar.cpp:1118-1141 — bind rank cameo windows and USE_OVERLAY_STATES.
fn leftover_bind_purchase_science_windows_init(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    leftover_ensure_named_window(GEN_EXP_POINTS_AVAILABLE, receiving_manager, effects);
    leftover_ensure_named_window(GEN_EXP_TITLE, receiving_manager, effects);
    let mut bind = |prefix: &str, count: usize| {
        for i in 0..count {
            let name = format!("GeneralsExpPoints.wnd:{prefix}{i}");
            leftover_ensure_named_window(&name, receiving_manager, effects);
            if let Some(win) = leftover_find_window(&name, receiving_manager) {
                win.borrow_mut()
                    .set_status(crate::gui::game_window::WindowStatus::USE_OVERLAY_STATES);
            }
        }
    };
    bind("ButtonRank1Number", MAX_PURCHASE_SCIENCE_RANK_1);
    bind("ButtonRank3Number", MAX_PURCHASE_SCIENCE_RANK_3);
    bind("ButtonRank8Number", MAX_PURCHASE_SCIENCE_RANK_8);
}

/// C++ ControlBarCommand.cpp:1219-1261 — COMMAND_RESTRICTED unless ScienceVec owned.
pub fn command_button_science_vec_owned(
    crate_player_has: impl Fn(ScienceType) -> bool,
    host_unlocked_names: &[String],
    required_ids: &[ScienceType],
    required_names: &[String],
) -> bool {
    if !required_ids.is_empty() {
        let ids_ok = required_ids
            .iter()
            .all(|&st| st == SCIENCE_INVALID || crate_player_has(st));
        if ids_ok {
            return true;
        }
    }
    if !required_names.is_empty() {
        return required_names.iter().all(|req| {
            let want = req.trim();
            if want.is_empty() {
                return true;
            }
            host_unlocked_names
                .iter()
                .any(|owned| owned.eq_ignore_ascii_case(want))
        });
    }
    required_ids.is_empty()
}

impl ControlBar {
    // ---------------------------------------------------------------------------
    // Science purchase system
    // C++ ControlBar.cpp:143-485, 2907-2966
    // ---------------------------------------------------------------------------

    /// The presentation backend belongs to the receiving match's bar.
    pub fn set_native_hud(&mut self, enabled: bool) {
        self.native_hud = enabled;
        if !enabled {
            self.native_position = NativeHudPosition::Bottom;
        }
    }

    pub fn set_native_position(&mut self, position: NativeHudPosition) {
        if self.native_hud && self.native_position != position {
            self.native_position = position;
            self.mark_ui_dirty();
        }
    }

    pub fn native_left(&self) -> bool {
        self.native_position == NativeHudPosition::Left
    }

    pub fn native_right(&self) -> bool {
        self.native_position == NativeHudPosition::Right
    }

    pub fn native_side(&self) -> bool {
        self.native_position != NativeHudPosition::Bottom
    }

    pub fn native_hud(&self) -> bool {
        self.native_hud
    }

    /// Use the same local command definitions as the retail presentation.
    pub fn promotion_command(&self, name: &str) -> Option<CommandButton> {
        self.receiving_upgrade_actions.as_ref()?
            .buttons.find_command_button_resolved(name)
            .map(Self::command_from_definition)
            .filter(|command| command.command_type == CommandType::PurchaseScience)
    }

    pub fn request_native_promotion(
        &self,
        name: &str,
        player_id: u32,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
    ) -> bool {
        let state = &self.science_state;
        if !self.native_hud || !state.is_visible || self.observer_mode
            || !state.rank1_buttons.iter().chain(&state.rank3_buttons).chain(&state.rank8_buttons)
                .any(|b| b.command_name == name && b.is_enabled && !b.is_purchased && !b.is_hidden)
        {
            return false;
        }
        let Some(button) = self.promotion_command(name) else { return false };
        self.publish_host_command_if_enabled(
            &button,
            CommandSourceType::FromUser,
            &ControlBarContext { player_id, ..Default::default() },
            ui,
            super::HostControlBarInputProvenance::InjectedOrUnknown,
        )
    }

    fn ensure_generals_exp_layout(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        if self.native_hud { return; }
        if leftover_find_window(GEN_EXP_PARENT, receiving_manager).is_none() {
            // C++ ControlBar.cpp:1058-1062 winCreateLayout("GeneralsExpPoints.wnd")
            // then bind GenExpParent as CP_PURCHASE_SCIENCE. Retail .wnd may be
            // absent in this tree — fail-closed stub windows still receive hide.
            (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
                let _ =
                    receiving_manager.create_layout_with_windows("GeneralsExpPoints.wnd", effects);
            })(receiving_manager);
            leftover_ensure_named_window(GEN_EXP_PARENT, receiving_manager, effects);
            leftover_ensure_named_window(GEN_EXP_PROGRESS, receiving_manager, effects);
            leftover_ensure_named_window(
                "GeneralsExpPoints.wnd:ButtonExit",
                receiving_manager,
                effects,
            );
            leftover_ensure_named_window(BUTTON_GENERAL, receiving_manager, effects);
            leftover_hide_window(GEN_EXP_PARENT, true, receiving_manager);
            leftover_hide_window("GeneralsExpPoints.wnd", true, receiving_manager);
            // The windowed host can select the scheme before opening this layout.
            if let Some((name, scale)) = game_engine::common::ini::get_control_bar_scheme_manager()
                .and_then(|manager| {
                    let manager = manager.read();
                    let scheme = manager.get_active_scheme()?;
                    Some((scheme.power_purchase_image.clone(), manager.get_multiplier()))
                })
            {
                apply_purchase_science_art(&name, scale, receiving_manager, effects);
            }
        }
        leftover_bind_purchase_science_windows_init(receiving_manager, effects);
        self.science_layout_loaded =
            leftover_find_window(GEN_EXP_PARENT, receiving_manager).is_some();
    }

    /// Resolve a CommandButton by name for leftover setControlCommand / click.
    fn leftover_lookup_command_button(&self, command_name: &str) -> Option<CommandButton> {
        self.leftover_command_button_by_name(command_name)
    }

    fn leftover_apply_purchase_science_windows(
        &self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        if self.native_hud { return; }
        let rank_windows = purchase_science_windows(receiving_manager);
        let mut apply_rank = |prefix: &str, windows: &[PurchaseScienceWindow], buttons: &[ScienceButtonState]| {
            for unused in windows.iter().skip(buttons.len()).flatten() {
                if !unused.borrow().is_hidden() {
                    let _ = receiving_manager.hide_window(unused, true);
                }
            }
            for (i, button) in buttons.iter().enumerate() {
                let found = match windows.get(i) {
                    Some(win) => win.clone(),
                    None => leftover_find_window(&format!("GeneralsExpPoints.wnd:{prefix}{i}"), receiving_manager),
                };
                if let Some(win) = found {
                    let hidden = button.is_hidden || button.command_name.is_empty();
                    if win.borrow().is_hidden() != hidden {
                        let _ = receiving_manager.hide_window(&win, hidden);
                    }
                    let _ = win.borrow_mut().enable(button.is_enabled && !button.is_purchased);
                    {
                        let mut win = win.borrow_mut();
                        win.set_status(crate::gui::game_window::WindowStatus::USE_OVERLAY_STATES);
                        if button.is_purchased {
                            win.set_status(crate::gui::game_window::WindowStatus::ALWAYS_COLOR);
                        } else {
                            win.clear_status(crate::gui::game_window::WindowStatus::ALWAYS_COLOR);
                        }
                    }
                    if !button.command_name.is_empty() {
                        let cmd = self
                            .receiving_upgrade_actions
                            .as_ref()
                            .and_then(|actions| {
                                actions
                                    .buttons
                                    .find_command_button_resolved(&button.command_name)
                            })
                            .map(Self::command_from_definition)
                            .or_else(|| {
                                self.receiving_purchase_sciences
                                    .is_none()
                                    .then(|| {
                                        self.leftover_command_button_by_name(&button.command_name)
                                    })
                                    .flatten()
                            })
                            .unwrap_or_else(|| {
                                let mut fallback = CommandButton::default();
                                fallback.command_name = button.command_name.clone();
                                fallback.command_type = CommandType::PurchaseScience;
                                fallback
                            });
                        self.set_control_command(&win, &cmd, receiving_manager);
                    }
                }
            }
        };
        let [rank1_windows, rank3_windows, rank8_windows] = &rank_windows;
        apply_rank("ButtonRank1Number", rank1_windows, &self.science_state.rank1_buttons);
        apply_rank("ButtonRank3Number", rank3_windows, &self.science_state.rank3_buttons);
        apply_rank("ButtonRank8Number", rank8_windows, &self.science_state.rank8_buttons);

        leftover_set_button_text(
            GEN_EXP_POINTS_AVAILABLE,
            &self.science_state.available_points.to_string(),
            receiving_manager,
        );
        let title_key = format!("SCIENCE:Rank{}", self.science_state.rank_level);
        leftover_set_button_text(
            GEN_EXP_TITLE,
            &GameText::fetch(&title_key),
            receiving_manager,
        );
        leftover_set_progress(
            GEN_EXP_PROGRESS,
            (self.science_state.experience_progress * 100.0) as i32,
            receiving_manager,
        );
    }

    pub fn show_purchase_science(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.show_purchase_science_receiving(
            self.control_bar_script_game_ending(),
            receiving_manager,
            effects,
        );
    }
    pub fn show_purchase_science_receiving(
        &mut self,
        game_ending: bool,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        if game_ending {
            return;
        }
        self.ensure_generals_exp_layout(receiving_manager, effects);
        self.populate_purchase_science(receiving_manager);
        self.gen_star_flash = false;
        self.leftover_apply_purchase_science_windows(receiving_manager);
        self.science_state.is_visible = true;
        if self.native_hud { return; }
        if leftover_find_window(GEN_EXP_PARENT, receiving_manager).is_some() {
            if !leftover_window_is_hidden(GEN_EXP_PARENT, receiving_manager) {
                return;
            }
            leftover_hide_window(GEN_EXP_PARENT, false, receiving_manager);
            leftover_hide_window("GeneralsExpPoints.wnd", false, receiving_manager);
        }
        let transition_requested = leftover_transition_group("GenExpFade", receiving_manager);
        #[cfg(test)]
        if transition_requested {
            self.last_science_transition_group = Some("GenExpFade");
        }
        #[cfg(not(test))]
        let _ = transition_requested;
    }

    pub fn hide_purchase_science(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        if self.native_hud {
            self.science_state.is_visible = false;
            return;
        }
        // During the opening fade the parent is temporarily hidden. Finish
        // the transition before hiding it or frame nine will reopen the panel.
        if self.science_state.is_visible {
            receiving_manager.transition_remove("GenExpFade", false, None);
        }
        leftover_hide_window(GEN_EXP_PARENT, true, receiving_manager);
        leftover_hide_window("GeneralsExpPoints.wnd", true, receiving_manager);
        self.science_state.is_visible = false;
    }

    pub fn toggle_purchase_science(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.toggle_purchase_science_receiving(
            self.control_bar_script_game_ending(),
            receiving_manager,
            effects,
        );
    }
    pub fn toggle_purchase_science_receiving(
        &mut self,
        game_ending: bool,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        if !self.science_state.is_visible
            && (self.native_hud || leftover_window_is_hidden(GEN_EXP_PARENT, receiving_manager))
        {
            self.show_purchase_science_receiving(game_ending, receiving_manager, effects);
        } else {
            self.hide_purchase_science(receiving_manager);
        }
    }

    /// C++ ControlBarCallback.cpp:396-399 — ButtonGeneral (and CommandMap
    /// Alt+G via TheControlBar::toggle_purchase_science) opens/closes the
    /// GeneralsExpPoints window.
    pub fn on_generals_button(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.toggle_purchase_science(receiving_manager, effects);
    }

    /// Receive the immutable button state frozen by this match's presentation frame.
    pub fn apply_receiving_purchase_sciences(&mut self, buttons: [Vec<ScienceButtonState>; 3]) {
        self.receiving_purchase_sciences = Some(buttons);
    }

    fn install_receiving_purchase_sciences(&mut self) -> bool {
        let Some([rank1, rank3, rank8]) = &self.receiving_purchase_sciences else {
            return false;
        };
        self.science_state.rank1_buttons.clone_from(rank1);
        self.science_state.rank3_buttons.clone_from(rank3);
        self.science_state.rank8_buttons.clone_from(rank8);
        true
    }

    fn populate_purchase_science(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        if self.install_receiving_purchase_sciences() {
            self.update_context_purchase_science(receiving_manager);
            return;
        }
        // A complete exact-world evaluation outranks the partial frozen science-ID
        // compatibility input below; that input cannot reconstruct rank rows by itself.
        // Exact-world path: C++ ControlBar::populatePurchaseScience resolves
        // the local Player, its PlayerTemplate rank command sets, and
        // TheScienceStore. With a bound logic world those facts are evaluated
        // there and cross only as strings/scalars; a missing owner fact fails
        // closed rather than falling through to the process-active world.
        if let Some(port) = self.control_bar_roster_port() {
            self.science_state.rank1_buttons.clear();
            self.science_state.rank3_buttons.clear();
            self.science_state.rank8_buttons.clear();
            let Some(rank) = port.local_player_rank_experience() else {
                return;
            };
            let Some(presentation) = port.purchase_science_presentation() else {
                return;
            };
            self.science_state.available_points = presentation.available_points;
            self.science_state.rank_level = rank.rank_level;
            self.science_state.experience_progress = 0.0;
            self.science_state.rank_title_label = format!("SCIENCE:Rank{}", rank.rank_level);
            let convert = |rows: Vec<gamelogic::helpers::ClientPurchaseScienceButton>| {
                rows.into_iter()
                    .map(|row| ScienceButtonState {
                        command_name: row.command_name,
                        science_type: row.science_type,
                        is_hidden: row.is_hidden,
                        is_enabled: row.is_enabled,
                        is_purchased: row.is_purchased,
                    })
                    .collect()
            };
            self.science_state.rank1_buttons = convert(presentation.rank1_buttons);
            self.science_state.rank3_buttons = convert(presentation.rank3_buttons);
            self.science_state.rank8_buttons = convert(presentation.rank8_buttons);
            self.update_context_purchase_science(receiving_manager);
            return;
        }

        if self.receiving_upgrade_catalog.is_some() || self.presentation_science_ids.is_some() {
            self.science_state.rank1_buttons.clear();
            self.science_state.rank3_buttons.clear();
            self.science_state.rank8_buttons.clear();
            return;
        }

        // Ownerless compatibility harness fallback. This legacy path remains
        // only for fixtures that construct a ControlBar without binding a logic
        // world; production exact-world clients never use it.
        let player_arc = logic_player_list()
            .read()
            .ok()
            .and_then(|list| list.get_local_player().cloned());
        let Some(player_arc) = player_arc else {
            return;
        };
        let Ok(player) = player_arc.read() else {
            return;
        };

        let Some(store) = get_science_store() else {
            return;
        };

        self.science_state.available_points = player.get_science_purchase_points();
        self.science_state.rank_level = player.get_rank_level();
        self.science_state.experience_progress = 0.0;
        self.science_state.rank_title_label = format!("SCIENCE:Rank{}", player.get_rank_level());

        self.science_state.rank1_buttons.clear();
        self.science_state.rank3_buttons.clear();
        self.science_state.rank8_buttons.clear();

        let Some(template) = player.get_player_template() else {
            return;
        };
        let name1 = template.get_purchase_science_command_set_rank1();
        let name3 = template.get_purchase_science_command_set_rank3();
        let name8 = template.get_purchase_science_command_set_rank8();
        if name1.is_empty() || name3.is_empty() || name8.is_empty() {
            return;
        }
        // Keep the ownerless-harness binding gate, but read the catalog itself
        // from this bar's CommandDefinitions rather than the legacy enriched
        // ControlBarBridge mirror.
        if self.control_bar_bridge().is_none() {
            return;
        }
        let definitions = self.command_definitions.clone();
        let Some(common_bar) = definitions.as_ref().map(|definitions| definitions.buttons()) else {
            return;
        };
        let find_set = |name: &str| {
            super::control_bar_multi_select::find_catalog_command_set(self, name)
        };
        let (Some(set1), Some(set3), Some(set8)) =
            (find_set(name1), find_set(name3), find_set(name8))
        else {
            return;
        };

        let rank1_buttons =
            self.science_buttons_from_set(&player, &store, &common_bar, &set1, MAX_PURCHASE_SCIENCE_RANK_1, false);
        let rank3_buttons =
            self.science_buttons_from_set(&player, &store, &common_bar, &set3, MAX_PURCHASE_SCIENCE_RANK_3, true);
        let rank8_buttons =
            self.science_buttons_from_set(&player, &store, &common_bar, &set8, MAX_PURCHASE_SCIENCE_RANK_8, true);
        self.science_state.rank1_buttons = rank1_buttons;
        self.science_state.rank3_buttons = rank3_buttons;
        self.science_state.rank8_buttons = rank8_buttons;

        self.update_context_purchase_science(receiving_manager);
    }

    fn science_buttons_from_set(
        &self,
        player: &gamelogic::player::Player,
        store: &game_engine::common::rts::ScienceStore,
        common_bar: &game_engine::common::ini::ini_command_button::ControlBar,
        command_set: &game_engine::common::ini::ini_command_set::CommandSet,
        limit: usize,
        hide_invalid_science: bool,
    ) -> Vec<ScienceButtonState> {
        let hidden_slot = || ScienceButtonState {
            command_name: String::new(),
            science_type: SCIENCE_INVALID,
            is_hidden: true,
            is_enabled: false,
            is_purchased: false,
        };
        let mut buttons = Vec::new();
        for slot in 0..limit {
            let Some(slot_name) = self.receiving_command_slot(command_set, slot) else {
                buttons.push(hidden_slot());
                continue;
            };
            let Some(button) = common_bar.find_command_button_resolved(slot_name) else {
                buttons.push(hidden_slot());
                continue;
            };
            if (button.options_bits & CommandOption::ScriptOnly as u32) != 0 {
                buttons.push(hidden_slot());
                continue;
            }
            let science = button
                .parsed_science_required
                .first()
                .copied()
                .unwrap_or(SCIENCE_INVALID);
            let mut is_hidden = false;
            let mut is_enabled = false;
            let mut is_purchased = false;
            if science == SCIENCE_INVALID {
                is_hidden = hide_invalid_science;
            } else if player.is_science_disabled(science) {
                is_enabled = false;
            } else if player.is_science_hidden(science) {
                is_hidden = true;
            } else {
                let cost = store.get_science_purchase_cost(science);
                if !player.has_science(science)
                    && store.player_has_prereqs_for_science(player, science)
                    && cost <= player.get_science_purchase_points()
                {
                    is_enabled = true;
                }
                is_purchased = player.has_science(science);
                if !store.player_has_root_prereqs_for_science(player, science) {
                    is_hidden = true;
                }
            }
            buttons.push(ScienceButtonState {
                command_name: button.name.clone(),
                science_type: science,
                is_hidden,
                is_enabled,
                is_purchased,
            });
        }
        buttons
    }

    /// First enabled purchase-science button (C++ populatePurchaseScience order).
    pub fn first_capable_purchase_science_name(&self) -> Option<String> {
        for buttons in [
            &self.science_state.rank1_buttons,
            &self.science_state.rank3_buttons,
            &self.science_state.rank8_buttons,
        ] {
            for btn in buttons {
                if btn.is_enabled && !btn.is_purchased && !btn.command_name.is_empty() {
                    return Some(btn.command_name.clone());
                }
            }
        }
        None
    }

    fn leftover_experience_progress_percent(&self, player: &gamelogic::player::Player) -> i32 {
        if let Some(percent) = self.science_state.live_rank_progress_percent {
            return percent.clamp(0, 100);
        }
        // C++ ControlBar.cpp:383 reads the Player's own m_levelDown/m_levelUp.
        let skill = player.get_skill_points();
        let down = player.get_skill_points_level_down();
        let up = player.get_skill_points_level_up();
        let denom = up.wrapping_sub(down);
        if denom == 0 {
            return 0;
        }
        skill.wrapping_sub(down).wrapping_mul(100) / denom
    }

    fn update_context_purchase_science(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        if let Some(progress) = self.science_state.live_rank_progress_percent {
            if let Some(spp) = self.science_state.live_science_purchase_points {
                self.science_state.available_points = spp;
            }
            if let Some(rank) = self.science_state.live_rank_level {
                self.science_state.rank_level = rank;
            }
            self.science_state.experience_progress = (progress as f32 / 100.0).clamp(0.0, 1.0);
            if !self.native_hud { leftover_set_progress(GEN_EXP_PROGRESS, progress, receiving_manager); }
            return;
        }
        if let Some(port) = self.control_bar_roster_port() {
            let Some(rank) = port.local_player_rank_experience() else {
                return;
            };
            self.science_state.available_points = rank.science_purchase_points;
            let progress = rank.progress_percent;
            self.science_state.experience_progress = (progress as f32 / 100.0).clamp(0.0, 1.0);
            if !self.native_hud { leftover_set_progress(GEN_EXP_PROGRESS, progress, receiving_manager); }
            return;
        }
        // Ownerless compatibility harness fallback; bound exact-world clients
        // return above rather than consulting the process-active player list.
        let player_arc = logic_player_list()
            .read()
            .ok()
            .and_then(|list| list.get_local_player().cloned());
        let Some(player_arc) = player_arc else { return };
        let Ok(player) = player_arc.read() else {
            return;
        };

        self.science_state.available_points = player.get_science_purchase_points();
        let progress = self.leftover_experience_progress_percent(&player);
        self.science_state.experience_progress = (progress as f32 / 100.0).clamp(0.0, 1.0);
        leftover_set_progress(GEN_EXP_PROGRESS, progress, receiving_manager);
    }

    /// Bind live host rank / skill to GeneralsExpPoints ProgressBarExperience.
    ///
    /// C++ ControlBar::updateContextPurchaseScience reads the local player's
    /// skill vs rank thresholds. Leftover PlayerList skill is never written by
    /// Main, so presentation pushes the already-correct live percent.
    pub fn sync_rank_progress_from_presentation(
        &mut self,
        percent: i32,
        skill_points: i32,
        rank_level: i32,
        science_purchase_points: i32,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        let percent = percent.clamp(0, 100);
        self.science_state.live_rank_progress_percent = Some(percent);
        self.science_state.live_skill_points = Some(skill_points);
        self.science_state.live_rank_level = Some(rank_level);
        // The first client tick may precede the initial native roster. Restore
        // the constructor's flash once when the initial points arrive.
        if self.science_state.live_science_purchase_points.is_none()
            && science_purchase_points > 0
            && !self.science_state.is_visible
        {
            self.gen_star_flash = true;
        }
        self.science_state.live_science_purchase_points = Some(science_purchase_points);
        self.science_state.rank_level = rank_level;
        self.science_state.available_points = science_purchase_points;
        self.science_state.rank_title_label = format!("SCIENCE:Rank{rank_level}");
        self.science_state.experience_progress = (percent as f32 / 100.0).clamp(0.0, 1.0);
        if !self.native_hud { leftover_set_progress(GEN_EXP_PROGRESS, percent, receiving_manager); }
        // A repeated presentation snapshot is not a rank/point event.
        // showPurchaseScience must stay acknowledged until the next callback.
        self.leftover_apply_purchase_science_windows(receiving_manager);
    }

    /// Feed unlocked science names from PresentationFrame into purchase UI residual.
    ///
    /// Prefer this over live player-list / OBJECT_REGISTRY for dual-tick host paths.
    /// Marks matching rank buttons purchased; stores the full unlocked name list.
    /// Fail-closed: does not claim full ScienceStore / rank-point parity.
    pub fn sync_sciences_from_presentation(
        &mut self,
        unlocked_sciences: &[String],
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        let mut unlocked: Vec<String> = unlocked_sciences.to_vec();
        unlocked.sort();
        unlocked.dedup();
        self.science_state.unlocked_sciences = unlocked.clone();

        if self.install_receiving_purchase_sciences() {
            self.leftover_apply_purchase_science_windows(receiving_manager);
            self.mark_ui_dirty();
            return;
        }

        let mark = |buttons: &mut Vec<ScienceButtonState>| {
            for btn in buttons.iter_mut() {
                let purchased = unlocked.iter().any(|name| {
                    name.eq_ignore_ascii_case(&btn.command_name)
                        || (!btn.command_name.is_empty()
                            && name
                                .to_ascii_lowercase()
                                .contains(&btn.command_name.to_ascii_lowercase()))
                        || name.eq_ignore_ascii_case(&format!("{:?}", btn.science_type))
                });
                if purchased {
                    btn.is_purchased = true;
                    btn.is_enabled = false;
                }
            }
        };
        mark(&mut self.science_state.rank1_buttons);
        mark(&mut self.science_state.rank3_buttons);
        mark(&mut self.science_state.rank8_buttons);

        // When no INI buttons are loaded yet, seed purchased placeholders so HUD
        // residual still reflects snapshot sciences (fail-closed CommandSet art).
        if self.science_state.rank1_buttons.is_empty()
            && self.science_state.rank3_buttons.is_empty()
            && self.science_state.rank8_buttons.is_empty()
            && !unlocked.is_empty()
        {
            self.science_state.rank1_buttons = unlocked
                .iter()
                .take(MAX_PURCHASE_SCIENCE_RANK_1)
                .map(|name| ScienceButtonState {
                    command_name: name.clone(),
                    science_type: SCIENCE_INVALID,
                    is_hidden: false,
                    is_enabled: false,
                    is_purchased: true,
                })
                .collect();
        }
        self.leftover_apply_purchase_science_windows(receiving_manager);
        self.mark_ui_dirty();
    }

    pub fn get_science_state(&self) -> &SciencePurchaseState {
        &self.science_state
    }

    // ---------------------------------------------------------------------------
    // Control bar stage management
    // C++ ControlBar.cpp:2968-3053
    // ---------------------------------------------------------------------------

    /// Rebase the uncollapsed origin as well as the active scheme. Otherwise
    /// expanding a collapsed bar restores the previous display's coordinates.
    pub fn resize_control_bar_display(
        &mut self,
        manager: &crate::gui::window_manager::WindowManager,
        old: (i32, i32),
    ) {
        let (width, height) = manager.screen_size();
        if self.default_control_bar_captured {
            self.default_control_bar_x =
                (self.default_control_bar_x as f64 * width as f64 / old.0 as f64).round() as i32;
            self.default_control_bar_y =
                (self.default_control_bar_y as f64 * height as f64 / old.1 as f64).round() as i32;
        }
        if let Some(scheme) = game_engine::common::ini::get_control_bar_scheme_manager() {
            scheme.write().resize_display(width, height);
        }
        if let (Some(marker), Some(parent)) = (
            manager.find_window_by_name("ControlBar.wnd:BackgroundMarker"),
            manager.find_window_by_name("ControlBar.wnd:ControlBarParent"),
        ) {
            self.capture_control_bar_marker_owned(&marker.borrow(), &parent.borrow());
        }
    }

    fn capture_control_bar_position_owned(&mut self, parent: &crate::gui::GameWindow) {
        let (parent_x, parent_y) = parent.get_position();
        if !self.default_control_bar_captured {
            self.default_control_bar_x = parent_x;
            self.default_control_bar_y = parent_y;
            self.default_control_bar_captured = true;
        }
    }

    /// A parent can already be mutably borrowed by WND notification. Walk
    /// that known ancestor through the supplied borrow rather than silently
    /// truncating screen coordinates on a RefCell conflict.
    pub fn capture_control_bar_marker_owned(
        &self,
        marker: &crate::gui::GameWindow,
        parent: &crate::gui::GameWindow,
    ) {
        let Some(scheme_manager) = game_engine::common::ini::get_control_bar_scheme_manager()
        else {
            return;
        };
        let (mut x, mut y) = marker.get_position();
        let mut next = marker.get_parent();
        while let Some(window) = next {
            if std::ptr::eq(
                window.as_ref().as_ptr() as *const crate::gui::GameWindow,
                parent,
            ) {
                let (px, py) = parent.get_position();
                x += px;
                y += py;
                next = parent.get_parent();
            } else {
                let Ok(window) = window.try_borrow() else {
                    return;
                };
                let (px, py) = window.get_position();
                x += px;
                y += py;
                next = window.get_parent();
            }
        }
        let (parent_x, parent_y) = parent.get_position();
        scheme_manager.write().capture_marker_base_once(
            x + self.default_control_bar_x - parent_x,
            y + self.default_control_bar_y - parent_y,
        );
    }

    fn leftover_set_up_down_images(
        &self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        let Some(button) = leftover_find_window(BUTTON_LARGE, receiving_manager) else {
            return;
        };
        self.set_up_down_images_owned(&mut button.borrow_mut());
    }

    fn set_up_down_images_owned(&self, button: &mut crate::gui::GameWindow) {
        // C++ ControlBar::setUpDownImages (ControlBar.cpp:3128-3146): the
        // up/down toggle button shows the scheme's ToggleButtonDown* art in the
        // default stage and ToggleButtonUp* art when collapsed to the low
        // stage. Unresolved mapped images leave the slots unbound (the image
        // draw paints nothing, W3DPushButton.cpp:288-368).
        let Some(scheme_manager) = game_engine::common::ini::get_control_bar_scheme_manager()
        else {
            return;
        };
        let Some(scheme) = scheme_manager.read().get_active_scheme().cloned() else {
            return;
        };
        let (on, inside, pushed) = if self.control_bar_stage == ControlBarStage::Low {
            (
                &scheme.toggle_button_up_on,
                &scheme.toggle_button_up_in,
                &scheme.toggle_button_up_pushed,
            )
        } else {
            (
                &scheme.toggle_button_down_on,
                &scheme.toggle_button_down_in,
                &scheme.toggle_button_down_pushed,
            )
        };
        let data = button.instance_data_mut();
        if let Some(image) = leftover_mapped_image(on) {
            data.enabled_draw_data[0].image = Some(image);
        }
        if let Some(image) = leftover_mapped_image(inside) {
            data.hilite_draw_data[0].image = Some(image);
        }
        if let Some(image) = leftover_mapped_image(pushed) {
            data.hilite_draw_data[1].image = Some(image);
        }
    }

    /// Apply the original context/window visibility admission through the
    /// receiving receiving_manager, before any node in that tree is mutably borrowed.
    pub fn reveal_ingame_command_window_owned(
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        let mut set_hidden = |name: &str, hidden: bool| {
            if let Some(win) = receiving_manager.find_window_by_name(name) {
                let _ = receiving_manager.hide_window(&win, hidden);
            }
        };
        set_hidden("ControlBar.wnd:ControlBarParent", false);
        set_hidden("ControlBar.wnd:CommandWindow", false);
        set_hidden("ControlBar.wnd:UnderConstructionWindow", true);
        set_hidden("ControlBar.wnd:OCLTimerWindow", true);
        set_hidden("ControlBar.wnd:ObserverPlayerListWindow", true);
        set_hidden("ControlBar.wnd:ObserverPlayerInfoWindow", true);
        for i in 1..=14 {
            set_hidden(&format!("ControlBar.wnd:ButtonCommand{:02}", i), false);
        }
    }

    pub fn switch_control_bar_stage(
        &mut self,
        stage: ControlBarStage,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        effects.ui_mut().pending_control_bar_stage = None;
        let view = effects
            .standalone_view
            .as_deref_mut()
            .expect("standalone control bar requires receiving View");
        let parent = leftover_find_window(CONTROL_BAR_PARENT, receiving_manager);
        let mut viewport =
            crate::gui::callbacks::control_bar_callbacks::StandaloneControlBarViewport::new(
                receiving_manager,
                view,
            );
        self.switch_control_bar_stage_on_window_owned(
            stage,
            &mut viewport,
            self.control_bar_is_replay_game(),
            parent,
            receiving_manager,
        );
    }

    /// Resolve existing service handles before borrowing any tree node.
    /// The actual stage operation never traverses the receiving_manager recursively.
    pub fn switch_control_bar_stage_on_window_owned(
        &mut self,
        stage: ControlBarStage,
        viewport: &mut dyn crate::gui::callbacks::control_bar_callbacks::ControlBarViewport,
        replay: bool,
        parent: Option<std::rc::Rc<std::cell::RefCell<crate::gui::GameWindow>>>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        if stage == ControlBarStage::Squished {
            return;
        }
        let Some(parent) = parent else {
            return;
        };
        if !replay && stage == ControlBarStage::Default {
            (Self::reveal_ingame_command_window_owned)(receiving_manager);
        }
        let button = leftover_find_window(BUTTON_LARGE, receiving_manager);
        let marker = leftover_find_window("ControlBar.wnd:BackgroundMarker", receiving_manager);
        let mut parent = parent.borrow_mut();
        self.capture_control_bar_position_owned(&parent);
        if let Some(marker) = marker {
            self.capture_control_bar_marker_owned(&marker.borrow(), &parent);
        }
        // ControlBar.cpp:1222-1225 records both layer origins during init,
        // even in playback. Only the stage change is suppressed at :2981.
        if replay {
            return;
        }
        let mut button = button.as_ref().map(|button| button.borrow_mut());
        self.switch_control_bar_stage_with_button_owned(
            stage,
            viewport,
            replay,
            Some(&mut parent),
            button.as_deref_mut(),
            receiving_manager,
        );
    }

    /// CPP switchControlBarStage: replay is a no-op; the Squished case is
    /// commented out in the original switch and must not resize the view.
    pub fn switch_control_bar_stage_owned(
        &mut self,
        stage: ControlBarStage,
        viewport: &mut dyn crate::gui::callbacks::control_bar_callbacks::ControlBarViewport,
        replay: bool,
        parent: Option<&mut crate::gui::GameWindow>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        self.switch_control_bar_stage_with_button_owned(
            stage,
            viewport,
            replay,
            parent,
            None,
            receiving_manager,
        );
    }

    pub fn switch_control_bar_stage_with_button_owned(
        &mut self,
        stage: ControlBarStage,
        viewport: &mut dyn crate::gui::callbacks::control_bar_callbacks::ControlBarViewport,
        replay: bool,
        parent: Option<&mut crate::gui::GameWindow>,
        mut button: Option<&mut crate::gui::GameWindow>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        if replay || stage == ControlBarStage::Squished {
            return;
        }
        let Some(parent) = parent else {
            return;
        };
        if button.is_some() {
            // WND dispatch already borrows its receiving_manager; do not rediscover any
            // windows through that service during the notification.
            if !self.default_control_bar_captured {
                (self.default_control_bar_x, self.default_control_bar_y) = parent.get_position();
                self.default_control_bar_captured = true;
            }
        } else {
            self.capture_control_bar_position_owned(parent);
        }
        let (_, height) = viewport.display_size();
        let height = height as i32;
        self.control_bar_stage = stage;
        match stage {
            ControlBarStage::Default => {
                viewport.set_height_px((height as f32 * 0.80) as i32);
                let _ = parent.set_position(self.default_control_bar_x, self.default_control_bar_y);
                let _ = parent.hide(false, receiving_manager);
                if let Some(button) = button.as_deref_mut() {
                    self.set_up_down_images_owned(button);
                }
            }
            ControlBarStage::Low => {
                viewport.set_height_px(height);
                // CPP assignment truncates the complete subtraction, not 10%.
                let y = (height as f64 - 0.1 * height as f64) as i32;
                let _ = parent.set_position(self.default_control_bar_x, y);
                let _ = parent.hide(false, receiving_manager);
                if let Some(button) = button.as_deref_mut() {
                    self.set_up_down_images_owned(button);
                }
            }
            ControlBarStage::Hidden => {
                let _ = parent.hide(true, receiving_manager);
            }
            ControlBarStage::Squished => unreachable!(),
        }
    }

    pub fn toggle_control_bar_stage_owned(
        &mut self,
        viewport: &mut dyn crate::gui::callbacks::control_bar_callbacks::ControlBarViewport,
        replay: bool,
        parent: Option<&mut crate::gui::GameWindow>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        let stage = if self.control_bar_stage == ControlBarStage::Default {
            ControlBarStage::Low
        } else {
            ControlBarStage::Default
        };
        self.switch_control_bar_stage_owned(stage, viewport, replay, parent, receiving_manager);
    }

    pub fn toggle_control_bar_stage_with_button_owned(
        &mut self,
        viewport: &mut dyn crate::gui::callbacks::control_bar_callbacks::ControlBarViewport,
        replay: bool,
        parent: Option<&mut crate::gui::GameWindow>,
        button: Option<&mut crate::gui::GameWindow>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        let stage = if self.control_bar_stage == ControlBarStage::Default {
            ControlBarStage::Low
        } else {
            ControlBarStage::Default
        };
        self.switch_control_bar_stage_with_button_owned(
            stage,
            viewport,
            replay,
            parent,
            button,
            receiving_manager,
        );
    }

    /// C++ `ShowControlBar` (ControlBarCallback.cpp:489) when ControlBarParent is live.
    pub fn request_switch_control_bar_stage(
        stage: ControlBarStage,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
    ) {
        ui.pending_control_bar_stage = Some(stage);
    }

    pub fn apply_pending_control_bar_stage(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        if let Some(stage) = effects.ui_mut().pending_control_bar_stage.take() {
            self.switch_control_bar_stage(stage, receiving_manager, effects);
        }
    }

    pub fn toggle_control_bar_stage(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        if self.control_bar_stage == ControlBarStage::Default {
            self.switch_control_bar_stage(ControlBarStage::Low, receiving_manager, effects);
        } else {
            self.switch_control_bar_stage(ControlBarStage::Default, receiving_manager, effects);
        }
    }

    pub fn get_control_bar_stage(&self) -> ControlBarStage {
        self.control_bar_stage
    }

    // ---------------------------------------------------------------------------
    // Control bar scheme
    // C++ ControlBar.cpp:2726-2824
    // ---------------------------------------------------------------------------

    fn local_player_side_name(&self) -> String {
        if let Some(port) = self.control_bar_roster_port() {
            // Exact-world C++ Player::getSide. Keep the legacy empty-side
            // presentation default, but never substitute another world's side.
            return port
                .local_player_side_name()
                .filter(|side| !side.is_empty())
                .unwrap_or_else(|| "Observer".to_string());
        }
        // Ownerless compatibility harness fallback.
        logic_player_list()
            .read()
            .ok()
            .and_then(|list| list.get_local_player().cloned())
            .and_then(|player| player.read().ok().map(|guard| guard.get_side().clone()))
            .filter(|side| !side.is_empty())
            .unwrap_or_else(|| "Observer".to_string())
    }

    /// Apply the existing scheme receiving_manager for `player_side` (C++ ControlBarScheme.cpp:1139).
    fn apply_control_bar_scheme_for_side(
        &mut self,
        player_side: &str,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let side = if player_side.is_empty() {
            "Observer"
        } else {
            player_side
        };
        if let Some(scheme_manager) = game_engine::common::ini::get_control_bar_scheme_manager() {
            let mut scheme_manager = scheme_manager.write();
            let _ = scheme_manager.set_active_scheme_for_side(side);
            // C++ ControlBarScheme.cpp:1124-1125: m_multiplyer is
            // display_size / scheme ScreenCreationRes, set at scheme select.
            let (creation_w, creation_h) = scheme_manager
                .get_active_scheme()
                .map(|scheme| (scheme.screen_creation_res.x, scheme.screen_creation_res.y))
                .unwrap_or((800, 600));
            if creation_w > 0 && creation_h > 0 {
                let (screen_w, screen_h) = leftover_display_size(receiving_manager);
                scheme_manager.set_multiplier(
                    screen_w as f32 / creation_w as f32,
                    screen_h as f32 / creation_h as f32,
                );
            }
        }
        self.apply_scheme_button_art(receiving_manager, effects);
    }

    /// C++ ControlBarScheme::init (ControlBarScheme.cpp:401-662): bind the
    /// active scheme's fixed-HUD art to the ControlBar.wnd windows and move
    /// them to the scheme slot rects. Button art (options / idle worker /
    /// beacon / communicator / general / up-down toggle / queue slots / exp
    /// bar / u-attack) is stored on the same draw-data slots C++
    /// GadgetButtonSetEnabledImage / GadgetButtonSetHiliteImage /
    /// GadgetButtonSetHiliteSelectedImage / GadgetButtonSetDisabledImage write
    /// (enabled[0], hilite[0], hilite[1], disabled[0]). Image names that do
    /// not resolve through the mapped-image collection leave the slot unbound
    /// so the image draw paints nothing (W3DPushButton.cpp:288-368) — never a
    /// color fill from the authored placeholder.
    fn apply_scheme_button_art(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let scheme = game_engine::common::ini::get_control_bar_scheme_manager()
            .and_then(|manager| manager.read().get_active_scheme().cloned());
        self.build_up_clock_color = leftover_color_from_packed(
            scheme
                .as_ref()
                .map_or(DEFAULT_BUILD_UP_CLOCK_COLOR, |scheme| scheme.build_up_clock_color),
        );
        // ControlBarScheme.cpp:410 supplies WinUnitSelected's grid and border.
        if let Some(grid) = receiving_manager.find_window_by_name("ControlBar.wnd:WinUnitSelected") {
            grid.borrow_mut().instance_data_mut().enabled_draw_data[0].border_color = scheme
                .as_ref()
                .map_or(0x6400_0000, |scheme| scheme.command_bar_border_color);
        }
        // ControlBarScheme.cpp:412 updates the four inventory commands. Keep
        // this bar's resolved image separate from the shared command catalog.
        self.slot_exit_image = scheme.as_ref()
            .filter(|scheme| !scheme.command_marker_image.is_empty())
            .and_then(|scheme| leftover_mapped_image(&scheme.command_marker_image));
        self.general_button_images = None;
        let Some(scheme) = scheme else {
            self.set_command_bar_border_colors(None, None, None, None);
            return;
        };

        // ControlBarScheme.cpp:409 applies the four colors to the receiving bar.
        self.set_command_bar_border_colors(
            scheme.button_border_build_color,
            scheme.button_border_action_color,
            scheme.button_border_upgrade_color,
            scheme.button_border_system_color,
        );

        // C++ resMultiplier = display / m_ScreenCreationRes
        // (ControlBarScheme.cpp:417-419).
        let (screen_w, screen_h) = leftover_display_size(receiving_manager);
        let creation_w = scheme.screen_creation_res.x.max(1) as f32;
        let creation_h = scheme.screen_creation_res.y.max(1) as f32;
        let mult_x = screen_w as f32 / creation_w;
        let mult_y = screen_h as f32 / creation_h;
        let position = |v: i32, mult: f32, parent: i32| (v as f32 * mult - parent as f32) as i32;

        let bind_slot = |slot: &mut Option<crate::gui::game_window::Image>, name: &str| {
            if !name.is_empty() {
                if let Some(image) = leftover_mapped_image(name) {
                    *slot = Some(image);
                }
            }
        };

        // MoneyDisplay/PowerWindow carry no gadget art in C++ — they are only
        // repositioned/resized from the scheme coords (ControlBarScheme.cpp
        // 531-574); the empty image names keep bind_slot inert for them.
        let art_slots = [
            (
                "ControlBar.wnd:ButtonOptions",
                scheme.options_button_enable.as_str(),
                scheme.options_button_hightlited.as_str(),
                scheme.options_button_pushed.as_str(),
                scheme.options_button_disabled.as_str(),
                (scheme.options_ul, scheme.options_lr),
            ),
            (
                "ControlBar.wnd:ButtonIdleWorker",
                scheme.idle_worker_button_enable.as_str(),
                scheme.idle_worker_button_hightlited.as_str(),
                scheme.idle_worker_button_pushed.as_str(),
                scheme.idle_worker_button_disabled.as_str(),
                (scheme.worker_ul, scheme.worker_lr),
            ),
            (
                "ControlBar.wnd:ButtonPlaceBeacon",
                scheme.beacon_button_enable.as_str(),
                scheme.beacon_button_hightlited.as_str(),
                scheme.beacon_button_pushed.as_str(),
                scheme.beacon_button_disabled.as_str(),
                (scheme.beacon_ul, scheme.beacon_lr),
            ),
            (
                "ControlBar.wnd:PopupCommunicator",
                scheme.buddy_button_enable.as_str(),
                scheme.buddy_button_hightlited.as_str(),
                scheme.buddy_button_pushed.as_str(),
                scheme.buddy_button_disabled.as_str(),
                (scheme.chat_ul, scheme.chat_lr),
            ),
            (
                BUTTON_GENERAL,
                scheme.general_button_enable.as_str(),
                scheme.general_button_hightlited.as_str(),
                scheme.general_button_pushed.as_str(),
                scheme.general_button_disabled.as_str(),
                (scheme.general_ul, scheme.general_lr),
            ),
            (
                "ControlBar.wnd:MoneyDisplay",
                "",
                "",
                "",
                "",
                (scheme.money_ul, scheme.money_lr),
            ),
            (
                "ControlBar.wnd:PowerWindow",
                "",
                "",
                "",
                "",
                (scheme.power_bar_ul, scheme.power_bar_lr),
            ),
        ];
        for (window_name, enable, hilite, pushed, disabled, (ul, lr)) in art_slots {
            let Some(win) = leftover_find_window(window_name, receiving_manager) else {
                continue;
            };
            let mut guard = win.borrow_mut();
            {
                let data = guard.instance_data_mut();
                bind_slot(&mut data.enabled_draw_data[0].image, enable);
                bind_slot(&mut data.hilite_draw_data[0].image, hilite);
                bind_slot(&mut data.hilite_draw_data[1].image, pushed);
                bind_slot(&mut data.disabled_draw_data[0].image, disabled);
                if window_name == BUTTON_GENERAL {
                    self.general_button_images = data.enabled_draw_data[0]
                        .image
                        .clone()
                        .zip(data.hilite_draw_data[0].image.clone())
                        .map(|(normal, highlight)| [normal, highlight]);
                }
            }
            // C++ positions each button at scheme UL * resMultiplier minus the
            // parent screen position, and sizes it LR-UL * resMultiplier plus
            // COMMAND_BAR_SIZE_OFFSET (ControlBarScheme.cpp:432-447 and
            // siblings; the offset is added on every scheme winSetSize).
            let (width, height) = scheme_slot_size(ul.x, ul.y, lr.x, lr.y, mult_x, mult_y);
            // A degenerate scheme slot rect (UL == LR — scheme INI never
            // loaded) must not collapse the authored window to 1x1: C++ only
            // runs this math from a fully parsed ControlBarScheme::init, so
            // keep the authored ControlBar.wnd geometry instead. MoneyDisplay
            // (authored 360,437-439,456 Arial-8) stays inside the bar this way.
            if width > 0 && height > 0 {
                let (screen_x, screen_y) = guard.get_screen_position();
                let (rel_x, rel_y) = guard.get_position();
                let (parent_x, parent_y) = (screen_x - rel_x, screen_y - rel_y);
                let _ = guard.set_position(
                    position(ul.x, mult_x, parent_x),
                    position(ul.y, mult_y, parent_y),
                );
                let _ = effects.with_receiving_manager(receiving_manager, |effects| {
                    guard.set_size(width.max(1), height.max(1), effects)
                });
            }
        }

        // ExpBarForeground: C++ winSetEnabledImage(0, m_expBarForeground)
        // (ControlBarScheme.cpp:476-480).
        if let Some(win) =
            leftover_find_window("ControlBar.wnd:ExpBarForeground", receiving_manager)
        {
            if let Some(image) = leftover_mapped_image(&scheme.exp_bar_foreground_image) {
                let _ = win.borrow_mut().set_enabled_image(0, image);
            }
        }

        // RightHUD: C++ ControlBarScheme.cpp:407 TheControlBar->updateRightHUDImage
        // (ControlBar.cpp updateRightHUDImage: winSetEnabledImage(0, image)).
        // w3d_right_hud_draw only paints when WIN_STATUS_IMAGE is set
        // (W3DControlBar.cpp:74-81), so mirror C++ winSetEnabledImage's
        // status side effect explicitly.
        apply_scheme_right_hud_image(&scheme.right_hud_image, receiving_manager);

        // WinUAttack: enabled + disabled(=highlight) images and slot reposition
        // (ControlBarScheme.cpp:629-651).
        if let Some(win) = leftover_find_window(WIN_U_ATTACK, receiving_manager) {
            let mut guard = win.borrow_mut();
            if let Some(image) = leftover_mapped_image(&scheme.u_attack_button_enable) {
                let _ = guard.set_enabled_image(0, image);
            }
            if let Some(image) = leftover_mapped_image(&scheme.u_attack_button_hightlited) {
                let data = guard.instance_data_mut();
                data.disabled_draw_data[0].image = Some(image);
            }
            let (screen_x, screen_y) = guard.get_screen_position();
            let (rel_x, rel_y) = guard.get_position();
            let (parent_x, parent_y) = (screen_x - rel_x, screen_y - rel_y);
            let _ = guard.set_position(
                position(scheme.u_attack_ul.x, mult_x, parent_x),
                position(scheme.u_attack_ul.y, mult_y, parent_y),
            );
            let (width, height) = scheme_slot_size(
                scheme.u_attack_ul.x,
                scheme.u_attack_ul.y,
                scheme.u_attack_lr.x,
                scheme.u_attack_lr.y,
                mult_x,
                mult_y,
            );
            let _ = effects.with_receiving_manager(receiving_manager, |effects| {
                guard.set_size(width.max(1), height.max(1), effects)
            });
        }

        // Build queue slots: disabled image = scheme queue art
        // (C++ updateBuildQueueDisabledImages, ControlBar.cpp:2832-2870).
        if !scheme.queue_button_image.is_empty() {
            if let Some(image) = leftover_mapped_image(&scheme.queue_button_image) {
                for index in 1..=9 {
                    if let Some(win) = leftover_find_window(
                        &format!("ControlBar.wnd:ButtonQueue{index:02}"),
                        receiving_manager,
                    ) {
                        let mut guard = win.borrow_mut();
                        let data = guard.instance_data_mut();
                        data.disabled_draw_data[0].image = Some(image.clone());
                    }
                }
            }
        }

        // Min/max toggle (ButtonLarge): scheme slot position; art comes from
        // setUpDownImages on every stage switch
        // (ControlBarScheme.cpp:603-627, ControlBar.cpp:3128-3146).
        if let Some(win) = leftover_find_window(BUTTON_LARGE, receiving_manager) {
            let mut guard = win.borrow_mut();
            let (screen_x, screen_y) = guard.get_screen_position();
            let (rel_x, rel_y) = guard.get_position();
            let (parent_x, parent_y) = (screen_x - rel_x, screen_y - rel_y);
            let _ = guard.set_position(
                position(scheme.min_max_ul.x, mult_x, parent_x),
                position(scheme.min_max_ul.y, mult_y, parent_y),
            );
            let (width, height) = scheme_slot_size(
                scheme.min_max_ul.x,
                scheme.min_max_ul.y,
                scheme.min_max_lr.x,
                scheme.min_max_lr.y,
                mult_x,
                mult_y,
            );
            let _ = effects.with_receiving_manager(receiving_manager, |effects| {
                guard.set_size(width.max(1), height.max(1), effects)
            });
        }
        apply_purchase_science_art(
            &scheme.power_purchase_image,
            (mult_x, mult_y),
            receiving_manager,
            effects,
        );
        self.leftover_set_up_down_images(receiving_manager);
    }

    pub fn set_control_bar_scheme_by_player_side(
        &mut self,
        player_side: &str,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.apply_control_bar_scheme_for_side(player_side, receiving_manager, effects);
        self.apply_scheme_context_and_default_stage(receiving_manager, effects);
    }

    pub fn set_control_bar_scheme_by_player(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.apply_control_bar_scheme_for_side(
            &self.local_player_side_name(),
            receiving_manager,
            effects,
        );
        self.apply_scheme_context_and_default_stage(receiving_manager, effects);
    }

    pub fn set_control_bar_scheme_by_player_side_owned(
        &mut self,
        player_side: &str,
        viewport: &mut dyn crate::gui::callbacks::control_bar_callbacks::ControlBarViewport,
        replay: bool,
        observer: bool,
        parent: Option<std::rc::Rc<std::cell::RefCell<crate::gui::GameWindow>>>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.apply_control_bar_scheme_for_side(player_side, receiving_manager, effects);
        self.observer_mode = observer;
        self.clear_observer_target_owned();
        if observer {
            super::control_bar_observer::init_observer_controls(receiving_manager);
            super::control_bar_observer::ensure_gen_arrow_from_mapped_images(&mut self.gen_arrow, receiving_manager);
            let _ =
                self.switch_to_context(ControlBarState::Observer, None, receiving_manager, effects);
        } else {
            let _ = self.switch_to_context(ControlBarState::None, None, receiving_manager, effects);
        }
        self.apply_player_scheme_controls(receiving_manager);
        self.switch_control_bar_stage_on_window_owned(
            ControlBarStage::Default,
            viewport,
            replay,
            parent,
            receiving_manager,
        );
        self.mark_ui_dirty();
    }

    fn apply_scheme_context_and_default_stage(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.apply_scheme_context(receiving_manager, effects);
        self.switch_control_bar_stage(ControlBarStage::Default, receiving_manager, effects);
        self.mark_ui_dirty();
    }

    fn apply_scheme_context(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let is_observer = if let Some(port) = self.player_status_port() {
            port.local_player_is_observer().unwrap_or(false)
        } else {
            logic_player_list()
                .read()
                .ok()
                .and_then(|list| list.get_local_player().cloned())
                .and_then(|p| p.read().ok().map(|guard| guard.is_player_observer()))
                .unwrap_or(false)
        };

        if is_observer {
            self.observer_mode = true;
            super::control_bar_observer::init_observer_controls(receiving_manager);
            super::control_bar_observer::ensure_gen_arrow_from_mapped_images(&mut self.gen_arrow, receiving_manager);
            let _ =
                self.switch_to_context(ControlBarState::Observer, None, receiving_manager, effects);
        } else {
            self.observer_mode = false;
            let _ = self.switch_to_context(ControlBarState::None, None, receiving_manager, effects);
        }

        self.apply_player_scheme_controls(receiving_manager);
    }

    // ControlBar.cpp:2740-2765. Restore the active player's controls when
    // the same layout is reused after observing a match.
    fn apply_player_scheme_controls(
        &self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        let observer = self.observer_mode;
        let game_mode = self.control_bar_game_mode();
        let online = matches!(
            game_mode,
            generals_game_domain::primitives::GAME_LAN
                | generals_game_domain::primitives::GAME_INTERNET
        );
        leftover_hide_window("ControlBar.wnd:ButtonPlaceBeacon", observer || !online, receiving_manager);
        leftover_hide_window("ControlBar.wnd:ButtonIdleWorker", observer, receiving_manager);
        if !observer {
            leftover_hide_window(BUTTON_GENERAL, false, receiving_manager);
        }
        leftover_enable_window(BUTTON_GENERAL, !observer, receiving_manager);
    }

    // ---------------------------------------------------------------------------
    // Player event handlers
    // C++ ControlBar.cpp:1651-1682
    // ---------------------------------------------------------------------------

    fn leftover_maybe_flash_control_bar_arrow(
        &self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
    ) {
        let current_points = if let Some(port) = self.control_bar_roster_port() {
            port.local_player_rank_experience()
                .map(|rank| rank.science_purchase_points)
                .unwrap_or(0)
        } else {
            // Ownerless compatibility harness fallback.
            logic_player_list()
                .read()
                .ok()
                .and_then(|list| list.get_local_player().cloned())
                .and_then(|p| p.read().ok().map(|g| g.get_science_purchase_points()))
                .unwrap_or(0)
        };
        if self.last_flashed_at_point_value > current_points {
            return;
        }
        if ui.get_input_enabled() {
            leftover_transition_group("ControlBarArrow", receiving_manager);
        }
    }

    pub fn on_player_rank_changed(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
    ) {
        self.leftover_maybe_flash_control_bar_arrow(receiving_manager, ui);
        self.gen_star_flash = true;
        self.mark_ui_dirty();
    }

    pub fn on_player_science_purchase_points_changed(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
    ) {
        self.leftover_maybe_flash_control_bar_arrow(receiving_manager, ui);
        self.gen_star_flash = true;
        self.mark_ui_dirty();
    }
    /// Native match callback: the purchase-point value comes from the
    /// receiving player, never the independent Core player list.
    pub fn on_receiving_player_rank_or_points_changed(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
        purchase_points: i32,
    ) {
        // Native callbacks can precede this tick's frozen presentation.
        // getStarImage must already see the points that armed the flash.
        self.science_state.live_science_purchase_points = Some(purchase_points);
        if self.last_flashed_at_point_value <= purchase_points && ui.get_input_enabled() {
            leftover_transition_group("ControlBarArrow", receiving_manager);
        }
        self.gen_star_flash = true;
        self.mark_ui_dirty();
    }


    // ---------------------------------------------------------------------------
    // Special power shortcut bar
    // C++ ControlBar.cpp:3198-3747
    // ---------------------------------------------------------------------------

    fn leftover_shortcut_button_name(&self, index: usize) -> String {
        if self.special_power_shortcut_layout.is_empty() {
            format!("ControlBar.wnd:ButtonCommand{}", index + 1)
        } else {
            format!(
                "{}:ButtonCommand{}",
                self.special_power_shortcut_layout,
                index + 1
            )
        }
    }

    fn leftover_shortcut_parent_name(&self, index: usize) -> String {
        if self.special_power_shortcut_layout.is_empty() {
            format!("ControlBar.wnd:ButtonParent{}", index + 1)
        } else {
            format!(
                "{}:ButtonParent{}",
                self.special_power_shortcut_layout,
                index + 1
            )
        }
    }

    fn leftover_shortcut_bar_parent_name(&self) -> String {
        if self.special_power_shortcut_layout.is_empty() {
            "ControlBar.wnd:GenPowersShortcutBarParent".to_string()
        } else {
            format!(
                "{}:GenPowersShortcutBarParent",
                self.special_power_shortcut_layout
            )
        }
    }

    pub fn init_special_power_shortcut_bar(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        if self.native_hud { return; }
        self.shortcut_animation.reset();
        self.special_power_shortcuts.clear();
        self.special_power_shortcut_count = 0;
        self.special_power_shortcut_layout.clear();

        let (button_count, win_name) = if let Some(snapshot) = &self.receiving_shortcuts {
            if !snapshot.player_active {
                return;
            }
            (snapshot.button_count, snapshot.layout.clone())
        } else if let Some(port) = self.control_bar_roster_port() {
            // C++ initSpecialPowerShortcutBar reads the local player's active
            // bit and PlayerTemplate shortcut layout. In a bound client both
            // facts come from that client's owning world; missing owner facts
            // fail closed.
            if !port.local_player_is_active().unwrap_or(false) {
                return;
            }
            let Some((button_count, win_name)) = port.local_shortcut_layout() else {
                return;
            };
            (button_count, win_name)
        } else {
            // Ownerless compatibility harness fallback.
            let player_arc = logic_player_list()
                .read()
                .ok()
                .and_then(|list| list.get_local_player().cloned());
            let Some(player_arc) = player_arc else { return };
            let Ok(player) = player_arc.read() else {
                return;
            };
            if !player.is_player_active() {
                return;
            }
            let Some(template) = player.get_player_template() else {
                return;
            };
            (
                template.get_special_power_shortcut_button_count().max(0) as usize,
                template.get_special_power_shortcut_win_name().to_string(),
            )
        };
        if button_count == 0 || win_name.is_empty() {
            return;
        }
        self.special_power_shortcut_count = button_count.min(MAX_SPECIAL_POWER_SHORTCUTS);
        self.special_power_shortcut_layout = win_name.clone();

        (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
            let _ = receiving_manager.create_layout_with_windows(&win_name, effects);
        })(receiving_manager);
        leftover_hide_window(
            &self.leftover_shortcut_bar_parent_name(),
            true,
            receiving_manager,
        );
        leftover_hide_window(
            &win_name,
            leftover_find_window(&win_name, receiving_manager).is_some(),
            receiving_manager,
        );

        self.special_power_shortcuts
            .resize_with(self.special_power_shortcut_count, || SpecialPowerShortcutState {
                command_name: String::new(),
                availability: CommandAvailability::Hidden,
                multiplier_count: 1,
                is_hidden: true,
            });
        // C++ names and hides every authored slot, including slots beyond the
        // faction's command count. China has eleven frames and uses ten.
        for i in 0..MAX_SPECIAL_POWER_SHORTCUTS {
            let button_name = self.leftover_shortcut_button_name(i);
            if let Some(win) = leftover_find_window(&button_name, receiving_manager) {
                let mut win = win.borrow_mut();
                win.set_status(crate::gui::game_window::WindowStatus::USE_OVERLAY_STATES);
                win.set_status(crate::gui::game_window::WindowStatus::SHORTCUT_BUTTON);
                let _ = win.hide(true, receiving_manager);
            }
            leftover_hide_window(
                &self.leftover_shortcut_parent_name(i),
                true,
                receiving_manager,
            );
        }
    }

    pub fn apply_receiving_shortcuts(
        &mut self,
        snapshot: ReceivingShortcutSnapshot,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        let layout_changed = self.receiving_shortcuts.as_ref().is_none_or(|old| {
            old.layout != snapshot.layout
                || old.button_count != snapshot.button_count
                || old.player_active != snapshot.player_active
        });
        if layout_changed {
            self.hide_special_power_shortcut(receiving_manager);
            self.special_power_shortcuts.clear();
            self.special_power_shortcut_count = 0;
            self.special_power_shortcut_layout.clear();
        }
        self.receiving_shortcuts = Some(snapshot);
        if layout_changed {
            self.init_special_power_shortcut_bar(receiving_manager, effects);
        }
        self.mark_ui_dirty();
    }

    fn populate_receiving_shortcuts(
        &mut self,
        snapshot: &ReceivingShortcutSnapshot,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        let actions = self.receiving_upgrade_actions.clone();
        for i in 0..self.special_power_shortcuts.len() {
            let Some(entry) = snapshot.entries.get(i).filter(|_| snapshot.player_active) else {
                self.special_power_shortcuts[i].command_name.clear();
                self.special_power_shortcuts[i].is_hidden = true;
                self.leftover_apply_shortcut_window(
                    i,
                    true,
                    CommandAvailability::Hidden,
                    1,
                    None,
                    receiving_manager,
                );
                continue;
            };
            let Some(definition) = actions.as_deref().and_then(|actions| {
                actions
                    .buttons
                    .find_command_button_resolved(&entry.command_name)
            }) else {
                self.special_power_shortcuts[i].command_name.clear();
                self.special_power_shortcuts[i].is_hidden = true;
                self.leftover_apply_shortcut_window(
                    i,
                    true,
                    CommandAvailability::Hidden,
                    1,
                    None,
                    receiving_manager,
                );
                continue;
            };
            let mut command = Self::command_from_definition(definition);
            if let Some(purchase) = entry.ranked_purchase_command.as_deref().and_then(|name| {
                actions
                    .as_deref()?
                    .buttons
                    .find_command_button_resolved(name)
            }) {
                command.button_image.clone_from(&purchase.button_image);
                if !purchase.conflicting_label.is_empty() {
                    command.text_label.clone_from(&purchase.conflicting_label);
                }
                if !purchase.descriptive_text.is_empty() {
                    command
                        .descriptive_text
                        .clone_from(&purchase.descriptive_text);
                }
            }
            self.special_power_shortcuts[i]
                .command_name
                .clone_from(&entry.command_name);
            log::trace!("HUD clock shortcut={i} {entry:?}");
            self.special_power_shortcuts[i].availability = entry.availability;
            self.special_power_shortcuts[i].multiplier_count = entry.ready_count;
            self.special_power_shortcuts[i].is_hidden =
                entry.availability == CommandAvailability::Hidden;
            if let Some(win) =
                leftover_find_window(&self.leftover_shortcut_button_name(i), receiving_manager)
            {
                self.set_control_command(&win, &command, receiving_manager);
            }
            self.leftover_apply_shortcut_window(
                i,
                self.special_power_shortcuts[i].is_hidden,
                entry.availability,
                entry.ready_count,
                entry.inverse_clock_percent,
                receiving_manager,
            );
        }
    }

    fn leftover_player_has_object_template(
        player: &gamelogic::player::Player,
        template_name: &str,
    ) -> bool {
        if template_name.is_empty() {
            return false;
        }
        let mut found = false;
        let _ = player.iterate_objects(|obj_arc| {
            if found {
                return Ok(());
            }
            if let Ok(obj) = obj_arc.read() {
                if obj.get_template_name().eq_ignore_ascii_case(template_name) {
                    found = true;
                }
            }
            Ok(())
        });
        found
    }

    fn leftover_has_any_shortcut_special_power(player: &gamelogic::player::Player) -> bool {
        let mut found = false;
        let _ = player.iterate_objects(|obj_arc| {
            if found {
                return Ok(());
            }
            if let Ok(obj) = obj_arc.read() {
                if obj
                    .find_any_shortcut_special_power_module_interface()
                    .is_some()
                {
                    found = true;
                }
            }
            Ok(())
        });
        found
    }

    fn leftover_shortcut_module_name_and_ready(
        obj: &gamelogic::object::Object,
    ) -> Option<(String, bool, f32)> {
        let mut behavior = obj.find_any_shortcut_special_power_module_interface()?;
        let mut guard = behavior.access().ok()?;
        let sp = guard.get_special_power_module_interface()?;
        let template_any = sp.get_special_power_template()?;
        let template = template_any.downcast_ref::<std::sync::Arc<
            gamelogic::object::special_power_template::SpecialPowerTemplate,
        >>()?;
        Some((
            template.get_name().to_string(),
            sp.is_ready(),
            sp.get_percent_ready(),
        ))
    }

    fn leftover_count_ready_shortcut_special_powers(
        player: &gamelogic::player::Player,
        special_power_name: &str,
    ) -> i32 {
        if special_power_name.is_empty() {
            return 0;
        }
        let mut count = 0;
        let _ = player.iterate_objects(|obj_arc| {
            let Ok(obj) = obj_arc.read() else {
                return Ok(());
            };
            if let Some((name, ready, _)) = Self::leftover_shortcut_module_name_and_ready(&obj) {
                if name.eq_ignore_ascii_case(special_power_name) && ready {
                    count += 1;
                }
            }
            Ok(())
        });
        count
    }

    fn leftover_find_most_ready_shortcut_object(
        player: &gamelogic::player::Player,
        special_power_name: &str,
    ) -> Option<u32> {
        if special_power_name.is_empty() {
            return None;
        }
        let mut best_id = None;
        let mut best_ready = -1.0f32;
        let _ = player.iterate_objects(|obj_arc| {
            let Ok(obj) = obj_arc.read() else {
                return Ok(());
            };
            if let Some((name, _, ready)) = Self::leftover_shortcut_module_name_and_ready(&obj) {
                if name.eq_ignore_ascii_case(special_power_name) && ready > best_ready {
                    best_ready = ready;
                    best_id = Some(obj.get_id());
                }
            }
            Ok(())
        });
        best_id
    }

    fn shortcut_player_has_object_template(
        &self,
        player: Option<&gamelogic::player::Player>,
        template_name: &str,
    ) -> bool {
        if template_name.is_empty() {
            return false;
        }
        if let Some(port) = self.control_bar_roster_port() {
            return port
                .local_player_has_object_template(template_name)
                .unwrap_or(false);
        }
        player
            .map(|player| Self::leftover_player_has_object_template(player, template_name))
            .unwrap_or(false)
    }

    fn shortcut_has_any_special_power(
        &self,
        player: Option<&gamelogic::player::Player>,
    ) -> bool {
        if let Some(port) = self.control_bar_roster_port() {
            return port.has_any_shortcut_special_power().unwrap_or(false);
        }
        player
            .map(Self::leftover_has_any_shortcut_special_power)
            .unwrap_or(false)
    }

    fn shortcut_count_ready_special_powers(
        &self,
        player: Option<&gamelogic::player::Player>,
        power: &gamelogic::object::special_power_template::SpecialPowerTemplate,
    ) -> i32 {
        if let Some(port) = self.control_bar_roster_port() {
            return port
                .count_ready_shortcut_special_powers(power.get_special_power_type())
                .unwrap_or(0);
        }
        player
            .map(|player| {
                Self::leftover_count_ready_shortcut_special_powers(player, power.get_name())
            })
            .unwrap_or(0)
    }

    fn shortcut_find_most_ready_object(
        &self,
        player: Option<&gamelogic::player::Player>,
        power: &gamelogic::object::special_power_template::SpecialPowerTemplate,
    ) -> Option<u32> {
        if let Some(port) = self.control_bar_roster_port() {
            return port.most_ready_shortcut_object(power.get_special_power_type());
        }
        player.and_then(|player| {
            Self::leftover_find_most_ready_shortcut_object(player, power.get_name())
        })
    }

    fn leftover_apply_shortcut_window(
        &self,
        index: usize,
        hidden: bool,
        availability: CommandAvailability,
        ready_count: i32,
        inverse_clock_percent: Option<u8>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        let button_name = self.leftover_shortcut_button_name(index);
        let parent_name = self.leftover_shortcut_parent_name(index);
        leftover_hide_window(&button_name, hidden, receiving_manager);
        leftover_hide_window(&parent_name, hidden, receiving_manager);
        if let Some(win) = leftover_find_window(&button_name, receiving_manager) {
            let mut win = win.borrow_mut();
            if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) = win.widget_mut() {
                let clock = inverse_clock_percent.filter(|_| {
                    !hidden && availability == CommandAvailability::NotReady
                });
                button.set_control_bar_clock(clock, self.build_up_clock_color);
            }
            if hidden {
                let _ = win.set_text("");
                return;
            }
            win.clear_status(crate::gui::game_window::WindowStatus::NOT_READY);
            win.clear_status(crate::gui::game_window::WindowStatus::ALWAYS_COLOR);
            match availability {
                CommandAvailability::Hidden => {
                    let _ = win.hide(true, receiving_manager);
                }
                CommandAvailability::Restricted => {
                    let _ = win.enable(false);
                }
                CommandAvailability::NotReady => {
                    let _ = win.enable(false);
                    win.set_status(crate::gui::game_window::WindowStatus::NOT_READY);
                }
                CommandAvailability::CantAfford => {
                    let _ = win.enable(false);
                    win.set_status(crate::gui::game_window::WindowStatus::ALWAYS_COLOR);
                }
                _ => {
                    let _ = win.enable(true);
                }
            }
        }
        if ready_count > 1 {
            leftover_set_button_text(&button_name, &ready_count.to_string(), receiving_manager);
        } else {
            leftover_set_button_text(&button_name, "", receiving_manager);
        }
    }

    /// Resolve the upgrade template for the shortcut gate from the receiving
    /// catalog first, then the active legacy center used by ownerless harnesses.
    /// The completion check itself remains runtime/player owned.
    fn resolve_shortcut_upgrade_template(&self, name: &str) -> Option<Arc<UpgradeTemplate>> {
        if name.is_empty() {
            return None;
        }
        if let Some(center) = self.receiving_upgrade_catalog.as_ref() {
            return center.find_upgrade(name);
        }
        with_upgrade_center(|center| center.find_upgrade(name))
    }

    /// Resolve the same special-power template instance the legacy enriched
    /// CommandButton catalog materialized from this parsed catalog name.
    fn catalog_special_power_template(
        name: &str,
    ) -> Option<Arc<gamelogic::object::special_power_template::SpecialPowerTemplate>> {
        if name.is_empty() {
            return None;
        }
        Some(gamelogic::object::special_power_template::find_or_create_special_power_template(
            &game_engine::common::ascii_string::AsciiString::from(name),
        ))
    }

    fn populate_special_power_shortcut_with_upgrade_source(
        &mut self,
        upgrade_source: crate::gui::gui_callbacks::control_bar_popup_description::UpgradeTooltipSource<'_>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if self.special_power_shortcut_count == 0 {
            return Ok(());
        }
        if self.receiving_shortcuts.is_some() {
            self.update_special_power_shortcut_availability(receiving_manager);
            return Ok(());
        }

        let roster_port = self.control_bar_roster_port();
        let legacy_player_arc = if roster_port.is_none() {
            logic_player_list()
                .read()
                .ok()
                .and_then(|list| list.get_local_player().cloned())
        } else {
            None
        };
        let legacy_player = legacy_player_arc
            .as_ref()
            .and_then(|player_arc| player_arc.read().ok());
        let player_ref = legacy_player.as_deref();
        let set_name = if let Some(port) = roster_port.as_ref() {
            port.local_shortcut_command_set()
        } else {
            let Some(player) = player_ref else {
                return Ok(());
            };
            if !player.is_local_player() {
                return Ok(());
            }
            player
                .get_player_template()
                .map(|template| template.get_special_power_shortcut_command_set().to_string())
        };
        let Some(set_name) = set_name else {
            return Ok(());
        };
        if set_name.is_empty() {
            return Ok(());
        }

        // Keep the ownerless-harness binding gate, while the command-set and
        // button facts below come from this bar's canonical CommandDefinitions.
        if self.control_bar_bridge().is_none() {
            return Ok(());
        }
        let definitions = self.command_definitions.clone();
        let Some(common_bar) = definitions.as_ref().map(|definitions| definitions.buttons()) else {
            return Ok(());
        };

        let Some(command_set) =
            super::control_bar_multi_select::find_catalog_command_set(self, &set_name)
        else {
            return Ok(());
        };

        for i in 0..self.special_power_shortcut_count {
            leftover_hide_window(
                &self.leftover_shortcut_button_name(i),
                true,
                receiving_manager,
            );
            leftover_hide_window(
                &self.leftover_shortcut_parent_name(i),
                true,
                receiving_manager,
            );
        }

        let mut current_button = 0;
        for i in 0..self
            .special_power_shortcut_count
            .min(command_set.buttons.len())
        {
            let Some(slot_name) = self.receiving_command_slot(&command_set, i) else {
                continue;
            };
            let Some(definition) = common_bar.find_command_button_resolved(slot_name) else {
                continue;
            };

            if (definition.options_bits & CommandOption::NeedUpgrade as u32) != 0 {
                if let Some(upgrade) = self.resolve_shortcut_upgrade_template(&definition.upgrade) {
                    let completed = upgrade_source
                        .completed_upgrade(upgrade.get_name().as_str())
                        .unwrap_or_else(|| {
                            if let Some(port) = roster_port.as_ref() {
                                port.local_player_has_completed_upgrade_mask(
                                    upgrade.get_mask().bits(),
                                )
                                .unwrap_or(false)
                            } else {
                                player_ref
                                    .map(|player| player.has_upgrade_complete(upgrade.as_ref()))
                                    .unwrap_or(false)
                            }
                        });
                    if !completed {
                        continue;
                    }
                }
            }

            if (definition.options_bits & CommandOption::NeedSpecialPowerScience as u32) != 0 {
                let Some(power) = definition
                    .special_power_template
                    .as_deref()
                    .and_then(Self::catalog_special_power_template)
                else {
                    continue;
                };
                if self
                    .shortcut_find_most_ready_object(player_ref, power.as_ref())
                    .is_none()
                {
                    continue;
                }
                let required = power.get_required_science();
                let has_required = if let Some(port) = roster_port.as_ref() {
                    port.local_player_has_science(required).unwrap_or(false)
                } else {
                    player_ref
                        .map(|player| player.has_science(required))
                        .unwrap_or(false)
                };
                if required != SCIENCE_INVALID && !has_required {
                    continue;
                }
            } else if map_gui_command_to_command_type(&definition.command)
                == CommandType::MetaSelectMatchingUnits
            {
                if !self.shortcut_player_has_object_template(player_ref, &definition.object) {
                    continue;
                }
            }

            if current_button < self.special_power_shortcuts.len() {
                let cmd = self.command_from_catalog_slot(&common_bar, Some(slot_name));
                self.special_power_shortcuts[current_button].command_name =
                    definition.name.clone();
                self.special_power_shortcuts[current_button].is_hidden = false;
                self.special_power_shortcuts[current_button].availability =
                    CommandAvailability::Available;
                leftover_hide_window(
                    &self.leftover_shortcut_button_name(current_button),
                    false,
                    receiving_manager,
                );
                leftover_hide_window(
                    &self.leftover_shortcut_parent_name(current_button),
                    false,
                    receiving_manager,
                );
                leftover_enable_window(
                    &self.leftover_shortcut_button_name(current_button),
                    true,
                    receiving_manager,
                );
                leftover_enable_window(
                    &self.leftover_shortcut_parent_name(current_button),
                    true,
                    receiving_manager,
                );
                if !cmd.button_image.is_empty() {
                    leftover_set_enabled_image(
                        &self.leftover_shortcut_button_name(current_button),
                        &cmd.button_image,
                        receiving_manager,
                    );
                }
                // C++ ControlBar.cpp:2472-2476 also binds shortcut buttons.
                if !cmd.text_label.is_empty() {
                    if let Some(win) = leftover_find_window(
                        &self.leftover_shortcut_button_name(current_button),
                        receiving_manager,
                    ) {
                        let hot_key = receiving_manager.hot_keys.search_hot_key(&cmd.text_label);
                        if !hot_key.is_empty() {
                            receiving_manager.hot_keys.add_hot_key(win, &hot_key);
                        }
                    }
                }
                current_button += 1;
            }
        }

        for i in current_button..self.special_power_shortcuts.len() {
            self.special_power_shortcuts[i].is_hidden = true;
            self.special_power_shortcuts[i].command_name.clear();
            leftover_hide_window(
                &self.leftover_shortcut_button_name(i),
                true,
                receiving_manager,
            );
            leftover_hide_window(
                &self.leftover_shortcut_parent_name(i),
                true,
                receiving_manager,
            );
        }

        let parent_name = self.leftover_shortcut_bar_parent_name();
        // C++ populateSpecialPowerShortcut tail (ControlBar.cpp:3476-3480)
        // calls showSpecialPowerShortcut, whose dontAnimate gate
        // (ControlBar.cpp:3733-3735) keeps the whole GenPowersShortcutBar
        // column hidden until the player owns a shortcut special power or a
        // shortcut selection button — never with zero populated buttons.
        let has_selection = self.has_any_shortcut_selection();
        let has_power = self.shortcut_has_any_special_power(player_ref);
        if leftover_find_window(CONTROL_BAR_PARENT, receiving_manager).is_some()
            && !leftover_window_is_hidden(CONTROL_BAR_PARENT, receiving_manager)
            && leftover_window_is_hidden(&parent_name, receiving_manager)
            && (has_selection || has_power)
            && self.has_populated_shortcut()
        {
            leftover_hide_window(&parent_name, false, receiving_manager);
            self.animate_special_power_shortcut(true, receiving_manager);
        }
        self.update_special_power_shortcut_availability(receiving_manager);

        Ok(())
    }

    fn update_special_power_shortcut_availability(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        if self.native_hud { return; }
        if self.special_power_shortcut_count == 0 || self.special_power_shortcuts.is_empty() {
            return;
        }
        if let Some(snapshot) = self.receiving_shortcuts.clone() {
            if !snapshot.player_active {
                self.hide_special_power_shortcut(receiving_manager);
                return;
            }
            self.populate_receiving_shortcuts(&snapshot, receiving_manager);
            let has_selection = self.has_any_shortcut_selection();
            let parent_name = self.leftover_shortcut_bar_parent_name();
            let master_visible = leftover_find_window(CONTROL_BAR_PARENT, receiving_manager)
                .map(|window| !window.borrow().is_hidden())
                .unwrap_or(true);
            if (has_selection || snapshot.has_any_power)
                && self.has_populated_shortcut()
                && leftover_window_is_hidden(&parent_name, receiving_manager)
                && master_visible
            {
                leftover_hide_window(&parent_name, false, receiving_manager);
                self.animate_special_power_shortcut(true, receiving_manager);
            } else if !has_selection
                && !snapshot.has_any_power
                && self.shortcut_animation.is_finished()
                && !leftover_window_is_hidden(&parent_name, receiving_manager)
            {
                self.animate_special_power_shortcut(false, receiving_manager);
            }
            return;
        }

        let roster_port = self.control_bar_roster_port();
        let legacy_player_arc = if roster_port.is_none() {
            logic_player_list()
                .read()
                .ok()
                .and_then(|list| list.get_local_player().cloned())
        } else {
            None
        };
        let legacy_player = legacy_player_arc
            .as_ref()
            .and_then(|player_arc| player_arc.read().ok());
        let player_ref = legacy_player.as_deref();
        if roster_port.is_none() && player_ref.is_none() {
            return;
        }

        let has_select = self.has_any_shortcut_selection();
        let has_power = self.shortcut_has_any_special_power(player_ref);
        let parent_name = self.leftover_shortcut_bar_parent_name();
        let master_visible = leftover_find_window(CONTROL_BAR_PARENT, receiving_manager)
            .map(|w| !w.borrow().is_hidden())
            .unwrap_or(true);

        if (has_select || has_power)
            && self.has_populated_shortcut()
            && leftover_window_is_hidden(&parent_name, receiving_manager)
            && master_visible
        {
            leftover_hide_window(&parent_name, false, receiving_manager);
            self.animate_special_power_shortcut(true, receiving_manager);
        } else if !has_select
            && !has_power
            && self.shortcut_animation.is_finished()
            && !leftover_window_is_hidden(&parent_name, receiving_manager)
        {
            self.animate_special_power_shortcut(false, receiving_manager);
        }

        if leftover_window_is_hidden(&parent_name, receiving_manager) {
            return;
        }

        let player_active = if let Some(port) = roster_port.as_ref() {
            port.local_player_is_active().unwrap_or(false)
        } else {
            player_ref
                .map(|player| player.is_player_active())
                .unwrap_or(false)
        };
        if !player_active {
            self.hide_special_power_shortcut(receiving_manager);
            return;
        }

        let definitions = self.command_definitions.clone();
        for i in 0..self.special_power_shortcuts.len() {
            if self.special_power_shortcuts[i].is_hidden {
                continue;
            }
            let command_name = self.special_power_shortcuts[i].command_name.clone();
            if command_name.is_empty() {
                continue;
            }
            let Some(definition) = definitions
                .as_ref()
                .and_then(|definitions| definitions.find_command_button(&command_name))
            else {
                // Presentation-seeded ready shortcuts stay Available.
                self.special_power_shortcuts[i].availability = CommandAvailability::Available;
                continue;
            };

            let mut availability = CommandAvailability::Restricted;
            let mut inverse_clock_percent = None;
            let mut ready_count = 1;
            if let Some(power) = definition
                .special_power_template
                .as_deref()
                .and_then(Self::catalog_special_power_template)
            {
                ready_count = self
                    .shortcut_count_ready_special_powers(player_ref, power.as_ref())
                    .max(1);
                if let Some(obj_id) = self.shortcut_find_most_ready_object(player_ref, power.as_ref())
                {
                    let local_index = if let Some(port) = roster_port.as_ref() {
                        port.local_player_index()
                    } else {
                        player_ref.map(|player| player.get_player_index())
                    };
                    if let Some(local_index) = local_index {
                        let cmd = Self::command_from_definition(&definition);
                        availability = self
                            .get_command_availability(&cmd, obj_id, local_index as u32)
                            .unwrap_or(CommandAvailability::Restricted);
                        if availability == CommandAvailability::NotReady {
                            inverse_clock_percent = self.command_not_ready_clock(&cmd, obj_id);
                        }
                    }
                }
            } else if map_gui_command_to_command_type(&definition.command)
                == CommandType::MetaSelectMatchingUnits
            {
                if self.shortcut_player_has_object_template(player_ref, &definition.object) {
                    availability = CommandAvailability::Available;
                } else {
                    availability = CommandAvailability::Hidden;
                }
            }

            self.special_power_shortcuts[i].availability = availability;
            self.special_power_shortcuts[i].multiplier_count = ready_count;
            if availability == CommandAvailability::Hidden {
                self.special_power_shortcuts[i].is_hidden = true;
            }
            self.leftover_apply_shortcut_window(
                i,
                self.special_power_shortcuts[i].is_hidden,
                availability,
                ready_count,
                inverse_clock_percent,
                receiving_manager,
            );
        }
    }

    pub fn hide_special_power_shortcut(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        if self.native_hud { return; }
        leftover_hide_window(
            &self.leftover_shortcut_bar_parent_name(),
            true,
            receiving_manager,
        );
        for (i, shortcut) in self.special_power_shortcuts.iter_mut().enumerate() {
            shortcut.is_hidden = true;
            leftover_hide_window(
                &if self.special_power_shortcut_layout.is_empty() {
                    format!("ControlBar.wnd:ButtonCommand{}", i + 1)
                } else {
                    format!(
                        "{}:ButtonCommand{}",
                        self.special_power_shortcut_layout,
                        i + 1
                    )
                },
                true,
                receiving_manager,
            );
        }
    }

    pub fn show_special_power_shortcut(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.show_special_power_shortcut_with_upgrade_source(crate::gui::gui_callbacks::control_bar_popup_description::UpgradeTooltipSource::Standalone, receiving_manager,effects);
    }
    pub fn show_special_power_shortcut_with_upgrade_source(
        &mut self,
        upgrade_source: crate::gui::gui_callbacks::control_bar_popup_description::UpgradeTooltipSource<'_>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.show_special_power_shortcut_receiving(
            upgrade_source,
            self.control_bar_script_game_ending(),
            receiving_manager,
            effects,
        );
    }
    pub fn show_special_power_shortcut_receiving(
        &mut self,
        upgrade_source: crate::gui::gui_callbacks::control_bar_popup_description::UpgradeTooltipSource<'_>,
        game_ending: bool,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        if self.native_hud { return; }
        if game_ending {
            return;
        }
        if self.special_power_shortcut_count == 0 {
            self.init_special_power_shortcut_bar(receiving_manager, effects);
        }
        // C++ showSpecialPowerShortcut (ControlBar.cpp:3719-3738): the reveal
        // itself is gated — without an owned shortcut special power or a
        // populated shortcut selection button the GenPowersShortcutBar column
        // stays hidden (retail keeps the tray closed until a general's power
        // is purchased). The old port revealed the parent unconditionally.
        let has_power = if let Some(snapshot) = &self.receiving_shortcuts {
            snapshot.has_any_power
        } else if let Some(port) = self.control_bar_roster_port() {
            // C++ showSpecialPowerShortcut gates on the local Player's roster
            // scan; evaluate that scan in the owning world when one is bound.
            port.has_any_shortcut_special_power().unwrap_or(false)
        } else {
            // Ownerless compatibility harness fallback.
            logic_player_list()
                .read()
                .ok()
                .and_then(|list| list.get_local_player().cloned())
                .map(|player_arc| {
                    player_arc
                        .read()
                        .ok()
                        .map(|player| Self::leftover_has_any_shortcut_special_power(&player))
                        .unwrap_or(false)
                })
                .unwrap_or(false)
        };
        if !self.has_populated_shortcut() || (!self.has_any_shortcut_selection() && !has_power) {
            return;
        }
        leftover_hide_window(
            &self.leftover_shortcut_bar_parent_name(),
            false,
            receiving_manager,
        );
        for shortcut in &mut self.special_power_shortcuts {
            if !shortcut.command_name.is_empty() {
                shortcut.is_hidden = false;
            }
        }
        let _ = self
            .populate_special_power_shortcut_with_upgrade_source(upgrade_source, receiving_manager);
    }

    fn has_populated_shortcut(&self) -> bool {
        self.special_power_shortcuts
            .iter()
            .take(self.special_power_shortcut_count)
            .any(|shortcut| !shortcut.command_name.is_empty())
    }

    // ControlBar.cpp:3692-3716 registers a separate animator for the shortcut
    // parent. SlideRight advances once per ControlBar update, not per draw.
    pub fn animate_special_power_shortcut(&mut self, enabled: bool, manager: &mut WindowManager) {
        if self.special_power_shortcut_count == 0 {
            return;
        }
        let Some(parent) = manager.find_window_by_name(&self.leftover_shortcut_bar_parent_name()) else {
            return;
        };
        // A receiving snapshot can clear the rows before the exit transition.
        // In that case the registered parent still needs to slide out.
        if enabled {
            if !self.has_populated_shortcut() {
                return;
            }
            let (width, height) = manager.screen_size();
            self.shortcut_animation.reset();
            self.shortcut_animation.set_screen_size(width, height);
            self.shortcut_animation.register_window(
                parent, crate::gui::AnimationType::SlideRight, true, 500, 0,
            );
        } else if !self.shortcut_animation.is_reversed()
            && (self.has_populated_shortcut() || !self.shortcut_animation.is_empty())
        {
            self.shortcut_animation.reverse_animate_window();
        }
    }

    fn update_shortcut_animation(&mut self, manager: &mut WindowManager) {
        self.shortcut_animation.update();
        // ControlBar.cpp:1384-1391 hides the entire tray only after reversal.
        if self.shortcut_animation.is_finished() && self.shortcut_animation.is_reversed() {
            leftover_hide_window(&self.leftover_shortcut_bar_parent_name(), true, manager);
            // Restore the authored position while hidden for immediate shows.
            self.shortcut_animation.reset();
        }
    }

    pub fn get_observer_look_at_player_index(&self) -> Option<i32> {
        if !self.observer_mode {
            return None;
        }
        // A bar-owned target is authoritative for bound native bars. The
        // legacy ingress remains only for ownerless standalone compatibility.
        if let Some(index) = self.context.observer_look_at_player {
            return Some(index);
        }
        super::control_bar_observer::observer_look_at_player_index(None)
    }

    /// C++ `ControlBar::hasAnyShortcutSelection` (ControlBar.cpp:3485-3508):
    /// TRUE only when a VISIBLE populated shortcut button carries
    /// GUI_COMMAND_SELECT_ALL_UNITS_OF_TYPE. Merely-visible special-power
    /// shortcut buttons do not count — those gate on
    /// `Player::hasAnyShortcutSpecialPower` instead.
    pub fn has_any_shortcut_selection(&self) -> bool {
        if let Some(snapshot) = &self.receiving_shortcuts {
            return snapshot.entries.iter().enumerate().any(|(index, entry)| {
                entry.selects_objects
                    && self
                        .special_power_shortcuts
                        .get(index)
                        .is_some_and(|shortcut| !shortcut.is_hidden)
            });
        }
        self.special_power_shortcuts
            .iter()
            .filter(|s| !s.is_hidden && !s.command_name.is_empty())
            .any(|s| {
                self.leftover_command_button_by_name(&s.command_name)
                    .map(|button| button.command_type == CommandType::MetaSelectMatchingUnits)
                    .unwrap_or(false)
            })
    }

    pub fn get_arrow_image(&self) -> Option<crate::gui::game_window::Image> {
        self.gen_arrow.clone()
    }

    pub fn set_arrow_image(&mut self, image: Option<crate::gui::game_window::Image>) {
        self.gen_arrow = image;
    }

    /// Feed radar and queued upgrades from PresentationFrame.
    ///
    /// Special-power shortcut buttons are not seeded here: C++
    /// `ControlBar::populateSpecialPowerShortcut` (ControlBar.cpp:3256) builds them only from the
    /// local PlayerTemplate's SpecialPowerShortcutCommandSet
    /// (see `apply_receiving_shortcuts`).
    pub fn sync_radar_and_queues_from_presentation(
        &mut self,
        radar_count: i32,
        radar_disabled: bool,
        queued_upgrades: &[String],
    ) {
        self.presentation_radar_count = radar_count;
        self.presentation_radar_disabled = radar_disabled;
        let mut queued = queued_upgrades.to_vec();
        queued.sort();
        queued.dedup();
        self.presentation_queued_upgrades = queued;
        self.mark_ui_dirty();
    }

    pub fn presentation_radar_count(&self) -> i32 {
        self.presentation_radar_count
    }

    pub fn presentation_radar_disabled(&self) -> bool {
        self.presentation_radar_disabled
    }

    pub fn presentation_queued_upgrades(&self) -> &[String] {
        &self.presentation_queued_upgrades
    }

    pub fn get_special_power_shortcuts(&self) -> &[SpecialPowerShortcutState] {
        &self.special_power_shortcuts
    }

    // ---------------------------------------------------------------------------
    // Command bar border colors
    // C++ ControlBar.cpp:2361-2397, 2887-2893
    // ---------------------------------------------------------------------------

    pub fn set_command_bar_border_colors(
        &mut self,
        build: Option<u32>,
        action: Option<u32>,
        upgrade: Option<u32>,
        system: Option<u32>,
    ) {
        self.border_colors.build = build;
        self.border_colors.action = action;
        self.border_colors.upgrade = upgrade;
        self.border_colors.system = system;
    }

    pub fn get_border_color_for_type(
        &self,
        border_type: CommandButtonMappedBorderType,
    ) -> Option<u32> {
        match border_type {
            CommandButtonMappedBorderType::Build => self.border_colors.build,
            CommandButtonMappedBorderType::Upgrade => self.border_colors.upgrade,
            CommandButtonMappedBorderType::Action => self.border_colors.action,
            CommandButtonMappedBorderType::System => self.border_colors.system,
            CommandButtonMappedBorderType::None => None,
        }
    }

    // ---------------------------------------------------------------------------
    // Build queue display helpers
    // C++ ControlBar.cpp:2832-2870
    // ---------------------------------------------------------------------------

    pub fn get_displayed_construct_percent(&self) -> f32 {
        self.displayed_construct_percent
    }

    pub fn get_displayed_ocl_timer_seconds(&self) -> u32 {
        self.displayed_ocl_timer_seconds
    }

    pub fn get_displayed_queue_count(&self) -> usize {
        self.displayed_queue_count
    }

    // ---------------------------------------------------------------------------
    // Communicator hide
    // C++ ControlBar.cpp:2897-2902
    // ---------------------------------------------------------------------------

    pub fn hide_communicator(
        &mut self,
        hide: bool,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        if let Some(window) =
            receiving_manager.find_window_by_name("ControlBar.wnd:PopupCommunicator")
        {
            let _ = receiving_manager.hide_window(&window, hide);
        }
    }

    // ---------------------------------------------------------------------------
    // Selection update (external entry point)
    // ---------------------------------------------------------------------------

    pub fn update_for_selection(
        &mut self,
        selected_objects: Vec<u32>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        {
            let mut context = &mut self.context;
            context.selected_objects = selected_objects;
        }
        self.mark_ui_dirty();
        self.update(Duration::from_millis(33), receiving_manager, effects)?;
        self.apply_pending_control_bar_stage(receiving_manager, effects);
        Ok(())
    }

    /// Install the receiving frame's selection before the next ControlBar update.
    pub fn admit_presentation_selection(&mut self, local_player_id: u32, selected_objects: Vec<u32>) {
        self.context.player_id = local_player_id;
        self.context.selected_objects = selected_objects;
        self.mark_ui_dirty();
    }

    pub fn set_observer_mode(&mut self, observer: bool) {
        self.observer_mode = observer;
        self.mark_ui_dirty();
    }

    fn refresh_button_states(&mut self, context: &ControlBarContext, player_id: u32) {
        let mut refreshed = HashMap::new();
        for button in &context.available_commands {
            let mut state = self
                .button_states
                .get(&button.command_name)
                .cloned()
                .unwrap_or_default();
            state.visible = true;
            refreshed.insert(button.command_name.clone(), state);
        }

        let crate_has = |science: ScienceType| -> bool {
            if let Some(ids) = &self.presentation_science_ids {
                return ids.contains(&science);
            }
            if let Some(port) = self.control_bar_roster_port() {
                // Keep the legacy get_player(player_id).or_else(local_player)
                // precedence, but evaluate both branches in the owning world.
                return port
                    .player_or_local_has_science(player_id as PlayerIndex, science)
                    .unwrap_or(false);
            }
            // Ownerless compatibility harness fallback.
            logic_player_list()
                .read()
                .ok()
                .and_then(|list| {
                    list.get_player(player_id as PlayerIndex)
                        .cloned()
                        .or_else(|| list.get_local_player().cloned())
                })
                .and_then(|arc| arc.read().ok().map(|p| p.has_science(science)))
                .unwrap_or(false)
        };

        for (name, state) in refreshed.iter_mut() {
            if let Some(button) = context
                .available_commands
                .iter()
                .find(|b| &b.command_name == name)
            {
                if let Some(&first_id) = context.selected_objects.first() {
                    match self.get_command_availability(button, first_id, player_id) {
                        Ok(availability) => {
                            state.availability = availability;
                            state.enabled = matches!(
                                availability,
                                CommandAvailability::Available | CommandAvailability::Active
                            );
                            state.check_like_active = availability == CommandAvailability::Active;
                        }
                        Err(_) => {
                            state.enabled = false;
                            state.availability = CommandAvailability::Restricted;
                        }
                    }
                }
                if matches!(button.command_type, CommandType::QueueUpgrade)
                    && !command_button_science_vec_owned(
                        &crate_has,
                        &self.science_state.unlocked_sciences,
                        &button.sciences_ids,
                        &button.sciences,
                    )
                {
                    state.enabled = false;
                    state.availability = CommandAvailability::Restricted;
                }
            }
        }

        self.button_states = refreshed;
    }

    pub fn get_context(&self) -> &ControlBarContext {
        &self.context
    }

    pub fn get_build_queue_data(&self) -> &[BuildQueueEntry] {
        &self.build_queue_data
    }

    pub fn get_button_state(&self, command_name: &str) -> Option<&ButtonState> {
        self.button_states.get(command_name)
    }

    pub fn command_availability(&self, command_name: &str) -> Option<CommandAvailability> {
        self.button_states
            .get(command_name)
            .map(|state| state.availability)
    }

    pub fn is_ui_dirty(&self) -> bool {
        self.ui_dirty
    }

    pub fn get_current_state(&self) -> ControlBarState {
        self.context.current_state
    }
}

#[cfg(test)]
mod science_vec_gate_tests {
    use super::*;

    #[test]
    fn purchase_science_art_tracks_late_layout_and_faction_changes() {
        use crate::display::image::{ICoord2D, Image, get_mapped_image_collection};

        crate::test_support::ensure_ambient_host();
        let schemes = game_engine::common::ini::get_control_bar_scheme_manager().unwrap();
        let original = schemes.read().clone();
        for (side, name) in [("TestGLA", "TestGLAPowers"), ("TestUSA", "TestUSAPowers")] {
            let mut image = Image::with_name(name);
            image.set_image_size(ICoord2D::new(392, 430));
            get_mapped_image_collection().write().add_image(image);
            schemes.write().new_control_bar_scheme(format!("{side}8x6"))
                .power_purchase_image = name.into();
        }
        let mut bar = ControlBar::new();
        let mut manager = WindowManager::new();
        manager.set_screen_size(1344, 756);
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            bar.apply_control_bar_scheme_for_side("TestGLA", &mut manager, effects);
            bar.ensure_generals_exp_layout(&mut manager, effects);
            let parent = manager.find_window_by_name(GEN_EXP_PARENT).unwrap();
            let check = |name: &str, size| {
                let window = parent.borrow();
                assert!(window.is_hidden());
                assert!(window.get_status().contains(crate::gui::game_window::WindowStatus::IMAGE));
                let art = window.instance_data().enabled_draw_data[0].image.as_ref().unwrap();
                assert_eq!(art.name, name);
                assert_eq!(window.get_size(), size);
            };
            check("TestGLAPowers", (658, 541));
            let origin = parent.borrow().get_position();
            manager.set_screen_size(1024, 720);
            bar.apply_control_bar_scheme_for_side("TestUSA", &mut manager, effects);
            check("TestUSAPowers", (501, 516));
            assert_eq!(parent.borrow().get_position(), origin);
            apply_purchase_science_art("AbsentPowers", (1., 1.), &mut manager, effects);
            assert!(parent.borrow().instance_data().enabled_draw_data[0].image.is_none());
            assert_eq!(parent.borrow().get_size(), (501, 516));
        });
        *schemes.write() = original;
        for name in ["TestGLAPowers", "TestUSAPowers"] {
            get_mapped_image_collection().write().remove_image(name);
        }
    }

    #[test]
    fn purchase_science_rank_batch_keeps_first_case_insensitive_tree_match() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                let parent = manager.create_window(None, 0, 0, 100, 100, effects).unwrap();
                let canonical = "GeneralsExpPoints.wnd:ButtonRank3Number10";
                let mut make = |name: &str| {
                    let window = manager
                        .create_window(Some(&parent), 0, 0, 10, 10, effects)
                        .unwrap();
                    window.borrow_mut().set_name(name);
                    manager.hide_window(&window, false).unwrap();
                    window
                };
                let first_candidate = make(canonical);
                let second_candidate = make("generalsexppoints.wnd:buttonrank3number10");
                let distinct = make("GeneralsExpPoints.wnd:ButtonRank1Number0");
                let padded = make("GeneralsExpPoints.wnd:ButtonRank1Number00");
                let expected = manager.find_window_by_name(canonical).unwrap();
                let other = if std::rc::Rc::ptr_eq(&expected, &first_candidate) {
                    second_candidate
                } else {
                    first_candidate
                };

                let windows = purchase_science_windows(manager);
                ControlBar::new().leftover_apply_purchase_science_windows(manager);
                assert!(std::rc::Rc::ptr_eq(windows[1][10].as_ref().unwrap(), &expected));
                assert!(std::rc::Rc::ptr_eq(windows[0][0].as_ref().unwrap(), &distinct));
                assert!(expected.borrow().is_hidden());
                assert!(distinct.borrow().is_hidden());
                assert!(!other.borrow().is_hidden());
                assert!(!padded.borrow().is_hidden());
                assert!(windows[2].iter().all(Option::is_none));
            });
        });
    }

    #[test]
    fn science_vec_restricted_until_host_or_crate_owns() {
        crate::test_support::ensure_ambient_host();
        // C++ ControlBarCommand.cpp:1219-1261
        let required_ids = [42];
        let required_names = vec!["SCIENCE_StealthFighter".to_string()];
        assert!(!command_button_science_vec_owned(
            |_| false,
            &[],
            &required_ids,
            &required_names
        ));
        assert!(command_button_science_vec_owned(
            |st| st == 42,
            &[],
            &required_ids,
            &required_names
        ));
        assert!(command_button_science_vec_owned(
            |_| false,
            &["SCIENCE_StealthFighter".to_string()],
            &required_ids,
            &required_names
        ));
    }

    #[test]
    fn promotion_refresh_preserves_capture_until_the_cameo_disappears() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowManager::new();
        let mut bar = ControlBar::new();
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            let button = manager.create_window(None, 0, 0, 32, 32, effects).unwrap();
            button.borrow_mut().set_name("GeneralsExpPoints.wnd:ButtonRank1Number0");
            bar.science_state.rank1_buttons = vec![ScienceButtonState {
                command_name: "Command_Promotion".into(),
                science_type: SCIENCE_INVALID,
                is_hidden: false,
                is_enabled: true,
                is_purchased: false,
            }];
            bar.leftover_apply_purchase_science_windows(&mut manager);
            manager.capture_mouse(&button).unwrap();
            bar.leftover_apply_purchase_science_windows(&mut manager);
            assert!(Rc::ptr_eq(&manager.get_capture().unwrap(), &button));
            bar.science_state.rank1_buttons.clear();
            bar.leftover_apply_purchase_science_windows(&mut manager);
            assert!(manager.get_capture().is_none());
            assert!(button.borrow().is_hidden());
        });
    }

    #[test]
    fn promotion_fade_finishes_even_when_every_frame_refreshes_the_context() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut bar = ControlBar::new();
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                manager.init_with_transition_ini_for_test(
                    "WindowTransition GenExpFade\nWindow\nWinName = GeneralsExpPoints.wnd:GenExpParent\nStyle = WINFADE\nFrameDelay = 0\nEND\nFireOnce = Yes\nEND",
                );
                bar.toggle_purchase_science_receiving(false, manager, effects);
                for frame in 1..=9 {
                    bar.mark_ui_dirty();
                    bar.evaluate_context_ui(manager, effects).unwrap();
                    manager.update(effects);
                    assert_eq!(leftover_window_is_hidden(GEN_EXP_PARENT, manager), frame < 9);
                }
                bar.toggle_purchase_science_receiving(false, manager, effects);
                assert!(leftover_window_is_hidden(GEN_EXP_PARENT, manager));
                assert!(!bar.science_state.is_visible);

                bar.toggle_purchase_science_receiving(false, manager, effects);
                manager.update(effects);
                bar.toggle_purchase_science_receiving(false, manager, effects);
                for _ in 0..10 {
                    manager.update(effects);
                }
                assert!(leftover_window_is_hidden(GEN_EXP_PARENT, manager));
                assert!(!bar.science_state.is_visible);
            });
        });
    }

    #[test]
    fn native_promotions_use_receiving_rank_state_without_constructing_a_layout() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut bar = ControlBar::new();
        bar.set_native_hud(true);
        bar.apply_receiving_purchase_sciences([vec![ScienceButtonState {
            command_name: "First".into(),
            science_type: SCIENCE_INVALID,
            is_hidden: false,
            is_enabled: true,
            is_purchased: false,
        }], vec![], vec![]]);
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                bar.sync_rank_progress_from_presentation(52, 10, 3, 2, manager);
                bar.toggle_purchase_science_receiving(false, manager, effects);
                assert!(bar.get_science_state().is_visible);
                assert_eq!(bar.get_science_state().rank1_buttons[0].command_name, "First");
                assert_eq!(bar.get_science_state().available_points, 2);
                assert!(leftover_find_window(GEN_EXP_PARENT, manager).is_none());
                assert!(bar.last_science_transition_group.is_none());
                bar.toggle_purchase_science_receiving(false, manager, effects);
                assert!(!bar.get_science_state().is_visible);
                bar.set_native_hud(false);
                bar.show_purchase_science_receiving(false, manager, effects);
                assert!(leftover_find_window(GEN_EXP_PARENT, manager).is_some());
            });
        });
    }

    #[test]
    fn show_purchase_science_unhides_gen_exp_parent_and_sets_fade() {
        crate::test_support::ensure_ambient_host();
        // C++ ControlBar.cpp:2918-2933 showPurchaseScience — winHide(FALSE)
        // on GeneralsExpPoints.wnd:GenExpParent + setGroup("GenExpFade").
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut bar = ControlBar::new();
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|receiving_manager| {
                bar.show_purchase_science(receiving_manager, effects);
                assert!(
                    leftover_find_window(GEN_EXP_PARENT, receiving_manager).is_some(),
                    "showPurchaseScience must bind GeneralsExpPoints.wnd:GenExpParent"
                );
                assert!(
                    !leftover_window_is_hidden(GEN_EXP_PARENT, receiving_manager),
                    "showPurchaseScience must winHide(FALSE) GenExpParent"
                );
            });
        });
        assert!(bar.science_state.is_visible);
        assert_eq!(bar.last_science_transition_group.take(), Some("GenExpFade"));

        owner.with_manager(|receiving_manager| {
            bar.hide_purchase_science(receiving_manager);
            assert!(
                leftover_window_is_hidden(GEN_EXP_PARENT, receiving_manager),
                "hidePurchaseScience must winHide(TRUE) GenExpParent"
            );
        });
        assert!(!bar.science_state.is_visible);
    }

    #[test]
    fn promotion_star_acknowledges_unspent_points_until_another_notification() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut bar = ControlBar::new();
        let world = gamelogic::system::engine_stores::new_world_services();
        bar.bind_logic_world(Some(&world));
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                let button = manager.create_window(None, 0, 0, 64, 24, effects).unwrap();
                button.borrow_mut().set_name(BUTTON_GENERAL);
                let image = |name: &str| crate::gui::game_window::Image {
                    name: name.into(),
                    width: 64,
                    height: 24,
                };
                bar.general_button_images = Some([image("Normal"), image("Highlight")]);
                let displayed = || {
                    button
                        .borrow()
                        .get_enabled_draw_data(0)
                        .unwrap()
                        .image
                        .unwrap()
                        .name
                };

                bar.update_star_image(manager);
                bar.sync_rank_progress_from_presentation(25, 100, 1, 1, manager);
                bar.current_frame = LOGICFRAMES_PER_SECOND / 2;
                bar.update_star_image(manager);
                assert_eq!(displayed(), "Normal");
                bar.current_frame += 1;
                bar.update_star_image(manager);
                assert_eq!(displayed(), "Highlight");

                bar.show_purchase_science_receiving(false, manager, effects);
                for _ in 0..2 {
                    bar.sync_rank_progress_from_presentation(25, 100, 1, 1, manager);
                    bar.update_star_image(manager);
                    assert_eq!(displayed(), "Normal");
                    bar.hide_purchase_science(manager);
                }

                bar.on_receiving_player_rank_or_points_changed(manager, effects.ui_mut(), 2);
                bar.update_star_image(manager);
                assert_eq!(displayed(), "Highlight");
                bar.on_receiving_player_rank_or_points_changed(manager, effects.ui_mut(), 1);
                bar.update_star_image(manager);
                assert_eq!(displayed(), "Normal");
                bar.sync_rank_progress_from_presentation(25, 100, 1, 1, manager);
                bar.update_star_image(manager);
                assert_eq!(displayed(), "Normal");
            });
        });
    }

    #[test]
    fn progress_bar_experience_uses_live_host_skill() {
        crate::test_support::ensure_ambient_host();
        // C++ ControlBar::updateContextPurchaseScience from live local skill.
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut bar = ControlBar::new();
        owner.with_manager(|receiving_manager| {
            bar.sync_rank_progress_from_presentation(50, 1150, 2, 3, receiving_manager);
        });
        assert_eq!(bar.science_state.live_rank_progress_percent, Some(50));
        assert!((bar.science_state.experience_progress - 0.5).abs() < 0.001);
        assert_eq!(bar.science_state.available_points, 3);
        assert_eq!(bar.science_state.rank_level, 2);
        assert_eq!(bar.science_state.live_skill_points, Some(1150));
    }

    #[test]
    fn generals_button_and_alt_g_toggle_purchase_science_window() {
        crate::test_support::ensure_ambient_host();
        // C++ ControlBarCallback.cpp:396-399 ButtonGeneral → togglePurchaseScience.
        // Host Alt+G routes through TheControlBar::toggle_purchase_science.
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut bar = ControlBar::new();
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|receiving_manager| {
                bar.on_generals_button(receiving_manager, effects);
                assert!(!leftover_window_is_hidden(GEN_EXP_PARENT, receiving_manager));
                bar.on_generals_button(receiving_manager, effects);
                assert!(leftover_window_is_hidden(GEN_EXP_PARENT, receiving_manager));
            });
        });
    }

    #[test]
    fn leftover_authored_rect_table_covers_cpp_bound_windows() {
        crate::test_support::ensure_ambient_host();
        // Retail ControlBar.wnd 800x600 rects for the ControlBar.cpp:1054-1225
        // bind names; bottom-right exclusive per WindowManager parse.
        assert_eq!(
            leftover_authored_rect("ControlBar.wnd:MoneyDisplay"),
            Some((360, 437, 439, 456))
        );
        assert_eq!(
            leftover_authored_rect("ControlBar.wnd:ButtonCommand14"),
            Some((553, 545, 603, 589))
        );
        // GeneralsExpPoints windows keep the hidden stub fallback.
        assert_eq!(
            leftover_authored_rect("GeneralsExpPoints.wnd:GenExpParent"),
            None
        );
    }

    #[test]
    fn leftover_ensure_named_window_places_authored_windows_visible() {
        crate::test_support::ensure_ambient_host();
        // Table hit: authored geometry + SHOWN (audit-1 quick win 3) instead
        // of the blind (0,0,200,200) hidden stub.
        let mut wm = crate::gui::window_manager::WindowManager::new();
        let name = "ControlBar.wnd:UnitUpgrade3";
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            leftover_ensure_named_window(name, &mut wm, effects);
        });
        let win = leftover_find_window(name, &mut wm).expect("UnitUpgrade3 authored fallback");
        let (shown, pos, size) = {
            let w = win.borrow();
            (!w.is_hidden(), w.get_position(), w.get_size())
        };
        assert!(shown, "authored fallback must be SHOWN");
        assert!(size.0 > 0 && size.1 > 0, "authored fallback must be sized");
        assert!(
            pos.0 >= 0 && pos.1 >= 0 && pos.0 < 2000 && pos.1 < 2000,
            "authored fallback must be positioned, got {pos:?}"
        );

        // Table miss keeps the fail-closed hidden stub.
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            leftover_ensure_named_window("ControlBar.wnd:LeftoverStubProbe", &mut wm, effects);
        });
        let stub = leftover_find_window("ControlBar.wnd:LeftoverStubProbe", &mut wm).expect("stub fallback");
        let stub = stub.borrow();
        assert!(stub.is_hidden(), "non-table names keep the hidden stub");
        assert_eq!(stub.get_size(), (200, 200));
    }
}

#[cfg(test)]
mod receiving_script_ending_tests {
    use super::*;
    #[test]
    fn receiving_science_toggle_preserves_hide_and_rejects_only_ending_show() {
        crate::test_support::ensure_ambient_host();
        let mut wm = crate::gui::window_manager::WindowManager::new();
        let mut owner = ControlBar::new();
        let mut peer = ControlBar::new();
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.toggle_purchase_science_receiving(true, &mut wm, effects);
        });
        assert!(!owner.get_science_state().is_visible);
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            peer.toggle_purchase_science_receiving(false, &mut wm, effects);
        });
        assert!(peer.get_science_state().is_visible);
        // Source toggle still hides a visible screen during end-game: only
        // showPurchaseScience has the isGameEnding guard.
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            peer.toggle_purchase_science_receiving(true, &mut wm, effects);
        });
        assert!(!peer.get_science_state().is_visible);
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.toggle_purchase_science_receiving(false, &mut wm, effects);
        });
        assert!(owner.get_science_state().is_visible);
        assert!(!peer.get_science_state().is_visible);
        owner.hide_purchase_science(&mut wm);
    }
}
