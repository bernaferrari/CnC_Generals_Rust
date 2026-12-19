// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

impl ControlBar {
    /// Send a real Control Bar command to Main's authoritative world when that
    /// world owns this UI.  The legacy queue remains untouched in this mode;
    /// it is intentionally still used when the bridge is disabled.
    fn publish_host_command_if_enabled(
        &self,
        button: &CommandButton,
        source: CommandSourceType,
        context: &ControlBarContext,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
        input_provenance: super::HostControlBarInputProvenance,
    ) -> bool {
        if !super::host_control_bar_bridge_enabled(ui) {
            return false;
        }

        let special_power_id = self.receiving_special_power_id(button);
        // Both C++ FIRE_WEAPON and SWITCH_WEAPON carry a concrete
        // WeaponSlotType in the CommandButton INI.  Do not fall back to a
        // default slot: Main must reject a missing/invalid payload rather
        // than changing a different weapon set.
        let weapon_slot = if matches!(
            button.command_type,
            CommandType::FireWeapon | CommandType::SwitchWeapons
        ) {
            Some(button.weapon_slot_number())
        } else {
            None
        };
        let request = super::host_request_from_button_with_weapon_slot(
            button,
            context,
            source,
            special_power_id,
            weapon_slot,
            Self::command_needs_target(button.options),
        );
        super::publish_host_control_bar_request(input_provenance, request, ui)
    }

    fn command_needs_target(options: u32) -> bool {
        let mut mask = CommandOption::NeedTargetEnemyObject as u32
            | CommandOption::NeedTargetNeutralObject as u32
            | CommandOption::NeedTargetAllyObject as u32
            | CommandOption::NeedTargetPos as u32
            | CommandOption::ContextmodeCommand as u32;
        #[cfg(feature = "allow_surrender")]
        {
            mask |= CommandOption::NeedTargetPrisoner as u32;
        }
        options & mask != 0
    }

    fn enter_targeting_mode(
        &self,
        button: &CommandButton,
        context: &ControlBarContext,
        emitted_messages: &mut Vec<crate::message_stream::game_message::GameMessage>,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let source_id = context.selected_objects.first().copied().unwrap_or(0);
        ui.place_build_available(None, None);
        ui.clear_pending_special_power();
        ui.set_force_attack_mode(false);
        ui.set_force_move_to_mode(false);
        ui.set_prefer_selection_mode(false);

        if (button.options & CommandOption::UsesMineClearingWeaponSet as u32) != 0 {
            emitted_messages.push(crate::message_stream::game_message::GameMessage::new(
                GameMessageType::SetMineClearingDetail(0),
            ));
        }

        if button.command_type == CommandType::DozerConstruct && !button.object.is_empty() {
            ui.place_build_available(Some(button.object.clone()), Some(source_id));
        }

        if let Some(power_id) = self.receiving_special_power_id(button) {
            ui.set_pending_special_power(power_id, button.options, source_id);
        }

        let pending_payload = if button.command_type == CommandType::FireWeapon {
            button.weapon_slot_number()
        } else {
            source_id
        };
        ui.set_pending_command_with_visual(
            button.command_type,
            button.options,
            pending_payload,
            button.cursor_name.clone(),
            button.invalid_cursor_name.clone(),
            button.radius_cursor_type.clone(),
        );

        if (button.options & CommandOption::NeedTargetEnemyObject as u32) != 0
            || (button.options & CommandOption::AttackObjectsPosition as u32) != 0
        {
            ui.set_force_attack_mode(true);
        }
        if (button.options & CommandOption::NeedTargetPos as u32) != 0 {
            ui.set_force_move_to_mode(true);
        }
        if (button.options
            & (CommandOption::NeedTargetAllyObject as u32
                | CommandOption::NeedTargetNeutralObject as u32))
            != 0
        {
            ui.set_prefer_selection_mode(true);
        }

        Ok(())
    }

    fn receiving_special_power_id(&self, button: &CommandButton) -> Option<u32> {
        if button.special_power.is_empty() {
            return None;
        }
        if let Some(actions) = &self.receiving_upgrade_actions {
            return actions
                .powers
                .find_template(&button.special_power)
                .map(|power| power.get_id());
        }
        // The template identity is catalog data. Resolve the same template
        // instance the legacy enriched button materialized, without consulting
        // that legacy CommandButton mirror.
        Self::catalog_special_power_template(&button.special_power)
            .map(|power| power.get_id())
    }

