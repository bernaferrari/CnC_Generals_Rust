//! Host scripts `impl GameLogic` — `ui_production`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! update_ui_state / build legality / production / stealth science
#![allow(unused_imports, non_snake_case)]
use super::super::*;

#[path = "ordinary_build_site.rs"]
mod ordinary_build_site;

fn receiving_minimap_beacon_entries(logic: &GameLogic) -> Vec<(u32, glam::Vec3)> {
    let mut entries: Vec<(u32, glam::Vec3)> = Vec::new();
    // HostObjectStore prepends registrations, whereas beacon placement order
    // is chronological. Reverse visitation restores that order. C++ creates
    // one Object per placement, including nearby beacons.
    for (id, object) in logic.objects.registered().rev() {
        let Some(owner) = object.owner_player_id else {
            continue;
        };
        if !object.is_alive()
            || !crate::command_executor::host_object_is_beacon(logic, *id)
            || object.drawable_hidden
            || crate::command_executor::host_beacon_is_hidden(logic, *id)
        {
            continue;
        }
        entries.push((owner, object.get_position()));
    }
    entries
}

fn host_object_has_production_update(logic: &GameLogic, producer: &Object) -> bool {
    logic
        .templates
        .get(&producer.template_name)
        .and_then(|template| template.receiving_object_definition.as_ref())
        .map_or(producer.building_data.is_some(), |definition| {
            definition
                .behavior_modules
                .iter()
                .any(|module| module.class_name.eq_ignore_ascii_case("ProductionUpdate"))
        })
}

impl GameLogic {
    /// Authored `ProductionUpdateModuleData::m_maxQueueEntries` for this
    /// producer. Missing receiving content keeps the C++ constructor default;
    /// an authored module without the field also defaults to 9.
    pub(crate) fn production_max_queue_entries_for_object(&self, producer: &Object) -> u32 {
        let definition = self
            .templates
            .get(&producer.template_name)
            .and_then(|template| template.receiving_object_definition.as_deref());
        crate::game_logic::host_production_buildable_command_residual::authored_production_max_queue_entries(
            definition,
        )
    }

    /// `ProductionUpdate::queueCreateUnit` quantity resolution: iterate the
    /// producer module's authored rows in order, resolve each row as a
    /// ThingTemplate, and use template equivalence rather than substring or
    /// producer-family matching. Rows absent from the receiving template set
    /// do not match, exactly as a missing ThingFactory template cannot match
    /// in C++.
    pub(crate) fn production_quantity_modifier_for_object(
        &self,
        producer: &Object,
        unit_template: &ThingTemplate,
    ) -> u32 {
        let definition = self
            .templates
            .get(&producer.template_name)
            .and_then(|template| template.receiving_object_definition.as_deref());
        if definition.is_none() {
            // Legacy fixture compatibility: before receiving Object INI existed,
            // the host encoded the retail ChinaBarracks/Redguard sample by name.
            // Once authored module data is present it is authoritative and a
            // non-matching or absent row means the C++ default of one.
            return crate::game_logic::host_production_buildable_command_residual::production_quantity_modifier(
                &producer.template_name,
                &unit_template.name,
            );
        }
        for (template_name, quantity) in
            crate::game_logic::host_production_buildable_command_residual::authored_production_quantity_modifiers(
                definition,
            )
        {
            if self
                .templates
                .get(&template_name)
                .is_some_and(|modifier_template| modifier_template.is_equivalent_to(unit_template))
            {
                return quantity.max(1);
            }
        }
        1
    }

    /// C++ ControlBarCommandProcessing arms the exact CommandButton on its
    /// producer's ProductionUpdate after the initial CanMake check.
    pub fn arm_special_power_construction(
        &mut self,
        producer_id: ObjectId,
        command_button_name: &str,
        requested_special_power_name: &str,
        requested_options_bits: u32,
        template_name: &str,
    ) -> bool {
        let (button, has_production_update) = {
            let Some(producer) = self.objects.get(&producer_id) else {
                return false;
            };
            if !producer.is_alive() {
                return false;
            }
            let Some(button) = self.receiving_special_power_construction_button(
                producer,
                command_button_name,
                template_name,
            ) else {
                return false;
            };
            if !button
                .special_power_name
                .eq_ignore_ascii_case(requested_special_power_name)
                || button.options_bits != requested_options_bits
            {
                return false;
            }
            (button, host_object_has_production_update(self, producer))
        };
        // C++ stores the button only when the selected producer exposes a
        // ProductionUpdateInterface. A valid construct button on a producer
        // without one still enters placement, but confirmation uses the
        // ordinary construction path.
        if has_production_update {
            self.objects
                .replace_special_power_construction_button(producer_id, Some(button));
        }
        true
    }

    /// C++ InGameUI::placeBuildAvailable(NULL, NULL) clears this producer's
    /// pending ProductionUpdate button.
    pub fn clear_special_power_construction(&mut self, producer_id: ObjectId) {
        self.objects
            .replace_special_power_construction_button(producer_id, None);
    }

    pub fn pending_special_power_construction(
        &self,
        producer_id: ObjectId,
    ) -> Option<generals_sim::production::PendingSpecialPowerConstructionButton> {
        self.objects
            .special_power_construction_button(producer_id)
            .cloned()
    }

    pub fn pending_special_power_construction_for_template(
        &self,
        producer_id: ObjectId,
        template_name: &str,
    ) -> Option<generals_sim::production::PendingSpecialPowerConstructionButton> {
        let pending = self.pending_special_power_construction(producer_id)?;
        let requested = self.templates.get(template_name)?;
        self.templates
            .get(&pending.template_name)
            .filter(|target| std::ptr::eq(*target, requested))?;
        Some(pending)
    }

    /// C++ `BuildAssistant::canMakeUnit` for the receiving hosted world.
    /// The special-power exception is backed by the exact admitted button
    /// retained on this producer, never by ambient UI selection state.
    pub fn can_make_unit_for_place(
        &self,
        builder_id: ObjectId,
        template_name: &str,
    ) -> game_engine::common::system::build_assistant::CanMakeType {
        use game_engine::common::system::build_assistant::CanMakeType;

        let Some(template) = self.templates.get(template_name) else {
            return CanMakeType::NoPrereq;
        };
        let Some(builder) = self.objects.get(&builder_id) else {
            return CanMakeType::NoPrereq;
        };
        if builder.is_script_disabled() || builder.is_script_underpowered() {
            return CanMakeType::FactoryIsDisabled;
        }
        if self
            .objects
            .special_power_construction_button(builder_id)
            .is_some_and(|button| {
                self.templates
                    .get(&button.template_name)
                    .is_some_and(|target| std::ptr::eq(target, template))
            })
        {
            // BuildAssistant.cpp:1291-1295 returns before cap, CommandSet,
            // queue, and cost checks when this producer's exact button target
            // matches the requested ThingTemplate.
            return CanMakeType::Ok;
        }
        let Some(owner_id) = builder.owner_player_id else {
            return CanMakeType::NoPrereq;
        };
        let Some(owner) = self.players.get(&owner_id) else {
            return CanMakeType::NoPrereq;
        };
        if !self.can_build_more_of_type(Some(owner_id), builder.team, template_name) {
            // C++ performs this cap check before isPossibleToMakeUnit.
            return CanMakeType::MaxedOutForPlayer;
        }

        // C++ isPossibleToMakeUnit scans the producer CommandSet for a
        // UNIT_BUILD or DOZER_CONSTRUCT button targeting an equivalent
        // ThingTemplate, then checks Player::canBuild on that button's target.
        let command_template = if let Some(targets) = self.build_command_targets(builder) {
            targets
                .into_iter()
                .filter(|(operation, _)| {
                    operation == "UNIT_BUILD" || operation == "DOZER_CONSTRUCT"
                })
                .filter_map(|(_, name)| {
                    self.templates
                        .get(&name)
                        .filter(|candidate| candidate.is_equivalent_to(template))
                        .map(|_| name)
                })
                .last()
        } else {
            None
        };
        let Some(command_template) = command_template else {
            return CanMakeType::NoPrereq;
        };
        if !self.script_player_can_build_template(owner, &command_template) {
            return CanMakeType::NoPrereq;
        }

        if let Some(building) = builder.building_data.as_ref() {
            // C++ ProductionUpdate::canQueueCreateUnit checks parking first,
            // then `m_maxQueueEntries`.
            let parking_full = !Self::template_is_produced_at_helipad(template)
                && builder.is_kind_of(KindOf::FSAirfield)
                && self.airfield_parking_capacity(builder_id).is_some_and(|_| {
                    !self
                        .airfield_parking_spaces
                        .stalls(builder_id)
                        .is_some_and(|spaces| {
                            spaces
                                .iter()
                                .any(|space| space.is_available())
                        })
                });
            if parking_full {
                return CanMakeType::ParkingPlacesFull;
            }
            if (building.production_queue.len() as u32)
                >= self.production_max_queue_entries_for_object(builder)
            {
                return CanMakeType::QueueFull;
            }
        }

        let cost = self.modified_build_cost_supplies(
            owner_id,
            template_name,
            template.build_cost.supplies,
        );
        if cost > 0 && owner.resources.supplies < cost {
            return CanMakeType::NoMoney;
        }
        CanMakeType::Ok
    }

    /// Update UI state from game logic
    /// This method extracts all data needed for UI rendering each frame
    /// Matches pattern from C++ InGameUI::preDraw() (InGameUI.h line 466)
    pub fn update_ui_state(&mut self, player_id: u32) -> crate::ui::GameUIState {
        self.update_ui_state_with_effects(player_id, &mut Default::default())
    }

