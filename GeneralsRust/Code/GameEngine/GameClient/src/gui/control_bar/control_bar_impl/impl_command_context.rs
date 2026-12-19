// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

impl ControlBar {
    pub fn apply_presentation_production_images(&mut self, images: &HashMap<String, String>) {
        self.presentation_production_images.clone_from(images);
    }

    fn update_context_command(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let obj_id = {
            let context = &self.context;
            context.selected_objects.first().copied()
        };

        let Some(obj_id) = obj_id else {
            return Ok(());
        };

        let receiving_frame = self.presentation_selected_context.is_some();
        let roster_port = self.control_bar_roster_port();
        if !receiving_frame {
            // Exact owner-world contain scan. C++ updateContextCommand watches
            // the selected object's contain count (ControlBarCommand.cpp:678-891);
            // the bound world evaluates that object without touching a foreign
            // process-active registry. Ownerless harnesses keep the legacy scan.
            if let Some(port) = roster_port.as_ref() {
                if let Some(contain) = port
                    .control_bar_object_scan(obj_id)
                    .and_then(|scan| scan.contain)
                {
                    if contain.max_capacity > 0 {
                        let count = contain.contain_count;
                        let last = self.context.last_recorded_inventory_count;
                        if last != count {
                            self.context.last_recorded_inventory_count = count;
                            self.evaluate_context_ui(receiving_manager, effects)?;
                        }
                    }
                }
            } else if let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) {
                if let Ok(obj) = obj_arc.read() {
                    if let Some(contain) = obj.get_contain() {
                        if let Ok(contain_guard) = contain.lock() {
                            if contain_guard.get_max_capacity() > 0 {
                                let count = contain_guard.get_contain_count();
                                let last = self.context.last_recorded_inventory_count;
                                if last != count {
                                    {
                                        let mut ctx = &mut self.context;
                                        ctx.last_recorded_inventory_count = count;
                                    }
                                    self.evaluate_context_ui(receiving_manager, effects)?;
                                }
                            }
                        }
                    }
                }
            }
        }

        let has_production = if receiving_frame {
            self.presentation_availability.has_production
                || !self.context.construction_queue.is_empty()
        } else {
            self.get_object_has_production(obj_id)
        };

        if has_production && !receiving_frame {
            // Wave 1026: dual-world peels populate_build_queue from presentation/catalog
            // even when OBJECT_REGISTRY has no producer Arc.
            // Dual-world residual: live production modules own queue when registry is bound.
            let mut context = std::mem::take(&mut self.context);
            self.populate_build_queue(&mut context, obj_id, receiving_manager, effects)?;
            self.context = context;
        } else if !has_production && !self.portrait_state.is_visible {
            // Only clear when neither registry nor presentation claims production.
            if !self.build_queue_data.is_empty() {
                self.build_queue_data.clear();
                self.displayed_queue_count = 0;
                {
                    let mut context = &mut self.context;
                    context.construction_queue.clear();
                }
            }
        }
        // else: presentation-fed queue residual stays (host path).

        let first_progress = if receiving_frame {
            self.portrait_state.production_progress
        } else {
            self.get_first_production_progress(obj_id)
        };

        if let Some(percent) = first_progress {
            {
                let mut context = &mut self.context;
                if let Some(first_item) = context.construction_queue.first_mut() {
                    first_item.progress = percent;
                }
            }
        }

        // ControlBarCommand.cpp:713-780 binds the queue before drawing its head.
        let queue_visible = has_production || !self.build_queue_data.is_empty();
        let queue_window =
            receiving_manager.find_window_by_name("ControlBar.wnd:ProductionQueueWindow");
        if receiving_frame
            && (queue_visible || queue_window.as_ref().is_some_and(|win| !win.borrow().is_hidden()))
        {
            self.leftover_bind_build_queue_windows(&self.context, receiving_manager, effects);
        }
        if let Some(window) = queue_window {
            let _ = window.borrow_mut().hide(!queue_visible, receiving_manager);
        }
        if queue_visible {
            if !receiving_frame {
                self.set_portrait_by_object_id(None);
            }
        } else if !receiving_frame {
            self.set_portrait_by_object_id(Some(obj_id));
        }
        if let Some(win) = receiving_manager.find_window_by_name("ControlBar.wnd:ButtonQueue01")
            && let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                win.borrow_mut().widget_mut()
        {
            let clock = first_progress
                .filter(|_| queue_visible)
                .map(|percent| (percent * 100.0).clamp(0.0, 100.0) as u8);
            button.set_control_bar_clock(clock, self.build_up_clock_color);
        }

        let context = &self.context;
        let player_id = context.player_id;
        let buttons_snapshot: Vec<CommandButton> = context.available_commands.clone();
        // Refresh after potential evaluate_context_ui / populate_build_queue calls,
        // then reuse this single upgraded handle across the entire button loop.
        let roster_port = self.control_bar_roster_port();

        // C++ ControlBarCommand.cpp:788-881: evaluate each shown ButtonCommand
        // window, then winHide / winEnable / WIN_STATUS_NOT_READY / ALWAYS_COLOR.
        let mut availability_by_name: HashMap<String, (CommandAvailability, Option<u8>)> =
            HashMap::new();
        for button in &buttons_snapshot {
            let (availability, clock) = self.command_availability_and_clock_with_port(
                roster_port.as_ref(),
                button,
                obj_id,
                player_id,
                true,
            )?;
            if !button.special_power.is_empty() {
                log::trace!(
                    "HUD clock source={obj_id} command={} power={} state={availability:?} progress={clock:?}",
                    button.command_name, button.special_power,
                );
            }
            if !self.button_states.contains_key(&button.command_name) {
                self.button_states
                    .insert(button.command_name.clone(), ButtonState::default());
            }
            let Some(bs) = self.button_states.get_mut(&button.command_name) else {
                unreachable!("button state inserted immediately above");
            };
            match availability {
                CommandAvailability::Hidden => {
                    bs.visible = false;
                    bs.enabled = false;
                    bs.availability = CommandAvailability::Hidden;
                    bs.progress = 0.0;
                }
                CommandAvailability::Restricted => {
                    bs.visible = true;
                    bs.enabled = false;
                    bs.availability = CommandAvailability::Restricted;
                    bs.progress = 0.0;
                }
                CommandAvailability::NotReady => {
                    bs.visible = true;
                    bs.enabled = false;
                    bs.availability = CommandAvailability::NotReady;
                    bs.progress = clock.map(|p| p as f32).unwrap_or(0.0);
                }
                CommandAvailability::CantAfford => {
                    bs.visible = true;
                    bs.enabled = false;
                    bs.availability = CommandAvailability::CantAfford;
                    bs.progress = 0.0;
                }
                CommandAvailability::Active => {
                    bs.visible = true;
                    bs.enabled = true;
                    bs.availability = CommandAvailability::Active;
                    bs.progress = 0.0;
                    if (button.options & CommandOption::CheckLike as u32) != 0 {
                        bs.check_like_active = true;
                    }
                }
                CommandAvailability::Available => {
                    bs.visible = true;
                    bs.enabled = true;
                    bs.availability = CommandAvailability::Available;
                    bs.progress = 0.0;
                    if (button.options & CommandOption::CheckLike as u32) != 0 {
                        bs.check_like_active = false;
                    }
                }
            }
            availability_by_name.insert(button.command_name.clone(), (availability, clock));
        }

        self.apply_command_availability_to_windows(
            &buttons_snapshot,
            &availability_by_name,
            receiving_manager,
        );

