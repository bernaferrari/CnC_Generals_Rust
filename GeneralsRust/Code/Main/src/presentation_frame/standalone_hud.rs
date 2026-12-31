//! Standalone HUD projection for callers without a published PresentationFrame.
//! Native rendering reads the completed frame in apply.rs.
use crate::game_logic::{
    BuildingBehavior, GameLogic, KindOf, Object, ObjectId, ScriptPresentationEffects,
};
use crate::ui::{
    BuildQueueEntry, GameUIState, MinimapDot, RadarPing, UnitDisplayInfo, color_for_player,
};
use generals_game_domain::math::PortableMath as _;
use generals_sim::time::LOGIC_FRAMES_PER_SECOND;

impl GameLogic {
    /// Read the standalone HUD and consume pending beacon and radar notifications.
    pub fn update_ui_state(&mut self, player_id: u32) -> GameUIState {
        self.update_ui_state_with_effects(player_id, &mut Default::default())
    }

    pub(crate) fn update_ui_state_with_effects(
        &mut self,
        player_id: u32,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameUIState {
        // InGameUI.cpp:1571–1576, 2933–2948. Ended placements clear the
        // remaining preview bibs before drawing the world.
        if !effects
            .ui
            .as_deref()
            .is_some_and(|ui| ui.placement_preview_pending())
        {
            self.clear_placement_highlight_bibs_with_effects(effects);
        }
        let mut ui = player_ui_state(self, player_id);
        collect_ui_objects(self, &mut ui);
        ui.new_beacons = self
            .take_recent_beacons()
            .into_iter()
            .filter(|p| !crate::command_executor::host_beacon_position_is_hidden(self, *p))
            .collect();
        drain_ui_radar(self, &mut ui);
        ui
    }
}

fn player_ui_state(world: &GameLogic, player_id: u32) -> GameUIState {
    let player = world.get_player(player_id);
    let local_has_radar = world
        .local_player_id()
        .and_then(|id| world.get_player(id))
        .is_some_and(|p| p.has_radar());
    let mut ui = GameUIState {
        player_id,
        player_name: player
            .map(|p| p.name.clone())
            .unwrap_or_else(|| format!("Commander {}", player_id + 1)),
        credits_per_second: 0.0,
        is_game_paused: world.is_paused(),
        current_game_time: world.get_total_play_time(),
        fps: LOGIC_FRAMES_PER_SECOND,
        script_messages: world.script_broadcast_texts(),
        cinematic_letterbox: world.cinematic_letterbox(),
        cinematic_text: world.cinematic_text().map(str::to_owned),
        military_caption: world.military_caption_text().map(str::to_owned),
        radar_enabled: world.radar_forced() || (world.radar_script_enabled() && local_has_radar),
        radar_forced: world.radar_forced(),
        objectives: world.mission_objectives().to_vec(),
        ..GameUIState::default()
    };
    if let Some(player) = player {
        ui.credits = player.resources.supplies as i32;
        (ui.power_generated, ui.power_used) =
            BuildingBehavior::calculate_power_for_team(player.team, world.host_objects());
        ui.max_power = ui.power_generated;
        ui.selected_units.clone_from(&player.selected_objects);
        ui.selected_unit_infos = world
            .selected_objects_for_display(&ui.selected_units)
            .map(|(id, obj)| unit_display_info(id, obj))
            .collect();
    }
    ui.selection_panel =
        crate::ui::ControlBarSelectionPanelState::from_unit_infos(ui.selected_unit_infos.clone());
    ui
}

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

fn collect_ui_objects(world: &GameLogic, ui: &mut GameUIState) {
    let map = generals_presentation::minimap::MinimapCoordinates::normalized(world.world_bounds());
    let visible = world.minimap_visibility_for_player(ui.player_id);
    for (&id, obj) in world.host_objects().registered() {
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
        if (structure || obj.is_kind_of(KindOf::Selectable)) && visible(id, obj) {
            let color = MinimapDot::team_index(obj.team);
            let size = if structure { 4.0 } else { 2.0 };
            ui.minimap_unit_dots.push(MinimapDot::from_world(
                &map,
                obj.get_position(),
                color_for_player(color),
                size,
            ));
        }
        if let Some(owner) = obj.owner_player_id
            && !obj.display.appearance.drawable_hidden
            && crate::command_executor::host_object_is_beacon(world, id)
            && !crate::command_executor::host_beacon_is_hidden(world, id)
        {
            ui.minimap_beacons.push(MinimapDot::from_world(
                &map,
                obj.get_position(),
                color_for_player(owner as u8),
                4.0,
            ));
        }
    }
    // Registrations are newest first. Only beacons use placement order.
    ui.minimap_beacons.reverse();
    ui.minimap_coordinates = Some(map);
}

fn drain_ui_radar(world: &mut GameLogic, ui: &mut GameUIState) {
    const RADAR_PING_LIFETIME: f32 = 6.0;
    world.drain_standalone_radar(|entry| {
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
    });
    ui.last_radar_ping = world.last_radar_event_position();
}