    pub(crate) fn update_ui_state_with_effects(
        &mut self,
        player_id: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> crate::ui::GameUIState {
        use crate::ui::{
            BuildQueueEntry, GameUIState, MinimapDot, RadarMessageEntry, RadarPing, RadarPingKind,
            UnitDisplayInfo,
        };

        // C++ InGameUI::destroyPlacementIcons (InGameUI.cpp:2933-2948) clears
        // ALL terrain bibs when a placement ends. The live host learns about
        // cancel/end-of-preview here: with no pending placement, any Object
        // highlight bibs left by the last blocked preview frame are stale and
        // must go (the audit's persistent yellow grid).
        if !effects
            .ui
            .as_deref()
            .is_some_and(|ui| ui.placement_preview_pending())
        {
            self.clear_placement_highlight_bibs_with_effects(effects);
        }

        // Get player associated with the current viewport/camera
        let player = self.players.get(&player_id);

        let (credits, power_generated, power_used, max_power, credits_per_second) =
            if let Some(p) = player {
                let (produced, consumed) =
                    super::super::buildings::BuildingBehavior::calculate_power_for_team(
                        p.team,
                        self.objects.read(),
                    );
                (
                    p.resources.supplies as i32,
                    produced,
                    consumed,
                    produced,
                    0.0,
                )
            } else {
                (10000, 100, 60, 100, 0.0)
            };

        // Get selected units
        let mut selected_units = Vec::new();
        let mut selected_unit_infos = Vec::new();

        if let Some(player) = player {
            for &object_id in &player.selected_objects {
                selected_units.push(object_id);

                if let Some(obj) = self.objects.get(&object_id) {
                    selected_unit_infos.push(UnitDisplayInfo {
                        object_id,
                        name: obj.name.clone(),
                        health_current: obj.health.current,
                        health_maximum: obj.health.maximum,
                        unit_type: format!("{:?}", obj.object_type),
                        current_order: if obj.target.is_some() {
                            "Attacking".to_string()
                        } else if obj.movement.target_position.is_some() {
                            "Moving".to_string()
                        } else {
                            "Idle".to_string()
                        },
                        veterancy_overlay: None,
                        production_progress: None,
                        production_template: None,
                        command_set_override: obj.command_set_override.clone().unwrap_or_default(),
                        can_produce: obj.building_data.is_some()
                            && !obj.status.under_construction
                            && obj.construction_percent >= 1.0,
                        production_is_upgrade: false,
                        production_paused: false,
                    });
                }
            }
        }

        // Get build queues (from all constructing buildings)
        let mut build_queue = Vec::new();
        for obj in self.objects.registered_values() {
            if obj.status.under_construction {
                // Estimate time remaining based on construction percent (assuming 30 second build time)
                let estimated_total_time = 30.0;
                let time_remaining = estimated_total_time * (1.0 - obj.construction_percent);

                build_queue.push(BuildQueueEntry {
                    template_name: obj.name.clone(),
                    percent_complete: obj.construction_percent,
                    time_remaining,
                });
            }
        }

        // Generate minimap dots for all units
        let mut minimap_unit_dots = Vec::new();
        let (world_min, world_max) = self.world_bounds();
        let world_span_x = (world_max.x - world_min.x).max(1.0);
        let world_span_z = (world_max.z - world_min.z).max(1.0);
        let shroud_snapshot = self.shroud_visibility_snapshot_for_player(player_id);

        for (id, obj) in self.objects.registered() {
            if obj.is_alive()
                && (obj.is_kind_of(KindOf::Selectable) || obj.is_kind_of(KindOf::Structure))
                && self.is_object_visible_on_minimap_for_player(
                    *id,
                    obj,
                    player_id,
                    shroud_snapshot.as_ref(),
                )
            {
                // Normalize position to 0.0-1.0 range based on world dimensions
                let normalized_x =
                    ((obj.get_position().x - world_min.x) / world_span_x).clamp(0.0, 1.0);
                let normalized_y =
                    ((obj.get_position().z - world_min.z) / world_span_z).clamp(0.0, 1.0);

                let color = match obj.team {
                    Team::USA => color_for_player(1),
                    Team::China => color_for_player(0),
                    Team::GLA => color_for_player(4),
                    Team::Neutral => color_for_player(7),
                };

                let size = if obj.is_kind_of(KindOf::Structure) {
                    4.0
                } else {
                    2.0
                };

                minimap_unit_dots.push(MinimapDot::normalized(
                    normalized_x,
                    normalized_y,
                    color,
                    size,
                ));
            }
        }

        let minimap_beacons: Vec<_> = receiving_minimap_beacon_entries(self)
            .into_iter()
            .map(|(owner, position)| {
                let normalized_x = ((position.x - world_min.x) / world_span_x).clamp(0.0, 1.0);
                let normalized_y = ((position.z - world_min.z) / world_span_z).clamp(0.0, 1.0);
                MinimapDot::normalized(
                    normalized_x,
                    normalized_y,
                    color_for_player(owner as u8),
                    4.0,
                )
            })
            .collect();

        // Use WW3D-synchronized time
        let game_time = self.get_total_play_time();

        let player_name = player
            .map(|p| p.name.clone())
            .unwrap_or_else(|| format!("Commander {}", player_id + 1));

        let mut ui_state = GameUIState::default();
        ui_state.credits = credits;
        ui_state.power_generated = power_generated;
        ui_state.power_used = power_used;
        ui_state.max_power = max_power;
        ui_state.credits_per_second = credits_per_second;
        ui_state.player_id = player_id;
        ui_state.player_name = player_name;
        ui_state.selected_units = selected_units;
        ui_state.selected_unit_infos = selected_unit_infos;
        // Live path fills panel; production overlay replaces with PresentationFrame.
        ui_state.selection_panel = crate::ui::ControlBarSelectionPanelState::from_unit_infos(
            &ui_state.selected_unit_infos,
        );
        ui_state.build_queue = build_queue;
        ui_state.is_game_paused = self.is_paused;
        ui_state.current_game_time = game_time;
        ui_state.fps = LOGIC_FRAMES_PER_SECOND;
        ui_state.frame_time_ms = 1000.0 / LOGIC_FRAMES_PER_SECOND;
        ui_state.performance_score = 1.0;
        ui_state.minimap_unit_dots = minimap_unit_dots;
        ui_state.minimap_beacons = minimap_beacons.clone();
        ui_state.new_beacons = std::mem::take(&mut self.recent_beacons)
            .into_iter()
            .filter(|p| !crate::command_executor::host_beacon_position_is_hidden(self, *p))
            .collect();
        ui_state.minimap_viewport = crate::ui::default_minimap_viewport();
        ui_state.minimap_view_box = crate::ui::default_minimap_view_box();
        ui_state.minimap_texture_id = None;
        ui_state.minimap_coordinates = Some(crate::graphics::MinimapCoordinates {
            minimap_width: 1.0,
            minimap_height: 1.0,
            world_min,
            world_max,
            screen_pos: Vec2::ZERO,
        });

        // Pull fresh radar updates from GameLogic (typed) and turn them into HUD/radar pings.
        for update in radar_notifier::drain_on(&self.world_services) {
            let pos_world = Vec3::new(update.position.0, 0.0, update.position.1);
            match update.event_type {
                RadarEventType::BaseAttacked => {
                    self.queue_radar_attack_at("Base under attack", pos_world);
                }
                RadarEventType::EnemyDetected => {
                    self.queue_radar_message_at(
                        "Enemy detected",
                        pos_world,
                        radar_notifications::RadarKind::Generic,
                    );
                }
                RadarEventType::UnitCreated => {
                    self.queue_radar_message_at(
                        "Unit ready",
                        pos_world,
                        radar_notifications::RadarKind::Generic,
                    );
                }
                RadarEventType::UnitDestroyed => {
                    self.queue_radar_message_at(
                        "Unit lost",
                        pos_world,
                        radar_notifications::RadarKind::Generic,
                    );
                }
                RadarEventType::BeaconPlaced | RadarEventType::BeaconRemoved => {
                    // Beacon events are already handled via beacon manager; skip to avoid duplicates.
                }
            }
        }

        let radar_entries = self.radar_notifications.drain();
        const RADAR_PING_LIFETIME: f32 = 6.0;
        let mut latest_by_kind: [Option<RadarEntry>; 3] = [None, None, None];
        ui_state.radar_messages = radar_entries
            .iter()
            .map(|entry| entry.text.clone())
            .collect();
        ui_state.radar_events = radar_entries
            .iter()
            .map(|entry| RadarMessageEntry {
                text: entry.text.clone(),
                position: Some(entry.position),
                kind: match entry.kind {
                    radar_notifications::RadarKind::Generic => RadarPingKind::Generic,
                    radar_notifications::RadarKind::Attack => RadarPingKind::Attack,
                    radar_notifications::RadarKind::Ally => RadarPingKind::Ally,
                },
            })
            .collect();
        ui_state.radar_pings = radar_entries
            .iter()
            .filter_map(|entry| {
                let age = (self.get_total_play_time() - entry.timestamp).max(0.0);
                if age > RADAR_PING_LIFETIME {
                    return None;
                }
                // Fade out linearly and add a soft pulse to mimic C++ radar blips.
                let normalized = (1.0 - age / RADAR_PING_LIFETIME).clamp(0.0, 1.0);
                let pulse = 0.5 * (1.0 + (age * std::f32::consts::TAU).cos());
                let intensity = (normalized * 0.6 + pulse * 0.4).clamp(0.0, 1.0);
                Some(RadarPing {
                    position: entry.position,
                    intensity,
                    age_seconds: age,
                    kind: match entry.kind {
                        radar_notifications::RadarKind::Generic => RadarPingKind::Generic,
                        radar_notifications::RadarKind::Attack => RadarPingKind::Attack,
                        radar_notifications::RadarKind::Ally => RadarPingKind::Ally,
                    },
                })
            })
            .collect();
        for entry in radar_entries {
            let idx = match entry.kind {
                radar_notifications::RadarKind::Generic => 0,
                radar_notifications::RadarKind::Attack => 1,
                radar_notifications::RadarKind::Ally => 2,
            };
            let slot = &mut latest_by_kind[idx];
            if slot
                .as_ref()
                .map(|e| entry.timestamp >= e.timestamp)
                .unwrap_or(true)
            {
                *slot = Some(entry);
            }
        }
        if let Some(entry) = latest_by_kind
            .iter()
            .filter_map(|e| e.as_ref())
            .max_by(|a, b| {
                a.timestamp
                    .partial_cmp(&b.timestamp)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        {
            self.last_radar_event = Some(entry.clone());
        }
        ui_state.last_radar_ping = self.last_radar_event.as_ref().map(|e| e.position);
        ui_state.script_messages = self
            .script_broadcasts
            .iter()
            .map(|msg| msg.text.clone())
            .collect();
        ui_state.cinematic_letterbox = self.cinematic_letterbox;
        ui_state.cinematic_text = self.cinematic_text.as_ref().map(|(text, _)| text.clone());
        ui_state.military_caption = self.military_caption.as_ref().map(|(text, _)| text.clone());
        // C++ W3DControlBar / ControlBarCallback:
        // isRadarForced() || (!isRadarHidden() && player->hasRadar())
        // radar_enabled here is script "not hidden"; has_radar is ownership residual.
        let local_has_radar = self
            .local_player_id()
            .and_then(|id| self.get_player(id))
            .map(|p| p.has_radar())
            .unwrap_or(false);
        ui_state.radar_enabled = self.radar_forced || (self.radar_enabled && local_has_radar);
        ui_state.radar_forced = self.radar_forced;
        ui_state.objectives = self.mission_objectives.clone();
        ui_state
    }

    /// Active script broadcast texts residual (presentation freeze).
    pub fn script_broadcast_texts(&self) -> Vec<String> {
        self.script_broadcasts
            .iter()
            .map(|msg| msg.text.clone())
            .collect()
    }

    /// Pending script messages this frame (presentation freeze; non-draining).
    pub fn peek_new_script_messages(&self) -> &[String] {
        &self.new_script_messages
    }

    pub fn cinematic_letterbox(&self) -> bool {
        self.cinematic_letterbox
    }

    #[cfg(test)]
    pub(crate) fn set_cinematic_letterbox(&mut self, enabled: bool) {
        self.cinematic_letterbox = enabled;
    }

    pub fn cinematic_text(&self) -> Option<&str> {
        self.cinematic_text.as_ref().map(|(t, _)| t.as_str())
    }

    /// C++ FONT_NAME leftover for `doDisplayCinematicText`.
    pub fn cinematic_font(&self) -> Option<&str> {
        self.cinematic_font.as_deref()
    }

    pub fn military_caption_text(&self) -> Option<&str> {
        self.military_caption.as_ref().map(|(t, _)| t.as_str())
    }

    /// Remaining military caption lifetime in milliseconds (0 if expired/absent).
    pub fn military_caption_remaining_ms(&self) -> Option<i32> {
        self.military_caption.as_ref().map(|(_, expiry)| {
            let rem = (*expiry - self.get_total_play_time()).max(0.0);
            (rem * 1000.0).round() as i32
        })
    }

    /// Remaining cinematic text lifetime in milliseconds.
    pub fn cinematic_text_remaining_ms(&self) -> Option<i32> {
        self.cinematic_text.as_ref().map(|(_, expiry)| {
            let rem = (*expiry - self.get_total_play_time()).max(0.0);
            (rem * 1000.0).round() as i32
        })
    }

    pub fn radar_script_enabled(&self) -> bool {
        self.radar_enabled
    }

    pub fn radar_forced(&self) -> bool {
        self.radar_forced
    }

    /// Push a script/UI message residual (broadcast + new-message feed).
    pub fn push_script_ui_message<S: Into<String>>(&mut self, message: S) {
        let msg = message.into();
        if msg.is_empty() {
            return;
        }
        self.script_broadcasts.push(ScriptBroadcast {
            text: msg.clone(),
            expires_at: self.get_total_play_time() + 10.0,
        });
        self.new_script_messages.push(msg);
    }

    pub fn set_cinematic_text(&mut self, text: Option<String>) {
        if text.is_none() {
            self.cinematic_font = None;
        }
        self.cinematic_text = text.map(|t| (t, self.get_total_play_time() + 10.0));
    }

    pub fn set_military_caption(&mut self, text: Option<String>) {
        self.military_caption = text.map(|t| (t, self.get_total_play_time() + 10.0));
    }

    pub fn set_radar_forced(&mut self, forced: bool) {
        self.radar_forced = forced;
    }

    pub fn take_new_script_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.new_script_messages)
    }

    /// Admit a command from user/UI input into the authoritative queue.
    /// Admission records the input but does not execute it; the logic-frame
    /// command phase (or an explicit test/harness drain) owns execution.
    pub fn queue_command(&mut self, command: crate::command_system::GameCommand) {
        log::trace!("Queuing command: {:?}", command.command_type);
        self.record_input_command(&command);
        self.command_queue.push_back(command);
    }

    /// Process queued commands
    /// Wave 914: true when command queue has pending authority work.
    #[inline]
    pub fn has_pending_commands(&self) -> bool {
        !self.command_queue.is_empty()
    }

    /// Wave 914/915: process command queue only when non-empty (skip empty dual-write path).
    /// Returns whether any commands were processed.
    #[inline]
    pub fn process_commands_if_needed(&mut self) -> bool {
        self.process_commands_if_needed_with_effects(&mut Default::default())
    }

    pub(crate) fn process_commands_if_needed_with_effects(
        &mut self,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        // C++ Player::update posts MSG_ENABLE_RETALIATION_MODE once per second.
        self.leftover_dispatch_tick();
        if self.command_queue.is_empty() {
            return false;
        }
        self.process_commands_with_effects(ui);
        true
    }

    /// Legacy/test-only convenience: queue one command and synchronously drain
    /// the queue. Real user input must use queue-only admission so execution
    /// remains in the logic-frame command phase.
    #[inline]
    pub fn queue_and_process_command(
        &mut self,
        command: crate::command_system::GameCommand,
    ) -> bool {
        self.queue_and_process_command_with_effects(command, &mut Default::default())
    }

    /// Legacy/test-only effects-lending implementation of the synchronous
    /// queue-and-drain compatibility path. Never use it for real user input.
    pub(crate) fn queue_and_process_command_with_effects(
        &mut self,
        command: crate::command_system::GameCommand,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.queue_command(command);
        self.process_commands_if_needed_with_effects(ui)
    }

    /// Explicit synchronous command drain for tests and runtime harnesses.
    /// The driving frame schedule calls the command-phase path instead of
    /// treating input-time admission as execution authority.
    pub fn process_commands(&mut self) {
        self.process_commands_with_effects(&mut Default::default());
    }

    /// The driving native phase lends UI across each queued command and its
    /// immediate factory callbacks. Recorder/replay admission stays in order.
    pub(crate) fn process_commands_with_effects(
        &mut self,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        // The recorder observes this driving world even outside a full tick.
        let state_crc = if self.replay_pending.logic_crc_due_owned(self.frame) {
            self.logic_crc()
        } else {
            0
        };
        let local_player_index = self.local_player_id().map_or(-1, |id| id as i32);
        self.replay_pending.flush_owned(
            self.frame,
            &mut self.command_queue,
            state_crc,
            local_player_index,
            None,
        );
        while let Some(command) = self.command_queue.pop_front() {
            self.execute_command_with_effects(command, ui.reborrow());
        }
    }
    // Explicit UI-only adapter for standalone callers; native roots lend both domains.
    pub(crate) fn process_commands_with_ui(
        &mut self,
        ui: &mut Option<&mut dyn crate::game_logic::ScriptUiEffects>,
    ) {
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: None,
            script_events: None,
            partition: None,
            pose_triggers: None,
            audio: None,
            terrain: None,
            ui: ui
                .as_mut()
                .map(|ui| &mut **ui as &mut dyn crate::game_logic::ScriptUiEffects),
            #[cfg(feature = "game_client")]
            headless_particles: None,
            view: None,
        };
        self.process_commands_with_effects(&mut effects)
    }

    /// Snapshot number of active beacons (used by HUD to clear highlights).

    /// Object IDs currently following a path (pathfinding step residual).
    ///
    /// Prefer this over iterating every object key each frame.
    pub fn object_ids_with_active_path(&self) -> Vec<ObjectId> {
        self.objects
            .registered()
            .filter(|(_, o)| {
                o.is_alive()
                    && !o.movement.path.is_empty()
                    && o.movement.path_cursor.current().is_some()
            })
            .map(|(&id, _)| id)
            .collect()
    }

    /// Peek beacon placements queued this frame (HUD bloom residual).
    pub fn recent_beacons(&self) -> &[glam::Vec3] {
        &self.recent_beacons
    }

    /// Drain beacon placements queued this frame (presentation / UI residual).
    pub fn drain_recent_beacons(&mut self) -> Vec<glam::Vec3> {
        std::mem::take(&mut self.recent_beacons)
    }

    pub fn beacon_count(&self) -> usize {
        receiving_minimap_beacon_entries(self).len()
    }

    /// C++ `ThingTemplate` geometry used by `iteratePotentialCollisions`.
    /// Returns (major, minor, is_box).
    pub(crate) fn structure_place_footprint(&self, template_name: &str) -> (f32, f32, bool) {
        if let Some(tmpl) = self.templates.get(template_name) {
            // Programmatic templates have no typed admitted definition; retain
            // their own authored geometry before consulting the admitted facts.
            if tmpl.geometry_info.authored {
                let g = &tmpl.geometry_info;
                let is_box = matches!(g.geom_type, crate::game_logic::HostGeometryType::Box);
                let major = g.major_radius.max(1.0);
                let minor = if is_box {
                    g.minor_radius.max(1.0)
                } else {
                    major
                };
                return (major, minor, is_box);
            }
            if let Some((_, footprint)) = tmpl.placement_preview_facts() {
                return footprint;
            }
        }
        if let Some(plan) = self
            .receiving_module_content
            .as_ref()
            .and_then(|content| content.admitted_template(template_name))
        {
            let geometry = plan.template().get_template_geometry_info();
            let major = geometry.major_radius().max(1.0);
            let is_box = matches!(
                geometry.geometry_type,
                game_engine::common::system::geometry::GeometryType::Box
            );
            let minor = if is_box {
                geometry.minor_radius().max(1.0)
            } else {
                major
            };
            return (major, minor, is_box);
        }
        let r = crate::game_logic::host_production_buildable_command_residual::STRUCTURE_PLACE_CLEARANCE_RESIDUAL * 0.5;
        (r, r, false)
    }

    /// C++ `GeometryInfo::getMaxHeightAbovePosition` of the template geometry
    /// used by `iteratePotentialCollisions`, following the same resolution
    /// chain as `structure_place_footprint`.
    pub(crate) fn structure_place_max_height_above(&self, template_name: &str) -> f32 {
        if let Some(tmpl) = self.templates.get(template_name) {
            if tmpl.geometry_info.authored {
                return tmpl.geometry_info.max_height_above_position();
            }
        }
        if let Some(plan) = self
            .receiving_module_content
            .as_ref()
            .and_then(|content| content.admitted_template(template_name))
        {
            return plan
                .template()
                .get_template_geometry_info()
                .get_max_height_above_position();
        }
        // Residual fallback: the footprint radius doubles as vertical extent.
        let (major, _, _) = self.structure_place_footprint(template_name);
        major
    }

    pub(crate) fn factory_exit_widths(&self, template_name: &str) -> (f32, f32) {
        if let Some(template) = self.templates.get(template_name) {
            if let Some(widths) = template.factory_exit_widths() {
                return widths;
            }
        }
        self.receiving_module_content
            .as_ref()
            .and_then(|content| content.admitted_template(template_name))
            .map(|plan| {
                let template = plan.template();
                (
                    template.get_factory_exit_width(),
                    template.get_factory_extra_bib_width(),
                )
            })
            .unwrap_or((0.0, 0.0))
    }

    pub(crate) fn placement_preview_facts(&self, template_name: &str) -> (f32, (f32, f32)) {
        let Some(template) = self.templates.get(template_name) else {
            return (0.0, (30.0, 30.0));
        };

        let typed_facts = template.placement_preview_facts();
        let angle = typed_facts.map(|(angle, _)| angle).unwrap_or(0.0);
        if template.geometry_info.authored {
            let geometry = &template.geometry_info;
            let major = geometry.major_radius.max(1.0);
            let minor = if matches!(geometry.geom_type, crate::game_logic::HostGeometryType::Box) {
                geometry.minor_radius.max(1.0)
            } else {
                major
            };
            return (angle, (major, minor));
        }

        typed_facts
            .map(|(_, (major, minor, _))| (angle, (major, minor)))
            .unwrap_or((angle, (30.0, 30.0)))
    }

