// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

impl ControlBar {





    // ---------------------------------------------------------------------------
    // Star image / general button flash
    // C++ ControlBar.cpp:1621-1647
    // ---------------------------------------------------------------------------











    pub fn show_rally_point(&mut self, loc: Option<[f32; 3]>) {
        let Some(loc) = loc else {
            if self.rally_point_drawable_id != 0 {
                gamelogic::helpers::TheGameClient.destroy_drawable(self.rally_point_drawable_id);
                self.rally_point_drawable_id = 0;
            }
            self.portrait_state.rally_point = None;
            return;
        };
        if self.rally_point_drawable_id == 0 {
            if let Some(template) = TheThingFactory::find_template("RallyPointMarker") {
                let id = gamelogic::helpers::TheGameClient.create_drawable(template.as_ref());
                if id != 0 {
                    self.rally_point_drawable_id = id;
                }
            }
        }
        if self.rally_point_drawable_id == 0 {
            return;
        }
        let pos = glam::Vec3 {
            x: loc[0],
            y: loc[1],
            z: loc[2],
        };
        gamelogic::helpers::TheGameClient.set_drawable_position(self.rally_point_drawable_id, &pos);
        let data = game_engine::common::global_data::read();
        let downwind = data.sky.downwind_angle;
        let night = matches!(
            data.lighting.time_of_day,
            game_engine::common::global_data::TimeOfDay::Night
        );
        drop(data);
        gamelogic::helpers::TheGameClient
            .set_drawable_orientation(self.rally_point_drawable_id, downwind);
        let color = if let Some(port) = self.player_status_port() {
            generals_presentation::client_ports::ClientPlayerStatusQueryPort::local_indicator_color(
                &port, night,
            )
        } else {
            logic_player_list()
                .read()
                .ok()
                .and_then(|list| list.get_local_player().cloned())
                .and_then(|player_arc| {
                    player_arc.read().ok().map(|player| {
                        if night {
                            player.get_player_night_color()
                        } else {
                            player.get_player_color()
                        }
                    })
                })
        };
        if let Some(color) = color {
            gamelogic::helpers::TheGameClient
                .set_drawable_indicator_color(self.rally_point_drawable_id, color);
        }
        self.portrait_state.rally_point = Some(loc);
    }

    // ---------------------------------------------------------------------------
    // Portrait display
    // C++ ControlBar.cpp:2534-2663
    // ---------------------------------------------------------------------------

