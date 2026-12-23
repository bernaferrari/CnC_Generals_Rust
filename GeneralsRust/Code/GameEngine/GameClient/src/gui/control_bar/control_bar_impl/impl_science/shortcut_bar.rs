//! Special power shortcut bar layout, availability, animation, and observer/arrow state.

use super::*;

impl ControlBar {
    // ---------------------------------------------------------------------------
    // Special power shortcut bar
    // C++ ControlBar.cpp:3198-3747
    // ---------------------------------------------------------------------------

    pub(super) fn leftover_shortcut_button_name(&self, index: usize) -> String {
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

    pub(super) fn leftover_shortcut_parent_name(&self, index: usize) -> String {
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

    pub(super) fn leftover_shortcut_bar_parent_name(&self) -> String {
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
        // Replaying a completed tick must not invalidate every command
        // or restart the tray while the camera is rendering between ticks.
        if self.receiving_shortcuts.as_ref() == Some(&snapshot) {
            return;
        }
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

    pub(super) fn populate_receiving_shortcuts(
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
            generals_sim::special_power_template::SpecialPowerTemplate,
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
        power: &generals_sim::special_power_template::SpecialPowerTemplate,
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
        power: &generals_sim::special_power_template::SpecialPowerTemplate,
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
    pub(super) fn catalog_special_power_template(
        name: &str,
    ) -> Option<Arc<generals_sim::special_power_template::SpecialPowerTemplate>> {
        if name.is_empty() {
            return None;
        }
        Some(gamelogic::object::special_power_template::find_or_create_special_power_template(
            &game_engine::common::ascii_string::AsciiString::from(name),
        ))
    }

    pub(super) fn populate_special_power_shortcut_with_upgrade_source(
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
            super::super::control_bar_multi_select::find_catalog_command_set(self, &set_name)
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

    pub(super) fn update_special_power_shortcut_availability(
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
        self.shortcut_animation.reset();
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
            if !self.has_populated_shortcut()
                || (!self.shortcut_animation.is_empty() && !self.shortcut_animation.is_reversed())
            {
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

    pub(super) fn update_shortcut_animation(&mut self, manager: &mut WindowManager) {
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
        super::super::control_bar_observer::observer_look_at_player_index(None)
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
}