    pub(crate) fn structure_place_radius_for_template(&self, template_name: &str) -> f32 {
        let (major, minor, is_box) = self.structure_place_footprint(template_name);
        if is_box {
            (major * major + minor * minor).sqrt()
        } else {
            major
        }
    }

    /// Structure placement radius residual for LBC_OBJECTS_IN_THE_WAY.
    pub(in super::super) fn structure_place_radius(obj: &Object) -> f32 {
        if (*obj.geometry_info()).authored {
            return (*obj.geometry_info()).bounding_circle_radius().max(1.0);
        }
        if obj.selection_radius > 1.0 {
            obj.selection_radius
        } else {
            crate::game_logic::host_production_buildable_command_residual::STRUCTURE_PLACE_CLEARANCE_RESIDUAL
                * 0.5
        }
    }

    /// C++ BuildAssistant::isLocationLegalToBuild residual (subset).
    ///
    /// Checks world bounds, living structure overlap, and for supply centers
    /// LBC_TOO_CLOSE_TO_SUPPLIES vs SUPPLY_SOURCE residual. Fail-closed vs full
    /// terrain slope / shroud graph.
    pub fn legal_build_code_at(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
    ) -> u32 {
        self.legal_build_code_at_for_builder(team, position, template_name, None)
    }

    /// C++ isLocationLegalToBuild with optional builder for CLEAR_PATH residual.
    /// Confirm-place: IGNORE_STEALTHED | FAIL_STEALTHED_WITHOUT_FEEDBACK.
    pub fn legal_build_code_at_for_builder(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
    ) -> u32 {
        self.legal_build_code_at_for_builder_with_effects(
            team,
            position,
            template_name,
            builder_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn legal_build_code_at_for_builder_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_production_buildable_command_residual::{
            LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK, LOCAL_LEGAL_IGNORE_STEALTHED,
        };
        self.legal_build_code_at_for_builder_ex_with_effects(
            team,
            position,
            template_name,
            builder_id,
            LOCAL_LEGAL_IGNORE_STEALTHED | LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK,
            effects,
        )
    }

    /// Preview ghost: IGNORE_STEALTHED so unseen stealthed units do not redden.
    pub fn legal_build_code_at_for_preview(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
    ) -> u32 {
        self.legal_build_code_at_for_preview_with_effects(
            team,
            position,
            template_name,
            builder_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn legal_build_code_at_for_preview_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_production_buildable_command_residual::LOCAL_LEGAL_IGNORE_STEALTHED;
        self.legal_build_code_at_for_builder_ex_with_effects(
            team,
            position,
            template_name,
            builder_id,
            LOCAL_LEGAL_IGNORE_STEALTHED,
            effects,
        )
    }

    pub fn legal_build_code_at_for_builder_ex(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
        options: u32,
    ) -> u32 {
        self.legal_build_code_at_for_builder_ex_with_effects(
            team,
            position,
            template_name,
            builder_id,
            options,
            &mut Default::default(),
        )
    }

    pub(crate) fn legal_build_code_at_for_builder_ex_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
        options: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        // Existing angleless callers retain their authored view-angle policy.
        // Resolve it once; explicit commands bypass this compatibility route.
        let orientation = self
            .templates
            .get(template_name)
            .and_then(ThingTemplate::placement_preview_facts)
            .map(|(angle, _)| angle)
            .unwrap_or(0.0);
        self.legal_build_code_at_angle_for_builder_ex_with_effects(
            team,
            position,
            template_name,
            orientation,
            builder_id,
            options,
            effects,
        )
    }

    /// C++ BuildAssistant footprint legality receives the command's facing.
    /// This is the same borrowed query used by previews and confirm placement,
    /// with explicit orientation rather than ambient placement-view discovery.
    pub(crate) fn legal_build_code_at_angle_for_builder_ex(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        orientation: f32,
        builder_id: Option<ObjectId>,
        options: u32,
    ) -> u32 {
        self.legal_build_code_at_angle_for_builder_ex_with_effects(
            team,
            position,
            template_name,
            orientation,
            builder_id,
            options,
            &mut Default::default(),
        )
    }

    pub(crate) fn legal_build_code_at_angle_for_builder_ex_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        orientation: f32,
        builder_id: Option<ObjectId>,
        options: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        self.legal_build_code_at_angle_with_player(
            team,
            position,
            template_name,
            orientation,
            builder_id,
            options,
            None,
            effects,
        )
    }

    /// AIPlayer passes its own player separately from the optional builder.
    pub fn is_location_legal_to_build_for_ai(
        &self,
        player_id: u32,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
    ) -> bool {
        let Some(player) = self.players.get(&player_id) else {
            return false;
        };
        use crate::game_logic::host_production_buildable_command_residual::{
            LBC_OK, LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK, LOCAL_LEGAL_IGNORE_STEALTHED,
        };
        let orientation = self
            .templates
            .get(template_name)
            .and_then(ThingTemplate::placement_preview_facts)
            .map(|(angle, _)| angle)
            .unwrap_or(0.0);
        self.legal_build_code_at_angle_with_player(
            player.team,
            position,
            template_name,
            orientation,
            builder_id,
            LOCAL_LEGAL_IGNORE_STEALTHED | LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK,
            Some(player_id),
            &mut Default::default(),
        ) == LBC_OK
    }

    fn legal_build_code_at_angle_with_player(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        orientation: f32,
        builder_id: Option<ObjectId>,
        options: u32,
        spacing_player: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_production_buildable_command_residual::{
            cell_shroud_blocks_build_residual, legal_build_objects_in_the_way_residual,
        };
        use crate::game_logic::host_structure_economy_residual::SUPPLY_BUILD_BORDER;
        let (min, max) = self.world_bounds();
        // Use real map extent (no generous pad) for C++ off-map / edge residual.
        let min_x = min.x;
        let max_x = max.x;
        let min_z = min.z;
        let max_z = max.z;
        let in_bounds = position.x.is_finite()
            && position.z.is_finite()
            && position.x >= min_x
            && position.x <= max_x
            && position.z >= min_z
            && position.z <= max_z;
        let (_, extra_bib) = self.factory_exit_widths(template_name);
        let place_r = self.structure_place_radius_for_template(template_name) + extra_bib.max(0.0);
        // C++ BuildAssistant::isLocationClearOfObjects queries
        // iteratePotentialCollisions with the template geometry at the
        // placement angle (BuildAssistant.cpp:648-651), so the overlap test
        // below uses the authored footprint shape, not a center-distance sum.
        let (query_major, query_minor, query_is_box) =
            self.structure_place_footprint(template_name);
        let placement_angle = orientation;
        let query_shape = PlacementShape {
            x: position.x,
            z: position.z,
            y: position.y,
            height: self.structure_place_max_height_above(template_name),
            angle: placement_angle,
            geom_type: if query_is_box {
                crate::game_logic::HostGeometryType::Box
            } else {
                crate::game_logic::HostGeometryType::Cylinder
            },
            major: query_major,
            minor: query_minor,
        };
        use crate::game_logic::host_production_buildable_command_residual::{
            LOCAL_LEGAL_CLEAR_PATH, LOCAL_LEGAL_NO_ENEMY_OBJECT_OVERLAP,
            LOCAL_LEGAL_NO_OBJECT_OVERLAP, LOCAL_LEGAL_SHROUD_REVEALED,
            LOCAL_LEGAL_TERRAIN_RESTRICTIONS,
        };
        // Existing preview/confirm callers supply only stealth options and
        // already rely on the full checks. The ordinary AI explicitly passes
        // BuildAssistant's two source option sets.
        let explicit_checks =
            options & (LOCAL_LEGAL_NO_OBJECT_OVERLAP | LOCAL_LEGAL_NO_ENEMY_OBJECT_OVERLAP) != 0;
        let checks = |flag| !explicit_checks || options & flag != 0;
        let only_check_enemies = options == LOCAL_LEGAL_NO_ENEMY_OBJECT_OVERLAP;
        let builder = builder_id.and_then(|id| self.objects.get(&id));
        let mut blockers: Vec<(f32, f32, f32)> = Vec::new();
        let mut blocker_ids: Vec<ObjectId> = Vec::new();
        // C++ BuildAssistant.cpp:949-968: supply sources are collision-tested
        // with their exact (expanded) footprint geometry, so the shapes —
        // not center radii — are collected here.
        let mut supply_sources: Vec<PlacementShape> = Vec::new();
        let mut stealth_fail_no_bib = false;
        let mut busy_ally_in_way = false;
        for obj in self.objects.registered_values() {
            if !obj.is_alive() {
                continue;
            }
            if obj.is_kind_of(KindOf::Mine) {
                continue;
            }
            // C++ BuildAssistant.cpp:685-692 isRemovableForConstruction:
            // SHRUBBERY (retail trees/bushes author `KindOf = SHRUBBERY
            // IMMOBILE …`, NatureProp.ini) and CLEARED_BY_BUILD objects are
            // bulldozed at construction — they never block placement even
            // though they carry IMMOBILE. (Effectively-dead objects were
            // already skipped by the is_alive gate above.)
            if obj.is_kind_of(KindOf::Shrubbery) || obj.is_kind_of(KindOf::ClearedByBuild) {
                continue;
            }
            // C++ BuildAssistant.cpp:689-691: inert things (radiation
            // fields, pings, projectile streams) never block either.
            if obj.is_kind_of(KindOf::Inert) {
                continue;
            }
            let p = obj.get_position();
            let r = Self::structure_place_radius(obj)
                + self.factory_exit_widths(&obj.template_name).1.max(0.0);
            if obj.is_kind_of(KindOf::SupplySource) {
                let geometry = &(*obj.geometry_info());
                supply_sources.push(if geometry.authored {
                    PlacementShape {
                        x: p.x,
                        z: p.z,
                        y: p.y,
                        height: geometry.max_height_above_position(),
                        angle: obj.get_orientation(),
                        geom_type: geometry.geom_type,
                        major: geometry.major_radius.max(1.0),
                        minor: geometry.minor_radius.max(1.0),
                    }
                } else {
                    let fallback = r.max(10.0);
                    PlacementShape {
                        x: p.x,
                        z: p.z,
                        y: p.y,
                        height: fallback,
                        angle: obj.get_orientation(),
                        geom_type: crate::game_logic::HostGeometryType::Cylinder,
                        major: fallback,
                        minor: fallback,
                    }
                });
            }
            // C++ BuildAssistant.cpp:642-742 isLocationClearOfObjects:
            // reject immobile, disabled, and ENEMY. Mines are ignored.
            let rel = builder
                .map(|b| self.object_relationship(b, obj))
                .unwrap_or(game_engine::common::game_common::Relationship::Neutral);
            // Patch 1.01: allied USING_ABILITY / isBusy cannot be scooted.
            if rel == game_engine::common::game_common::Relationship::Allies
                && (obj.status.using_ability
                    || matches!(
                        obj.ai_state(),
                        crate::game_logic::AIState::SpecialAbility
                            | crate::game_logic::AIState::Capturing
                    ))
            {
                let dx = p.x - position.x;
                let dz = p.z - position.z;
                let overlap = if explicit_checks {
                    xy_shapes_collide(
                        &query_shape,
                        &ordinary_build_site::placement_shape_for_object(obj),
                    )
                } else {
                    dx * dx + dz * dz < (place_r + r) * (place_r + r)
                };
                if overlap {
                    busy_ally_in_way = true;
                }
            }
            // C++ BuildAssistant.cpp:663-679 IGNORE_STEALTHED: an unseen
            // stealthed non-ally is skipped outright — unless
            // FAIL_STEALTHED_WITHOUT_FEEDBACK is set, in which case it merely
            // suppresses feedbackWithFailure and the object still has to
            // qualify as an immobile/disabled/enemy blocker whose shape
            // exactly overlaps the footprint (iteratePotentialCollisions) to
            // fail the placement.
            let mut stealth_no_feedback = false;
            if rel != game_engine::common::game_common::Relationship::Allies && obj.is_effectively_stealthed() {
                use crate::game_logic::host_production_buildable_command_residual::{
                    LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK, LOCAL_LEGAL_IGNORE_STEALTHED,
                };
                if options & LOCAL_LEGAL_IGNORE_STEALTHED != 0 {
                    if options & LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK != 0 {
                        stealth_no_feedback = true;
                    } else {
                        continue;
                    }
                }
            }
            // C++ BuildAssistant.cpp:704-742 isLocationClearOfObjects rejects
            // exactly KINDOF_IMMOBILE (any relationship — they cannot move out
            // of the way), isDisabled() objects, and ENEMIES. Mobile
            // allied/neutral objects (dozer standing on the pad, neutral
            // crews) are NOT hard blockers here: BuildAssistant
            // moveObjectsForConstruction shoves them at place time. The old
            // `is_kind_of(Structure)` class ringed every real-map base with
            // immovable-looking neutral tech/civilian structures and failed
            // every pad with LBC_OBJECTS_IN_THE_WAY (construct_fail_no_building).
            let immobile = obj.is_kind_of(KindOf::Immobile);
            if only_check_enemies && immobile && builder.is_some()
                && rel != game_engine::common::game_common::Relationship::Enemies
            {
                continue;
            }
            let blocks = immobile || obj.is_disabled()
                || rel == game_engine::common::game_common::Relationship::Enemies;
            if blocks {
                // C++ PartitionFilterWouldCollide::allow
                // (PartitionManager.cpp:5149-5172): an object only blocks when
                // its shape actually overlaps the template geometry at the
                // placement angle (xy_collideTest_Circle_Circle / Rect_Rect /
                // Rect_Circle), not on a center-distance radius sum. Objects
                // without authored geometry keep the port's radius residual
                // as a circle shape.
                let obj_shape = if (*obj.geometry_info()).authored {
                    let geometry = &(*obj.geometry_info());
                    PlacementShape {
                        x: p.x,
                        z: p.z,
                        y: p.y,
                        height: geometry.max_height_above_position(),
                        angle: obj.get_orientation(),
                        geom_type: geometry.geom_type,
                        major: geometry.major_radius.max(1.0),
                        minor: geometry.minor_radius.max(1.0),
                    }
                } else {
                    PlacementShape {
                        x: p.x,
                        z: p.z,
                        y: p.y,
                        // Residual: the fallback cylinder's vertical extent is
                        // its radius, matching the template fallback residual.
                        height: r,
                        angle: obj.get_orientation(),
                        geom_type: crate::game_logic::HostGeometryType::Cylinder,
                        major: r,
                        minor: r,
                    }
                };
                if xy_shapes_collide(&query_shape, &obj_shape) {
                    // C++ BuildAssistant.cpp:709-747: a stealthed blocker
                    // under FAIL_STEALTHED_WITHOUT_FEEDBACK still fails the
                    // placement here — on the same exact-overlap,
                    // immobile/disabled/enemy terms as any other blocker —
                    // but yields LBC_GENERIC_FAILURE with no bib feedback.
                    if stealth_no_feedback {
                        stealth_fail_no_bib = true;
                    } else {
                        blockers.push((p.x, p.z, r));
                        blocker_ids.push(obj.id);
                    }
                }
            }
        }

        // C++ runs a second nearby-structure query even when no object touches
        // the candidate footprint. Its expanded bounds and exits are distinct
        // from the ordinary obstruction query above.
        let mut factory_in_way = false;
        if !only_check_enemies {
            let (mut my_exit_width, mut my_extra) = self.factory_exit_widths(template_name);
            // BuildAssistant.cpp:762-770: only an explicitly supplied
            // skirmish-AI player expands the candidate's bounds. A builder's
            // owner alone is not enough: dozer execution passes NULL here.
            if spacing_player
                .and_then(|id| self.players.get(&id))
                .is_some_and(|player| player.map_side.is_skirmish_ai)
            {
                let minimum = 3.0 * generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
                if my_extra < minimum {
                    my_extra = minimum;
                    my_exit_width = (my_exit_width - my_extra).max(0.0);
                }
            }
            let my_bounds = factory_expanded_bounds(&query_shape, my_extra, my_extra);
            let my_exit = factory_exit_shape(&query_shape, my_exit_width);
            let range = 2.0 * (query_major + query_minor);
            for obj in self.objects.registered_values() {
                if !obj.is_alive()
                    || !obj.is_kind_of(KindOf::Structure)
                    || obj.is_kind_of(KindOf::Shrubbery)
                    || obj.is_kind_of(KindOf::ClearedByBuild)
                {
                    continue;
                }
                let rel = builder
                    .map(|b| self.object_relationship(b, obj))
                    .unwrap_or(game_engine::common::game_common::Relationship::Neutral);
                if options & crate::game_logic::host_production_buildable_command_residual::LOCAL_LEGAL_IGNORE_STEALTHED != 0
                    && rel != game_engine::common::game_common::Relationship::Allies
                    && obj.is_effectively_stealthed()
                {
                    continue;
                }
                let p = obj.get_position();
                let geometry = &(*obj.geometry_info());
                let his_shape = PlacementShape {
                    x: p.x,
                    z: p.z,
                    y: p.y,
                    height: if geometry.authored {
                        geometry.max_height_above_position()
                    } else {
                        Self::structure_place_radius(obj)
                    },
                    angle: obj.get_orientation(),
                    geom_type: if geometry.authored {
                        geometry.geom_type
                    } else {
                        crate::game_logic::HostGeometryType::Cylinder
                    },
                    major: if geometry.authored {
                        geometry.major_radius.max(1.0)
                    } else {
                        Self::structure_place_radius(obj)
                    },
                    minor: if geometry.authored {
                        geometry.minor_radius.max(1.0)
                    } else {
                        Self::structure_place_radius(obj)
                    },
                };
                let dx = p.x - position.x;
                let dz = p.z - position.z;
                let radius = range + his_shape.bounding_radius();
                if dx * dx + dz * dz > radius * radius {
                    continue;
                }
                let (his_exit_width, his_extra) = self.factory_exit_widths(&obj.template_name);
                // BuildAssistant.cpp:827 uses myExtraWidth for an existing box's
                // minor radius, while its major radius uses hisExtraWidth.
                let his_bounds = factory_expanded_bounds(&his_shape, his_extra, my_extra);
                let his_exit = factory_exit_shape(&his_shape, his_exit_width);
                let bounds_overlap = xy_shapes_collide(&his_bounds, &my_bounds);
                let immobile = obj.is_kind_of(KindOf::Immobile);
                let exit_overlap = immobile
                    && (my_exit
                        .as_ref()
                        .is_some_and(|exit| xy_shapes_collide(&his_bounds, exit))
                        || his_exit
                            .as_ref()
                            .is_some_and(|exit| xy_shapes_collide(exit, &my_bounds))
                        || my_exit
                            .as_ref()
                            .zip(his_exit.as_ref())
                            .is_some_and(|(mine, his)| xy_shapes_collide(his, mine)));
                if bounds_overlap || exit_overlap {
                    factory_in_way = true;
                    if !blocker_ids.contains(&obj.id) {
                        blocker_ids.push(obj.id);
                    }
                    break;
                }
            }
        }

        let in_way = busy_ally_in_way
            || factory_in_way
            || legal_build_objects_in_the_way_residual(
                (position.x, position.z),
                place_r,
                &blockers,
            );
        if stealth_fail_no_bib {
            return crate::game_logic::host_production_buildable_command_residual::LBC_GENERIC_FAILURE;
        }
        // C++ BuildAssistant.cpp:683-688 returns OBJECTS_IN_THE_WAY for a busy
        // ally BEFORE any addFactionBib, so that case adds no bibs here either.
        // C++ parity note (W3DBibBuffer.cpp:279-285 + BuildAssistant.cpp:713):
        // the add is a per-owner UPDATE (addBib dedupes by object id) and the
        // sync inside PRUNES Object-kind bibs that are no longer current
        // blockers, so dragging the placement around cannot grow the bib set
        // unboundedly and stale highlight rectangles disappear as soon as the
        // cursor leaves the blocked spot.
        if !busy_ally_in_way {
            self.bib_blocking_objects_for_build_with_effects(position, &blocker_ids, effects);
        }
        // KINDOF_CANNOT_BUILD_NEAR_SUPPLIES bit, rather than assigning the
        // rule to every supply-looking basename. C++ BuildAssistant.cpp:944-968:
        // templates locate the CLOSEST supply source inside
        // boundingCircle + SupplyBuildBorder*2 and collide the unexpanded
        // template geometry at the placement angle against that source's
        // footprint expanded by the INI SupplyBuildBorder. Every other
        // supply source is irrelevant, and a center-distance circle test
        // cannot reproduce the rotated-box result.
        let too_close = if self
            .templates
            .get(template_name)
            .is_some_and(|template| template.is_kind_of(KindOf::CannotBuildNearSupplies))
        {
            let border = if self.map_loaded {
                self.world_services
                    .common()
                    .system
                    .runtime_global_data
                    .read()
                    .supply_build_border
            } else {
                SUPPLY_BUILD_BORDER
            };
            if border > 0.0 {
                let range = query_shape.bounding_radius() + border * 2.0;
                // C++ getClosestObject(FROM_BOUNDINGSPHERE_2D): nearest by
                // boundary-to-boundary distance, inside the range gate.
                let closest = supply_sources
                    .iter()
                    .map(|shape| {
                        let dx = shape.x - position.x;
                        let dz = shape.z - position.z;
                        let dist =
                            (dx * dx + dz * dz).sqrt() - shape.bounding_radius();
                        (dist, shape)
                    })
                    .filter(|(dist, _)| *dist < range)
                    .min_by(|(a, _), (b, _)| {
                        a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
                    });
                closest.is_some_and(|(_, source)| {
                    // GeometryInfo::expandFootprint grows both radii.
                    let expanded = PlacementShape {
                        x: source.x,
                        z: source.z,
                        y: source.y,
                        height: source.height,
                        angle: source.angle,
                        geom_type: source.geom_type,
                        major: source.major + border,
                        minor: source.minor + border,
                    };
                    xy_shapes_collide(&query_shape, &expanded)
                })
            } else {
                false
            }
        } else {
            false
        };
        // C++ SHROUD_REVEALED residual: require CELLSHROUD_CLEAR for human build.
        // When fog_of_war is off or no shroud grid is initialized, fail-open (clear).
        let shrouded = if !checks(LOCAL_LEGAL_SHROUD_REVEALED) || !self.skirmish_rules.fog_of_war {
            false
        } else {
            let player_id = builder_id
                .and_then(|id| self.objects.get(&id))
                .and_then(|builder| builder.owner_player_id)
                .or_else(|| self.unique_player_id_for_team(team))
                .unwrap_or(0);
            let clear = self.is_build_location_shroud_clear(player_id, position);
            cell_shroud_blocks_build_residual(clear)
        };
        let no_clear = checks(LOCAL_LEGAL_CLEAR_PATH)
            && builder_id.is_some_and(|id| !self.builder_has_clear_path_to(id, position));
        use crate::game_logic::host_production_buildable_command_residual::LBC_OK;
        let preceding = crate::game_logic::host_production_buildable_command_residual::legal_build_code_from_checks_with_path_residual(
            in_bounds, shrouded, in_way, too_close, no_clear, false, false, false,
        );
        if preceding != LBC_OK || !checks(LOCAL_LEGAL_TERRAIN_RESTRICTIONS) {
            return preceding;
        }
        self.placement_terrain_code(position, &query_shape)
    }

