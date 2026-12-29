//! Host UI state snapshot, script/radar messages, and minimap beacon accessors.
#![allow(unused_imports, non_snake_case)]
use generals_game_domain::math::PortableMath as _;
use super::*;

use crate::ui::{BuildQueueEntry, GameUIState, MinimapDot, RadarPing, UnitDisplayInfo};
use radar_notifications::RadarKind;

fn unit_display_info(object_id: ObjectId, obj: &Object) -> UnitDisplayInfo {
    UnitDisplayInfo {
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
    }
}

impl GameLogic {
    /// Update UI state from game logic
    /// This method extracts all data needed for UI rendering each frame
    /// Matches pattern from C++ InGameUI::preDraw() (InGameUI.h line 466)
    pub fn update_ui_state(&mut self, player_id: u32) -> GameUIState {
        self.update_ui_state_with_effects(player_id, &mut Default::default())
    }

    pub(crate) fn update_ui_state_with_effects(
        &mut self,
        player_id: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> GameUIState {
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

        let mut ui = self.player_ui_state(player_id);
        self.collect_ui_objects(&mut ui);
        ui.new_beacons = std::mem::take(&mut self.mission.beacons.recent_beacons)
            .into_iter()
            .filter(|p| !crate::command_executor::host_beacon_position_is_hidden(self, *p))
            .collect();
        self.drain_ui_radar(&mut ui);
        ui
    }

    fn player_ui_state(&self, player_id: u32) -> GameUIState {
        let player = self.roster.players.get(&player_id);
        let local_has_radar = self
            .local_player_id()
            .and_then(|id| self.get_player(id))
            .is_some_and(|p| p.has_radar());
        let mut ui = GameUIState {
            player_id,
            player_name: player
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("Commander {}", player_id + 1)),
            credits_per_second: 0.0,
            is_game_paused: self.timing.is_paused,
            current_game_time: self.get_total_play_time(),
            fps: LOGIC_FRAMES_PER_SECOND,
            script_messages: self.script_broadcast_texts(),
            cinematic_letterbox: self.cinematic_letterbox(),
            cinematic_text: self.cinematic_text().map(str::to_owned),
            military_caption: self.military_caption_text().map(str::to_owned),
            radar_enabled: self.radar_forced() || (self.radar_script_enabled() && local_has_radar),
            radar_forced: self.radar_forced(),
            objectives: self.scenario.objectives.mission_objectives.clone(),
            ..GameUIState::default()
        };
        if let Some(player) = player {
            ui.credits = player.resources.supplies as i32;
            (ui.power_generated, ui.power_used) =
                super::super::super::buildings::BuildingBehavior::calculate_power_for_team(
                    player.team,
                    self.objects.read(),
                );
            ui.max_power = ui.power_generated;
            ui.selected_units.clone_from(&player.selected_objects);
            ui.selected_unit_infos = ui
                .selected_units
                .iter()
                .filter_map(|&id| self.objects.get(&id).map(|obj| unit_display_info(id, obj)))
                .collect();
        }
        ui.selection_panel = crate::ui::ControlBarSelectionPanelState::from_unit_infos(
            ui.selected_unit_infos.clone(),
        );
        ui
    }