        Ok(())
    }

    // ---------------------------------------------------------------------------
    // getCommandAvailability - per-button availability check
    // C++ ControlBarCommand.cpp:993-1516
    // ---------------------------------------------------------------------------

    /// Copy the client-owned immutable CommandButton fields into the plain
    /// input consumed by the exact owner-world availability port.
    fn exact_control_bar_command_input(
        &self,
        command: &CommandButton,
    ) -> gamelogic::helpers::ClientControlBarCommandInput {
        let upgrade = if command.upgrade.is_empty() {
            None
        } else {
            self.receiving_upgrade_catalog
                .as_ref()
                .and_then(|center| center.find_upgrade(command.upgrade.as_str()))
                .map(|template| gamelogic::helpers::ClientControlBarUpgradeInput {
                    name: command.upgrade.clone(),
                    upgrade_type: template.get_upgrade_type(),
                    cost: template.get_cost(),
                    mask_bits: template.get_mask().bits(),
                })
        };
        gamelogic::helpers::ClientControlBarCommandInput {
            command_type: command.command_type,
            gui_command: command.gui_command.clone(),
            options: command.options,
            weapon_slot: command.weapon_slot,
            sciences: command.sciences_ids.clone(),
            upgrade_name: command.upgrade.clone(),
            upgrade,
            special_power: command.special_power.clone(),
            object_template_name: command.object.clone(),
            purchase_cost: command
                .purchase_cost
                .iter()
                .map(|(resource, cost)| (resource.clone(), *cost))
                .collect(),
        }
    }

    fn exact_control_bar_command_result_with_port(
        &self,
        port: &gamelogic::helpers::ClientControlBarRosterPort,
        command: &CommandButton,
        obj_id: u32,
        player_id: u32,
    ) -> Option<gamelogic::helpers::ClientControlBarCommandAvailabilityResult> {
        let input = self.exact_control_bar_command_input(command);
        port.control_bar_command_availability(
            obj_id,
            player_id as gamelogic::player::PlayerIndex,
            &self.context.selected_objects,
            &input,
        )
    }

    fn exact_control_bar_command_result(
        &self,
        command: &CommandButton,
        obj_id: u32,
        player_id: u32,
    ) -> Option<gamelogic::helpers::ClientControlBarCommandAvailabilityResult> {
        let port = self.control_bar_roster_port()?;
        self.exact_control_bar_command_result_with_port(&port, command, obj_id, player_id)
    }

    fn exact_control_bar_availability(
        result: gamelogic::helpers::ClientControlBarCommandAvailability,
    ) -> CommandAvailability {
        use gamelogic::helpers::ClientControlBarCommandAvailability as Exact;
        match result {
            Exact::Hidden => CommandAvailability::Hidden,
            Exact::Restricted => CommandAvailability::Restricted,
            Exact::NotReady => CommandAvailability::NotReady,
            Exact::CantAfford => CommandAvailability::CantAfford,
            Exact::Available => CommandAvailability::Available,
            Exact::Active => CommandAvailability::Active,
        }
    }

    fn get_command_availability(
        &self,
        command: &CommandButton,
        obj_id: u32,
        player_id: u32,
    ) -> Result<CommandAvailability, Box<dyn std::error::Error>> {
        let roster_port = self.control_bar_roster_port();
        self.command_availability_and_clock_with_port(
            roster_port.as_ref(),
            command,
            obj_id,
            player_id,
            false,
        )
        .map(|(availability, _)| availability)
    }

    fn command_availability_and_clock_with_port(
        &self,
        roster_port: Option<&gamelogic::helpers::ClientControlBarRosterPort>,
        command: &CommandButton,
        obj_id: u32,
        player_id: u32,
        want_clock: bool,
    ) -> Result<(CommandAvailability, Option<u8>), Box<dyn std::error::Error>> {
        // Exact owner-world evaluation. In a dual-world process the ambient
        // OBJECT_REGISTRY below can belong to a foreign world, so a bound port
        // answer always wins. `None` means this owner has no such object (or
        // no controlling player) and preserves the documented ownerless/host
        // fallbacks.
        if let Some(port) = roster_port
            && let Some(result) =
                self.exact_control_bar_command_result_with_port(port, command, obj_id, player_id)
        {
            if !command.special_power.is_empty() {
                log::trace!(
                    "HUD clock source={obj_id} power={} logic frame={} status={result:?}",
                    command.special_power, self.control_bar_logic_frame(),
                );
            }
            let availability = Self::exact_control_bar_availability(result.availability);
            let clock = (want_clock && availability == CommandAvailability::NotReady)
                .then_some(result.inverse_clock_percent)
                .flatten();
            return Ok((availability, clock));
        }
        if let Some(facts) = self.presentation_selected_context {
            let availability = if command.button_hidden || leftover_presentation_command_set_hidden(self) {
                CommandAvailability::Hidden
            } else if matches!(
                command.command_type,
                CommandType::DozerConstruct | CommandType::QueueUnitCreate
            ) && self
                .presentation_buildable_hidden
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&command.object))
            {
                CommandAvailability::Hidden
            } else if let Some(avail) = leftover_presentation_sell_or_subdued(self, command) {
                avail
            } else if facts.disabled
                && !(facts.disabled_only_underpowered
                    && command.options & CommandOption::IgnoresUnderpowered as u32 != 0)
                && !command_evaluable_when_disabled(command.command_type)
            {
                CommandAvailability::Restricted
            } else if leftover_presentation_common_restricted(self, command, None)
                || leftover_presentation_queue_or_drop_restricted(self, command, None)
            {
                CommandAvailability::Restricted
            } else if let Some(avail) = leftover_presentation_queue_upgrade_availability(self, command) {
                avail
            } else if leftover_presentation_can_make_restricted(self, command) {
                CommandAvailability::Restricted
            } else if let Some(avail) = leftover_presentation_stop_or_rail(self, command) {
                avail
            } else if let Some(state) = self.selected_power_module(obj_id, command) {
                self.power_module_availability(command, state)
            } else if Self::command_uses_ready_clock(command) {
                self.presentation_typed_availability(command, None)
            } else {
                CommandAvailability::Available
            };
            let clock = (want_clock && availability == CommandAvailability::NotReady)
                .then(|| self.command_not_ready_clock_without_exact(command, obj_id, false))
                .flatten();
            return Ok((availability, clock));
        }
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            // Host/presentation path: Main already filtered unit_command_buttons.
            // Wave 1025: dual-world peels catalog/command-set residual when portrait
            // freeze is not yet visible for this selection frame.
            // Wave 1025/1026/1052: catalog/command-set residual; disabled => Restricted.
            // Wave 1052: destroyed/sold/unselectable fail-closed (no command UI).
            let availability = 'fallback: {
                if let Some(entry) =
                    crate::presentation_translator_residual::translator_catalog_entry(obj_id)
                {
                    if entry.destroyed || entry.sold || entry.unselectable {
                        break 'fallback CommandAvailability::Hidden;
                    }
                    if leftover_presentation_command_set_hidden(self) {
                        break 'fallback CommandAvailability::Hidden;
                    }
                    if command.command_type == CommandType::Sell && entry.script_unsellable {
                        break 'fallback CommandAvailability::Hidden;
                    }
                    if let Some(avail) = leftover_presentation_sell_or_subdued(self, command) {
                        break 'fallback avail;
                    }
                    if entry.disabled && !self.force_disabled_evaluation(command) {
                        if !command_evaluable_when_disabled(command.command_type) {
                            break 'fallback CommandAvailability::Restricted;
                        }
                    }
                    if let Some(hidden) = leftover_buildable_hidden(command, player_id) {
                        break 'fallback hidden;
                    }
                    if leftover_presentation_common_restricted(self, command, Some(&entry)) {
                        break 'fallback CommandAvailability::Restricted;
                    }
                    if leftover_presentation_queue_or_drop_restricted(self, command, Some(&entry)) {
                        break 'fallback CommandAvailability::Restricted;
                    }
                    if let Some(avail) =
                        leftover_presentation_queue_upgrade_availability(self, command)
                    {
                        break 'fallback avail;
                    }
                    if leftover_presentation_can_make_restricted(self, command) {
                        break 'fallback CommandAvailability::Restricted;
                    }
                    if let Some(avail) = leftover_presentation_stop_or_rail(self, command) {
                        break 'fallback avail;
                    }
                    if Self::command_uses_ready_clock(command) {
                        break 'fallback self.presentation_typed_availability(command, Some(&entry));
                    }
                    if !entry.command_set_name.is_empty() || entry.selectable {
                        break 'fallback CommandAvailability::Available;
                    }
                }
                if self.portrait_state.is_visible
                    || !self.presentation_primary_command_set.is_empty()
                    || !self.presentation_command_set_names.is_empty()
                {
                    if leftover_presentation_command_set_hidden(self) {
                        break 'fallback CommandAvailability::Hidden;
                    }
                    if let Some(avail) = leftover_presentation_sell_or_subdued(self, command) {
                        break 'fallback avail;
                    }
                    if let Some(hidden) = leftover_buildable_hidden(command, player_id) {
                        break 'fallback hidden;
                    }
                    if leftover_presentation_common_restricted(self, command, None) {
                        break 'fallback CommandAvailability::Restricted;
                    }
                    if leftover_presentation_queue_or_drop_restricted(self, command, None) {
                        break 'fallback CommandAvailability::Restricted;
                    }
                    if let Some(avail) =
                        leftover_presentation_queue_upgrade_availability(self, command)
                    {
                        break 'fallback avail;
                    }
                    if leftover_presentation_can_make_restricted(self, command) {
                        break 'fallback CommandAvailability::Restricted;
                    }
                    if let Some(avail) = leftover_presentation_stop_or_rail(self, command) {
                        break 'fallback avail;
                    }
                    if Self::command_uses_ready_clock(command) {
                        break 'fallback self.presentation_typed_availability(command, None);
                    }
                    break 'fallback CommandAvailability::Available;
                }
                CommandAvailability::Hidden
            };
            let clock = (want_clock && availability == CommandAvailability::NotReady)
                .then(|| self.command_not_ready_clock_without_exact(command, obj_id, true))
                .flatten();
            return Ok((availability, clock));
        };
        let Ok(obj) = obj_arc.read() else {
            if self.portrait_state.is_visible {
                return Ok((CommandAvailability::Available, None));
            }
            return Ok((CommandAvailability::Hidden, None));
        };
        if obj.test_script_status_bit(generals_game_domain::primitives::ObjectScriptStatusBit::ScriptDisabled)
            || obj.test_script_status_bit(
                generals_game_domain::primitives::ObjectScriptStatusBit::ScriptUnderpowered,
            )
        {
            return Ok((CommandAvailability::Hidden, None));
        }
        if obj.is_disabled_by_type(game_engine::common::thing::update_module::DisabledType::DisabledUnmanned) {
            return Ok((CommandAvailability::Hidden, None));
        }
        if obj.has_single_use_command_been_used() {
            return Ok((CommandAvailability::Restricted, None));
        }
        if (command.options & CommandOption::MustBeStopped as u32) != 0 && obj.is_moving() {
            return Ok((CommandAvailability::Restricted, None));
        }

        let mut disabled = obj.is_disabled();
        if disabled
            && leftover_ignores_underpowered_clears_disabled(
                command.options,
                obj.get_disabled_flags(),
            )
        {
            disabled = false;
        }
        if disabled && !self.force_disabled_evaluation(command) {
            if !command_evaluable_when_disabled(command.command_type) {
                if self.get_command_availability_forced(command, obj_id, player_id)
                    == CommandAvailability::Hidden
                {
                    return Ok((CommandAvailability::Hidden, None));
                }
                return Ok((CommandAvailability::Restricted, None));
            }
        }

        // Cache the ownerless player Arc across NeedUpgrade / buildable / affordability / upgrade checks.
        let mut cached_player: CachedLogicPlayer = None;
        if (command.options & CommandOption::NeedUpgrade as u32) != 0 && !command.upgrade.is_empty()
        {
            if let Some(player_arc) = cached_player
                .get_or_insert_with(|| leftover_logic_player_arc(player_id))
                .as_ref()
            {
                if let Ok(player) = player_arc.read() {
                    let upgrade = self
                        .receiving_upgrade_catalog
                        .as_ref()
                        .and_then(|center| center.find_upgrade(command.upgrade.as_str()));
                    if let Some(template) = upgrade {
                        let has_upgrade = match template.get_upgrade_type() {
                            UpgradeType::Player => {
                                player.has_upgrade_complete(&template)
                            }
                            UpgradeType::Object => obj.has_upgrade(&template),
                        };
                        if !has_upgrade {
                            return Ok((CommandAvailability::Restricted, None));
                        }
                    }
                }
            }
        }

        let has_production = obj.has_production_in_queue();
        if has_production && (command.options & CommandOption::NotQueueable as u32) != 0 {
            return Ok((CommandAvailability::Restricted, None));
        }

        let queue_count = leftover_production_count(&obj).unwrap_or(self.build_queue_data.len());
        let queue_maxed = queue_count == MAX_BUILD_QUEUE_BUTTONS;

        match command.command_type {
            CommandType::DozerConstruct => {
                if leftover_buildable_hidden_cached(command, player_id, &mut cached_player)
                    == Some(CommandAvailability::Hidden)
                {
                    return Ok((CommandAvailability::Hidden, None));
                }
                if !obj.is_kind_of(KindOf::Dozer) {
                    return Ok((CommandAvailability::Restricted, None));
                }
                if obj.is_dozer_task_pending() {
                    return Ok((CommandAvailability::Restricted, None));
                }
                if !leftover_can_afford_purchase_cost_cached(command, player_id, &mut cached_player)
                {
                    return Ok((CommandAvailability::Restricted, None));
                }
                Ok((CommandAvailability::Available, None))
            }
            CommandType::QueueUnitCreate => {
                if leftover_buildable_hidden_cached(command, player_id, &mut cached_player)
                    == Some(CommandAvailability::Hidden)
                {
                    return Ok((CommandAvailability::Hidden, None));
                }
                if queue_maxed {
                    return Ok((CommandAvailability::Restricted, None));
                }
                if !leftover_can_afford_purchase_cost_cached(command, player_id, &mut cached_player)
                {
                    return Ok((CommandAvailability::Restricted, None));
                }
                Ok((CommandAvailability::Available, None))
            }
            CommandType::QueueUpgrade => {
                leftover_queue_upgrade_availability(
                    self,
                    command,
                    &obj,
                    player_id,
                    queue_maxed,
                    &mut cached_player,
                )
                .map(|availability| (availability, None))
            }
            CommandType::DoStop => Ok((CommandAvailability::Available, None)),
            CommandType::DoGuardPosition | CommandType::DoGuardObject => {
                Ok((CommandAvailability::Available, None))
            }
            CommandType::Sell => {
                if obj.is_script_unsellable() {
                    return Ok((CommandAvailability::Hidden, None));
                }
                if obj.is_disabled_by_type(game_engine::common::thing::update_module::DisabledType::DisabledSubdued)
                {
                    return Ok((CommandAvailability::Restricted, None));
                }
                Ok((CommandAvailability::Available, None))
            }
            CommandType::Evacuate => {
                if !obj.has_contained_objects() {
                    return Ok((CommandAvailability::Restricted, None));
                }
                if obj.is_disabled_by_type(game_engine::common::thing::update_module::DisabledType::DisabledSubdued)
                {
                    return Ok((CommandAvailability::Restricted, None));
                }
                Ok((CommandAvailability::Available, None))
            }
            CommandType::Exit => {
                if obj.is_disabled_by_type(game_engine::common::thing::update_module::DisabledType::DisabledSubdued)
                {
                    return Ok((CommandAvailability::Restricted, None));
                }
                Ok((CommandAvailability::Available, None))
            }
            CommandType::FireWeapon => {
                let (avail, clock) = self.fire_weapon_availability(&obj, command);
                let clock = (want_clock && avail == CommandAvailability::NotReady)
                    .then_some(clock)
                    .flatten();
                Ok((avail, clock))
            }
            CommandType::DoSpecialPower => {
                let (avail, clock) = self.special_power_availability(&obj, command);
                let clock = (want_clock && avail == CommandAvailability::NotReady)
                    .then_some(clock)
                    .flatten();
                Ok((avail, clock))
            }
            CommandType::ToggleOvercharge => Ok((self.toggle_overcharge_availability(&obj), None)),
            CommandType::SwitchWeapons => {
                Ok((self.switch_weapon_availability(&obj, command), None))
            }
            CommandType::InternetHack => {
                if leftover_is_hacking_packing_or_unpacking(&obj) {
                    return Ok((CommandAvailability::Restricted, None));
                }
                Ok((CommandAvailability::Available, None))
            }
            CommandType::CombatDropAtLocation | CommandType::CombatDropAtObject => {
                if leftover_rappeller_count(&obj) == 0 {
                    return Ok((CommandAvailability::Restricted, None));
                }
                Ok((CommandAvailability::Available, None))
            }
            CommandType::MetaSelectMatchingUnits => Ok((CommandAvailability::Available, None)),
            CommandType::PurchaseScience => Ok((CommandAvailability::Available, None)),
            CommandType::ExecuteRailedTransport => {
                // C++ ControlBarCommand.cpp:1375-1383 GUI_COMMAND_EXECUTE_RAILED_TRANSPORT:
                // no dock update interface or dock closed => COMMAND_RESTRICTED.
                let dock_open = obj
                    .with_dock_update_interface(|dock| dock.is_dock_open().unwrap_or(false))
                    .unwrap_or(false);
                if dock_open {
                    Ok((CommandAvailability::Available, None))
                } else {
                    Ok((CommandAvailability::Restricted, None))
                }
            }
            _ => Ok((CommandAvailability::Available, None)),
        }
    }

    fn force_disabled_evaluation(&self, command: &CommandButton) -> bool {
        command_evaluable_when_disabled(command.command_type)
    }

    fn get_command_availability_forced(
        &self,
        command: &CommandButton,
        _obj_id: u32,
        player_id: u32,
    ) -> CommandAvailability {
        leftover_buildable_hidden(command, player_id).unwrap_or(CommandAvailability::Restricted)
    }

    fn command_uses_ready_clock(command: &CommandButton) -> bool {
        matches!(
            command.command_type,
            CommandType::FireWeapon
                | CommandType::DoSpecialPower
                | CommandType::ToggleOvercharge
                | CommandType::SwitchWeapons
        )
    }

    fn presentation_typed_availability(
        &self,
        command: &CommandButton,
        entry: Option<&crate::presentation_translator_residual::TranslatorCatalogEntry>,
    ) -> CommandAvailability {
        leftover_presentation_clock_availability(self, command, entry)
    }

    fn fire_weapon_availability(
        &self,
        obj: &gamelogic::object::Object,
        command: &CommandButton,
    ) -> (CommandAvailability, Option<u8>) {
        // C++ ControlBarCommand.cpp:1266-1328 GUI_COMMAND_FIRE_WEAPON.
        if obj.get_ai_update_interface().is_none() {
            return (CommandAvailability::Restricted, None);
        }
        let slot = command.weapon_slot;
        let weapon = obj.get_weapon_in_weapon_slot(slot);
        if let Some(weapon) = weapon {
            if weapon.get_clip_reload_time(obj.get_id()) == 0 {
                return (CommandAvailability::Available, None);
            }
            let now = self.control_bar_logic_frame();
            let next = weapon.get_possible_next_shot_frame();
            let status = weapon.get_status();
            if status != generals_sim::weapon::WeaponFireStatus::ReadyToFire
                || next == now
                || next == now.saturating_sub(1)
            {
                let clock = if status == generals_sim::weapon::WeaponFireStatus::ReloadingClip {
                    Some((weapon.get_percent_ready_to_fire() * 100.0).clamp(0.0, 100.0) as u8)
                } else {
                    None
                };
                return (CommandAvailability::NotReady, clock);
            }
            (CommandAvailability::Available, None)
        } else if (command.options & CommandOption::UsesMineClearingWeaponSet as u32) != 0
            && !obj.test_weapon_set_flag(generals_sim::weapon::WeaponSetType::MineClearingDetail)
        {
            (CommandAvailability::Available, None)
        } else {
            (CommandAvailability::Restricted, None)
        }
    }

    fn special_power_availability(
        &self,
        obj: &gamelogic::object::Object,
        command: &CommandButton,
    ) -> (CommandAvailability, Option<u8>) {
        // C++ ControlBarCommand.cpp:1385-1428 GUI_COMMAND_SPECIAL_POWER*.
        if command.special_power.is_empty() {
            return (CommandAvailability::Restricted, None);
        }
        let Some((ready, percent, template)) = obj
            .with_special_power_module_interface_by_name(&command.special_power, |sp| {
                (
                    sp.is_ready(),
                    sp.get_percent_ready(),
                    sp.get_special_power_template_full(),
                )
            })
        else {
            // C++ DEBUG_CRASH then falls through to AVAILABLE when the module is missing.
            return (CommandAvailability::Available, None);
        };
        if !ready {
            let clock = Some((percent * 100.0).clamp(0.0, 100.0) as u8);
            return (CommandAvailability::NotReady, clock);
        }
        // C++ ControlBarCommand.cpp:1411-1427: strict else-if chain once the
        // module is ready — a matching SpecialAbilityUpdate gates the battle
        // plan check entirely, RESTRICTED while the power is in use, ACTIVE
        // when the battle plan update's command option overlaps the button.
        if let Some(template) = template {
            let power_type_value = template.get_special_power_type() as u32;
            let mut sp_update_found = false;
            let mut power_in_use = false;
            if let Some(common_power_type) =
                gamelogic::common::types::SpecialPowerType::from_u32(power_type_value)
            {
                for mut module in obj.get_behavior_modules() {
                    let Ok(mut guard) = module.access() else {
                        continue;
                    };
                    let matches = guard
                        .as_any()
                        .downcast_ref::<gamelogic::object::behavior::special_ability_update::SpecialAbilityUpdateModule>()
                        .and_then(|update| update.special_power_type())
                        .map(|power_type| power_type == common_power_type)
                        .unwrap_or(false);
                    if !matches {
                        continue;
                    }
                    sp_update_found = true;
                    if let Some(update) = guard.get_special_power_update_interface() {
                        let probe = gamelogic::command_button::CommandButton::availability_probe(
                            command.options,
                            Some(template.clone()),
                        );
                        power_in_use = update.is_power_currently_in_use(Some(&probe));
                    }
                    break;
                }
            }
            if sp_update_found {
                if power_in_use {
                    return (CommandAvailability::Restricted, None);
                }
            } else if template.get_special_power_type()
                == gamelogic::object::special_power_types::SpecialPowerType::ChangeBattlePlans
            {
                let command_option =
                    obj.get_behavior_modules().into_iter().find_map(|mut module| {
                        let guard = module.access().ok()?;
                        guard
                            .as_any()
                            .downcast_ref::<gamelogic::object::behavior::battle_plan_update::BattlePlanUpdateModule>()
                            .map(|plan| plan.battle_plan_command_option().bits())
                    });
                if command_option
                    .map(|bits| bits & command.options != 0)
                    .unwrap_or(false)
                {
                    return (CommandAvailability::Active, None);
                }
            }
        }
        (CommandAvailability::Available, None)
    }

    fn toggle_overcharge_availability(
        &self,
        obj: &gamelogic::object::Object,
    ) -> CommandAvailability {
        // C++ ControlBarCommand.cpp:1430-1444: ACTIVE while overcharge is on.
        if obj
            .with_overcharge_behavior_interface(|overcharge| overcharge.is_overcharge_active())
            .unwrap_or(false)
        {
            CommandAvailability::Active
        } else {
            CommandAvailability::Available
        }
    }

    fn switch_weapon_availability(
        &self,
        obj: &gamelogic::object::Object,
        command: &CommandButton,
    ) -> CommandAvailability {
        // C++ ControlBarCommand.cpp:1448-1471: missing slot is restricted;
        // ACTIVE when every locally-controlled selected unit already uses the slot.
        let slot = command.weapon_slot;
        if obj.get_weapon_in_weapon_slot(slot).is_none() {
            return CommandAvailability::Restricted;
        }
        for &selected_id in &self.context.selected_objects {
            let Some(selected_arc) = OBJECT_REGISTRY.get_object(selected_id) else {
                continue;
            };
            let Ok(selected_obj) = selected_arc.read() else {
                continue;
            };
            if !selected_obj.is_locally_controlled() {
                continue;
            }
            if let Some((_, current_slot)) = selected_obj.get_current_weapon() {
                if current_slot != slot {
                    return CommandAvailability::Available;
                }
            }
        }
        CommandAvailability::Active
    }

    fn command_not_ready_clock(&self, command: &CommandButton, obj_id: u32) -> Option<u8> {
        if let Some(result) = self.exact_control_bar_command_result(
            command,
            obj_id,
            self.context.player_id,
        ) {
            return result.inverse_clock_percent;
        }
        self.command_not_ready_clock_without_exact(command, obj_id, false)
    }

    fn command_not_ready_clock_without_exact(
        &self,
        command: &CommandButton,
        obj_id: u32,
        skip_registry: bool,
    ) -> Option<u8> {
        if self.presentation_selected_context.is_some() {
            if let Some(state) = self.selected_power_module(obj_id, command) {
                return (!state.ready)
                    .then(|| (state.percent_ready * 100.0).clamp(0.0, 100.0) as u8);
            }
        } else {
            if !skip_registry
                && let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id)
                && let Ok(obj) = obj_arc.read()
            {
                return match command.command_type {
                    CommandType::FireWeapon => self.fire_weapon_availability(&obj, command).1,
                    CommandType::DoSpecialPower => self.special_power_availability(&obj, command).1,
                    _ => None,
                };
            }
            if matches!(command.command_type, CommandType::DoSpecialPower)
                && let Some(entry) =
                    crate::presentation_translator_residual::translator_catalog_entry(obj_id)
                && let Some(state) = entry
                    .special_power_module_states
                    .iter()
                    .find(|state| state.template_name.eq_ignore_ascii_case(&command.special_power))
            {
                return Some((state.percent_ready * 100.0).clamp(0.0, 100.0) as u8);
            }
        }
        // GadgetButtonDrawInverseClock(applyToWin, getPercentReady()*100, color).
        // SpecialPowerModule::getPercentReady is 1.0 when ready, 0.5 half charged —
        // 1.0 - remaining/total, not remaining/total.
        if matches!(command.command_type, CommandType::DoSpecialPower)
            && !self.portrait_state.special_power_ready
        {
            let rem = self.portrait_state.special_power_cooldown_remaining;
            let total = self.portrait_state.special_power_cooldown_total.max(rem);
            if rem > 0.0 && total > 0.0 {
                return Some(((1.0 - rem / total) * 100.0).clamp(0.0, 100.0) as u8);
            }
        }
        None
    }

    fn apply_command_availability_to_windows(
        &self,
        buttons: &[CommandButton],
        availability_by_name: &HashMap<String, (CommandAvailability, Option<u8>)>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
            for i in 0..14 {
                let win_name = format!("ControlBar.wnd:ButtonCommand{:02}", i + 1);
                let Some(win) = receiving_manager.find_window_by_name(&win_name) else {
                    continue;
                };
                // Clear the previous command before any early exit for an
                // empty, hidden or rebound slot.
                if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                    win.borrow_mut().widget_mut()
                {
                    button.clear_clock();
                }
                if win.borrow().is_hidden() {
                    continue;
                }
                let command_name = win
                    .borrow()
                    .get_user_data::<String>()
                    .cloned()
                    .or_else(|| buttons.get(i).map(|button| button.command_name.clone()));
                let Some(command_name) = command_name else {
                    continue;
                };
                let Some((availability, clock)) = availability_by_name.get(&command_name) else {
                    continue;
                };
                let options = buttons
                    .iter()
                    .find(|button| button.command_name == command_name)
                    .map(|button| button.options)
                    .unwrap_or(0);
                let mut window = win.borrow_mut();
                self.refresh_window_presentation_can_make(&mut window);
                let _ = window.clear_status(crate::gui::game_window::WindowStatus::NOT_READY);
                let _ = window.clear_status(crate::gui::game_window::WindowStatus::ALWAYS_COLOR);
                match availability {
                    CommandAvailability::Hidden => {
                        let _ = window.hide(true, receiving_manager);
                    }
                    CommandAvailability::Restricted => {
                        let _ = window.enable(false);
                    }
                    CommandAvailability::NotReady => {
                        let _ = window.enable(false);
                        window.set_status(crate::gui::game_window::WindowStatus::NOT_READY);
                        if let Some(percent) = clock {
                            if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                                window.widget_mut()
                            {
                                button.set_control_bar_clock(Some(*percent), self.build_up_clock_color);
                            }
                        }
                    }
                    CommandAvailability::CantAfford => {
                        let _ = window.enable(false);
                        window.set_status(crate::gui::game_window::WindowStatus::ALWAYS_COLOR);
                    }
                    CommandAvailability::Available | CommandAvailability::Active => {
                        let _ = window.enable(true);
                    }
                }
                // C++ ControlBarCommand.cpp:866-879: for CHECK_LIKE commands
                // keep the push button "pushed"/"unpushed" from the current
                // running status, re-applied every frame.
                // GadgetCheckLikeButtonSetVisualCheck(win, availability == COMMAND_ACTIVE).
                if (options & CommandOption::CheckLike as u32) != 0 {
                    window.set_check_like_visual_check(*availability == CommandAvailability::Active);
                    if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                        window.widget_mut()
                    {
                        button.set_checkbox(true, *availability == CommandAvailability::Active);
                    }
                }
            }
        })(receiving_manager);
    }

    // ---------------------------------------------------------------------------
    // populateBuildQueue - fill build queue from producer object
    // C++ ControlBarCommand.cpp:531-674
    // ---------------------------------------------------------------------------

    fn populate_build_queue(
        &mut self,
        context: &mut ControlBarContext,
        producer_id: u32,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Wave 981/1010/1014/1046: host empty dual-world keeps presentation residual queue/portrait.
        if Self::dual_world_registry_unavailable() {
            // Wave 1046: destroyed/sold/disabled producer clears residual production UI.
            if let Some(entry) =
                crate::presentation_translator_residual::translator_catalog_entry(producer_id)
            {
                // Wave 1070: masked/UC producer residual clears production UI.
                if entry.destroyed
                    || entry.sold
                    || entry.disabled
                    || entry.unselectable
                    || entry.masked
                    || entry.under_construction
                {
                    self.portrait_state.production_progress = None;
                    self.portrait_state.production_template = None;
                    self.portrait_state.production_paused = false;
                    self.build_queue_data.clear();
                    self.displayed_queue_count = 0;
                    self.leftover_bind_build_queue_windows(context, receiving_manager, effects);
                    return Ok(());
                }
            }
            // Wave 1014: seed portrait production head from translator catalog when empty.
            if self.portrait_state.production_template.is_none()
                && self.portrait_state.production_progress.is_none()
            {
                if let Some(entry) =
                    crate::presentation_translator_residual::translator_catalog_entry(producer_id)
                {
                    if entry.production_template.is_some() || entry.production_progress.is_some() {
                        self.portrait_state.production_progress = entry.production_progress;
                        self.portrait_state.production_template = entry.production_template.clone();
                        self.portrait_state.production_paused = entry.production_paused;
                    }
                }
            }
            if self.portrait_state.production_progress.is_some()
                || self.portrait_state.production_template.is_some()
                || !self.build_queue_data.is_empty()
            {
                // Wave 1010: peel portrait production_template into residual queue entry.
                if self.build_queue_data.is_empty() {
                    if let Some(tmpl) = self.portrait_state.production_template.clone() {
                        let is_upgrade = self.portrait_state.production_paused
                            && tmpl.to_ascii_lowercase().contains("upgrade");
                        self.build_queue_data.push(BuildQueueEntry {
                            production_type: if is_upgrade {
                                QueueProductionType::Upgrade
                            } else {
                                QueueProductionType::Unit
                            },
                            production_id: producer_id,
                            upgrade_name: tmpl,
                        });
                    }
                }
                self.displayed_queue_count = self
                    .displayed_queue_count
                    .max(self.build_queue_data.len())
                    .max(
                        if self.portrait_state.production_progress.is_some()
                            || self.portrait_state.production_template.is_some()
                        {
                            1
                        } else {
                            0
                        },
                    );
            }
            let _ = producer_id;
            self.leftover_bind_build_queue_windows(context, receiving_manager, effects);
            return Ok(());
        }

        self.build_queue_data.clear();
        context.construction_queue.clear();

        // Exact owner world: scan the production interface on this world's
        // object and fail closed when that object is absent. This replaces the
        // same object/module scan below for bound dual-world control bars;
        // ownerless harnesses keep the compatibility registry scan.
        if let Some(port) = self.control_bar_roster_port() {
            if let Some(scan) = port.control_bar_production_scan(producer_id) {
                for entry in scan.entries {
                    let mut cost = HashMap::new();
                    cost.insert("Supplies".to_string(), entry.cost);
                    let progress = entry.progress.clamp(0.0, 1.0);
                    context.construction_queue.push(ProductionItem {
                        template_name: entry.template_name.clone(),
                        production_type: Self::map_logic_production_type(entry.production_type),
                        progress,
                        cost,
                        build_time: entry.build_time as f32,
                    });
                    self.build_queue_data.push(BuildQueueEntry {
                        production_type: Self::map_logic_queue_type(entry.production_type),
                        production_id: entry.queue_index as u32,
                        upgrade_name: entry.template_name,
                    });
                }
                self.displayed_queue_count = if scan.has_production_interface {
                    context.construction_queue.len()
                } else {
                    0
                };
                self.leftover_bind_build_queue_windows(context, receiving_manager, effects);
                return Ok(());
            }
            // Bound-world fail-closed: a missing owner-world object must not be
            // satisfied by the process-active compatibility registry.
            self.displayed_queue_count = 0;
            self.leftover_bind_build_queue_windows(context, receiving_manager, effects);
            return Ok(());
        }

        let Some(obj_arc) = OBJECT_REGISTRY.get_object(producer_id) else {
            self.displayed_queue_count = 0;
            self.leftover_bind_build_queue_windows(context, receiving_manager, effects);
            return Ok(());
        };
        let Ok(obj) = obj_arc.read() else {
            self.displayed_queue_count = 0;
            self.leftover_bind_build_queue_windows(context, receiving_manager, effects);
            return Ok(());
        };

        let mut found_pu = false;
        for mut module in obj.get_behavior_modules() {
            if let Ok(mut guard) = module.access() {
                if let Some(pu) = guard.get_production_update_interface() {
                    found_pu = true;
                    for entry in pu.get_queue_entries() {
                        let mut cost = HashMap::new();
                        cost.insert("Supplies".to_string(), entry.cost);
                        let progress = entry.progress().clamp(0.0, 1.0);
                        context.construction_queue.push(ProductionItem {
                            template_name: entry.template_name.clone(),
                            production_type: Self::map_logic_production_type(entry.production_type),
                            progress,
                            cost,
                            build_time: entry.build_time as f32,
                        });
                        self.build_queue_data.push(BuildQueueEntry {
                            production_type: Self::map_logic_queue_type(entry.production_type),
                            production_id: entry.queue_index as u32,
                            upgrade_name: entry.template_name,
                        });
                    }
                    break;
                }
            }
        }

        if !found_pu {
            self.displayed_queue_count = 0;
        } else {
            self.displayed_queue_count = context.construction_queue.len();
        }
        self.leftover_bind_build_queue_windows(context, receiving_manager, effects);
        Ok(())
    }

    /// C++ ControlBarCommand.cpp:561-665 — bind ButtonQueueNN cancel cameos.
    fn leftover_bind_build_queue_windows(
        &self,
        context: &ControlBarContext,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) {
        for i in 0..MAX_BUILD_QUEUE_BUTTONS {
            leftover_ensure_named_window(
                &format!("ControlBar.wnd:ButtonQueue{:02}", i + 1),
                receiving_manager,
                effects,
            );
        }
        (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
            for i in 0..MAX_BUILD_QUEUE_BUTTONS {
                let name = format!("ControlBar.wnd:ButtonQueue{:02}", i + 1);
                let Some(win) = receiving_manager.find_window_by_name(&name) else {
                    continue;
                };
                {
                    let mut window = win.borrow_mut();
                    if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                        window.widget_mut()
                    {
                        button.set_text("");
                        button.clear_clock();
                    }
                }
                let Some(entry) = self.build_queue_data.get(i) else {
                    let mut window = win.borrow_mut();
                    let _ = window.enable(false);
                    window.clear_status(crate::gui::game_window::WindowStatus::USE_OVERLAY_STATES);
                    let _ = window.clear_enabled_image(0);
                    window.user_data = None;
                    if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                        window.widget_mut()
                    {
                        button.set_overlay_image(None::<String>);
                    }
                    continue;
                };
                let cancel_name = match entry.production_type {
                    QueueProductionType::Upgrade => "Command_CancelUpgradeCreate",
                    _ => "Command_CancelUnitCreate",
                };
                let mut cmd = self.leftover_command_button_by_name(cancel_name)
                    .or_else(|| self.leftover_lookup_command_button(cancel_name))
                    .unwrap_or_else(|| {
                        let mut fallback = CommandButton::default();
                        fallback.command_name = cancel_name.to_string();
                        fallback.command_type = match entry.production_type {
                            QueueProductionType::Upgrade => CommandType::CancelUpgrade,
                            _ => CommandType::CancelUnitCreate,
                        };
                        fallback
                    });
                cmd.purchase_cost
                    .insert("production_id".to_string(), entry.production_id as i32);
                let slot_template = if entry.production_type != QueueProductionType::Upgrade {
                    Some(leftover_queue_slot_template(self, context, i))
                } else {
                    None
                };
                cmd.button_image =
                    leftover_queue_slot_image(self, context, i, slot_template.as_deref());
                if let Some(template) = slot_template.as_deref() {
                    cmd.overlay_image = leftover_calculate_veterancy_overlay_for_thing(template);
                }
                let mapped_image = if cmd.button_image.is_empty() {
                    None
                } else {
                    leftover_mapped_image(&cmd.button_image)
                        .or_else(|| receiving_manager.win_find_image(&cmd.button_image))
                };
                {
                    let mut window = win.borrow_mut();
                    if let Some(image) = mapped_image {
                        let _ = window.set_enabled_image(0, image);
                        window.set_status(crate::gui::game_window::WindowStatus::IMAGE);
                    } else {
                        let _ = window.clear_enabled_image(0);
                    }
                    if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                        window.widget_mut()
                    {
                        button.set_overlay_image(cmd.overlay_image.clone());
                    }
                    window.set_user_data(cmd);
                    let _ = window.enable(true);
                    window.set_status(crate::gui::game_window::WindowStatus::USE_OVERLAY_STATES);
                }
            }
        })(receiving_manager);
    }

    // ---------------------------------------------------------------------------
    // Command processing (click dispatch)
    // C++ ControlBar.cpp:2071-2090
    // ---------------------------------------------------------------------------

    /// C++ ControlBar::processContextSensitiveButtonClick → processCommandUI.
    pub fn process_context_sensitive_button_click(
        &mut self,
        click: crate::helpers::LiveControlBarClick,
        window_manager_owner: &crate::gui::window_manager::WindowManagerOwner,
        emitted_messages: &mut Vec<crate::message_stream::game_message::GameMessage>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
    ) -> bool {
        let resolved = (|manager: &crate::gui::window_manager::WindowManager| {
            let Some(target) = click.target.as_ref().and_then(std::rc::Weak::upgrade) else {
                return None;
            };
            let Some(registered) =
                manager.get_window_by_id(click.control_id as crate::gui::WindowId)
            else {
                return None;
            };
            if !std::rc::Rc::ptr_eq(&target, &registered) {
                return None;
            }
            let window = registered.borrow();
            if window
                .get_status()
                .contains(crate::gui::WindowStatus::DESTROYED)
            {
                return None;
            }
            let command_name = window
                .get_user_data::<CommandButton>()
                .map(|button| button.command_name.clone())
                .or_else(|| window.get_user_data::<String>().cloned())
                .or_else(|| {
                    window
                        .get_user_data::<IniCommandButton>()
                        .map(|button| button.name.clone())
                });
            let bound_button = window
                .get_user_data::<CommandButton>()
                .cloned()
                .or_else(|| {
                    window
                        .get_user_data::<IniCommandButton>()
                        .map(Self::command_from_definition)
                });
            Some((window.get_name().to_owned(), command_name, bound_button))
        })(receiving_manager);
        let Some((target_name, command_name, bound_button)) = resolved else {
            return true;
        };
        let queue_slot = target_name
            .strip_prefix("ControlBar.wnd:ButtonQueue")
            .and_then(|suffix| suffix.parse::<usize>().ok())
            .and_then(|slot| slot.checked_sub(1));
        if let Some(i) = queue_slot {
            if i < self.build_queue_data.len() {
                {
                    let ctx = &self.context;
                    let _ = self.cancel_build_queue_item(
                        i,
                        &ctx,
                        emitted_messages,
                        ui,
                        click.input_provenance,
                    );
                }
            }
            return true;
        }
        let Some(command_name) = command_name.filter(|name| !name.is_empty()) else {
            return true;
        };
        let slot = target_name
            .strip_prefix("ControlBar.wnd:ButtonCommand")
            .and_then(|suffix| suffix.parse::<usize>().ok())
            .and_then(|slot| slot.checked_sub(1));
        let slot_button = slot.and_then(|i| self.context.available_commands.get(i).cloned());
        if command_name.eq_ignore_ascii_case("Command_StructureExit")
            || slot_button
                .as_ref()
                .is_some_and(|button| button.command_type == CommandType::Exit)
        {
            let occupant = slot.and_then(|i| self.context.contain_data.get(i).copied().flatten());
            let Some(occupant) = occupant else {
                return true;
            };
            if let Some(i) = slot {
                let button = self.context.available_commands.get(i).cloned();
                if let Some(mut button) = button {
                    button.exit_object_id = Some(occupant);
                    {
                        let ctx = &self.context;
                        let _ = self.execute_command(
                            &button,
                            CommandSourceType::FromUser,
                            &ctx,
                            emitted_messages,
                            ui,
                            click.input_provenance,
                        );
                    }
                    return true;
                }
            }
        }
        // C++ GadgetButtonGetData is the actual immutable definition attached
        // to this validated source. A current context entry/availability still wins.
        if self
            .context
            .available_commands
            .iter()
            .any(|button| button.command_name == command_name)
        {
            let _ = self.process_command(
                &command_name,
                CommandSourceType::FromUser,
                emitted_messages,
                ui,
                click.input_provenance,
            );
        } else if let Some(button) = bound_button {
            let _ = self.execute_command(
                &button,
                CommandSourceType::FromUser,
                &self.context,
                emitted_messages,
                ui,
                click.input_provenance,
            );
        } else if !super::host_control_bar_bridge_enabled(ui) {
            // Standalone Core retains its separate authored-catalog route.
            let _ = self.process_command(
                &command_name,
                CommandSourceType::FromUser,
                emitted_messages,
                ui,
                click.input_provenance,
            );
        }
        true
    }

    pub fn process_command(
        &mut self,
        command_name: &str,
        source: CommandSourceType,
        emitted_messages: &mut Vec<crate::message_stream::game_message::GameMessage>,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
        input_provenance: super::HostControlBarInputProvenance,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        let context = &self.context;

        if let Some(button) = context
            .available_commands
            .iter()
            .find(|b| b.command_name == command_name)
        {
            let enabled = self
                .button_states
                .get(&button.command_name)
                .map(|s| s.enabled)
                .unwrap_or(false);

            if !enabled {
                return Ok(false);
            }

            self.execute_command(
                button,
                source,
                &context,
                emitted_messages,
                ui,
                input_provenance,
            )?;
            Ok(true)
        } else if let Some(button) = if super::host_control_bar_bridge_enabled(ui) {
            None
        } else {
            self.leftover_lookup_command_button(command_name)
        } {
            // C++ processCommandUI uses GadgetButtonGetData (setControlCommand).
            // Purchase-science cameos are not in the 14-slot available_commands.
            self.execute_command(
                &button,
                source,
                &context,
                emitted_messages,
                ui,
                input_provenance,
            )?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn execute_command(
        &self,
        button: &CommandButton,
        source: CommandSourceType,
        context: &ControlBarContext,
        emitted_messages: &mut Vec<crate::message_stream::game_message::GameMessage>,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
        input_provenance: super::HostControlBarInputProvenance,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // C++ processCommandUI plays UnitSpecificSound before dispatch.
        let exact_sound_player = self
            .control_bar_roster_port()
            .map(|port| port.local_player_index());
        crate::gui::control_bar::commands::play_command_button_unit_specific_sound(
            button,
            ui.the_audio().as_ref(),
            exact_sound_player,
        );

        // Main owns the authoritative Rust simulation.  When it has explicitly
        // enabled the bridge, do not also route this click through the legacy
        // GameLogic globals: that would make one HUD action mutate two worlds.
        if self.publish_host_command_if_enabled(button, source, context, ui, input_provenance) {
            return Ok(());
        }

        if Self::command_needs_target(button.options) {
            self.enter_targeting_mode(button, context, emitted_messages, ui)?;
            return Ok(());
        }

        if button.command_type == CommandType::PurchaseScience {
            self.execute_purchase_science(button, context, ui)?;
            return Ok(());
        }

        if button.command_type == CommandType::MetaSelectMatchingUnits {
            self.select_all_units_of_type(button, context, emitted_messages)?;
            return Ok(());
        }

        if !button.upgrade.is_empty() {
            self.execute_upgrade_command(button, context, source)?;
            return Ok(());
        }

        if !button.object.is_empty() {
            self.execute_production_command(button, context, source, emitted_messages)?;
        } else if !button.special_power.is_empty() {
            self.execute_special_power_command(button, context, source, emitted_messages)?;
        } else {
            self.execute_direct_command(button, context, source, emitted_messages)?;
        }

        Ok(())
    }
}

/// C++ ControlBarCommand.cpp:1064-1070 — these types stay evaluable while disabled.
fn command_evaluable_when_disabled(cmd_type: CommandType) -> bool {
    matches!(
        cmd_type,
        CommandType::Sell
            | CommandType::Evacuate
            | CommandType::Exit
            | CommandType::RemoveBeacon
            | CommandType::SetRallyPoint
            | CommandType::DoStop
            | CommandType::SwitchWeapons
    )
}

/// C++ ControlBarCommand.cpp:1051-1058 — sole DISABLED_UNDERPOWERED + IGNORES_UNDERPOWERED.
fn leftover_ignores_underpowered_clears_disabled(
    options: u32,
    flags: game_engine::common::thing::update_module::DisabledMaskType,
) -> bool {
    (options & CommandOption::IgnoresUnderpowered as u32) != 0
        && flags.test(game_engine::common::thing::update_module::DisabledType::DisabledUnderpowered)
        && flags.bits().count_ones() == 1
}

fn leftover_production_count(obj: &gamelogic::object::Object) -> Option<usize> {
    let mut behavior = obj.get_production_update_interface()?;
    let mut guard = behavior.access().ok()?;
    let pu = guard.get_production_update_interface()?;
    Some(pu.get_queue_size())
}

/// C++ `GUI_COMMAND_OBJECT_UPGRADE` vs `PLAYER_UPGRADE`.
fn leftover_is_object_upgrade_command(bar: &ControlBar, command: &CommandButton) -> bool {
    if command.gui_command.eq_ignore_ascii_case("OBJECT_UPGRADE") {
        return true;
    }
    if command.gui_command.eq_ignore_ascii_case("PLAYER_UPGRADE") {
        return false;
    }
    bar.receiving_upgrade_catalog
        .as_ref()
        .and_then(|center| center.find_upgrade(command.upgrade.as_str()))
        .is_some_and(|template| {
            template.get_upgrade_type() == UpgradeType::Object
        })
}

fn leftover_production_update_present(obj: &gamelogic::object::Object) -> bool {
    leftover_production_count(obj).is_some()
}

fn leftover_upgrade_in_queue(obj: &gamelogic::object::Object, upgrade_name: &str) -> bool {
    let Some(mut behavior) = obj.get_production_update_interface() else {
        return false;
    };
    let Ok(mut guard) = behavior.access() else {
        return false;
    };
    let Some(pu) = guard.get_production_update_interface() else {
        return false;
    };
    pu.is_upgrade_in_queue(upgrade_name)
}

type LogicPlayerArc = Arc<std::sync::RwLock<gamelogic::player::Player>>;
type CachedLogicPlayer = Option<Option<LogicPlayerArc>>;

/// Compatibility lookup for the active player's `Arc` on ownerless paths.
/// Always drops the player-list read guard before callers lock the player.
fn leftover_logic_player_arc(player_id: u32) -> Option<LogicPlayerArc> {
    logic_player_list()
        .read()
        .ok()
        .and_then(|list| list.get_player(player_id as PlayerIndex).cloned())
}

/// Compatibility lookup for the active local player's `Arc` on ownerless paths.
/// Always drops the player-list read guard before callers lock the player.
fn leftover_local_player_arc() -> Option<LogicPlayerArc> {
    logic_player_list()
        .read()
        .ok()
        .and_then(|list| list.get_local_player().cloned())
}

fn leftover_can_afford_purchase_cost_cached(
    command: &CommandButton,
    player_id: u32,
    cached_player: &mut CachedLogicPlayer,
) -> bool {
    if command.purchase_cost.is_empty() {
        return true;
    }
    let Some(player_arc) = cached_player
        .get_or_insert_with(|| leftover_logic_player_arc(player_id))
        .as_ref()
    else {
        return true;
    };
    let Ok(player) = player_arc.read() else {
        return true;
    };
    !command.purchase_cost.iter().any(|(resource, cost)| {
        *cost > 0
            && (resource.eq_ignore_ascii_case("cash") || resource.eq_ignore_ascii_case("money"))
            && !player.get_money().can_afford(*cost)
    })
}

/// C++ ControlBarCommand.cpp:1204-1264.
fn leftover_queue_upgrade_availability(
    bar: &ControlBar,
    command: &CommandButton,
    obj: &gamelogic::object::Object,
    player_id: u32,
    queue_maxed: bool,
    cached_player: &mut CachedLogicPlayer,
) -> Result<CommandAvailability, Box<dyn std::error::Error>> {
    if queue_maxed {
        return Ok(CommandAvailability::Restricted);
    }
    let is_object = leftover_is_object_upgrade_command(bar, command);
    if is_object && !leftover_production_update_present(obj) {
        return Ok(CommandAvailability::Restricted);
    }
    let Some(player_arc) = cached_player
        .get_or_insert_with(|| leftover_logic_player_arc(player_id))
        .as_ref()
    else {
        return Ok(CommandAvailability::Available);
    };
    let Ok(player) = player_arc.read() else {
        return Ok(CommandAvailability::Available);
    };
    let Some(catalog) = bar.receiving_upgrade_catalog.as_ref() else {
        return Ok(CommandAvailability::Restricted);
    };
    let Some(template) = catalog.find_upgrade(command.upgrade.as_str()) else {
        return Ok(CommandAvailability::Restricted);
    };
    if is_object {
        if obj.has_upgrade(&template)
            || leftover_upgrade_in_queue(obj, template.get_name().as_str())
            || !obj.affected_by_upgrade(&template)
        {
            return Ok(CommandAvailability::CantAfford);
        }
    } else if player.has_upgrade_complete(&template) || player.has_upgrade_in_production(&template)
    {
        return Ok(CommandAvailability::CantAfford);
    }
    // C++ UpgradeCenter::canAffordUpgrade with displayReason = false.
    if player.get_money().get_money() < template.get_cost() {
        return Ok(CommandAvailability::Restricted);
    }
    for science in &command.sciences_ids {
        if !player.has_science(*science) {
            return Ok(CommandAvailability::Restricted);
        }
    }
    Ok(CommandAvailability::Available)
}

fn leftover_queue_slot_image(
    bar: &ControlBar,
    context: &ControlBarContext,
    index: usize,
    precomputed_template: Option<&str>,
) -> String {
    let Some(entry) = bar.build_queue_data.get(index) else {
        return String::new();
    };
    if entry.production_type == QueueProductionType::Upgrade && !entry.upgrade_name.is_empty() {
        return resolve_upgrade_cameo_button_image(
            &entry.upgrade_name,
            Some(&context.available_commands),
            bar.receiving_upgrade_catalog.as_ref(),
            bar.receiving_upgrade_actions.as_deref(),
            bar.command_definitions.as_ref(),
        );
    }
    let owned_template;
    let template = match precomputed_template {
        Some(template) => template,
        None => {
            owned_template = leftover_queue_slot_template(bar, context, index);
            owned_template.as_str()
        }
    };
    if bar.presentation_selected_context.is_some() {
        return bar
            .presentation_production_images
            .get(template)
            .cloned()
            .unwrap_or_default();
    }
    leftover_thing_button_image(template)
}

fn leftover_thing_button_image(template_name: &str) -> String {
    if template_name.is_empty() {
        return String::new();
    }
    let Ok(factory) = game_engine::common::thing::thing_factory::get_thing_factory() else {
        return String::new();
    };
    let Some(factory) = factory.as_ref() else {
        return String::new();
    };
    factory
        .find_template(template_name, false)
        .and_then(|tmpl| tmpl.get_button_image().cloned())
        .map(|image| image.name)
        .filter(|name| !name.is_empty())
        .unwrap_or_default()
}

fn leftover_queue_slot_template(
    bar: &ControlBar,
    context: &ControlBarContext,
    index: usize,
) -> String {
    if let Some(entry) = bar.build_queue_data.get(index) {
        if !entry.upgrade_name.is_empty() {
            return entry.upgrade_name.clone();
        }
    }
    if let Some(item) = context.construction_queue.get(index) {
        if !item.template_name.is_empty() {
            return item.template_name.clone();
        }
    }
    if index == 0 {
        if let Some(tmpl) = bar.portrait_state.production_template.clone() {
            return tmpl;
        }
    }
    String::new()
}

/// C++ ControlBarCommand.cpp:893-947 calculateVeterancyOverlayForThing.
fn leftover_calculate_veterancy_overlay_for_thing(template_name: &str) -> Option<String> {
    if template_name.is_empty() {
        return None;
    }
    let Ok(factory) = game_engine::common::thing::thing_factory::get_thing_factory() else {
        return None;
    };
    let factory = factory.as_ref()?;
    let tmpl = factory.find_template(template_name, false)?;
    let mut level = generals_sim::object::VeterancyLevel::Regular;
    let mut local_player: CachedLogicPlayer = None;
    let mut player_has_science = |science: ScienceType| -> bool {
        if science == SCIENCE_INVALID {
            return true;
        }
        local_player
            .get_or_insert_with(leftover_local_player_arc)
            .as_ref()
            .and_then(|arc| arc.read().ok().map(|player| player.has_science(science)))
            .unwrap_or(false)
    };
    for entry in tmpl.get_behavior_module_info().iter() {
        if entry.name.as_str() != "VeterancyGainCreate" {
            continue;
        }
        let module_data = entry.data.read();
        if let Some(data) = module_data
            .as_any()
            .downcast_ref::<gamelogic::object::create::VeterancyGainCreateModuleData>(
        ) {
            if player_has_science(data.science_required)
                && (data.starting_level as i32) > (level as i32)
            {
                level = match data.starting_level as i32 {
                    1 => generals_sim::object::VeterancyLevel::Veteran,
                    2 => generals_sim::object::VeterancyLevel::Elite,
                    3 => generals_sim::object::VeterancyLevel::Heroic,
                    _ => level,
                };
            }
            continue;
        }
        let starting = module_data
            .get_ini_field("StartingLevel")
            .unwrap_or("")
            .to_ascii_uppercase();
        let science_name = module_data.get_ini_field("ScienceRequired").unwrap_or("");
        let science = if science_name.is_empty() {
            SCIENCE_INVALID
        } else {
            get_science_store()
                .map(|store| store.get_science_from_internal_name(science_name))
                .unwrap_or(SCIENCE_INVALID)
        };
        if !player_has_science(science) {
            continue;
        }
        let parsed = match starting.as_str() {
            "VETERAN" | "LEVEL_VETERAN" => generals_sim::object::VeterancyLevel::Veteran,
            "ELITE" | "LEVEL_ELITE" => generals_sim::object::VeterancyLevel::Elite,
            "HEROIC" | "LEVEL_HEROIC" => generals_sim::object::VeterancyLevel::Heroic,
            _ => continue,
        };
        if parsed > level {
            level = parsed;
        }
    }
    match level {
        generals_sim::object::VeterancyLevel::Veteran => Some("SSChevron1L".to_string()),
        generals_sim::object::VeterancyLevel::Elite => Some("SSChevron2L".to_string()),
        generals_sim::object::VeterancyLevel::Heroic => Some("SSChevron3L".to_string()),
        _ => None,
    }
}

fn leftover_rappeller_count(obj: &gamelogic::object::Object) -> usize {
    let Some(contain) = obj.get_contain() else {
        return 0;
    };
    let Ok(guard) = contain.lock() else {
        return 0;
    };
    let ids: Vec<_> = guard.get_contained_objects().into_owned();
    drop(guard);
    ids.into_iter()
        .filter(|&id| {
            let Some(arc) = OBJECT_REGISTRY.get_object(id) else {
                return false;
            };
            let Ok(inner) = arc.read() else {
                return false;
            };
            inner.is_kind_of(KindOf::CanRappel)
        })
        .count()
}

fn leftover_is_hacking_packing_or_unpacking(obj: &gamelogic::object::Object) -> bool {
    let Some(ai) = obj.get_ai() else {
        return false;
    };
    let Ok(mut guard) = ai.lock() else {
        return false;
    };
    let Some(hack) = guard.get_hack_internet_ai_update_interface() else {
        return false;
    };
    hack.is_hacking_packing_or_unpacking()
}

/// C++ ControlBarCommand.cpp:1112-1122 / 1170-1178 — BSTATUS_NO / ONLY_BY_AI hide.
fn leftover_buildable_hidden_cached(
    command: &CommandButton,
    player_id: u32,
    cached_player: &mut CachedLogicPlayer,
) -> Option<CommandAvailability> {
    if !matches!(
        command.command_type,
        CommandType::DozerConstruct | CommandType::QueueUnitCreate
    ) {
        return None;
    }
    if command.object.is_empty() {
        return None;
    }
    let template = game_engine::common::thing::template_lookup::find_template_or_initialize(
        command.object.as_str(),
    )?;
    let hide = match template.get_buildable() {
        game_engine::common::thing::BuildableStatus::No => true,
        game_engine::common::thing::BuildableStatus::OnlyByAi => {
            let player_arc = cached_player
                .get_or_insert_with(|| leftover_logic_player_arc(player_id))
                .as_ref();
            !leftover_player_arc_is_computer(player_arc)
        }
        _ => false,
    };
    hide.then_some(CommandAvailability::Hidden)
}

fn leftover_buildable_hidden(
    command: &CommandButton,
    player_id: u32,
) -> Option<CommandAvailability> {
    let mut cached_player: CachedLogicPlayer = None;
    leftover_buildable_hidden_cached(command, player_id, &mut cached_player)
}

fn leftover_player_arc_is_computer(player_arc: Option<&LogicPlayerArc>) -> bool {
    player_arc
        .and_then(|arc| arc.read().ok())
        .is_some_and(|player| player.get_player_type() == gamelogic::player::PlayerType::Computer)
}

fn leftover_presentation_command_set_hidden(bar: &ControlBar) -> bool {
    let residual = &bar.presentation_availability;
    residual.script_disabled || residual.script_unpowered || residual.unmanned
}

fn leftover_presentation_upgrade_matches(list: &[String], upgrade: &str) -> bool {
    if upgrade.is_empty() {
        return false;
    }
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect::<String>()
    };
    let u = norm(upgrade);
    list.iter().any(|owned| {
        let n = norm(owned);
        n == u || n.contains(&u) || u.contains(&n)
    })
}

