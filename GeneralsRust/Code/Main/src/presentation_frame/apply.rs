use super::*;
use crate::game_logic::AudioEventRequest;
include!("command_set_strip.rs");

#[cfg(feature = "game_client")]
use game_client::gui::{
    control_bar::{
        ControlBar, PresentationAvailabilityResidual, SelectedContextFacts,
        SelectedObjectCommandFacts, SelectedUnitPortrait,
    },
    game_window::WindowEventEffects,
    window_manager::WindowManager,
};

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

/// A message at the origin still appears in the log, without a positional ping.
struct RadarEvent<'a> {
    text: &'a str,
    args: &'a [generals_presentation::events::TextArg],
    position: Vec3,
    kind: crate::ui::RadarPingKind,
}

impl RadarEvent<'_> {
    fn ping_position(&self) -> Option<Vec3> {
        (self.position.length_squared() > 0.0001).then_some(self.position)
    }
}

struct MinimapBounds {
    x: (f32, f32),
    z: (f32, f32),
}

impl MinimapBounds {
    fn empty() -> Self {
        let axis = (f32::MAX, f32::MIN);
        Self { x: axis, z: axis }
    }

    fn include(&mut self, p: Vec3) {
        self.x = (self.x.0.min(p.x), self.x.1.max(p.x));
        self.z = (self.z.0.min(p.z), self.z.1.max(p.z));
    }

    fn pad_narrow_axes(&mut self) {
        for (min, max) in [&mut self.x, &mut self.z] {
            if (*max - *min).abs() < 1.0 {
                *min -= 50.0;
                *max += 50.0;
            }
        }
    }

    fn normalize(&self, x: f32, z: f32) -> crate::ui::UiPos2 {
        let project = |v: f32, (min, max): (f32, f32)| {
            let (min, max) = if min > max {
                (-100.0, 100.0)
            } else {
                (min, max)
            };
            ((v - min) / (max - min).max(1.0)).clamp(0.0, 1.0)
        };
        crate::ui::UiPos2::new(project(x, self.x), project(z, self.z))
    }
}

impl PresentationFrame {
    /// Selected unit identity (health/name/type) from snapshot only.
    ///
    /// Prefer player selection list; fall back to objects marked selected on the frame
    /// when the player list is empty (common right after click-select before player list
    /// is mirrored).
    pub fn selected_unit_display_infos(&self) -> Vec<crate::ui::UnitDisplayInfo> {
        let mut infos = Vec::with_capacity(self.selected.len());
        infos.extend(
            self.objects
                .selected_for_ui(&self.selected)
                .map(Self::unit_display_info_from_renderable),
        );
        infos
    }

    pub(crate) fn selection_rows(&self) -> crate::ui::hud_state::SelectionRows {
        let infos = self.selected_unit_display_infos();
        if infos.is_empty() {
            Default::default()
        } else {
            infos.into()
        }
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
        self.apply_to_ui_state_with_selection(ui, self.selection_rows());
    }

