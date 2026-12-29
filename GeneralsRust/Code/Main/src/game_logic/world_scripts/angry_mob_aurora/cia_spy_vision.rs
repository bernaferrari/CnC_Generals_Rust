//! CIA Intelligence and China Satellite Hack SpyVision residual methods.
use super::*;

/// C++ `SpyVisionUpdate::doActivationWork` (`SpyVisionUpdate.cpp:178-182`):
/// `playerToSetFor->getRelationship(player->getDefaultTeam()) == ENEMIES`.
/// Leftover `SpyVisionController::do_activation_work_for_owner` uses
/// `owner.is_enemy_with_player`. Faction `Team` equality is not a proxy —
/// same-faction enemy slots spy, allied same-faction do not.
fn spy_vision_target_is_enemy(
    players: &game_engine::common::fast_hash::FxHashMap<u32, Player>,
    spy_player_id: u32,
    obj: &Object,
) -> bool {
    use game_engine::common::game_common::Relationship;
    if !obj.is_alive() || obj.team == Team::Neutral {
        return false;
    }
    let owner = match obj.owner_player_id {
        Some(pid) => players
            .get(&pid)
            .filter(|player| player.is_alive && player.team == obj.team)
            .map(|player| player.id),
        None => {
            let mut ids = players
                .values()
                .filter(|player| player.is_alive && player.team == obj.team)
                .map(|player| player.id);
            let first = ids.next();
            if ids.next().is_none() { first } else { None }
        }
    };
    match owner {
        Some(oid) if oid == spy_player_id => false,
        Some(oid) => {
            GameLogic::player_relationship_from_map(players, spy_player_id, oid)
                == Relationship::Enemies
        }
        None => players
            .get(&spy_player_id)
            .map(|player| obj.team != player.team)
            .unwrap_or(true),
    }
}

impl GameLogic {
    // -----------------------------------------------------------------------
    // CIA Intelligence / SpyVision (setUnitsVisionSpied)
    // Fail-closed: not full SpyVisionUpdate module / kindof filter / sabotage path.
    // -----------------------------------------------------------------------

    /// Host CIA Intelligence registry.
    pub fn cia_intelligence(
        &self,
    ) -> &crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry {
        &self.special_ops.recon.cia_intelligence
    }

    /// Restore CIA / SpyVision registry from a world snapshot tail.
    pub fn restore_cia_intelligence(
        &mut self,
        registry: crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry,
    ) {
        self.special_ops.recon.cia_intelligence.restore(registry);
    }