    fn collect_ui_objects(&self, ui: &mut GameUIState) {
        let (world_min, world_max) = self.world_bounds();
        let span_x = (world_max.x - world_min.x).max(1.0);
        let span_z = (world_max.z - world_min.z).max(1.0);
        let dot = |pos: Vec3, color, size| {
            MinimapDot::normalized(
                ((pos.x - world_min.x) / span_x).clamp(0.0, 1.0),
                ((pos.z - world_min.z) / span_z).clamp(0.0, 1.0),
                color,
                size,
            )
        };
        ui.minimap_coordinates = Some(crate::graphics::MinimapCoordinates {
            minimap_width: 1.0,
            minimap_height: 1.0,
            world_min,
            world_max,
            screen_pos: Vec2::ZERO,
        });

        let shroud = self.shroud_visibility_snapshot_for_player(ui.player_id);
        for (&id, obj) in self.objects.registered() {
            if obj.status.under_construction {
                let percent_complete = obj.work.construction.percent;
                ui.build_queue.push(BuildQueueEntry {
                    template_name: obj.identity.name.clone(),
                    percent_complete,
                    time_remaining: 30.0 * (1.0 - percent_complete),
                });
            }
            if !obj.is_alive() {
                continue;
            }
            let structure = obj.is_kind_of(KindOf::Structure);
            if (structure || obj.is_kind_of(KindOf::Selectable))
                && self.is_object_visible_on_minimap_for_player(
                    id,
                    obj,
                    ui.player_id,
                    shroud.as_ref(),
                )
            {
                let color = match obj.team {
                    Team::USA => 1,
                    Team::China => 0,
                    Team::GLA => 4,
                    Team::Neutral => 7,
                };
                let size = if structure { 4.0 } else { 2.0 };
                ui.minimap_unit_dots
                    .push(dot(obj.get_position(), color_for_player(color), size));
            }
            if let Some(owner) = obj.owner_player_id
                && !obj.display.appearance.drawable_hidden
                && crate::command_executor::host_object_is_beacon(self, id)
                && !crate::command_executor::host_beacon_is_hidden(self, id)
            {
                ui.minimap_beacons.push(dot(
                    obj.get_position(),
                    color_for_player(owner as u8),
                    4.0,
                ));
            }
        }
        // Registrations are newest first. Only beacons use placement order.
        ui.minimap_beacons.reverse();
    }

    fn drain_ui_radar(&mut self, ui: &mut GameUIState) {
        for update in radar_notifier::drain_on(&self.services.world_services) {
            let (message, kind) = match update.event_type {
                RadarEventType::BaseAttacked => ("Base under attack", RadarKind::Attack),
                RadarEventType::EnemyDetected => ("Enemy detected", RadarKind::Generic),
                RadarEventType::UnitCreated => ("Unit ready", RadarKind::Generic),
                RadarEventType::UnitDestroyed => ("Unit lost", RadarKind::Generic),
                // Beacon events are handled separately.
                RadarEventType::BeaconPlaced | RadarEventType::BeaconRemoved => continue,
            };
            let position = Vec3::new(update.position.0, 0.0, update.position.1);
            self.queue_radar_message_at(message, position, kind);
        }

        const RADAR_PING_LIFETIME: f32 = 6.0;
        // max_by takes the last equal timestamp. Preserve Ally > Attack > Generic.
        let mut latest_by_kind: [Option<RadarEntry>; 3] = [None, None, None];
        let alerts = &mut self.mission.alerts;
        for entry in alerts.radar_notifications.drain() {
            let kind = entry.kind;
            ui.push_radar_message(&entry.text, entry.position, kind);
            let age = (ui.current_game_time - entry.timestamp).max(0.0);
            if age <= RADAR_PING_LIFETIME {
                // Fade out linearly and add a soft pulse to mimic C++ radar blips.
                let normalized = (1.0 - age / RADAR_PING_LIFETIME).clamp(0.0, 1.0);
                let pulse = 0.5 * (1.0 + (age * std::f32::consts::TAU).p_cos());
                let intensity = (normalized * 0.6 + pulse * 0.4).clamp(0.0, 1.0);
                ui.radar_pings.push(RadarPing {
                    position: entry.position,
                    intensity,
                    age_seconds: age,
                    kind,
                });
            }
            let slot = &mut latest_by_kind[kind as usize];
            if slot.as_ref().is_none_or(|e| entry.timestamp >= e.timestamp) {
                *slot = Some(entry);
            }
        }
        if let Some(entry) = latest_by_kind.into_iter().flatten().max_by(|a, b| {
            a.timestamp
                .partial_cmp(&b.timestamp)
                .unwrap_or(std::cmp::Ordering::Equal)
        }) {
            alerts.last_radar_event = Some(entry);
        }
        ui.last_radar_ping = alerts.last_radar_event.as_ref().map(|e| e.position);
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

    /// The same pending prefix keeps its identity across queries and publication.
    pub(crate) fn script_message_end(&self) -> u64 {
        let scripts = &self.scenario.scripting;
        scripts.published_script_messages + scripts.new_script_messages.len() as u64
    }

    /// Transfer one-shot notifications to the published frame. Timed broadcasts
    /// remain on the script owner until their own expiry.
    pub(crate) fn take_new_script_messages(&mut self) -> Vec<String> {
        self.scenario.scripting.published_script_messages = self.script_message_end();
        std::mem::take(&mut self.scenario.scripting.new_script_messages)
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
