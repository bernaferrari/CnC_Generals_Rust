//! Host scripts `impl GameLogic` — `eva_camera`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! EVA events / radar audio / camera presentation / execute_command
#![allow(unused_imports, non_snake_case)]
use super::super::*;

/// Bounded cancellation borrow used by an immediate native postRender LookAt.
/// The caller cancels its borrowed SessionCamera activity first; this value
/// contains only the independent scripted transport side of the operation.
/// It never borrows a register already owned by the native camera context.
pub(crate) struct PlayerCameraLookAtCancellation<'a> {
    motion: &'a mut crate::presentation_frame::waypoint::WaypointMotion,
    path_arrived: &'a mut bool,
    look_toward: &'a mut Option<CameraLookTowardWaypointRequest>,
    focus: &'a mut Option<Vec3>,
    focus_origin: &'a mut Option<Vec3>,
    rotate: &'a mut Option<CameraRotateRequest>,
    independent_axis_active: bool,
    hooks: &'a MissionScriptHooks,
}
impl PlayerCameraLookAtCancellation<'_> {
    pub(crate) fn cancel(&mut self) {
        self.motion.active = false;
        *self.path_arrived = false;
        *self.look_toward = None;
        *self.focus = None;
        *self.focus_origin = None;
        *self.rotate = None;
        // W3DView::lookAt cancels rotate/path/lock, not independent zoom or
        // pitch. Keep their clocks and the stored movement-freeze flag intact.
        self.hooks
            .set_camera_movement_finished(!self.independent_axis_active);
    }
}

impl GameLogic {
    pub fn eva_enabled(&self) -> bool {
        self.feedback.eva_announcements.is_enabled()
    }
    pub fn set_eva_enabled(&mut self, enabled: bool) {
        self.feedback.eva_announcements.set_enabled(enabled);
    }
    #[cfg(any(test, feature = "internal"))]
    pub fn take_eva_requests(&mut self) -> Vec<generals_sim::eva::EvaEvent> {
        self.feedback.eva_announcements.take_requests()
    }

    pub fn try_radar_upgrade_complete(
        &mut self,
        player_id: u32,
        team: Team,
        upgrade_name: &str,
        source_object: Option<ObjectId>,
    ) {
        if !self.is_local_player(player_id) {
            return;
        }
        let pos = source_object
            .and_then(|id| self.objects.get(&id).map(|o| o.get_position()))
            .or_else(|| {
                // Prefer command center / any structure position.
                self.objects
                    .registered_values()
                    .filter(|o| o.team == team && o.is_alive() && o.is_kind_of(KindOf::Structure))
                    .map(|o| o.get_position())
                    .next()
            })
            .unwrap_or(glam::Vec3::ZERO);

        // C++ ProductionUpdate.cpp:891-894: format(fetch("UPGRADE:UpgradeComplete"),
        // fetch(upgrade->getDisplayNameLabel())).
        let upgrade_label = self
            .upgrade_template(upgrade_name)
            .map(|template| template.get_display_name().as_str().to_string())
            .unwrap_or_else(|| upgrade_name.to_string());
        // C++ TheRadar->createEvent(..., RADAR_EVENT_UPGRADE).
        // Host maps upgrade events as Generic radar kind.
        self.queue_radar_label_at(
            "UPGRADE:UpgradeComplete",
            vec![generals_presentation::events::TextArg::Label(upgrade_label)],
            pos,
            radar_notifications::RadarKind::Generic,
        );
        self.host_create_radar_event(
            pos,
            game_engine::common::system::radar::RadarEventType::Upgrade,
        );
        #[cfg(test)] { self.observations.announcements.radar_upgrade_events = self.observations.announcements.radar_upgrade_events.saturating_add(1); }
    }

    pub fn try_eva_upgrade_complete(&mut self, player_id: u32) {
        if !self.is_local_player(player_id) {
            return;
        }
        self.feedback.eva_announcements
            .request(generals_sim::eva::EvaEvent::UpgradeComplete);
        #[cfg(test)] { self.observations.announcements.eva_upgrade_complete = self.observations.announcements.eva_upgrade_complete.saturating_add(1); }
    }

    /// C++ TheEva->setShouldPlay(EVA_GeneralLevelUp) (local player).
    pub fn try_eva_general_level_up(&mut self, player_id: u32) {
        if !self.is_local_player(player_id) {
            return;
        }
        self.feedback.eva_announcements
            .request(generals_sim::eva::EvaEvent::GeneralLevelUp);
        #[cfg(test)] { self.observations.announcements.eva_general_level_up = self.observations.announcements.eva_general_level_up.saturating_add(1); }
    }

    /// Award skill points and fire GeneralLevelUp EVA on rank change.
    pub fn add_player_skill_points(&mut self, player_id: u32, points: i32) -> bool {
        self.add_player_skill_points_with_rank_effects(player_id, points)
    }

    pub fn update_eva_low_power(&mut self) {
        use crate::game_logic::host_ui_presentation::EVA_LOWPOWER_FRAMES_BETWEEN_CHECKS_INI;
        let local_low = self
            .local_player_id()
            .and_then(|id| self.roster.players.get(&id))
            .is_some_and(|p| p.is_alive && !p.has_sufficient_energy_at(self.timing.frame));
        if !local_low {
            self.mission.alerts.eva_low_power_active = false;
            return;
        }
        let edge = !self.mission.alerts.eva_low_power_active;
        self.mission.alerts.eva_low_power_active = true;
        if !edge && self.timing.frame < self.mission.alerts.eva_low_power_next_frame {
            return;
        }
        self.feedback.eva_announcements
            .request(generals_sim::eva::EvaEvent::LowPower);
        self.mission.alerts.eva_low_power = self.mission.alerts.eva_low_power.saturating_add(1);
        // Eva.ini:63-66 LowPower TimeBetweenChecksMS=120000 → 3600 frames;
        // the C++ poll replays every 2 minutes while power stays low.
        self.mission.alerts.eva_low_power_next_frame = self
            .timing.frame
            .saturating_add(EVA_LOWPOWER_FRAMES_BETWEEN_CHECKS_INI);
    }

    /// C++ TheEva->setShouldPlay(EVA_InsufficientFunds) on every failed click.
    /// Replay suppression is leftover Eva.ini TimeBetweenChecksMS, not a host throttle.
    pub fn try_eva_insufficient_funds(&mut self, player_id: u32) {
        let Some(p) = self.roster.players.get(&player_id) else {
            return;
        };
        if !self.is_local_player(player_id) || !p.is_alive {
            return;
        }
        self.feedback.eva_announcements
            .request(generals_sim::eva::EvaEvent::InsufficientFunds);
        self.mission.alerts.eva_insufficient_funds = self.mission.alerts.eva_insufficient_funds.saturating_add(1);
    }

    pub fn eva_low_power_count(&self) -> u32 {
        self.mission.alerts.eva_low_power
    }

    pub fn eva_insufficient_funds_count(&self) -> u32 {
        self.mission.alerts.eva_insufficient_funds
    }

    pub fn eva_base_under_attack_count(&self) -> u32 {
        self.mission.alerts.eva_base_under_attack
    }

    pub fn eva_ally_under_attack_count(&self) -> u32 {
        self.mission.alerts.eva_ally_under_attack
    }

