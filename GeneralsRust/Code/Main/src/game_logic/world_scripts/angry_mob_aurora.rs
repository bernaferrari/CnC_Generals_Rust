//! Host scripts `impl GameLogic` — `angry_mob_aurora`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! CIA / firewall / inferno / angry mob / aurora
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;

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
    // CIA Intelligence / SpyVision residual (setUnitsVisionSpied)
    // Fail-closed: not full SpyVisionUpdate module / kindof filter / sabotage path.
    // -----------------------------------------------------------------------

    /// Host CIA Intelligence residual registry (activate + honesty).
    pub fn cia_intelligence(
        &self,
    ) -> &crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry {
        &self.cia_intelligence
    }

    /// Restore CIA / SpyVision registry from a world snapshot tail.
    pub fn restore_cia_intelligence(
        &mut self,
        registry: crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry,
    ) {
        self.cia_intelligence.restore(registry);
    }

    /// Activate CIA Intelligence residual: temporarily vision-spy all enemy units.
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
            .map(|o| o.contained_units().len() as u32)
            .unwrap_or(0);
        let duration = cia_intelligence_duration_frames(captured_count);
        let frame = self.frame;
        let expires_frame = frame.saturating_add(duration);

        // Collect enemy unit snapshots first (avoid borrow issues while mutating).
        let enemy_snapshots: Vec<(ObjectId, Vec3, f32, bool)> = self
            .objects
            .registered_values()
            .filter(|obj| {
                spy_vision_target_is_enemy(&self.players, player_id, obj)
                    && caster_id.map(|c| c != obj.id).unwrap_or(true)
            })
            .map(|obj| {
                let shroud = obj.shroud_clearing_range;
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
                let shroud = std::sync::Arc::clone(self.world_services.shroud());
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

        let act_id = self.cia_intelligence.alloc_id();
        self.cia_intelligence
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

        // Residual success: activation recorded (even with zero enemies — honesty
        // activate_ok). Vision-spied path preferred when enemies present.
        self.cia_intelligence.activations() > 0
    }

    /// Advance CIA Intelligence residual: moving lookers + expired marks.
    pub(in super::super) fn update_cia_intelligence(&mut self) {
        // C++ SpyVisionUpdate keeps enemy units as lookers until duration
        // expires. Re-reveal FOW at each still-spied unit's current pos.
        if !self.cia_intelligence.active_scans().is_empty() {
            use crate::game_logic::host_cia_intelligence::CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS;
            use glam::Vec3 as Coord3D;
            let remaining_by_id: Vec<(ObjectId, u32, u32)> = self
                .cia_intelligence
                .active_scans()
                .iter()
                // C++ SpyVisionUpdate::update (SpyVisionUpdate.cpp:142-148):
                // once m_deactivateFrame <= now the spy turns OFF
                // (doActivationWork FALSE). Expired scans must NOT re-reveal;
                // the undo queued at activation removes the looker disk this
                // same tick.
                .filter(|scan| !scan.is_expired(self.frame))
                .flat_map(|scan| {
                    let remain = scan.expires_frame.saturating_sub(self.frame).max(1);
                    scan.spied_units
                        .iter()
                        .map(move |u| (u.object_id, remain, scan.player_mask))
                })
                .collect();
            if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
                for (obj_id, remain, player_mask) in remaining_by_id {
                    let Some(obj) = self.objects.lookup(&obj_id) else {
                        continue;
                    };
                    if !obj.is_alive() {
                        continue;
                    }
                    let pos = obj.get_position();
                    let shroud = obj.shroud_clearing_range;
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
                        self.frame,
                    );
                }
            }
        }

        let cleared = self.cia_intelligence.prune_expired(self.frame);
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
        if let Ok(mut shroud_mgr) = std::sync::Arc::clone(self.world_services.shroud()).lock() {
            shroud_mgr.process_pending_undo_shroud_reveals(self.frame);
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
        if center.is_spy_vision_disabled(self.frame) {
            return false;
        }
        let team = center.team;
        let player_id = center.owner_player_id.unwrap_or_else(|| {
            self.players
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
                spy_vision_target_is_enemy(&self.players, player_id, obj)
                    && obj.id != center_id
                    && (!command_centers_only || obj.is_command_center())
            })
            .map(|obj| {
                let shroud = obj.shroud_clearing_range;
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
                let shroud = std::sync::Arc::clone(self.world_services.shroud());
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
                    self.frame,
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

        let expires_frame = spy_vision_deactivate_frame(self.frame, spec.duration_frames);
        let act_id = self.cia_intelligence.alloc_id();
        self.cia_intelligence
            .record_activation(HostCiaIntelligence {
                captured_count: 0,
                id: act_id,
                player_id,
                player_mask,
                spying_team: team,
                activate_frame: self.frame,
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
                    center.status.spy_vision_hack_two_wake_frame =
                        expires_frame.saturating_add(spec.interval_frames);
                }
            }
        }
        true
    }

    /// C++ `SpyVisionUpdate::update` self-powered cycle + sabotage reset.
    pub(in super::super) fn update_satellite_hack_spy_vision(&mut self) {
        use crate::game_logic::host_satellite_hack::satellite_hack_spy_spec;
        use crate::game_logic::host_upgrades::{
            UPGRADE_CHINA_SATELLITE_HACK_ONE, UPGRADE_CHINA_SATELLITE_HACK_TWO,
        };

        let frame = self.frame;

        // Expire scans whose Internet Center caster died or is sabotaged.
        if !self.cia_intelligence.active_scans().is_empty() {
            let mut expire_casters = std::collections::HashSet::new();
            for act in self.cia_intelligence.active_scans() {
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
                for act in &mut self.cia_intelligence.active {
                    if act.caster_id.is_some_and(|c| expire_casters.contains(&c)) {
                        act.expires_frame = frame;
                    }
                }
            }
        }

        let mut center_ids: Vec<ObjectId> = Vec::new();
        for (&id, o) in self.objects.registered() {
            if o.is_alive()
                && (o.is_kind_of(KindOf::FSInternetCenter)
                    || crate::game_logic::host_satellite_hack::object_authors_spy_vision_update(
                        &o.template_name,
                    ))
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
            let reset = obj.status.spy_vision_reset_timers;
            let has_one = obj.has_upgrade_tag(UPGRADE_CHINA_SATELLITE_HACK_ONE);
            let has_two = obj.has_upgrade_tag(UPGRADE_CHINA_SATELLITE_HACK_TWO);
            let wake_two = obj.status.spy_vision_hack_two_wake_frame;
            if reset {
                if let Some(obj) = self.objects.get_mut(&id) {
                    obj.status.spy_vision_reset_timers = false;
                }
                if has_one {
                    if let Some(spec) = satellite_hack_spy_spec(UPGRADE_CHINA_SATELLITE_HACK_ONE) {
                        activate.push((id, spec));
                    }
                }
                if has_two {
                    if let Some(spec) = satellite_hack_spy_spec(UPGRADE_CHINA_SATELLITE_HACK_TWO) {
                        if let Some(obj) = self.objects.get_mut(&id) {
                            obj.status.spy_vision_hack_two_wake_frame =
                                frame.saturating_add(spec.interval_frames);
                        }
                    }
                }
                continue;
            }
            if has_two && wake_two > 0 && frame >= wake_two {
                if let Some(spec) = satellite_hack_spy_spec(UPGRADE_CHINA_SATELLITE_HACK_TWO) {
                    let already_pulsing = self.cia_intelligence.active_scans().iter().any(|a| {
                        a.caster_id == Some(id)
                            && a.expires_frame != u32::MAX
                            && !a.is_expired(frame)
                    });
                    if !already_pulsing {
                        activate.push((id, spec));
                    }
                }
            }
        }

        for (id, spec) in activate {
            let _ = self.activate_satellite_hack_spy_vision(id, spec);
        }
    }

    // -----------------------------------------------------------------------
    // China FireWall / Firestorm residual (Dragon Tank FIRE_WEAPON secondary)
    // Fail-closed: not full OCL FireWallSegment / InchForwardLocomotor / projectile stream.
    // -----------------------------------------------------------------------

    /// Host FireWall residual registry (activate + honesty).
    pub fn fire_walls(&self) -> &crate::game_logic::host_firewall::HostFireWallRegistry {
        &self.fire_walls
    }






    /// Activate China FireWall residual: line of fire damage zones from caster
    /// toward `target_position` (retail DragonTankFireWallWeapon → OCL_FireWallSegment).
    ///
    /// Fail-closed: not full projectile stream / InchForwardLocomotor crawl /
    /// BlackNapalm upgraded segments / weapon-slot AI matrix.
    pub fn activate_firewall(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
    ) -> Option<u32> {
        self.activate_firewall_with_effects(source_object, target_position, &mut Default::default())
    }

    pub(crate) fn activate_firewall_with_effects(
        &mut self,
        source_object: ObjectId,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<u32> {
        use crate::game_logic::host_dragon_tank::has_black_napalm_upgrade;
        use crate::game_logic::host_firewall::{FIREWALL_ACTIVATE_AUDIO, FIREWALL_BURN_AUDIO};

        let (caster_pos, source_team, upgraded) = {
            let obj = self.objects.lookup(&source_object)?;
            if !obj.is_alive() {
                return None;
            }
            (
                obj.get_position(),
                obj.team,
                has_black_napalm_upgrade(&obj.applied_upgrades),
            )
        };

        let frame = self.frame;
        let id = self.fire_walls.activate(
            source_object,
            source_team,
            caster_pos,
            target_position,
            frame,
            upgraded,
        );
        if upgraded {
            self.dragon_tank_residual_black_napalm_upgrades = self
                .dragon_tank_residual_black_napalm_upgrades
                .saturating_add(1);
        }

        self.queue_audio_event(
            AudioEventRequest::new(FIREWALL_ACTIVATE_AUDIO)
                .with_object(source_object)
                .with_position(caster_pos)
                .with_priority(160),
        );
        self.queue_audio_event(
            AudioEventRequest::new(FIREWALL_BURN_AUDIO)
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(140),
        );

        // Residual flame particle at first segment (presentation observability).
        if let Some(wall) = self.fire_walls.active_walls().iter().find(|w| w.id == id) {
            if let Some(seg) = wall.segments.first() {
                let _ = self.combat_particles.spawn(
                    CombatParticleKind::WeaponMuzzleFlash,
                    seg.position,
                    frame,
                    Some(source_object),
                    None,
                );
            }
        }

        // C++ OCL_FireWallSegment CreateObject residual along wall line.
        let _ = self.spawn_firewall_segment_objects_with_effects(
            id,
            source_object,
            source_team,
            effects,
        );

        Some(id)
    }

    /// Resolve the retail damage source for a wall victim. FireWallSegment
    /// objects fire their own weapons; the caster is producer/owner lineage,
    /// not the DamageInfo source. Legacy saves or failed spawns keep the older
    /// caster fallback.
    fn firewall_segment_damage_source(&self, wall_id: u32, target_pos: Vec3) -> Option<ObjectId> {
        self.objects
            .registered()
            .filter(|(_, segment)| {
                segment.firewall_segment
                    && !segment.status.destroyed
                    && segment.firewall_segment_wall_id == Some(wall_id)
            })
            .filter_map(|(id, segment)| {
                let pos = segment.get_position();
                let dx = target_pos.x - pos.x;
                let dz = target_pos.z - pos.z;
                let distance_squared = dx * dx + dz * dz;
                (distance_squared
                    <= crate::game_logic::host_firewall::FIREWALL_SEGMENT_RADIUS
                        * crate::game_logic::host_firewall::FIREWALL_SEGMENT_RADIUS)
                    .then_some((distance_squared, *id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }

    /// Resolve the FireFieldSmall object that owns this zone's weapon damage.
    fn inferno_fire_field_damage_source(&self, zone_id: u32) -> Option<ObjectId> {
        self.objects.registered().find_map(|(id, field)| {
            (field.inferno_fire_field
                && !field.status.destroyed
                && field.inferno_fire_field_zone_id == Some(zone_id))
            .then_some(*id)
        })
    }

    /// Advance FireWall residual: apply periodic flame damage along active segments.
    pub(in super::super) fn update_firewalls(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_firewalls_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_firewalls_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let plans = self.fire_walls.plan_due_ticks_with_objects(self.frame, || {
            self.objects
                .registered()
                .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                .collect::<Vec<_>>()
        });
        let frame = self.frame;

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                let damage_source = self
                    .objects
                    .get(&hit.target_id)
                    .map(|target| target.get_position())
                    .and_then(|target_pos| self.firewall_segment_damage_source(plan.wall_id, target_pos))
                    .unwrap_or(plan.source_object);
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    let killed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = crate::game_logic::combat::DamageType::Flame;
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(damage_source),
                            owned_damage_type,
                            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                                owned_damage_type,
                            ),
                            None,
                            effects,
                        )
                    }?;
                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects);
            }

            self.fire_walls.record_tick_complete(
                plan.wall_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.fire_walls.prune_expired(frame);
        Ok(())
    }

    // -----------------------------------------------------------------------
    // China Inferno Cannon residual (FireFieldSmall DoT on shell impact)
    // Fail-closed: not full InfernoTankShell projectile / OCL_FireFieldSmall object spawn.
    // -----------------------------------------------------------------------

    /// Host Inferno Cannon residual fire-zone registry (spawn + honesty).
    pub fn inferno_fire_zones(
        &self,
    ) -> &crate::game_logic::host_inferno_cannon::HostInfernoFireZoneRegistry {
        &self.inferno_fire_zones
    }






    /// Apply InfernoTankShell primary splash residual at impact.
    pub fn apply_inferno_shell_residual_at(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        self.apply_inferno_shell_residual_at_with_effects(
            impact,
            source,
            intended_target,
            &mut Default::default(),
        )
    }

    pub(crate) fn apply_inferno_shell_residual_at_with_effects(
        &mut self,
        impact: Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        use crate::game_logic::host_inferno_cannon::{
            INFERNO_CANNON_DAMAGE_TYPE, INFERNO_CANNON_DEATH_TYPE, INFERNO_CANNON_SHELL_DAMAGE,
            INFERNO_CANNON_SHELL_RADIUS, inferno_shell_damage_at, is_inferno_cannon_template,
        };

        let (source_team, shell_dmg) = {
            let Some(sid) = source else {
                return Ok((0, false));
            };
            let Some(obj) = self.objects.lookup(&sid) else {
                return Ok((0, false));
            };
            if !is_inferno_cannon_template(&obj.template_name) {
                return Ok((0, false));
            }
            let dmg = obj
                .weapon
                .as_ref()
                .map(|w| w.damage)
                .unwrap_or(INFERNO_CANNON_SHELL_DAMAGE);
            (obj.team, dmg)
        };

        let impact_xz = (impact.x, impact.z);
        let mut hits = 0u32;
        let mut any_destroyed = false;
        let mut destroy_ids: Vec<(ObjectId, Option<Team>)> = Vec::new();

        let candidates: Vec<(ObjectId, f32)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if source == Some(*id) {
                    return None;
                }
                if !obj.is_alive() {
                    return None;
                }
                let combat_kind = obj.is_kind_of(KindOf::Attackable)
                    || obj.is_kind_of(KindOf::Vehicle)
                    || obj.is_kind_of(KindOf::Infantry)
                    || obj.is_kind_of(KindOf::Structure);
                if !combat_kind || obj.is_kind_of(KindOf::Projectile) {
                    return None;
                }
                let p = obj.get_position();
                let dx = p.x - impact_xz.0;
                let dz = p.z - impact_xz.1;
                let dist = (dx * dx + dz * dz).sqrt();
                if dist > INFERNO_CANNON_SHELL_RADIUS && Some(*id) != intended_target {
                    return None;
                }
                Some((*id, dist))
            })
            .collect();

        for (id, dist) in candidates {
            let dmg = if Some(id) == intended_target {
                shell_dmg
            } else {
                let base = inferno_shell_damage_at(dist);
                if base <= 0.0 {
                    0.0
                } else {
                    shell_dmg * (base / INFERNO_CANNON_SHELL_DAMAGE.max(0.001))
                }
            };
            if dmg <= 0.0 {
                continue;
            }
            if let Some(obj) = self.objects.get_mut(&id) {
                let destroyed = {
                    let owned_victim_id = obj.id;
                    let owned_damage_type =
                        crate::game_logic::armor::damage_type_from_legacy_name(
                            INFERNO_CANNON_DAMAGE_TYPE,
                        );
                    self.apply_residual_damage_owned_with_effects(
                        owned_victim_id,
                        dmg,
                        source,
                        owned_damage_type,
                        crate::game_logic::armor::death_type_from_legacy_name(
                            INFERNO_CANNON_DEATH_TYPE,
                        ),
                        None,
                        effects,
                    )
                }?;
                hits = hits.saturating_add(1);
                if destroyed {
                    any_destroyed = true;
                    destroy_ids.push((id, Some(source_team)));
                }
            }
        }
        for (id, killer) in destroy_ids {
            let _ = self.mark_object_for_destruction_with_effects(id, killer, effects);
        }
        Ok((hits, any_destroyed))
    }

    pub fn spawn_inferno_fire_zone(
        &mut self,
        source_object: ObjectId,
        source_team: Team,
        impact: Vec3,
        upgraded: bool,
    ) -> u32 {
        self.spawn_inferno_fire_zone_with_effects(
            source_object,
            source_team,
            impact,
            upgraded,
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_inferno_fire_zone_with_effects(
        &mut self,
        source_object: ObjectId,
        source_team: Team,
        impact: Vec3,
        upgraded: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_inferno_cannon::{
            INFERNO_CANNON_FIRE_AUDIO, INFERNO_FIRE_BURN_AUDIO,
        };

        let frame = self.frame;
        let id =
            self.inferno_fire_zones
                .spawn_zone(source_object, source_team, impact, frame, upgraded);
        if upgraded {
            self.inferno_black_napalm_residual_zones =
                self.inferno_black_napalm_residual_zones.saturating_add(1);
        }

        self.queue_audio_event(
            AudioEventRequest::new(INFERNO_CANNON_FIRE_AUDIO)
                .with_object(source_object)
                .with_position(impact)
                .with_priority(160),
        );
        self.queue_audio_event(
            AudioEventRequest::new(INFERNO_FIRE_BURN_AUDIO)
                .with_object(source_object)
                .with_position(impact)
                .with_priority(140),
        );

        // hq-2qedt.126: no shooter muzzle at impact (C++ FireFX is fire-time
        // only; impact presentation is OCL_FireFieldSmall below).

        // OCL_FireFieldSmall / FireFieldUpgradedSmall object residual.
        let _ = self.spawn_inferno_fire_field_object_with_effects(
            id,
            impact,
            upgraded,
            source_team,
            Some(source_object),
            effects,
        );

        id
    }

    /// C++ OCL_FireFieldSmall CreateObject FireFieldSmall residual.
    pub fn spawn_inferno_fire_field_object(
        &mut self,
        zone_id: u32,
        impact: Vec3,
        upgraded: bool,
        team: Team,
    ) -> Option<ObjectId> {
        self.spawn_inferno_fire_field_object_with_effects(
            zone_id,
            impact,
            upgraded,
            team,
            None,
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_inferno_fire_field_object_with_effects(
        &mut self,
        zone_id: u32,
        impact: Vec3,
        upgraded: bool,
        team: Team,
        source_object: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_inferno_cannon::{
            INFERNO_FIRE_DURATION_FRAMES, INFERNO_FIRE_FIELD_MAX_HEALTH,
            INFERNO_FIRE_FIELD_TEMPLATE, INFERNO_FIRE_FIELD_TEMPLATE_UPGRADED,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let name = if upgraded {
            INFERNO_FIRE_FIELD_TEMPLATE_UPGRADED
        } else {
            INFERNO_FIRE_FIELD_TEMPLATE
        };
        if !self.templates.contains_key(name) {
            let mut t = ThingTemplate::new(name);
            t.add_kind_of(KindOf::Immobile)
                .set_health(INFERNO_FIRE_FIELD_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates.insert(name.to_string(), t);
        }
        let mut pos = impact;
        pos.y = 0.0; // ON_GROUND_ALIGNED residual
        // ObjectCreationList.cpp:917 attaches the spawning source as producer;
        // preserve its live controller on the field object. Damage itself is
        // still sourced by this FireField object, matching the owning weapon
        // update rather than the launcher.
        let source_owner_player_id = source_object.and_then(|source| {
            self.objects
                .get(&source)
                .and_then(|object| self.player_owner_for_host_object(object))
        });
        let pid = self.create_object_for_owner_or_team_with_effects(
            name,
            team,
            source_owner_player_id,
            pos,
            None,
            effects,
        )?;
        let expires = self
            .frame
            .saturating_add(INFERNO_FIRE_DURATION_FRAMES.max(1));
        if let Some(o) = self.objects.get_mut(&pid) {
            if let Some(source_object) = source_object {
                o.note_producer(source_object);
            }
            o.inferno_fire_field = true;
            o.inferno_fire_field_upgraded = upgraded;
            o.inferno_fire_field_expires_frame = Some(expires);
            o.inferno_fire_field_zone_id = Some(zone_id);
            // Native body semantics come from this receiving definition. The
            // bootstrap substitute has no authored body to initialize it.
            if o.thing().template.body_kind.is_none() {
                o.health.current = INFERNO_FIRE_FIELD_MAX_HEALTH;
                o.health.maximum = INFERNO_FIRE_FIELD_MAX_HEALTH;
                o.uses_inactive_body = true;
                o.status.effectively_dead = true;
            }
        }
        self.inferno_fire_zones.record_fire_field_object(1);
        Some(pid)
    }


    /// Advance Inferno fire zones: apply periodic flame damage in residual radius.
    pub(in super::super) fn update_inferno_fire_zones(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_inferno_fire_zones_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_inferno_fire_zones_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let plans = self.inferno_fire_zones.plan_due_ticks_with_objects(self.frame, || {
            self.objects
                .registered()
                .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                .collect::<Vec<_>>()
        });
        let frame = self.frame;

        for plan in plans {
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                let damage_source = self
                    .inferno_fire_field_damage_source(plan.zone_id)
                    .unwrap_or(plan.source_object);
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    let killed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = crate::game_logic::combat::DamageType::Flame;
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(damage_source),
                            owned_damage_type,
                            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                                owned_damage_type,
                            ),
                            None,
                            effects,
                        )
                    }?;
                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects);
            }

            self.inferno_fire_zones.record_tick_complete(
                plan.zone_id,
                total_damage,
                applications,
                destroyed,
                frame,
            );
        }

        self.inferno_fire_zones.prune_expired(frame);
        Ok(())
    }

    // -----------------------------------------------------------------------
    // GLA Angry Mob residual (nexus damages nearby enemies / SpawnBehavior members)
    // C++ SpawnBehavior: rapid-spawn SpawnNumber, replace on delay, last-member
    // death destroys nexus, computeAggregateStates MASKED.
    // Fail-closed: not full MobMemberSlavedUpdate / wander locomotor matrix.
    // -----------------------------------------------------------------------

    /// Host GLA Angry Mob residual registry (member expand + aggregate fire).
    pub fn angry_mobs(&self) -> &crate::game_logic::host_angry_mob::HostAngryMobRegistry {
        &self.angry_mobs
    }

    /// Bind an authored mob slave after canonical SpawnBehavior roster admission.
    pub(crate) fn on_canonical_spawn_child_created(
        &mut self,
        parent_id: ObjectId,
        child_id: ObjectId,
    ) {
        let is_mob_slave = self.objects.lookup(&child_id).is_some_and(|child| {
            self.objects.lookup(&parent_id).is_some_and(|parent| {
                parent.spawn_behavior.child_births().iter().any(|(id, birth)| {
                    *id == child_id && parent.spawn_behavior_child_birth_matches(*id, birth, child)
                })
            }) && child.get_template().receiving_client_template.as_ref().is_some_and(|template| {
                template.behavior_modules().iter().any(|module| {
                    module.name.as_str().eq_ignore_ascii_case("MobMemberSlavedUpdate")
                })
            })
        });
        if !is_mob_slave {
            return;
        }
        if let Some(child) = self.objects.get_mut(&child_id) {
            child.angry_mob_member = true;
            child.angry_mob_nexus_id = Some(parent_id);
        }
        self.construct_mob_member_slaved_update_state(child_id);
        self.angry_mobs.record_member_spawned(1);
    }
    /// C++ SpawnBehavior::computeAggregateStates for an authored aggregate parent.
    pub(crate) fn compute_spawn_behavior_aggregate(&mut self, parent_id: ObjectId) {
        let epoch = self.visual_world_epoch;
        let Some((birth, children, parent_level, spawn_number)) = self.objects.lookup(&parent_id)
            .and_then(|parent| {
                let spec = Self::resolve_host_spawn_behavior_spec(parent)?;
                parent.spawn_behavior.schedule.aggregate_health.then(|| (
                    parent.visual_object_generation,
                    parent.spawn_behavior.child_births(),
                    parent.experience.level,
                    spec.spawn_number,
                ))
            }) else { return; };
        let rank = crate::game_logic::host_unit_training::veterancy_rank;
        let mut sum_position = Vec3::ZERO;
        let mut sum_health = 0.0;
        let mut sum_max_health = 0.0;
        let mut count = 0u32;
        let mut self_tasking_count = 0u32;
        let mut somebody_is_selected = false;
        let mut somebody_is_not_selected = false;
        for (child_id, child_birth) in children.iter().copied() {
            if self.visual_world_epoch != epoch { return; }
            let Some(parent) = self.objects.lookup(&parent_id)
                .filter(|parent| parent.visual_object_generation == birth)
            else { return; };
            let Some(child) = self.objects.lookup(&child_id)
                .filter(|child| parent.spawn_behavior_child_birth_matches(child_id, &child_birth, child))
            else { continue; };
            // C++ scans the first SlavedUpdate interface before the veterancy
            // propagation. Ordinary SlavedUpdate is never self-tasking; the
            // MobMemberSlavedUpdate runtime flag is the only true case.
            if child.mob_member_self_tasking {
                self_tasking_count += 1;
            }
            let child_level = child.experience.level;
            let target = if rank(child_level) > rank(parent_level) {
                Some((parent_id, child_level))
            } else if rank(child_level) < rank(parent_level) {
                Some((child_id, parent_level))
            } else {
                None
            };
            if let Some((id, level)) = target {
                if let Err(error) = self.set_exact_veterancy_level_with_upgrade_callback(
                    id, level, &mut Default::default(),
                ) {
                    log::error!("{error}");
                }
            }
            if self.visual_world_epoch != epoch { return; }
            let Some(parent) = self.objects.lookup(&parent_id)
                .filter(|parent| parent.visual_object_generation == birth)
            else { return; };
            let Some(child) = self.objects.lookup(&child_id)
                .filter(|child| parent.spawn_behavior_child_birth_matches(child_id, &child_birth, child))
            else { continue; };
            sum_position += child.get_position();
            sum_health += child.health.current;
            sum_max_health += child.health.maximum;
            if child.status.selected {
                somebody_is_selected = true;
            } else {
                somebody_is_not_selected = true;
            }
            count += 1;
        }
        if self.visual_world_epoch != epoch { return; }
        let Some(parent) = self.objects.get_mut(&parent_id)
            .filter(|parent| parent.visual_object_generation == birth)
        else { return; };
        parent.spawn_behavior.schedule.self_tasking_spawn_count = self_tasking_count;
        let parent_selected = parent.status.selected;
        let _ = parent;

        // C++ selection propagation: when any live spawn is selected and
        // either the parent or another spawn is not, unselected spawns are
        // selected in m_spawnIDs order, followed by the parent. The direct UI
        // selection has no mass-selectable gate; the accompanying logical
        // selection does (GameLogic::selectObject with createNewSelection=false).
        if somebody_is_selected && (!parent_selected || somebody_is_not_selected) {
            let mut propagated = false;
            if somebody_is_not_selected {
                for (child_id, child_birth) in children.iter().copied() {
                    if self.visual_world_epoch != epoch { return; }
                    let valid_unselected = self
                        .objects
                        .lookup(&parent_id)
                        .zip(self.objects.lookup(&child_id))
                        .is_some_and(|(parent, child)| {
                            parent.visual_object_generation == birth
                                && parent.spawn_behavior_child_birth_matches(child_id, &child_birth, child)
                                && !child.status.selected
                        });
                    if valid_unselected && self.admit_spawn_aggregate_drawable_selection(child_id) {
                        propagated = true;
                    }
                }
            }
            if self.visual_world_epoch != epoch { return; }
            let parent_needs_selection = self
                .objects
                .lookup(&parent_id)
                .is_some_and(|parent| parent.visual_object_generation == birth && !parent.status.selected);
            if parent_needs_selection && self.admit_spawn_aggregate_drawable_selection(parent_id) {
                propagated = true;
            }
            if propagated {
                let mut voice_ids = Vec::new();
                for (child_id, child_birth) in children.iter().copied() {
                    let valid_selected = self
                        .objects
                        .lookup(&parent_id)
                        .zip(self.objects.lookup(&child_id))
                        .is_some_and(|(parent, child)| {
                            parent.visual_object_generation == birth
                                && parent.spawn_behavior_child_birth_matches(child_id, &child_birth, child)
                                && child.status.selected
                        });
                    if valid_selected {
                        voice_ids.push(child_id);
                    }
                }
                if self.objects.lookup(&parent_id).is_some_and(|parent| {
                    parent.visual_object_generation == birth && parent.status.selected
                }) {
                    voice_ids.push(parent_id);
                }
                self.queue_create_selected_group_voice(&voice_ids);
            }
        }

        if self.visual_world_epoch != epoch { return; }
        let Some(parent) = self.objects.get_mut(&parent_id)
            .filter(|parent| parent.visual_object_generation == birth)
        else { return; };
        let offset = sum_position / count as f32 - parent.get_position();
        parent.health_box_offset = [offset.x, offset.y, offset.z];
        let percent = if count == 0 {
            0
        } else {
            let perfect_health = sum_max_health / count as f32 * spawn_number as f32;
            (100.0 * sum_health / perfect_health) as i32
        };
        parent.set_initial_health_percent(percent);
        // SpawnBehavior.cpp:996 uses Object::setStatus, not maskObject: this
        // sets the MASKED bit without the maskObject deselection side effect.
        parent.status.masked = true;
    }


    /// MobMemberSlavedUpdate residual: members follow nexus position.
    pub fn update_angry_mob_member_follow(&mut self) {
        self.update_angry_mob_member_follow_with_effects(&mut Default::default())
    }

    pub(crate) fn update_angry_mob_member_follow_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Err(error) = self.update_mob_member_slaved_updates_with_effects(effects) {
            log::error!("MobMemberSlavedUpdate failed: {error}");
        }
    }

    /// C++ `PartitionFilterLiveMapEnemies` / `findClosestEnemy`: ENEMIES only
    /// (`Object::getRelationship`). Missing owners fall back to leftover
    /// `is_angry_mob_hostile_team` (faction residual).
    fn angry_mob_relationship_enemies_from_maps(
        team_factory: &gamelogic::team::TeamFactoryHandle,
        players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
        objects: crate::game_logic::HostObjectRead<'_>,
        source_id: ObjectId,
        source_team: Team,
        target_id: ObjectId,
        target_team: Team,
    ) -> bool {
        use crate::game_logic::host_angry_mob::is_angry_mob_hostile_team;
        match (objects.lookup(&source_id), objects.lookup(&target_id)) {
            (Some(src), Some(tgt))
                if src.owner_player_id.is_some() && tgt.owner_player_id.is_some() =>
            {
                Self::object_relationship_from_owners(
                    team_factory,
                    players,
                    src.owner_player_id,
                    &src.team_instance_name,
                    tgt.owner_player_id,
                    &tgt.team_instance_name,
                ) == game_engine::common::game_common::Relationship::Enemies
            }
            _ => is_angry_mob_hostile_team(
                source_team == Team::Neutral,
                target_team == source_team,
                target_team == Team::Neutral,
            ),
        }
    }

    pub fn update_angry_mobs(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_angry_mobs_with_effects(&mut Default::default())
    }

    pub(crate) fn update_angry_mobs_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_angry_mob::{ANGRY_MOB_FIRE_AUDIO, UPGRADE_GLA_ARM_THE_MOB};

        let frame = self.frame;

        // Living residual nexus sources.
        let living: Vec<(ObjectId, Team, Vec3, u64)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() || !obj.spawn_behavior.child_births().into_iter().any(|(child_id, birth)| {
                    self.objects.lookup(&child_id).is_some_and(|child| {
                        obj.spawn_behavior_child_birth_matches(child_id, &birth, child)
                            && child.angry_mob_member
                            && child.angry_mob_nexus_id == Some(*id)
                            && child.is_alive()
                    })
                }) {
                    return None;
                }
                if obj.status.under_construction || obj.construction_percent + 0.001 < 1.0 {
                    return None;
                }
                if obj.status.disabled_unmanned
                    || obj.status.disabled_hacked
                    || obj.status.disabled_emp
                    || obj.status.disabled_subdued
                {
                    return None;
                }
                Some((*id, obj.team, obj.get_position(), obj.visual_object_generation))
            })
            .collect();

        self.angry_mobs.sync_mobs(&living, frame);

        self.update_angry_mob_member_follow_with_effects(effects);


        if self.angry_mobs.active_count() == 0 {
            return Ok(());
        }

        // Candidates for residual aggregate fire.
        // C++ member weapons AntiAir=No (`Weapon.cpp:287` WEAPON_ANTI_GROUND).
        // Leftover `get_victim_anti_mask` already matches; live
        // `weapon_target_anti_mask` is the same exclusive mask. KindOf::Aircraft
        // is residual-air so jets without AIRBORNE_TARGET still miss.
        use crate::game_logic::host_angry_mob::angry_mob_possible_to_attack;
        let candidates: Vec<(ObjectId, Vec3, Team, bool, bool, bool, bool)> = self
            .objects
            .registered()
            .map(|(id, obj)| {
                let air_ok = angry_mob_possible_to_attack(
                    obj.is_kind_of(KindOf::Aircraft) || obj.object_type == ObjectType::Aircraft,
                    obj.status.airborne_target,
                    obj.weapon_target_anti_mask(),
                );
                let combat_kind = air_ok
                    && (obj.is_kind_of(KindOf::Attackable)
                        || obj.is_kind_of(KindOf::Structure)
                        || obj.is_kind_of(KindOf::Infantry)
                        || obj.is_kind_of(KindOf::Vehicle)
                        || obj.object_type == ObjectType::Building
                        || obj.object_type == ObjectType::Infantry
                        || obj.object_type == ObjectType::Vehicle);
                (
                    *id,
                    obj.get_position(),
                    obj.team,
                    obj.is_alive(),
                    combat_kind,
                    obj.status.under_construction,
                    crate::game_logic::host_angry_mob::angry_mob_skips_stealthed_undetected(
                        obj.status.stealthed,
                        obj.status.detected,
                        obj.status.disguised,
                    ),
                )
            })
            .collect();

        // ArmTheMob upgrade residual per team (any player on that team).
        let armed_teams: std::collections::HashSet<Team> = self
            .players
            .values()
            .filter(|p| p.has_unlocked_upgrade(UPGRADE_GLA_ARM_THE_MOB))
            .map(|p| p.team)
            .collect();

        // C++ getNextMoodTarget → findClosestEnemy: player ENEMIES, not
        // faction Team. 2v2 GLA+China Allies skipped; FFA same-faction hits.
        let objects = self.objects.read();
        let players = &self.players;
        let plans = self.angry_mobs.plan_due_ticks_with_enemies(
            frame,
            &candidates,
            |team| armed_teams.contains(&team),
            |mob_id, mob_team, tgt_id, tgt_team| {
                Self::angry_mob_relationship_enemies_from_maps(
                    &self.team_factory,
                    players,
                    objects,
                    mob_id,
                    mob_team,
                    tgt_id,
                    tgt_team,
                )
            },
            |mob_id| {
                let Some(parent) = objects.lookup(&mob_id) else { return Vec::new(); };
                parent.spawn_behavior.child_births().into_iter().filter_map(|(id, birth)| {
                    let child = objects.lookup(&id)?;
                    (parent.spawn_behavior_child_birth_matches(id, &birth, child)
                        && child.angry_mob_member && child.is_alive()
                        && !child.status.destroyed && !child.status.effectively_dead)
                        .then(|| child.get_position())
                }).collect()
            },
        );

        for mut plan in plans {
            plan.hits.retain(|hit| {
                self.objects
                    .lookup(&hit.target_id)
                    .map(|o| o.is_alive() && !o.is_effectively_stealthed())
                    .unwrap_or(false)
            });
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
            let mut audio_pos: Option<Vec3> = None;

            // Rock/molotov lob residual toward primary hit target.
            if let Some(first) = plan.hits.first() {
                use crate::game_logic::host_angry_mob::angry_mob_projectile_kind_for_tick;
                let kind = angry_mob_projectile_kind_for_tick(frame);
                let from = self
                    .objects
                    .lookup(&plan.mob_id)
                    .map(|o| o.get_position())
                    .unwrap_or(Vec3::ZERO);
                let aim = self
                    .objects
                    .lookup(&first.target_id)
                    .map(|o| o.get_position())
                    .unwrap_or(from);
                let _ = self.spawn_angry_mob_projectile_with_effects(
                    plan.mob_id,
                    from,
                    aim,
                    Some(first.target_id),
                    kind,
                    effects,
                );
            }

            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() || target.is_effectively_stealthed() {
                        continue;
                    }
                    if audio_pos.is_none() {
                        audio_pos = Some(target.get_position());
                    }
                    let killed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = crate::game_logic::armor::damage_type_from_legacy_name(crate::game_logic::host_angry_mob::ANGRY_MOB_PISTOL_DAMAGE_TYPE);
                        self.apply_residual_damage_owned_with_effects(owned_victim_id, hit.damage, Some(plan.mob_id), owned_damage_type, crate::game_logic::armor::death_type_from_legacy_name(crate::game_logic::host_angry_mob::ANGRY_MOB_PISTOL_DEATH_TYPE), None, effects)
                    }?;
                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects);
            }

            let had_hits = applications > 0;
            self.angry_mobs.record_tick_complete(
                plan.mob_id,
                total_damage,
                applications,
                destroyed,
                frame,
                had_hits,
            );

            // Mark nexus as residual-attacking when it dealt damage (AI state residual).
            if had_hits {
                let first_target = plan.hits.first().map(|h| h.target_id);
                if let Some(mob) = self.objects.get_mut(&plan.mob_id) {
                    mob.set_status_attacking(true);
                    {
                        if let Some(tid) = first_target {
                            mob.target = Some(tid);
                        }
                        mob.set_ai_state(
                            AIState::Attacking,
                            self.frame,
                            &mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ),
                        );
                    }
                }
                let muzzle = self
                    .objects
                    .lookup(&plan.mob_id)
                    .map(|m| m.get_position())
                    .unwrap_or(Vec3::ZERO);
                let impact = audio_pos.or(Some(muzzle));
                let _ = self.combat_particles.spawn_weapon_fire_fx(
                    muzzle,
                    impact,
                    frame,
                    plan.mob_id,
                    None,
                );
                self.queue_audio_event(
                    AudioEventRequest::new(ANGRY_MOB_FIRE_AUDIO)
                        .with_object(plan.mob_id)
                        .with_position(muzzle)
                        .with_priority(150),
                );
            }
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // America Aurora dive bomb residual (delayed FuelAir / AuroraBomb area damage)
    // Fail-closed: not full AuroraBombLocomotor / HeightDieUpdate / gas OCL path.
    // -----------------------------------------------------------------------

    /// Host Aurora dive-bomb residual registry.
    pub fn aurora_bombs(&self) -> &crate::game_logic::host_aurora_bomb::HostAuroraBombRegistry {
        &self.aurora_bombs
    }

    /// Queue a residual Aurora dive bomb at target. Returns mission id.
    ///
    /// Retail path: AuroraBombWeapon → AuroraBomb projectile dive, or
    /// AirF/SupW FuelAir bomb → gas → detonation weapon.
    /// Host residual collapses projectile/gas into delayed area damage.
    /// C++ AuroraBomb SpecialObject residual (AuroraBombLocomotor guided drop).
    pub fn spawn_aurora_bomb_projectile(
        &mut self,
        mission_id: u32,
        source_id: ObjectId,
        source_owner_player_id: Option<u32>,
        from: glam::Vec3,
        aim: glam::Vec3,
        projectile_name: &str,
    ) -> Option<ObjectId> {
        self.spawn_aurora_bomb_projectile_with_effects(
            mission_id,
            source_id,
            source_owner_player_id,
            from,
            aim,
            projectile_name,
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_aurora_bomb_projectile_with_effects(
        &mut self,
        mission_id: u32,
        source_id: ObjectId,
        source_owner_player_id: Option<u32>,
        from: glam::Vec3,
        aim: glam::Vec3,
        projectile_name: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_aurora_bomb::{
            AURORA_BOMB_HEIGHT_DIE_TARGET, AURORA_BOMB_LOCO_MIN_SPEED, AURORA_BOMB_LOCO_SPEED,
            AURORA_BOMB_PROJECTILE, AURORA_BOMB_PROJECTILE_MAX_HEALTH,
        };
        use crate::game_logic::host_height_die::HostHeightDieData;
        use crate::game_logic::{KindOf, ThingTemplate};

        let name = if projectile_name.is_empty() {
            AURORA_BOMB_PROJECTILE
        } else {
            projectile_name
        };
        if !self.templates.contains_key(name) {
            let mut t = ThingTemplate::new(name);
            t.add_kind_of(KindOf::Projectile)
                .set_health(AURORA_BOMB_PROJECTILE_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates.insert(name.to_string(), t);
        }
        let team = self
            .objects
            .lookup(&source_id)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        // Drop slightly below the aircraft so freefall/guidance is visible.
        let mut start = from;
        if start.y < aim.y + 30.0 {
            start.y = aim.y + 80.0;
        } else {
            start.y -= 5.0;
        }
        let pid = self.create_object_for_owner_or_team_with_effects(
            name,
            team,
            source_owner_player_id,
            start,
            None,
            effects,
        )?;
        let speed = AURORA_BOMB_LOCO_SPEED / 30.0;
        let min_speed = AURORA_BOMB_LOCO_MIN_SPEED / 30.0;
        let to_aim = aim - start;
        let dist = to_aim.length().max(0.001);
        let dir = to_aim / dist;
        let mut vel = dir * speed.max(min_speed);
        // Bias downward residual (dive bomb).
        vel.y = vel.y.min(-min_speed * 0.35);
        if let Some(o) = self.objects.get_mut(&pid) {
            o.aurora_bomb_projectile = true;
            o.aurora_bomb_aim = Some([aim.x, aim.y, aim.z]);
            o.aurora_bomb_mission_id = Some(mission_id);
            o.note_producer(source_id);
            o.health.maximum = AURORA_BOMB_PROJECTILE_MAX_HEALTH;
            Self::write_object_health_authority_aware(
                o,
                AURORA_BOMB_PROJECTILE_MAX_HEALTH,
                &mut self.health_events,
            );
            o.movement.velocity = vel;
            o.set_orientation_with_partition_owner(dir.z.atan2(dir.x), &mut self.partition_manager);
            if o.native_lifecycle.is_none() {
                o.height_die = Some(HostHeightDieData::with_target(
                    AURORA_BOMB_HEIGHT_DIE_TARGET,
                    true,
                    self.frame.saturating_add(1),
                ));
            }
            o.ensure_height_die(self.frame);
        }
        self.aurora_bombs.record_projectile_spawn();
        Some(pid)
    }

    pub fn update_aurora_bomb_projectiles(&mut self) {
        self.update_aurora_bomb_projectiles_with_effects(&mut Default::default())
    }

    pub(crate) fn update_aurora_bomb_projectiles_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.frame;
        use crate::game_logic::host_aurora_bomb::{
            AURORA_BOMB_LOCO_MIN_SPEED, AURORA_BOMB_LOCO_SPEED,
        };
        // Drop shells whose mission already completed residual detonation.
        let mut stale = Vec::new();
        let mut flying = Vec::new();
        for (id, object) in self.objects.registered() {
            if !object.aurora_bomb_projectile || !object.is_alive() {
                continue;
            }
            if object
                .aurora_bomb_mission_id
                .is_some_and(|mission| !self.aurora_bombs.has_mission(mission))
            {
                stale.push(*id);
            } else {
                flying.push(*id);
            }
        }
        let removed_stale = !stale.is_empty();
        for id in stale {
            if let Some(o) = self.objects.get_mut(&id) {
                o.aurora_bomb_projectile = false;
                // Wave 753: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
            }
            let team = self.objects.lookup(&id).map(|o| o.team);
            let _ = self.mark_object_for_destruction_with_effects(id, team, effects);
        }
        let speed = AURORA_BOMB_LOCO_SPEED / 30.0;
        let min_speed = AURORA_BOMB_LOCO_MIN_SPEED / 30.0;
        if removed_stale {
            // Shell destruction callbacks can change which projectiles fly.
            flying.clear();
            flying.extend(
                self.objects
                    .registered()
                    .filter(|(_, object)| object.aurora_bomb_projectile && object.is_alive())
                    .map(|(id, _)| *id),
            );
        }
        let mut arrived: Vec<ObjectId> = Vec::new();
        for id in flying {
            let (aim, pos) = {
                let Some(o) = self.objects.lookup(&id) else {
                    continue;
                };
                let aim = o
                    .aurora_bomb_aim
                    .map(|a| glam::Vec3::new(a[0], a[1], a[2]))
                    .unwrap_or_else(|| o.get_position());
                (aim, o.get_position())
            };
            let to_aim = aim - pos;
            let dist = to_aim.length();
            let vel = if dist > 0.001 {
                let mut v = to_aim.normalize() * speed.max(min_speed);
                // Keep dive component while high.
                if pos.y > aim.y + 10.0 {
                    v.y = v.y.min(-min_speed * 0.5);
                }
                v
            } else {
                glam::Vec3::new(0.0, -speed, 0.0)
            };
            if let Some(o) = self.objects.get_mut(&id) {
                o.movement.velocity = vel;
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, pos + vel, tree_move_frame, effects) {
                    continue;
                }
                let Some(o) = self.objects.get_mut(&id) else { continue };
                o.set_orientation_with_partition_owner(
                    vel.z.atan2(vel.x),
                    &mut self.partition_manager,
                );
            }
            let new_pos = pos + vel;
            let near = glam::Vec3::new(aim.x - new_pos.x, 0.0, aim.z - new_pos.z).length() < 8.0
                && new_pos.y <= aim.y + 12.0;
            let height_die = self
                .objects
                .get_mut(&id)
                .map(|o| o.tick_height_die(self.frame, 0.0))
                .unwrap_or(false);
            if near || height_die {
                arrived.push(id);
            }
        }
        for id in arrived {
            // Snap to aim residual and mark dead; detonation is mission-timer driven.
            if let Some(o) = self.objects.get_mut(&id) {
                if let Some(a) = o.aurora_bomb_aim {
                    let _ = o;
                    if !self.set_owned_object_position_with_effects(
                        id, glam::Vec3::new(a[0], a[1], a[2]), tree_move_frame, effects,
                    ) {
                        continue;
                    }
                }
                let Some(o) = self.objects.get_mut(&id) else { continue };
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                o.aurora_bomb_projectile = false;
            }
            let team = self.objects.lookup(&id).map(|o| o.team);
            let _ = self.mark_object_for_destruction_with_effects(id, team, effects);
        }
    }

    pub fn queue_aurora_bomb(
        &mut self,
        kind: crate::game_logic::host_aurora_bomb::HostAuroraBombKind,
        source_object: ObjectId,
        source_team: Team,
        target_position: Vec3,
    ) -> u32 {
        self.queue_aurora_bomb_with_effects(
            kind,
            source_object,
            source_team,
            target_position,
            &mut Default::default(),
        )
    }

    pub(crate) fn queue_aurora_bomb_with_effects(
        &mut self,
        kind: crate::game_logic::host_aurora_bomb::HostAuroraBombKind,
        source_object: ObjectId,
        source_team: Team,
        target_position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> u32 {
        use crate::game_logic::host_aurora_bomb::AURORA_BOMB_LAUNCH_AUDIO;

        let frame = self.frame;
        let source_owner_player_id = self
            .objects
            .lookup(&source_object)
            .and_then(|object| self.player_owner_for_host_object(object));
        let id = self.aurora_bombs.queue_for_owner(
            kind,
            source_object,
            source_team,
            source_owner_player_id,
            target_position,
            frame,
        );

        // C++ AuroraBomb SpecialObject residual (guided drop under aircraft).
        let from = self
            .objects
            .lookup(&source_object)
            .map(|o| o.get_position())
            .unwrap_or(target_position);
        let _ = self.spawn_aurora_bomb_projectile_with_effects(
            id,
            source_object,
            source_owner_player_id,
            from,
            target_position,
            kind.projectile_object_name(),
            effects,
        );

        self.queue_audio_event(
            AudioEventRequest::new(kind.activate_audio())
                .with_object(source_object)
                .with_position(target_position)
                .with_priority(170),
        );
        // hq-2qedt.126: no launch muzzle here; callers run inside the
        // accepted-shot path where shared dispatch already plays FireFX once.
        let _ = frame;
        let _ = AURORA_BOMB_LAUNCH_AUDIO; // name residual documented via activate_audio
        id
    }

    /// Advance pending Aurora dive bombs to impact and apply area damage.
    /// C++ CreateObjectDie OCL_AuroraBombExplode / SupW FuelAir gas SpecialObject residual.
    pub fn spawn_aurora_fuel_air_gas_object(
        &mut self,
        kind: crate::game_logic::host_aurora_bomb::HostAuroraBombKind,
        source_object: ObjectId,
        source_team: Team,
        source_owner_player_id: Option<u32>,
        position: Vec3,
    ) -> Option<ObjectId> {
        self.spawn_aurora_fuel_air_gas_object_with_effects(
            kind,
            source_object,
            source_team,
            source_owner_player_id,
            position,
            &mut Default::default(),
        )
    }

    pub(crate) fn spawn_aurora_fuel_air_gas_object_with_effects(
        &mut self,
        kind: crate::game_logic::host_aurora_bomb::HostAuroraBombKind,
        source_object: ObjectId,
        source_team: Team,
        source_owner_player_id: Option<u32>,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_fuel_air_gas_slow_death::FUEL_AIR_GAS_MAX_HEALTH;
        use crate::game_logic::{KindOf, ThingTemplate};

        let gas_name = kind.fuel_air_gas_object_name()?;
        if !self.templates.contains_key(gas_name) {
            let mut t = ThingTemplate::new(gas_name);
            t.add_kind_of(KindOf::Immobile)
                .set_health(FUEL_AIR_GAS_MAX_HEALTH)
                .set_cost(0, 0);
            self.templates.insert(gas_name.to_string(), t);
        }
        let place = Vec3::new(position.x, position.y.max(0.0) + 20.0, position.z);
        let gid = self.create_object_for_owner_or_team_with_effects(
            gas_name,
            source_team,
            source_owner_player_id,
            place,
            None,
            effects,
        )?;
        if let Some(o) = self.objects.get_mut(&gid) {
            o.note_producer(source_object);
            o.health.maximum = FUEL_AIR_GAS_MAX_HEALTH;
            Self::write_object_health_authority_aware(
                o,
                FUEL_AIR_GAS_MAX_HEALTH,
                &mut self.health_events,
            );
            o.movement.max_speed = 0.0;
            o.weapon = None;
            o.secondary_weapon = None;
            o.ensure_fuel_air_gas_slow_death(self.frame);
        }
        if self
            .objects
            .lookup(&gid)
            .and_then(|o| o.fuel_air_gas_slow_death.as_ref())
            .is_some()
        {
            self.fuel_air_gas_reg.record_install();
        }
        self.aurora_fuel_air_gas_spawned = self.aurora_fuel_air_gas_spawned.saturating_add(1);
        Some(gid)
    }

    pub(in super::super) fn update_aurora_bombs(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_aurora_bombs_with_effects(&mut Default::default())
    }

    pub(in super::super) fn update_aurora_bombs_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.aurora_bombs.clear_frame_events();

        let plans = self.aurora_bombs.plan_due_impacts_with_objects(self.frame, || {
            self.objects
                .registered()
                .map(|(id, obj)| (*id, obj.get_position(), obj.team, obj.is_alive()))
                .collect::<Vec<_>>()
        });

        for plan in plans {
            // FuelAir: CreateObjectDie gas SpecialObject carries SlowDeath detonation.
            if plan.kind.is_fuel_air() {
                let gas_id = self.spawn_aurora_fuel_air_gas_object_with_effects(
                    plan.kind,
                    plan.source_object,
                    plan.source_team,
                    plan.source_owner_player_id,
                    plan.target_position,
                    effects,
                );
                // Impact cue residual (bomb shell break / ignite path).
                let _ = self.combat_particles.spawn(
                    CombatParticleKind::DeathExplosion,
                    plan.target_position,
                    self.frame,
                    Some(plan.source_object),
                    None,
                );
                self.queue_audio_event(
                    AudioEventRequest::new(plan.kind.impact_audio())
                        .with_object(plan.source_object)
                        .with_position(plan.target_position)
                        .with_priority(200),
                );
                self.aurora_bombs.record_impact_complete(
                    plan.mission_id,
                    0.0,
                    if gas_id.is_some() { 1 } else { 0 },
                    0,
                );
                let _ = gas_id;
                continue;
            }

            let mut total_damage = 0.0_f32;
            let mut objects_hit = 0_u32;
            let mut objects_destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();

            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() {
                        continue;
                    }
                    // BodyModule last_damage_source residual for cash bounty killer.
                    let destroyed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = crate::game_logic::combat::DamageType::Unresistable;
                        self.apply_residual_damage_owned_with_effects(
                            owned_victim_id,
                            hit.damage,
                            Some(plan.source_object),
                            owned_damage_type,
                            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                                owned_damage_type,
                            ),
                            None,
                            effects,
                        )
                    }?;
                    total_damage += hit.damage;
                    objects_hit += 1;
                    if destroyed {
                        objects_destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects);
            }

            // Impact feedback residual: explosion particle + audio at epicenter.
            let _ = self.combat_particles.spawn(
                CombatParticleKind::DeathExplosion,
                plan.target_position,
                self.frame,
                Some(plan.source_object),
                None,
            );
            self.queue_audio_event(
                AudioEventRequest::new(plan.kind.impact_audio())
                    .with_object(plan.source_object)
                    .with_position(plan.target_position)
                    .with_priority(200),
            );

            self.aurora_bombs.record_impact_complete(
                plan.mission_id,
                total_damage,
                objects_hit,
                objects_destroyed,
            );

            log::info!(
                "Host Aurora {} bomb {} completed at {:?} (dmg={:.1}, hit={}, killed={})",
                plan.kind.label(),
                plan.mission_id,
                plan.target_position,
                total_damage,
                objects_hit,
                objects_destroyed
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod spawn_behavior_parity {
    use super::*;
    use crate::game_logic::Team;
    use crate::game_logic::host_angry_mob::{
        ANGRY_MOB_EXIT_DELAY_FRAMES, ANGRY_MOB_EXPAND_INTERVAL_FRAMES, ANGRY_MOB_INITIAL_MEMBERS,
        ANGRY_MOB_MAX_MEMBERS, ANGRY_MOB_MEMBER_TEMPLATES,
    };

    fn make_nexus_logic() -> (GameLogic, ObjectId) {
        make_nexus_logic_with_member_fields("")
    }

    fn make_nexus_logic_with_member_fields(member_fields: &str) -> (GameLogic, ObjectId) {
        // Literal retail fields: SpawnNumber10/InitialBurst5, Queue exit5000ms,
        // replacement30000ms at30 logic FPS. Do not derive the oracle solely
        // from the production constants used by the host registry.
        assert_eq!(
            (
                ANGRY_MOB_MAX_MEMBERS,
                ANGRY_MOB_INITIAL_MEMBERS,
                ANGRY_MOB_EXIT_DELAY_FRAMES,
                ANGRY_MOB_EXPAND_INTERVAL_FRAMES
            ),
            (10, 5, 150, 900)
        );
        assert_eq!(
            ANGRY_MOB_MEMBER_TEMPLATES,
            &[
                "GLAInfantryAngryMobPistol01",
                "GLAInfantryAngryMobRock02",
                "GLAInfantryAngryMobMolotov02",
                "GLAInfantryAngryMobPistol03",
                "GLAInfantryAngryMobRock04",
                "GLAInfantryAngryMobMolotov02",
                "GLAInfantryAngryMobPistol05",
            ]
        );
        let members = ANGRY_MOB_MEMBER_TEMPLATES
            .iter()
            .map(|name| format!("    SpawnTemplateName = {name}\n"))
            .collect::<String>();
        let mut source = format!(
            "Object GLAInfantryAngryMobNexus\nKindOf = INFANTRY SELECTABLE\nBody = ImmortalBody NexusBody\nMaxHealth = 99999\nInitialHealth = 99999\nEnd\nBehavior = AIUpdateInterface NexusAI\nEnd\nBehavior = SpawnBehavior NexusSpawn\nSpawnNumber = 10\nSpawnReplaceDelay = 30000\n{members}ExitByBudding = Yes\nInitialBurst = 5\nOneShot = No\nAggregateHealth = Yes\nSlavesHaveFreeWill = No\nEnd\nBehavior = QueueProductionExitUpdate NexusExit\nUnitCreatePoint = X:0 Y:0 Z:0\nNaturalRallyPoint = X:0 Y:0 Z:0\nExitDelay = 5000\nInitialBurst = 5\nEnd\nEnd\n"
        );
        let mut defined = std::collections::HashSet::new();
        for name in ANGRY_MOB_MEMBER_TEMPLATES {
            if defined.insert(*name) {
                source.push_str(&format!(
                    "Object {name}\nKindOf = INFANTRY SELECTABLE IGNORED_IN_GUI CAN_ATTACK\nVisionRange = 120\nBody = ActiveBody MemberBody\nMaxHealth = 50\nInitialHealth = 50\nEnd\nLocomotor = SET_NORMAL BasicHumanLocomotor\nLocomotor = SET_WANDER BasicHumanLocomotor\nLocomotor = SET_PANIC BasicHumanLocomotor\nBehavior = AIUpdateInterface MemberAI\nEnd\nWeaponSet\nConditions = None\nWeapon = PRIMARY MobMemberTestGun\nEnd\nBehavior = MobMemberSlavedUpdate MemberSlave\n{member_fields}End\nEnd\n"
                ));
            }
        }
        source.push_str("Object AngryMobTestVictim\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody VictimBody\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n");
        let content = crate::assets::ReceivingObjectContent::from_sources([(
            "owned-mob-spawn.ini".into(),
            source,
        )])
        .unwrap();
        let mut logic = GameLogic::new();
        logic.set_ai_definition_base(game_engine::common::ini::AIData {
            guard_outer_modifier_ai:
                crate::game_logic::host_radar_stealth_vision_residual::VISION_GUARD_OUTER_MODIFIER_AI_RESIDUAL,
            ..Default::default()
        });
        logic
            .admit_locomotor_definitions(
                crate::game_logic::locomotor_bootstrap::default_host_locomotor_store(),
            )
            .expect("owned locomotor baseline");
        let mut member_gun = generals_sim::weapon::WeaponDefinition::new("MobMemberTestGun".into());
        member_gun.primary_damage = 1.0;
        member_gun.attack_range = 120.0;
        member_gun.min_delay_between_shots = 30;
        member_gun.max_delay_between_shots = 30;
        logic
            .admit_receiving_weapon_snapshot(vec![("MobMemberTestGun".into(), member_gun)])
            .unwrap();
        logic.admit_receiving_module_content(content).unwrap();
        // The map-object filter deliberately omits the authored nexus. Resolve
        // its existing receiving definition lazily before this explicit birth.
        assert!(logic.ensure_host_spawn_template("GLAInfantryAngryMobNexus"));
        // CPP SpawnBehavior::update uses currentTime > replacementTime;
        // offer a real nonzero frame instead of treating frame0 as all due.
        logic.frame = 1;
        let nid = logic
            .create_object(
                "GLAInfantryAngryMobNexus",
                Team::GLA,
                glam::Vec3::new(0.0, 0.0, 0.0),
            )
            .expect("nexus");
        if let Some(o) = logic.objects.get_mut(&nid) {
            o.construction_percent = 1.0;
            o.status.under_construction = false;
        }
        (logic, nid)
    }

    fn tick_spawn_modules(logic: &mut GameLogic, nid: ObjectId) {
        let parent = logic.host_object(nid).unwrap();
        let metadata = parent.get_template().production_exit_metadata.unwrap();
        let before_spawn = parent.get_template().queue_exit_precedes_spawn_behavior();
        if before_spawn {
            logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
        }
        logic.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
        if !before_spawn {
            logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
        }
    }

    fn fill_initial_members(logic: &mut GameLogic, nid: ObjectId) {
        let first = logic.frame;
        tick_spawn_modules(logic, nid);
        logic.update_angry_mobs().unwrap();
        assert_eq!(
            live_members(logic, nid).len() as u32,
            ANGRY_MOB_INITIAL_MEMBERS
        );
        // Both SpawnBehavior and QueueProductionExitUpdate count visits, not
        // elapsed frame numbers. Tick them in authored module order each frame.
        for frame in first + 1..=first + ANGRY_MOB_EXIT_DELAY_FRAMES * ANGRY_MOB_MAX_MEMBERS {
            logic.frame = frame;
            tick_spawn_modules(logic, nid);
            logic.update_angry_mobs().unwrap();
            if live_members(logic, nid).len() as u32 == ANGRY_MOB_MAX_MEMBERS {
                return;
            }
        }
        assert_eq!(live_members(logic, nid).len() as u32, ANGRY_MOB_MAX_MEMBERS);
    }

    fn live_members(logic: &GameLogic, nid: ObjectId) -> Vec<ObjectId> {
        let Some(parent) = logic.host_object(nid) else { return Vec::new(); };
        parent.spawn_behavior.child_births().into_iter().filter_map(|(id, birth)| {
            let child = logic.host_object(id)?;
            (parent.spawn_behavior_child_birth_matches(id, &birth, child)
                && child.angry_mob_member && child.is_alive() && !child.status.destroyed)
                .then_some(id)
        }).collect()
    }

    fn kill_member(logic: &mut GameLogic, mid: ObjectId) {
        logic.apply_host_damage(mid, 1000.0).unwrap();
    }

    #[test]
    fn authored_slave_capability_binds_without_template_name_or_health_overrides() {
        let source = "Object GenericSpawner\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 500\nInitialHealth = 500\nEnd\nBehavior = SpawnBehavior Spawn\nSpawnNumber = 1\nSpawnTemplateName = GenericSlave\nInitialBurst = 1\nEnd\nBehavior = QueueProductionExitUpdate Exit\nInitialBurst = 1\nEnd\nEnd\nObject GenericSlave\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 73\nInitialHealth = 41\nEnd\nBehavior = MobMemberSlavedUpdate Slave\nEnd\nEnd\n";
        let content = crate::assets::ReceivingObjectContent::from_sources([
            ("generic-mob-slave.ini".into(), source.into())
        ]).unwrap();
        let mut world = GameLogic::new();
        world.admit_receiving_module_content(content).unwrap();
        assert!(world.ensure_host_spawn_template("GenericSpawner"));
        world.frame = 1;
        let parent = world.create_object("GenericSpawner", Team::GLA, Vec3::ZERO).unwrap();
        world.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
        let children = live_members(&world, parent);
        assert_eq!(children.len(), 1);
        let child = world.host_object(children[0]).unwrap();
        assert_eq!(child.angry_mob_nexus_id, Some(parent));
        assert_eq!(child.producer_id, Some(parent));
        assert_eq!(child.health.maximum, 73.0);
        assert_eq!(child.health.current, 41.0);
        world.compute_spawn_behavior_aggregate(parent);
        let ordinary_parent = world.host_object(parent).unwrap();
        assert!(!ordinary_parent.status.masked);
        assert_eq!(ordinary_parent.health.current, 500.0);
    }

    #[test]
    fn initial_burst_waits_for_queue_exit_on_real_module_visits() {
        let (mut world, nid) = make_nexus_logic();
        tick_spawn_modules(&mut world, nid);
        assert_eq!(live_members(&world, nid).len(), 5);
        for frame in 2..=151 {
            world.frame = frame;
            tick_spawn_modules(&mut world, nid);
            if frame >= 149 {
                assert_eq!(
                    live_members(&world, nid).len(),
                    if frame == 151 { 6 } else { 5 },
                    "frame {frame}"
                );
            }
        }
    }

    #[test]
    fn rapid_spawn_all_spawn_number_then_replace_delay() {
        // CPP SpawnBehavior owns10 slots; QueueProductionExitUpdate gates the
        // first5 and later150-frame exits (reserveDoor/isFreeToExit/budding).
        let (mut logic, nid) = make_nexus_logic();
        fill_initial_members(&mut logic, nid);
        let members = live_members(&logic, nid);
        assert_eq!(members.len() as u32, ANGRY_MOB_MAX_MEMBERS);
        let mut births = members.clone();
        births.sort_unstable();
        assert_eq!(
            births
                .iter()
                .map(|id| logic.host_object(*id).unwrap().template_name.as_str())
                .collect::<Vec<_>>(),
            vec![
                "GLAInfantryAngryMobPistol01",
                "GLAInfantryAngryMobRock02",
                "GLAInfantryAngryMobMolotov02",
                "GLAInfantryAngryMobPistol03",
                "GLAInfantryAngryMobRock04",
                "GLAInfantryAngryMobMolotov02",
                "GLAInfantryAngryMobPistol05",
                "GLAInfantryAngryMobPistol01",
                "GLAInfantryAngryMobRock02",
                "GLAInfantryAngryMobMolotov02",
            ]
        );

        // The spawn module runs at frames 1 + 15*n. Arrange for the first
        // sparse visit after the death deadline to fall exactly at deadline+1.
        while logic.frame % 15 != 0 {
            logic.frame += 1;
            tick_spawn_modules(&mut logic, nid);
        }
        kill_member(&mut logic, members[0]);
        logic.compute_spawn_behavior_aggregate(nid);
        logic.update_angry_mobs().unwrap();
        assert_eq!(live_members(&logic, nid).len() as u32, ANGRY_MOB_MAX_MEMBERS - 1);
        let nexus = logic.host_object(nid).unwrap();
        assert!((nexus.health.current - nexus.initial_health * 0.9).abs() < 0.1);

        let due = logic.frame + ANGRY_MOB_EXPAND_INTERVAL_FRAMES;
        while logic.frame < due + 1 {
            logic.frame += 1;
            tick_spawn_modules(&mut logic, nid);
            if logic.frame >= due - 1 {
                let expected = if logic.frame == due + 1 { 10 } else { 9 };
                assert_eq!(live_members(&logic, nid).len(), expected, "frame {}", logic.frame);
            }
        }
    }
    #[test]
    fn replacement_deadline_equal_to_sparse_visit_is_not_due() {
        let (mut world, nid) = make_nexus_logic();
        fill_initial_members(&mut world, nid);
        while world.frame % 15 != 1 {
            world.frame += 1;
            tick_spawn_modules(&mut world, nid);
        }
        let member = live_members(&world, nid)[0];
        kill_member(&mut world, member);
        let due = world.frame + ANGRY_MOB_EXPAND_INTERVAL_FRAMES;
        while world.frame < due + 15 {
            world.frame += 1;
            tick_spawn_modules(&mut world, nid);
            if world.frame >= due - 1 {
                assert_eq!(
                    live_members(&world, nid).len(),
                    if world.frame == due + 15 { 10 } else { 9 },
                    "frame {}", world.frame
                );
            }
        }
    }

    #[test]
    fn same_id_peer_and_save_continue_independent_rosters() {
        let (mut owner, nid) = make_nexus_logic();
        let (mut peer, peer_nid) = make_nexus_logic();
        assert_eq!(nid, peer_nid);
        fill_initial_members(&mut owner, nid);
        fill_initial_members(&mut peer, peer_nid);
        let original = live_members(&owner, nid);
        assert_eq!(original, live_members(&peer, peer_nid));
        while owner.frame % 15 != 0 {
            owner.frame += 1;
            tick_spawn_modules(&mut owner, nid);
        }
        kill_member(&mut owner, original[0]);
        let after_death = live_members(&owner, nid);
        assert_eq!(after_death.len(), 9);
        assert_eq!(live_members(&peer, peer_nid), original);

        let builder = crate::save_load::snapshot::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&owner).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let snapshot = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        let (mut restored, restored_nid) = make_nexus_logic();
        assert_eq!(restored_nid, nid);
        restored.templates = owner.templates.clone();
        builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
        assert_eq!(live_members(&restored, nid), after_death);
        let due = owner.frame + ANGRY_MOB_EXPAND_INTERVAL_FRAMES;
        for world in [&mut owner, &mut restored] {
            while world.frame < due - 1 {
                world.frame += 1;
                tick_spawn_modules(world, nid);
            }
            assert_eq!(live_members(world, nid).len(), 9);
            // The 20-frame queue delay rejects two sparse visits, at due+1
            // and due+16; the replacement succeeds on the third, due+31.
            world.objects.get_mut(&nid).unwrap().production_exit_state.delay_frames = 20;
            for frame in due..=due + 31 {
                world.frame = frame;
                tick_spawn_modules(world, nid);
                let expected = if frame == due + 31 { 10 } else { 9 };
                assert_eq!(live_members(world, nid).len(), expected, "frame {frame}");
                if frame == due + 1 || frame == due + 16 {
                    assert_eq!(world.host_object(nid).unwrap().spawn_behavior.schedule.replacement_times(), &[due]);
                }
            }
        }
        assert_eq!(live_members(&owner, nid), live_members(&restored, nid));
        assert_eq!(live_members(&peer, peer_nid), original);
    }

    #[test]
    fn same_id_replacement_resets_only_receiving_world_combat_cadence() {
        let (mut owner, nid) = make_nexus_logic();
        let (mut peer, peer_nid) = make_nexus_logic();
        assert_eq!(nid, peer_nid);
        fill_initial_members(&mut owner, nid);
        fill_initial_members(&mut peer, peer_nid);
        assert_eq!(owner.angry_mobs().active_count(), 1);
        assert_eq!(peer.angry_mobs().active_count(), 1);
        let old_members = live_members(&owner, nid);
        let frame = owner.frame;
        owner.angry_mobs.record_tick_complete(nid, 4.0, 1, 0, frame, true);
        peer.angry_mobs.record_tick_complete(peer_nid, 7.0, 1, 0, frame, true);

        let old_generation = owner.host_object(nid).unwrap().visual_object_generation;
        let template = owner.host_object(nid).unwrap().get_template().clone();
        owner.destroy_object(nid).unwrap();
        owner.process_destroy_list();
        assert!(owner.host_object(nid).is_none());
        let replacement = Object::new(template, nid, Team::GLA);
        owner.try_admit_host_object(replacement).unwrap();
        let replacement = owner.objects.get_mut(&nid).unwrap();
        replacement.construction_percent = 1.0;
        replacement.status.under_construction = false;
        assert_ne!(replacement.visual_object_generation, old_generation);
        assert!(replacement.spawn_behavior.child_births().is_empty());
        owner.frame = frame + 1;
        tick_spawn_modules(&mut owner, nid);
        assert_eq!(live_members(&owner, nid).len() as u32, ANGRY_MOB_INITIAL_MEMBERS);
        assert!(live_members(&owner, nid).iter().all(|id| !old_members.contains(id)));
        owner.update_angry_mobs().unwrap();
        assert_eq!(owner.angry_mobs().active_count(), 1);
        let state = &owner.angry_mobs().active_mobs()[0];
        assert_eq!(state.next_tick_frame, frame + 1 + ANGRY_MOB_TICK_INTERVAL_FRAMES);
        assert_eq!(state.total_damage_applied, 0.0);
        peer.frame = frame + 1;
        peer.update_angry_mobs().unwrap();
        let state = &peer.angry_mobs().active_mobs()[0];
        assert_eq!(state.next_tick_frame, frame + 8);
        assert_eq!(state.total_damage_applied, 7.0);
    }


    #[test]
    fn last_member_death_destroys_nexus() {
        // C++ SpawnBehavior::onSpawnDeath (SpawnBehavior.cpp:749-757).
        let (mut logic, nid) = make_nexus_logic();
        fill_initial_members(&mut logic, nid);
        let members = live_members(&logic, nid);
        assert_eq!(members.len() as u32, ANGRY_MOB_MAX_MEMBERS);
        for mid in members {
            kill_member(&mut logic, mid);
        }
        logic.update_angry_mobs().unwrap();
        let nexus_gone = logic
            .host_object(nid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true);
        assert!(
            nexus_gone,
            "last member death must destroy AggregateHealth nexus"
        );
    }

    #[test]
    fn aggregate_nexus_is_masked_and_not_a_weapon_target() {
        let (mut logic, nid) = make_nexus_logic();
        logic.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
        logic.update_angry_mobs().unwrap();
        let nexus = logic.host_object(nid).expect("nexus");
        assert!(nexus.status.masked, "AggregateHealth masks the nexus");
        assert!(nexus.can_move(), "nexus locomotor/AI accepts move orders");
        let _ = nexus;
        if let Some(n) = logic.objects.get_mut(&nid) {
            n.set_destination(
                glam::Vec3::new(80.0, 0.0, 0.0),
                logic.frame,
                &mut logic.movement_events.writer(logic.frame),
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        assert_eq!(
            logic
                .host_object(nid)
                .and_then(|o| o.movement.target_position),
            Some(glam::Vec3::new(80.0, 0.0, 0.0)),
            "move order sticks on the nexus"
        );
        {
            let nexus = logic.host_object(nid).expect("nexus");
            assert!(
                !nexus.is_targetable_by_enemy_of(Team::USA),
                "weapons must not acquire the 99999-HP nexus"
            );
        }
        let members = live_members(&logic, nid);
        assert!(!members.is_empty());
        let member = logic.host_object(members[0]).expect("member");
        assert!(!member.status.masked);
        assert!(
            member.is_targetable_by_enemy_of(Team::USA),
            "weapons must target live members"
        );
        assert_eq!(
            crate::game_logic::host_angry_mob::remap_angry_mob_selection_id(
                member.angry_mob_member,
                member.angry_mob_nexus_id,
                member.id,
            ),
            nid
        );
    }

    fn spawn_initial_pair(member_fields: &str) -> (GameLogic, ObjectId, GameLogic, ObjectId, ObjectId) {
        let (mut owner, nid) = make_nexus_logic_with_member_fields(member_fields);
        let (mut peer, peer_nid) = make_nexus_logic_with_member_fields(member_fields);
        assert_eq!(nid, peer_nid);
        tick_spawn_modules(&mut owner, nid);
        tick_spawn_modules(&mut peer, peer_nid);
        let members = live_members(&owner, nid);
        assert_eq!(members.len() as u32, ANGRY_MOB_INITIAL_MEMBERS);
        assert_eq!(members, live_members(&peer, peer_nid));
        (owner, nid, peer, peer_nid, members[0])
    }

    fn set_member_frames(logic: &mut GameLogic, id: ObjectId, frames: i32) {
        let generation = logic.host_object(id).unwrap().visual_object_generation;
        let epoch = logic.visual_world_epoch;
        logic
            .mob_member_slaved_updates
            .get_valid_mut(id, generation, epoch)
            .expect("constructed member module")
            .state.frames_to_wait = frames;
    }

    fn force_member_scan(logic: &mut GameLogic, id: ObjectId) {
        set_member_frames(logic, id, 15);
    }

    fn member_module(
        logic: &GameLogic,
        id: ObjectId,
    ) -> &generals_sim::object::mob_member_slaved_update::MobMemberSlavedUpdateRuntime {
        let generation = logic.host_object(id).unwrap().visual_object_generation;
        logic
            .mob_member_slaved_updates
            .get_valid(id, generation, logic.visual_world_epoch)
            .expect("constructed member module")
    }

    fn set_test_ai_state(logic: &mut GameLogic, id: ObjectId, state: AIState) {
        let frame = logic.frame;
        logic.objects.get_mut(&id).unwrap().set_ai_state(
            state,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    fn clear_test_member_motion(logic: &mut GameLogic, id: ObjectId) {
        set_test_ai_state(logic, id, AIState::Idle);
        let object = logic.objects.get_mut(&id).unwrap();
        object.set_status_moving(false);
        object.set_locomotor_goal_none();
        object.movement.clear_path();
        object.target = None;
    }

    #[test]
    fn mob_member_constructor_desync_and_16_frame_throttle_are_instance_local() {
        let (mut owner, nid, mut peer, peer_nid, mid) = spawn_initial_pair("");
        assert_eq!(nid, peer_nid);
        let members = live_members(&owner, nid);
        let initial: Vec<i32> = members
            .iter()
            .map(|id| member_module(&owner, *id).state.frames_to_wait)
            .collect();
        assert!(
            initial.iter().collect::<std::collections::BTreeSet<_>>().len() > 1,
            "constructor GameLogicRandomValue(0,20) desynchronizes members: {initial:?}"
        );

        use crate::game_logic::host_enum_table_residual as mc;
        let firing_bits = (1u128 << mc::reloading_a_model_bit())
            | (1u128 << mc::between_firing_shots_a_model_bit())
            | (1u128 << mc::preattack_a_model_bit())
            | (1u128 << mc::firing_a_model_bit())
            | (1u128 << mc::using_weapon_a_model_bit());
        owner.objects.get_mut(&mid).unwrap().model_condition_bits =
            (1u128 << mc::weaponset_player_upgrade_model_bit()) | firing_bits;
        set_member_frames(&mut owner, mid, 14);
        set_member_frames(&mut peer, mid, 14);

        owner.update_angry_mob_member_follow();
        assert_eq!(member_module(&owner, mid).state.frames_to_wait, 15);
        assert_eq!(
            owner.host_object(mid).unwrap().model_condition_bits & firing_bits,
            0,
            "pre-throttle player-upgrade weapon maintenance runs on a non-scan frame"
        );
        owner.update_angry_mob_member_follow();
        assert_eq!(member_module(&owner, mid).state.frames_to_wait, 0);
        assert_eq!(member_module(&peer, mid).state.frames_to_wait, 14);
    }

    #[test]
    fn mob_member_save_restore_resumes_the_original_throttle_without_rng_draws() {
        use crate::save_load::snapshot::{SnapshotBuilder, decode_bincode_world_snapshot};

        let (mut source, nexus) = make_nexus_logic_with_member_fields("Squirrelliness = 0.5\n");
        let (mut receiver, receiver_nexus) =
            make_nexus_logic_with_member_fields("Squirrelliness = 0.5\n");
        assert_eq!(nexus, receiver_nexus);
        fill_initial_members(&mut source, nexus);
        fill_initial_members(&mut receiver, receiver_nexus);
        let members = live_members(&source, nexus);
        let member = members[0];
        let victim = members[1];
        let generation = source.host_object(member).unwrap().visual_object_generation;
        let state = source
            .mob_member_slaved_updates
            .get_valid_mut(member, generation, source.visual_world_epoch)
            .unwrap();
        state.state.frames_to_wait = 14;
        state.state.primary_victim = Some(victim);
        state.state.catch_up_crisis_timer = 3;
        let original_color = state.state.personal_color_bits;
        let original_ratio = state.state.squirrelliness_ratio();
        source.objects.get_mut(&member).unwrap().mob_member_self_tasking = true;
        set_member_frames(&mut receiver, member, 1);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
        builder.restore_from_snapshot(&decoded, &mut receiver).unwrap();

        let restored = receiver.host_object(member).unwrap();
        assert!(restored.angry_mob_member);
        assert_eq!(restored.angry_mob_nexus_id, Some(nexus));
        assert!(restored.mob_member_self_tasking);
        let module = member_module(&receiver, member);
        assert_eq!(module.state.frames_to_wait, 14);
        assert_eq!(module.state.primary_victim, Some(victim));
        assert_eq!(module.state.catch_up_crisis_timer, 3);
        assert_eq!(module.state.personal_color_bits, original_color);
        assert_eq!(module.state.squirrelliness_ratio().to_bits(), original_ratio.to_bits());
        assert_eq!(receiver.logic_random.seed_words(), source.logic_random.seed_words());

        source.update_angry_mob_member_follow();
        receiver.update_angry_mob_member_follow();
        assert_eq!(member_module(&source, member).state.frames_to_wait, 15);
        assert_eq!(member_module(&receiver, member).state.frames_to_wait, 15);
        assert_eq!(receiver.logic_random.seed_words(), source.logic_random.seed_words());
    }

    #[test]
    fn mob_member_victim_memory_is_retained_then_evicted_only_by_master_idle() {
        let (mut owner, nid, mut peer, peer_nid, mid) = spawn_initial_pair("");
        assert_eq!(nid, peer_nid);
        let victim = owner
            .create_object("AngryMobTestVictim", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
            .unwrap();
        let peer_victim = peer
            .create_object("AngryMobTestVictim", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
            .unwrap();
        assert_eq!(victim, peer_victim);
        for world in [&mut owner, &mut peer] {
            world.set_fixture_object_position(nid, glam::Vec3::ZERO);
            world.set_fixture_object_position(mid, glam::Vec3::new(5.0, 0.0, 0.0));
        }
        set_test_ai_state(&mut owner, nid, AIState::Attacking);
        owner.objects.get_mut(&nid).unwrap().target = Some(victim);
        force_member_scan(&mut owner, mid);
        owner.update_angry_mob_member_follow();
        assert_eq!(member_module(&owner, mid).state.primary_victim, Some(victim));

        owner.objects.get_mut(&nid).unwrap().target = None;
        force_member_scan(&mut owner, mid);
        owner.update_angry_mob_member_follow();
        assert_eq!(
            member_module(&owner, mid).state.primary_victim,
            Some(victim),
            "clearing the master's current victim does not evict member memory"
        );
        assert_eq!(owner.host_object(mid).unwrap().mob_member_self_tasking, false);

        clear_test_member_motion(&mut owner, mid);
        set_test_ai_state(&mut owner, nid, AIState::Idle);
        force_member_scan(&mut owner, mid);
        owner.update_angry_mob_member_follow();
        assert_eq!(member_module(&owner, mid).state.primary_victim, None);
        assert_eq!(member_module(&peer, mid).state.primary_victim, None);
    }

    #[test]
    fn mob_member_self_tasking_scan_acquires_only_through_ratio_and_master_ai_gates() {
        let fields = "  Squirrelliness = 1.0\n";
        let (mut owner, nid, mut peer, peer_nid, mid) = spawn_initial_pair(fields);
        assert_eq!(nid, peer_nid);
        let victim = owner
            .create_object("AngryMobTestVictim", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
            .unwrap();
        let peer_victim = peer
            .create_object("AngryMobTestVictim", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
            .unwrap();
        assert_eq!(victim, peer_victim);
        for world in [&mut owner, &mut peer] {
            world.set_fixture_object_position(nid, glam::Vec3::ZERO);
            world.set_fixture_object_position(mid, glam::Vec3::new(5.0, 0.0, 0.0));
            set_test_ai_state(world, nid, AIState::Moving);
            clear_test_member_motion(world, mid);
            world.objects.get_mut(&mid).unwrap().last_command_source =
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER;
            force_member_scan(world, mid);
        }
        owner.objects.get_mut(&nid).unwrap().last_command_source =
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
        peer.objects.get_mut(&peer_nid).unwrap().last_command_source =
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER;
        owner.update_angry_mob_member_follow();
        peer.update_angry_mob_member_follow();
        assert!(
            owner.host_object(mid).unwrap().mob_member_self_tasking,
            "ratio + master-CMD_FROM_AI admission must permit autonomous acquisition"
        );
        assert_eq!(
            owner.host_object(mid).unwrap().last_command_source,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI
        );
        assert!(
            !peer.host_object(mid).unwrap().mob_member_self_tasking,
            "a player/script master command forbids disobedience even at ratio 1.0"
        );
    }

    #[test]
    fn mob_member_catch_up_crisis_bail_uses_exact_scan_count_threshold() {
        let fields = "  CatchUpCrisisBailTime = 2\n";
        let (mut owner, nid, mut peer, peer_nid, mid) = spawn_initial_pair(fields);
        assert_eq!(nid, peer_nid);
        for world in [&mut owner, &mut peer] {
            world.set_fixture_object_position(nid, glam::Vec3::ZERO);
            world.set_fixture_object_position(mid, glam::Vec3::new(200.0, 0.0, 0.0));
        }
        for expected in [1_u32, 2, 3] {
            force_member_scan(&mut owner, mid);
            owner.update_angry_mob_member_follow();
            if expected < 3 {
                assert_eq!(member_module(&owner, mid).state.catch_up_crisis_timer, expected);
                assert!(!owner.host_object(mid).unwrap().status.on_die_started);
                clear_test_member_motion(&mut owner, mid);
                owner.set_fixture_object_position(mid, glam::Vec3::new(200.0, 0.0, 0.0));
            }
        }
        let member = owner.host_object(mid).unwrap();
        assert!(member.status.on_die_started, "third scan exceeds bail time 2");
        assert_eq!(member.status.death_type, crate::game_logic::host_usa_pilot::HostDeathType::Normal);
        assert!(!peer.host_object(mid).unwrap().status.on_die_started);
    }

    #[test]
    fn mob_member_missing_master_suicides_through_kill_not_direct_destroy() {
        let (mut owner, nid, mut peer, peer_nid, mid) = spawn_initial_pair("");
        assert_eq!(nid, peer_nid);
        owner.destroy_object(nid).unwrap();
        owner.process_destroy_list();
        assert!(owner.host_object(nid).is_none());
        assert!(peer.host_object(peer_nid).is_some());

        owner.update_angry_mob_member_follow();
        let member = owner.host_object(mid).expect("member death starts before physical removal");
        assert!(member.status.on_die_started);
        assert_eq!(member.status.death_type, crate::game_logic::host_usa_pilot::HostDeathType::Normal);
        assert!(peer.host_object(mid).is_some_and(|object| {
            object.is_alive() && !object.status.on_die_started
        }));
    }

}
