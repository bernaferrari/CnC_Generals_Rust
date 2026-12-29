use super::*;
include!("command_set_strip.rs");

#[cfg(all(test, feature = "game_client"))]
#[path = "control_bar_power_tests.rs"]
mod control_bar_power_tests;

/// Audio event captured at tick end with all GameLogic-owned facts already
/// resolved so the main/audio thread can admit and play strictly once without
/// borrowing `GameLogic`.
#[derive(Debug, Clone)]
pub struct PreResolvedAudioEvent {
    pub event: crate::game_logic::AudioEventRequest,
    pub position_shroud_clear: Option<bool>,
    pub bound_object: Option<(std::sync::Arc<()>, glam::Vec3)>,
}

/// Ordered per-tick audio admission packet produced by the simulation thread
/// and consumed by `AudioManagerSubsystem` on the main thread.
#[derive(Debug, Clone)]
pub struct PreResolvedPresentationAudio {
    pub locality: crate::game_logic::audio_dispatch_impl::LiveAudioLocality,
    pub events: Vec<PreResolvedAudioEvent>,
}

impl PreResolvedPresentationAudio {
    pub(crate) fn retain_seek_controls(&mut self) {
        self.events.retain(|pre| pre.event.is_playback_control());
    }
}

impl PresentationFrame {
    /// Selected unit identity (health/name/type) from snapshot only.
    ///
    /// Prefer player selection list; fall back to objects marked selected on the frame
    /// when the player list is empty (common right after click-select before player list
    /// is mirrored).
    pub fn selected_unit_display_infos(&self) -> Vec<crate::ui::UnitDisplayInfo> {
        use crate::ui::UnitDisplayInfo;

        // Selection display residual fail-closed on sold/unselectable/
        // masked (not only destroyed). C++ ControlBarCommand.cpp:1048-1078 still
        // shows a disabled completed structure so Sell/Stop/Rally stay reachable.
        // Under-construction is combat-disabled but must keep CancelConstruction.
        let usable = |o: &RenderableObject| !o.destroyed && !o.construction.sold && !o.selection.unselectable && !o.masked;
        let mut selected_infos = Vec::with_capacity(self.selected.len());
        for &id in &self.selected {
            if let Some(ro) = self.objects.last_by_id(id).filter(|o| usable(o)) {
                selected_infos.push(Self::unit_display_info_from_renderable(ro));
            }
        }
        if selected_infos.is_empty() {
            for ro in self.objects.iter().filter(|o| o.selected && usable(o)) {
                selected_infos.push(Self::unit_display_info_from_renderable(ro));
            }
        }
        selected_infos
    }

    fn unit_display_info_from_renderable(ro: &RenderableObject) -> crate::ui::UnitDisplayInfo {
        let (production_template, production_progress, production_is_upgrade) = ro
            .production.queue
            .first()
            .map(|p| {
                (
                    Some(p.template_name.clone()),
                    Some(p.progress_ratio),
                    p.is_upgrade,
                )
            })
            .unwrap_or((None, None, false));
        crate::ui::UnitDisplayInfo {
            object_id: ro.id,
            name: ro.template_name.clone(),
            health_current: ro.health_current,
            health_maximum: ro.health_max.max(1.0),
            unit_type: if ro.is_structure {
                "Structure".into()
            } else if ro.is_unit {
                "Unit".into()
            } else {
                "Object".into()
            },
            current_order: if ro.weapon.attacking {
                "Attack".into()
            } else if ro.motion.moving {
                "Move".into()
            } else if production_template.is_some() {
                if production_is_upgrade {
                    "Research".into()
                } else {
                    "Produce".into()
                }
            } else {
                "Idle".into()
            },
            veterancy_overlay: ro.experience.veterancy.chevron_overlay().map(str::to_string),
            production_progress,
            production_template,
            production_is_upgrade,
            production_paused: ro.production.paused,
            command_set_override: ro.commands.command_set_override.clone(),
            can_produce: ro.production.can_produce,
        }
    }

    /// Apply presentation identity fields onto a HUD/UI state (production consumer path).
    /// Does not re-borrow GameLogic — uses only owned snapshot data.
    ///
    /// Overwrites **selection IDs, selected unit health/name, and minimap unit dots**
    /// so a prior live `update_ui_state` walk cannot leave stale identity when a frame
    /// is available.
    pub fn apply_to_ui_state(&self, ui: &mut crate::ui::GameUIState) {
        self.apply_to_ui_state_with_selection(ui, self.selected_unit_display_infos());
    }