    /// Resolve an object template id in this bar's owning template namespace.
    /// The ownerless compatibility path keeps the legacy shared factory read.
    fn resolve_object_template_id(&self, template_name: &str) -> Option<u32> {
        if template_name.is_empty() {
            return None;
        }
        if let Some(world) = self
            .logic_world
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
        {
            return TheThingFactory::find_template_in(world.common().as_ref(), template_name)
                .map(|template| template.get_id());
        }
        TheThingFactory::find_template(template_name).map(|template| template.get_id())
    }

    fn execute_purchase_science(
        &self,
        button: &CommandButton,
        context: &ControlBarContext,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(store) = get_science_store() else {
            return Ok(());
        };
        let player_index: PlayerIndex = context.player_id as PlayerIndex;
        let player_arc = logic_player_list()
            .read()
            .ok()
            .and_then(|list| list.get_player(player_index).cloned());
        let Some(player_arc) = player_arc else {
            return Ok(());
        };
        let Ok(player) = player_arc.read() else {
            return Ok(());
        };

        let mut selected_science = SCIENCE_INVALID;
        for &science in &button.sciences_ids {
            if science == SCIENCE_INVALID {
                continue;
            }
            if !player.has_science(science)
                && store.player_has_prereqs_for_science(&*player, science)
                && store.get_science_purchase_cost(science) <= player.get_science_purchase_points()
            {
                selected_science = science;
                break;
            }
        }

        if selected_science == SCIENCE_INVALID {
            return Ok(());
        }

        let mut command = Command::new(CommandType::PurchaseScience);
        command.set_player_index(context.player_id as i32);
        command.append_integer_argument(selected_science);
        self.queue_command(context.player_id as i32, command)?;
        Ok(())
    }

    fn select_all_units_of_type(
        &self,
        button: &CommandButton,
        context: &ControlBarContext,
        emitted_messages: &mut Vec<crate::message_stream::game_message::GameMessage>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let template_name = if !button.object.is_empty() {
            Some(button.object.clone())
        } else {
            // The Object identity is authored CommandButton catalog data. This
            // fallback covers synthetic callers that built a sparse UI button;
            // it does not need the legacy enriched command-button mirror.
            self.command_definitions
                .as_ref()
                .and_then(|definitions| definitions.find_command_button(&button.command_name))
                .and_then(|definition| {
                    (!definition.object.is_empty()).then_some(definition.object)
                })
        };
        let Some(template_name) = template_name else {
            return Ok(());
        };

        // C++ ControlBarCommandProcessing.cpp:620-647 handles
        // GUI_COMMAND_SELECT_ALL_UNITS_OF_TYPE by iterating the local player's
        // team-member objects and accepting equivalent templates. A bound bar
        // performs that scan in its owning logic world; the legacy ambient
        // player/object lookup below remains only for ownerless harnesses.
        let mut matches: Vec<u32> = if let Some(port) = self.control_bar_roster_port() {
            port.local_player_object_ids_with_template(&template_name)
                .unwrap_or_default()
        } else {
            let template_id = gamelogic::helpers::TheThingFactory::find_template(
                template_name.as_str(),
            )
            .map(|template| template.get_id());
            let Some(template_id) = template_id else {
                return Ok(());
            };
            let player_index: PlayerIndex = context.player_id as PlayerIndex;
            let player_arc = logic_player_list()
                .read()
                .ok()
                .and_then(|list| list.get_player(player_index).cloned());
            let Some(player_arc) = player_arc else {
                return Ok(());
            };
            let Ok(player) = player_arc.read() else {
                return Ok(());
            };

            let mut matches: Vec<u32> = Vec::new();
            let _ = player.iterate_objects(|obj| {
                let guard = obj.read().map_err(|_| GameError::LockError)?;
                if guard.get_template().get_id() == template_id {
                    matches.push(guard.get_id());
                }
                Ok(())
            });
            matches
        };

        if matches.is_empty() {
            return Ok(());
        }

        emitted_messages.push(crate::message_stream::game_message::GameMessage::new(
            GameMessageType::CreateSelectedGroup(true, matches),
        ));
        Ok(())
    }