fn leftover_presentation_upgrade_key(command: &CommandButton) -> String {
    if !command.upgrade.is_empty() {
        return command.upgrade.clone();
    }
    command
        .command_name
        .trim_start_matches("Command_")
        .trim_start_matches("command_")
        .to_string()
}

/// C++ ControlBarCommand.cpp:1204-1264 on the live-host presentation path.
fn leftover_presentation_queue_upgrade_availability(
    bar: &ControlBar,
    command: &CommandButton,
) -> Option<CommandAvailability> {
    if command.command_type != CommandType::QueueUpgrade {
        return None;
    }
    if bar.build_queue_data.len() == MAX_BUILD_QUEUE_BUTTONS {
        return Some(CommandAvailability::Restricted);
    }
    let key = leftover_presentation_upgrade_key(command);
    let residual = &bar.presentation_availability;
    let queued = leftover_presentation_upgrade_matches(&bar.presentation_queued_upgrades, &key);
    let object_upgrade = if bar.presentation_selected_context.is_some() {
        command.gui_command.eq_ignore_ascii_case("OBJECT_UPGRADE")
    } else {
        leftover_is_object_upgrade_command(bar, command)
    };
    if object_upgrade {
        let has = leftover_presentation_upgrade_matches(&residual.object_applied_upgrades, &key);
        let unaffected =
            leftover_presentation_upgrade_matches(&residual.object_unaffected_upgrades, &key);
        if has || queued || unaffected {
            return Some(CommandAvailability::CantAfford);
        }
    } else if leftover_presentation_upgrade_matches(&residual.player_completed_upgrades, &key)
        || queued
    {
        return Some(CommandAvailability::CantAfford);
    }
    let mut local_player: CachedLogicPlayer = None;
    for science in &command.sciences_ids {
        if *science == SCIENCE_INVALID {
            continue;
        }
        let leftover_has = if bar.presentation_science_ids.is_some() {
            None
        } else {
            local_player
                .get_or_insert_with(leftover_local_player_arc)
                .as_ref()
                .and_then(|arc| arc.read().ok().map(|player| player.has_science(*science)))
        };
        let has =
            leftover_has.unwrap_or_else(|| bar.presentation_player_has_required_science(*science));
        if !has {
            return Some(CommandAvailability::Restricted);
        }
    }
    None
}