    /// Activate CIA Intelligence: temporarily vision-spy all enemy units.
    ///
    /// Matches retail SuperweaponCIAIntelligence / SpyVisionSpecialPower BaseDuration
    /// (30000 ms → 900 frames). For each enemy unit: set vision-spied residual,
    /// temporary FOW reveal at unit position (shroud_clearing_range), and mark
    /// stealthed units DETECTED so they become visible/targetable.
    ///
    /// Fail-closed: not SpyVisionUpdate upgrade mux / self-powered / kindof filter /
    /// capture / sabotage-disable / full OBJECT_REGISTRY Player::setUnitsVisionSpied.
    pub fn activate_cia_intelligence(
        &mut self,
        player_id: u32,
        team: Team,
        caster_id: Option<ObjectId>,
    ) -> bool {
        use crate::game_logic::host_cia_intelligence::{
            CIA_INTELLIGENCE_ACTIVATE_AUDIO, CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS,
            HostCiaIntelligence, HostCiaIntelligenceSpiedUnit, cia_intelligence_duration_frames,
        };
        use glam::Vec3 as Coord3D;

        // C++ setUnitsVisionSpied byWhom is only playerToSetFor->getPlayerIndex().
        // Do not paint an extra shroud disk for every same-faction slot.
        let player_mask = 1u32 << player_id.min(31);

        // C++ SpyVisionSpecialPower: duration += contain->getContainCount() * bonus.
        let captured_count = caster_id
            .and_then(|id| self.objects.lookup(&id))
            .map(|o| o.contained_unit_ids().len() as u32)
            .unwrap_or(0);
        let duration = cia_intelligence_duration_frames(captured_count);
        let frame = self.timing.frame;
        let expires_frame = frame.saturating_add(duration);

        // Collect enemy unit snapshots first (avoid borrow issues while mutating).
        let enemy_snapshots: Vec<(ObjectId, Vec3, f32, bool)> = self
            .objects
            .registered_values()
            .filter(|obj| {
                spy_vision_target_is_enemy(&self.roster.players, player_id, obj)
                    && caster_id.map(|c| c != obj.id).unwrap_or(true)
            })
            .map(|obj| {
                let shroud = obj.sensors.vision.shroud_clearing_range;
                let radius = if shroud > 0.0 {
                    shroud
                } else {
                    CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS
                };
                (obj.id, obj.get_position(), radius, obj.status.stealthed)
            })
            .collect();

        let mut spied_units = Vec::with_capacity(enemy_snapshots.len());
        let mut any_vision_spied = false;
        let mut any_fow = false;
        let mut any_detect = false;
        let mut audio_pos = caster_id
            .and_then(|id| self.objects.lookup(&id).map(|o| o.get_position()))
            .unwrap_or(Vec3::ZERO);

        for (obj_id, location, radius, _was_stealthed) in enemy_snapshots {
            // C++ Player::setUnitsVisionSpied → Object::setVisionSpied
            // (Object.cpp:5222-5253) makes the enemy a moving looker via
            // handlePartitionCellMaintenance. It does **not** mark DETECTED
            // or destalth (SpyVisionSpecialPower.cpp:64-102).
            if let Some(obj) = self.objects.get_mut(&obj_id) {
                obj.set_vision_spied_by_player_with_partition_owner(
                    player_id,
                    true,
                    &mut self.partition_manager,
                );
                any_vision_spied = true;
            }

            // Temporary FOW reveal at enemy unit (spy their vision residual).
            // ShroudManager grid axes are (x, y); host uses (x, z) ground plane.
            let center = Coord3D::new(location.x, location.z, location.y);
            let fow_reveal_ok = {
                let shroud = std::sync::Arc::clone(self.services.world_services.shroud());
                let mut shroud_mgr = match shroud.lock() {
                    Ok(mgr) => mgr,
                    Err(_) => {
                        spied_units.push(HostCiaIntelligenceSpiedUnit {
                            object_id: obj_id,
                            location,
                            radius,
                            fow_reveal_ok: false,
                            detected_ok: false,
                        });
                        continue;
                    }
                };
                shroud_mgr.do_shroud_reveal(&center, radius, player_mask);
                shroud_mgr.queue_undo_shroud_reveal(&center, radius, player_mask, duration, frame);
                let mut visible = shroud_mgr.is_position_visible(player_id.min(31), &center);
                if !visible {
                    for bit in 0..32u32 {
                        if (player_mask & (1u32 << bit)) != 0
                            && shroud_mgr.is_position_visible(bit, &center)
                        {
                            visible = true;
                            break;
                        }
                    }
                }
                visible
            };
            if fow_reveal_ok {
                any_fow = true;
            }
            audio_pos = location;
            spied_units.push(HostCiaIntelligenceSpiedUnit {
                object_id: obj_id,
                location,
                radius,
                fow_reveal_ok,
                detected_ok: false,
            });
        }

        let act_id = self.special_ops.recon.cia_intelligence.alloc_id();
        self.special_ops.recon.cia_intelligence
            .record_activation(HostCiaIntelligence {
                captured_count,
                id: act_id,
                player_id,
                player_mask,
                spying_team: team,
                activate_frame: frame,
                expires_frame,
                caster_id,
                spied_units,
                vision_spied_ok: any_vision_spied,
                fow_reveal_ok: any_fow,
                detect_ok: any_detect,
            });

        self.queue_audio_event(
            AudioEventRequest::new(CIA_INTELLIGENCE_ACTIVATE_AUDIO)
                .with_position(audio_pos)
                .with_priority(150),
        );

        // Activation succeeds even with zero enemies; vision-spied path preferred when present.
        self.special_ops.recon.cia_intelligence.activations() > 0
    }