    fn update_portrait_for_object(&mut self, obj_id: u32) {
        // Wave 249/1008/1014: dual-world peels portrait residual from translator catalog
        // every call (health/veterancy/production refresh, not only first fill).
        if Self::dual_world_registry_unavailable() {
            if let Some(entry) =
                crate::presentation_translator_residual::translator_catalog_entry(obj_id)
            {
                // Wave 1053: destroyed/sold/unselectable clear portrait residual.
                // Wave 1080: masked/disabled also clear dual portrait residual.
                if entry.destroyed
                    || entry.sold
                    || entry.unselectable
                    || entry.masked
                    || entry.disabled
                {
                    self.portrait_state = PortraitDisplayState::default();
                    self.build_queue_data.clear();
                    self.displayed_queue_count = 0;
                    return;
                }
                // Wave 1041: C++ ControlBar disguise portrait swap for non-allied viewers.
                let apparent =
                    crate::presentation_translator_residual::translator_entry_apparent_template(
                        &entry,
                    )
                    .to_string();
                if !self.portrait_state.is_visible || self.portrait_state.portrait_image.is_empty()
                {
                    self.portrait_state.portrait_image = apparent.clone();
                } else if entry.disguised
                    && !crate::presentation_translator_residual::translator_entry_is_local(&entry)
                {
                    self.portrait_state.portrait_image = apparent;
                }
                self.portrait_state.is_visible = true;
                self.portrait_state.selected_count = self.portrait_state.selected_count.max(1);
                // Wave 1083: UC dual portrait fails closed for special-power ready residual.
                self.portrait_state.special_power_ready =
                    entry.special_power_ready && !entry.under_construction;
                // Wave 1011/1014: health residual refresh.
                if entry.health_maximum > 0.0 {
                    self.portrait_state.health_current = entry.health_current;
                    self.portrait_state.health_maximum = entry.health_maximum;
                }
                // Wave 1012/1014: veterancy chevron residual refresh.
                if entry.veterancy_overlay.is_some() {
                    self.portrait_state.veterancy_overlay = entry.veterancy_overlay.clone();
                }
                // Wave 1013/1014: production head residual refresh.
                // Wave 1083: under-construction dual portrait clears production residual.
                if entry.under_construction {
                    self.portrait_state.production_progress = None;
                    self.portrait_state.production_template = None;
                    self.portrait_state.production_paused = false;
                } else if entry.production_template.is_some() || entry.production_progress.is_some()
                {
                    self.portrait_state.production_progress = entry.production_progress;
                    self.portrait_state.production_template = entry.production_template.clone();
                    self.portrait_state.production_paused = entry.production_paused;
                }
                // Wave 1015/1017: command-set residual refresh for dual-world ControlBar.
                // Accumulate distinct names so multi-select intersection can peel.
                if !entry.command_set_name.is_empty() {
                    self.presentation_primary_command_set = entry.command_set_name.clone();
                    if !self
                        .presentation_command_set_names
                        .iter()
                        .any(|n| n.eq_ignore_ascii_case(&entry.command_set_name))
                    {
                        self.presentation_command_set_names
                            .push(entry.command_set_name.clone());
                    }
                }
            }
            return;
        }
        if let Some(port) = self.control_bar_roster_port() {
            if let Some(scan) = port.control_bar_object_scan(obj_id) {
                if scan.show_portrait_when_controlled && !scan.locally_controlled {
                    self.portrait_state = PortraitDisplayState::default();
                    return;
                }

                let template_name = scan.template_name.clone();
                let veterancy_overlay = match scan.veterancy_level {
                    generals_sim::object::VeterancyLevel::Veteran => Some("SSChevron1L".to_string()),
                    generals_sim::object::VeterancyLevel::Elite => Some("SSChevron2L".to_string()),
                    generals_sim::object::VeterancyLevel::Heroic => Some("SSChevron3L".to_string()),
                    _ => None,
                };
                self.portrait_state = PortraitDisplayState {
                    portrait_image: template_name,
                    veterancy_overlay,
                    is_visible: true,
                    health_current: 0.0,
                    health_maximum: 0.0,
                    selected_count: 1,
                    production_progress: None,
                    production_template: None,
                    production_paused: false,
                    special_power_ready: false,
                    special_power_cooldown_remaining: 0.0,
                    special_power_cooldown_total: 0.0,
                    rally_point: None,
                };
                return;
            }
            // A bound bar never probes the process-active registry for a
            // same-ID foreign object. Preserve the existing presentation
            // residual exactly as the legacy missing-object branch did.
            if !self.portrait_state.is_visible {
                self.portrait_state = PortraitDisplayState::default();
            }
            return;
        }
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            // Presentation residual already owns portrait/health/queue via
            // sync_selection_display_from_presentation — do not wipe it.
            if !self.portrait_state.is_visible {
                self.portrait_state = PortraitDisplayState::default();
            }
            return;
        };
        let Ok(obj) = obj_arc.read() else {
            if !self.portrait_state.is_visible {
                self.portrait_state = PortraitDisplayState::default();
            }
            return;
        };

        if obj.is_kind_of(KindOf::ShowPortraitWhenControlled) && !obj.is_locally_controlled() {
            self.portrait_state = PortraitDisplayState::default();
            return;
        }

        let template_name = obj.get_template_name().to_string();