fn leftover_presentation_queue_or_drop_restricted(
    bar: &ControlBar,
    command: &CommandButton,
    entry: Option<&crate::presentation_translator_residual::TranslatorCatalogEntry>,
) -> bool {
    let queue_maxed = bar.build_queue_data.len() == MAX_BUILD_QUEUE_BUTTONS;
    if queue_maxed
        && matches!(
            command.command_type,
            CommandType::QueueUnitCreate | CommandType::QueueUpgrade
        )
    {
        return true;
    }
    if matches!(
        command.command_type,
        CommandType::CombatDropAtLocation | CommandType::CombatDropAtObject
    ) && entry
        .map(|e| e.rappeller_count as usize)
        .unwrap_or(bar.presentation_availability.rappeller_count)
        == 0
    {
        return true;
    }
    false
}

fn leftover_presentation_can_make_status(
    bar: &ControlBar,
    object_or_upgrade: &str,
    command_name: &str,
) -> Option<u32> {
    bar.presentation_can_make.iter().find_map(|(name, status)| {
        if name.eq_ignore_ascii_case(object_or_upgrade) {
            return Some(*status);
        }
        if !command_name.is_empty() {
            let construct = format!("Command_Construct{name}");
            if command_name.eq_ignore_ascii_case(&construct) {
                return Some(*status);
            }
        }
        None
    })
}