    /// C++ `TheTerrainVisual->addFactionBib(them, TRUE)` on the blocking
    /// object (BuildAssistant.cpp:713-738). W3DBibBuffer::addBib
    /// (W3DBibBuffer.cpp:279-285) updates the bib in place per object id, and
    /// the sync below prunes Object-kind bibs from earlier preview frames that
    /// are no longer current blockers, so the preview set stays bounded.
    pub(crate) fn bib_blocking_objects_for_build(
        &self,
        _position: glam::Vec3,
        blocker_ids: &[ObjectId],
    ) {
        self.bib_blocking_objects_for_build_with_effects(
            _position,
            blocker_ids,
            &mut Default::default(),
        )
    }

    pub(crate) fn bib_blocking_objects_for_build_with_effects(
        &self,
        _position: glam::Vec3,
        blocker_ids: &[ObjectId],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(visual) = effects.terrain.as_mut() else {
            return;
        };
        {
            for id in blocker_ids {
                let Some(obj) = self.objects.get(id) else {
                    continue;
                };
                if !obj.is_alive() {
                    continue;
                }
                let p = obj.get_position();
                let angle = obj.get_orientation();
                let transform = glam::Mat4::from_translation(glam::Vec3::new(p.x, p.y, p.z))
                    * glam::Mat4::from_rotation_y(angle);
                let (major, minor, is_box) = {
                    let g = &(*obj.geometry_info());
                    if g.authored {
                        (
                            g.major_radius.max(1.0),
                            g.minor_radius.max(1.0),
                            g.minor_radius > 0.0 && (g.major_radius - g.minor_radius).abs() > 0.01,
                        )
                    } else {
                        let r = Self::structure_place_radius(obj).max(1.0);
                        (r, r, false)
                    }
                };
                visual.placement_bib(id.0, transform, major, minor, is_box);
            }
            // Bound the session: drop Object-kind bibs that were added by
            // earlier preview frames but are no longer in the blocker set.
            let owners: Vec<u32> = blocker_ids.iter().map(|id| id.0).collect();
            visual.retain_placement_bibs(&owners);
        }
    }

    /// C++ `InGameUI::destroyPlacementIcons` (InGameUI.cpp:2933-2948) ends a
    /// placement with `removeAllBibs`; `W3DBibBuffer::removeHighlighting`
    /// (W3DBibBuffer.cpp:266-272) clears the highlight flags. Wired to the two
    /// host placement-end events reachable here:
    ///   * commit — `move_objects_for_construction` success,
    ///   * cancel/end-of-preview — `update_ui_state` clears whenever no
    ///     placement is pending, so a last-frame blocked preview cannot leave
    ///     highlight rectangles behind (the audit's yellow grid).
    pub(crate) fn clear_placement_highlight_bibs(&self) {
        self.clear_placement_highlight_bibs_with_effects(&mut Default::default())
    }

    pub(crate) fn clear_placement_highlight_bibs_with_effects(
        &self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Some(visual) = effects.terrain.as_mut() {
            visual.clear_placement_bibs();
        }
    }

    /// C++ BuildAssistant.cpp:472–523 and 1006–1042.
    fn placement_terrain_code(&self, position: glam::Vec3, shape: &PlacementShape) -> u32 {
        use crate::game_logic::host_production_buildable_command_residual::{
            LBC_NOT_FLAT_ENOUGH, LBC_OK, LBC_RESTRICTED_TERRAIN,
        };
        use crate::game_logic::host_structure_economy_residual::{
            ALLOWED_HEIGHT_VARIATION_FOR_BUILDING, MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD,
        };
        use game_engine::common::system::build_assistant::visit_footprint_samples;
        use generals_game_domain::terrain::MAP_XY_FACTOR;
        use generals_sim::pathfinding::{PathfindCellType, PathfindLayerEnum};

        let owner = self.world_services.terrain();
        let terrain = owner.read().unwrap_or_else(|error| error.into_inner());
        let grid = &self.pathfinding_system.grid;
        let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            terrain.geometry(),
            self.map_loaded,
            self.terrain.as_ref(),
            grid,
        );
        if grid.layer_for_destination(position, &ground) != PathfindLayerEnum::Ground {
            return LBC_RESTRICTED_TERRAIN;
        }

