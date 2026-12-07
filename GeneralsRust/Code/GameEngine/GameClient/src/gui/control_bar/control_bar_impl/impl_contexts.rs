// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

impl ControlBar {
    // ---------------------------------------------------------------------------
    // Context update helpers
    // ---------------------------------------------------------------------------

    fn update_context_multi_select(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let (player_id, selected, buttons) = {
            let context = &self.context;
            (
                context.player_id,
                context.selected_objects.clone(),
                context.available_commands.clone(),
            )
        };
        if selected.len() < 2 {
            return Ok(());
        }

        // `process_command` rejects a missing state. C++ binds every visible
        // m_commandWindows slot before its first multi-select update, so seed
        // those entries even when no single-unit context preceded this group.
        for button in &buttons {
            if button.button_hidden || button.command_name.is_empty() {
                continue;
            }
            let state = self
                .button_states
                .entry(button.command_name.clone())
                .or_default();
            state.visible = true;
            state.enabled = false;
            state.availability = CommandAvailability::Restricted;
            state.check_like_active = false;
        }

        let mut objects_that_can: Vec<u32> = vec![0; buttons.len()];
        for obj_id in &selected {
            let saved = if self.presentation_selected_context.is_some() {
                let Some(facts) = self.presentation_selected_objects.get(obj_id).cloned() else {
                    continue;
                };
                if facts.ignored_in_gui {
                    continue;
                }
                let old_context = self.presentation_selected_context.replace(facts.context);
                let old_availability =
                    std::mem::replace(&mut self.presentation_availability, facts.availability);
                let old_ready = std::mem::replace(
                    &mut self.portrait_state.special_power_ready,
                    facts.special_power_ready,
                );
                Some((old_context, old_availability, old_ready))
            } else {
                if let Some(obj_arc) = OBJECT_REGISTRY.get_object(*obj_id) {
                    if let Ok(obj) = obj_arc.read() {
                        if obj.is_kind_of(KindOf::IgnoredInGui) {
                            continue;
                        }
                    }
                }
                None
            };
            let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                for (i, button) in buttons.iter().enumerate() {
                    if button.button_hidden || button.command_name.is_empty() {
                        continue;
                    }
                    if !self.button_states[&button.command_name].visible {
                        continue;
                    }
                    let window_name = format!("ControlBar.wnd:ButtonCommand{:02}", i + 1);
                    let availability = self.get_command_availability(button, *obj_id, player_id)?;
                    if self.record_multi_select_button_availability(button, availability) {
                        objects_that_can[i] += 1;
                    }
                    if availability == CommandAvailability::Hidden {
                        (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
                            if let Some(win) = receiving_manager.find_window_by_name(&window_name) {
                                let _ = win.borrow_mut().hide(true, receiving_manager);
                            }
                        })(receiving_manager);
                    }
                }
                Ok(())
            })();
            if let Some((context, availability, ready)) = saved {
                self.presentation_selected_context = context;
                self.presentation_availability = availability;
                self.portrait_state.special_power_ready = ready;
            }
            result?;
        }

        for (i, button) in buttons.iter().enumerate() {
            if button.button_hidden || button.command_name.is_empty() {
                continue;
            }
            self.finish_multi_select_button_state(button, objects_that_can[i]);
        }
        // C++'s final pass sets winEnable from the any-capable counts. Do not
        // re-show a window hidden by this or another context.
        (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
            for (i, button) in buttons.iter().enumerate() {
                if button.button_hidden || button.command_name.is_empty() {
                    continue;
                }
                let name = format!("ControlBar.wnd:ButtonCommand{:02}", i + 1);
                let Some(win) = receiving_manager.find_window_by_name(&name) else {
                    continue;
                };
                if win.borrow().is_hidden() {
                    continue;
                }
                if let Some(state) = self.button_states.get(&button.command_name) {
                    let mut window = win.borrow_mut();
                    let _ = window.enable(state.enabled);
                    // C++ ControlBarMultiSelect.cpp:366-369: check-like buttons
                    // get GadgetCheckLikeButtonSetVisualCheck(win, availability
                    // == COMMAND_ACTIVE) — the pushed cameo while active.
                    if (button.options & CommandOption::CheckLike as u32) != 0 {
                        window.set_check_like_visual_check(state.check_like_active);
                    }
                }
            }
        })(receiving_manager);
        Ok(())
    }

    fn record_multi_select_button_availability(
        &mut self,
        button: &CommandButton,
        availability: CommandAvailability,
    ) -> bool {
        let state = self
            .button_states
            .entry(button.command_name.clone())
            .or_default();
        state.availability = availability;
        state.enabled = matches!(
            availability,
            CommandAvailability::Available | CommandAvailability::Active
        );
        if availability == CommandAvailability::Hidden {
            state.visible = false;
        }
        if (button.options & CommandOption::CheckLike as u32) != 0 {
            state.check_like_active = availability == CommandAvailability::Active;
        }
        state.enabled
    }

    fn finish_multi_select_button_state(&mut self, button: &CommandButton, can_count: u32) {
        let state = self
            .button_states
            .entry(button.command_name.clone())
            .or_default();
        state.enabled = state.visible && can_count > 0;
        if state.enabled && state.availability != CommandAvailability::Active {
            state.availability = CommandAvailability::Available;
        }
    }

    /// C++ ControlBar.cpp:1410-1433: refresh observer info window every half-second.
    /// C++ ControlBarObserver.cpp:271 populateObserverInfoWindow: units, buildings, kills, losses.
    fn update_context_observer(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.update_context_observer_preserving_target(None, receiving_manager)
    }
    fn update_context_observer_preserving_target(
        &mut self,
        native_roster: Option<&super::control_bar_observer::NativeObserverRoster>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let (exact_bound, exact_roster) = if native_roster.is_some() {
            (false, None)
        } else {
            self.exact_control_bar_observer_roster()
        };
        let effective_roster = native_roster.or(exact_roster.as_ref());
        let exact_lane = native_roster.is_some() || exact_bound;
        let frame = effective_roster.map_or_else(|| self.control_bar_logic_frame(), |roster| roster.frame);
        if !frame.is_multiple_of(15) {
            return Ok(());
        }

        super::control_bar_observer::init_observer_controls(receiving_manager);
        let raw_target = if exact_lane {
            self.exact_observer_target_index()
        } else {
            super::control_bar_observer::observer_look_at_player_index(None)
        };
        let target = effective_roster
            .map(|roster| raw_target.filter(|index| roster.contains_target(*index)))
            .unwrap_or(raw_target);
        if let (Some(roster), Some(target)) = (effective_roster, target) {
            super::control_bar_observer::refresh_observer_windows_in_manager(
                receiving_manager,
                roster,
                Some(target),
            );
            super::control_bar_observer::populate_observer_info_from_roster(
                roster,
                target,
                receiving_manager,
            );
        } else if target.is_some() {
            if exact_lane {
                // A bound owner whose scan failed closed must not leak the
                // process-active compatibility roster into its observer UI.
                super::control_bar_observer::refresh_observer_windows_empty(receiving_manager);
            } else {
                super::control_bar_observer::populate_observer_info_window_for_target(
                    target,
                    receiving_manager,
                );
            }
        } else if let Some(roster) = effective_roster {
            super::control_bar_observer::refresh_observer_windows_in_manager(
                receiving_manager,
                roster,
                None,
            );
        } else if exact_lane {
            super::control_bar_observer::refresh_observer_windows_empty(receiving_manager);
        } else {
            super::control_bar_observer::populate_observer_list(receiving_manager);
        }

        if let Some(roster) = effective_roster {
            let observer_stats = roster
                .players
                .iter()
                .filter(|player| !player.observer)
                .map(|player| {
                    (
                        player.display_name.clone(),
                        player.money,
                        player.num_units,
                        player.num_buildings,
                        player.units_killed,
                        player.units_lost,
                    )
                })
                .collect();
            self.context.observer_player_stats = observer_stats;
            self.context.observer_look_at_player = target;
            return Ok(());
        }
        if exact_lane {
            self.context.observer_player_stats = Vec::new();
            self.context.observer_look_at_player = target;
            return Ok(());
        }

        let player_list = logic_player_list();
        let player_count = player_list
            .read()
            .map(|list| list.get_player_count())
            .unwrap_or(0);

        let mut observer_stats: Vec<(String, i32, i32, i32, i32, i32)> = Vec::new();
        for i in 0..player_count {
            let player_arc = player_list
                .read()
                .ok()
                .and_then(|list| list.get_player(i as PlayerIndex).cloned());

            let Some(player_arc) = player_arc else {
                continue;
            };
            let Ok(player) = player_arc.read() else {
                continue;
            };

            if player.is_player_observer() {
                continue;
            }

            let display_name = player.get_player_display_name().clone();
            let money = player.get_money().get_money();

            let score_bit = 1u64 << 45;
            let struct_bit = 1u64 << 8;
            let score_create_bit = 1u64 << 46;
            let score_destroy_bit = 1u64 << 47;

            let num_units = player.count_objects_by_kindof(score_bit as u128, struct_bit as u128);

            let num_buildings = player.count_objects_by_kindof((score_bit | struct_bit) as u128, 0)
                + player.count_objects_by_kindof((score_create_bit | struct_bit) as u128, 0)
                + player.count_objects_by_kindof((score_destroy_bit | struct_bit) as u128, 0);

            let score_keeper = player.get_score_keeper();
            let units_killed = score_keeper.get_total_units_destroyed();
            let units_lost = score_keeper.get_total_units_lost();

            observer_stats.push((
                display_name,
                money,
                num_units,
                num_buildings,
                units_killed,
                units_lost,
            ));
        }

        {
            let mut ctx = &mut self.context;
            ctx.observer_player_stats = observer_stats;
            ctx.observer_look_at_player =
                super::control_bar_observer::observer_look_at_player_index(None);
        }

        Ok(())
    }

    /// C++ ControlBarStructureInventory.cpp:181-214: update garrison/contain inventory.
    fn update_context_structure_inventory(
        &mut self,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let selected_object = self.context.selected_objects.first().copied();

        let Some(object_id) = selected_object else {
            return Ok(());
        };
        if self.presentation_selected_context.is_some() {
            self.context.last_recorded_inventory_count = self.presentation_garrisoned_count as u32;
            return Ok(());
        }
        // Wave 1027: host empty dual-world peels presentation garrison residual count.
        // Wave 1077: catalog occupant residual when freeze count unset; clear on unusable.
        if Self::dual_world_registry_unavailable() {
            let mut contain_count = self.presentation_garrisoned_count as u32;
            if let Some(entry) =
                crate::presentation_translator_residual::translator_catalog_entry(object_id)
            {
                if entry.destroyed || entry.sold || entry.masked || entry.unselectable {
                    contain_count = 0;
                } else if contain_count == 0 && entry.occupant_count > 0 {
                    contain_count = entry.occupant_count as u32;
                }
            }
            {
                let mut ctx = &mut self.context;
                if ctx.last_recorded_inventory_count != contain_count {
                    ctx.last_recorded_inventory_count = contain_count;
                    ctx.ui_dirty = true;
                }
            }
            let _ = object_id;
            return Ok(());
        }
        let Some(object_arc) = OBJECT_REGISTRY.get_object(object_id) else {
            return Ok(());
        };
        let Ok(object) = object_arc.read() else {
            return Ok(());
        };

        let player_list = logic_player_list();
        let local_player_index = player_list
            .read()
            .ok()
            .map(|list| list.get_local_player_index())
            .unwrap_or(generals_game_domain::primitives::PLAYER_INDEX_INVALID);

        let obj_player_id = object.get_controlling_player_id().unwrap_or(0xFFFF) as PlayerIndex;
        if obj_player_id != local_player_index {
            let local_arc = player_list
                .read()
                .ok()
                .and_then(|list| list.get_player(local_player_index).cloned());
            let obj_arc = player_list
                .read()
                .ok()
                .and_then(|list| list.get_player(obj_player_id).cloned());

            if let (Some(local_arc), Some(obj_arc)) = (local_arc, obj_arc) {
                if let (Ok(local_guard), Ok(obj_guard)) = (local_arc.read(), obj_arc.read()) {
                    let rel = local_guard.get_relationship(&obj_guard);
                    if rel != game_engine::common::game_common::Relationship::Neutral {
                        ui.deselect_all();
                        return Ok(());
                    }
                }
            }
        }

        let Some(contain) = object.get_contain() else {
            return Ok(());
        };
        let contain_count = contain.lock().map(|c| c.get_contain_count()).unwrap_or(0);

        {
            let mut ctx = &mut self.context;
            if ctx.last_recorded_inventory_count != contain_count {
                ctx.last_recorded_inventory_count = contain_count;
                ctx.ui_dirty = true;
            }
        }

        Ok(())
    }

    fn update_context_beacon(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let selected_object = self.context.selected_objects.first().copied();

        let Some(object_id) = selected_object else {
            self.populate_beacon_windows(false, "", receiving_manager)?;
            return Ok(());
        };
        if let Some(facts) = self.presentation_selected_context {
            let visible = facts.controllable && facts.beacon;
            let caption = if visible {
                self.presentation_beacon_caption.as_str()
            } else {
                ""
            };
            self.populate_beacon_windows(visible, caption, receiving_manager)?;
            return Ok(());
        }
        let Some(object_arc) = OBJECT_REGISTRY.get_object(object_id) else {
            // Host presentation residual: beacon UI when command-set freeze says BEACON.
            // Wave 1030: peel translator catalog template/command-set residual too.
            let catalog =
                crate::presentation_translator_residual::translator_catalog_entry(object_id);
            let catalog_beacon = catalog
                .as_ref()
                .map(|e| {
                    e.template_name.to_ascii_uppercase().contains("BEACON")
                        || e.command_set_name.to_ascii_uppercase().contains("BEACON")
                })
                .unwrap_or(false);
            let is_beacon = catalog_beacon
                || self
                    .presentation_primary_command_set
                    .to_ascii_uppercase()
                    .contains("BEACON")
                || self
                    .portrait_state
                    .portrait_image
                    .to_ascii_uppercase()
                    .contains("BEACON");
            let caption = catalog.as_ref().map(|e| e.caption.as_str()).unwrap_or("");
            let local = catalog
                .as_ref()
                .map(crate::presentation_translator_residual::translator_entry_is_local)
                .unwrap_or(is_beacon);
            self.populate_beacon_windows(local && is_beacon, caption, receiving_manager)?;
            return Ok(());
        };
        let Ok(object) = object_arc.read() else {
            let is_beacon = self
                .presentation_primary_command_set
                .to_ascii_uppercase()
                .contains("BEACON");
            self.populate_beacon_windows(is_beacon, "", receiving_manager)?;
            return Ok(());
        };

        let position = *object.get_position();
        let player_id = object.get_controlling_player_id().map(|id| id as i32);
        let caption = player_id
            .and_then(|player_id| {
                snapshot_beacons()
                    .into_iter()
                    .find(|entry| {
                        entry.player_id == player_id && (entry.position - position).length() <= 3.0
                    })
                    .and_then(|entry| entry.text.map(|text| text.to_string()))
            })
            .unwrap_or_default();

        self.populate_beacon_windows(object.is_locally_controlled(), &caption, receiving_manager)?;
        Ok(())
    }

    fn update_place_beacon_button_enabled(
        &self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        standalone: bool,
    ) {
        let place_button =
            receiving_manager.find_window_by_name("ControlBar.wnd:ButtonPlaceBeacon");
        let enabled = if standalone {
            Some(self.local_player_below_beacon_limit())
        } else {
            self.presentation_beacon_limit
        };
        if let Some(enabled) = enabled {
            Self::apply_place_beacon_button_enabled(&place_button, enabled);
        }
    }

    fn local_player_below_beacon_limit(&self) -> bool {
        let max_beacons = with_multiplayer_settings(|settings| settings.max_beacons_per_player);
        let leftover_count = (|| {
            let local_player = logic_player_list()
                .read()
                .ok()
                .and_then(|list| list.get_local_player().cloned())?;
            let local_player = local_player.read().ok()?;
            let template_name = local_player
                .get_player_template()
                .map(|template| template.beacon_name.clone())
                .filter(|name| !name.is_empty())?;
            let beacon_template = TheThingFactory::find_template(&template_name)?;
            let mut count = [0];
            local_player.count_objects_by_thing_template(
                std::slice::from_ref(&beacon_template),
                false,
                false,
                &mut count,
            );
            Some(count[0])
        })()
        .unwrap_or(0);
        let catalog_count =
            crate::presentation_translator_residual::with_translator_catalog(|cat| {
                cat.iter()
                    .filter(|e| {
                        crate::presentation_translator_residual::translator_entry_is_local(e)
                            && !e.destroyed
                            && (e.template_name.to_ascii_uppercase().contains("BEACON")
                                || e.command_set_name.to_ascii_uppercase().contains("BEACON"))
                    })
                    .count() as i32
            });
        leftover_count.max(catalog_count) < max_beacons
    }

    fn apply_place_beacon_button_enabled(
        place_button: &Option<Rc<RefCell<GameWindow>>>,
        enabled: bool,
    ) {
        if let Some(window) = place_button {
            let _ = window.borrow_mut().enable(enabled);
        }
    }

    fn populate_beacon_windows(
        &self,
        locally_controlled: bool,
        caption: &str,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let text_entry = receiving_manager.find_window_by_name("ControlBar.wnd:EditBeaconText");
        let static_text =
            receiving_manager.find_window_by_name("ControlBar.wnd:StaticTextBeaconLabel");
        let clear_button =
            receiving_manager.find_window_by_name("ControlBar.wnd:ButtonClearBeaconText");

        Self::apply_beacon_window_state(
            &text_entry,
            &static_text,
            &clear_button,
            locally_controlled,
            caption,
            receiving_manager,
        );
        Ok(())
    }

    fn apply_beacon_window_state(
        text_entry: &Option<Rc<RefCell<GameWindow>>>,
        static_text: &Option<Rc<RefCell<GameWindow>>>,
        clear_button: &Option<Rc<RefCell<GameWindow>>>,
        locally_controlled: bool,
        caption: &str,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        if locally_controlled {
            if let Some(window) = text_entry {
                let mut guard = window.borrow_mut();
                let _ = guard.hide(false, receiving_manager);
                let _ = guard.set_text(caption);
            }
            if let Some(window) = static_text {
                let _ = window.borrow_mut().hide(false, receiving_manager);
            }
            if let Some(window) = clear_button {
                let _ = window.borrow_mut().hide(false, receiving_manager);
            }
        } else {
            if let Some(window) = text_entry {
                let _ = window.borrow_mut().hide(true, receiving_manager);
            }
            if let Some(window) = static_text {
                let _ = window.borrow_mut().hide(true, receiving_manager);
            }
            if let Some(window) = clear_button {
                let _ = window.borrow_mut().hide(true, receiving_manager);
            }
        }
    }

    fn update_context_under_construction(
        &mut self,
        _delta_time: Duration,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let has_selection = {
            let context = &self.context;
            !context.selected_objects.is_empty()
        };
        if !has_selection {
            return Ok(());
        }

        // Host/presentation residual owns construct percent display. Dual-world
        // get_construct_percent() can overlay later when OBJECT_REGISTRY modules exist.
        // Wave 1029: catalog under_construction residual keeps dual-world UC context live.
        let selected_id = self.context.selected_objects.first().copied().unwrap_or(0);
        if self.presentation_selected_context.is_none() && !self.presentation_under_construction {
            if let Some(entry) =
                crate::presentation_translator_residual::translator_catalog_entry(selected_id)
            {
                if entry.under_construction {
                    self.presentation_under_construction = true;
                    self.presentation_construction_percent = entry.construction_percent;
                }
            }
        }
        if !(self.presentation_under_construction
            || self.portrait_state.is_visible
            || (self.presentation_selected_context.is_none()
                && OBJECT_REGISTRY.get_object(selected_id).is_some()))
        {
            return Ok(());
        }
        let percent = self.presentation_construction_percent;
        let text = crate::drawable::drawable::format_under_construction_desc(percent);
        if (percent - self.displayed_construct_percent).abs() > 0.001 {
            self.displayed_construct_percent = percent;
            self.mark_ui_dirty();
        }
        // C++ ControlBarUnderConstruction.cpp:24-41 updateConstructionTextDisplay:
        // write `CONTROLBAR:UnderConstructionDesc` formatted with the live
        // percent into ControlBar.wnd:UnderConstructionDesc every update, and
        // populateUnderConstruction (ControlBar.cpp:2271) reveals the parent
        // window. The authored WND label must never show raw.
        Self::apply_under_construction_windows(&text, receiving_manager);
        Ok(())
    }

    /// Write the localized under-construction label and reveal the context
    /// window (C++ `GadgetStaticTextSetText` + `winHide(FALSE)`).
    fn apply_under_construction_windows(
        text: &str,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
            if let Some(win) =
                receiving_manager.find_window_by_name("ControlBar.wnd:UnderConstructionDesc")
            {
                let _ = win.borrow_mut().set_text(text);
            }
            if let Some(win) =
                receiving_manager.find_window_by_name("ControlBar.wnd:UnderConstructionWindow")
            {
                let _ = win.borrow_mut().hide(false, receiving_manager);
            }
        })(receiving_manager);
    }

    fn update_context_ocl_timer(
        &mut self,
        _delta_time: Duration,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let obj_id = {
            let context = &self.context;
            context.selected_objects.first().copied()
        };
        let Some(obj_id) = obj_id else {
            return Ok(());
        };

        // C++ ControlBar.cpp:2284-2293 CB_CONTEXT_OCL_TIMER: reveal OCLTimerWindow.
        // C++ ControlBarOCLTimer.cpp:116-130: remaining frames + countdown percent.
        let mut remaining_frames: Option<u32> = None;
        let mut countdown_percent: Option<f32> = None;
        if self.presentation_selected_context.is_none() {
            if let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) {
                if let Ok(obj) = obj_arc.read() {
                    if let Some(handle) = obj.find_update_module("OCLUpdate") {
                        handle.with_module(|module| {
                            if let Some(ocl) = module.get_ocl_update_control_interface() {
                                remaining_frames = Some(ocl.remaining_frames());
                                countdown_percent = Some(ocl.countdown_percent());
                            }
                        });
                    }
                }
            }
        }

        let (seconds, percent) =
            if let (Some(frames), Some(pct)) = (remaining_frames, countdown_percent) {
                (
                    frames / game_engine::common::game_common::LOGICFRAMES_PER_SECOND,
                    pct,
                )
            } else {
                (self.presentation_ocl_timer_seconds, 0.0)
            };

        let button_kind = self
            .presentation_selected_context
            .and_then(|facts| facts.ocl_timer_kind)
            .unwrap_or_else(|| {
                if self.presentation_selected_context.is_some() {
                    super::control_bar_ocl_timer::OclTimerButtonKind::Hidden
                } else {
                    super::control_bar_ocl_timer::ocl_timer_kind_for_object(obj_id)
                }
            });
        if seconds != self.displayed_ocl_timer_seconds {
            self.displayed_ocl_timer_seconds = seconds;
            let (text, progress) =
                super::control_bar_ocl_timer::format_ocl_timer_display(seconds, percent);
            super::control_bar_ocl_timer::apply_ocl_timer_windows(
                &text,
                progress,
                button_kind,
                receiving_manager,
            );
            self.mark_ui_dirty();
        } else {
            // Still reveal the context window even when the second latch is unchanged.
            super::control_bar_ocl_timer::apply_ocl_timer_windows(
                &super::control_bar_ocl_timer::format_ocl_timer_display(seconds, percent).0,
                (percent * 100.0).clamp(0.0, 100.0),
                button_kind,
                receiving_manager,
            );
        }
        Ok(())
    }
}