    fn execute_upgrade_command(
        &self,
        button: &CommandButton,
        context: &ControlBarContext,
        _source: CommandSourceType,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let upgrade_name = button.upgrade.as_str();
        // Resolve against the catalog admitted by this receiving ControlBar.
        // A process-global UpgradeCenter can belong to another live session;
        // without an owner catalog this command cannot be safely resolved.
        let upgrade_template = self
            .receiving_upgrade_catalog
            .as_ref()
            .and_then(|center| center.find_upgrade(upgrade_name));
        let Some(template) = upgrade_template else {
            return Ok(());
        };

        let source_obj_id = context.selected_objects.first().copied();
        let mut command = Command::new(CommandType::QueueUpgrade);
        command.set_player_index(context.player_id as i32);

        if let Some(obj_id) = source_obj_id {
            command.append_object_id_argument(obj_id);
        }

        command.append_integer_argument(template.get_name_key() as i32);
        self.queue_command(context.player_id as i32, command)?;
        Ok(())
    }

    fn execute_production_command(
        &self,
        button: &CommandButton,
        context: &ControlBarContext,
        source: CommandSourceType,
        emitted_messages: &mut Vec<crate::message_stream::game_message::GameMessage>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Dual-world residual: live modules via OBJECT_REGISTRY when bound.
        let mut applied = 0usize;
        let cmd_source = Self::map_command_source(source);
        if let Some(port) = self.control_bar_roster_port() {
            applied = port.control_bar_do_command_button_on_objects(
                &context.selected_objects,
                &button.command_name,
                cmd_source,
            );
        } else {
            // Legacy ownerless harness fallback.
            for object_id in &context.selected_objects {
                let Some(obj_arc) = OBJECT_REGISTRY.get_object(*object_id) else {
                    continue;
                };
                let Ok(mut obj_guard) = obj_arc.write() else {
                    continue;
                };
                let _ = obj_guard.do_command_button(&button.command_name, cmd_source);
                applied += 1;
            }
        }
        if applied > 0 {
            return Ok(());
        }
        // Host/presentation residual: MSG_QUEUE_UNIT_CREATE (no OBJECT_REGISTRY).
        // The raw Object name is already catalog data on the UI button; only
        // the numeric template id needs the receiving world's template catalog.
        let Some(template_id) = self.resolve_object_template_id(&button.object) else {
            return Ok(());
        };
        let production_id = 0u32;
        emitted_messages.push(crate::message_stream::game_message::GameMessage::new(
            GameMessageType::QueueUnitCreate(template_id, production_id),
        ));
        Ok(())
    }

    fn execute_special_power_command(
        &self,
        button: &CommandButton,
        context: &ControlBarContext,
        source: CommandSourceType,
        emitted_messages: &mut Vec<crate::message_stream::game_message::GameMessage>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut applied = 0usize;
        let cmd_source = Self::map_command_source(source);
        if let Some(port) = self.control_bar_roster_port() {
            applied = port.control_bar_do_command_button_on_objects(
                &context.selected_objects,
                &button.command_name,
                cmd_source,
            );
        } else {
            // Legacy ownerless harness fallback.
            for object_id in &context.selected_objects {
                let Some(obj_arc) = OBJECT_REGISTRY.get_object(*object_id) else {
                    continue;
                };
                let Ok(mut obj_guard) = obj_arc.write() else {
                    continue;
                };
                let _ = obj_guard.do_command_button(&button.command_name, cmd_source);
                applied += 1;
            }
        }
        if applied > 0 {
            return Ok(());
        }
        // Host/presentation residual: MSG_DO_SPECIAL_POWER without dual-world modules.
        // The power name and option bits are catalog facts already present on
        // the UI button; resolve only the runtime template id from that name.
        let Some(sp_template) = Self::catalog_special_power_template(&button.special_power) else {
            return Ok(());
        };
        let sp_id = sp_template.get_id();
        let options = button.options;
        let source_obj_id = context.selected_objects.first().copied().unwrap_or(0);
        emitted_messages.push(crate::message_stream::game_message::GameMessage::new(
            GameMessageType::DoSpecialPower(sp_id, options, source_obj_id),
        ));
        Ok(())
    }