        let veterancy = obj.get_veterancy_level();
        let veterancy_overlay = match veterancy {
            generals_sim::object::VeterancyLevel::Veteran => Some("SSChevron1L".to_string()),
            generals_sim::object::VeterancyLevel::Elite => Some("SSChevron2L".to_string()),
            generals_sim::object::VeterancyLevel::Heroic => Some("SSChevron3L".to_string()),
            _ => None,
        };

        // Live-registry portrait path: health stays 0 here; presentation overlay
        // (`sync_selection_display_from_presentation`) supplies snapshot HP.
        self.portrait_state = PortraitDisplayState {
            portrait_image: template_name,
            veterancy_overlay,
            is_visible: true,
            health_current: 0.0,
            health_maximum: 0.0,
            selected_count: 1,
            production_progress: None,
            production_template: None,
            production_paused: false,
            special_power_ready: false,
            special_power_cooldown_remaining: 0.0,
            special_power_cooldown_total: 0.0,
            rally_point: None,
        };
    }



    pub fn set_portrait_by_object_id(&mut self, obj_id: Option<u32>) {
        // Wave 249/1006/1018: dual-world peels catalog portrait on selection;
        // deselection still clears residual portrait/queue (C++ clear path).
        if Self::dual_world_registry_unavailable() {
            if let Some(id) = obj_id {
                // Wave 1018: selection path must refresh portrait residual from catalog
                // (health/veterancy/production/command-set), not only keep prior freeze.
                self.update_portrait_for_object(id);
            } else {
                self.portrait_state = PortraitDisplayState::default();
                self.build_queue_data.clear();
                self.displayed_queue_count = 0;
                self.presentation_primary_command_set.clear();
                self.presentation_command_set_names.clear();
            }
            return;
        }
        if let Some(id) = obj_id {
            self.update_portrait_for_object(id);
        } else {
            self.portrait_state = PortraitDisplayState::default();
        }
    }

    pub fn get_portrait_state(&self) -> &PortraitDisplayState {
        &self.portrait_state
    }

    /// Sync selection panel (portrait + health) from presentation snapshot fields.
    ///
    /// Prefer this over `update_portrait_for_object` for production dual-tick /
    /// headless host paths: no OBJECT_REGISTRY re-read, health is snapshot-owned.
    /// Does not require UiState / ControlBar.wnd load (fail-closed for WND).
    pub fn sync_selection_display_from_presentation(
        &mut self,
        primary_template_name: Option<&str>,
        health_current: f32,
        health_maximum: f32,
        selected_count: usize,
        veterancy_overlay: Option<&str>,
        production_progress: Option<f32>,
        production_template: Option<&str>,
        production_queue: &[(String, f32, bool)],
        production_paused: bool,
    ) {
        match primary_template_name {
            Some(name) if !name.is_empty() && selected_count > 0 => {
                self.portrait_state = PortraitDisplayState {
                    portrait_image: name.to_string(),
                    veterancy_overlay: veterancy_overlay.map(str::to_string),
                    is_visible: true,
                    health_current,
                    health_maximum: health_maximum.max(1.0),
                    selected_count,
                    production_progress,
                    production_template: production_template.map(str::to_string),
                    production_paused,
                    // Upgrades/specials filled by sync_upgrades_and_specials_from_presentation.
                    special_power_ready: self.portrait_state.special_power_ready,
                    special_power_cooldown_remaining: self
                        .portrait_state
                        .special_power_cooldown_remaining,
                    special_power_cooldown_total: self.portrait_state.special_power_cooldown_total,
                    rally_point: self.portrait_state.rally_point,
                };
                // Feed construction queue residual from presentation snapshot (no OBJECT_REGISTRY).
                {
                    let mut context = &mut self.context;
                    context.construction_queue = production_queue
                        .iter()
                        .map(|(template_name, progress, is_upgrade)| ProductionItem {
                            template_name: template_name.clone(),
                            production_type: if *is_upgrade {
                                ProductionType::Upgrade
                            } else {
                                ProductionType::Unit
                            },
                            progress: *progress,
                            cost: std::collections::HashMap::new(),
                            build_time: 0.0,
                        })
                        .collect();
                }
                self.displayed_queue_count = production_queue.len();
                self.build_queue_data = production_queue
                    .iter()
                    .enumerate()
                    .map(
                        |(idx, (template_name, _progress, is_upgrade))| BuildQueueEntry {
                            production_type: if *is_upgrade {
                                QueueProductionType::Upgrade
                            } else {
                                QueueProductionType::Unit
                            },
                            production_id: idx as u32,
                            upgrade_name: template_name.clone(),
                        },
                    )
                    .collect();
                self.mark_ui_dirty();
                // C++ ControlBar::setCommandSet uses Object::getCommandSetString()
                // (Object.cpp:6084 → template friend_getCommandSetString). The
                // host-residual lane has no OBJECT_REGISTRY module, so resolve
                // the selected object's authored command set from its template.
                if let Some(command_set) = primary_template_name
                    .and_then(|name| {
                        let factory_guard = game_engine::common::thing::get_thing_factory().ok()?;
                        let factory = factory_guard.as_ref()?;
                        let template = factory.find_effective_template(name)?;
                        Some(template.get_command_set_string().as_str().to_string())
                    })
                    .filter(|command_set| !command_set.is_empty())
                {
                    self.presentation_primary_command_set = command_set.clone();
                    if !self
                        .presentation_command_set_names
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(&command_set))
                    {
                        self.presentation_command_set_names.push(command_set);
                    }
                }
            }
            _ => {
                self.portrait_state = PortraitDisplayState::default();
                {
                    let mut context = &mut self.context;
                    context.construction_queue.clear();
                    context.ui_dirty = true;
                }
                self.build_queue_data.clear();
                self.displayed_queue_count = 0;
            }
        }
    }

    /// The selected object's charge and rally point.
    pub fn sync_special_power_from_presentation(
        &mut self,
        rally_point: Option<[f32; 3]>,
        special_power_ready: bool,
        special_power_cooldown_remaining: f32,
        special_power_cooldown_total: f32,
    ) {
        self.portrait_state.special_power_ready = special_power_ready;
        self.portrait_state.special_power_cooldown_remaining = special_power_cooldown_remaining;
        self.portrait_state.special_power_cooldown_total = special_power_cooldown_total;
        self.show_rally_point(rally_point);
        self.mark_ui_dirty();
    }

    /// Restore inventory art and exit targets after rebinding the visible slots.
    pub fn sync_command_set_from_presentation(&mut self, command_set_name: Option<&str>) {
        let Some(name) = command_set_name.map(str::trim).filter(|s| !s.is_empty()) else {
            self.presentation_primary_command_set.clear();
            self.presentation_command_set_names.clear();
            return;
        };
        name.clone_into(&mut self.presentation_primary_command_set);
        self.presentation_command_set_names.clear();
        self.presentation_command_set_names.push(name.to_owned());
        let Some(mut commands) = self.commands_for_sets(SelectedSets::Single(name)) else {
            if self.receiving_upgrade_actions.is_some() {
                self.context.available_commands.clear();
                self.context.ui_dirty = true;
            }
            return;
        };
        for previous in self.context.available_commands.drain(..) {
            let name = previous.command_name.to_ascii_lowercase();
            if !["evacuate", "structureexit", "cancelconstruction", "stop"]
                .iter()
                .any(|key| name.contains(key))
            {
                continue;
            }
            if let Some(button) = commands.iter_mut().find(|entry| {
                entry
                    .command_name
                    .eq_ignore_ascii_case(&previous.command_name)
            }) && button.exit_object_id.is_none()
            {
                button.exit_object_id = previous.exit_object_id;
                button.button_image = previous.button_image;
                button.overlay_image = previous.overlay_image;
            }
        }
        self.install_selection_commands(ControlBarState::Command, commands);
    }

    pub fn sync_multi_select_command_sets_from_presentation(&mut self, names: &[String]) {
        if names.len() < 2 {
            return;
        }
        names.clone_into(&mut self.presentation_command_set_names);
        self.presentation_primary_command_set.clone_from(&names[0]);
        if let Some(commands) = self.commands_for_sets(SelectedSets::Multiple(names)) {
            self.install_selection_commands(ControlBarState::MultiSelect, commands);
        }
    }

    fn install_selection_commands(&mut self, state: ControlBarState, commands: Vec<CommandButton>) {
        self.context.current_state = state;
        self.context.available_commands = commands;
        self.context.ui_dirty = true;
        self.mark_ui_dirty();
    }

    pub fn sync_presentation_occupants(
        &mut self,
        occupants: Vec<super::control_bar_structure_inventory::StructureInventoryOccupant>,
    ) {
        self.presentation_occupants = occupants;
    }

    pub fn sync_structure_context_from_presentation(
        &mut self,
        max_garrison: usize,
        garrisoned_count: usize,
        under_construction: bool,
        construction_percent: f32,
    ) {
        self.presentation_max_garrison = max_garrison;
        self.presentation_garrisoned_count = garrisoned_count;
        self.presentation_under_construction = under_construction;
        self.presentation_construction_percent = construction_percent.clamp(0.0, 1.0);
        if self.presentation_selected_context.is_some() {
            self.context.last_recorded_inventory_count = garrisoned_count as u32;
            self.context.ui_dirty = true;
            self.mark_ui_dirty();
            return;
        }
        let inventory_id = self.context.selected_objects.first().copied().unwrap_or(0);
        let (exact_bound, exact_scan, exact_occupants) =
            self.exact_control_bar_inventory_facts(inventory_id);
        let mut inventory_synced = false;
        {
            let mut context = &mut self.context;
            context.last_recorded_inventory_count = garrisoned_count as u32;
            if under_construction {
                let cancel = CommandButton {
                    command_name: "Command_CancelConstruction".into(),
                    ..CommandButton::default()
                };
                if !context
                    .available_commands
                    .iter()
                    .any(|b| b.command_name.eq_ignore_ascii_case(&cancel.command_name))
                {
                    context.available_commands.push(cancel);
                }
            }
            if max_garrison > 0 {
                if context.current_state == ControlBarState::StructureInventory {
                    let _ = super::control_bar_structure_inventory::append_structure_inventory_commands_with_presentation(
                        &mut context,
                        max_garrison,
                        garrisoned_count,
                        &self.presentation_occupants,
                        None,
                        false,
                        self.command_definitions.as_ref(),
                        exact_scan.as_ref(),
                        exact_occupants.as_deref(),
                        exact_bound,
                    );
                } else {
                    let _ = super::control_bar_structure_inventory::do_transport_inventory_ui(
                        &mut context,
                        max_garrison,
                        garrisoned_count,
                        &self.presentation_occupants,
                        None,
                        exact_scan.as_ref(),
                        exact_occupants.as_deref(),
                        exact_bound,
                    );
                }
                context.ui_dirty = true;
                inventory_synced = true;
            } else {
                context.ui_dirty = true;
            }
        }
        self.mark_ui_dirty();
        if inventory_synced {
            return;
        }
    }



    pub fn sync_ocl_timer_from_presentation(&mut self, seconds: u32) {
        self.presentation_ocl_timer_seconds = seconds;
    }

    pub fn selection_panel_health(&self) -> Option<(f32, f32)> {
        if self.portrait_state.is_visible && self.portrait_state.health_maximum > 0.0 {
            Some((
                self.portrait_state.health_current,
                self.portrait_state.health_maximum,
            ))
        } else {
            None
        }
    }
}