    pub(crate) fn apply_to_ui_state_with_selection(
        &self,
        ui: &mut crate::ui::GameUIState,
        infos: Vec<crate::ui::UnitDisplayInfo>,
    ) {
        let hud = self.hud_read_model();
        self.apply_can_make_cameos_to_ui_state(ui);

        ui.rank_level = self.local.rank_level;
        ui.skill_points = self.local.skill_points;
        ui.science_purchase_points = self.local.science_purchase_points;
        ui.rank_progress_percent = self.local.rank_progress_percent;
        ui.superweapon_timers = hud
            .superweapon_timers
            .iter()
            .map(|t| crate::ui::hud_state::UiSuperweaponTimer {
                name: t.name.clone(),
                template_name: t.template_name.clone(),
                icon: t.icon.clone(),
                recharge_time: t.recharge_time,
                remaining: t.remaining,
                unlocked: t.unlocked,
                ready: t.ready,
            })
            .collect();
        use crate::game_logic::victory::PlayerOutcome;
        use crate::ui::{BuildQueueEntry, MinimapDot, color_for_player};

        ui.current_game_time = hud.total_play_time_seconds;
        ui.credits = hud.local_supplies as i32;
        // Prefer produced/consumed residual when present (energy bar parity).
        ui.power_generated = hud.local_power_produced.max(hud.local_power).max(0);
        ui.power_used = hud.local_power_consumed.max(0);
        ui.max_power = ui.power_generated.max(1);
        ui.player_id = hud.local_player_id;
        ui.selected_units = hud.selected.to_vec();
        ui.match_over = self.match_info.match_over;
        ui.selected_unit_infos = infos;
        // Radar residual from snapshot events (no live update_ui_state re-read).
        {
            use crate::ui::{RadarMessageEntry, RadarPing, RadarPingKind};
            let mut messages = Vec::new();
            let mut pings = Vec::new();
            let mut last_ping = ui.last_radar_ping;
            for ev in &self.events {
                if let PresentationEvent::RadarMessage {
                    text,
                    position,
                    kind,
                    ..
                } = ev
                {
                    let ping_kind = match kind {
                        1 => RadarPingKind::Attack,
                        2 => RadarPingKind::Ally,
                        _ => RadarPingKind::Generic,
                    };
                    messages.push(text.clone());
                    ui.radar_events.push(RadarMessageEntry {
                        text: text.clone(),
                        position: Some(*position),
                        kind: ping_kind,
                    });
                    if position.length_squared() > 0.0001 {
                        pings.push(RadarPing {
                            position: *position,
                            intensity: 1.0,
                            age_seconds: 0.0,
                            kind: ping_kind,
                        });
                        last_ping = Some(*position);
                    }
                }
            }
            if !messages.is_empty() {
                ui.radar_messages.extend(messages);
                // Cap residual feed.
                let excess = ui.radar_messages.len().saturating_sub(32);
                if excess > 0 {
                    ui.radar_messages.drain(0..excess);
                }
            }
            if !pings.is_empty() {
                ui.radar_pings.extend(pings);
                let excess = ui.radar_pings.len().saturating_sub(32);
                if excess > 0 {
                    ui.radar_pings.drain(0..excess);
                }
            }
            ui.last_radar_ping = last_ping;
        }
        // These are the active contents of this frame, including expiry.
        // One-shot notifications are delivered separately via new_script_messages.
        ui.script_messages.clone_from(&self.messages.script_messages);
        ui.cinematic_letterbox = self.captions.cinematic_letterbox;
        ui.cinematic_text.clone_from(&self.captions.cinematic_text);
        ui.military_caption.clone_from(&self.captions.military_caption);
        ui.radar_enabled = hud.radar_ui_enabled;
        ui.radar_forced = hud.radar_forced;
        // Script named-timer / cameo / superweapon residual from snapshot.
        ui.named_timers = self.indicators.named_timers.clone();
        ui.named_timer_display_shown = self.indicators.named_timer_display_shown;
        ui.cameo_flash = self.indicators.cameo_flash.clone();
        ui.superweapon_display_enabled = self.indicators.superweapon_display_enabled;
        ui.superweapon_hidden_objects = self.indicators.superweapon_hidden_objects.clone();
        ui.objectives = hud.objectives.to_vec();
        ui.pending_movie = self.messages.pending_movie.clone();
        ui.pending_radar_movie = self.messages.pending_radar_movie.clone();
        ui.pending_music_stop = self.messages.pending_music_stop;
        ui.pending_popup_messages = hud
            .pending_popup_messages
            .iter()
            .map(|p| p.message.clone())
            .collect();
        ui.script_time_frozen = self.timing.script_time_frozen;
        ui.script_camera_time_frozen = self.timing.script_camera_time_frozen;
        ui.time_frozen_for_simulation = self.timing.time_frozen_for_simulation;
        ui.script_fps_limit = self.timing.script_fps_limit;
        ui.view_guardband = self.camera.view_guardband;
        ui.camera_focus = self.camera.focus;
        ui.camera_bw_mode = self.camera.bw_mode;
        ui.camera_fade = if self.camera.fade.fade == 0 {
            None
        } else {
            Some((
                self.camera.fade.fade,
                self.camera.fade.intensity,
                self.camera.fade.diffuse,
            ))
        };
        ui.camera_shakers = self.camera.shakers.clone();
        ui.camera_motion_blur_count = self.camera.motion_blur_count;
        ui.camera_zoom = self.camera.zoom;
        ui.camera_zoom_reset = self.camera.zoom_reset;
        ui.camera_pitch = self.camera.pitch;
        ui.camera_rotate = self.camera.rotate;
        ui.camera_look_toward = self.look_toward.position;
        ui.camera_slave_enable = self.camera.slave_enable.clone();
        ui.camera_slave_disable = self.camera.slave_disable;
        ui.screen_shakes = self.camera.screen_shakes.clone();
        ui.script_skybox_enabled = self.effects.script_skybox_enabled;
        // Beacon residual from snapshot (no live GameLogic update_ui_state re-read).
        // Always assign so a hide-empty freeze clears leftover enemy dots.
        ui.new_beacons = self.messages.new_beacons.clone();
        if self.messages.beacons.is_empty() {
            ui.minimap_beacons.clear();
        } else {
            use crate::ui::{MinimapDot, color_for_player};
            // Beacon bounds residual excludes sold.
            let (min_x, max_x, min_z, max_z) = {
                let alive: Vec<_> = self
                    .objects
                    .iter()
                    .filter(|o| !o.destroyed && !o.construction.sold)
                    .collect();
                if alive.is_empty() {
                    (-100.0_f32, 100.0_f32, -100.0_f32, 100.0_f32)
                } else {
                    let mut min_x = f32::MAX;
                    let mut max_x = f32::MIN;
                    let mut min_z = f32::MAX;
                    let mut max_z = f32::MIN;
                    for o in &alive {
                        min_x = min_x.min(o.position.x);
                        max_x = max_x.max(o.position.x);
                        min_z = min_z.min(o.position.z);
                        max_z = max_z.max(o.position.z);
                    }
                    (min_x, max_x, min_z, max_z)
                }
            };
            let span_x = (max_x - min_x).max(1.0);
            let span_z = (max_z - min_z).max(1.0);
            ui.minimap_beacons = self
                .messages.beacons
                .iter()
                .map(|p| {
                    let nx = ((p.x - min_x) / span_x).clamp(0.0, 1.0);
                    let ny = ((p.z - min_z) / span_z).clamp(0.0, 1.0);
                    let owner = self
                        .objects
                        .iter()
                        .find(|o| o.is_beacon && (o.position - *p).length() <= 3.0)
                        .and_then(|o| o.owner_player_id)
                        .unwrap_or(self.local.player_id);
                    MinimapDot::normalized(nx, ny, color_for_player(owner.min(255) as u8), 4.0)
                })
                .collect();
        }
        // ControlBar/WND selection panel health must come from snapshot, not live re-read.
        ui.selection_panel =
            crate::ui::ControlBarSelectionPanelState::from_unit_infos(&ui.selected_unit_infos);

        // Victory residual from snapshot events (no live evaluate_victory re-read).
        if self.match_info.match_over {
            let winner = self.events.iter().find_map(|e| match e {
                PresentationEvent::Victory { winner_player } => *winner_player,
                _ => None,
            });
            ui.player_outcome = Some(match winner {
                Some(id) if id == self.local.player_id => PlayerOutcome::Won,
                Some(_) => PlayerOutcome::Lost,
                None => {
                    if self
                        .match_info.victory_label
                        .as_deref()
                        .is_some_and(|s| s.to_ascii_lowercase().contains("draw"))
                    {
                        PlayerOutcome::Draw
                    } else if self
                        .match_info.victory_label
                        .as_deref()
                        .is_some_and(|s| s.to_ascii_lowercase().contains("winner"))
                    {
                        // Fail-closed: label without winner id → treat as unknown draw residual.
                        PlayerOutcome::Draw
                    } else {
                        PlayerOutcome::Draw
                    }
                }
            });
        }

        // Structure production + under-construction residual for build-queue HUD strip.
        // Build-queue residual excludes sold producers/structures.
        let mut build_queue = Vec::new();
        for o in self.objects.iter().filter(|o| !o.destroyed && !o.construction.sold) {
            if o.construction.under_construction {
                build_queue.push(BuildQueueEntry {
                    template_name: o.template_name.clone(),
                    percent_complete: o.construction.construction_percent.clamp(0.0, 1.0),
                    time_remaining: (1.0 - o.construction.construction_percent.clamp(0.0, 1.0)) * 30.0,
                });
            }
            for item in &o.production.queue {
                build_queue.push(BuildQueueEntry {
                    template_name: item.template_name.clone(),
                    percent_complete: item.progress_ratio.clamp(0.0, 1.0),
                    time_remaining: (item.total_time * (1.0 - item.progress_ratio.clamp(0.0, 1.0)))
                        .max(0.0),
                });
            }
        }
        build_queue.truncate(16);
        ui.build_queue = build_queue;

        // Minimap dots from snapshot positions/teams (normalized into frame bounds).
        // Minimap unit-dot residual excludes sold (parity hud_minimap_units).
        let alive: Vec<&RenderableObject> = self
            .objects
            .iter()
            .filter(|o| !o.destroyed && !o.construction.sold && Self::minimap_fow_allows(o))
            .collect();
        let (world_min_x, world_max_x, world_min_z, world_max_z) = if alive.is_empty() {
            (-100.0, 100.0, -100.0, 100.0)
        } else {
            let mut min_x = f32::MAX;
            let mut max_x = f32::MIN;
            let mut min_z = f32::MAX;
            let mut max_z = f32::MIN;
            for o in &alive {
                min_x = min_x.min(o.position.x);
                max_x = max_x.max(o.position.x);
                min_z = min_z.min(o.position.z);
                max_z = max_z.max(o.position.z);
            }
            // Pad so single-unit maps still normalize.
            if (max_x - min_x).abs() < 1.0 {
                min_x -= 50.0;
                max_x += 50.0;
            }
            if (max_z - min_z).abs() < 1.0 {
                min_z -= 50.0;
                max_z += 50.0;
            }
            (min_x, max_x, min_z, max_z)
        };
        let span_x = (world_max_x - world_min_x).max(1.0);
        let span_z = (world_max_z - world_min_z).max(1.0);
        let mut dots = Vec::with_capacity(alive.len());
        for ro in alive {
            let nx = ((ro.position.x - world_min_x) / span_x).clamp(0.0, 1.0);
            let nz = ((ro.position.z - world_min_z) / span_z).clamp(0.0, 1.0);
            let color = match ro.team {
                Team::USA => color_for_player(1),
                Team::China => color_for_player(0),
                Team::GLA => color_for_player(4),
                Team::Neutral => color_for_player(7),
            };
            let size = if ro.is_structure { 4.0 } else { 2.0 };
            dots.push(MinimapDot::normalized(nx, nz, color, size));
        }
        ui.minimap_unit_dots = dots;
    }

