//! HUD input dispatch (`Interactive`) and text/console rendering (`Renderable`).

use super::*;

impl GameHUD {
    /// Handle mouse clicks
    pub fn handle_mouse_click(&mut self, x: i32, y: i32, button: MouseButton) -> Option<UIEvent> {
        if !self.visible {
            return None;
        }

        // C++ right-click cancels structure placement residual.
        if button == MouseButton::Right
            && self
                .construction_panel
                .pending_structure_placement
                .is_some()
        {
            self.construction_panel.clear_structure_placement();
            self.add_message(
                &localization::localize(
                    "hud.message.placement_cancelled",
                    "Structure placement cancelled",
                ),
                MessageType::Info,
            );
            return Some(UIEvent::CancelStructurePlacement);
        }

        // Check minimap clicks
        if let Some((world_x, world_y)) = self.minimap.world_coords_from_click(x, y) {
            if button == MouseButton::Left {
                // C++ place building via radar/minimap residual when placement armed.
                if let Some(template) = self.construction_panel.pending_structure_placement.take() {
                    return Some(UIEvent::PlaceStructureAt {
                        template_name: template,
                        location: Vec3::new(world_x, 0.0, world_y),
                    });
                }
                return Some(UIEvent::FocusCamera(Vec3::new(world_x, 0.0, world_y)));
            }
        }

        // Check construction panel clicks
        if self.construction_panel.visible {
            // C++ ControlBarCommandProcessing.cpp:443-479 LMB on a filled
            // queue slot emits a cancellation message for that slot identity.
            // The row remains visible until the authoritative production queue
            // changes and presentation resynchronizes it; do not remove it as
            // optimistic client state.
            if button == MouseButton::Left {
                if let Some(idx) = self.construction_panel.clicked_queue_slot(x, y) {
                    let item = &self.construction_panel.building_queue[idx];
                    return Some(if item.is_upgrade {
                        crate::ui::UIEvent::CancelUpgradeProduction {
                            upgrade_name: item.item_name.clone(),
                            production_id: item.production_id,
                            queue_index: idx,
                        }
                    } else {
                        crate::ui::UIEvent::CancelUnitProduction {
                            template_name: item.item_name.clone(),
                            production_id: item.production_id,
                            queue_index: idx,
                        }
                    });
                }
            }

            let mut clicked_construction: Option<(String, String, i32, bool)> = None;
            for construction_button in &mut self.construction_panel.construction_buttons {
                if utils::point_in_rect(
                    (x, y),
                    (
                        construction_button.position.0,
                        construction_button.position.1,
                        construction_button.size.0,
                        construction_button.size.1,
                    ),
                ) {
                    clicked_construction = Some((
                        construction_button.item_name.clone(),
                        construction_button.display_name.clone(),
                        construction_button.cost,
                        construction_button.enabled,
                    ));
                    break;
                }
            }

            if button == MouseButton::Left {
                if let Some((item_name, display_name, cost, enabled)) = clicked_construction {
                    if !enabled {
                        return None;
                    }
                    let cost_str = cost.to_string();
                    // C++ structure cameo: enter placement mode (DozerConstruct on map click).
                    if self.construction_panel.is_structure_tab() {
                        self.construction_panel.pending_structure_placement =
                            Some(item_name.clone());
                        let message = localization::localize_with_args(
                            "hud.message.place_structure",
                            "Select location for {name} (${cost} Credits)",
                            &[("name", display_name.as_str()), ("cost", cost_str.as_str())],
                        );
                        self.add_message(&message, MessageType::Construction);
                        return Some(crate::ui::UIEvent::BeginStructurePlacement {
                            template_name: item_name,
                        });
                    }
                    // Unit/aircraft/vehicle cameo: authoritative factory queue.
                    self.construction_panel
                        .add_to_queue(&item_name, &display_name, cost, 5.0);
                    let message = localization::localize_with_args(
                        "hud.message.build_queue_start",
                        "Building {name} (${cost} Credits)",
                        &[("name", display_name.as_str()), ("cost", cost_str.as_str())],
                    );
                    self.add_message(&message, MessageType::Construction);
                    return Some(crate::ui::UIEvent::QueueUnitProduction {
                        template_name: item_name,
                        quantity: 1,
                    });
                }
            } // Left button construction cameo
        }

        // Check command button clicks
        for cmd_button in &mut self.command_buttons {
            if utils::point_in_rect(
                (x, y),
                (
                    cmd_button.position.0,
                    cmd_button.position.1,
                    cmd_button.size.0,
                    cmd_button.size.1,
                ),
            ) && cmd_button.enabled
            {
                // Execute command — map to engine CommandType via shared residual mapper.
                let command_name = localized_command(&cmd_button.command);
                let log_msg = localization::localize_with_args(
                    "hud.log.command_executed",
                    "Command executed: {command}",
                    &[("command", command_name.as_str())],
                );
                println!("{log_msg}");
                let raw = cmd_button.command.clone();
                return Some(crate::ui::UIEvent::IssueCommand { command_name: raw });
            }
        }

        None
    }