    fn execute_direct_command(
        &self,
        button: &CommandButton,
        context: &ControlBarContext,
        source: CommandSourceType,
        emitted_messages: &mut Vec<crate::message_stream::game_message::GameMessage>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if button.command_type == CommandType::Exit {
            let occupant = button
                .exit_object_id
                .or_else(|| context.contain_data.iter().copied().flatten().next());
            let Some(occupant) = occupant else {
                return Ok(());
            };
            emitted_messages.push(crate::message_stream::game_message::GameMessage::new(
                GameMessageType::Exit(occupant),
            ));
            return Ok(());
        }
        if context.selected_objects.is_empty() {
            return Ok(());
        }
        if button.command_type == CommandType::Invalid {
            return Ok(());
        }

        // Dual-world residual only when registry objects actually accept the button.
        let mut applied = 0usize;
        let cmd_source = Self::map_command_source(source);
        if let Some(port) = self.control_bar_roster_port() {
            applied = port.control_bar_do_command_button_on_objects(
                &context.selected_objects,
                &button.command_name,
                cmd_source,
            );
        } else {
            // Legacy ownerless harness fallback.
            for object_id in &context.selected_objects {
                let Some(obj_arc) = OBJECT_REGISTRY.get_object(*object_id) else {
                    continue;
                };
                let Ok(mut obj_guard) = obj_arc.write() else {
                    continue;
                };
                let _ = obj_guard.do_command_button(&button.command_name, cmd_source);
                applied += 1;
            }
        }
        if applied > 0 {
            return Ok(());
        }

        // Host/presentation residual: queue typed Command with selected IDs.
        let mut command = Command::new(button.command_type);
        command.set_player_index(context.player_id as i32);
        if let Some(occupant) = button.exit_object_id {
            command.append_object_id_argument(occupant);
        } else {
            for object_id in &context.selected_objects {
                command.append_object_id_argument(*object_id);
            }
        }
        self.queue_command(context.player_id as i32, command)?;
        Ok(())
    }

    // ---------------------------------------------------------------------------
    // Build queue cancel
    // ---------------------------------------------------------------------------

    /// Cancel a build queue item by index. Mirrors C++ CancelUnitCreate/CancelUpgradeCreate.
    pub fn cancel_build_queue_item(
        &self,
        queue_index: usize,
        context: &ControlBarContext,
        emitted_messages: &mut Vec<crate::message_stream::game_message::GameMessage>,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
        input_provenance: super::HostControlBarInputProvenance,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        if queue_index >= self.build_queue_data.len() {
            return Ok(false);
        }

        let entry = &self.build_queue_data[queue_index];
        let Some(&producer_id) = context.selected_objects.first() else {
            return Ok(false);
        };

        // The host must cancel its own queue, not a legacy producer module.
        if super::publish_host_queue_cancel(
            input_provenance,
            context,
            producer_id,
            entry.production_id,
            entry.production_type,
            entry.upgrade_name.clone(),
            queue_index,
            ui,
        ) {
            return Ok(true);
        }

        // Exact owner world first; only ownerless harnesses consult the
        // compatibility registry. A bound empty owner never scans a foreign
        // process-active world.
        let exact_producer_exists = self
            .control_bar_roster_port()
            .is_some_and(|port| port.control_bar_object_exists(producer_id));
        let legacy_producer_exists = self.control_bar_roster_port().is_none()
            && OBJECT_REGISTRY.get_object(producer_id).is_some();
        if exact_producer_exists || legacy_producer_exists {
            self.cancel_production_by_id(producer_id, entry.production_id);
            return Ok(true);
        }
        // Host/presentation residual: message-stream cancel (no OBJECT_REGISTRY modules).
        match entry.production_type {
            QueueProductionType::Upgrade => {
                emitted_messages.push(crate::message_stream::game_message::GameMessage::new(
                    GameMessageType::CancelUpgrade(entry.production_id),
                ))
            }
            _ => emitted_messages.push(crate::message_stream::game_message::GameMessage::new(
                GameMessageType::CancelUnitCreate(entry.production_id),
            )),
        }
        Ok(true)
    }

    /// Pause/resume the build queue for the selected producer.
    pub fn set_build_queue_paused(
        &mut self,
        paused: bool,
        context: &ControlBarContext,
        ui: &mut crate::core::subsystems::InGameUISubsystem,
        input_provenance: super::HostControlBarInputProvenance,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(&producer_id) = context.selected_objects.first() else {
            return Ok(());
        };

        // A host bridge is a single-authority boundary. Do not update the
        // legacy module, its compatibility pause queue, or the portrait as
        // optimistic state after publishing; the next presentation frame owns
        // the authoritative paused display.
        if super::publish_host_production_pause(input_provenance, context, producer_id, paused, ui)
        {
            return Ok(());
        }

        // Exact owner world first; only ownerless harnesses consult the
        // compatibility registry.
        let exact_producer_exists = self
            .control_bar_roster_port()
            .is_some_and(|port| port.control_bar_object_exists(producer_id));
        let legacy_producer_exists = self.control_bar_roster_port().is_none()
            && OBJECT_REGISTRY.get_object(producer_id).is_some();
        if exact_producer_exists || legacy_producer_exists {
            self.set_object_production_paused(producer_id, paused);
        } else {
            // Wave 985: host empty dual-world → queue residual for Main BuildingData.
            queue_host_production_pause(producer_id, paused, ui);
            // Wave 986: portrait residual reflects pause immediately.
            self.portrait_state.production_paused = paused;
        }
        Ok(())
    }

