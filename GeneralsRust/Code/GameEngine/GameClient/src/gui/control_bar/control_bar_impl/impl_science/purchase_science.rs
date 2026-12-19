//! Generals' promotion (purchase science) layout, population, and presentation sync.

use super::*;

// ControlBarScheme.cpp:653-661. The WND defaults to the China background.
// Scale the mapped region, not the backing texture or the authored window.
pub(super) fn apply_purchase_science_art(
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
pub(super) fn purchase_science_windows(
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
            super::super::HostControlBarInputProvenance::InjectedOrUnknown,
        )
    }

    pub(super) fn ensure_generals_exp_layout(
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
    pub(super) fn leftover_lookup_command_button(&self, command_name: &str) -> Option<CommandButton> {
        self.leftover_command_button_by_name(command_name)
    }

    pub(super) fn leftover_apply_purchase_science_windows(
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

    pub(super) fn populate_purchase_science(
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
            super::super::control_bar_multi_select::find_catalog_command_set(self, name)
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

    pub(super) fn update_context_purchase_science(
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

}
