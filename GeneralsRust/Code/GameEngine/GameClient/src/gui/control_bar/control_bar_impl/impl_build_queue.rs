impl ControlBar {
    // ---------------------------------------------------------------------------
    // populateBuildQueue - fill build queue from producer object
    // C++ ControlBarCommand.cpp:531-674
    // ---------------------------------------------------------------------------

    fn populate_build_queue(
        &mut self,
        context: &mut ControlBarContext,
        producer_id: u32,
        effects: &mut UiEffects<'_>,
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
                return Ok(());
            }
            // Bound-world fail-closed: a missing owner-world object must not be
            // satisfied by the process-active compatibility registry.
            self.displayed_queue_count = 0;
            return Ok(());
        }

        let Some(obj_arc) = OBJECT_REGISTRY.get_object(producer_id) else {
            self.displayed_queue_count = 0;
            return Ok(());
        };
        let Ok(obj) = obj_arc.read() else {
            self.displayed_queue_count = 0;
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
        Ok(())
    }


}