    /// Resource triple for GameHud::update_resources (credits, power, max_power).
    /// Winner player id from frozen Victory event.
    pub fn victory_winner_id(&self) -> Option<u32> {
        self.events.iter().find_map(|ev| match ev {
            PresentationEvent::Victory { winner_player } => *winner_player,
            _ => None,
        })
    }

    /// Drive VictoryScreen visibility/type from snapshot residual (no live GameLogic).
    ///
    /// Fail-closed: does not rebuild full VictorySummary statistics tables.
    pub fn apply_to_victory_screen(&self, screen: &mut crate::ui::VictoryScreen) {
        if !self.match_info.match_over {
            return;
        }
        let winner = self.events.iter().find_map(|e| match e {
            PresentationEvent::Victory { winner_player } => *winner_player,
            _ => None,
        });
        match winner {
            Some(id) if id == self.local.player_id => screen.set_victory(id),
            Some(_) => screen.set_defeat(),
            None => {
                let label = self
                    .match_info.victory_label
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if label.contains("defeat") || label.contains("lost") {
                    screen.set_defeat();
                } else if label.contains("winner") && !label.contains("draw") {
                    // Label-only winner residual without player id → draw fail-closed.
                    screen.set_draw();
                } else {
                    screen.set_draw();
                }
            }
        }
    }

    /// C++ `W3DControlBar::drawPower`: bar ratio = produced-consumed over produced
    /// (credits, power, max_power for GameHud::update_resources).
    pub fn hud_resource_triple(&self) -> (i32, i32, i32) {
        let credits = self.local.supplies as i32;
        let produced = self.local.power_produced.max(0);
        let power = produced - self.local.power_consumed.max(0);
        (credits, power, produced.max(1))
    }

    /// C++ `W3DRadar::renderObjectList`: skip when `getShroudedStatus > PARTIAL_CLEAR`.
    #[inline]
    fn minimap_fow_allows(o: &RenderableObject) -> bool {
        (o.drawable_shroud.raw_status as u8) <= (PresentationObjectShroudStatus::PartialClear as u8)
    }

    /// Units list for GameHud minimap: (id, x, z, team_color_index).
    pub fn hud_minimap_units(&self) -> Vec<(ObjectId, f32, f32, u8)> {
        self.hud_minimap_rows().collect()
    }

