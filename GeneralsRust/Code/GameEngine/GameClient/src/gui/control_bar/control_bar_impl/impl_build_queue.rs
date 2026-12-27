impl ControlBar {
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
                    self.bind_build_queue_windows(context, receiving_manager, effects);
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
            self.bind_build_queue_windows(context, receiving_manager, effects);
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
                self.bind_build_queue_windows(context, receiving_manager, effects);
                return Ok(());
            }
            // Bound-world fail-closed: a missing owner-world object must not be
            // satisfied by the process-active compatibility registry.
            self.displayed_queue_count = 0;
            self.bind_build_queue_windows(context, receiving_manager, effects);
            return Ok(());
        }

        let Some(obj_arc) = OBJECT_REGISTRY.get_object(producer_id) else {
            self.displayed_queue_count = 0;
            self.bind_build_queue_windows(context, receiving_manager, effects);
            return Ok(());
        };
        let Ok(obj) = obj_arc.read() else {
            self.displayed_queue_count = 0;
            self.bind_build_queue_windows(context, receiving_manager, effects);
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
        self.bind_build_queue_windows(context, receiving_manager, effects);
        Ok(())
    }

    /// C++ ControlBarCommand.cpp:561-665 — bind ButtonQueueNN cancel cameos.
    fn bind_build_queue_windows(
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
                let mut cmd = self
                    .leftover_command_button_by_name(cancel_name)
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
                    Some(queue_slot_template(self, context, i))
                } else {
                    None
                };
                cmd.button_image = queue_slot_image(self, context, i, slot_template.as_deref());
                if let Some(template) = slot_template.as_deref() {
                    cmd.overlay_image = queue_veterancy_overlay(template);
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
}

fn queue_slot_image(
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
            owned_template = queue_slot_template(bar, context, index);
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
    queue_thing_button_image(template)
}

fn queue_thing_button_image(template_name: &str) -> String {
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

fn queue_slot_template(bar: &ControlBar, context: &ControlBarContext, index: usize) -> String {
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
fn queue_veterancy_overlay(template_name: &str) -> Option<String> {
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
            .downcast_ref::<generals_sim::object::create_module_data::VeterancyGainCreateModuleData>(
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