    pub(crate) fn apply_to_ui_state_with_selection(
        &self,
        ui: &mut crate::ui::GameUIState,
        infos: crate::ui::hud_state::SelectionRows,
    ) {
        let hud = self.hud_read_model();
        self.apply_can_make_cameos_to_ui_state(ui);

        ui.rank_level = self.local.rank_level;
        ui.skill_points = self.local.skill_points;
        ui.science_purchase_points = self.local.science_purchase_points;
        ui.rank_progress_percent = self.local.rank_progress_percent;
        ui.superweapon_timers
            .clone_from(&self.indicators.superweapon_timers);
        use crate::game_logic::victory::PlayerOutcome;

        ui.current_game_time = hud.total_play_time_seconds;
        ui.credits = hud.local_supplies as i32;
        // Prefer produced/consumed residual when present (energy bar parity).
        ui.power_generated = hud.local_power_produced.max(hud.local_power).max(0);
        ui.power_used = hud.local_power_consumed.max(0);
        ui.max_power = ui.power_generated.max(1);
        ui.player_id = hud.local_player_id;
        ui.selected_units = self.display_selection_ids(&infos).collect();
        ui.match_over = self.match_info.match_over;
        ui.selected_unit_infos = infos;
        self.apply_radar_events(ui);
        // These are the active contents of this frame, including expiry.
        // One-shot notifications are delivered separately via new_script_messages.
        ui.script_messages.clone_from(&self.messages.script_messages);
        ui.cinematic_letterbox = self.captions.cinematic_letterbox;
        ui.cinematic_text.clone_from(&self.captions.cinematic_text);
        ui.military_caption.clone_from(&self.captions.military_caption);
        ui.radar_enabled = hud.radar_ui_enabled;
        ui.radar_forced = hud.radar_forced;
        // Camera, media and script requests stay on the frame for their owning consumers.
        ui.objectives.clone_from(&self.messages.objectives);
        ui.new_beacons.clone_from(&self.messages.new_beacons);
        self.apply_roster_to_ui(ui);
        // ControlBar/WND selection panel health must come from snapshot, not live re-read.
        ui.selection_panel = crate::ui::ControlBarSelectionPanelState::from_unit_infos(
            ui.selected_unit_infos.clone(),
        );

        // Victory residual from snapshot events (no live evaluate_victory re-read).
        if self.match_info.match_over {
            ui.player_outcome = Some(match self.victory_winner_id() {
                Some(id) if id == self.local.player_id => PlayerOutcome::Won,
                Some(_) => PlayerOutcome::Lost,
                None => PlayerOutcome::Draw,
            });
        }
    }

    fn apply_radar_events(&self, ui: &mut crate::ui::GameUIState) {
        use crate::ui::RadarPing;

        // Trim only channels that received new events on this frame.
        fn trim_new_entries<T>(entries: &mut Vec<T>, before: usize) {
            if entries.len() > before && entries.len() > 32 {
                entries.drain(..entries.len() - 32);
            }
        }

        let messages = ui.radar_messages.len();
        let pings = ui.radar_pings.len();
        for event in self.radar_events() {
            ui.push_radar_message(event.text, event.position, event.kind);
            if let Some(position) = event.ping_position() {
                ui.radar_pings.push(RadarPing {
                    position,
                    intensity: 1.0,
                    age_seconds: 0.0,
                    kind: event.kind,
                });
                ui.last_radar_ping = Some(position);
            }
        }
        trim_new_entries(&mut ui.radar_messages, messages);
        trim_new_entries(&mut ui.radar_pings, pings);
    }

    /// Queue entries and beacon bounds include every live object. Only visible
    /// objects contribute unit dots and determine their extent.
    fn apply_roster_to_ui(&self, ui: &mut crate::ui::GameUIState) {
        use crate::ui::{BuildQueueEntry, MinimapDot, color_for_player};
        const MAX_QUEUE: usize = 16;

        let mut units = MinimapBounds::empty();
        let mut beacons = MinimapBounds::empty();
        let has_beacons = !self.messages.beacons.is_empty();
        let mut beacon_owners = Vec::new();
        ui.minimap_unit_dots.clear();
        ui.minimap_beacons.clear();
        ui.build_queue.clear();
        for object in &self.objects {
            // A retired beacon can still supply the owner of a pending ping.
            if has_beacons && object.indicators.is_beacon {
                beacon_owners.push((object.position, object.owner_player_id));
            }
            if object.destroyed || object.construction.sold {
                continue;
            }
            let p = object.position;
            if has_beacons {
                beacons.include(p);
            }
            if Self::minimap_fow_allows(object) {
                units.include(p);
                let color = color_for_player(Self::minimap_team_index(object.team));
                let size = if object.is_structure { 4.0 } else { 2.0 };
                // Keep world coordinates until the extent is known.
                ui.minimap_unit_dots.push(MinimapDot {
                    position: crate::ui::UiPos2::new(p.x, p.z),
                    color,
                    size,
                });
            }
            if ui.build_queue.len() == MAX_QUEUE {
                continue;
            }
            if object.construction.under_construction {
                let progress = object.construction.construction_percent.clamp(0.0, 1.0);
                ui.build_queue.push(BuildQueueEntry {
                    template_name: object.template_name.clone(),
                    percent_complete: progress,
                    time_remaining: (1.0 - progress) * 30.0,
                });
            }
            for item in object
                .production
                .queue
                .iter()
                .take(MAX_QUEUE - ui.build_queue.len())
            {
                let progress = item.progress_ratio.clamp(0.0, 1.0);
                ui.build_queue.push(BuildQueueEntry {
                    template_name: item.template_name.clone(),
                    percent_complete: progress,
                    time_remaining: (item.total_time * (1.0 - progress)).max(0.0),
                });
            }
        }
        units.pad_narrow_axes();
        for dot in &mut ui.minimap_unit_dots {
            dot.position = units.normalize(dot.position.x, dot.position.y);
        }
        for &p in &self.messages.beacons {
            let owner = beacon_owners
                .iter()
                .find(|(position, _)| (*position - p).length() <= 3.0)
                .and_then(|(_, owner)| *owner)
                .unwrap_or(self.local.player_id);
            ui.minimap_beacons.push(MinimapDot {
                position: beacons.normalize(p.x, p.z),
                color: color_for_player(owner.min(255) as u8),
                size: 4.0,
            });
        }
    }