        let (min, max) = self.world_bounds();
        let (edge, allowed_variation) = if self.map_loaded {
            let data = self
                .world_services
                .common()
                .system
                .runtime_global_data
                .read();
            (
                data.min_dist_from_edge_of_map_for_build,
                data.allowed_height_variation_for_building,
            )
        } else {
            (
                MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD,
                ALLOWED_HEIGHT_VARIATION_FOR_BUILDING,
            )
        };
        let circular = shape.geom_type != crate::game_logic::HostGeometryType::Box;
        let depth = if circular { shape.major } else { shape.minor };
        let mut high = f32::NEG_INFINITY;
        let mut low = f32::INFINITY;
        // The coarse pass can reject flatness before a restriction that
        // would only be found by the fine pass.
        for resolution in [3.0 * MAP_XY_FACTOR, MAP_XY_FACTOR] {
            let result = visit_footprint_samples(
                (shape.x, shape.z),
                placement_plane_angle(shape.angle),
                (shape.major, depth),
                circular,
                resolution,
                |x, z| {
                    if (edge > 0.0
                        && (x < min.x + edge
                            || x > max.x - edge
                            || z < min.z + edge
                            || z > max.z - edge))
                        || x < min.x
                        || x > max.x
                        || z < min.z
                        || z > max.z
                        || self
                            .terrain
                            .as_ref()
                            .is_some_and(|terrain| terrain.restricts_construction_at(x, z))
                    {
                        return Err(LBC_RESTRICTED_TERRAIN);
                    }
                    let sample = glam::Vec3::new(x, position.y, z);
                    let origin = grid.origin();
                    let size = grid.grid_size();
                    let cell = crate::game_logic::pathfinding::GridPos {
                        x: ((x - origin.x) / size).floor() as i32,
                        y: ((z - origin.z) / size).floor() as i32,
                    };
                    if matches!(
                        grid.cell_type(cell),
                        PathfindCellType::Water
                            | PathfindCellType::Cliff
                            | PathfindCellType::Impassable
                    ) {
                        return Err(LBC_RESTRICTED_TERRAIN);
                    }
                    if let Some(height) = self
                        .terrain_ground_with_height_map(sample, terrain.height_map())
                        .filter(|height| height.is_finite())
                    {
                        high = high.max(height);
                        low = low.min(height);
                    } else if self.map_loaded {
                        return Err(LBC_RESTRICTED_TERRAIN);
                    }
                    Ok(())
                },
            );
            if let Err(code) = result {
                return code;
            }
            if high - low > allowed_variation {
                return LBC_NOT_FLAT_ENOUGH;
            }
        }
        // A small circular footprint can contain no points on either sample grid.
        // C++ accepts it when the other placement checks pass.
        LBC_OK
    }

    /// C++ BuildAssistant::moveObjectsForConstruction (BuildAssistant.cpp:1392-1470).
    /// Candidate set = iteratePotentialCollisions(pos, gi, angle) — filtered by
    /// PartitionFilterWouldCollide (PartitionManager.cpp:3619-3622), the SAME
    /// shape-exact wouldCollide test isLocationClearOfObjects uses, NOT a
    /// radius-sum circle. Query geometry: authored BOX, else BOX(major, major)
    /// (BuildAssistant.cpp:1397-1401). FALSE when a shape-overlapping occupant
    /// is an enemy or has no AI; neutral/allied AI occupants are shoved aside.
    /// Mines, inert, removable, and ALWAYS_SELECTABLE occupants are skipped.
    pub(crate) fn move_objects_for_construction(
        &mut self,
        template_name: &str,
        location: glam::Vec3,
        orientation: f32,
        builder_id: Option<ObjectId>,
    ) -> bool {
        self.move_objects_for_construction_with_effects(
            template_name,
            location,
            orientation,
            builder_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn move_objects_for_construction_with_effects(
        &mut self,
        template_name: &str,
        location: glam::Vec3,
        orientation: f32,
        builder_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.move_objects_for_construction_with_candidates_with_effects(
            template_name,
            location,
            orientation,
            builder_id,
            None,
            effects,
        )
    }

    /// A synchronous LINEBUILD may restrict collision candidates to the owned
    /// objects admitted before its first tile. C++ freshly created objects have
    /// dirty partition information but no collision cells until the next
    /// PartitionManager update. None retains ordinary construction behavior.
    /// Membership filters the existing visitation order; it never reorders or
    /// removes live objects and is not an alternate object registry.
    pub(crate) fn move_objects_for_construction_with_candidates(
        &mut self,
        template_name: &str,
        location: glam::Vec3,
        orientation: f32,
        builder_id: Option<ObjectId>,
        eligible_candidates: Option<&std::collections::HashSet<ObjectId>>,
    ) -> bool {
        self.move_objects_for_construction_with_candidates_with_effects(
            template_name,
            location,
            orientation,
            builder_id,
            eligible_candidates,
            &mut Default::default(),
        )
    }

    pub(crate) fn move_objects_for_construction_with_candidates_with_effects(
        &mut self,
        template_name: &str,
        location: glam::Vec3,
        orientation: f32,
        builder_id: Option<ObjectId>,
        eligible_candidates: Option<&std::collections::HashSet<ObjectId>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;
        let builder = builder_id.and_then(|id| self.objects.get(&id)).cloned();
        let player_id = builder.as_ref().and_then(|b| b.owner_player_id);
        // C++ BuildAssistant.cpp:1397-1401 query geometry.
        let (q_major, q_minor, q_is_box) = self.structure_place_footprint(template_name);
        let query_shape = PlacementShape {
            x: location.x,
            z: location.z,
            y: location.y,
            // C++ BuildAssistant.cpp:1397-1401: the authored box keeps its
            // height; any other geometry becomes a ten-unit tall square.
            height: if q_is_box {
                self.structure_place_max_height_above(template_name)
            } else {
                10.0
            },
            angle: orientation,
            geom_type: crate::game_logic::HostGeometryType::Box,
            major: q_major.max(1.0),
            minor: if q_is_box {
                q_minor.max(1.0)
            } else {
                q_major.max(1.0)
            },
        };
        // C++ BuildAssistant.cpp:1409-1410 scoot distance.
        let aside_r =
            (query_shape.major * query_shape.major + query_shape.minor * query_shape.minor).sqrt()
                * 1.4;
        let mut any_unmovables = false;
        let mut to_move: Vec<(ObjectId, glam::Vec3)> = Vec::new();
        for (id, obj) in self.objects.registered() {
            if eligible_candidates.is_some_and(|candidates| !candidates.contains(id)) {
                continue;
            }
            if builder_id == Some(*id) || !obj.is_alive() {
                continue;
            }
            let leftover = leftover_kindof_bits(&obj.template_name);
            if obj.is_kind_of(KindOf::Mine)
                || obj.is_kind_of(KindOf::Inert)
                || leftover & (KindOfMask::MINE.bits() | KindOfMask::INERT.bits()) != 0
            {
                continue;
            }
            if obj.is_kind_of(KindOf::AlwaysSelectable)
                || leftover & KindOfMask::ALWAYS_SELECTABLE.bits() != 0
                || self.occupant_is_removable_for_construction(obj)
            {
                continue;
            }
            let p = obj.get_position();
            let r = Self::structure_place_radius(obj);
            // C++ PartitionFilterWouldCollide shape-exact candidate test
            // (PartitionManager.cpp:3619-3622): objects whose authored shape
            // misses the pad shape are never candidates. The old radius-sum
            // circle flagged authored-shape neutral props that legally miss
            // the pad and aborted the whole placement.
            let obj_shape = if (*obj.geometry_info()).authored {
                let geometry = &(*obj.geometry_info());
                PlacementShape {
                    x: p.x,
                    z: p.z,
                    y: p.y,
                    height: geometry.max_height_above_position(),
                    angle: obj.get_orientation(),
                    geom_type: geometry.geom_type,
                    major: geometry.major_radius.max(1.0),
                    minor: geometry.minor_radius.max(1.0),
                }
            } else {
                PlacementShape {
                    x: p.x,
                    z: p.z,
                    y: p.y,
                    // Residual: the fallback cylinder's vertical extent is
                    // its radius.
                    height: r,
                    angle: obj.get_orientation(),
                    geom_type: crate::game_logic::HostGeometryType::Cylinder,
                    major: r,
                    minor: r,
                }
            };
            if !xy_shapes_collide(&query_shape, &obj_shape) {
                continue;
            }
            let dx = p.x - location.x;
            let dz = p.z - location.z;
            // Leftover `object_relationship_enemy` — C++ ENEMIES are unmovable.
            let enemy = if let Some(b) = &builder {
                self.object_relationship(b, obj) == game_engine::common::game_common::Relationship::Enemies
            } else if let Some(pid) = player_id {
                obj.owner_player_id.is_some_and(|oid| {
                    self.player_relationship(pid, oid) == game_engine::common::game_common::Relationship::Enemies
                })
            } else {
                false
            };
            if enemy {
                any_unmovables = true;
                continue;
            }
            // Leftover `move_object_aside`: C++ getAIUpdateInterface().
            // Live `is_mobile` is the host stand-in for getAI() (physics.rs).
            if leftover_has_ai_update(&obj.template_name).unwrap_or(false) || obj.is_mobile() {
                let dir = if dx * dx + dz * dz < 0.01 {
                    glam::Vec3::new(1.0, 0.0, 0.0)
                } else {
                    glam::Vec3::new(dx, 0.0, dz).normalize_or_zero()
                };
                to_move.push((*id, location + dir * aside_r.max(q_major + r + 8.0)));
            } else {
                any_unmovables = true;
            }
        }
        for (id, dest) in to_move {
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.set_destination_with_operation(
                    dest,
                    &mut self.movement_events.writer(self.frame),
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.frame,
                    &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
            }
        }
        // C++ placement commit ends the preview session and its bibs
        // (InGameUI::destroyPlacementIcons removeAllBibs on placement end).
        let moved = !any_unmovables;
        if moved {
            self.clear_placement_highlight_bibs_with_effects(effects);
        }
        moved
    }

    /// C++ Player::getPlayerType()==PLAYER_HUMAN on this match's controller.
    /// Local presentation selection is independent of human/computer policy.
    pub(crate) fn player_is_human(&self, player_id: u32) -> bool {
        self.players
            .get(&player_id)
            .is_some_and(|player| player.is_human)
    }

    /// C++ BuildAssistant::isRemovableForConstruction.
    fn occupant_is_removable_for_construction(&self, obj: &Object) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;
        if obj.is_kind_of(KindOf::Inert) {
            return false;
        }
        let leftover = leftover_kindof_bits(&obj.template_name);
        if leftover & KindOfMask::INERT.bits() != 0 {
            return false;
        }
        if obj.is_kind_of(KindOf::Shrubbery) || obj.is_kind_of(KindOf::ClearedByBuild) {
            return true;
        }
        if leftover & (KindOfMask::SHRUBBERY.bits() | KindOfMask::CLEARED_BY_BUILD.bits()) != 0 {
            return true;
        }
        obj.status.effectively_dead
    }

    /// C++ TerrainLogic::flattenTerrain + getGroundHeight Z snap (shared by
    /// DozerAIUpdate::build and OCL LIKE_EXISTING structure placement).
    pub(in super::super) fn flatten_and_snap_structure_terrain(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(obj) = self.objects.get(&id) else {
            return false;
        };
        let pos = obj.get_position();
        let angle = obj.get_orientation();
        let geom = (*obj.geometry_info());
        let radius = Self::structure_place_radius(obj).max(1.0);
        // C++ flattenTerrain returns immediately for GeometryIsSmall.
        let skip_flatten = geom.authored && geom.is_small;
        let mut accepted_height = |change| {
            if let Some(receiver) = effects.terrain.as_mut() {
                receiver.accepted_height(change);
            }
        };
        let snapped_height = {
            let mut terrain = self
                .world_services
                .terrain()
                .write()
                .unwrap_or_else(|error| error.into_inner());
            if terrain.has_height_map() {
                if !skip_flatten {
                    if geom.authored
                        && matches!(geom.geom_type, crate::game_logic::HostGeometryType::Box)
                    {
                        if let Err(error) = terrain.flatten_terrain_box_at_with_effects(
                            pos.x,
                            pos.z,
                            placement_plane_angle(angle),
                            geom.major_radius,
                            geom.minor_radius,
                            &mut accepted_height,
                        ) {
                            log::warn!("construction terrain flatten rejected: {error}");
                        }
                    } else if geom.authored {
                        if let Err(error) = terrain.flatten_terrain_at_with_effects(
                            pos.x,
                            pos.z,
                            geom.major_radius,
                            &mut accepted_height,
                        ) {
                            log::warn!("construction terrain flatten rejected: {error}");
                        }
                    } else {
                        if let Err(error) = terrain.flatten_terrain_at_with_effects(
                            pos.x,
                            pos.z,
                            radius,
                            &mut accepted_height,
                        ) {
                            log::warn!("construction terrain flatten rejected: {error}");
                        }
                    }
                }
                Some(terrain.get_ground_height(pos.x, pos.z, None))
            } else {
                None
            }
        };
        // Release the terrain loan before object callbacks and mine effects.
        // Source order remains flatten -> snap -> pathfinder admission.
        if let Some(h) = snapped_height.or_else(|| self.terrain_height_at(pos)) {
            return self.set_owned_object_position_with_effects(
                id,
                glam::Vec3::new(pos.x, h, pos.z),
                self.frame,
                effects,
            );
        }
        true
    }

    /// C++ DozerAIUpdate.cpp:1692-1696 flattenTerrain + getGroundHeight Z snap.
    /// C++ `TerrainLogic::flattenTerrain` uses GEOMETRY_BOX two-triangle coverage
    /// (TerrainLogic.cpp:2620-2746); cylinder/sphere uses majorRadius disk.
    pub(in super::super) fn flatten_and_snap_construction(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if !self.flatten_and_snap_structure_terrain(id, effects) {
            return;
        }
        self.sweep_under_construction_footprint_mines_with_effects(id, effects);
    }

    /// C++ AIUpdateInterface::isQuickPathAvailable residual (simplified host pathfind).
    ///
    /// An absent or immobile builder needs no route. Other builders must
    /// have a movement interface and a reachable destination.
    pub fn builder_has_clear_path_to(&self, builder_id: ObjectId, goal: glam::Vec3) -> bool {
        let Some(builder) = self.objects.get(&builder_id) else {
            return true;
        };
        if !builder.is_alive() {
            return false;
        }
        if builder.is_kind_of(KindOf::Immobile) {
            return true;
        }
        if !builder.has_ai_update_interface() {
            return false;
        }
        let start = builder.get_position();
        // C++ BuildAssistant.cpp:987 calls ai->isQuickPathAvailable —
        // AIUpdate.cpp:2080-2091 → Pathfinder::clientSafeQuickDoesPathExistForUI
        // (AIPathfind.cpp:8055-8103): terrain-zone compare that explicitly does
        // NOT take structures into account (:8079-8081) and fail-opens TRUE on
        // UNINITIALIZED zones (:8073-8078). The structure-aware
        // clientSafeQuickDoesPathExist (AIPathfind.cpp:7997-8046) is the
        // AIPlayer.cpp:596 dozer teleport-check site, NOT the build gate —
        // using it here walled the pad scan behind the base's own
        // Structure-kindof ring (LBC_NO_CLEAR_PATH at every out-of-pocket pad).
        self.quick_path_available_residual(start, goal)
    }

    /// C++ Pathfinder::clientSafeQuickDoesPathExistForUI residual.
    pub(in super::super) fn quick_path_available_residual(
        &self,
        start: glam::Vec3,
        goal: glam::Vec3,
    ) -> bool {
        self.pathfinding_system
            .grid
            .quick_path_exists_for_ui(start, goal)
    }

    /// C++ PartitionManager::getShroudStatusForPlayer == CELLSHROUD_CLEAR residual.
    ///
    /// Fail-open when shroud grid is not initialized (synthetic/host tests).
    pub fn is_build_location_shroud_clear(&self, player_id: u32, position: glam::Vec3) -> bool {
        use glam::Vec3 as Coord3D;
        use gamelogic::system::shroud_manager::{ShroudState, get_shroud_manager};
        let shroud_manager = self.world_services.shroud();
        let Ok(shroud) = shroud_manager.lock() else {
            return true;
        };
        if !shroud.has_shroud_grid() {
            return true;
        }
        // Match host vision residual Coord3D axis order (x, z, y).
        let coord = Coord3D::new(position.x, position.z, position.y);
        matches!(
            shroud.get_shroud_state(player_id, &coord),
            ShroudState::Visible
        )
    }

    /// True when residual LegalBuildCode is LBC_OK.
    pub fn is_location_legal_to_build(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
    ) -> bool {
        self.is_location_legal_to_build_with_effects(
            team,
            position,
            template_name,
            &mut Default::default(),
        )
    }

    pub(crate) fn is_location_legal_to_build_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.is_location_legal_to_build_for_builder_with_effects(
            team,
            position,
            template_name,
            None,
            effects,
        )
    }

    /// Confirm placement using the caller's explicit footprint orientation.
    pub(crate) fn is_location_legal_to_build_at_angle_for_builder(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        orientation: f32,
        builder_id: Option<ObjectId>,
    ) -> bool {
        self.is_location_legal_to_build_at_angle_for_builder_with_effects(
            team,
            position,
            template_name,
            orientation,
            builder_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn is_location_legal_to_build_at_angle_for_builder_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        orientation: f32,
        builder_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::{
            LBC_OK, LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK, LOCAL_LEGAL_IGNORE_STEALTHED,
        };
        self.legal_build_code_at_angle_for_builder_ex_with_effects(
            team,
            position,
            template_name,
            orientation,
            builder_id,
            LOCAL_LEGAL_IGNORE_STEALTHED | LOCAL_LEGAL_FAIL_STEALTHED_WITHOUT_FEEDBACK,
            effects,
        ) == LBC_OK
    }

    pub fn is_location_legal_to_build_for_builder(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
    ) -> bool {
        self.is_location_legal_to_build_for_builder_with_effects(
            team,
            position,
            template_name,
            builder_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn is_location_legal_to_build_for_builder_with_effects(
        &self,
        team: Team,
        position: glam::Vec3,
        template_name: &str,
        builder_id: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::LBC_OK;
        self.legal_build_code_at_for_builder_with_effects(
            team,
            position,
            template_name,
            builder_id,
            effects,
        ) == LBC_OK
    }

    /// Count living/under-construction Superweapon-link-key objects for a team residual.
    pub fn count_superweapon_link_key_owned(&self, team: Team) -> u32 {
        self.objects
            .registered_values()
            .filter(|o| {
                o.team == team
                    && o.is_alive()
                    && o.thing().template.has_superweapon_restriction_link_key()
            })
            .count() as u32
    }

    /// Player-scoped counterpart of the Superweapon restriction. Faction is
    /// still used to identify the template, but each skirmish slot has its own
    /// quota and must not consume a same-faction opponent's allowance.
    pub fn count_superweapon_link_key_owned_by_player(&self, player_id: u32) -> u32 {
        self.objects
            .registered_values()
            .filter(|obj| {
                obj.owner_player_id == Some(player_id)
                    && obj.is_alive()
                    && obj.thing().template.has_superweapon_restriction_link_key()
            })
            .count() as u32
    }

    /// Resolved C++ `MaxSimultaneousLinkKey` for a template: the authored INI
    /// key, else the static retail identity residual — PUC / Nuke / Scud all
    /// author `MaxSimultaneousLinkKey = Superweapon` in retail Object INI, so
    /// templates the live catalog carries without the row still group under
    /// the one link key (C++ Player.cpp:2835 counts by that key).
    fn superweapon_link_key_for_template(&self, template_name: &str) -> Option<String> {
        if let Some(key) = self
            .templates
            .get(template_name)
            .and_then(|template| template.max_simultaneous_link_key.clone())
        {
            return Some(key);
        }
        crate::game_logic::host_superweapon_kindof::is_superweapon_link_key_template(template_name)
            .then(|| crate::game_logic::host_superweapon_kindof::SUPERWEAPON_LINK_KEY.to_string())
    }

    fn count_superweapon_link_key_owned_for_template(
        &self,
        team: Team,
        requested_template: &str,
    ) -> u32 {
        let Some(link_key) = self.superweapon_link_key_for_template(requested_template) else {
            return 0;
        };
        self.objects
            .registered_values()
            .filter(|obj| {
                obj.team == team
                    && obj.is_alive()
                    && self
                        .superweapon_link_key_for_template(&obj.template_name)
                        .is_some_and(|candidate| candidate.eq_ignore_ascii_case(&link_key))
            })
            .count() as u32
    }

    fn count_superweapon_link_key_owned_by_player_for_template(
        &self,
        player_id: u32,
        requested_template: &str,
    ) -> u32 {
        let Some(link_key) = self.superweapon_link_key_for_template(requested_template) else {
            return 0;
        };
        self.objects
            .registered_values()
            .filter(|obj| {
                obj.owner_player_id == Some(player_id)
                    && obj.is_alive()
                    && self
                        .superweapon_link_key_for_template(&obj.template_name)
                        .is_some_and(|candidate| candidate.eq_ignore_ascii_case(&link_key))
            })
            .count() as u32
    }

    /// Living constructed template names owned by a team residual (prereq scan).
    pub fn team_owned_constructed_templates(&self, team: Team) -> Vec<String> {
        let mut names = Vec::new();
        for obj in self.objects.registered_values() {
            if obj.team == team && obj.is_alive() && obj.is_constructed() {
                names.push(obj.template_name.clone());
            }
        }
        names
    }

    /// Constructed template scan for a controlling player rather than a
    /// faction. This is the prerequisite source used by player-issued builds
    /// and production queues.
    pub fn player_owned_constructed_templates(&self, player_id: u32) -> Vec<String> {
        self.objects
            .registered_values()
            .filter(|obj| {
                obj.owner_player_id == Some(player_id) && obj.is_alive() && obj.is_constructed()
            })
            .map(|obj| obj.template_name.clone())
            .collect()
    }

    /// C++ `Player::canBuild` walks leftover `getNthPrereq(i)->isSatisfied`
    /// for every template. Empty leftover/live prereq lists are satisfied.
    pub fn team_satisfies_build_prerequisites(&self, team: Team, template_name: &str) -> bool {
        let player_id = self.get_player_by_team(team).map(|player| player.id);
        self.leftover_prereqs_satisfied(template_name, player_id, Some(team))
    }

    #[cfg(gpui_menu_native)]
    pub(crate) fn planned_cameo(&self, name: &str) -> Option<String> {
        let template = self.receiving_module_content.as_ref()?.admitted_template(name)?;
        let image = template.button_image_name();
        (!image.is_empty()).then(|| image.to_owned())
    }

    /// C++ player-owned prerequisite scan for a known controlling player.
    pub fn player_satisfies_build_prerequisites(
        &self,
        player_id: u32,
        template_name: &str,
    ) -> bool {
        self.leftover_prereqs_satisfied(template_name, Some(player_id), None)
    }

    fn leftover_prereqs_satisfied(
        &self,
        template_name: &str,
        player_id: Option<u32>,
        team: Option<Team>,
    ) -> bool {
        // C++ Player::canBuild asks THIS world's ThingFactory::findTemplate.
        // Once receiving content is admitted, the world's template and its
        // own handle catalog are authoritative; a process/scoped factory
        // uses a different template-ID space and must not be consulted.
        if let (Some(_), Some(template)) = (
            self.receiving_module_content.as_ref(),
            self.templates.get(template_name),
        ) {
            let player = match player_id {
                Some(id) => self.get_player(id),
                None => team.and_then(|team| self.get_player_by_team(team)),
            };
            return player.is_some_and(|player| template.prerequisites_satisfied(self, player));
        }
        let prereqs =
            leftover_or_live_production_prereqs(template_name, self.templates.get(template_name));
        for prereq in &prereqs {
            if !prereq.is_satisfied_with_counter(
                |science| self.host_player_has_prereq_science(player_id, team, science),
                |handles, ignore_dead, counts| {
                    self.count_prereq_objects(
                        player_id,
                        team,
                        handles,
                        ignore_dead,
                        counts,
                        prereq,
                    );
                },
            ) {
                return false;
            }
        }
        true
    }

    fn host_player_has_prereq_science(
        &self,
        player_id: Option<u32>,
        team: Option<Team>,
        science: game_engine::common::rts::ScienceType,
    ) -> bool {
        use game_engine::common::rts::SCIENCE_INVALID;
        if science == SCIENCE_INVALID {
            return true;
        }
        let player = match player_id {
            Some(id) => self.get_player(id),
            None => team.and_then(|team| self.get_player_by_team(team)),
        };
        let Some(player) = player else {
            return false;
        };
        let Some(name) = self
            .receiving_module_content
            .as_ref()
            .and_then(|content| content.science_name(science))
        else {
            return false;
        };
        player.unlocked_sciences.iter().any(|owned| {
            owned.eq_ignore_ascii_case(name)
                || owned.eq_ignore_ascii_case(&format!("SCIENCE_{name}"))
                || name.eq_ignore_ascii_case(&format!("SCIENCE_{owned}"))
        })
    }

    fn count_prereq_objects(
        &self,
        player_id: Option<u32>,
        team: Option<Team>,
        handles: &[game_engine::common::rts::ThingTemplateHandle],
        ignore_dead: bool,
        counts: &mut [i32],
        prereq: &game_engine::common::rts::ProductionPrerequisite,
    ) {
        let units = prereq.get_unit_prereqs();
        for (i, handle) in handles.iter().enumerate() {
            if i >= counts.len() {
                break;
            }
            let required = leftover_template_name_for_handle(*handle)
                .or_else(|| {
                    units
                        .get(i)
                        .and_then(|rec| (!rec.name.is_empty()).then(|| rec.name.clone()))
                })
                .unwrap_or_default();
            if required.is_empty() {
                counts[i] = 0;
                continue;
            }
            counts[i] = self
                .objects
                .registered_values()
                .filter(|obj| {
                    let owned = match player_id {
                        Some(id) => obj.owner_player_id == Some(id),
                        None => team.is_some_and(|team| obj.team == team),
                    };
                    owned
                        && obj.is_constructed()
                        && (!ignore_dead || obj.is_alive())
                        && object_matches_prereq_template(obj, &required)
                })
                .count() as i32;
        }
    }

    /// C++ MaxSimultaneousOfType Superweapon residual gate.
    pub fn can_start_superweapon_building(&self, team: Team, template_name: &str) -> bool {
        use crate::game_logic::host_superweapon_kindof::superweapon_max_simultaneous_allowed;
        let Some(template) = self.templates.get(template_name) else {
            return true;
        };
        // Retail PUC/Nuke/Scud Object INI author
        // MaxSimultaneousOfType = DeterminedBySuperweaponRestriction with
        // MaxSimultaneousLinkKey "Superweapon"; the static retail identity
        // residual covers templates the live catalog authored without it.
        if !template.has_superweapon_restriction_link_key()
            && !crate::game_logic::host_superweapon_kindof::is_superweapon_link_key_template(
                template_name,
            )
        {
            return true;
        }
        let Some(max) =
            superweapon_max_simultaneous_allowed(self.skirmish_rules.limit_superweapons)
        else {
            return true;
        };
        self.count_superweapon_link_key_owned_for_template(team, template_name) < max
    }

    /// Player-scoped superweapon restriction used where a command has exact
    /// controlling-player provenance.
    pub fn can_start_superweapon_building_for_player(
        &self,
        player_id: u32,
        template_name: &str,
    ) -> bool {
        use crate::game_logic::host_superweapon_kindof::superweapon_max_simultaneous_allowed;
        let Some(template) = self.templates.get(template_name) else {
            return true;
        };
        // Retail PUC/Nuke/Scud Object INI author
        // MaxSimultaneousOfType = DeterminedBySuperweaponRestriction with
        // MaxSimultaneousLinkKey "Superweapon"; the static retail identity
        // residual covers templates the live catalog authored without it.
        if !template.has_superweapon_restriction_link_key()
            && !crate::game_logic::host_superweapon_kindof::is_superweapon_link_key_template(
                template_name,
            )
        {
            return true;
        }
        let Some(max) =
            superweapon_max_simultaneous_allowed(self.skirmish_rules.limit_superweapons)
        else {
            return true;
        };
        self.count_superweapon_link_key_owned_by_player_for_template(player_id, template_name) < max
    }

    /// Enqueue unit production on a building if permitted.

    /// Living units of template for a team + queued production of that template residual.
    pub fn count_team_units_of_template_owned_or_queued(
        &self,
        team: Team,
        template_name: &str,
    ) -> u32 {
        let mut n = 0u32;
        for obj in self.objects.registered_values() {
            if obj.team != team || !obj.is_alive() {
                continue;
            }
            if obj.template_name.eq_ignore_ascii_case(template_name) {
                n = n.saturating_add(1);
            }
            // Queued production residual.
            if let Some(b) = obj.building_data.as_ref() {
                for item in &b.production_queue {
                    if item.template_name.eq_ignore_ascii_case(template_name) {
                        n = n.saturating_add(1);
                    }
                }
            }
        }
        n
    }

    /// Player-scoped MaxSimultaneous count, including that player's queues.
    pub fn count_player_units_of_template_owned_or_queued(
        &self,
        player_id: u32,
        template_name: &str,
    ) -> u32 {
        let mut count = 0u32;
        for obj in self.objects.registered_values() {
            if obj.owner_player_id != Some(player_id) || !obj.is_alive() {
                continue;
            }
            if obj.template_name.eq_ignore_ascii_case(template_name) {
                count = count.saturating_add(1);
            }
            if let Some(building) = obj.building_data.as_ref() {
                for item in &building.production_queue {
                    if item.template_name.eq_ignore_ascii_case(template_name) {
                        count = count.saturating_add(1);
                    }
                }
            }
        }
        count
    }

    /// C++ `ThingTemplate::getMaxSimultaneousOfType` with live SW restriction.
    pub fn template_max_simultaneous_of_type(&self, template: &ThingTemplate) -> u32 {
        let restriction = if self.skirmish_rules.limit_superweapons {
            crate::game_logic::host_superweapon_kindof::SUPERWEAPON_MAX_SIMULTANEOUS_WHEN_LIMITED
        } else {
            0
        };
        template.get_max_simultaneous_of_type(restriction)
    }

    fn object_counts_toward_max_simultaneous(
        &self,
        obj: &crate::game_logic::Object,
        wanted: &ThingTemplate,
        wanted_name: &str,
    ) -> bool {
        if obj.template_name.eq_ignore_ascii_case(wanted_name) {
            return true;
        }
        let candidate = self
            .templates
            .get(&obj.template_name)
            .unwrap_or(&obj.thing().template);
        candidate.counts_toward_max_simultaneous_of(wanted)
    }

    /// C++ `countExisting` living match: equivalent name or shared link key.
    /// Factory queues count only for non-`KINDOF_STRUCTURE` (Player.cpp:2865-2872).
    /// `countUnitTypeInQueue` is exact production-template identity.
    pub fn count_player_units_matching_max_simultaneous(
        &self,
        player_id: u32,
        template_name: &str,
    ) -> u32 {
        let Some(wanted) = self.templates.get(template_name) else {
            return self.count_player_units_of_template_owned_or_queued(player_id, template_name);
        };
        let check_queue = !wanted.is_kind_of(KindOf::Structure);
        let mut count = 0u32;
        for obj in self.objects.registered_values() {
            if obj.owner_player_id != Some(player_id) || !obj.is_alive() {
                continue;
            }
            if self.object_counts_toward_max_simultaneous(obj, wanted, template_name) {
                count = count.saturating_add(1);
            }
            if check_queue {
                if let Some(building) = obj.building_data.as_ref() {
                    for item in &building.production_queue {
                        if item.template_name.eq_ignore_ascii_case(template_name) {
                            count = count.saturating_add(1);
                        }
                    }
                }
            }
        }
        count
    }

    pub fn count_team_units_matching_max_simultaneous(
        &self,
        team: Team,
        template_name: &str,
    ) -> u32 {
        let Some(wanted) = self.templates.get(template_name) else {
            return self.count_team_units_of_template_owned_or_queued(team, template_name);
        };
        let check_queue = !wanted.is_kind_of(KindOf::Structure);
        let mut count = 0u32;
        for obj in self.objects.registered_values() {
            if obj.team != team || !obj.is_alive() {
                continue;
            }
            if self.object_counts_toward_max_simultaneous(obj, wanted, template_name) {
                count = count.saturating_add(1);
            }
            if check_queue {
                if let Some(building) = obj.building_data.as_ref() {
                    for item in &building.production_queue {
                        if item.template_name.eq_ignore_ascii_case(template_name) {
                            count = count.saturating_add(1);
                        }
                    }
                }
            }
        }
        count
    }

    /// C++ `Player::canBuildMoreOfType` (Player.cpp:2853-2876).
    pub fn can_build_more_of_type(
        &self,
        player_id: Option<u32>,
        team: Team,
        template_name: &str,
    ) -> bool {
        let Some(template) = self.templates.get(template_name) else {
            return true;
        };
        let max = self.template_max_simultaneous_of_type(template);
        if max == 0 {
            return true;
        }
        let count = match player_id {
            Some(id) => self.count_player_units_matching_max_simultaneous(id, template_name),
            None => self.count_team_units_matching_max_simultaneous(team, template_name),
        };
        count < max
    }

    /// C++ `ParkingPlaceBehavior` occupancy plus queued non-helipad aircraft.
    ///
    /// Only authored parking stalls and eligible queue items use capacity.
    pub fn airfield_parking_occupied_or_queued(&self, airfield_id: ObjectId) -> u32 {
        let Some(capacity) = self.airfield_parking_capacity(airfield_id) else {
            // An FSAirfield without parsed ParkingPlaceBehavior data cannot
            // safely answer C++ `hasAvailableSpaceFor`; callers fail closed.
            return u32::MAX;
        };
        let Some(airfield) = self.objects.get(&airfield_id) else {
            return u32::MAX;
        };

        let occupied = self
            .airfield_parking_spaces
            .stalls(airfield_id)
            .into_iter()
            .flatten()
            .take(capacity)
            .filter_map(|slot| slot.object_id)
            .filter(|id| {
                self.objects.get(id).is_some_and(|object| {
                    object.is_alive()
                        && (object.is_kind_of(KindOf::Aircraft)
                            || object.object_type == ObjectType::Aircraft)
                        && object.producer_id == Some(airfield_id)
                })
            })
            .count() as u32;

        let mut queued = 0u32;
        if let Some(building) = airfield.building_data.as_ref() {
            for item in &building.production_queue {
                let Some(template) = self.templates.get(&item.template_name) else {
                    // C++ needs the actual ThingTemplate to decide whether
                    // `shouldReserveDoorWhenQueued` applies.  Do not guess
                    // from a name and accidentally overbook a parking slot.
                    return u32::MAX;
                };
                if template.is_kind_of(KindOf::Aircraft)
                    && !Self::template_is_produced_at_helipad(template)
                {
                    queued = queued.saturating_add(1);
                }
            }
        }
        occupied.saturating_add(queued)
    }

    /// C++ `Player::canBuild` allowedToBuild + BuildableStatus (not prereqs).
    /// Returns `(player_may_build, ignore_prerequisites)`.
    fn host_player_can_build(
        &self,
        owner_player_id: Option<u32>,
        team: crate::game_logic::Team,
        template_name: &str,
        is_structure: bool,
        ini_buildable: u32,
    ) -> (bool, bool) {
        use crate::game_logic::host_production_buildable_command_residual::{
            BSTATUS_IGNORE_PREREQUISITES, BSTATUS_NO, BSTATUS_ONLY_BY_AI,
        };
        let status = self.effective_buildable_status(template_name, ini_buildable);
        let ignore_prereq = status == BSTATUS_IGNORE_PREREQUISITES;
        let owner = match owner_player_id {
            Some(player_id) => self.get_player(player_id),
            None => self.get_player_by_team(team),
        };
        let Some(player) = owner else {
            return (status != BSTATUS_NO, ignore_prereq);
        };
        if !player.allowed_to_build(is_structure) {
            return (false, ignore_prereq);
        }
        if status == BSTATUS_NO {
            return (false, ignore_prereq);
        }
        if status == BSTATUS_ONLY_BY_AI && !player.is_computer() {
            return (false, ignore_prereq);
        }
        (true, ignore_prereq)
    }

    /// Parking uses the parsed `ParkingPlaceBehavior` reservation contract.
    /// MaxSimultaneous uses the authored Object INI cap (or SW restriction),
    /// counted by equivalent template / shared link key.
    pub fn can_make_unit(&self, producer_id: ObjectId, template_name: &str) -> u32 {
        use crate::game_logic::host_production_buildable_command_residual::{
            CANMAKE_OK, can_make_type_from_checks_residual,
        };

        let Some(template) = self.templates.get(template_name) else {
            return crate::game_logic::host_production_buildable_command_residual::CANMAKE_NO_PREREQ;
        };
        let Some(producer) = self.objects.get(&producer_id) else {
            // C++ BuildAssistant::canMakeUnit: NULL builder → CANMAKE_NO_PREREQ.
            return crate::game_logic::host_production_buildable_command_residual::CANMAKE_NO_PREREQ;
        };
        if !producer.is_alive() {
            // Stale/dead producer is the live equivalent of a NULL builder.
            return crate::game_logic::host_production_buildable_command_residual::CANMAKE_NO_PREREQ;
        }
        let team = producer.team;
        let owner_player_id = producer.owner_player_id;
        let factory_disabled = producer.is_disabled();
        let Some(building) = producer.building_data.as_ref() else {
            // C++ dozer/worker GUI_COMMAND_DOZER_CONSTRUCT still runs
            // Player::canBuild + BuildAssistant::canMakeUnit (prereq / money /
            // maxed). There is no ProductionUpdate queue or parking place.
            if producer.is_kind_of(KindOf::Dozer) || producer.is_kind_of(KindOf::Worker) {
                return self.can_make_dozer_construct(producer_id, template_name);
            }
            return crate::game_logic::host_production_buildable_command_residual::CANMAKE_FACTORY_IS_DISABLED;
        };
        // C++ BuildAssistant::isPossibleToMakeUnit: CommandSet UNIT_BUILD scan.
        // Prefer the exact live catalog that also drives GameClient's
        // ControlBar: Object CommandSet -> typed UNIT_BUILD -> Object target.
        // The small residual table remains only while that catalog has not
        // supplied a producer identity (for example test-only factories).
        let producer_template = producer.template_name.as_str();
        let command_set_ok = match self.receiving_build_authorized(producer, template_name, "UNIT_BUILD") {
            Some(false) => false,
            Some(true) => true,
            None => {
                match crate::game_logic::host_production_buildable_command_residual::command_set_allows_unit(
                    producer_template,
                    template_name,
                ) {
                    Some(false) => false,
                    Some(true) => true,
                    None => building.can_produce(template),
                }
            }
        };
        let queue_full = (building.production_queue.len() as u32)
            >= self.production_max_queue_entries_for_object(producer);
        // C++ ParkingPlaceBehavior `hasAvailableSpaceFor` gate for a real
        // FSAirfield.  No building-type or template-name approximation is
        // allowed: absent authored ParkingPlace data fails closed.
        let parking_full = {
            let is_aircraft = template.is_kind_of(KindOf::Aircraft);
            if producer.is_kind_of(KindOf::FSAirfield)
                && is_aircraft
                && !Self::template_is_produced_at_helipad(template)
            {
                self.airfield_parking_capacity(producer_id)
                    .map_or(true, |capacity| {
                        let capacity = u32::try_from(capacity).unwrap_or(u32::MAX);
                        self.airfield_parking_occupied_or_queued(producer_id) >= capacity
                    })
            } else {
                false
            }
        };
        let has_prereq = match owner_player_id {
            Some(player_id) => {
                self.player_satisfies_build_prerequisites(player_id, template_name)
                    && self.can_start_superweapon_building_for_player(player_id, template_name)
            }
            None => {
                self.team_satisfies_build_prerequisites(team, template_name)
                    && self.can_start_superweapon_building(team, template_name)
            }
        };
        // Science residual (stealth fighter etc.) as prereq gate.
        let science_ok = {
            use crate::game_logic::host_stealth_fighter::{
                is_stealth_fighter_science, player_may_produce_stealth_aircraft,
                requires_stealth_fighter_science,
            };
            if requires_stealth_fighter_science(template_name) {
                let owner = match owner_player_id {
                    Some(player_id) => self.get_player(player_id),
                    None => self.get_player_by_team(team),
                };
                match owner {
                    Some(p) => {
                        let has = p
                            .unlocked_sciences
                            .iter()
                            .any(|s| is_stealth_fighter_science(s));
                        player_may_produce_stealth_aircraft(has, template_name)
                    }
                    None => false,
                }
            } else {
                true
            }
        };
        let has_prereq = has_prereq && science_ok;
        let (player_can_build, ignore_prereq) = self.host_player_can_build(
            owner_player_id,
            team,
            template_name,
            template.is_kind_of(KindOf::Structure),
            template.buildable_status,
        );
        let has_prereq = player_can_build && command_set_ok && (ignore_prereq || has_prereq);
        let owner = match owner_player_id {
            Some(player_id) => self.get_player(player_id),
            None => self.get_player_by_team(team),
        };
        let has_money = match owner {
            Some(p) => {
                let cost = self.modified_build_cost_supplies(
                    p.id,
                    template_name,
                    template.build_cost.supplies,
                );
                p.resources.supplies >= cost
            }
            None => false,
        };
        let _ = CANMAKE_OK;
        // C++ Player::canBuildMoreOfType — INI MaxSimultaneousOfType, not a
        // hero-name residual table.
        let maxed_out = !self.can_build_more_of_type(owner_player_id, team, template_name);
        // C++ `ProductionUpdate::canQueueCreateUnit` asks the parking-place
        // interface before it checks `m_productionCount`.  Preserve that
        // player-visible failure reason when a full authored airfield also
        // has a full generic queue.
        let queue_full_after_parking_gate = queue_full && !parking_full;
        can_make_type_from_checks_residual(
            has_prereq,
            has_money,
            factory_disabled,
            queue_full_after_parking_gate,
            parking_full,
            maxed_out,
        )
    }

    /// True when CanMake residual is CANMAKE_OK.
    pub fn can_make_unit_ok(&self, producer_id: ObjectId, template_name: &str) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::CANMAKE_OK;
        self.can_make_unit(producer_id, template_name) == CANMAKE_OK
    }
    /// C++ ControlBarCommand.cpp:1112-1150 GUI_COMMAND_DOZER_CONSTRUCT.
    /// Prereq / money / maxed plus `isTaskPending(DOZER_TASK_BUILD)` busy gate.
    /// No factory queue or parking place.
    fn can_make_dozer_construct(&self, producer_id: ObjectId, template_name: &str) -> u32 {
        use crate::game_logic::host_production_buildable_command_residual::{
            CANMAKE_FACTORY_IS_DISABLED, CANMAKE_NO_PREREQ, can_make_type_from_checks_residual,
            command_set_allows_unit,
        };

        let Some(template) = self.templates.get(template_name) else {
            return CANMAKE_NO_PREREQ;
        };
        let Some(producer) = self.objects.get(&producer_id) else {
            return CANMAKE_NO_PREREQ;
        };
        if !producer.is_alive() {
            return CANMAKE_NO_PREREQ;
        }
        let command_set_ok = self
            .receiving_build_authorized(producer, template_name, "DOZER_CONSTRUCT")
            .unwrap_or_else(|| {
                !matches!(
                    command_set_allows_unit(&producer.template_name, template_name),
                    Some(false)
                )
            });
        let team = producer.team;
        let owner_player_id = producer.owner_player_id;
        // C++ ControlBarCommand.cpp:1139-1141 — pending BUILD greys every construct cameo.
        let factory_disabled =
            producer.is_disabled() || producer.dozer_tasks.requests[0].target.is_some();
        let has_prereq = match owner_player_id {
            Some(player_id) => {
                self.player_satisfies_build_prerequisites(player_id, template_name)
                    && self.can_start_superweapon_building_for_player(player_id, template_name)
            }
            None => {
                self.team_satisfies_build_prerequisites(team, template_name)
                    && self.can_start_superweapon_building(team, template_name)
            }
        };
        let (player_can_build, ignore_prereq) = self.host_player_can_build(
            owner_player_id,
            team,
            template_name,
            template.is_kind_of(KindOf::Structure),
            template.buildable_status,
        );
        let has_prereq = player_can_build && command_set_ok && (ignore_prereq || has_prereq);
        let owner = match owner_player_id {
            Some(player_id) => self.get_player(player_id),
            None => self.get_player_by_team(team),
        };
        let has_money = match owner {
            Some(p) => {
                let cost = self.modified_build_cost_supplies(
                    p.id,
                    template_name,
                    template.build_cost.supplies,
                );
                p.resources.supplies >= cost
            }
            None => false,
        };
        let maxed_out = !self.can_build_more_of_type(owner_player_id, team, template_name);
        can_make_type_from_checks_residual(
            has_prereq,
            has_money,
            factory_disabled,
            false,
            false,
            maxed_out,
        )
    }

    /// C++ ProductionUpdate::queueUpgrade OBJECT gate: hasUpgrade or
    /// !affectedByUpgrade (drone ConflictsWith mux) cannot be queued.
    pub fn producer_refuses_completed_object_upgrade(
        &self,
        producer_id: ObjectId,
        upgrade_name: &str,
    ) -> bool {
        self.is_object_scoped_upgrade(upgrade_name)
            && self
                .objects
                .get(&producer_id)
                .is_some_and(|obj| obj.refuses_object_upgrade(upgrade_name))
    }

    pub fn enqueue_production(&mut self, producer_id: ObjectId, template_name: String) -> bool {
        self.enqueue_production_with_effects(producer_id, template_name, &mut Default::default())
    }
    pub(crate) fn enqueue_production_with_effects(
        &mut self,
        producer_id: ObjectId,
        template_name: String,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::{
            CANMAKE_NO_MONEY, CANMAKE_OK,
        };
        use crate::game_logic::host_stealth_fighter::requires_stealth_fighter_science;

        let Some(template) = self.templates.get(&template_name) else {
            return false;
        };
        let Some(producer) = self.objects.get(&producer_id).filter(|producer| {
            producer.building_data.is_some() && host_object_has_production_update(self, producer)
        }) else {
            return false;
        };
        let science_gated = requires_stealth_fighter_science(&template_name);
        // C++ BuildAssistant::canMakeUnit residual gate (before charging).
        let can_make = self.can_make_unit(producer_id, &template_name);
        if can_make != CANMAKE_OK {
            if can_make == CANMAKE_NO_MONEY {
                if let Some(producer) = self.objects.get(&producer_id) {
                    let owner = match producer.owner_player_id {
                        Some(player_id) => self.get_player(player_id),
                        None => self.get_player_by_team(producer.team),
                    };
                    if let Some(p) = owner {
                        let pid = p.id;
                        let is_local = self.is_local_player(pid);
                        self.try_eva_insufficient_funds(pid);
                        // C++ ControlBarCommandProcessing.cpp:388-389 — every
                        if is_local {
                            if let Some(ui) = effects.ui.as_deref_mut() { ui.hud_message("GUI:NotEnoughMoneyToBuild", self.get_frame()); }
                        }
                    }
                }
            } else if can_make
                == crate::game_logic::host_production_buildable_command_residual::CANMAKE_QUEUE_FULL
            {
                // C++ ControlBarCommandProcessing.cpp:392-395 — queue-full text.
                if let Some(ui) = effects.ui.as_deref_mut() { ui.hud_message("GUI:ProductionQueueFull", self.get_frame()); }
            } else if can_make
                == crate::game_logic::host_production_buildable_command_residual::CANMAKE_PARKING_PLACES_FULL
            {
                // C++ ControlBarCommandProcessing.cpp:397-400.
                if let Some(ui) = effects.ui.as_deref_mut() { ui.hud_message("GUI:ParkingPlacesFull", self.get_frame()); }
            } else if can_make
                == crate::game_logic::host_production_buildable_command_residual::CANMAKE_MAXED_OUT_FOR_PLAYER
            {
                // C++ ControlBarCommandProcessing.cpp:402-405.
                if let Some(ui) = effects.ui.as_deref_mut() { ui.hud_message("GUI:UnitMaxedOut", self.get_frame()); }
            }
            if science_gated
                && can_make
                    == crate::game_logic::host_production_buildable_command_residual::CANMAKE_NO_PREREQ
            {
                self.stealth_fighter_science.record_production_denied();
            }
            return false;
        }
        // C++ ThingTemplate::calcCostToBuild / calcTimeToBuild are evaluated
        // for the actual controlling Player.  Resolve that identity before a
        // mutable player borrow so the queue charge uses the same exact
        // General name-key modifiers as C++.
        let Some(player_id) = producer.owner_player_id.or_else(|| {
            self.get_player_by_team(producer.team)
                .map(|player| player.id)
        }) else {
            return false;
        };
        let mut charged_cost = template.build_cost;
        charged_cost.supplies = self.modified_build_cost_supplies(
            player_id,
            &template_name,
            charged_cost.supplies,
        );
        let total_time =
            self.modified_build_time_seconds(player_id, &template_name, template.build_time);
        let quantity = self.production_quantity_modifier_for_object(producer, template);

        // C++ ProductionUpdate::queueCreateUnit reserveDoorForExit before charge.
        let reserved_exit_door =
            if self.should_reserve_airfield_door_when_queued(producer_id, template) {
                match self.reserve_airfield_door_for_exit(producer_id) {
                    Some(door) => Some(door),
                    None => return false,
                }
            } else {
                None
            };

        let Some((player, economy_events)) = self.player_and_economy_events_mut(player_id) else {
            if let Some(door) = reserved_exit_door {
                self.unreserve_airfield_door_for_exit(producer_id, door);
            }
            return false;
        };
        if !player.spend_resources(&charged_cost, economy_events) {
            // Race residual: money spent between can_make and charge.
            if let Some(door) = reserved_exit_door {
                self.unreserve_airfield_door_for_exit(producer_id, door);
            }
            self.try_eva_insufficient_funds(player_id);
            return false;
        }

        // Door reservation and the money debit leave the validated queue in place.
        self
            .objects
            .get_mut(&producer_id)
            .and_then(|producer| producer.building_data.as_mut())
            .expect("validated production queue")
            .push_authorized_unit(template_name, quantity, total_time, charged_cost);
        if science_gated {
            self.stealth_fighter_science.record_production_enqueue();
        }
        true
    }

    /// Unlock a science for a team and record residual honesty hooks.
    ///
    /// Fail-closed: not full PrerequisiteSciences rank tree / control-bar UI.
    pub fn unlock_team_science(&mut self, team: Team, science_name: &str) -> bool {
        use crate::game_logic::host_stealth_fighter::is_stealth_fighter_science;
        use crate::game_logic::host_unit_training::is_unit_training_science;

        let player_id = {
            let Some(player) = self.get_player_mut_by_team(team) else {
                return false;
            };
            if !player.unlock_science(science_name) {
                return false;
            }
            player.id
        };
        if is_stealth_fighter_science(science_name) {
            self.stealth_fighter_science.record_science_unlock();
        }
        if is_unit_training_science(science_name) {
            self.unit_training.record_science_unlock();
        }
        self.on_special_power_science_creation(player_id, science_name);
        true
    }

    /// Record SCIENCE_StealthFighter unlock honesty (PurchaseScience residual path).
    pub fn record_stealth_fighter_science_unlock(&mut self) {
        self.stealth_fighter_science.record_science_unlock();
    }

    /// Host SCIENCE_StealthFighter residual honesty registry.
    pub fn stealth_fighter_science(
        &self,
    ) -> &crate::game_logic::host_stealth_fighter::HostStealthFighterRegistry {
        &self.stealth_fighter_science
    }
}

fn leftover_kindof_bits(template_name: &str) -> u128 {
    leftover_thing_template(template_name)
        .map(|tmpl| tmpl.get_kindof_bits())
        .unwrap_or(0)
}

fn leftover_has_ai_update(template_name: &str) -> Option<bool> {
    let tmpl = leftover_thing_template(template_name)?;
    Some(tmpl.get_behavior_module_info().iter().any(|entry| {
        let name = entry.name.as_str();
        name.eq_ignore_ascii_case("AIUpdateInterface")
            || name.eq_ignore_ascii_case("AIUpdate")
            || name.to_ascii_lowercase().ends_with("aiupdate")
    }))
}

fn leftover_thing_template(
    name: &str,
) -> Option<std::sync::Arc<game_engine::common::thing::thing_template::ThingTemplate>> {
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    factory.find_effective_template(name)
}

fn leftover_or_live_production_prereqs(
    template_name: &str,
    live: Option<&ThingTemplate>,
) -> Vec<game_engine::common::rts::ProductionPrerequisite> {
    if let Some(tmpl) = leftover_thing_template(template_name) {
        return tmpl.get_prereqs().to_vec();
    }
    if let Some(template) = live {
        if !template.production_prerequisites.is_empty() {
            return template.production_prerequisites.clone();
        }
    }
    // C++ FactionBuilding.ini / Science-authored `Prerequisites` residual:
    // retail superweapon + tech-building chains carried by the static sample
    // table apply when neither the leftover factory nor the live template
    // authored Prerequisites (C++ Player::canBuild →
    // ProductionPrerequisite::isSatisfied).
    if let Some(row) = crate::game_logic::host_production_buildable_command_residual::prereq_row_for_template_residual(template_name)
    {
        let mut prereq = game_engine::common::rts::ProductionPrerequisite::new();
        for (index, required) in row.prereq_objects.iter().enumerate() {
            // or_chain: every entry after the first is OR-with-previous
            // (C++ ProductionPrerequisite UNIT_OR_WITH_PREV flag).
            prereq.add_unit_prereq((*required).to_string(), row.or_chain && index > 0);
        }
        return vec![prereq];
    }
    Vec::new()
}

fn leftover_template_name_for_handle(
    handle: game_engine::common::rts::ThingTemplateHandle,
) -> Option<String> {
    if !handle.is_valid() {
        return None;
    }
    let id = u16::try_from(handle.value()).ok()?;
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    Some(factory.find_by_template_id(id)?.get_name().to_string())
}

fn object_matches_prereq_template(obj: &Object, required: &str) -> bool {
    if obj.template_name.eq_ignore_ascii_case(required) {
        return true;
    }
    let Some(owned) = leftover_thing_template(&obj.template_name) else {
        return false;
    };
    let Some(wanted) = leftover_thing_template(required) else {
        return false;
    };
    owned.is_equivalent_to(wanted.as_ref())
}

/// Host rotation about +Y sends local +X toward -Z. The C++ footprint,
/// sample and terrain helpers rotate in the (X, Z) plane toward +Z.
fn placement_plane_angle(host_yaw: f32) -> f32 {
    -host_yaw
}

/// One 2-D placement shape for the C++ collision-test math
/// (`PartitionFilterWouldCollide::allow`, PartitionManager.cpp:5149-5172).
struct PlacementShape {
    x: f32,
    z: f32,
    /// Host vertical position (C++ Coord3D z). Drives the
    /// `PartitionFilterWouldCollide` vertical overlap precondition.
    y: f32,
    /// C++ `GeometryInfo::getMaxHeightAbovePosition` for this shape: how far
    /// above its canonical position the geometry extends vertically.
    height: f32,
    angle: f32,
    geom_type: crate::game_logic::HostGeometryType,
    major: f32,
    minor: f32,
}

impl PlacementShape {
    /// C++ `GeometryInfo::getBoundingSphereRadius` coarse bound: the
    /// partition iteration only visits shapes whose bounding circles can
    /// touch; the exact per-shape test decides below.
    fn bounding_radius(&self) -> f32 {
        if self.geom_type == crate::game_logic::HostGeometryType::Box {
            (self.major * self.major + self.minor * self.minor).sqrt()
        } else {
            self.major
        }
    }

    /// C++ `rectToFourPoints` (PartitionManager.cpp:787-810): the four
    /// corners of the oriented box (y-axis of the C++ code is the port z).
    fn to_four_points(&self) -> [(f32, f32); 4] {
        let (s, c) = placement_plane_angle(self.angle).sin_cos();
        let exc = self.major * c;
        let eyc = self.minor * c;
        let exs = self.major * s;
        let eys = self.minor * s;
        [
            (self.x - exc - eys, self.z + eyc - exs),
            (self.x + exc - eys, self.z + eyc + exs),
            (self.x - exc + eys, self.z - eyc - exs),
            (self.x + exc + eys, self.z - eyc + exs),
        ]
    }

    /// C++ `testRotatedPointsAgainstRect` point core (PartitionManager.cpp
    /// :741-769): inverse-rotate the point into the box frame and compare
    /// against (major, minor); spheres use major for both extents.
    fn contains_rotated_point(&self, x: f32, z: f32) -> bool {
        let minor = if self.geom_type == crate::game_logic::HostGeometryType::Sphere {
            self.major
        } else {
            self.minor
        };
        let (s, c) = (-placement_plane_angle(self.angle)).sin_cos();
        let px = x - self.x;
        let pz = z - self.z;
        let nx = (px * c - pz * s).abs();
        let nz = (px * s + pz * c).abs();
        nx <= self.major && nz <= minor
    }
}

/// C++ `xy_collideTest_Rect_Rect` (PartitionManager.cpp:930-955): rotated
/// boxes collide when any corner of one lies inside the other.
fn xy_rect_rect_collide(a: &PlacementShape, b: &PlacementShape) -> bool {
    a.to_four_points()
        .iter()
        .any(|&(x, z)| b.contains_rotated_point(x, z))
        || b.to_four_points()
            .iter()
            .any(|&(x, z)| a.contains_rotated_point(x, z))
}

/// C++ `xy_collideTest_Circle_Rect` (PartitionManager.cpp:817-824) squares
/// the round shape (minor := major) and falls through to the rect test.
fn circle_as_square(shape: &PlacementShape) -> PlacementShape {
    PlacementShape {
        x: shape.x,
        z: shape.z,
        y: shape.y,
        height: shape.height,
        angle: shape.angle,
        geom_type: crate::game_logic::HostGeometryType::Box,
        major: shape.major,
        minor: shape.major,
    }
}

/// C++ shape-pair dispatch (`theCollideTestProcs`, PartitionManager.cpp:928
/// ff): circle-circle uses the major radii; any round-vs-box squares the
/// round shape; box-vs-box is the corner test. The vertical interval gate of
/// `PartitionFilterWouldCollide::allow` (PartitionManager.cpp:5154-5156) and
/// `geomCollidesWithGeom` (PartitionManager.cpp:1974-1977) runs first: shapes
/// whose vertical extents do not overlap — an airborne jet or helicopter
/// passing high above the pad — never collide.
fn xy_shapes_collide(a: &PlacementShape, b: &PlacementShape) -> bool {
    // C++ invariant vertical precondition:
    // `thisPos.z + thisGeom.maxHeightAbove >= thatPos.z &&
    //  thisPos.z <= thatPos.z + thatGeom.maxHeightAbove`.
    if !(a.y + a.height >= b.y && a.y <= b.y + b.height) {
        return false;
    }
    let dx = b.x - a.x;
    let dz = b.z - a.z;
    let bound = a.bounding_radius() + b.bounding_radius();
    if dx * dx + dz * dz > bound * bound {
        return false;
    }
    match (a.geom_type, b.geom_type) {
        (crate::game_logic::HostGeometryType::Box, crate::game_logic::HostGeometryType::Box) => {
            xy_rect_rect_collide(a, b)
        }
        (crate::game_logic::HostGeometryType::Box, _) => {
            xy_rect_rect_collide(a, &circle_as_square(b))
        }
        (_, crate::game_logic::HostGeometryType::Box) => {
            xy_rect_rect_collide(&circle_as_square(a), b)
        }
        _ => dx * dx + dz * dz <= (a.major + b.major) * (a.major + b.major),
    }
}

/// C++ BuildAssistant.cpp:773-782 / 822-828 expands placement bounds.
fn factory_expanded_bounds(
    shape: &PlacementShape,
    major_extra: f32,
    minor_extra: f32,
) -> PlacementShape {
    let major = shape.major + major_extra;
    PlacementShape {
        x: shape.x,
        z: shape.z,
        y: shape.y,
        // C++ BuildAssistant.cpp:773-782 / 822-828: a non-box source is reset
        // with `set(GEOMETRY_BOX, false, 40, …)` — the expanded bounds of a
        // round structure are exactly 40 units tall. A box keeps its authored
        // height.
        height: if shape.geom_type == crate::game_logic::HostGeometryType::Box {
            shape.height
        } else {
            40.0
        },
        angle: shape.angle,
        geom_type: crate::game_logic::HostGeometryType::Box,
        major,
        minor: if shape.geom_type == crate::game_logic::HostGeometryType::Box {
            shape.minor + minor_extra
        } else {
            major
        },
    }
}

/// BuildAssistant.cpp:783-795 / 829-843 places each factory's exit
/// using that structure's own facing, width, and geometry.
fn factory_exit_shape(shape: &PlacementShape, width: f32) -> Option<PlacementShape> {
    if width <= 0.0 {
        return None;
    }
    let half = width / 2.0;
    let offset = shape.major + half;
    let (s, c) = placement_plane_angle(shape.angle).sin_cos();
    Some(PlacementShape {
        x: shape.x + c * offset,
        z: shape.z + s * offset,
        // C++ keeps the source geometry type for the exit rectangle, so its
        // vertical position and max-height-above carry over unchanged.
        y: shape.y,
        height: shape.height,
        angle: shape.angle,
        geom_type: shape.geom_type,
        major: half,
        minor: if shape.geom_type == crate::game_logic::HostGeometryType::Box {
            shape.minor
        } else {
            shape.major
        },
    })
}

impl GameLogic {
    /// C++ team membership: is `object` on one of `player_id`'s team
    /// prototypes? Objects carry their controlling player; an object without
    /// one belongs to its faction's player only when that player is unique,
    /// so same-faction players never pool their objects.
    pub(crate) fn object_owned_by_player(&self, object: &Object, player_id: u32) -> bool {
        match object.owner_player_id {
            Some(owner) => owner == player_id,
            None => {
                let mut same_faction = self
                    .players
                    .values()
                    .filter(|player| player.team == object.team);
                match (same_faction.next(), same_faction.next()) {
                    (Some(player), None) => player.id == player_id,
                    _ => false,
                }
            }
        }
    }

    /// Lower-cased names of templates for which C++ `ThingTemplate::isBuildFacility`
    /// is true: command centers, plus every template in the first OR-group of
    /// another template's unit prerequisites (`ThingTemplate::resolveNames`,
    /// ThingTemplate.cpp:1253-1272 via
    /// `ProductionPrerequisite::getAllPossibleBuildFacilityTemplates`).
    pub fn invalidate_build_facility_template_names_cache(&self) {
        *self.build_facility_template_names_cache.borrow_mut() = None;
        *self.fx_template_drawings_cache.borrow_mut() = None;
        *self.known_template_names_cache.borrow_mut() = None;
        *self.template_alias_names_cache.borrow_mut() = None;
    }

    /// Sorted template names (first 512) frozen into every PresentationFrame.
    /// Rebuilt only when the template set changes, not per presentation update.
    pub(crate) fn presentation_known_template_names(&self) -> std::sync::Arc<Vec<String>> {
        if let Some((count, names)) = self.known_template_names_cache.borrow().as_ref() {
            if *count == self.templates.len() {
                return std::sync::Arc::clone(names);
            }
        }
        let mut names: Vec<String> = self.templates.keys().cloned().collect();
        names.sort();
        names.truncate(512);
        let names = std::sync::Arc::new(names);
        *self.known_template_names_cache.borrow_mut() =
            Some((self.templates.len(), std::sync::Arc::clone(&names)));
        names
    }

    pub fn build_facility_template_names(&self) -> std::sync::Arc<std::collections::HashSet<String>> {
        if let Some(cached) = self.build_facility_template_names_cache.borrow().as_ref() {
            return std::sync::Arc::clone(cached);
        }
        let names = std::sync::Arc::new(self.compute_build_facility_template_names());
        *self.build_facility_template_names_cache.borrow_mut() = Some(std::sync::Arc::clone(&names));
        names
    }

    fn compute_build_facility_template_names(&self) -> std::collections::HashSet<String> {
        const MAX_BF: usize = 32;
        let mut names = std::collections::HashSet::new();
        // Resolve the existing legacy factory's linked list once per census,
        // rather than walking it once for every prerequisite. Keep the first
        // template for duplicate IDs, matching find_by_template_id.
        let mut template_names_by_id = None;
        for template in self.templates.values() {
            if template.kind_of.contains(&KindOf::CommandCenter) {
                names.insert(template.name.to_ascii_lowercase());
            }
            for prereq in &template.production_prerequisites {
                for (i, rec) in prereq.get_unit_prereqs().iter().enumerate() {
                    // C++ stops at the first record not OR'd with its predecessor.
                    if (i > 0 && !rec.flags.has_or_with_prev()) || i >= MAX_BF {
                        break;
                    }
                    let name = rec
                        .unit
                        .and_then(|handle| {
                            if let Some(name) =
                                template.prerequisite_definitions.template_name(handle)
                            {
                                return Some(name.to_owned());
                            }
                            if !handle.is_valid() {
                                return None;
                            }
                            let id = u16::try_from(handle.value()).ok()?;
                            let names = template_names_by_id.get_or_insert_with(|| {
                                let guard =
                                    game_engine::common::thing::thing_factory::try_get_thing_factory()?;
                                let factory = guard.as_ref()?;
                                let mut names = std::collections::HashMap::new();
                                let mut current = factory.first_template().cloned();
                                while let Some(template) = current {
                                    names
                                        .entry(template.get_template_id())
                                        .or_insert_with(|| template.get_name().to_string());
                                    current = template.get_next_template();
                                }
                                Some(names)
                            });
                            match names {
                                Some(names) => names.get(&id).cloned(),
                                None => leftover_template_name_for_handle(handle),
                            }
                        })
                        .or_else(|| (!rec.name.is_empty()).then(|| rec.name.clone()));
                    if let Some(name) = name {
                        names.insert(name.to_ascii_lowercase());
                    }
                }
            }
        }
        names
    }
}

#[cfg(test)]
#[path = "production_player_policy_owner_tests.rs"]
mod production_player_policy_owner_tests;

#[cfg(test)]
#[path = "production_facility_cache_tests.rs"]
mod production_facility_cache_tests;

#[test]
fn placement_corners_and_factory_clearance_follow_the_rendered_yaw() {
    use crate::game_logic::HostGeometryType;
    use glam::{Mat4, Vec3};

    let center = Vec3::new(110.0, 0.0, 90.0);
    for angle in [0.63_f32, -0.63, std::f32::consts::FRAC_PI_2] {
        let transform = Mat4::from_translation(center) * Mat4::from_rotation_y(angle);
        let shape = PlacementShape {
            x: center.x,
            z: center.z,
            y: center.y,
            height: 10.0,
            angle,
            geom_type: HostGeometryType::Box,
            major: 30.0,
            minor: 5.0,
        };
        let corners = shape.to_four_points();
        for x in [-shape.major, shape.major] {
            for z in [-shape.minor, shape.minor] {
                let p = transform.transform_point3(Vec3::new(x, 0.0, z));
                assert!(corners.iter().any(|&(cx, cz)| {
                    (cx - p.x).abs() < 0.0001 && (cz - p.z).abs() < 0.0001
                }));
            }
        }
        let inside = transform.transform_point3(Vec3::X * 25.0);
        let outside = transform.transform_point3(Vec3::Z * 10.0);
        assert!(shape.contains_rotated_point(inside.x, inside.z));
        assert!(!shape.contains_rotated_point(outside.x, outside.z));

        let exit = factory_exit_shape(&shape, 20.0).unwrap();
        let front = transform.transform_point3(Vec3::X * 40.0);
        let back = transform.transform_point3(Vec3::NEG_X * 40.0);
        assert!(exit.contains_rotated_point(front.x, front.z));
        assert!(!exit.contains_rotated_point(back.x, back.z));
    }
}