    /// Advance CIA Intelligence: moving lookers + expired marks.
    pub(in super::super::super) fn update_cia_intelligence(&mut self) {
        // C++ SpyVisionUpdate keeps enemy units as lookers until duration
        // expires. Re-reveal FOW at each still-spied unit's current pos.
        if !self.special_ops.recon.cia_intelligence.active_scans().is_empty() {
            use crate::game_logic::host_cia_intelligence::CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS;
            use glam::Vec3 as Coord3D;
            let remaining_by_id: Vec<(ObjectId, u32, u32)> = self
                .special_ops.recon.cia_intelligence
                .active_scans()
                .iter()
                // C++ SpyVisionUpdate::update (SpyVisionUpdate.cpp:142-148):
                // once m_deactivateFrame <= now the spy turns OFF
                // (doActivationWork FALSE). Expired scans must NOT re-reveal;
                // the undo queued at activation removes the looker disk this
                // same tick.
                .filter(|scan| !scan.is_expired(self.timing.frame))
                .flat_map(|scan| {
                    let remain = scan.expires_frame.saturating_sub(self.timing.frame).max(1);
                    scan.spied_units
                        .iter()
                        .map(move |u| (u.object_id, remain, scan.player_mask))
                })
                .collect();
            if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.services.world_services.shroud()).lock() {
                for (obj_id, remain, player_mask) in remaining_by_id {
                    let Some(obj) = self.objects.lookup(&obj_id) else {
                        continue;
                    };
                    if !obj.is_alive() {
                        continue;
                    }
                    let pos = obj.get_position();
                    let shroud = obj.sensors.vision.shroud_clearing_range;
                    let radius = if shroud > 0.0 {
                        shroud
                    } else {
                        CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS
                    };
                    let center = Coord3D::new(pos.x, pos.z, pos.y);
                    shroud_mgr.do_shroud_reveal(&center, radius, player_mask);
                    shroud_mgr.queue_undo_shroud_reveal(
                        &center,
                        radius,
                        player_mask,
                        remain,
                        self.timing.frame,
                    );
                }
            }
        }

