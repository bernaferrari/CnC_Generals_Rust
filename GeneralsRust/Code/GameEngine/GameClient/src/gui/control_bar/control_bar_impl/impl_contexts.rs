// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

impl ControlBar {
    // ---------------------------------------------------------------------------
    // Context update helpers
    // ---------------------------------------------------------------------------

    fn update_context_multi_select(
        &mut self,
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
                    let availability = self.get_command_availability(button, *obj_id, player_id)?;
                    if self.record_multi_select_button_availability(button, availability) {
                        objects_that_can[i] += 1;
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

}