    /// C++ `HotKeyManager::executeHotKey` (HotKey.cpp:140-173): letter shortcuts
    /// fire on RAW_KEY_UP when the mapped control-bar button is visible.
    /// Hidden bar is inert. Disabled visible button plays GUIClickDisabled
    /// and does not consume. Enabled button issues the command and GUIClick.
    /// GUI sounds asked for since the last drain.
    pub fn drain_gui_sounds(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.pending_gui_sounds)
    }

    pub fn handle_letter_hotkey(&mut self, key: KeyCode) -> bool {
        if !self.visible {
            return false;
        }
        let mut disabled_hit = false;
        for button in &self.command_buttons {
            if button.hotkey != Some(key) {
                continue;
            }
            if !button.enabled {
                disabled_hit = true;
                continue;
            }
            let command_name = localized_command(&button.command);
            let log_msg = localization::localize_with_args(
                "hud.log.command_hotkey",
                "Command hotkey pressed: {command}",
                &[("command", command_name.as_str())],
            );
            println!("{log_msg}");
            self.pending_ui_events
                .push(crate::ui::UIEvent::IssueCommand {
                    command_name: button.command.clone(),
                });
            self.pending_gui_sounds.push("GUIClick");
            return true;
        }
        if disabled_hit {
            self.pending_gui_sounds.push("GUIClickDisabled");
        }
        false
    }
}

impl Interactive for GameHUD {
    fn handle_mouse_move(&mut self, x: i32, y: i32) -> bool {
        if !self.visible {
            return false;
        }

        let mut handled = false;

        // Update minimap hover
        self.minimap.hovered = self.minimap.contains_point(x, y);
        if self.minimap.hovered {
            handled = true;
        }

        // Update construction panel button hovers
        if self.construction_panel.visible {
            for button in &mut self.construction_panel.construction_buttons {
                button.hovered = utils::point_in_rect(
                    (x, y),
                    (
                        button.position.0,
                        button.position.1,
                        button.size.0,
                        button.size.1,
                    ),
                );
                if button.hovered {
                    handled = true;
                }
            }
        }

        // Update command button hovers
        for button in &mut self.command_buttons {
            button.hovered = utils::point_in_rect(
                (x, y),
                (
                    button.position.0,
                    button.position.1,
                    button.size.0,
                    button.size.1,
                ),
            );
            if button.hovered {
                handled = true;
            }
        }

        handled
    }

    fn handle_mouse_click(&mut self, x: i32, y: i32, button: MouseButton) -> bool {
        self.handle_mouse_click(x, y, button).is_some()
    }