        let cleared = self.special_ops.recon.cia_intelligence.prune_expired(self.timing.frame);
        // C++ SpyVisionUpdate::update → doActivationWork(FALSE)
        // (SpyVisionUpdate.cpp:142-183): expiry calls
        // player->setUnitsVisionSpied(FALSE, kindof, spyingPlayerIndex) for
        // every enemy player, i.e. it clears only the EXPIRING spy's own
        // per-player bit — never the whole mask. Object::m_visionSpiedBy is
        // refcounted, so each scan's expiry exactly balances the increment
        // its own activation applied; bits of other players whose scans
        // still cover the unit stay set.
        for (obj_id, player_id) in cleared {
            if let Some(obj) = self.objects.get_mut(&obj_id) {
                obj.set_vision_spied_by_player_with_partition_owner(
                    player_id,
                    false,
                    &mut self.partition_manager,
                );
            }
        }
        if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.services.world_services.shroud()).lock() {
            shroud_mgr.process_pending_undo_shroud_reveals(self.timing.frame);
        }
    }

    /// C++ `SpyVisionUpdate::upgradeImplementation` → `activateSpyVision`.
    pub(crate) fn activate_satellite_hack_spy_vision(
        &mut self,
        center_id: ObjectId,
        spec: crate::game_logic::host_satellite_hack::SatelliteHackSpySpec,
    ) -> bool {
        use crate::game_logic::host_cia_intelligence::{
            CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS, HostCiaIntelligence,
            HostCiaIntelligenceSpiedUnit,
        };
        use crate::game_logic::host_satellite_hack::spy_vision_deactivate_frame;
        use crate::game_logic::host_upgrades::{
            UPGRADE_CHINA_SATELLITE_HACK_ONE, UPGRADE_CHINA_SATELLITE_HACK_TWO,
        };
        use glam::Vec3 as Coord3D;

        let Some(center) = self.objects.lookup(&center_id) else {
            return false;
        };
        if !center.is_alive() {
            return false;
        }
        if center.is_spy_vision_disabled(self.timing.frame) {
            return false;
        }
        let team = center.team;
        let player_id = center.owner_player_id.unwrap_or_else(|| {
            self.roster.players
                .iter()
                .find(|(_, p)| p.team == team)
                .map(|(id, _)| *id)
                .unwrap_or(0)
        });

        // C++ setUnitsVisionSpied byWhom is only the caster player index.
        let player_mask = 1u32 << player_id.min(31);

        let command_centers_only = spec.command_centers_only;
        let enemy_snapshots: Vec<(ObjectId, Vec3, f32)> = self
            .objects
            .registered_values()
            .filter(|obj| {
                spy_vision_target_is_enemy(&self.roster.players, player_id, obj)
                    && obj.id != center_id
                    && (!command_centers_only || obj.is_command_center())
            })
            .map(|obj| {
                let shroud = obj.sensors.vision.shroud_clearing_range;
                let radius = if shroud > 0.0 {
                    shroud
                } else {
                    CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS
                };
                (obj.id, obj.get_position(), radius)
            })
            .collect();

        let mut spied_units = Vec::with_capacity(enemy_snapshots.len());
        let mut any_vision_spied = false;
        let mut any_fow = false;
        for (obj_id, location, radius) in enemy_snapshots {
            if let Some(obj) = self.objects.get_mut(&obj_id) {
                obj.set_vision_spied_by_player_with_partition_owner(
                    player_id,
                    true,
                    &mut self.partition_manager,
                );
                any_vision_spied = true;
            }
            let center_pos = Coord3D::new(location.x, location.z, location.y);
            let fow_reveal_ok = {
                let shroud = std::sync::Arc::clone(self.services.world_services.shroud());
                let Ok(mut shroud_mgr) = shroud.lock() else {
                    spied_units.push(HostCiaIntelligenceSpiedUnit {
                        object_id: obj_id,
                        location,
                        radius,
                        fow_reveal_ok: false,
                        detected_ok: false,
                    });
                    continue;
                };
                let duration = if spec.duration_frames == 0 {
                    u32::MAX / 4
                } else {
                    spec.duration_frames
                };
                shroud_mgr.do_shroud_reveal(&center_pos, radius, player_mask);
                shroud_mgr.queue_undo_shroud_reveal(
                    &center_pos,
                    radius,
                    player_mask,
                    duration,
                    self.timing.frame,
                );
                let mut visible = shroud_mgr.is_position_visible(player_id.min(31), &center_pos);
                if !visible {
                    for bit in 0..32u32 {
                        if (player_mask & (1u32 << bit)) != 0
                            && shroud_mgr.is_position_visible(bit, &center_pos)
                        {
                            visible = true;
                            break;
                        }
                    }
                }
                visible
            };
            if fow_reveal_ok {
                any_fow = true;
            }
            spied_units.push(HostCiaIntelligenceSpiedUnit {
                object_id: obj_id,
                location,
                radius,
                fow_reveal_ok,
                detected_ok: false,
            });
        }

        let expires_frame = spy_vision_deactivate_frame(self.timing.frame, spec.duration_frames);
        let act_id = self.special_ops.recon.cia_intelligence.alloc_id();
        self.special_ops.recon.cia_intelligence
            .record_activation(HostCiaIntelligence {
                captured_count: 0,
                id: act_id,
                player_id,
                player_mask,
                spying_team: team,
                activate_frame: self.timing.frame,
                expires_frame,
                caster_id: Some(center_id),
                spied_units,
                vision_spied_ok: any_vision_spied,
                fow_reveal_ok: any_fow,
                detect_ok: false,
            });

        if let Some(center) = self.objects.get_mut(&center_id) {
            if spec.command_centers_only {
                center.apply_upgrade_tag(UPGRADE_CHINA_SATELLITE_HACK_ONE);
            } else {
                center.apply_upgrade_tag(UPGRADE_CHINA_SATELLITE_HACK_TWO);
                if spec.interval_frames > 0 && expires_frame != u32::MAX {
                    center.status.spy_vision.hack_two_wake_frame =
                        expires_frame.saturating_add(spec.interval_frames);
                }
            }
        }
        true
    }

    /// C++ `SpyVisionUpdate::update` self-powered cycle + sabotage reset.
    pub(in super::super::super) fn update_satellite_hack_spy_vision(&mut self) {
        use crate::game_logic::host_satellite_hack::satellite_hack_spy_spec;
        use crate::game_logic::host_upgrades::{
            UPGRADE_CHINA_SATELLITE_HACK_ONE, UPGRADE_CHINA_SATELLITE_HACK_TWO,
        };

        let frame = self.timing.frame;

        // Expire scans whose Internet Center caster died or is sabotaged.
        if !self.special_ops.recon.cia_intelligence.active_scans().is_empty() {
            let mut expire_casters = std::collections::HashSet::new();
            for act in self.special_ops.recon.cia_intelligence.active_scans() {
                let Some(cid) = act.caster_id else {
                    continue;
                };
                let dead_or_disabled = match self.objects.lookup(&cid) {
                    None => true,
                    Some(o) => !o.is_alive() || o.is_spy_vision_disabled(frame),
                };
                if dead_or_disabled {
                    expire_casters.insert(cid);
                }
            }
            if !expire_casters.is_empty() {
                for act in &mut self.special_ops.recon.cia_intelligence.active {
                    if act.caster_id.is_some_and(|c| expire_casters.contains(&c)) {
                        act.expires_frame = frame;
                    }
                }
            }
        }

        let mut center_ids: Vec<ObjectId> = Vec::new();
        for (&id, o) in self.objects.awake() {
            if o.is_alive()
                && (o.is_kind_of(KindOf::FSInternetCenter)
                    || o.plays(crate::game_logic::Role::SpyVision))
            {
                center_ids.push(id);
            }
        }
        if center_ids.is_empty() {
            return;
        }
        let mut activate = Vec::new();

        for id in center_ids {
            let Some(obj) = self.objects.lookup(&id) else {
                continue;
            };
            if obj.is_spy_vision_disabled(frame) {
                continue;
            }
            let reset = obj.status.spy_vision.reset_timers;
            let has_one = obj.has_upgrade_tag(UPGRADE_CHINA_SATELLITE_HACK_ONE);
            let has_two = obj.has_upgrade_tag(UPGRADE_CHINA_SATELLITE_HACK_TWO);
            let wake_two = obj.status.spy_vision.hack_two_wake_frame;
            if reset {
                if let Some(obj) = self.objects.get_mut(&id) {
                    obj.status.spy_vision.reset_timers = false;
                }
                if has_one
                    && let Some(spec) = satellite_hack_spy_spec(UPGRADE_CHINA_SATELLITE_HACK_ONE)
                {
                    activate.push((id, spec));
                }
                if has_two
                    && let Some(spec) = satellite_hack_spy_spec(UPGRADE_CHINA_SATELLITE_HACK_TWO)
                    && let Some(obj) = self.objects.get_mut(&id)
                {
                    obj.status.spy_vision.hack_two_wake_frame =
                        frame.saturating_add(spec.interval_frames);
                }
                continue;
            }
            if has_two
                && wake_two > 0
                && frame >= wake_two
                && let Some(spec) = satellite_hack_spy_spec(UPGRADE_CHINA_SATELLITE_HACK_TWO)
            {
                let already_pulsing = self
                    .special_ops
                    .recon
                    .cia_intelligence
                    .active_scans()
                    .iter()
                    .any(|a| {
                        a.caster_id == Some(id)
                            && a.expires_frame != u32::MAX
                            && !a.is_expired(frame)
                    });
                if !already_pulsing {
                    activate.push((id, spec));
                }
            }
        }

        for (id, spec) in activate {
            let _ = self.activate_satellite_hack_spy_vision(id, spec);
        }
    }
}