    // ---------------------------------------------------------------------------
    // Command button rebuild helpers
    // ---------------------------------------------------------------------------

    fn rebuild_command_buttons(
        &mut self,
        context: &mut ControlBarContext,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) -> Result<(), Box<dyn std::error::Error>> {
        context.available_commands.clear();

        match context.current_state {
            ControlBarState::None => {
                self.add_default_commands(context)?;
            }
            ControlBarState::Command => {
                self.add_object_commands(context)?;
            }
            ControlBarState::MultiSelect => {
                self.add_multi_select_commands(context)?;
            }
            ControlBarState::Observer => {
                self.add_observer_commands(context)?;
            }
            ControlBarState::UnderConstruction => {
                self.add_construction_commands(context)?;
            }
            ControlBarState::StructureInventory => {
                self.add_structure_inventory_commands(context)?;
            }
            ControlBarState::Beacon => {
                self.add_beacon_commands(context)?;
            }
            ControlBarState::OclTimer => {
                // C++ ControlBarOCLTimer.cpp:55 populateOCLTimer: adds sell/rally-point
                // button depending on creator object kind, then updates timer display
                self.add_ocl_timer_commands(context)?;
            }
        }

        self.bind_command_windows(context, receiving_manager);
        Ok(())
    }

    pub(crate) fn leftover_command_button_by_name(&self, name: &str) -> Option<CommandButton> {
        if name.is_empty() {
            return None;
        }
        if let Some(ini) = self.ini_buttons() {
            if let Some(definition) = ini.find_command_button_resolved(name) {
                return Some(Self::command_from_definition(definition));
            }
        }
        if let Some(bridge) = self.control_bar_bridge() {
            if let Some(logic) = bridge.find_command_button_by_name(name) {
                return Some(Self::command_from_logic_button(logic));
            }
        }
        None
    }