impl ControlBar {
    /// The native target is the existing receiving ControlBarContext value.
    /// Standalone Core's observer target is deliberately not consulted.
    pub fn observer_target_owned(
        &self,
        roster: &super::control_bar_observer::NativeObserverRoster,
    ) -> Option<i32> {
        if !self.observer_mode {
            return None;
        }
        self.context
            .observer_look_at_player
            .filter(|id| roster.contains_target(*id))
    }
    pub fn admit_observer_button_owned(
        &mut self,
        index: Option<i32>,
        roster: &super::control_bar_observer::NativeObserverRoster,
    ) {
        if index.is_some_and(|id| !roster.contains_target(id)) {
            return;
        }
        let next = index;
        self.context.observer_look_at_player = next;
    }
    pub fn observer_target_index_owned(&self) -> Option<i32> {
        if !self.observer_mode {
            return None;
        }
        self.context.observer_look_at_player
    }
    pub fn clear_observer_target_owned(&mut self) {
        self.context.observer_look_at_player = None;
    }
    pub fn refresh_observer_windows_owned(
        &mut self,
        roster: &super::control_bar_observer::NativeObserverRoster,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        let target = self.observer_target_owned(roster);
        if target.is_none() {
            self.clear_observer_target_owned();
        }
        (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
            super::control_bar_observer::refresh_observer_windows_in_manager(
                receiving_manager,
                roster,
                target,
            )
        })(receiving_manager);
    }
}