    pub fn try_under_attack_event(&mut self, victim_id: ObjectId) -> bool {
        use crate::game_logic::host_radar_stealth_vision::{
            RADAR_AUDIO_HARVESTER_UNDER_ATTACK, RADAR_AUDIO_STRUCTURE_UNDER_ATTACK,
            RADAR_MSG_HARVESTER_UNDER_ATTACK, RADAR_MSG_STRUCTURE_UNDER_ATTACK,
            RADAR_MSG_UNDER_ATTACK, RADAR_MSG_UNIT_UNDER_ATTACK,
            SPOTTER_TRY_EVENT_FRAMES_BETWEEN_EVENTS,
        };
        let Some(obj) = self.objects.get(&victim_id) else {
            return false;
        };
        if !obj.is_alive() {
            return false;
        }
        let pos = obj.get_position();
        let team = obj.team;
        let team_instance_name = obj.identity.team_instance_name.clone();
        let team_instance_id = obj.identity.team_instance_id;
        let owner_player_id = obj.owner_player_id;
        let is_infantry = obj.is_kind_of(KindOf::Infantry);
        let is_vehicle = obj.is_kind_of(KindOf::Vehicle);
        let is_structure = obj.is_kind_of(KindOf::Structure);
        let is_harvester = obj.is_kind_of(KindOf::Harvester)
            || obj.thing().template.docking.supply_truck_metadata.is_some()
            || (obj
                .thing()
                .template
                .modules
                .receiving_object_definition
                .is_none()
                && {
                    let name_l = obj.identity.template_name.to_ascii_lowercase();
                    name_l.contains("supplytruck")
                        || name_l.contains("supply_truck")
                        || name_l.contains("harvester")
                        || name_l.contains("gatherer")
                        || (name_l.contains("worker") && !name_l.contains("dozer"))
                });
        // C++ Radar.cpp:1194 / Object.cpp:4597 — STRUCTURE + MP_COUNT_FOR_VICTORY.
        // Do not invent an FS-kind union; Black Market / Internet Center carry
        // the authored bit without FS_FACTORY.
        let is_mp_count = is_structure && obj.is_kind_of(KindOf::MpCountForVictory);

        // C++ Radar.cpp:1293-1294 operator-precedence quirk: 250² is not a
        // real distance filter. Same-type UnderAttack pings throttle map-wide
        // for 10s (LOGICFRAMES_PER_SECOND * 10).
        let now = self.timing.frame;
        let frames_between = SPOTTER_TRY_EVENT_FRAMES_BETWEEN_EVENTS;
        let px = pos.x;
        let pz = pos.z;
        for &(frame, _ex, _ez) in &self.mission.alerts.under_attack_event_history {
            if now.saturating_sub(frame) < frames_between {
                return false;
            }
        }
        self.mission.alerts.under_attack_event_history.push((now, px, pz));
        if self.mission.alerts.under_attack_event_history.len() > 64 {
            let drain = self.mission.alerts.under_attack_event_history.len() - 64;
            self.mission.alerts.under_attack_event_history.drain(0..drain);
        }
        #[cfg(test)] { self.observations.announcements.under_attack_events = self.observations.announcements.under_attack_events.saturating_add(1); }

        let (msg_key, audio) = if is_infantry || is_vehicle {
            if is_harvester {
                (
                    RADAR_MSG_HARVESTER_UNDER_ATTACK,
                    RADAR_AUDIO_HARVESTER_UNDER_ATTACK,
                )
            } else {
                (
                    RADAR_MSG_UNIT_UNDER_ATTACK,
                    RADAR_AUDIO_STRUCTURE_UNDER_ATTACK,
                )
            }
        } else if is_structure && is_mp_count {
            (
                RADAR_MSG_STRUCTURE_UNDER_ATTACK,
                RADAR_AUDIO_STRUCTURE_UNDER_ATTACK,
            )
        } else {
            (
                RADAR_MSG_UNDER_ATTACK,
                RADAR_AUDIO_STRUCTURE_UNDER_ATTACK,
            )
        };
        let msg = msg_key;
        self.queue_radar_message_at(msg, pos, radar_notifications::RadarKind::Attack);
        // C++ Radar.cpp:1155 tryEvent(UNDER_ATTACK) — minimap blip + last-event.
        {
            let radar = self.radar_mut();
            let loc = game_engine::common::system::radar::Coord3D {
                x: pos.x,
                y: pos.z,
                z: pos.y,
            };
            let _ = radar.try_event(
                game_engine::common::system::radar::RadarEventType::UnderAttack,
                &loc,
            );
        }
        gamelogic::helpers::TheControlBar::trigger_radar_attack_glow_in(&self.services.world_services);
        self.queue_audio_event(
            AudioEventRequest::new(audio)
                .with_object(victim_id)
                .with_position(pos)
                .with_priority(165),
        );

        if is_structure && is_mp_count {
            // C++ Radar.cpp:1197-1200:
            // controllingPlayer->isLocalPlayer → BaseUnderAttack
            // else getLocalPlayer()->getRelationship(obj->getTeam()) == ALLIES
            // → AllyUnderAttack. Faction Team / alliance_team is not a proxy.
            // C++ Radar.cpp classifies BaseUnderAttack through the exact
            // controlling Player's isLocalPlayer() identity. Defeat changes
            // activity, not the selected local Player pointer, so do not
            // discard an explicitly admitted owner because it is inactive.
            let owner_id = owner_player_id
                .filter(|id| self.roster.players.contains_key(id))
                .or_else(|| self.unique_player_id_for_team(team));
            let local_owns = owner_id.is_some_and(|id| self.is_local_player(id));
            let local_ally = !local_owns
                && owner_id.is_some_and(|oid| {
                    self.local_player_id().is_some_and(|local_id| {
                        self.roster.players
                            .get(&local_id)
                            .and_then(|player| {
                                Self::team_id_for_relationship(
                                    &self.team_factory,
                                    team_instance_id,
                                    &team_instance_name,
                                )
                                .and_then(|id| player.team_relationship_override(id))
                            })
                            .unwrap_or_else(|| self.player_relationship(local_id, oid))
                            == game_engine::common::game_common::Relationship::Allies
                    })
                });

            if local_owns {
                self.feedback.eva_announcements
                    .request(generals_sim::eva::EvaEvent::BaseUnderAttack);
                self.mission.alerts.eva_base_under_attack = self.mission.alerts.eva_base_under_attack.saturating_add(1);
            } else if local_ally {
                self.feedback.eva_announcements
                    .request(generals_sim::eva::EvaEvent::AllyUnderAttack);
                self.mission.alerts.eva_ally_under_attack = self.mission.alerts.eva_ally_under_attack.saturating_add(1);
            }
        }

        true
    }

    /// C++ Object.cpp:1846-1854 before TheRadar->tryUnderAttackEvent.
    /// Radar.cpp tryUnderAttackEvent itself has no ownership gate.
    pub fn try_under_attack_from_damage(&mut self, victim_id: ObjectId) -> bool {
        if !self.object_qualifies_for_under_attack(victim_id) {
            return false;
        }
        self.try_under_attack_event(victim_id)
    }