    fn leftover_apply_command_bar_border(&self, win: &mut GameWindow, cmd: &CommandButton) {
        let border = leftover_mapped_border_type(&cmd.button_border_type);
        let color = self.get_border_color_for_type(border);
        if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) = win.widget_mut() {
            match color {
                Some(packed) => button.set_border(true, leftover_color_from_packed(packed)),
                None => button.set_border(false, crate::gui::gadgets::Color::rgba(0, 0, 0, 0)),
            }
        }
    }

    /// C++ ControlBar::setControlCommand (ControlBar.cpp:2403-2480).
    /// C++ help text reads current CanMake facts on every command update.
    /// Mutate only the bound window's typed value; its command strings stay put.
    fn refresh_window_presentation_can_make(&self, window: &mut GameWindow) {
        if let Some(command) = window
            .user_data
            .as_mut()
            .and_then(|data| data.downcast_mut::<CommandButton>())
        {
            (command.presentation_can_make_status, command.presentation_build_cost) =
                self.presentation_quote(&command.object);
        }
    }

    fn set_control_command(
        &self,
        win: &Rc<RefCell<GameWindow>>,
        cmd: &CommandButton,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        // ControlBar.cpp:3092-3108 overrides only these four empty slots.
        // doTransportInventoryUI has already bound the actual passenger art.
        let empty_exit = cmd.command_type == CommandType::Exit
            && cmd.exit_object_id.is_none()
            && [
                "Command_StructureExit",
                "Command_TransportExit",
                "Command_BunkerExit",
                "Command_FireBaseExit",
            ]
            .iter()
            .any(|name| cmd.command_name.eq_ignore_ascii_case(name));
        let marker = self.slot_exit_image.as_ref().filter(|_| empty_exit);
        let mapped_image = marker.cloned().or_else(|| {
            if cmd.button_image.is_empty() {
                None
            } else {
                leftover_mapped_image(&cmd.button_image)
            }
        });

        {
            let mut window = win.borrow_mut();
            if (cmd.options & CommandOption::CheckLike as u32) != 0 {
                if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                    window.widget_mut()
                {
                    button.set_checkbox(true, false);
                }
            } else if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                window.widget_mut()
            {
                button.set_checkbox(false, false);
            }
            if let Some(image) = mapped_image {
                let _ = window.set_enabled_image(0, image);
                window.set_status(crate::gui::game_window::WindowStatus::IMAGE);
            } else if empty_exit || cmd.exit_object_id.is_some() {
                // Unresolved art must not leave a previous passenger in this slot.
                let _ = window.clear_enabled_image(0);
            }
            if !cmd.text_label.is_empty()
                || !cmd.sciences_ids.is_empty()
                || !cmd.sciences.is_empty()
            {
                window.mark_control_bar_tooltip();
            }
            if let Some(overlay) = cmd.overlay_image.as_deref() {
                if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                    window.widget_mut()
                {
                    button.set_overlay_image(Some(overlay));
                }
            } else if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                window.widget_mut()
            {
                button.set_overlay_image(None::<String>);
            }
            let mut bound_command = cmd.clone();
            if let Some(marker) = marker {
                bound_command.button_image.clone_from(&marker.name);
            }
            (bound_command.presentation_can_make_status, bound_command.presentation_build_cost) =
                self.presentation_quote(&cmd.object);
            bound_command.flash_count = self
                .command_button_flash_counts
                .get(&bound_command.command_name)
                .copied()
                .unwrap_or(bound_command.flash_count);
            window.set_user_data(bound_command);
            self.leftover_apply_command_bar_border(&mut window, cmd);
            if let Some(crate::gui::game_window::WindowWidget::PushButton(button)) =
                window.widget_mut()
            {
                button.set_alt_sound(Some("GUICommandBarClick"));
            }
        }
        if !cmd.text_label.is_empty() {
            let hot_key = receiving_manager.hot_keys.search_hot_key(&cmd.text_label);
            if !hot_key.is_empty() {
                receiving_manager
                    .hot_keys
                    .add_hot_key(win.clone(), &hot_key);
            }
        }
    }

    /// C++ ControlBar.cpp:1086 / setControlCommand :2403-2480 — bind
    /// ButtonCommand01..14, tooltip, border, command identity, and hotkeys.
    pub(crate) fn bind_command_windows(
        &self,
        context: &ControlBarContext,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        // C++ switchToContext resets TheHotKeyManager before rebinding.
        receiving_manager.hot_keys.reset();
        (|receiving_manager: &mut crate::gui::window_manager::WindowManager| {
            for i in 0..14 {
                let name = format!("ControlBar.wnd:ButtonCommand{:02}", i + 1);
                let Some(win) = receiving_manager.find_window_by_name(&name) else {
                    continue;
                };
                // ControlBar.cpp:1101 opts all command slots into cameo overlays.
                // set_control_command supplies only the enabled base image.
                win.borrow_mut()
                    .set_status(crate::gui::game_window::WindowStatus::USE_OVERLAY_STATES);
                if let Some(cmd) = context.available_commands.get(i) {
                    if cmd.button_hidden || cmd.command_name.is_empty() {
                        let _ = win.borrow_mut().hide(true, receiving_manager);
                        continue;
                    }
                    self.set_control_command(&win, cmd, receiving_manager);
                    if context.current_state == ControlBarState::StructureInventory {
                        // C++ ControlBarCommand.cpp:813-821 — ALWAYS_COLOR on
                        // EXIT_CONTAINER was commented out so subdued
                        // containers can gray exit cameos.
                        let _ = win
                            .borrow_mut()
                            .clear_status(crate::gui::game_window::WindowStatus::NOT_READY);
                        let _ = win
                            .borrow_mut()
                            .clear_status(crate::gui::game_window::WindowStatus::ALWAYS_COLOR);
                    }
                    let _ = win.borrow_mut().enable(cmd.button_enabled);
                    let _ = win.borrow_mut().hide(false, receiving_manager);
                } else {
                    // C++ populateCommand (ControlBarCommand.cpp:262-306):
                    // every slot without a populated button is winHide(TRUE),
                    // in EVERY context — not only Command/StructureInventory.
                    // Repopulation re-shows populated slots below.
                    let _ = win.borrow_mut().hide(true, receiving_manager);
                }
            }
        })(receiving_manager);
    }
}

fn leftover_mapped_border_type(raw: &str) -> CommandButtonMappedBorderType {
    match raw.trim().to_ascii_uppercase().as_str() {
        "BUILD" => CommandButtonMappedBorderType::Build,
        "UPGRADE" => CommandButtonMappedBorderType::Upgrade,
        "ACTION" => CommandButtonMappedBorderType::Action,
        "SYSTEM" => CommandButtonMappedBorderType::System,
        _ => CommandButtonMappedBorderType::None,
    }
}