    fn minimap_team_index(team: Team) -> u8 {
        match team {
            Team::USA => 1,
            Team::China => 0,
            Team::GLA => 4,
            Team::Neutral => 7,
        }
    }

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
        match self.victory_winner_id() {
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
        (o.vision.drawable_shroud.raw_status as u8) <= (PresentationObjectShroudStatus::PartialClear as u8)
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
                let team_idx = Self::minimap_team_index(o.team);
                let nx = ((o.position.x - world_min.x) / span_x).clamp(0.0, 1.0);
                let nz = ((o.position.z - world_min.z) / span_z).clamp(0.0, 1.0);
                (o.id, nx, nz, team_idx)
            })
    }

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
        self.apply_to_game_hud_with_selection(hud, self.selection_rows());
    }

    pub(crate) fn apply_to_game_hud_with_selection(
        &self,
        hud: &mut crate::ui::GameHUD,
        infos: crate::ui::hud_state::SelectionRows,
    ) {
        hud.apply_presentation_superweapon_timers(&self.indicators.superweapon_timers);
        hud.apply_can_make_cameos(&self.commands.can_make_cameos);
        let queue = self
            .primary_command_object()
            .filter(|ro| self.is_owned_by_local(ro))
            .map_or(&[][..], |producer| producer.production.queue.as_slice());
        hud.sync_production_queue_from_presentation(queue);
        let (credits, power, max_power) = self.hud_resource_triple();
        hud.update_resources(credits, power, max_power);
        hud.update_minimap(self.hud_minimap_rows());
        let ids = self.display_selection_ids(&infos).collect();
        hud.sync_selection_from_presentation(ids, infos);
        // ControlBar unit command: keep holes, portraits, clocks.
        let cmds = self.unit_command_buttons();
        hud.apply_presentation_unit_commands_with(self.hud.command_definitions.as_ref(), &cmds);
        self.apply_events_to_game_hud(hud);
    }

    /// Radar snapshots repeat within a logic frame. Script notifications can
    /// arrive in several batches before the next logic tick.
    ///
    /// C++ completion/EVA/victory/ownership feedback is voice, radar blip, or
    /// WinLose WND — not `InGameUI::message` overlay text (InGameUI.cpp:1993
    /// callers; Player.cpp:1639 onStructureConstructionComplete; Eva.cpp
    /// setShouldPlay). `apply_to_game_hud` is invoked every render on the
    /// last freeze, so each notification must be delivered only once per HUD.
    pub fn apply_events_to_game_hud(&self, hud: &mut crate::ui::GameHUD) {
        let first_apply = hud.begin_presentation_event_apply(self.frame.0);
        if first_apply {
            for event in self.radar_events() {
                hud.add_radar_label(event.text, event.args, event.ping_position(), event.kind);
            }
        }
        // ScriptActions.cpp:2523–2525 posts each DISPLAY_TEXT once.
        let messages = &self.messages.new_script_messages;
        if let Some(end) = self.messages.script_message_end {
            hud.apply_script_messages(end, messages);
        } else if first_apply {
            // Archived snapshots predate live sequence numbers.
            for message in messages {
                hud.push_script_message(message);
            }
        }
    }

    fn radar_events(&self) -> impl Iterator<Item = RadarEvent<'_>> {
        self.events.iter().filter_map(|event| {
            let PresentationEvent::RadarMessage {
                text,
                args,
                position,
                kind,
                ..
            } = event
            else {
                return None;
            };
            Some(RadarEvent {
                text,
                args,
                position: *position,
                kind: crate::ui::RadarPingKind::from_event(*kind),
            })
        })
    }

    fn object_sound(&self, id: ObjectId, name: &str) -> AudioEventRequest {
        let mut request = AudioEventRequest::new(name).with_object(id);
        request.position = self.objects.last_by_id(id).map(|object| object.position);
        request
    }

    /// Preserve the delivery phases even when the source events interleave.
    /// Voices, EVA, radar and per-shot sounds have their own playback owners.
    pub fn collect_audio_events(&self) -> Vec<AudioEventRequest> {
        use crate::game_logic::host_economy_log::HostMoneyAudio;
        use PresentationEvent::*;

        let mut out = Vec::new();
        for event in &self.events {
            out.push(match event {
                WeaponFireLoopStarted { unit, sound } => {
                    let name = if sound.is_empty() {
                        "WeaponFireLoop"
                    } else {
                        sound.as_str()
                    };
                    self.object_sound(*unit, name).looping()
                }
                WeaponFireLoopStopped { unit, sound } => {
                    // An inaudible start must never stop another unit's loop.
                    let name = if sound.is_empty() {
                        "WeaponFireLoopStop"
                    } else {
                        sound.as_str()
                    };
                    self.object_sound(*unit, name)
                        .stopping_object_loop()
                        .with_priority(200)
                }
                Victory { .. } => AudioEventRequest::new("Victory"),
                _ => continue,
            });
        }

        // Money.cpp sets the owner before applying the authored locality policy.
        for receipt in &self.audio.money_audio_receipts {
            let index = match receipt.kind {
                HostMoneyAudio::Withdraw => 0,
                HostMoneyAudio::Deposit => 1,
            };
            out.push(
                AudioEventRequest::new(&self.audio.money_audio_event_names[index])
                    .with_player_index(receipt.player_id as i32),
            );
        }
        for receipt in &self.audio.disable_audio_receipts {
            out.push(
                AudioEventRequest::new(&receipt.event_name)
                    .with_object(receipt.object)
                    .with_position(Vec3::from_array(receipt.position))
                    .with_priority(160),
            );
        }
        for event in &self.events {
            if let OwnerChanged { id, .. } = event {
                let name = if self.objects.by_id(*id).is_some_and(|o| o.is_structure) {
                    "BuildingCaptured"
                } else {
                    "UnitHijacked"
                };
                out.push(self.object_sound(*id, name).with_priority(170));
            }
        }
        self.append_particle_sounds(&mut out);
        out
    }

    fn append_particle_sounds(&self, out: &mut Vec<AudioEventRequest>) {
        use crate::game_logic::combat_particles::CombatParticleKind::*;
        for event in &self.events {
            let PresentationEvent::ParticleSystemSpawned {
                kind,
                position,
                template_name,
                ..
            } = event
            else {
                continue;
            };
            let mut play = |name: &str| {
                let mut request = AudioEventRequest::new(name).with_priority(160);
                if position.length_squared() > 0.01 {
                    request = request.with_position(*position);
                }
                out.push(request);
            };
            match kind {
                DeathExplosion => {
                    // FXList Sound nuggets play in author order, never by the list's own name.
                    if FrameAudio::is_fx_list(template_name)
                        && let Some(names) = self.audio.fx_sound_names.get(template_name)
                        && !names.is_empty()
                    {
                        for name in names {
                            play(name);
                        }
                    } else {
                        play("Explosion");
                    }
                }
                DeathBurn => play("FireBurn"),
                DeathPoison => play("PoisonDeath"),
                DeathLaser => play("LaserDeath"),
                DeathSmoke | WeaponMuzzleFlash | WeaponImpact | ProjectileExhaust
                | ParticleSysBone | BodyFire | BodySmoke | DisableFx => {}
            }
        }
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

    /// Preserve explicit player IDs, including holes and repetitions. Only a
    /// missing player list delegates selection to the displayed object flags.
    fn display_selection_ids<'a>(
        &'a self,
        infos: &'a [crate::ui::UnitDisplayInfo],
    ) -> impl Iterator<Item = ObjectId> + 'a {
        let fallback = if self.selected.is_empty() { infos } else { &[] };
        self.selected
            .iter()
            .copied()
            .chain(fallback.iter().map(|info| info.object_id))
    }

    /// The first *eligible* duplicate supplies commands and production even if
    /// the selected display row with the same ID came from later in the frame.
    fn command_object(&self, id: ObjectId) -> Option<&RenderableObject> {
        self.objects
            .matching(id, RenderableObject::eligible_for_selection_ui)
    }

    fn primary_command_object(&self) -> Option<&RenderableObject> {
        let id = self.selected.first().copied().or_else(|| {
            self.objects
                .iter()
                .find(|o| o.selected && o.eligible_for_selection_ui())
                .map(|o| o.id)
        })?;
        self.command_object(id)
    }

    /// Snapshot-owned ControlBar / WND selection panel (health + name).
    pub fn control_bar_selection_panel(&self) -> crate::ui::ControlBarSelectionPanelState {
        let infos = self.selection_rows();
        let (mut panel, _) = self.control_bar_selection_primary(&infos);
        panel.unit_infos = infos;
        panel
    }

    fn control_bar_selection_primary(
        &self,
        infos: &[crate::ui::UnitDisplayInfo],
    ) -> (
        crate::ui::ControlBarSelectionPanelState,
        Option<&RenderableObject>,
    ) {
        let mut panel = crate::ui::ControlBarSelectionPanelState::from_primary(infos);
        let primary = panel
            .primary_object_id
            .and_then(|id| self.command_object(id));
        if let Some(ro) = primary {
            panel.production_queue = ro
                .production
                .queue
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
                panel.veterancy_overlay = ro
                    .experience
                    .veterancy
                    .chevron_overlay()
                    .map(str::to_string);
            }
            panel.max_garrison = ro.occupants.max_garrison;
            panel.garrisoned_count = ro.occupants.garrisoned_units.len();
            panel.under_construction = ro.construction.under_construction;
            panel.construction_percent = ro.construction.construction_percent;
            panel.applied_upgrades = ro.applied_upgrades.to_vec();
            panel
                .upgrade_cameo_names
                .clone_from(ro.commands.upgrade_cameo_names.as_ref());
            panel.rally_point = ro.production.rally_point.map(|p| [p.x, p.y, p.z]);
            panel.special_power_ready = ro.special_power.ready;
            panel.special_power_cooldown_remaining = ro.special_power.cooldown_remaining;
            panel.special_power_cooldown = ro.special_power.cooldown;
        }
        (panel, primary)
    }

    /// Feed ConstructionPanel CanMake residual from presentation.
    pub fn apply_can_make_cameos_to_panel(
        &self,
        panel: &mut crate::ui::construction_panel::ConstructionPanel,
    ) {
        panel.apply_can_make_cameos(&self.commands.can_make_cameos);
    }

    pub fn apply_can_make_cameos_to_ui_state(&self, ui: &mut crate::ui::hud_state::GameUIState) {
        ui.can_make_cameos
            .clone_from(&self.commands.can_make_cameos);
        ui.can_make_producer_id = self.commands.can_make_producer_id;
    }

    #[cfg(feature = "game_client")]
    fn with_unlocked_sciences(&self, mut completed_upgrades: Vec<String>) -> Vec<String> {
        for name in &self.local.unlocked_sciences {
            if !completed_upgrades
                .iter()
                .any(|owned| owned.eq_ignore_ascii_case(name))
            {
                completed_upgrades.push(name.clone());
            }
        }
        completed_upgrades
    }

    #[cfg(feature = "game_client")]
    fn control_bar_object_availability(
        &self,
        object: Option<&RenderableObject>,
    ) -> PresentationAvailabilityResidual {
        let applied = object
            .map(|object| object.applied_upgrades.as_ref())
            .unwrap_or_default();
        let mut residual = PresentationAvailabilityResidual {
            completed_upgrades: self.with_unlocked_sciences(applied.to_vec()),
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
            residual.object_queued_upgrades = ro.production.queue.iter()
                .filter(|item| item.is_upgrade)
                .map(|item| item.template_name.clone())
                .collect();
            residual.occupant_count = ro.occupants.occupant_count as usize;
            residual.rappeller_count = self.host_rappeller_count(ro);
            residual.hacking_packing_or_unpacking = ro.orders.hacking_packing_or_unpacking;
            residual.weapon_reload_time = ro.weapon.reload_time;
            residual.weapon_fire_status = ro.weapon.fire_status;
            residual.has_primary_weapon = ro.weapon.present;
            residual.has_secondary_weapon = ro.weapon.set.has_secondary_weapon;
            residual.has_tertiary_weapon = Self::has_tertiary_weapon(ro);
            residual.active_weapon_slot = ro.weapon.active_weapon_slot;
            residual.script_disabled = ro.disables.script_disabled;
            residual.script_unpowered = ro.disables.script_underpowered;
            residual.unmanned = ro.disables.unmanned;
            residual.is_dozer_task_pending = self.dozer_order_blocks_construction(ro);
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
        control_bar: &mut ControlBar,
        manager: &mut WindowManager,
        effects: &mut WindowEventEffects<'_>,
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
        control_bar: &mut ControlBar,
        manager: &mut WindowManager,
        effects: &mut WindowEventEffects<'_>,
        infos: &[crate::ui::UnitDisplayInfo],
        update: impl FnOnce(&mut ControlBar, &mut WindowManager, &mut WindowEventEffects<'_>) -> R,
    ) -> R {
        // The frame's receiving world owns the catalog this bar resolves.
        if self.hud.command_definitions.is_some() {
            control_bar.bind_logic_owner(
                self.hud.command_definitions.clone(),
                self.hud.control_bar_bridge.0.clone(),
            );
        }
        let (mut panel, primary) = self.control_bar_selection_primary(infos);
        let ids = self.display_selection_ids(infos).map(|id| id.0).collect();
        self.apply_control_bar_resources(control_bar, manager, effects);
        let controllable = primary.is_some_and(|o| self.is_owned_by_local(o));
        control_bar.sync_selection_controllable_from_presentation(controllable);
        control_bar.apply_presentation_production_images(&self.commands.selected_production_images);
        let selected_player = primary.map(|object| {
            let id = object
                .owner_player_id
                .or_else(|| controllable.then_some(self.local.player_id));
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
        let completed_upgrades =
            self.with_unlocked_sciences(std::mem::take(&mut panel.applied_upgrades));
        let controlled = controllable.then_some(&panel);
        let sync_display = |bar: &mut ControlBar| {
            bar.sync_selection_display_from_presentation(
                panel.visible.then_some(panel.primary_name.as_str()),
                panel.health_current,
                panel.health_maximum,
                panel.selected_count,
                panel.veterancy_overlay.as_deref(),
                controlled.and_then(|p| p.production_progress),
                controlled.and_then(|p| p.production_template.as_deref()),
                controlled
                    .map(|p| p.production_queue.as_slice())
                    .unwrap_or_default(),
                controllable && panel.production_paused,
            );
        };
        sync_display(control_bar);
        self.apply_control_bar_context(control_bar, manager, primary, &panel, controllable, beacon);
        self.apply_control_bar_commands(
            control_bar,
            primary.filter(|_| controllable),
            ids,
            controllable || beacon,
        );
        let update_result = update(control_bar, manager, effects);
        // Re-project the frozen selection identity after context evaluation:
        // C++ updateContextCommand's queue branch swaps the portrait for the
        // build-queue strip (ControlBarCommand.cpp), but this frame's apply is
        // the authority — the portrait/queue channels must carry snapshot
        // values, not context-churn defaults.
        sync_display(control_bar);
        control_bar.sync_sciences_from_presentation(&self.local.unlocked_sciences, manager);
        control_bar.sync_rank_progress_from_presentation(
            self.local.rank_progress_percent,
            self.local.skill_points,
            self.local.rank_level as i32,
            self.local.science_purchase_points,
            manager,
        );
        control_bar.sync_upgrade_cameos_from_presentation(
            &panel.upgrade_cameo_names,
            &completed_upgrades,
            controlled.and_then(|p| p.rally_point),
            controllable && panel.special_power_ready,
            controlled.map_or(0.0, |p| p.special_power_cooldown_remaining),
            controlled.map_or(0.0, |p| p.special_power_cooldown),
        );
        let portrait = primary
            .and_then(|object| self.commands.selected_portraits.get(&object.id))
            .map(|image| SelectedUnitPortrait {
                image: image.as_deref(),
                veterancy: panel.veterancy_overlay.as_deref(),
            });
        control_bar.apply_selected_portrait_to_windows(portrait, manager);
        control_bar.apply_upgrade_cameos_to_windows(manager);
        update_result
    }

    #[cfg(feature = "game_client")]
    fn apply_control_bar_resources(
        &self,
        control_bar: &mut ControlBar,
        manager: &mut WindowManager,
        effects: &mut WindowEventEffects<'_>,
    ) {
        // Player research must be current before this draw evaluates the grid.
        control_bar.sync_radar_and_queues_from_presentation(
            self.local.radar_count,
            self.local.radar_disabled,
            &self.local.queued_upgrades,
        );
        control_bar.apply_presentation_money(self.local.supplies as i32);
        control_bar.apply_presentation_beacon_limit(self.local.beacon_button_enabled);
        control_bar.apply_presentation_command_overrides(&self.hud.control_bar_overrides);
        control_bar.apply_presentation_cameo_flashes(&self.indicators.cameo_flash);
        // Special-power shortcut buttons come from the PlayerTemplate's
        // SpecialPowerShortcutCommandSet (ControlBar.cpp:3256 populateSpecialPowerShortcut),
        // admitted through the receiving shortcut snapshot, never from selection.
        control_bar.apply_receiving_shortcuts(
            self.commands.receiving_shortcuts.clone(),
            manager,
            effects,
        );
        control_bar.apply_presentation_power(self.local.power_produced, self.local.power_consumed);
        control_bar.apply_production_quotes(
            self.commands
                .can_make_cameos
                .iter()
                .map(|c| (c.template_name.as_str(), c.can_make, c.build_cost)),
        );
        control_bar.apply_presentation_buildable_hidden(
            self.commands
                .can_make_cameos
                .iter()
                .filter(|cameo| cameo.buildable_hidden)
                .map(|cameo| cameo.template_name.clone())
                .collect(),
        );
    }

    #[cfg(feature = "game_client")]
    fn apply_control_bar_context(
        &self,
        control_bar: &mut ControlBar,
        manager: &mut WindowManager,
        primary: Option<&RenderableObject>,
        panel: &crate::ui::ControlBarSelectionPanelState,
        controllable: bool,
        beacon: bool,
    ) {
        let garrisonable =
            primary.is_some_and(|o| o.capture.capture_garrisonable && o.occupants.max_garrison > 0);
        let neutral_garrison =
            primary.is_some_and(|o| o.team == crate::game_logic::Team::Neutral && garrisonable);
        let controlled = controllable.then_some(panel);
        control_bar.apply_presentation_selected_context(SelectedContextFacts {
            controllable,
            beacon,
            neutral_garrison,
            garrisonable,
            ocl_timer_kind: primary.map(Self::ocl_timer_kind),
            disabled: primary.is_some_and(|object| object.disables.disabled),
            disabled_only_underpowered: primary.is_some_and(|object| {
                self.commands
                    .disabled_only_underpowered
                    .contains(&object.id.0)
            }),
        });
        let beacon_caption = primary
            .filter(|_| beacon)
            .and_then(|object| object.indicators.beacon_caption.clone())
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
            controlled.map_or(0.0, |p| p.construction_percent),
        );
        // OCL timer residual into ControlBar OclTimer dual path.
        control_bar.sync_ocl_timer_from_presentation(
            controlled.map_or(0, |p| p.ocl_timer_seconds),
            manager,
        );
    }

    #[cfg(feature = "game_client")]
    fn apply_control_bar_commands(
        &self,
        control_bar: &mut ControlBar,
        controlled: Option<&RenderableObject>,
        ids: Vec<u32>,
        show_commands: bool,
    ) {
        control_bar
            .apply_presentation_availability(self.control_bar_object_availability(controlled));
        let selected_object_facts = ids
            .iter()
            .filter_map(|&id| {
                let object = self.objects.by_id(ObjectId(id))?;
                // A duplicate ID can resolve to another row. Reuse the primary's
                // computed facts only when the two rows are actually identical.
                let availability = if controlled.is_some_and(|ro| std::ptr::eq(ro, object)) {
                    control_bar.presentation_availability().clone()
                } else {
                    self.control_bar_object_availability(Some(object))
                };
                Some(SelectedObjectCommandFacts {
                    object_id: id,
                    context: SelectedContextFacts {
                        controllable: self.is_owned_by_local(object),
                        disabled: object.disables.disabled,
                        disabled_only_underpowered: self
                            .commands
                            .disabled_only_underpowered
                            .contains(&id),
                        ..Default::default()
                    },
                    availability,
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
        control_bar.apply_receiving_purchase_sciences(self.commands.purchase_science.clone());
        control_bar.apply_presentation_science_hide_names(&self.local.unlocked_sciences);
        control_bar.apply_presentation_science_ids(Some(
            self.local
                .receiving_science_player
                .as_deref()
                .map(|player| player.science_ids())
                .unwrap_or_default(),
        ));
        if !show_commands {
            control_bar.sync_command_set_from_presentation(None);
        } else if self.has_multiple_command_objects() {
            let names = self.selected_command_set_names();
            control_bar.sync_multi_select_command_sets_from_presentation(&names);
        } else {
            control_bar.sync_command_set_from_presentation(
                self.selected_command_set_name().or_else(|| {
                    self.primary_command_object()
                        .map(|ro| ro.commands.effective_set_name())
                        .filter(|name| !name.is_empty())
                }),
            );
        }
        control_bar.admit_presentation_selection(self.local.player_id, ids);
    }

    // Disabled completed structures count, sold or unusable rows do not
    // (ControlBarCommand.cpp:1048-1078). Stop at the second eligible ID.
    #[cfg(feature = "game_client")]
    fn has_multiple_command_objects(&self) -> bool {
        let usable = |o: &RenderableObject| o.selected && o.eligible_for_selection_ui();
        if self.selected.is_empty() {
            self.objects.iter().filter(|o| usable(o)).nth(1).is_some()
        } else {
            self.selected
                .iter()
                .filter_map(|&id| self.objects.matching(id, usable))
                .nth(1)
                .is_some()
        }
    }

    /// Selection IDs for multi-consumer apply (player list or object.selected flags).
    pub fn selection_ids_for_consumers(&self) -> Vec<crate::game_logic::ObjectId> {
        let mut ids = Vec::with_capacity(self.selected.len());
        for &id in &self.selected {
            if self.command_object(id).is_some() {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            ids.extend(self.objects.iter()
                .filter(|o| o.selected && o.eligible_for_selection_ui())
                .map(|o| o.id));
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