    fn object_qualifies_for_under_attack(&self, victim_id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&victim_id) else {
            return false;
        };
        if !obj.is_alive() {
            return false;
        }
        // C++ getControllingPlayer() == ThePlayerList->getLocalPlayer().
        if !self.is_object_locally_controlled(victim_id) {
            return false;
        }
        // C++ damageType != PENALTY && != HEALING.
        if matches!(
            obj.active_body_ledger.last_damage_fx_done,
            Some(crate::game_logic::combat::DamageType::Penalty)
                | Some(crate::game_logic::combat::DamageType::Healing)
        ) {
            return false;
        }
        // C++ !BitTest(sourcePlayerMask, victim controller mask).
        // Prefer the captured impact mask (projectile controller) over a
        // rewritten last_damage_source owner (launcher after Weapon.cpp:1457).
        let victim_owner = self.player_owner_for_host_object(obj);
        if let Some(victim_pid) = victim_owner {
            let victim_mask = 1u32 << victim_pid.min(31);
            if obj.condition.damage.last_damage_source_player_mask != 0 {
                if (obj.condition.damage.last_damage_source_player_mask & victim_mask) != 0 {
                    return false;
                }
            } else if let Some(src_id) = obj.condition.damage.last_damage_source
                && let Some(src) = self.objects.get(&src_id)
                && self.player_owner_for_host_object(src) == Some(victim_pid)
            {
                return false;
            }
        }
        // C++ m_radarData != NULL — live NotOnRadar never gets radar data.
        obj.thing().template.vision.radar_priority != 1
    }

    #[cfg(test)]
    pub fn try_eva_on_local_object_death(
        &mut self,
        victim_id: ObjectId,
        _victim_team: crate::game_logic::Team,
        is_structure: bool,
        is_infantry: bool,
        is_vehicle: bool,
        is_mp_count_for_victory: bool,
        death_pos: glam::Vec3,
        _killer: Option<crate::game_logic::Team>,
    ) {
        // C++ Object::isLocallyControlled — controlling player == local, not faction Team.
        if !self.is_object_locally_controlled(victim_id) {
            return;
        }
        // C++ selfInflicted = (damageInfo->in.m_sourceID == getID()).
        let self_inflicted = self
            .objects
            .get(&victim_id)
            .and_then(|o| o.condition.damage.last_damage_source)
            == Some(victim_id);
        if self_inflicted {
            return;
        }

        // C++ Object.cpp:4597 — STRUCTURE + KINDOF_MP_COUNT_FOR_VICTORY.
        let is_mp_count_for_victory = self
            .objects
            .get(&victim_id)
            .map(|o| o.is_kind_of(KindOf::MpCountForVictory))
            .unwrap_or(is_mp_count_for_victory);
        if is_structure && is_mp_count_for_victory {
            self.feedback.eva_announcements
                .request(generals_sim::eva::EvaEvent::BuildingLost);
            self.special_ops.unit_abilities.saboteur.record_eva_building_lost();
        } else if is_infantry || is_vehicle {
            self.feedback.eva_announcements
                .request(generals_sim::eva::EvaEvent::UnitLost);
            self.special_ops.unit_abilities.saboteur.record_eva_unit_lost();
            // C++ TheRadar->tryEvent(RADAR_EVENT_FAKE, pos) — spacebar jump, no text.
            {
                let radar = self.radar_mut();
                let loc = game_engine::common::system::radar::Coord3D {
                    x: death_pos.x,
                    y: death_pos.z,
                    z: death_pos.y,
                };
                let _ = radar.try_event(
                    game_engine::common::system::radar::RadarEventType::Fake,
                    &loc,
                );
            }
        }
    }

    pub fn try_eva_vehicle_stolen(&mut self, victim_id: ObjectId) {
        if !self.is_object_locally_controlled(victim_id) {
            return;
        }
        self.feedback.eva_announcements
            .request(generals_sim::eva::EvaEvent::VehicleStolen);
        self.weapons.bombs.car_bomb.record_eva_vehicle_stolen();
    }

    pub fn try_eva_building_being_stolen(&mut self, victim_id: ObjectId) {
        if !self.is_object_locally_controlled(victim_id) {
            return;
        }
        self.feedback.eva_announcements
            .request(generals_sim::eva::EvaEvent::BuildingBeingStolen);
        self.special_ops.unit_abilities.hero_abilities.record_eva_building_being_stolen();
    }

    /// C++ TheEva->setShouldPlay(EVA_BuildingStolen) when capture completes.
    pub fn try_eva_building_stolen(&mut self, victim_id: ObjectId) {
        if !self.is_object_locally_controlled(victim_id) {
            return;
        }
        self.feedback.eva_announcements
            .request(generals_sim::eva::EvaEvent::BuildingStolen);
        self.special_ops.unit_abilities.hero_abilities.record_eva_building_stolen();
    }

    pub fn try_eva_building_sabotaged(&mut self, victim_id: ObjectId) {
        if !self.is_object_locally_controlled(victim_id) {
            return;
        }
        self.feedback.eva_announcements
            .request(generals_sim::eva::EvaEvent::BuildingSabotaged);
        self.special_ops.unit_abilities.saboteur.record_eva_building_sabotaged();
    }

    /// C++ TheEva->setShouldPlay(EVA_CashStolen) when local supply center is robbed.
    pub fn try_eva_cash_stolen(&mut self, victim_id: ObjectId) {
        if !self.is_object_locally_controlled(victim_id) {
            return;
        }
        self.feedback.eva_announcements
            .request(generals_sim::eva::EvaEvent::CashStolen);
        self.special_ops.unit_abilities.saboteur.record_eva_cash_stolen();
    }

    pub fn try_infiltration_event(&mut self, victim_id: ObjectId) {
        let Some(obj) = self.objects.get(&victim_id) else {
            return;
        };
        if !obj.is_alive() {
            return;
        }
        let victim_team = obj.team;
        let pos = obj.get_position();
        // C++ Radar.cpp:1243 — only the local victim is warned.
        let local_victim = self
            .local_player_id()
            .and_then(|id| self.roster.players.get(&id))
            .is_some_and(|p| p.team == victim_team);
        if !local_victim {
            return;
        }
        let msg = "RADAR:Infiltration";
        self.queue_radar_message_at(msg, pos, radar_notifications::RadarKind::Attack);
        {
            let radar = self.radar_mut();
            let loc = game_engine::common::system::radar::Coord3D {
                x: pos.x,
                y: pos.z,
                z: pos.y,
            };
            radar.create_event(
                &loc,
                game_engine::common::system::radar::RadarEventType::Infiltration,
                4.0,
            );
        }
        self.queue_audio_event(
            AudioEventRequest::new(
                crate::game_logic::host_radar_stealth_vision::RADAR_INFILTRATION_AUDIO,
            )
            .with_object(victim_id)
            .with_position(pos)
            .with_priority(175),
        );
        self.special_ops.unit_abilities.saboteur.record_infiltration_event();
    }

    pub fn queue_radar_message_for_team<S: Into<String>>(&mut self, team: Team, message: S) {
        if let Some(position) = self.command_center_position(team) {
            self.queue_radar_message_at(message, position, radar_notifications::RadarKind::Generic);
        } else {
            self.queue_radar_message(message);
        }
    }

    /// Request placement highlighting for an actual beacon object.
    pub fn note_beacon_placed(&mut self, position: Vec3) {
        self.mission.beacons.recent_beacons.push(position);
    }

    /// Replays can carry a position-only beacon event without a game object.
    #[cfg(test)]
    pub(crate) fn note_replay_beacon(&mut self, position: Vec3) {
        const MATCH: f32 = 3.0;
        self.mission.beacons.replay_beacons
            .retain(|p| (*p - position).length() > MATCH);
        self.mission.beacons.replay_beacons.push(position);
        self.note_beacon_placed(position);
    }

    pub(crate) fn remove_replay_beacon_at(&mut self, position: Vec3) {
        const MATCH: f32 = 3.0;
        if let Some(index) = self
            .mission.beacons.replay_beacons
            .iter()
            .position(|p| (*p - position).length() <= MATCH)
        {
            self.mission.beacons.replay_beacons.remove(index);
        }
    }

    pub(crate) fn replay_beacons(&self) -> &[Vec3] {
        &self.mission.beacons.replay_beacons
    }

    pub fn last_radar_event_position(&self) -> Option<Vec3> {
        self.mission.alerts.last_radar_event.as_ref().map(|entry| entry.position)
    }

    #[cfg(test)]
    pub fn request_camera_focus(&mut self, position: Vec3) {
        if let Err(error) = self.request_camera_focus_with_effects(
            position,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        ) {
            log::error!("camera LookAt admission: {error}");
        }
    }
    pub(crate) fn request_camera_focus_with_effects(
        &mut self,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if !position.is_finite() {
            return Err(generals_sim::GameLogicError::Configuration(
                "nonfinite receiving LookAt".into(),
            ));
        }
        self.with_current_camera_sampler(effects, |world, sample| {
            let owner = std::sync::Arc::clone(world.services.world_services.terrain());
            let terrain = owner
                .read()
                .map_err(|_| "receiving LookAt terrain poisoned")?;
            let bounds = Self::camera_bounds_for_terrain(terrain.geometry());
            world.cancel_scripted_camera_from_player_look_at();
            let position = world
                .view.session_view
                .receiving_look_at_with_sampler(position, bounds, terrain.height_map(), sample)?;
            world.view.session_view.pending_focus_previous_target = None;
            world.mission.script_view.pending_camera_focus = Some(position);
            Ok(())
        })
        .map_err(generals_sim::GameLogicError::Configuration)
    }

    /// Source waypoint movement saves the old logical View position before
    /// changing it. Preserve origin with the pending focus, including completion.
    #[cfg(test)]
    pub(crate) fn request_path_camera_focus(&mut self, position: Vec3) {
        let previous = self.view.session_view.target;
        self.request_camera_focus(position);
        self.view.session_view.pending_focus_previous_target = Some(previous);
    }

    /// C++ `W3DView::setAngle`/`setPitch`/`setZoom`/`setHeightAboveGround`:
    /// drop the in-flight scripted path so player input is not overwritten.
    pub fn cancel_scripted_camera_from_player_set(&mut self) {
        // Live native callers are setAngle/setHeightAboveGround/setZoom.
        // Source setPitch has distinct arrival semantics and uses no such caller.
        self.view.session_view.scripted.path_arrived = false;
        self.clear_in_flight_scripted_camera_move();
        // Cancel requests that have not yet reached presentation admission,
        // as well as the already installed motion below.
        self.mission.script_view.pending_camera_rotate = None;
        self.mission.script_view.pending_camera_zoom = None;
        self.mission.script_view.pending_camera_pitch = None;
        self.mission.script_view.pending_camera_zoom_reset = false;
        self.mission.script_view.pending_camera_zoom_reset_duration = 0.0;
        self.mission.script_view.pending_camera_zoom_reset_ease_in = 0.0;
        self.mission.script_view.pending_camera_zoom_reset_ease_out = 0.0;
        self.clear_script_camera_orientation_remaining();
    }

    /// C++ `W3DView::lookAt`: drop rotate + waypoint path + scripted lock.
    pub fn cancel_scripted_camera_from_player_look_at(&mut self) {
        self.view.session_view.camera.rotation_registers.finish();
        self.player_camera_look_at_cancellation().cancel();
    }

    /// C++ scrollBy clears only m_doingRotateCamera. Retain its source timing
    /// data, independent axes, waypoint path, follow and stored freeze flag.
    pub fn cancel_scripted_camera_from_player_scroll(&mut self) {
        self.view.session_view.camera.rotation_registers.finish();
    }

    pub(crate) fn player_camera_look_at_cancellation(
        &mut self,
    ) -> PlayerCameraLookAtCancellation<'_> {
        PlayerCameraLookAtCancellation {
            motion: &mut self.view.session_view.scripted.motion,
            path_arrived: &mut self.view.session_view.scripted.path_arrived,
            look_toward: &mut self.mission.script_view.pending_camera_look_toward,
            focus: &mut self.mission.script_view.pending_camera_focus,
            focus_origin: &mut self.view.session_view.pending_focus_previous_target,
            rotate: &mut self.mission.script_view.pending_camera_rotate,
            independent_axis_active: self.view.session_view.camera.camera_zoom_target.is_some()
                || self.view.session_view.camera.camera_pitch_target.is_some(),
            hooks: &self.scenario.scripting.mission_scripts,
        }
    }

    /// Split the receiving world once; the renderer never borrows GameLogic.
    #[cfg(all(test, feature = "game_client"))]
    pub(crate) fn split_filter_camera_owner(
        &mut self,
    ) -> (
        &mut game_client::display::view_filter::ViewFilterState,
        &mut Vec3,
        Vec3,
        PlayerCameraLookAtCancellation<'_>,
        &mut crate::presentation_frame::camera::SessionCamera,
    ) {
        (
            &mut self.view.session_view.filter,
            &mut self.view.session_view.target,
            self.view.session_view.impulse.offset,
            PlayerCameraLookAtCancellation {
                motion: &mut self.view.session_view.scripted.motion,
                path_arrived: &mut self.view.session_view.scripted.path_arrived,
                look_toward: &mut self.mission.script_view.pending_camera_look_toward,
                focus: &mut self.mission.script_view.pending_camera_focus,
                focus_origin: &mut self.view.session_view.pending_focus_previous_target,
                rotate: &mut self.mission.script_view.pending_camera_rotate,
                independent_axis_active: self.view.session_view.camera.camera_zoom_target.is_some()
                    || self.view.session_view.camera.camera_pitch_target.is_some(),
                hooks: &self.scenario.scripting.mission_scripts,
            },
            &mut self.view.session_view.camera,
        )
    }

    /// C++ player `TheTacticalView->lookAt`: cancel then queue the snap.
    pub(crate) fn request_player_camera_look_at_with_effects(
        &mut self,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.cancel_scripted_camera_from_player_look_at();
        self.request_camera_focus_with_effects(position, effects)
    }

    fn clear_in_flight_scripted_camera_move(&mut self) {
        self.view.session_view.scripted.motion.active = false;
        self.mission.script_view.pending_camera_look_toward = None;
        self.mission.script_view.pending_camera_focus = None;
        self.view.session_view.pending_focus_previous_target = None;
        self.scenario.scripting.mission_scripts.set_camera_movement_finished(true);
    }

    pub(in super::super) fn selected_objects_center_for_local_player(&self) -> Option<Vec3> {
        let local_player_id = self.local_player_id()?;
        let player = self.roster.players.get(&local_player_id)?;
        if player.selected_objects.is_empty() {
            return None;
        }

        let mut count = 0usize;
        let mut sum = Vec3::ZERO;
        for object_id in &player.selected_objects {
            let Some(obj) = self.objects.get(object_id) else {
                continue;
            };
            if !obj.is_alive() {
                continue;
            }
            sum += obj.get_position();
            count += 1;
        }

        if count == 0 {
            None
        } else {
            Some(sum / count as f32)
        }
    }

    pub(in super::super) fn local_player_camera_home_position(&self) -> Option<Vec3> {
        let local_player_id = self.local_player_id()?;
        let team = self.roster.players.get(&local_player_id)?.team;
        self.command_center_position(team)
            .or_else(|| self.team_base_position(team))
    }

    pub fn peek_pending_screen_shakes(
        &self,
    ) -> &[crate::game_logic::mission_scripts::ScreenShakeRequest] {
        &self.mission.script_view.pending_screen_shakes
    }

    pub fn peek_script_skybox_enabled(&self) -> bool {
        self.mission.script_hud.script_skybox_enabled
    }

    pub fn peek_script_superweapon_display_enabled(&self) -> bool {
        self.mission.script_hud.script_superweapon_display_enabled
    }

    pub fn peek_script_named_timer_display_shown(&self) -> bool {
        self.mission.script_hud.script_named_timer_display_shown
    }

    pub fn peek_script_superweapon_hidden_objects(
        &self,
    ) -> &std::collections::HashSet<crate::game_logic::ObjectId> {
        &self.mission.script_hud.script_superweapon_hidden_objects
    }

    #[cfg(test)]
    pub fn queue_pending_screen_shake(&mut self, intensity: i32) {
        self.mission.script_view.pending_screen_shakes
            .push(crate::game_logic::mission_scripts::ScreenShakeRequest { intensity });
    }

    #[cfg(test)]
    pub fn set_script_skybox_enabled_for_test(&mut self, enabled: bool) {
        self.mission.script_hud.script_skybox_enabled = enabled;
    }

    #[cfg(test)]
    pub fn set_script_superweapon_display_enabled_for_test(&mut self, enabled: bool) {
        self.mission.script_hud.script_superweapon_display_enabled = enabled;
    }

    #[cfg(test)]
    pub fn set_script_named_timer_display_shown_for_test(&mut self, shown: bool) {
        self.mission.script_hud.script_named_timer_display_shown = shown;
    }

    #[cfg(test)]
    pub fn hide_script_superweapon_object_for_test(
        &mut self,
        object_id: crate::game_logic::ObjectId,
    ) {
        self.mission.script_hud.script_superweapon_hidden_objects.insert(object_id);
    }

    pub fn peek_pending_camera_zoom(
        &self,
    ) -> Option<&crate::game_logic::mission_scripts::CameraZoomRequest> {
        self.mission.script_view.pending_camera_zoom.as_ref()
    }

    pub fn peek_pending_camera_zoom_reset(&self) -> bool {
        self.mission.script_view.pending_camera_zoom_reset
    }

    pub fn peek_pending_camera_zoom_reset_duration(&self) -> f32 {
        self.mission.script_view.pending_camera_zoom_reset_duration
    }

    pub fn peek_pending_camera_zoom_reset_ease(&self) -> (f32, f32) {
        (
            self.mission.script_view.pending_camera_zoom_reset_ease_in,
            self.mission.script_view.pending_camera_zoom_reset_ease_out,
        )
    }

    pub fn peek_pending_camera_pitch(
        &self,
    ) -> Option<&crate::game_logic::mission_scripts::CameraPitchRequest> {
        self.mission.script_view.pending_camera_pitch.as_ref()
    }

    pub fn peek_pending_camera_rotate(
        &self,
    ) -> Option<&crate::game_logic::mission_scripts::CameraRotateRequest> {
        self.mission.script_view.pending_camera_rotate.as_ref()
    }

    pub fn peek_pending_camera_look_toward(
        &self,
    ) -> Option<&crate::game_logic::mission_scripts::CameraLookTowardWaypointRequest> {
        self.mission.script_view.pending_camera_look_toward.as_ref()
    }

    #[cfg(test)]
    pub fn set_pending_camera_look_toward_reverse_rotation(&mut self, reverse: bool) {
        if let Some(req) = self.mission.script_view.pending_camera_look_toward.as_mut() {
            req.reverse_rotation = reverse;
        }
    }

    pub fn peek_pending_camera_slave_enable(
        &self,
    ) -> Option<&crate::game_logic::mission_scripts::CameraSlaveModeRequest> {
        self.mission.script_view.pending_camera_slave_mode_enable.as_ref()
    }

    pub fn peek_pending_camera_slave_disable(&self) -> bool {
        self.mission.script_view.pending_camera_slave_mode_disable
    }

    pub fn peek_script_named_timers(&self) -> &std::collections::HashMap<String, (String, bool)> {
        &self.mission.script_hud.script_named_timers
    }

    pub fn peek_script_cameo_flash_count(&self) -> &std::collections::HashMap<String, i32> {
        &self.mission.script_hud.script_cameo_flash_count
    }

    #[cfg(test)]
    pub fn queue_pending_camera_zoom(&mut self, zoom: f32, duration_seconds: f32) {
        self.mission.script_view.pending_camera_zoom = Some(crate::game_logic::mission_scripts::CameraZoomRequest {
            zoom,
            duration_seconds,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    }

    #[cfg(test)]
    pub fn queue_pending_camera_zoom_reset(&mut self) {
        self.mission.script_view.pending_camera_zoom_reset = true;
        self.mission.script_view.pending_camera_zoom_reset_duration = 0.0;
        self.mission.script_view.pending_camera_zoom_reset_ease_in = 0.0;
        self.mission.script_view.pending_camera_zoom_reset_ease_out = 0.0;
    }

    #[cfg(test)]
    pub fn queue_pending_camera_pitch(&mut self, pitch: f32, duration_seconds: f32) {
        self.mission.script_view.pending_camera_pitch = Some(crate::game_logic::mission_scripts::CameraPitchRequest {
            pitch,
            duration_seconds,
            ease_in_seconds: 0.0,
            ease_out_seconds: 0.0,
        });
    }

    #[cfg(test)]
    pub fn queue_pending_camera_rotate(&mut self, rotations: f32, duration_seconds: f32) {
        self.mission.script_view.pending_camera_rotate =
            Some(crate::game_logic::mission_scripts::CameraRotateRequest {
                rotations,
                duration_seconds,
                ease_in_seconds: 0.0,
                ease_out_seconds: 0.0,
            });
    }

    #[cfg(test)]
    pub fn queue_pending_camera_look_toward(&mut self, position: Vec3, duration_seconds: f32) {
        self.mission.script_view.pending_camera_look_toward = Some(
            crate::game_logic::mission_scripts::CameraLookTowardWaypointRequest {
                position,
                duration_seconds,
                ease_in_seconds: 0.0,
                ease_out_seconds: 0.0,
                reverse_rotation: false,
            },
        );
    }

    #[cfg(test)]
    pub fn queue_pending_camera_slave_enable(
        &mut self,
        thing_template_name: impl Into<String>,
        bone_name: impl Into<String>,
    ) {
        let mode = crate::game_logic::mission_scripts::CameraSlaveModeRequest {
            thing_template_name: thing_template_name.into(),
            bone_name: bone_name.into(),
        };
        self.view.session_view.camera.camera_slave_mode = Some(mode.clone());
        self.mission.script_view.pending_camera_slave_mode_enable = Some(mode);
        self.mission.script_view.pending_camera_slave_mode_disable = false;
    }
    #[cfg(test)]
    pub fn queue_pending_camera_slave_disable(&mut self) {
        self.view.session_view.camera.camera_slave_mode = None;
        self.mission.script_view.pending_camera_slave_mode_disable = true;
        self.mission.script_view.pending_camera_slave_mode_enable = None;
    }

    #[cfg(test)]
    pub fn upsert_script_named_timer(
        &mut self,
        name: impl Into<String>,
        text: impl Into<String>,
        countdown: bool,
    ) {
        self.mission.script_hud.script_named_timers
            .insert(name.into(), (text.into(), countdown));
    }

    pub fn restore_script_named_timers(
        &mut self,
        timers: impl IntoIterator<Item = (String, String, bool)>,
    ) {
        self.mission.script_hud.script_named_timers = timers
            .into_iter()
            .map(|(name, text, countdown)| (name, (text, countdown)))
            .collect();
    }

    pub fn restore_script_named_timer_display_shown(&mut self, shown: bool) {
        self.mission.script_hud.script_named_timer_display_shown = shown;
    }

    pub fn restore_script_superweapon_display_enabled(&mut self, enabled: bool) {
        self.mission.script_hud.script_superweapon_display_enabled = enabled;
    }

    pub fn restore_script_superweapon_hidden_objects(
        &mut self,
        ids: impl IntoIterator<Item = crate::game_logic::ObjectId>,
    ) {
        self.mission.script_hud.script_superweapon_hidden_objects = ids.into_iter().collect();
    }

    pub fn restore_radar_script_state(&mut self, enabled: bool, forced: bool) {
        self.mission.cinematics.radar_enabled = enabled;
        self.mission.cinematics.radar_forced = forced;
    }

    pub fn restore_script_actives(&mut self, entries: &[(String, bool, bool)]) {
        for (name, is_group, active) in entries {
            for list in &mut self.scenario.scripting.loaded_script_lists {
                if *is_group {
                    let mut group = list.first_group.as_mut();
                    while let Some(node) = group {
                        if node.get_name() == name {
                            node.set_active(*active);
                            break;
                        }
                        group = node.next_group.as_mut();
                    }
                } else {
                    let mut script = list.first_script.as_mut();
                    while let Some(node) = script {
                        if node.get_name() == name {
                            node.set_active(*active);
                            break;
                        }
                        script = node.next_script.as_mut();
                    }
                    let mut group = list.first_group.as_mut();
                    while let Some(node) = group {
                        let mut inner = node.first_script.as_mut();
                        while let Some(script_node) = inner {
                            if script_node.get_name() == name {
                                script_node.set_active(*active);
                                break;
                            }
                            inner = script_node.next_script.as_mut();
                        }
                        group = node.next_group.as_mut();
                    }
                }
            }
        }
    }

    #[cfg(test)]
    pub fn set_script_cameo_flash(&mut self, button: impl Into<String>, flash_count: i32) {
        let button = button.into();
        let script_actions = gamelogic::helpers::ClientVisualHandle::new(std::sync::Arc::clone(
            &self.services.world_services,
        ))
        .script_action_port();
        script_actions.queue_cameo_flash(&button, flash_count);
        self.mission.script_hud.script_cameo_flash_count.insert(button, flash_count);
    }

    pub fn peek_pending_camera_focus(&self) -> Option<Vec3> {
        self.mission.script_view.pending_camera_focus
    }

    pub fn peek_pending_script_fps_limit(&self) -> Option<i32> {
        self.mission.script_view.pending_script_fps_limit
    }

    pub fn peek_pending_camera_bw_mode(
        &self,
    ) -> Option<&crate::game_logic::mission_scripts::CameraBwModeRequest> {
        self.mission.script_view.pending_camera_bw_mode.as_ref()
    }

    pub fn peek_pending_camera_add_shakers(
        &self,
    ) -> &[crate::game_logic::mission_scripts::CameraAddShakerRequest] {
        &self.mission.script_view.pending_camera_add_shakers
    }

    pub fn peek_pending_camera_motion_blur(&self) -> &[CameraMotionBlurRequest] {
        &self.mission.script_view.pending_camera_motion_blur
    }

    pub fn peek_pending_camera_motion_blur_count(&self) -> usize {
        self.mission.script_view.pending_camera_motion_blur.len()
    }

    #[cfg(test)]
    pub fn queue_pending_camera_focus(&mut self, pos: Vec3) {
        self.view.session_view.pending_focus_previous_target = None;
        self.mission.script_view.pending_camera_focus = Some(pos);
    }

    pub fn native_view_guardband(&self) -> [f32; 2] {
        self.mission.script_view.native_view_guardband
    }

    pub fn queue_pending_view_guardband(&mut self, x_bias: f32, y_bias: f32) {
        self.mission.script_view.native_view_guardband = [x_bias, y_bias];
        self.mission.script_view.pending_view_guardband =
            Some(crate::game_logic::mission_scripts::ViewGuardbandRequest { x_bias, y_bias });
    }

    #[cfg(test)]
    pub fn queue_pending_script_fps_limit(&mut self, fps: i32) {
        self.mission.script_view.pending_script_fps_limit = Some(fps);
    }

    #[cfg(test)]
    pub fn queue_pending_camera_bw_mode(&mut self, enabled: bool, frames: i32) {
        self.mission.script_view.pending_camera_bw_mode =
            Some(crate::game_logic::mission_scripts::CameraBwModeRequest { enabled, frames });
    }

    #[cfg(test)]
    pub fn queue_pending_camera_shaker(
        &mut self,
        position: Vec3,
        amplitude: f32,
        duration_seconds: f32,
        radius: f32,
    ) {
        self.mission.script_view.pending_camera_add_shakers.push(
            crate::game_logic::mission_scripts::CameraAddShakerRequest {
                position,
                amplitude,
                duration_seconds,
                radius,
            },
        );
    }

    pub fn set_script_time_frozen_for_test(&mut self, frozen: bool) {
        self.mission.script_view.script_time_frozen_by_script = frozen;
    }

    #[cfg(test)]
    pub fn take_camera_focus_request(&mut self) -> Option<Vec3> {
        self.view.session_view.pending_focus_previous_target = None;
        self.mission.script_view.pending_camera_focus.take()
    }

    pub fn script_default_camera_pitch(&self) -> f32 {
        self.view.session_view.scripted.script_default_camera_pitch
    }

    pub fn script_default_camera_max_height(&self) -> f32 {
        self.view.session_view.scripted.script_default_camera_max_height
    }

    pub fn visual_speed_multiplier(&self) -> f32 {
        self.mission.script_view.visual_speed_multiplier
    }

    pub fn is_script_camera_time_frozen(&self) -> bool {
        // C++ GameLogic.cpp3603 observes one View-owned freeze flag. Older
        // path continuation records also carry per-request metadata, but that
        // cannot re-arm the View after rotation/path completion cleared it.
        self.view.session_view.scripted.script_camera_freeze_time && !self.camera_movement_finished()
    }

    pub fn take_camera_zoom_reset(&mut self) -> bool {
        self.mission.script_view.pending_camera_zoom_reset_duration = 0.0;
        self.mission.script_view.pending_camera_zoom_reset_ease_in = 0.0;
        self.mission.script_view.pending_camera_zoom_reset_ease_out = 0.0;
        std::mem::take(&mut self.mission.script_view.pending_camera_zoom_reset)
    }

    #[cfg(test)]
    pub fn take_camera_rotate_request(&mut self) -> Option<CameraRotateRequest> {
        self.mission.script_view.pending_camera_rotate.take()
    }

    #[cfg(test)]
    pub fn take_camera_look_toward_request(&mut self) -> Option<CameraLookTowardWaypointRequest> {
        self.mission.script_view.pending_camera_look_toward.take()
    }

    #[cfg(test)]
    pub fn take_camera_slave_mode_enable_request(&mut self) -> Option<CameraSlaveModeRequest> {
        self.mission.script_view.pending_camera_slave_mode_enable.take()
    }

    #[cfg(test)]
    pub fn take_camera_slave_mode_disable_request(&mut self) -> bool {
        std::mem::take(&mut self.mission.script_view.pending_camera_slave_mode_disable)
    }

    #[cfg(test)]
    pub fn take_screen_shake_requests(&mut self) -> Vec<ScreenShakeRequest> {
        std::mem::take(&mut self.mission.script_view.pending_screen_shakes)
    }

    #[cfg(test)]
    pub fn take_camera_add_shaker_requests(&mut self) -> Vec<CameraAddShakerRequest> {
        std::mem::take(&mut self.mission.script_view.pending_camera_add_shakers)
    }

    pub fn take_popup_message_requests(&mut self) -> Vec<ScriptPopupMessageRequest> {
        std::mem::take(&mut self.mission.script_view.pending_popup_messages)
    }

    #[cfg(test)]
    pub fn take_view_guardband_request(&mut self) -> Option<ViewGuardbandRequest> {
        self.mission.script_view.pending_view_guardband.take()
    }

    #[cfg(test)]
    pub fn take_camera_bw_mode_request(&mut self) -> Option<CameraBwModeRequest> {
        self.mission.script_view.pending_camera_bw_mode.take()
    }

    #[cfg(test)]
    pub fn take_camera_motion_blur_requests(&mut self) -> Vec<CameraMotionBlurRequest> {
        std::mem::take(&mut self.mission.script_view.pending_camera_motion_blur)
    }

    #[cfg(test)]
    pub fn queue_pending_movie(&mut self, name: impl Into<String>) {
        self.mission.cinematics.pending_movie = Some(name.into());
    }

    #[cfg(test)]
    pub fn queue_pending_radar_movie(&mut self, name: impl Into<String>) {
        self.mission.cinematics.pending_radar_movie = Some(name.into());
    }

    #[cfg(test)]
    pub fn queue_pending_music_stop(&mut self) {
        self.mission.cinematics.pending_music_stop = true;
    }

    #[cfg(test)]
    pub fn queue_pending_popup_message(&mut self, message: impl Into<String>) {
        // Presentation retains the one currently active C++ popup, never an
        // historical list of already-replaced dialogs.
        self.mission.script_view.pending_popup_messages.clear();
        self.mission.script_view.pending_popup_messages.push(
            crate::game_logic::mission_scripts::ScriptPopupMessageRequest {
                message: message.into(),
                x_percent: 50,
                y_percent: 50,
                width: 40,
                pause: false,
                pause_music: false,
                // This direct presentation-test helper does not create a
                // live GameClient popup, so it deliberately has no host ACK
                // identity. Script hooks assign nonzero identities instead.
                popup_generation: 0,
            },
        );
    }

    /// Opaque identity of the one Main-retained popup, if it was emitted by a
    /// live mission-script hook.  Zero is intentionally not acknowledgeable.
    pub(crate) fn active_popup_message_generation(&self) -> Option<usize> {
        self.mission.script_view.pending_popup_messages
            .last()
            .and_then(|popup| (popup.popup_generation != 0).then_some(popup.popup_generation))
    }

    pub fn peek_pending_movie(&self) -> Option<&str> {
        self.mission.cinematics.pending_movie.as_deref()
    }

    pub fn peek_pending_radar_movie(&self) -> Option<&str> {
        self.mission.cinematics.pending_radar_movie.as_deref()
    }

    /// Consume pending script movie (after presentation freeze/apply).
    pub fn take_pending_movie(&mut self) -> Option<String> {
        self.mission.cinematics.pending_movie.take()
    }

    /// Consume pending radar movie (after presentation freeze/apply).
    pub fn take_pending_radar_movie(&mut self) -> Option<String> {
        self.mission.cinematics.pending_radar_movie.take()
    }

    pub fn peek_pending_music_stop(&self) -> bool {
        self.mission.cinematics.pending_music_stop
    }

    pub fn peek_pending_popup_messages(
        &self,
    ) -> &[crate::game_logic::mission_scripts::ScriptPopupMessageRequest] {
        &self.mission.script_view.pending_popup_messages
    }

    #[cfg(test)]
    pub fn take_music_stop_request(&mut self) -> bool {
        std::mem::take(&mut self.mission.cinematics.pending_music_stop)
    }

    #[cfg(test)]
    pub fn take_script_fps_limit_request(&mut self) -> Option<i32> {
        self.mission.script_view.pending_script_fps_limit.take()
    }

    pub fn is_script_time_frozen(&self) -> bool {
        self.mission.script_view.script_time_frozen_by_script
    }

    pub fn is_time_frozen_for_simulation(&self) -> bool {
        self.is_script_time_frozen() || self.is_script_camera_time_frozen()
    }

    pub fn set_camera_follow_object(&mut self, id: Option<ObjectId>) {
        self.view.session_view.set_camera_follow(id);
    }
    pub fn set_camera_tether_object(&mut self, id: ObjectId, snap_to_unit: bool, play: f32) {
        self.view.session_view.set_camera_tether(id, snap_to_unit, play);
    }

    pub fn peek_camera_tether_play(&self) -> Option<f32> {
        self.view.session_view.scripted.camera_tether_play
    }

    pub fn camera_follow_object_id(&self) -> Option<ObjectId> {
        self.view.session_view.scripted.camera_follow_target
    }

    /// Peek camera-follow world position without clearing the follow target.
    /// Used to freeze presentation each frame.
    pub fn peek_camera_follow_target_position(&self) -> Option<Vec3> {
        let target = self.view.session_view.scripted.camera_follow_target?;
        let obj = self.objects.get(&target)?;
        if !obj.is_alive() {
            return None;
        }
        Some(obj.get_position())
    }

    pub(in super::super) fn execute_command_with_effects(
        &mut self,
        command: crate::command_system::GameCommand,
        mut ui: crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let command_type = command.command_type.clone();
        let accepted_gather_metadata = match &command.command_type {
            crate::command_system::CommandType::Gather { target_id } => Some((
                command.command_id,
                command.timestamp,
                command.player_id,
                *target_id,
            )),
            _ => None,
        };
        let mut executor = crate::command_executor::CommandExecutor::new_with_effects(
            self,
            command.player_id,
            ui.reborrow(),
        );
        let result = executor.execute_command(command);
        let accepted_carrier_ids = executor.take_accepted_gather_carrier_ids();
        drop(executor);

        // The command executor, rather than input/UI code, decides which
        // selected workers actually accepted the Gather order.  Preserve that
        // precise carrier subset as a typed event; Main later supplies the
        // physical mouse provenance only for a matching right-click command.
        if matches!(
            result.as_ref(),
            Ok(crate::command_system::CommandResult::Success)
        ) && let Some((command_id, issued_at, player_id, target_id)) = accepted_gather_metadata
        {
            self.record_accepted_gather_command(crate::game_logic::AcceptedGatherCommand {
                command_id,
                issued_at,
                player_id,
                target_id,
                carrier_ids: accepted_carrier_ids,
            });
        }

        match result {
            Ok(crate::command_system::CommandResult::Success) => {}
            Ok(result) => {
                log::debug!(
                    "[GameLogic] Command {:?} completed with {:?}",
                    command_type,
                    result
                );
            }
            Err(err) => {
                log::warn!(
                    "[GameLogic] Failed to execute command {:?}: {}",
                    command_type,
                    err
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;

    #[test]
    fn black_market_with_mp_count_fires_base_under_attack() {
        // C++ Radar.cpp:1194 — STRUCTURE + MP_COUNT_FOR_VICTORY, not FS union.
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::GLA, "Local", true));
        let mut st = ThingTemplate::new("GLABlackMarket");
        st.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSBlackMarket)
            .add_kind_of(KindOf::MpCountForVictory)
            .set_health(500.0);
        logic.definitions.templates.insert("GLABlackMarket".into(), st);
        let id = logic
            .create_object(
                "GLABlackMarket",
                Team::GLA,
                glam::Vec3::new(10.0, 0.0, 20.0),
            )
            .expect("market");
        assert!(logic.try_under_attack_event(id));
        assert!(logic.eva_base_under_attack_count() > 0);
        let events = logic.take_eva_requests();
        assert!(
            events.iter().any(|e| *e == EvaEvent::BaseUnderAttack),
            "{events:?}"
        );
    }

    #[test]
    fn structure_without_mp_count_does_not_fire_base_under_attack() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        let mut st = ThingTemplate::new("AmericaCommandCenter");
        st.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::CommandCenter)
            .set_health(5000.0);
        logic.definitions.templates.insert("AmericaCommandCenter".into(), st);
        let id = logic
            .create_object(
                "AmericaCommandCenter",
                Team::USA,
                glam::Vec3::new(10.0, 0.0, 20.0),
            )
            .expect("cc");
        assert!(logic.try_under_attack_event(id));
        assert!(logic.eva_base_under_attack_count() == 0);
    }

    #[test]
    fn same_faction_ally_cc_fires_ally_under_attack_not_base() {
        // Two USA slots: victim owner is the ally, not the local player.
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "Local", true);
        local.alliance_team = 1;
        let mut ally = Player::new(1, Team::USA, "Ally", false);
        ally.alliance_team = 1;
        logic.add_player(local);
        logic.add_player(ally);
        let mut st = ThingTemplate::new("AmericaCommandCenter");
        st.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::CommandCenter)
            .add_kind_of(KindOf::MpCountForVictory)
            .set_health(5000.0);
        logic.definitions.templates.insert("AmericaCommandCenter".into(), st);
        let id = logic
            .create_object_for_player("AmericaCommandCenter", 1, glam::Vec3::new(10.0, 0.0, 20.0))
            .expect("ally cc");
        assert!(logic.try_under_attack_event(id));
        assert!(logic.eva_base_under_attack_count() == 0);
        assert!(logic.eva_ally_under_attack_count() > 0);
        let events = logic.take_eva_requests();
        assert!(
            events.iter().any(|e| *e == EvaEvent::AllyUnderAttack),
            "{events:?}"
        );
        assert!(
            !events.iter().any(|e| *e == EvaEvent::BaseUnderAttack),
            "{events:?}"
        );
    }

    #[test]
    fn try_under_attack_from_damage_skips_non_local() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        logic.add_player(Player::new(1, Team::China, "China", false));
        logic.add_player(Player::new(2, Team::GLA, "GLA", false));
        let mut t = ThingTemplate::new("ChinaTankBattleMaster");
        t.add_kind_of(KindOf::Vehicle).set_health(400.0);
        logic.definitions.templates.insert("ChinaTankBattleMaster".into(), t);
        let victim = logic
            .create_object_for_player("ChinaTankBattleMaster", 1, glam::Vec3::new(10.0, 0.0, 10.0))
            .expect("ai victim");
        assert!(
            !logic.try_under_attack_from_damage(victim),
            "AI-vs-AI damage must not warn the local player"
        );
        assert!(logic.observations.announcements.under_attack_events == 0);

        let mut ranger_t = ThingTemplate::new("AmericaInfantryRanger");
        ranger_t.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic
            .definitions.templates
            .insert("AmericaInfantryRanger".into(), ranger_t);
        let local = logic
            .create_object_for_player("AmericaInfantryRanger", 0, glam::Vec3::new(0.0, 0.0, 0.0))
            .expect("local ranger");
        assert!(logic.try_under_attack_from_damage(local));
        assert!(logic.observations.announcements.under_attack_events > 0);
    }
    #[test]
    fn campaign_player_allies_cc_fires_ally_under_attack() {
        // alliance_team stays -1; map playerAllies must still be ALLIES.
        let mut logic = GameLogic::new();
        let mut local = Player::new(0, Team::USA, "Local", true);
        let mut china = Player::new(1, Team::China, "China", false);
        local.set_map_relationship(1, game_engine::common::game_common::Relationship::Allies);
        logic.add_player(local);
        logic.add_player(china);
        let mut st = ThingTemplate::new("ChinaCommandCenter");
        st.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::CommandCenter)
            .add_kind_of(KindOf::MpCountForVictory)
            .set_health(5000.0);
        logic.definitions.templates.insert("ChinaCommandCenter".into(), st);
        let id = logic
            .create_object_for_player("ChinaCommandCenter", 1, glam::Vec3::new(10.0, 0.0, 20.0))
            .expect("china cc");
        assert!(logic.try_under_attack_event(id));
        assert!(logic.eva_base_under_attack_count() == 0);
        assert!(logic.eva_ally_under_attack_count() > 0);
        let events = logic.take_eva_requests();
        assert!(
            events.iter().any(|e| *e == EvaEvent::AllyUnderAttack),
            "{events:?}"
        );
    }

    #[test]
    fn same_faction_ally_death_does_not_fire_unit_lost() {
        // C++ isLocallyControlled, not faction Team. USA 2v2 ally deaths stay silent.
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        logic.add_player(Player::new(1, Team::USA, "Ally", false));
        let mut t = ThingTemplate::new("AmericaInfantryRanger");
        t.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.definitions.templates.insert("AmericaInfantryRanger".into(), t);
        let ally_id = logic
            .create_object_for_player("AmericaInfantryRanger", 1, glam::Vec3::ZERO)
            .expect("ally ranger");
        assert!(!logic.is_object_locally_controlled(ally_id));
        logic.try_eva_on_local_object_death(
            ally_id,
            Team::USA,
            false,
            true,
            false,
            false,
            glam::Vec3::ZERO,
            Some(Team::GLA),
        );
        assert_eq!(logic.special_ops.unit_abilities.saboteur.eva_unit_lost, 0);
        let events = logic.take_eva_requests();
        assert!(
            !events.iter().any(|e| *e == EvaEvent::UnitLost),
            "{events:?}"
        );
    }

    #[test]
    fn same_faction_teamkill_of_local_unit_fires_unit_lost() {
        // C++ selfInflicted is sourceID == victim ID, not same-faction killer Team.
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        logic.add_player(Player::new(1, Team::USA, "Ally", false));
        let mut t = ThingTemplate::new("AmericaInfantryRanger");
        t.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.definitions.templates.insert("AmericaInfantryRanger".into(), t);
        let mine = logic
            .create_object_for_player("AmericaInfantryRanger", 0, glam::Vec3::ZERO)
            .expect("local ranger");
        let ally = logic
            .create_object_for_player("AmericaInfantryRanger", 1, glam::Vec3::new(10.0, 0.0, 0.0))
            .expect("ally ranger");

        if let Some(obj) = logic.objects.get_mut(&mine) {
            obj.condition.damage.last_damage_source = Some(ally);
        }
        assert!(logic.is_object_locally_controlled(mine));
        logic.try_eva_on_local_object_death(
            mine,
            Team::USA,
            false,
            true,
            false,
            false,
            glam::Vec3::ZERO,
            Some(Team::USA),
        );
        assert!(logic.special_ops.unit_abilities.saboteur.eva_unit_lost >= 1);
    }

    #[test]
    fn try_eva_insufficient_funds_has_no_host_frame_throttle() {
        // C++ ControlBarCommandProcessing setShouldPlay every failed click.
        // Eva.ini TimeBetweenChecksMS is leftover Eva, not a 900-frame host gate.
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Local", true));
        logic.try_eva_insufficient_funds(0);
        logic.timing.frame = 1;
        logic.try_eva_insufficient_funds(0);
        assert_eq!(logic.eva_insufficient_funds_count(), 2);
        let events = logic.take_eva_requests();
        let funds = events
            .iter()
            .filter(|e| **e == EvaEvent::InsufficientFunds)
            .count();
        assert_eq!(funds, 2, "{events:?}");
    }
}