    fn handle_key_press(&mut self, key: KeyCode) -> bool {
        // C++ Escape cancels structure placement residual.
        if key == KeyCode::Escape
            && self
                .construction_panel
                .pending_structure_placement
                .is_some()
        {
            self.construction_panel.clear_structure_placement();
            self.pending_ui_events
                .push(crate::ui::UIEvent::CancelStructurePlacement);
            return true;
        }

        // Check construction hotkeys
        if self.construction_panel.visible {
            let mut build_item = None;
            for button in &self.construction_panel.construction_buttons {
                if button.build_key == Some(key) && button.enabled {
                    build_item = Some((
                        button.item_name.clone(),
                        button.display_name.clone(),
                        button.cost,
                    ));
                    break;
                }
            }

            if let Some((item_name, display_name, cost)) = build_item {
                if self.construction_panel.is_structure_tab() {
                    self.construction_panel.pending_structure_placement = Some(item_name.clone());
                    self.pending_ui_events
                        .push(crate::ui::UIEvent::BeginStructurePlacement {
                            template_name: item_name,
                        });
                    let _ = (display_name, cost);
                    return true;
                }
                self.construction_panel
                    .add_to_queue(&item_name, &display_name, cost, 5.0);
                self.pending_ui_events
                    .push(crate::ui::UIEvent::QueueUnitProduction {
                        template_name: item_name,
                        quantity: 1,
                    });
                return true;
            }
        }

        // Control-bar letters are C++ HotKey key-up (handle_letter_hotkey).
        // Do not fire or consume them on Pressed — MetaEvent/CommandMap owns
        // the down (Ctrl+A SELECT_ALL, T ForceAttackGround, etc.).

        // Global HUD hotkeys: F9 toggles control bar (retail TOGGLE_CONTROL_BAR).
        // Do **not** bind H here — retail VIEW_COMMAND_CENTER is KEY_H.
        false
    }

    fn handle_text_input(&mut self, _text: &str) -> bool {
        false
    }
}

