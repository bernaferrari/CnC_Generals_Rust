//! Control bar stage transitions, faction scheme art binding, and rank/point notifications.

use super::*;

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

impl ControlBar {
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
    pub(super) fn apply_control_bar_scheme_for_side(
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
            super::super::control_bar_observer::init_observer_controls(receiving_manager);
            super::super::control_bar_observer::ensure_gen_arrow_from_mapped_images(&mut self.gen_arrow, receiving_manager);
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

    pub(super) fn apply_scheme_context(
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
            super::super::control_bar_observer::init_observer_controls(receiving_manager);
            super::super::control_bar_observer::ensure_gen_arrow_from_mapped_images(&mut self.gen_arrow, receiving_manager);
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
    pub(super) fn apply_player_scheme_controls(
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
}