/// C++ CanMakeType ordinals (BuildAssistant.h).
const CANMAKE_OK: u32 = 0;

/// C++ ControlBarCommand.cpp:1185-1198 — canBuild / MAXED_OUT / PARKING / NO_MONEY
/// all return COMMAND_RESTRICTED (gray; CANT_AFFORD unused).
fn leftover_presentation_can_make_restricted(bar: &ControlBar, command: &CommandButton) -> bool {
    if !matches!(
        command.command_type,
        CommandType::DozerConstruct | CommandType::QueueUnitCreate | CommandType::QueueUpgrade
    ) {
        return false;
    }
    let key = if !command.object.is_empty() {
        command.object.as_str()
    } else {
        command.upgrade.as_str()
    };
    if let Some(status) = leftover_presentation_can_make_status(bar, key, &command.command_name) {
        if status != CANMAKE_OK {
            return true;
        }
    }
    leftover_presentation_money_restricted(bar, command)
}

fn leftover_presentation_money_restricted(bar: &ControlBar, command: &CommandButton) -> bool {
    let money = bar.presentation_money.unwrap_or(bar.last_displayed_money);
    if money < 0 {
        return false;
    }
    for (resource, cost) in &command.purchase_cost {
        if *cost > 0
            && (resource.eq_ignore_ascii_case("cash") || resource.eq_ignore_ascii_case("money"))
            && money < *cost
        {
            return true;
        }
    }
    if bar.presentation_selected_context.is_none()
        && command.purchase_cost.is_empty()
        && !command.object.is_empty()
    {
        if let Some(template) = game_engine::common::thing::template_lookup::find_template_or_initialize(
            command.object.as_str(),
        ) {
            let cost = template.get_build_cost() as i32;
            if cost > 0 && money < cost {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod command_availability_window_tests {
    use super::*;

    fn button(command_type: CommandType) -> CommandButton {
        let mut button = CommandButton::default();
        button.command_type = command_type;
        button.command_name = "Command_Test".to_string();
        button
    }

    #[test]
    fn ready_clock_types_match_cpp_special_fire_overcharge_switch() {
        crate::test_support::ensure_ambient_host();
        assert!(ControlBar::command_uses_ready_clock(&button(
            CommandType::FireWeapon
        )));
        assert!(ControlBar::command_uses_ready_clock(&button(
            CommandType::DoSpecialPower
        )));
        assert!(ControlBar::command_uses_ready_clock(&button(
            CommandType::ToggleOvercharge
        )));
        assert!(ControlBar::command_uses_ready_clock(&button(
            CommandType::SwitchWeapons
        )));
        assert!(!ControlBar::command_uses_ready_clock(&button(
            CommandType::Sell
        )));
        assert!(!ControlBar::command_uses_ready_clock(&button(
            CommandType::DozerConstruct
        )));
    }

    #[test]
    fn queue_upgrade_gui_command_splits_player_and_object() {
        crate::test_support::ensure_ambient_host();
        let mut object = button(CommandType::QueueUpgrade);
        object.gui_command = "OBJECT_UPGRADE".to_string();
        assert!(leftover_is_object_upgrade_command(
            &ControlBar::new(),
            &object
        ));
        let mut player = button(CommandType::QueueUpgrade);
        player.gui_command = "PLAYER_UPGRADE".to_string();
        assert!(!leftover_is_object_upgrade_command(
            &ControlBar::new(),
            &player
        ));
    }

    #[test]
    fn queue_upgrade_uses_each_receiving_catalog_for_upgrade_type() {
        crate::test_support::ensure_ambient_host();
        let name = "Upgrade_Veterancy_VETERAN";
        let mut object_catalog = UpgradeCenter::new();
        object_catalog.init();
        let mut player_catalog = UpgradeCenter::new();
        player_catalog.new_upgrade(name.into());
        let mut object_bar = ControlBar::new();
        let mut player_bar = ControlBar::new();
        object_bar.set_receiving_upgrade_definitions(&object_catalog, None);
        player_bar.set_receiving_upgrade_definitions(&player_catalog, None);
        object_bar
            .presentation_availability
            .object_applied_upgrades
            .push(name.into());
        player_bar
            .presentation_availability
            .object_applied_upgrades
            .push(name.into());
        let mut command = button(CommandType::QueueUpgrade);
        command.upgrade = name.into();
        command.gui_command.clear();
        assert_eq!(
            leftover_presentation_queue_upgrade_availability(&object_bar, &command),
            Some(CommandAvailability::CantAfford)
        );
        assert_eq!(
            leftover_presentation_queue_upgrade_availability(&player_bar, &command),
            None
        );
    }

    #[test]
    fn disabled_exceptions_include_beacon_delete_and_rally() {
        crate::test_support::ensure_ambient_host();
        assert!(command_evaluable_when_disabled(CommandType::Sell));
        assert!(command_evaluable_when_disabled(CommandType::Evacuate));
        assert!(command_evaluable_when_disabled(CommandType::Exit));
        assert!(command_evaluable_when_disabled(CommandType::RemoveBeacon));
        assert!(command_evaluable_when_disabled(CommandType::SetRallyPoint));
        assert!(command_evaluable_when_disabled(CommandType::DoStop));
        assert!(command_evaluable_when_disabled(CommandType::SwitchWeapons));
        assert!(!command_evaluable_when_disabled(
            CommandType::DoSpecialPower
        ));
        assert!(!command_evaluable_when_disabled(
            CommandType::QueueUnitCreate
        ));
    }

    #[test]
    fn ignores_underpowered_requires_sole_flag() {
        crate::test_support::ensure_ambient_host();
        use game_engine::common::thing::update_module::{DisabledMaskType, DisabledType};
        let opts = CommandOption::IgnoresUnderpowered as u32;
        let mut sole = DisabledMaskType::none();
        sole.set_disabled(DisabledType::DisabledUnderpowered);
        assert!(leftover_ignores_underpowered_clears_disabled(opts, sole));
        let mut stacked = sole;
        stacked.set_disabled(DisabledType::DisabledEmp);
        assert!(!leftover_ignores_underpowered_clears_disabled(
            opts, stacked
        ));
        assert!(!leftover_ignores_underpowered_clears_disabled(0, sole));
    }

    #[test]
    fn presentation_can_make_no_money_and_maxed_are_restricted() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        bar.apply_presentation_can_make(&[
            ("AmericaInfantryRanger".to_string(), 2), // CANMAKE_NO_MONEY
            ("AmericaInfantryColonelBurton".to_string(), 6), // CANMAKE_MAXED_OUT
            ("AmericaVehicleDozer".to_string(), 0),
        ]);
        let mut ranger = button(CommandType::QueueUnitCreate);
        ranger.object = "AmericaInfantryRanger".to_string();
        assert!(leftover_presentation_can_make_restricted(&bar, &ranger));
        let mut burton = button(CommandType::QueueUnitCreate);
        burton.object = "AmericaInfantryColonelBurton".to_string();
        assert!(leftover_presentation_can_make_restricted(&bar, &burton));
        let mut dozer = button(CommandType::QueueUnitCreate);
        dozer.object = "AmericaVehicleDozer".to_string();
        assert!(!leftover_presentation_can_make_restricted(&bar, &dozer));
        let sell = button(CommandType::Sell);
        assert!(!leftover_presentation_can_make_restricted(&bar, &sell));
    }

    #[test]
    fn presentation_can_make_matches_construct_command_name() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        bar.apply_presentation_can_make(&[("AmericaPowerPlant".to_string(), 2)]);
        let mut btn = button(CommandType::DozerConstruct);
        btn.command_name = "Command_ConstructAmericaPowerPlant".to_string();
        assert!(leftover_presentation_can_make_restricted(&bar, &btn));
        btn.object = "AmericaPowerPlant".to_string();
        assert!(leftover_presentation_can_make_restricted(&bar, &btn));
        bar.apply_presentation_can_make(&[("AmericaPowerPlant".to_string(), 0)]);
        assert!(!leftover_presentation_can_make_restricted(&bar, &btn));
    }

    #[test]
    fn presentation_money_fallback_grays_unaffordable_cameo() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        bar.apply_presentation_money(100);
        let mut btn = button(CommandType::QueueUnitCreate);
        btn.object = "AmericaTankCrusader".to_string();
        btn.purchase_cost.insert("Cash".to_string(), 900);
        assert!(leftover_presentation_can_make_restricted(&bar, &btn));
        bar.apply_presentation_money(1000);
        assert!(!leftover_presentation_can_make_restricted(&bar, &btn));
    }

    #[test]
    fn presentation_object_upgrade_owned_or_unaffected_is_cant_afford() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        bar.apply_presentation_availability(PresentationAvailabilityResidual {
            object_applied_upgrades: vec!["Upgrade_AmericaRangerFlashBangGrenade".into()],
            object_unaffected_upgrades: vec!["Upgrade_AmericaRangerCaptureBuilding".into()],
            ..Default::default()
        });
        let mut owned = button(CommandType::QueueUpgrade);
        owned.gui_command = "OBJECT_UPGRADE".to_string();
        owned.upgrade = "Upgrade_AmericaRangerFlashBangGrenade".to_string();
        assert_eq!(
            leftover_presentation_queue_upgrade_availability(&bar, &owned),
            Some(CommandAvailability::CantAfford)
        );
        let mut unaff = button(CommandType::QueueUpgrade);
        unaff.gui_command = "OBJECT_UPGRADE".to_string();
        unaff.upgrade = "Upgrade_AmericaRangerCaptureBuilding".to_string();
        assert_eq!(
            leftover_presentation_queue_upgrade_availability(&bar, &unaff),
            Some(CommandAvailability::CantAfford)
        );
        let mut fresh = button(CommandType::QueueUpgrade);
        fresh.gui_command = "OBJECT_UPGRADE".to_string();
        fresh.upgrade = "Upgrade_AmericaTOWMissile".to_string();
        assert_eq!(
            leftover_presentation_queue_upgrade_availability(&bar, &fresh),
            None
        );
    }

    #[test]
    fn presentation_player_upgrade_complete_is_cant_afford() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        bar.apply_presentation_availability(PresentationAvailabilityResidual {
            player_completed_upgrades: vec!["Upgrade_AmericaSupplyLines".into()],
            ..Default::default()
        });
        let mut btn = button(CommandType::QueueUpgrade);
        btn.gui_command = "PLAYER_UPGRADE".to_string();
        btn.upgrade = "Upgrade_AmericaSupplyLines".to_string();
        assert_eq!(
            leftover_presentation_queue_upgrade_availability(&bar, &btn),
            Some(CommandAvailability::CantAfford)
        );
    }

    #[test]
    fn presentation_script_disabled_and_unmanned_hide_command_set() {
        crate::test_support::ensure_ambient_host();
        let mut bar = ControlBar::new();
        assert!(!leftover_presentation_command_set_hidden(&bar));
        bar.apply_presentation_availability(PresentationAvailabilityResidual {
            script_disabled: true,
            ..Default::default()
        });
        assert!(leftover_presentation_command_set_hidden(&bar));
        bar.apply_presentation_availability(PresentationAvailabilityResidual {
            unmanned: true,
            ..Default::default()
        });
        assert!(leftover_presentation_command_set_hidden(&bar));
    }
}