fn leftover_color_from_packed(color: u32) -> crate::gui::gadgets::Color {
    crate::gui::gadgets::Color::rgba(
        ((color >> 16) & 0xFF) as u8,
        ((color >> 8) & 0xFF) as u8,
        (color & 0xFF) as u8,
        ((color >> 24) & 0xFF) as u8,
    )
}

#[cfg(test)]
mod host_bridge_execution_tests {
    use super::*;

    #[test]
    fn enabled_host_bridge_intercepts_real_control_bar_execution() {
        crate::test_support::ensure_ambient_host();
        let mut transport_ui = crate::core::subsystems::InGameUISubsystem::default();
        let _guard = crate::gui::control_bar::acquire_host_control_bar_bridge_test_guard();
        transport_ui.admit_native_control_bar_transport();

        let mut button = CommandButton::default();
        button.command_name = "Command_ConstructAmericaTank".to_string();
        button.command_type = CommandType::QueueUnitCreate;
        button.object = "AmericaTankCrusader".to_string();
        let context = ControlBarContext {
            player_id: 3,
            selected_objects: vec![17],
            ..ControlBarContext::default()
        };

        ControlBar::new()
            .execute_command(
                &button,
                CommandSourceType::FromUser,
                &context,
                &mut Vec::new(),
                &mut transport_ui,
                crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
            )
            .expect("host bridge request");

        assert!(matches!(
            crate::gui::control_bar::take_host_control_bar_requests(&mut transport_ui).as_slice(),
            [crate::gui::control_bar::HostControlBarRequest::Production {
                template_name,
                producer_ids,
                player_id: 3,
                ..
            }] if template_name == "AmericaTankCrusader" && producer_ids == &[17]
        ));
    }

    #[test]
    fn parsed_retail_mig_fire_weapon_keeps_max_shots_and_options_without_logic_button() {
        crate::test_support::ensure_ambient_host();
        let mut transport_ui = crate::core::subsystems::InGameUISubsystem::default();
        let _guard = crate::gui::control_bar::acquire_host_control_bar_bridge_test_guard();
        transport_ui.admit_native_control_bar_transport();

        const RETAIL_MIG_BUTTON: &str = "Command_ChinaJetMIGFireNapalmMissile";
        // Parse the actual retail CommandButton block, rather than hand
        // constructing equivalent fields.  ZH keeps this MiG fire button in
        // multiplayer.ini (and GameDataDebug.ini), not CommandButton.ini.
        const RETAIL_INI_CANDIDATES: [&str; 3] = [
            "Data/INI/CommandButton.ini",
            "Data/INI/multiplayer.ini",
            "Data/INI/GameDataDebug.ini",
        ];
        let Some(assets) = crate::core::game_client::global_boundary_fixture::retail_assets_root()
            .filter(|root| RETAIL_INI_CANDIDATES.iter().any(|rel| root.join(rel).is_file()))
        else {
            eprintln!(
                "SKIP parsed_retail_mig_fire_weapon_keeps_max_shots_and_options_without_logic_button: retail assets missing"
            );
            return;
        };
        let header_needle = format!("CommandButton {RETAIL_MIG_BUTTON}");
        let retail_command_buttons = RETAIL_INI_CANDIDATES
            .iter()
            .find_map(|rel| {
                let bytes = std::fs::read(assets.join(rel)).ok()?;
                let text = String::from_utf8_lossy(&bytes).into_owned();
                text.contains(&header_needle).then_some(text)
            })
            .expect("retail MiG command button must be present in INIZH");
        let tail = &retail_command_buttons[retail_command_buttons
            .find(&header_needle)
            .expect("retail MiG command button must be present")..];
        let end = tail
            .find("\nEnd")
            .expect("retail MiG command button must end");
        let retail_block = &tail[..end + "\nEnd".len()];
        let mut ini = game_engine::common::ini::INI::new();
        let definition = ini
            .with_inline_source(retail_block, |ini| {
                ini.read_line()?;
                IniCommandButton::parse_from_ini(ini, RETAIL_MIG_BUTTON.to_string())
            })
            .expect("parse retail MiG command button");
        let button = ControlBar::command_from_definition(&definition);
        assert_eq!(button.command_name, RETAIL_MIG_BUTTON);
        assert_eq!(button.weapon_slot, WeaponSlotType::Primary);
        assert_eq!(button.weapon_slot_number(), 0);
        assert_eq!(button.max_shots_to_fire, 1);
        assert_eq!(
            button.options,
            CommandOption::OkForMultiSelect as u32
                | CommandOption::NeedTargetEnemyObject as u32
                | CommandOption::NeedTargetNeutralObject as u32
        );

        let context = ControlBarContext {
            player_id: 3,
            selected_objects: vec![17],
            ..ControlBarContext::default()
        };
        ControlBar::new()
            .execute_command(
                &button,
                CommandSourceType::FromUser,
                &context,
                &mut Vec::new(),
                &mut transport_ui,
                crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
            )
            .expect("host bridge request from parsed command button");

        assert!(matches!(
            crate::gui::control_bar::take_host_control_bar_requests(&mut transport_ui).as_slice(),
            [crate::gui::control_bar::HostControlBarRequest::ArmTarget {
                command_name,
                command_type: CommandType::FireWeapon,
                options,
                weapon_slot: Some(0),
                max_shots_to_fire: Some(1),
                ..
            }] if command_name == RETAIL_MIG_BUTTON
                && *options == button.options
        ));
    }

