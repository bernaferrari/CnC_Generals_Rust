//! Host UI state snapshot, script/radar messages, and minimap beacon accessors.
#![allow(unused_imports, non_snake_case)]
use generals_game_domain::math::PortableMath as _;
use super::*;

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
            || object.display.appearance.drawable_hidden
            || crate::command_executor::host_beacon_is_hidden(logic, *id)
        {
            continue;
        }
        entries.push((owner, object.get_position()));
    }
    entries
}

impl GameLogic {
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
        let player = self.roster.players.get(&player_id);

        let (credits, power_generated, power_used, max_power, credits_per_second) =
            if let Some(p) = player {
                let (produced, consumed) =
                    super::super::super::buildings::BuildingBehavior::calculate_power_for_team(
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
                        name: obj.identity.name.clone(),
                        health_current: obj.active_body_ledger.health.current,
                        health_maximum: obj.active_body_ledger.health.maximum,
                        unit_type: format!("{:?}", obj.identity.object_type),
                        current_order: if obj.targeting.target.is_some() {
                            "Attacking".to_string()
                        } else if obj.movement.target_position.is_some() {
                            "Moving".to_string()
                        } else {
                            "Idle".to_string()
                        },
                        veterancy_overlay: None,
                        production_progress: None,
                        production_template: None,
                        command_set_override: obj.orders.command_set_override.clone().unwrap_or_default(),
                        can_produce: obj.work.building_data.is_some()
                            && !obj.status.under_construction
                            && obj.work.construction.percent >= 1.0,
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
                let time_remaining = estimated_total_time * (1.0 - obj.work.construction.percent);

                build_queue.push(BuildQueueEntry {
                    template_name: obj.identity.name.clone(),
                    percent_complete: obj.work.construction.percent,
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
        ui_state.is_game_paused = self.timing.is_paused;
        ui_state.current_game_time = game_time;
        ui_state.fps = LOGIC_FRAMES_PER_SECOND;
        ui_state.frame_time_ms = 1000.0 / LOGIC_FRAMES_PER_SECOND;
        ui_state.performance_score = 1.0;
        ui_state.minimap_unit_dots = minimap_unit_dots;
        ui_state.minimap_beacons = minimap_beacons.clone();
        ui_state.new_beacons = std::mem::take(&mut self.mission.beacons.recent_beacons)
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
        for update in radar_notifier::drain_on(&self.services.world_services) {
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

        let radar_entries = self.mission.alerts.radar_notifications.drain();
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
                let pulse = 0.5 * (1.0 + (age * std::f32::consts::TAU).p_cos());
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
            self.mission.alerts.last_radar_event = Some(entry.clone());
        }
        ui_state.last_radar_ping = self.mission.alerts.last_radar_event.as_ref().map(|e| e.position);
        ui_state.script_messages = self
            .scenario.scripting.script_broadcasts
            .iter()
            .map(|msg| msg.text.clone())
            .collect();
        ui_state.cinematic_letterbox = self.mission.cinematics.cinematic_letterbox;
        ui_state.cinematic_text = self.mission.cinematics.cinematic_text.as_ref().map(|(text, _)| text.clone());
        ui_state.military_caption = self.mission.cinematics.military_caption.as_ref().map(|(text, _)| text.clone());
        // C++ W3DControlBar / ControlBarCallback:
        // isRadarForced() || (!isRadarHidden() && player->hasRadar())
        // radar_enabled here is script "not hidden"; has_radar is ownership residual.
        let local_has_radar = self
            .local_player_id()
            .and_then(|id| self.get_player(id))
            .map(|p| p.has_radar())
            .unwrap_or(false);
        ui_state.radar_enabled = self.mission.cinematics.radar_forced || (self.mission.cinematics.radar_enabled && local_has_radar);
        ui_state.radar_forced = self.mission.cinematics.radar_forced;
        ui_state.objectives = self.scenario.objectives.mission_objectives.clone();
        ui_state
    }

    /// Active script broadcast texts (presentation freeze).
    pub fn script_broadcast_texts(&self) -> Vec<String> {
        self.scenario.scripting.script_broadcasts
            .iter()
            .map(|msg| msg.text.clone())
            .collect()
    }

    /// Pending script messages this frame (presentation freeze; non-draining).
    pub fn peek_new_script_messages(&self) -> &[String] {
        &self.scenario.scripting.new_script_messages
    }

    pub fn cinematic_letterbox(&self) -> bool {
        self.mission.cinematics.cinematic_letterbox
    }

    #[cfg(test)]
    pub(crate) fn set_cinematic_letterbox(&mut self, enabled: bool) {
        self.mission.cinematics.cinematic_letterbox = enabled;
    }

    pub fn cinematic_text(&self) -> Option<&str> {
        self.mission.cinematics.cinematic_text.as_ref().map(|(t, _)| t.as_str())
    }

    /// C++ FONT_NAME leftover for `doDisplayCinematicText`.
    pub fn cinematic_font(&self) -> Option<&str> {
        self.mission.cinematics.cinematic_font.as_deref()
    }

    pub fn military_caption_text(&self) -> Option<&str> {
        self.mission.cinematics.military_caption.as_ref().map(|(t, _)| t.as_str())
    }

    /// Remaining military caption lifetime in milliseconds (0 if expired/absent).
    pub fn military_caption_remaining_ms(&self) -> Option<i32> {
        self.mission.cinematics.military_caption.as_ref().map(|(_, expiry)| {
            let rem = (*expiry - self.get_total_play_time()).max(0.0);
            (rem * 1000.0).round() as i32
        })
    }

    /// Remaining cinematic text lifetime in milliseconds.
    pub fn cinematic_text_remaining_ms(&self) -> Option<i32> {
        self.mission.cinematics.cinematic_text.as_ref().map(|(_, expiry)| {
            let rem = (*expiry - self.get_total_play_time()).max(0.0);
            (rem * 1000.0).round() as i32
        })
    }

    pub fn radar_script_enabled(&self) -> bool {
        self.mission.cinematics.radar_enabled
    }

    pub fn radar_forced(&self) -> bool {
        self.mission.cinematics.radar_forced
    }

    /// Push a script/UI message (broadcast + new-message feed).
    pub fn push_script_ui_message<S: Into<String>>(&mut self, message: S) {
        let msg = message.into();
        if msg.is_empty() {
            return;
        }
        self.scenario.scripting.script_broadcasts.push(ScriptBroadcast {
            text: msg.clone(),
            expires_at: self.get_total_play_time() + 10.0,
        });
        self.scenario.scripting.new_script_messages.push(msg);
    }

    #[cfg(test)]
    pub fn set_cinematic_text(&mut self, text: Option<String>) {
        if text.is_none() {
            self.mission.cinematics.cinematic_font = None;
        }
        self.mission.cinematics.cinematic_text = text.map(|t| (t, self.get_total_play_time() + 10.0));
    }

    #[cfg(test)]
    pub fn set_military_caption(&mut self, text: Option<String>) {
        self.mission.cinematics.military_caption = text.map(|t| (t, self.get_total_play_time() + 10.0));
    }

    pub fn set_radar_forced(&mut self, forced: bool) {
        self.mission.cinematics.radar_forced = forced;
    }

    /// Snapshot number of active beacons (used by HUD to clear highlights).

    #[cfg(test)]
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
        &self.mission.beacons.recent_beacons
    }
}