    fn hud_minimap_rows(&self) -> impl Iterator<Item = (ObjectId, f32, f32, u8)> + '_ {
        // Minimap unit-dot residual excludes sold (alive dots only).
        // Also skip fogged/shrouded enemies (C++ W3DRadar.cpp:636-638).
        // C++ `W3DRadar::renderObjectList` normalizes world coords into the map
        // extent (W3DRadar.cpp:596-718) before drawing dots.
        let (world_min, world_max) = self.world_env.world_bounds_vec3();
        let span_x = (world_max.x - world_min.x).max(1.0);
        let span_z = (world_max.z - world_min.z).max(1.0);
        self.objects
            .iter()
            .filter(|o| !o.destroyed && !o.construction.sold && Self::minimap_fow_allows(o))
            .map(move |o| {
                let team_idx = match o.team {
                    Team::USA => 1u8,
                    Team::China => 0u8,
                    Team::GLA => 4u8,
                    Team::Neutral => 7u8,
                };
                let nx = ((o.position.x - world_min.x) / span_x).clamp(0.0, 1.0);
                let nz = ((o.position.z - world_min.z) / span_z).clamp(0.0, 1.0);
                (o.id, nx, nz, team_idx)
            })
    }

    /// Apply presentation resources, minimap units, and selection health to GameHUD.
    ///
    /// Selection identity (IDs + health/name) is snapshot-owned so the production HUD
    /// does not re-read live GameLogic after a skirmish start / dual-tick.
    /// Also fills the ControlBar selection panel health strip via GameHUD.
    /// Feed InGameUI PublicTimer residual into ConstructionPanel superweapon timers.
    pub fn apply_superweapon_timers_to_panel(
        &self,
        panel: &mut crate::ui::construction_panel::ConstructionPanel,
    ) {
        use crate::ui::construction_panel::SuperweaponTimer;
        for t in &self.indicators.superweapon_timers {
            if !t.unlocked {
                continue;
            }
            let mut timer = SuperweaponTimer::new(
                t.name.clone(),
                t.template_name.clone(),
                t.icon.clone(),
                t.recharge_time,
            );
            timer.remaining = t.remaining;
            timer.unlocked = t.unlocked;
            panel.add_superweapon_timer(timer);
        }
        self.apply_can_make_cameos_to_panel(panel);
    }

    pub fn apply_to_game_hud(&self, hud: &mut crate::ui::GameHUD) {
        self.apply_to_game_hud_with_selection(hud, self.selected_unit_display_infos());
    }

    pub(crate) fn apply_to_game_hud_with_selection(
        &self,
        hud: &mut crate::ui::GameHUD,
        infos: Vec<crate::ui::UnitDisplayInfo>,
    ) {
        // InGameUI PublicTimer residual freeze onto HUD strip.
        let sw: Vec<crate::ui::hud_state::UiSuperweaponTimer> = self
            .indicators.superweapon_timers
            .iter()
            .map(|t| crate::ui::hud_state::UiSuperweaponTimer {
                name: t.name.clone(),
                template_name: t.template_name.clone(),
                icon: t.icon.clone(),
                recharge_time: t.recharge_time,
                remaining: t.remaining,
                ready: t.ready,
                unlocked: t.unlocked,
            })
            .collect();
        hud.apply_presentation_superweapon_timers(&sw);

        // ControlBar construction button enable residual from CanMake freeze.
        hud.apply_can_make_cameos(
            &self
                .commands.can_make_cameos
                .iter()
                .map(|c| {
                    (
                        c.template_name.as_str(),
                        c.available,
                        c.can_make,
                        c.help_status.as_deref(),
                    )
                })
                .collect::<Vec<_>>(),
        );
        // Production queue residual for primary selected producer.
        // HUD queue residual fail-closed on sold/unusable primary
        // (parity with control_bar_selection_panel Wave 1108).
        {
            let mut queue_items: Vec<(String, f32, i32, f32, bool)> = Vec::new();
            let usable = |o: &&RenderableObject| {
                o.selected && !o.destroyed && !o.construction.sold && !o.selection.unselectable && !o.masked
            };
            if let Some(id) = self
                .selected
                .first()
                .copied()
                .or_else(|| self.objects.iter().find(usable).map(|o| o.id))
            {
                if let Some(ro) = self
                    .objects.matching(id, |o| !o.destroyed && !o.construction.sold && !o.selection.unselectable && !o.masked)
                {
                    if self.is_owned_by_local(ro) {
                        for p in &ro.production.queue {
                            queue_items.push((
                                p.template_name.clone(),
                                p.progress_ratio,
                                p.cost_supplies as i32,
                                p.total_time.max(0.01),
                                p.is_upgrade,
                            ));
                        }
                    }
                }
            }
            hud.sync_production_queue_from_presentation(&queue_items);
        }
        let (credits, power, max_power) = self.hud_resource_triple();
        hud.update_resources(credits, power, max_power);
        hud.update_minimap(self.hud_minimap_rows());
        // Prefer explicit player selection list; if empty but infos came from
        // object.selected flags, mirror those IDs onto the HUD strip.
        let mut ids = self.selected.clone();
        if ids.is_empty() {
            ids = infos.iter().map(|i| i.object_id).collect();
        }
        hud.sync_selection_from_presentation(ids, infos);
        // ControlBar unit command: keep holes, portraits, clocks.
        let cmds = self.unit_command_buttons();
        hud.apply_presentation_unit_commands_with(self.hud.command_definitions.as_ref(), &cmds);
        self.apply_events_to_game_hud(hud);
    }

    /// Route frozen gameplay events into HUD radar (and no-op audio-only kinds).
    ///
    /// C++ completion/EVA/victory/ownership feedback is voice, radar blip, or
    /// WinLose WND — not `InGameUI::message` overlay text (InGameUI.cpp:1993
    /// callers; Player.cpp:1639 onStructureConstructionComplete; Eva.cpp
    /// setShouldPlay). `apply_to_game_hud` is invoked every render on the
    /// last freeze, so each LogicFrame is applied once per HUD.
    pub fn apply_events_to_game_hud(&self, hud: &mut crate::ui::GameHUD) {
        if !hud.begin_presentation_event_apply(self.frame.0) {
            return;
        }
        for ev in &self.events {
            match ev {
                PresentationEvent::RadarMessage {
                    text,
                    args,
                    position,
                    kind,
                    ..
                } => {
                    use crate::ui::RadarPingKind;
                    let ping_kind = match kind {
                        1 => RadarPingKind::Attack,
                        2 => RadarPingKind::Ally,
                        _ => RadarPingKind::Generic,
                    };
                    let pos = if position.length_squared() > 0.0001 {
                        Some(*position)
                    } else {
                        None
                    };
                    hud.add_radar_label(text, args, pos, ping_kind);
                }
                // C++: VoiceCreated / getVoiceTaskComplete / Eva SideSounds only.
                PresentationEvent::ConstructionComplete { .. }
                | PresentationEvent::UpgradeComplete { .. }
                | PresentationEvent::ProductionComplete { .. }
                | PresentationEvent::OwnerChanged { .. }
                | PresentationEvent::EvaAlert { .. }
                | PresentationEvent::Victory { .. }
                | PresentationEvent::AttackTargeted { .. }
                | PresentationEvent::MoveOrdered { .. }
                | PresentationEvent::HealApplied { .. }
                | PresentationEvent::DamageApplied { .. }
                | PresentationEvent::ObjectDestroyed { .. }
                | PresentationEvent::EconomyChanged { .. }
                | PresentationEvent::ParticleSystemSpawned { .. }
                | PresentationEvent::WeaponFireLoopStarted { .. }
                | PresentationEvent::WeaponFireLoopStopped { .. }
                | PresentationEvent::WeaponDischarged { .. } => {}
            }
        }
    }

    /// Collect presentation→audio requests (no GameLogic borrow).
    /// FireSound loop residual uses host sound name + looping flag + snapshot pose.
    /// WeaponFireLoopStop is stop-only (no FireSound replay).
    /// W3DRadar::drawEvents plays RadarEvent on the first visible draw only.
    /// OwnerChanged → BuildingCaptured/UnitHijacked audio residual.
    /// EvaAlert is HUD/chat only — Eva.ini SideSounds play via Eva::update.
    /// ParticleSystemSpawned → Explosion/FireBurn/… audio at snapshot pose.
    /// Fail-closed: not Miles/device spatial parity — names resolve via SoundEffectsTable.
    pub fn collect_audio_events(&self) -> Vec<crate::game_logic::AudioEventRequest> {
        use crate::game_logic::AudioEventRequest;
        let mut out = Vec::new();
        // Snapshot pose lookup for 3D placement (no live GameLogic dual-read).
        let pose = |id: &ObjectId| self.objects.last_by_id(*id).map(|o| o.position);
        for ev in &self.events {
            // FiringTracker loop uses concrete FireSound name when non-empty.
            if let PresentationEvent::WeaponFireLoopStarted { unit, sound } = ev {
                let name = if sound.is_empty() {
                    "WeaponFireLoop"
                } else {
                    sound.as_str()
                };
                let mut req = AudioEventRequest::new(name).with_object(*unit).looping();
                if let Some(pos) = pose(unit) {
                    req = req.with_position(pos);
                }
                out.push(req);
                continue;
            }
            if let PresentationEvent::WeaponFireLoopStopped { unit, sound } = ev {
                // Explicit stop (must not re-trigger FireSound play).
                // C++ FiringTracker removeAudioEvent uses the FireSound name.
                let name = if sound.is_empty() {
                    "WeaponFireLoopStop"
                } else {
                    sound.as_str()
                };
                // This unit may have been inaudible at loop start. A missing
                // receipt must never cancel a same-name loop on another unit.
                let mut req = AudioEventRequest::new(name)
                    .with_object(*unit)
                    .stopping_object_loop();
                if let Some(pos) = pose(unit) {
                    req = req.with_position(pos);
                }
                req = req.with_priority(200);
                out.push(req);
                continue;
            }
            let mapped: Option<(&str, Option<crate::game_logic::ObjectId>)> = match ev {
                // C++ ActiveBody::doDamageFX + death FXList Sound nuggets — never UnitDie/WeaponHit.
                PresentationEvent::ObjectDestroyed { .. } => None,
                // C++ DozerAIUpdate getVoiceTaskComplete / ProductionUpdate
                // getVoiceCreated / getResearchCompleteSound + Eva UpgradeComplete.
                // Never invented BuildingComplete / UnitReady / UpgradeComplete SFX.
                PresentationEvent::ConstructionComplete { .. }
                | PresentationEvent::UpgradeComplete { .. }
                | PresentationEvent::ProductionComplete { .. } => None,
                // C++ plays no SFX on an attack order (voice response only via
                // pickAndPlayUnitVoiceResponse) and none per heal/damage HP
                // write. Per-shot audio is the weapon's authored FireSound via
                // FiringTracker::shotFired (FiringTracker.cpp:144-155); the
                // only retail heal sound is CrateHeal via HealCrateCollide
                // (HealCrateCollide.cpp:36-38, MiscAudio::m_crateHeal,
                // SoundEffects.ini Limit=3). No "WeaponFire"/"UnitHeal"
                // AudioEvent exists in retail data — mapping them here only
                // dead-ended per frame as THE_AUDIO ERR(no-info) spam.
                PresentationEvent::AttackTargeted { .. } => None,
                PresentationEvent::DamageApplied { .. } => None,
                PresentationEvent::HealApplied { .. } => None,
                // C++ Money::withdraw/deposit play MiscAudio; EconomyChanged is HUD only.
                PresentationEvent::EconomyChanged { .. } => None,
                PresentationEvent::Victory { .. } => Some(("Victory", None)),

                // C++ pickAndPlayUnitVoiceResponse plays ThingTemplate VoiceMove only.
                PresentationEvent::MoveOrdered { unit: _, .. } => None,
                PresentationEvent::WeaponFireLoopStarted { .. }
                | PresentationEvent::WeaponFireLoopStopped { .. }
                | PresentationEvent::WeaponDischarged { .. } => None,
                PresentationEvent::ParticleSystemSpawned { .. } => None, // handled below
                PresentationEvent::OwnerChanged { .. } => None,          // handled below
                PresentationEvent::RadarMessage { .. } => None, // HUD text and position only
                // EvaAlert { name } stays for HUD/chat. Eva::update
                // SideSounds is the sole EVA playback path — not generic EVA_*.
                PresentationEvent::EvaAlert { name } => {
                    let _ = name;
                    None
                }
            };
            let Some((kind, obj)) = mapped else {
                continue;
            };
            let mut req = AudioEventRequest::new(kind);
            if let Some(id) = obj {
                req = req.with_object(id);
                if let Some(pos) = pose(&id) {
                    req = req.with_position(pos);
                }
            }
            out.push(req);
        }

        // C++ Money.cpp withdraw/deposit — MiscAudio tokens, not invented MoneyTick.
        for ev in &self.audio.money_audio_receipts {
            let name = &self.audio.money_audio_event_names[match ev.kind {
                crate::game_logic::host_economy_log::HostMoneyAudio::Withdraw => 0,
                crate::game_logic::host_economy_log::HostMoneyAudio::Deposit => 1,
            }];
            // Money.cpp32/56 sets the owning player on the event before
            // AudioManager applies its authored locality policy.
            out.push(AudioEventRequest::new(name.as_str()).with_player_index(ev.player_id as i32));
        }

        // C++ Object::setDisabledUntil / clearDisabled MiscAudio.
        for ev in &self.audio.disable_audio_receipts {
            let name = &ev.event_name;
            let pos = glam::Vec3::new(ev.position[0], ev.position[1], ev.position[2]);
            out.push(
                AudioEventRequest::new(name.as_str())
                    .with_object(ev.object)
                    .with_position(pos)
                    .with_priority(160),
            );
        }

        // capture/hijack ownership transfer audio residual.
        for ev in &self.events {
            let PresentationEvent::OwnerChanged { id, .. } = ev else {
                continue;
            };
            let is_structure = self
                .objects.by_id(*id)
                .map(|o| o.is_structure)
                .unwrap_or(false);
            let name = if is_structure {
                "BuildingCaptured"
            } else {
                "UnitHijacked"
            };
            let mut req = AudioEventRequest::new(name)
                .with_object(*id)
                .with_priority(170);
            if let Some(pos) = pose(id) {
                req = req.with_position(pos);
            }
            out.push(req);
        }

        // EvaAlert { name } is HUD/chat only. C++ Eva::update plays
        // Eva.ini SideSounds (EvaUSA_BuildingLost / EvaChina_LowPower / …).
        // Do not push generic EVA_* onto the SFX drain.

        // Combat particle spawn → presentation audio residual (snapshot pose).
        // Fail-closed: not full FXList/FXParticleSystemNames Miles matrix — kind→name map only.
        // Skip muzzle (WeaponFire already) and impact (DamageFX via ActiveBody::doDamageFX).

        for ev in &self.events {
            let PresentationEvent::ParticleSystemSpawned {
                kind,
                position,
                template_name,
                ..
            } = ev
            else {
                continue;
            };
            use crate::game_logic::combat_particles::CombatParticleKind;
            let event_names: Vec<String> = match kind {
                CombatParticleKind::DeathExplosion => {
                    // Prefer Sound nugget names inside an authored FXList
                    // (C++ SoundFXNugget m_soundName). Never play the FXList
                    // template name as an audio event.
                    let t = template_name.as_str();
                    if t.is_empty() {
                        vec!["Explosion".to_string()]
                    } else if t.starts_with("FX_") || t.starts_with("WeaponFX_") {
                        let sounds = self.audio.fx_sound_names.get(t).cloned().unwrap_or_default();
                        if sounds.is_empty() {
                            vec!["Explosion".to_string()]
                        } else {
                            sounds
                        }
                    } else {
                        vec!["Explosion".to_string()]
                    }
                }
                CombatParticleKind::DeathBurn => vec!["FireBurn".to_string()],
                CombatParticleKind::DeathPoison => vec!["PoisonDeath".to_string()],
                CombatParticleKind::DeathLaser => vec!["LaserDeath".to_string()],
                // FXList.cpp separates particle emitters from SoundFXNugget.
                // Starting a smoke emitter is silent even if the effect has audio.
                CombatParticleKind::DeathSmoke
                | CombatParticleKind::WeaponMuzzleFlash
                | CombatParticleKind::WeaponImpact
                | CombatParticleKind::ProjectileExhaust
                | CombatParticleKind::ParticleSysBone
                | CombatParticleKind::BodyFire
                | CombatParticleKind::BodySmoke
                | CombatParticleKind::DisableFx => continue,
            };
            for event_name in event_names {
                let event_name = event_name.as_str();
                let mut req = AudioEventRequest::new(event_name).with_priority(160);
                if position.length_squared() > 0.01 {
                    req = req.with_position(*position);
                }
                out.push(req);
            }
        }

        out
    }

    /// Pre-resolve every `GameLogic`-owned fact needed to admit this frame's
    /// audio events (policy, local-player cell shroud, and live object binding)
    /// without mutating either `GameLogic` or `AudioManagerSubsystem`.
    pub fn resolve_audio_events_from_logic(
        &self,
        receiving_world: &GameLogic,
        observer_look_at: Option<i32>,
    ) -> PreResolvedPresentationAudio {
        let requests = self.collect_audio_events();
        let locality = self.receiving_audio_locality(receiving_world, observer_look_at, &requests);
        let policy = receiving_world.queued_audio_events.policy().clone();
        let local_player = locality.local_player_index;
        let events = requests
            .into_iter()
            .map(|mut event| {
                event.script_audio_policy = Some(policy.clone());
                let position_shroud_clear = event.position.map(|position| {
                    receiving_world.receiving_audio_cell_shroud_clear(local_player, position)
                });
                let bound_object =
                    receiving_world.pre_resolve_receiving_audio_binding(event.object_id, event.stop);
                PreResolvedAudioEvent {
                    event,
                    position_shroud_clear,
                    bound_object,
                }
            })
            .collect();
        PreResolvedPresentationAudio { locality, events }
    }

    /// Admit and queue a pre-resolved per-tick audio packet in exact simulation
    /// order without borrowing `GameLogic`.
    pub fn dispatch_pre_resolved_audio_events(
        audio: &mut crate::subsystem_manager::AudioManagerSubsystem,
        packet: PreResolvedPresentationAudio,
    ) -> usize {
        let n = packet.events.len();
        for pre in packet.events {
            let shroud_clear = pre.position_shroud_clear;
            let bound = pre.bound_object;
            let Some(mut event) =
                crate::game_logic::audio_dispatch_impl::admit_audio_request_with_info_lookup(
                    pre.event,
                    Some(&packet.locality),
                    &mut |_player, _position| shroud_clear.unwrap_or(false),
                    |name| audio.receiving_audio_event_info(name),
                )
            else {
                continue;
            };
            if let Some(binding) = bound {
                event.bind_receiving_object(|_| Some(binding));
            }
            if let Some(obj_id) = event.object_id {
                if let Some(pos) = event.position {
                    log::trace!(
                        "🔊 Presentation audio: {} at {:?} from object {}",
                        event.event_type,
                        pos,
                        obj_id
                    );
                } else {
                    log::trace!(
                        "🔊 Presentation audio: {} from object {}",
                        event.event_type,
                        obj_id
                    );
                }
            } else if let Some(pos) = event.position {
                log::trace!("🔊 Presentation audio: {} at {:?}", event.event_type, pos);
            } else {
                log::trace!("🔊 Presentation audio: {}", event.event_type);
            }
            audio.queue_admitted_event(event);
        }
        n
    }

    /// Dispatch presentation audio directly to the audio subsystem.
    /// Fail-closed boundary: does **not** mutate GameLogic mid-frame.
    pub fn dispatch_audio_events_direct(
        &self,
        audio: &mut crate::subsystem_manager::AudioManagerSubsystem,
        receiving_world: &GameLogic,
        observer_look_at: Option<i32>,
    ) -> usize {
        let packet = self.resolve_audio_events_from_logic(receiving_world, observer_look_at);
        Self::dispatch_pre_resolved_audio_events(audio, packet)
    }

    fn receiving_audio_locality(
        &self,
        logic: &GameLogic,
        observer_look_at: Option<i32>,
        requests: &[crate::game_logic::AudioEventRequest],
    ) -> crate::game_logic::audio_dispatch_impl::LiveAudioLocality {
        use crate::game_logic::audio_dispatch_impl::{LiveAudioLocality, LiveAudioPlayer};
        use game_engine::common::audio::AudioLocalityRelationship;
        // The displayed player can differ from the host player during a
        // replay. Use the same directed diplomacy as simulation audio.
        use game_engine::common::game_common::Relationship;
        let active = self.player_info(self.local.player_id).is_none_or(|p| p.is_alive);
        let mut snap = LiveAudioLocality {
            local_player_index: self.local.player_id as i32,
            local_player_active: active,
            observer_look_at,
            ..Default::default()
        };
        if requests.is_empty() {
            return snap;
        }
        let listener = observer_look_at
            .filter(|_| !active)
            .and_then(|id| u32::try_from(id).ok())
            .unwrap_or(self.local.player_id);
        for p in &self.players {
            let relationship_to_local = if p.id == listener {
                AudioLocalityRelationship::Allies
            } else {
                match logic.player_relationship(p.id, listener) {
                    Relationship::Allies => AudioLocalityRelationship::Allies,
                    Relationship::Enemies => AudioLocalityRelationship::Enemies,
                    _ => AudioLocalityRelationship::Neutral,
                }
            };
            snap.players.insert(
                p.id as i32,
                LiveAudioPlayer {
                    exists: true,
                    active: p.is_alive,
                    has_default_team: true,
                    relationship_to_local,
                },
            );
        }
        // Keep the snapshot owner even when the source retired this tick.
        for id in requests.iter().filter(|r| r.player_index.is_none()).filter_map(|r| r.object_id) {
            if let Some(owner) = self.objects.last_by_id(id).and_then(|o| o.owner_player_id) {
                snap.object_owners.insert(id.0, owner as i32);
            }
        }
        snap
    }

    /// Legacy dual-write (tests may still call). Prefer `dispatch_audio_events_direct`.
    pub fn apply_events_to_audio(&self, logic: &mut GameLogic) -> usize {
        let events = self.collect_audio_events();
        let locality = self.receiving_audio_locality(logic, None, &events);
        let n = events.len();
        for req in events {
            let Some(req) = crate::game_logic::audio_dispatch_impl::admit_audio_request(
                req,
                Some(&locality),
                &mut |player, position| logic.receiving_audio_cell_shroud_clear(player, position),
            ) else {
                continue;
            };
            logic.queue_audio_event(req.into_request());
        }
        n
    }

    /// Snapshot-owned ControlBar / WND selection panel (health + name).
    pub fn control_bar_selection_panel(&self) -> crate::ui::ControlBarSelectionPanelState {
        let infos = self.selected_unit_display_infos();
        let mut panel = self.control_bar_selection_primary(&infos);
        panel.unit_infos = infos;
        panel
    }

    fn control_bar_selection_primary(
        &self,
        infos: &[crate::ui::UnitDisplayInfo],
    ) -> crate::ui::ControlBarSelectionPanelState {
        let mut panel = crate::ui::ControlBarSelectionPanelState::from_primary(infos);
        // Prefer full queue from the primary selected renderable when present.
        // Fail-closed on sold/unusable primary (belt-and-suspenders after
        // selected_unit_display_infos Wave 1106).
        if let Some(id) = panel.primary_object_id {
            if let Some(ro) = self
                .objects.matching(id, |o| !o.destroyed && !o.construction.sold && !o.selection.unselectable && !o.masked)
            {
                panel.production_queue = ro
                    .production.queue
                    .iter()
                    .map(|p| (p.template_name.clone(), p.progress_ratio, p.is_upgrade))
                    .collect();
                if panel.production_progress.is_none() {
                    panel.production_progress = panel.production_queue.first().map(|(_, p, _)| *p);
                    panel.production_template =
                        panel.production_queue.first().map(|(t, _, _)| t.clone());
                }
                panel.production_paused = ro.production.paused;
                panel.ocl_timer_seconds = ro.indicators.ocl_timer_seconds;
                panel.sold = ro.construction.sold;
                panel.production_is_upgrade = panel
                    .production_queue
                    .first()
                    .map(|(_, _, u)| *u)
                    .unwrap_or(false);
                if panel.veterancy_overlay.is_none() {
                    panel.veterancy_overlay = ro.experience.veterancy.chevron_overlay().map(str::to_string);
                }
                panel.max_garrison = ro.occupants.max_garrison;
                panel.garrisoned_count = ro.occupants.garrisoned_units.len();
                panel.under_construction = ro.construction.under_construction;
                panel.construction_percent = ro.construction.construction_percent;
                panel.applied_upgrades = ro.applied_upgrades.to_vec();
                panel.upgrade_cameo_names.clone_from(ro.upgrade_cameo_names.as_ref());
                panel.rally_point = ro.production.rally_point.map(|p| [p.x, p.y, p.z]);
                panel.special_power_ready = ro.special_power.ready;
                panel.special_power_cooldown_remaining = ro.special_power.cooldown_remaining;
                panel.special_power_cooldown = ro.special_power.cooldown;
            }
        }
        panel
    }

    /// Feed ConstructionPanel CanMake residual from presentation.
    pub fn apply_can_make_cameos_to_panel(
        &self,
        panel: &mut crate::ui::construction_panel::ConstructionPanel,
    ) {
        panel.apply_can_make_cameos(
            &self
                .commands.can_make_cameos
                .iter()
                .map(|c| crate::ui::hud_state::CanMakeCameoUi {
                    template_name: c.template_name.clone(),
                    can_make: c.can_make,
                    available: c.available,
                    help_status: c.help_status.clone(),
                })
                .collect::<Vec<_>>(),
        );
    }

    pub fn apply_can_make_cameos_to_ui_state(&self, ui: &mut crate::ui::hud_state::GameUIState) {
        ui.can_make_cameos = self
            .commands.can_make_cameos
            .iter()
            .map(|c| crate::ui::hud_state::CanMakeCameoUi {
                template_name: c.template_name.clone(),
                can_make: c.can_make,
                available: c.available,
                help_status: c.help_status.clone(),
            })
            .collect();
        ui.can_make_producer_id = self.commands.can_make_producer_id;
    }

    #[cfg(feature = "game_client")]
    fn control_bar_object_availability(
        &self,
        object: Option<&RenderableObject>,
    ) -> game_client::gui::control_bar::PresentationAvailabilityResidual {
        let applied = object
            .map(|object| object.applied_upgrades.as_ref())
            .unwrap_or_default();
        let mut completed_upgrades = applied.to_vec();
        for name in &self.local.unlocked_sciences {
            if !completed_upgrades
                .iter()
                .any(|owned| owned.eq_ignore_ascii_case(name))
            {
                completed_upgrades.push(name.clone());
            }
        }
        let mut residual = game_client::gui::control_bar::PresentationAvailabilityResidual {
            completed_upgrades,
            object_applied_upgrades: applied.to_vec(),
            player_completed_upgrades: self.local.completed_upgrades.clone(),
            object_unaffected_upgrades:
                crate::game_logic::host_slave_drones::slave_drone_unaffected_upgrade_names(
                    applied.iter().map(String::as_str),
                )
                .into_iter()
                .map(str::to_string)
                .collect(),
            ..Default::default()
        };
        if let Some(ro) = object {
            residual.moving = ro.motion.moving;
            residual.has_production = !ro.production.queue.is_empty();
            residual.occupant_count = ro.occupants.occupant_count as usize;
            residual.rappeller_count = self.host_rappeller_count(ro);
            residual.hacking_packing_or_unpacking = ro.hacking_packing_or_unpacking;
            residual.overcharge_active = ro.power.overcharge_enabled;
            residual.special_power_in_use = ro.orders.using_ability;
            residual.weapon_reload_time = ro.weapon.reload_time;
            residual.weapon_fire_status = ro.weapon.fire_status;
            residual.has_primary_weapon = ro.weapon.present;
            residual.has_secondary_weapon = ro.weapon_set.has_secondary_weapon;
            residual.has_tertiary_weapon =
                ro.weapon.projectile_clip_statuses[2].is_some() || ro.weapon.active_weapon_slot == 2;
            residual.active_weapon_slot = ro.weapon.active_weapon_slot;
            residual.battle_plan_bombardment = ro.bonuses.battle_plan_bombardment;
            residual.battle_plan_hold_the_line = ro.bonuses.battle_plan_hold_the_line;
            residual.battle_plan_search_and_destroy =
                ro.bonuses.battle_plan_search_and_destroy;
            residual.script_disabled = ro.disables.script_disabled;
            residual.script_unpowered = ro.disables.script_underpowered;
            residual.unmanned = ro.disables.unmanned;
            residual.is_dozer_task_pending = ro.construction.is_dozer_task_pending && !self.commands.builders_queue;
            residual.script_unsellable = ro.construction.script_unsellable;
            residual.disabled_subdued = ro.disables.subdued;
            residual.single_use_used = ro.commands.single_use_command_used;
        }
        self.stamp_host_restrict_a_availability(&mut residual, object);
        residual
    }

    #[cfg(feature = "game_client")]
    pub fn apply_to_control_bar(
        &self,
        control_bar: &mut game_client::gui::control_bar::ControlBar,
        manager: &mut game_client::gui::window_manager::WindowManager,
        effects: &mut game_client::gui::game_window::WindowEventEffects<'_>,
    ) {
        self.apply_to_control_bar_with_selection(
            control_bar,
            manager,
            effects,
            &self.selected_unit_display_infos(),
            |bar, manager, effects| {
                let _ = bar.update_owned(std::time::Duration::from_millis(33), manager, effects);
            },
        );
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn apply_to_control_bar_with_selection<R>(
        &self,
        control_bar: &mut game_client::gui::control_bar::ControlBar,
        manager: &mut game_client::gui::window_manager::WindowManager,
        effects: &mut game_client::gui::game_window::WindowEventEffects<'_>,
        infos: &[crate::ui::UnitDisplayInfo],
        update: impl FnOnce(
            &mut game_client::gui::control_bar::ControlBar,
            &mut game_client::gui::window_manager::WindowManager,
            &mut game_client::gui::game_window::WindowEventEffects<'_>,
        ) -> R,
    ) -> R {
        // The frame's receiving world owns the catalog this bar resolves.
        if self.hud.command_definitions.is_some() {
            control_bar.bind_logic_owner(
                self.hud.command_definitions.clone(),
                self.hud.control_bar_bridge.0.clone(),
            );
        }
        let panel = self.control_bar_selection_primary(infos);
        let ids: Vec<u32> = if !self.selected.is_empty() {
            self.selected.iter().map(|id| id.0).collect()
        } else {
            infos.iter().map(|u| u.object_id.0).collect()
        };
        control_bar.apply_presentation_money(self.local.supplies as i32);
        control_bar.apply_presentation_beacon_limit(self.local.beacon_button_enabled);
        control_bar.apply_presentation_command_overrides(&self.hud.control_bar_overrides);
        control_bar.apply_presentation_cameo_flashes(&self.indicators.cameo_flash);
        control_bar.apply_receiving_shortcuts(self.commands.receiving_shortcuts.clone(), manager, effects);
        control_bar.apply_presentation_power(self.local.power_produced, self.local.power_consumed);
        control_bar.apply_production_quotes(
            self.commands.can_make_cameos.iter().map(|c| (c.template_name.as_str(), c.can_make, c.build_cost)),
        );
        control_bar.apply_presentation_buildable_hidden(
            self.commands.can_make_cameos
                .iter()
                .filter(|cameo| cameo.buildable_hidden)
                .map(|cameo| cameo.template_name.clone())
                .collect(),
        );

        let primary = self.objects.iter().find(|o| {
            Some(o.id) == panel.primary_object_id
                && !o.destroyed
                && !o.construction.sold
                && !o.selection.unselectable
                && !o.masked
        });
        let controllable = primary.is_some_and(|o| self.is_owned_by_local(o));
        control_bar.sync_selection_controllable_from_presentation(controllable);
        control_bar.apply_presentation_production_images(&self.commands.selected_production_images);
        let selected_player = primary.map(|object| {
            let id = object.owner_player_id.or_else(|| {
                self.is_owned_by_local(object)
                    .then_some(self.local.player_id)
            });
            id.and_then(|id| self.commands.selected_players.get(&id))
                .cloned()
                .unwrap_or_default()
        });
        let beacon = primary
            .zip(selected_player.as_ref())
            .is_some_and(|(object, player)| {
                !player.beacon_template.is_empty() && object.template_name == player.beacon_template
            });
        control_bar.apply_presentation_selected_player(selected_player);
        let empty_queue: Vec<(String, f32, bool)> = Vec::new();
        control_bar.sync_selection_display_from_presentation(
            panel.visible.then_some(panel.primary_name.as_str()),
            panel.health_current,
            panel.health_maximum,
            panel.selected_count,
            panel.veterancy_overlay.as_deref(),
            if controllable {
                panel.production_progress
            } else {
                None
            },
            if controllable {
                panel.production_template.as_deref()
            } else {
                None
            },
            if controllable {
                &panel.production_queue
            } else {
                &empty_queue
            },
            controllable && panel.production_paused,
        );
        let garrisonable = primary.is_some_and(|o| o.capture.capture_garrisonable && o.occupants.max_garrison > 0);
        let neutral_garrison =
            primary.is_some_and(|o| o.team == crate::game_logic::Team::Neutral && garrisonable);
        let ocl_timer_kind = primary.map(|object| {
            game_client::gui::control_bar::control_bar_ocl_timer::ocl_timer_button_kind(
                Self::object_has_kind(object, crate::game_logic::KindOf::TechBuilding),
                Self::object_has_kind(object, crate::game_logic::KindOf::AutoRallypoint),
            )
        });
        control_bar.apply_presentation_selected_context(
            game_client::gui::control_bar::SelectedContextFacts {
                controllable,
                beacon,
                neutral_garrison,
                garrisonable,
                ocl_timer_kind,
                disabled: primary.is_some_and(|object| object.disables.disabled),
                disabled_only_underpowered: primary
                    .is_some_and(|object| self.commands.disabled_only_underpowered.contains(&object.id.0)),
            },
        );
        let beacon_caption = primary
            .filter(|_| beacon)
            .and_then(|object| object.beacon_caption.clone())
            .unwrap_or_default();
        control_bar.apply_presentation_beacon_caption(beacon_caption);
        let garrison_max = if controllable || neutral_garrison {
            panel.max_garrison
        } else {
            0
        };
        let occupants = primary
            .filter(|_| garrison_max > 0)
            .map(|ro| self.presentation_inventory_occupants(ro))
            .unwrap_or_default();
        control_bar.sync_presentation_occupants(occupants);
        control_bar.sync_structure_context_from_presentation(
            garrison_max,
            if garrison_max > 0 {
                panel.garrisoned_count
            } else {
                0
            },
            controllable && panel.under_construction,
            if controllable {
                panel.construction_percent
            } else {
                0.0
            },
        );
        // OCL timer residual into ControlBar OclTimer dual path.
        control_bar.sync_ocl_timer_from_presentation(
            if controllable {
                panel.ocl_timer_seconds
            } else {
                0
            },
            manager,
        );
        let mut completed_upgrades = panel.applied_upgrades.clone();
        for name in &self.local.unlocked_sciences {
            if !completed_upgrades
                .iter()
                .any(|owned| owned.eq_ignore_ascii_case(name))
            {
                completed_upgrades.push(name.clone());
            }
        }
        control_bar.apply_presentation_availability(
            self.control_bar_object_availability(primary.filter(|_| controllable)),
        );
        let selected_object_facts = ids
            .iter()
            .filter_map(|id| {
                let object = self.objects.by_id(ObjectId(*id))?;
                Some(game_client::gui::control_bar::SelectedObjectCommandFacts {
                    object_id: *id,
                    context: game_client::gui::control_bar::SelectedContextFacts {
                        controllable: self.is_owned_by_local(object),
                        disabled: object.disables.disabled,
                        disabled_only_underpowered: self.commands.disabled_only_underpowered.contains(id),
                        ..Default::default()
                    },
                    availability: self.control_bar_object_availability(Some(object)),
                    special_power_module_states: object.special_power.module_states.to_vec(),
                    special_power_ready: object.special_power.ready,
                    ignored_in_gui: Self::object_has_kind(
                        object,
                        crate::game_logic::KindOf::IgnoredInGui,
                    ),
                })
            })
            .collect();
        control_bar.apply_presentation_selected_objects(selected_object_facts);

        // Multi-select count residual excludes sold/unusable.
        // Disabled completed structures still own their command set
        // (C++ ControlBarCommand.cpp:1048-1078).
        let usable_selected = |o: &&RenderableObject| {
            o.selected && !o.destroyed && !o.construction.sold && !o.selection.unselectable && !o.masked
        };
        let selected_count = if !self.selected.is_empty() {
            self.selected
                .iter()
                .filter(|id| {
                    self.objects.matching(**id, |o| usable_selected(&o)).is_some()
                })
                .count()
        } else {
            self.objects.iter().filter(usable_selected).count()
        };
        control_bar.apply_receiving_purchase_sciences(self.commands.purchase_science.clone());
        control_bar.apply_presentation_science_hide_names(&self.local.unlocked_sciences);
        control_bar.apply_presentation_science_ids(Some(
            self.local.receiving_science_player
                .as_deref()
                .map(|player| player.science_ids())
                .unwrap_or_default(),
        ));
        if !controllable && !beacon {
            control_bar.sync_command_set_from_presentation(None);
        } else if selected_count > 1 {
            let names = self.selected_command_set_names();
            control_bar.sync_multi_select_command_sets_from_presentation(&names);
        } else {
            control_bar.sync_command_set_from_presentation(
                self.selected_command_set_name()
                    .or_else(|| self.command_set_name_including_disabled()),
            );
        }
        control_bar.admit_presentation_selection(self.local.player_id, ids);
        let update_result = update(control_bar, manager, effects);
        // Re-project the frozen selection identity after context evaluation:
        // C++ updateContextCommand's queue branch swaps the portrait for the
        // build-queue strip (ControlBarCommand.cpp), but this frame's apply is
        // the authority — the portrait/queue channels must carry snapshot
        // values, not context-churn defaults.
        control_bar.sync_selection_display_from_presentation(
            panel.visible.then_some(panel.primary_name.as_str()),
            panel.health_current,
            panel.health_maximum,
            panel.selected_count,
            panel.veterancy_overlay.as_deref(),
            if controllable {
                panel.production_progress
            } else {
                None
            },
            if controllable {
                panel.production_template.as_deref()
            } else {
                None
            },
            if controllable {
                &panel.production_queue
            } else {
                &empty_queue
            },
            controllable && panel.production_paused,
        );
        control_bar.sync_sciences_from_presentation(&self.local.unlocked_sciences, manager);
        control_bar.sync_rank_progress_from_presentation(
            self.local.rank_progress_percent,
            self.local.skill_points,
            self.local.rank_level as i32,
            self.local.science_purchase_points,
            manager,
        );
        // Special-power shortcut buttons come from the PlayerTemplate's
        // SpecialPowerShortcutCommandSet (ControlBar.cpp:3256 populateSpecialPowerShortcut),
        // admitted through the receiving shortcut snapshot, never from selection.
        control_bar.sync_radar_and_queues_from_presentation(
            self.local.radar_count,
            self.local.radar_disabled,
            &self.local.queued_upgrades,
        );
        control_bar.sync_upgrade_cameos_from_presentation(
            &panel.upgrade_cameo_names,
            &completed_upgrades,
            if controllable {
                panel.rally_point
            } else {
                None
            },
            controllable && panel.special_power_ready,
            if controllable {
                panel.special_power_cooldown_remaining
            } else {
                0.0
            },
            if controllable {
                panel.special_power_cooldown
            } else {
                0.0
            },
        );
        let portrait = primary
            .and_then(|object| self.commands.selected_portraits.get(&object.id))
            .map(|image| game_client::gui::control_bar::SelectedUnitPortrait {
                image: image.as_deref(),
                veterancy: panel.veterancy_overlay.as_deref(),
            });
        control_bar.apply_selected_portrait_to_windows(portrait, manager);
        control_bar.apply_upgrade_cameos_to_windows(manager);
        update_result
    }

    /// Selection IDs for multi-consumer apply (player list or object.selected flags).
    pub fn selection_ids_for_consumers(&self) -> Vec<crate::game_logic::ObjectId> {
        // Consumer selection residual filters sold/unusable ids even
        // when the frozen selected list still holds them.
        let usable_id = |id: &ObjectId| {
            self.objects
                .iter()
                .any(|o| o.id == *id && !o.destroyed && !o.construction.sold && !o.selection.unselectable && !o.masked)
        };
        let mut ids: Vec<ObjectId> = self.selected.iter().copied().filter(usable_id).collect();
        if ids.is_empty() {
            ids = self
                .selected_unit_display_infos()
                .into_iter()
                .map(|i| i.object_id)
                .collect();
        }
        ids
    }

    /// Apply selection panel to RTS interface (command/selection residual consumer).
    pub fn apply_to_rts_interface(&self, rts: &mut crate::ui::RTSInterface) {
        rts.apply_selection_panel(
            self.control_bar_selection_panel(),
            self.selection_ids_for_consumers(),
        );
    }

    /// Apply selection panel to unit command grid (context-sensitive residual).

    /// C++ `ControlBar::populateCommand` — CommandSet.ini slots 1-14 only.
    /// Never invent Patrol / Scatter / Attitude / Cheer / Deploy / PurchaseScience.
    pub fn unit_command_buttons(&self) -> Vec<crate::ui::UnitCommandButton> {
        self.populate_command_set_strip()
    }

    pub fn apply_to_unit_command_panel(&self, panel: &mut crate::ui::UnitCommandPanel) {
        panel.apply_selection_panel(
            self.control_bar_selection_panel(),
            self.selection_ids_for_consumers(),
        );
        panel.apply_commands(self.unit_command_buttons());
    }

    /// C++ ControlBarCommand.cpp:1048-1078 — disabled completed structures
    /// still populate their command set (Sell/Stop/Rally stay evaluable).
    fn command_set_name_including_disabled(&self) -> Option<&str> {
        let usable =
            |o: &&RenderableObject| !o.destroyed && !o.construction.sold && !o.selection.unselectable && !o.masked;
        let primary = self.selected.first().copied().or_else(|| {
            self.objects
                .iter()
                .find(|o| o.selected && usable(o))
                .map(|o| o.id)
        })?;
        let o = self
            .objects.matching(primary, |o| usable(&o))?;
        if !o.commands.command_set_name.is_empty() {
            Some(o.commands.command_set_name.as_str())
        } else if !o.commands.command_set_override.is_empty() {
            Some(o.commands.command_set_override.as_str())
        } else {
            None
        }
    }

    fn host_rappeller_count(&self, ro: &RenderableObject) -> usize {
        if ro.occupants.rappeller_count > 0 {
            return ro.occupants.rappeller_count as usize;
        }
        ro.occupants.garrisoned_units
            .iter()
            .filter(|id| {
                self.objects.by_id(**id).is_some_and(|o| {
                    !o.destroyed && o.kind_of.contains(&crate::game_logic::KindOf::CanRappel)
                })
            })
            .count()
    }

    fn host_need_special_power_science_owned(&self, command_name: &str) -> bool {
        use crate::command_system::{CommandType, command_type_from_button_name};
        use crate::game_logic::host_special_power_enum::special_power_required_science;
        let Some(CommandType::DoSpecialPower { power_type, .. }) =
            command_type_from_button_name(command_name)
        else {
            return true;
        };
        let Some(required) = special_power_required_science(&power_type) else {
            return true;
        };
        let req = required.to_ascii_lowercase().replace('-', "_");
        self.local.unlocked_sciences.iter().any(|owned| {
            owned.to_ascii_lowercase().replace('-', "_") == req
                || owned.eq_ignore_ascii_case(required)
        })
    }

    fn apply_host_disabled_command_strip(
        &self,
        cmds: &mut Vec<crate::ui::UnitCommandButton>,
        ro: &RenderableObject,
    ) {
        if ro.disables.script_disabled || ro.disables.script_underpowered || ro.disables.unmanned {
            cmds.clear();
            return;
        }
        if !ro.disables.disabled || ro.construction.under_construction {
            return;
        }
        let flag_count = [
            ro.disables.underpowered,
            ro.disables.emp,
            ro.disables.hacked,
            ro.disables.unmanned,
            ro.disables.paralyzed,
            ro.disables.subdued,
        ]
        .into_iter()
        .filter(|f| *f)
        .count();
        let sole_underpowered = ro.disables.underpowered && flag_count == 1;
        for cmd in cmds.iter_mut() {
            let n = cmd.command_name.to_ascii_lowercase();
            let evaluable = n.contains("sell")
                || n.contains("evacuate")
                || n.contains("structureexit")
                || n.ends_with("exit")
                || n.contains("beacondelete")
                || n.contains("setrallypoint")
                || n.contains("stop")
                || n.contains("switchweapon");
            let ignores_underpowered = n.contains("particlecannon")
                || n.contains("nuclearmissile")
                || n.contains("scudstorm")
                || n.contains("neutronmissile");
            if evaluable || (sole_underpowered && ignores_underpowered) {
                continue;
            }
            cmd.enabled = false;
        }
    }

    /// Apply the completed frame to the headless shell's UI consumers.
    pub fn apply_to_shell_ui_consumers(
        &self,
        hud: &mut crate::ui::GameHUD,
        ui: &mut crate::ui::GameUIState,
        rts: &mut crate::ui::RTSInterface,
        command_panel: &mut crate::ui::UnitCommandPanel,
    ) {
        self.apply_to_game_hud(hud);
        self.apply_to_ui_state(ui);
        self.apply_to_rts_interface(rts);
        self.apply_to_unit_command_panel(command_panel);
    }

}