impl Renderable for GameHUD {
    fn render(&self, _context: &mut UIRenderContext) {
        if !self.visible {
            return;
        }

        let hud_header = localization::localize("hud.panel.header", "=== Game HUD ===");
        println!("{hud_header}");

        // Render resource display
        let credits = self.resource_display.resources.credits.to_string();
        let power = self.resource_display.resources.power.to_string();
        let max_power = self.resource_display.resources.max_power.to_string();
        let resource_status = localization::localize_with_args(
            "hud.panel.resources_status",
            "Resources: ${credits} Credits, {power}/{max_power} Power",
            &[
                ("credits", credits.as_str()),
                ("power", power.as_str()),
                ("max_power", max_power.as_str()),
            ],
        );
        println!("{resource_status}");

        if self.resource_display.is_power_low() {
            println!(
                "  {}",
                localization::localize("hud.panel.low_power_warning", "⚠️  LOW POWER WARNING")
            );
        }

        // Render minimap
        let minimap_x = self.minimap.position.0.to_string();
        let minimap_y = self.minimap.position.1.to_string();
        let minimap_count = self.minimap.unit_positions.len().to_string();
        let minimap_text = localization::localize_with_args(
            "hud.panel.minimap_units",
            "Minimap at ({x}, {y}) - {count} units visible",
            &[
                ("x", minimap_x.as_str()),
                ("y", minimap_y.as_str()),
                ("count", minimap_count.as_str()),
            ],
        );
        println!("{minimap_text}");

        if self.minimap.hovered {
            println!(
                "  {}",
                localization::localize("hud.panel.minimap_hovered", "[Minimap hovered]")
            );
        }

        if !self.beacon_markers.is_empty() {
            let label = localization::localize("hud.panel.beacons", "Beacons active on minimap");
            println!("{}: {}", label, self.beacon_markers.len());
        }

        // Render construction panel if visible
        if self.construction_panel.visible {
            if let Some(building) = &self.construction_panel.selected_building {
                let panel_label =
                    localization::localize("hud.panel.construction", "Construction Panel");
                let building_display = localized_entry(building);
                println!("{panel_label} - {building_display}");

                let disabled_label =
                    localization::localize("hud.panel.button_state_disabled", "[DISABLED]");
                let hovered_label =
                    localization::localize("hud.panel.button_state_hovered", "[HOVERED]");

                for button in &self.construction_panel.construction_buttons {
                    let state = if !button.enabled {
                        disabled_label.as_str()
                    } else if button.hovered {
                        hovered_label.as_str()
                    } else {
                        ""
                    };

                    println!(
                        "  {} - ${} {} {:?}",
                        button.display_name, button.cost, state, button.build_key
                    );
                }

                // Render build queue
                if !self.construction_panel.building_queue.is_empty() {
                    let build_queue_label =
                        localization::localize("hud.panel.build_queue", "Build Queue");
                    let waiting_label = localization::localize("hud.panel.waiting", "Waiting");
                    println!("{build_queue_label}:");
                    for (i, item) in self.construction_panel.building_queue.iter().enumerate() {
                        if i == 0 {
                            println!(
                                "  ⚡ {} - {:.1}% complete",
                                item.display_name,
                                item.progress * 100.0
                            );
                        } else {
                            println!("  ⏳ {} - {}", item.display_name, waiting_label);
                        }
                    }
                }
            }
        }

        // ControlBar selection panel (portrait + health) from presentation snapshot.
        if self.selection_panel.visible {
            let name = if self.selection_panel.primary_name.is_empty() {
                localization::localize("hud.panel.selected_unit", "Selected unit")
            } else {
                self.selection_panel.primary_name.clone()
            };
            let hp = self.selection_panel.health_current;
            let hp_max = self.selection_panel.health_maximum;
            let count = self.selection_panel.selected_count.to_string();
            let panel_label = localization::localize_with_args(
                "hud.panel.selection_panel",
                "Selection Panel: {name} HP {hp}/{max} ({count} selected)",
                &[
                    ("name", name.as_str()),
                    ("hp", &format!("{hp:.0}")),
                    ("max", &format!("{hp_max:.0}")),
                    ("count", count.as_str()),
                ],
            );
            println!("{panel_label}");
        }

        // Render selected unit commands
        if !self.selected_units.is_empty() {
            let count = self.selected_units.len().to_string();
            let command_label = localization::localize_with_args(
                "hud.panel.unit_commands_selected",
                "Unit Commands ({count} units selected):",
                &[("count", count.as_str())],
            );
            println!("{command_label}");
            let hovered_label =
                localization::localize("hud.panel.button_state_hovered", "[HOVERED]");
            for button in &self.command_buttons {
                let state = if button.hovered {
                    hovered_label.as_str()
                } else {
                    ""
                };
                let command_name = localized_command(&button.command);
                println!("  {} {:?} {}", command_name, button.hotkey, state);
            }
        }

        // Render recent messages
        if !self.messages.is_empty() {
            let messages_label = localization::localize("hud.panel.messages", "Messages");
            println!("{messages_label}:");
            let current_time = self.game_time.as_secs_f32();
            for msg in self.messages.iter().rev().take(5) {
                let age = current_time - msg.spawn_time;
                let type_str = match msg.message_type {
                    MessageType::Warning => "⚠️ ",
                    MessageType::Error => "❌ ",
                    MessageType::Combat => "⚔️  ",
                    MessageType::Construction => "🔨 ",
                    MessageType::Info => "ℹ️  ",
                    MessageType::Radar => "📡 ",
                    MessageType::Script => "🛰️ ",
                };
                println!("  {}{}  ({:.0}s ago)", type_str, msg.text, age.max(0.0));
            }
        }

        if !self.beacon_events.is_empty() {
            let events_label =
                localization::localize("hud.panel.beacon_events", "Beacon/Radar Events");
            println!("{events_label}:");
            for msg in self.beacon_events.iter().rev().take(3) {
                let icon = match msg.radar_kind {
                    RadarPingKind::Attack => "⚔",
                    RadarPingKind::Ally => "🛡",
                    RadarPingKind::Generic => "📡",
                };
                if let Some(pos) = msg.position {
                    println!("  {icon} {} @ ({:.0}, {:.0})", msg.text, pos.x, pos.z);
                } else {
                    println!("  {icon} {}", msg.text);
                }
            }
        }

        // Render game time
        let game_time_label = localization::localize("hud.panel.game_time", "Game Time");
        println!("{game_time_label}: {}", self.format_game_time());
    }

    fn get_bounds(&self) -> (i32, i32, u32, u32) {
        (0, 0, self.screen_size.0, self.screen_size.1)
    }

    fn is_visible(&self) -> bool {
        self.visible
    }
}