    #[test]
    fn parsed_retail_switch_weapon_slot_reaches_host_direct_command_without_logic_button() {
        crate::test_support::ensure_ambient_host();
        let mut transport_ui = crate::core::subsystems::InGameUISubsystem::default();
        let _guard = crate::gui::control_bar::acquire_host_control_bar_bridge_test_guard();
        transport_ui.admit_native_control_bar_transport();

        // Retail CommandButton.ini: the Demo Trap manual fuse is a tertiary
        // SWITCH_WEAPON command.  Keep the slot sourced from the parsed live
        // definition, not the legacy GameLogic command-button mirror.
        let mut definition = IniCommandButton::default();
        definition.name = "Command_SetDemoTrapManualDetonation".to_string();
        definition.command = "SWITCH_WEAPON".to_string();
        definition.weapon_slot = WeaponSlotType::Tertiary;
        let button = ControlBar::command_from_definition(&definition);
        assert_eq!(button.command_type, CommandType::SwitchWeapons);
        assert_eq!(button.weapon_slot, WeaponSlotType::Tertiary);
        assert_eq!(button.weapon_slot_number(), 2);

        let context = ControlBarContext {
            player_id: 3,
            selected_objects: vec![17],
            ..ControlBarContext::default()
        };
        ControlBar::new()
            .execute_command(
                &button,
                CommandSourceType::FromUser,
                &context,
                &mut Vec::new(),
                &mut transport_ui,
                crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
            )
            .expect("host bridge request from parsed retail switch button");

        let requests = crate::gui::control_bar::take_host_control_bar_requests(&mut transport_ui);
        assert!(
            matches!(
                requests.as_slice(),
                [crate::gui::control_bar::HostControlBarRequest::DirectCommand {
                    command_name,
                    command_type: CommandType::SwitchWeapons,
                    weapon_slot: Some(2),
                    ..
                }] if command_name == "Command_SetDemoTrapManualDetonation"
            ),
            "unexpected host bridge requests: {requests:#?}"
        );
    }

    #[test]
    fn parsed_fire_weapon_buttons_keep_distinct_retail_keys() {
        crate::test_support::ensure_ambient_host();
        // These are two distinct retail CommandButton.ini entries with the
        // same FIRE_WEAPON operation.  Collapsing them to the operation text
        // makes exact host mappings impossible and aliases their UI state.
        let mut rocket_pods = IniCommandButton::default();
        rocket_pods.name = "Command_AmericaVehicleComancheFireRocketPods".to_string();
        rocket_pods.command = "FIRE_WEAPON".to_string();
        rocket_pods.weapon_slot = WeaponSlotType::Tertiary;

        let mut demo_suicide = IniCommandButton::default();
        demo_suicide.name = "Demo_Command_TertiarySuicide".to_string();
        demo_suicide.command = "FIRE_WEAPON".to_string();
        demo_suicide.weapon_slot = WeaponSlotType::Tertiary;

        let rocket_pods = ControlBar::command_from_definition(&rocket_pods);
        let demo_suicide = ControlBar::command_from_definition(&demo_suicide);

        assert_eq!(
            rocket_pods.command_name,
            "Command_AmericaVehicleComancheFireRocketPods"
        );
        assert_eq!(demo_suicide.command_name, "Demo_Command_TertiarySuicide");
        assert_ne!(rocket_pods.command_name, demo_suicide.command_name);
        assert_eq!(rocket_pods.command_type, CommandType::FireWeapon);
        assert_eq!(demo_suicide.command_type, CommandType::FireWeapon);
    }
}
