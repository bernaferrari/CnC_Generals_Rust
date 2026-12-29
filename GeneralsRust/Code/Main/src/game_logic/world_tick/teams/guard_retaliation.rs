//! Mood auto-acquire, guard vision/scan ranges, and guard retaliation.
use super::*;

impl GameLogic {
    /// Drive mood auto-acquire for idle units (AI + player AutoAcquireEnemiesWhenIdle).
    pub(crate) fn tick_mood_auto_acquire_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut volley = self.rules.motion_rules.enhanced().then(super::super::mood::Volley::default);
        // Flat scan roster shared by every scanning unit this tick; built
        // lazily on the first eligible unit and rebuilt automatically inside
        // `scan_enemy` if the registry length ever changes mid-tick.
        let mut scan_snapshot: Option<super::super::mood::MoodScanSnapshot> = None;
        // A common target has priority over the scan deadline. Only a
        // team whose prototype disables common attacks may skip the lookup.
        let mut independent_team = None;
        let sleeping = self.objects.has_resting();
        for &id in object_ids {
            if sleeping && let Some((deadline, team)) = self.objects.resting_scan(id)
                && deadline > self.timing.frame && (team.is_none() || team == independent_team)
            {
                continue;
            }
            self.stay_alert(id);
            let do_check = {
                let Some(o) = self.objects.get(&id) else {
                    continue;
                };
                if o.orders.next_mood_check_time > self.timing.frame {
                    let Some(team) = o.identity.team_instance_id else { continue };
                    if independent_team == Some(team) {
                        continue;
                    }
                    if !self.team_wants_common_attack(id) {
                        independent_team = Some(team);
                        continue;
                    }
                }
                // C++ attack-move auto-acquire: Idle OR AttackMoving/is_attack_path.
                let idle = matches!(o.ai_state(), AIState::Idle) && o.targeting.target.is_none();
                let attack_moving =
                    matches!(o.ai_state(), AIState::AttackMoving) || o.motion.navigation.is_attack_path;
                let want = (idle || attack_moving)
                    && o.auto_acquire_when_idle()
                    && o.is_alive()
                    && o.can_attack()
                    && o.targeting.target.is_none();
                want
            };
            if do_check {
                self.work.tick_work.scans += 1;
                if scan_snapshot.as_ref().is_none_or(|s| s.registry_len != self.objects.registered_len()) {
                    if scan_snapshot.is_none() && let Some(volley) = volley.as_mut() {
                        volley.note_engaged(self);
                    }
                    scan_snapshot = Some(super::super::mood::MoodScanSnapshot::for_shooters(
                        self, object_ids,
                    ));
                }
                // C++ AutoAcquireEnemiesWhenIdle applies to player and AI units.
                if let Some(target) = self.acquire_for_volley(
                    id,
                    presentation_effects,
                    volley.as_ref(),
                    scan_snapshot.as_ref(),
                )?
                    && let Some(volley) = volley.as_mut()
                {
                    volley.commit(self, id, target);
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn tick_mood_auto_acquire_for_test(&mut self, object_ids: &[ObjectId]) {
        self.tick_mood_auto_acquire_with_effects(object_ids, &mut Default::default())
            .expect("valid explicit standalone mood fixture");
    }

    /// C++ AIUpdateInterface::getMoodMatrixActionAdjustment.
    ///
    /// Uses `ai_attitude` on the object (-2 Sleep .. +2 Aggressive).
    /// Player-controlled residual always returns ACTION_OK.

    /// C++ AI vision mood factor (AI_VISIONFACTOR_MOOD).
    pub fn adjusted_vision_range_for_mood(&self, unit_id: ObjectId) -> f32 {
        self.host_adjusted_vision_range(unit_id, false)
    }

    /// C++ AI.cpp:780–846, AIGuard.cpp:176. Ordinary borrows from one match.
    /// No AI interface means no range; contained units use their largest weapon
    /// range before mood is considered. Human controllers do not have mood bits.
    pub fn host_std_guard_ranges(&self, unit_id: ObjectId) -> (f32, f32) {
        (
            self.host_adjusted_vision_range(unit_id, true),
            self.host_adjusted_vision_range(unit_id, false),
        )
    }

    fn host_adjusted_vision_range(&self, unit_id: ObjectId, inner: bool) -> f32 {
        let Some(obj) = self.objects.get(&unit_id) else {
            return 0.0;
        };
        if obj.get_template().authored_ai_update_interface() != Some(true) {
            return 0.0;
        }
        let data = self.definitions.map_definitions.ai_definitions.data();
        let controller = obj.owner_player_id.and_then(|id| self.roster.players.get(&id));
        let human = controller.is_some_and(|player| player.is_human);
        let modifier = match (human, inner) {
            (true, true) => data.guard_inner_modifier_human,
            (true, false) => data.guard_outer_modifier_human,
            (false, true) => data.guard_inner_modifier_ai,
            (false, false) => data.guard_outer_modifier_ai,
        };
        let mut range = obj.sensors.vision.vision_range * modifier;
        if obj.transit.contained_by.is_some() {
            return (0u8..8)
                .filter_map(|slot| {
                    obj.armament.slot(slot).map(|weapon| {
                        obj.attack_range_for_slot_with_solo_set(slot, weapon.range, &self.rules.combat_rules.solo_weapon_bonus_set)
                    })
                })
                .fold(-1.0_f32, f32::max);
        }
        // C++ getMoodMatrixValue returns zero without a controlling player.
        // That selects AI owner modifiers but introduces no mood bits.
        if !human && controller.is_some() {
            match obj.orders.ai_attitude {
                -2 => return 0.0,
                1 => range *= data.alert_range_modifier,
                2 => range *= data.aggressive_range_modifier,
                _ => {} // Passive, Normal, or unknown attitude (C++ normal).
            }
        }
        range
    }

    /// C++ TAiData::m_guardChaseUnitFrames — leftover AIData, else retail 4s.
    pub fn host_guard_chase_unit_frames(&self) -> u32 {
        let value = self.definitions.map_definitions.ai_definitions.data().guard_chase_unit_frames;
        if value > 0 {
            value
        } else {
            crate::game_logic::host_radar_stealth_vision::GUARD_CHASE_UNIT_FRAMES
        }
    }

    /// C++ TAiData::m_guardEnemyScanRate — leftover AIData, else 0.5s (15 frames, AI.cpp:893).
    pub fn host_guard_enemy_scan_rate(&self) -> u32 {
        let value = self.definitions.map_definitions.ai_definitions.data().guard_enemy_scan_rate;
        if value > 0 { value } else { 15 }
    }

    /// C++ TAiData::m_guardEnemyReturnScanRate — leftover AIData, else 1s (30 frames, AI.cpp:894).
    pub fn host_guard_enemy_return_scan_rate(&self) -> u32 {
        let value = self.definitions.map_definitions.ai_definitions.data().guard_enemy_return_scan_rate;
        if value > 0 { value } else { 30 }
    }

    /// C++ PartitionFilterRejectBuildings — keep non-buildings; computer
    /// players acquire all enemy structures; humans keep FS_BASE_DEFENSE and
    /// garrisoned attacking buildings.
    pub(crate) fn host_reject_buildings_allows(&self, owner_id: ObjectId, cand: &Object) -> bool {
        if !cand.is_kind_of(KindOf::Structure) {
            return true;
        }
        let owner_is_computer = self
            .objects
            .get(&owner_id)
            .and_then(|me| me.owner_player_id)
            .and_then(|pid| self.roster.players.get(&pid))
            .map(|p| !self.is_local_player(p.id))
            // C++ PartitionFilterRejectBuildings ctor (PartitionManager.cpp:4890-4899):
            // only a PLAYER_COMPUTER controller sets m_acquireEnemies. The C++
            // neutral/default controller is PLAYER_HUMAN, so an ownerless object
            // (tests, pre-assignment) must reject plain enemy structures.
            .unwrap_or(false);
        if owner_is_computer {
            return true;
        }
        if cand.is_kind_of(KindOf::FSBaseDefense) {
            return true;
        }
        cand.can_attack() && (cand.is_garrison_contain() || !cand.contained_unit_ids().is_empty())
    }

    /// C++ GuardRetaliateExitConditions — timer, per-state victim radius, owner leash.
    fn guard_retaliate_chase_should_exit(
        &self,
        unit_id: ObjectId,
        victim_pos: Option<glam::Vec3>,
    ) -> bool {
        let Some(me) = self.objects.get(&unit_id) else {
            return false;
        };
        // C++ Inner scan victims stamp no give-up timer.
        if me
            .guard_chase_give_up_frame()
            .is_some_and(|deadline| self.timing.frame >= deadline)
        {
            return true;
        }
        let center = me
            .guard_retaliate_anchor()
            .or(me.active_guard_position())
            .unwrap_or_else(|| me.get_position());
        let (inner, outer) = self.host_std_guard_ranges(unit_id);
        // Inner: 1.5×stdGuard. Outer: 0.67×(vision+stdGuard). Aggressor: vision+stdGuard.
        let victim_r = match me.guard_chase_phase() {
            GuardChasePhase::Inner => 1.5 * inner,
            GuardChasePhase::Outer => 0.67 * (outer + inner),
            _ => outer + inner,
        };
        if let Some(vp) = victim_pos {
            let dx = vp.x - center.x;
            let dz = vp.z - center.z;
            if victim_r > 0.0 && dx * dx + dz * dz > victim_r * victim_r {
                return true;
            }
        }
        let us = me.get_position();
        let dx = us.x - center.x;
        let dz = us.z - center.z;
        inner > 0.0 && dx * dx + dz * dz > inner * inner
    }

    // A burst of hits can request a search per victim in one tick. Sample
    // before sorting, and cover exceptional ranges with a rotating slice of
    // the registered roster. Every accepted target still goes through the
    // caller's live distance, diplomacy and weapon tests.
    pub(in crate::game_logic) fn nearby_combatants(
        &self, center: glam::Vec3, radius: f32, source: ObjectId,
    ) -> Vec<ObjectId> {
        let seed = source.0.wrapping_mul(0x9e37_79b9)
            .wrapping_add(self.timing.frame.wrapping_mul(23)) as usize;
        let partition = &self.partition_manager;
        let mut rows = Vec::new();
        partition.combat_neighbors(center, radius.min(512.), seed, &mut rows);
        if radius > 256. || partition.registered_count() != self.objects.registered_len() {
            for part in crate::game_logic::partition_manager::crowd_slices(self.objects.ordered_ids(), seed, 128) {
                rows.extend(part.iter().map(|id| id.0));
            }
        }
        rows.sort_unstable();
        rows.dedup();
        let mut ids: Vec<_> = rows.into_iter().map(ObjectId).collect();
        ids.sort_unstable_by_key(|id| std::cmp::Reverse(self.objects.registration_rank(id)));
        ids
    }

    /// Keep the registration tie break even across cells. Objects moving
    /// before partition maintenance must be checked at their current pose.
    fn retaliation_candidates(&self, center: glam::Vec3, range: f32, source: ObjectId) -> Vec<ObjectId> {
        let partition = &self.partition_manager;
        let (lo, hi) = self.world_bounds();
        let radius = range.abs() + 0.02;
        if self.rules.motion_rules.enhanced() && self.objects.registered_len() >= 512 {
            return self.nearby_combatants(center, radius, source);
        }
        if self.objects.registered_len() < 64
            || partition.registered_count() != self.objects.registered_len()
            || center.x - radius < lo.x
            || center.z - radius < lo.z
            || center.x + radius >= hi.x
            || center.z + radius >= hi.z
        {
            return self.objects.registered_keys().copied().collect();
        }
        let mut ids: Vec<_> = partition
            .ids_in_radius(center.x, center.z, radius)
            .into_iter()
            .map(ObjectId)
            .collect();
        ids.extend(partition.incoming_in_radius(center, radius).map(ObjectId));
        ids.sort_unstable_by_key(|id| std::cmp::Reverse(self.objects.registration_rank(id)));
        ids.dedup();
        ids
    }

    /// C++ AIGuardRetaliate lookForInnerTarget — leftover `ALLOW_ENEMIES`,
    /// reject buildings except base defenses / garrisoned attackers /
    /// computer-owned scans.
    fn scan_guard_retaliate_inner(&self, unit_id: ObjectId) -> Option<ObjectId> {
        let me = self.objects.get(&unit_id)?;
        let anchor = me
            .guard_retaliate_anchor()
            .or(me.active_guard_position())
            .unwrap_or_else(|| me.get_position());
        let (inner, _) = self.host_std_guard_ranges(unit_id);
        if inner <= 0.0 {
            return None;
        }
        let (world_min, world_max) = self.world_bounds();
        let owner_off = crate::game_logic::host_deliver_payload::is_off_map_residual(
            me.get_position(),
            world_min.x,
            world_min.z,
            world_max.x,
            world_max.z,
        );
        let enter_guard = me.thing().template.ai.enter_guard;
        let hijack_guard = me.thing().template.ai.hijack_guard;
        let radius_sq = inner * inner;
        let mut best: Option<(ObjectId, f32)> = None;
        for cid in &self.retaliation_candidates(anchor, inner, unit_id) {
            let Some(cand) = self.objects.get(cid) else {
                continue;
            };
            if *cid == unit_id || !cand.is_alive() || cand.status.destroyed {
                continue;
            }
            let cand_pos = cand.get_position();
            if owner_off
                != crate::game_logic::host_deliver_payload::is_off_map_residual(
                    cand_pos,
                    world_min.x,
                    world_min.z,
                    world_max.x,
                    world_max.z,
                )
            {
                continue;
            }
            let dx = anchor.x - cand_pos.x;
            let dz = anchor.z - cand_pos.z;
            let d_sq = dx * dx + dz * dz;
            if d_sq > radius_sq {
                continue;
            }
            use game_engine::common::game_common::Relationship;
            let rel = self.host_guard_relationship(me, cand);
            if enter_guard {
                if hijack_guard {
                    if rel != Relationship::Enemies || !self.can_hijack_vehicle(unit_id, cand) {
                        continue;
                    }
                } else if rel != Relationship::Neutral
                    || !self.can_unit_enter_normal_target(unit_id, *cid)
                {
                    continue;
                }
            } else {
                if !self.host_reject_buildings_allows(unit_id, cand) {
                    continue;
                }
                if rel != game_engine::common::game_common::Relationship::Enemies {
                    continue;
                }
                if !matches!(
                    self.get_able_to_attack_specific_object(
                        unit_id,
                        *cid,
                        AbleToAttackType::NewTarget,
                        false,
                    ),
                    CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                ) {
                    continue;
                }
            }
            if best.map(|(_, bd)| d_sq < bd).unwrap_or(true) {
                best = Some((*cid, d_sq));
            }
        }
        best.map(|(id, _)| id)
    }

    /// C++ Object::setStatus(OBJECT_STATUS_REPULSOR).

    /// C++ Player::setLogicalRetaliationModeEnabled.
    pub fn set_logical_retaliation_mode(&mut self, player_id: u32, enabled: bool) {
        if let Some(p) = self.roster.players.get_mut(&player_id) {
            p.logical_retaliation_mode_enabled = enabled;
        }
    }

    /// C++ ActiveBody::shouldRetaliateAgainstAggressor.
    pub fn should_retaliate_against_aggressor(
        &self,
        victim_id: ObjectId,
        damager_id: ObjectId,
    ) -> bool {
        let Some(victim) = self.objects.get(&victim_id) else {
            return false;
        };
        let Some(damager) = self.objects.get(&damager_id) else {
            return false;
        };
        if !damager.is_alive() && !damager.status.destroyed {
            // still allow if alive
        }
        if !damager.is_alive() {
            return false;
        }
        // Airborne targets never trigger friend retaliation.
        if damager.status.airborne_target || damager.is_kind_of(KindOf::Aircraft) {
            return false;
        }
        // C++ ActiveBody.cpp:717 — damager->getRelationship(obj) != ENEMIES.
        let enemies = match (damager.owner_player_id, victim.owner_player_id) {
            (Some(_), Some(_)) => {
                self.object_relationship(damager, victim)
                    == game_engine::common::game_common::Relationship::Enemies
            }
            _ => {
                damager.team != victim.team
                    && damager.team != Team::Neutral
                    && victim.team != Team::Neutral
            }
        };
        if !enemies {
            return false;
        }
        let vp = victim.get_position();
        let dp = damager.get_position();
        let dx = vp.x - dp.x;
        let dz = vp.z - dp.z;
        let d2 = dx * dx + dz * dz;
        let max_d = self.rules.max_retaliate_distance;
        if d2 > max_d * max_d {
            return false;
        }
        // C++ ActiveBody.cpp:726 reads this object's controlling player.
        // UI locality and another player's faction do not identify its owner.
        let human = victim
            .owner_player_id
            .and_then(|owner| self.roster.players.get(&owner))
            .is_some_and(|player| player.is_human && player.logical_retaliation_mode_enabled);
        if !human {
            return false;
        }
        if victim.is_kind_of(KindOf::Drone) {
            return false;
        }
        true
    }

    /// C++ ActiveBody::shouldRetaliate (friend unit eligibility).
    pub fn should_retaliate_friend(&self, unit_id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&unit_id) else {
            return false;
        };
        if !obj.is_alive() || obj.status.destroyed {
            return false;
        }
        if obj.is_kind_of(KindOf::CannotRetaliate)
            || obj.is_kind_of(KindOf::Immobile)
            || obj.is_kind_of(KindOf::Structure)
            || obj.is_kind_of(KindOf::Drone)
        {
            return false;
        }
        // Idle only.
        if !matches!(obj.ai_state(), AIState::Idle) || obj.targeting.target.is_some() {
            return false;
        }
        // Stealthed + not detected → no.
        if obj.status.stealthed && !obj.status.detected {
            return false;
        }
        obj.can_attack()
    }

    /// C++ ActiveBody damage path friend retaliation.
    ///
    /// Nearby allied idle mobile units that can attack the damager enter
    /// GuardRetaliate (host: attack damager). Invoked even if victim died.
    pub fn try_friends_retaliate(&mut self, victim_id: ObjectId, damager_id: ObjectId) -> usize {
        if !self.should_retaliate_against_aggressor(victim_id, damager_id) {
            return 0;
        }
        let (vpos, vteam, vradius) = {
            let Some(v) = self.objects.get(&victim_id) else {
                return 0;
            };
            // Bounding circle: use collision radius or default 10.
            let r = if v.is_kind_of(KindOf::Structure) {
                40.0
            } else {
                10.0
            };
            (v.get_position(), v.team, r)
        };
        let range = self.rules.retaliate_friends_radius + vradius;
        let range_sq = range * range;
        let mut candidates = self.retaliation_candidates(vpos, range, victim_id);
        candidates.retain(|id| {
            let Some(o) = self.objects.get(id) else {
                return false;
            };
            if *id == victim_id || *id == damager_id || !o.is_alive() {
                return false;
            }
            let p = o.get_position();
            let dx = p.x - vpos.x;
            let dz = p.z - vpos.z;
            if dx * dx + dz * dz > range_sq {
                return false;
            }
            // C++ PartitionFilterPlayerAffiliation ALLOW_ALLIES.
            self.object_relationship(o, &self.objects[&victim_id])
                == game_engine::common::game_common::Relationship::Allies
                || (o.owner_player_id.is_none() && o.team == vteam && o.team != Team::Neutral)
        });

        let mut n = 0usize;
        for fid in candidates {
            if !self.should_retaliate_friend(fid) {
                continue;
            }
            // AbleToAttack residual.
            match self.get_able_to_attack_specific_object(
                fid,
                damager_id,
                AbleToAttackType::NewTarget,
                false,
            ) {
                CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving => {}
                _ => continue,
            }
            // C++ aiGuardRetaliate.
            if let Some(friend) = self.objects.get_mut(&fid) {
                let anchor = friend.get_position();
                friend.begin_guard_retaliate(
                    damager_id,
                    Some(anchor),
                    None,
                    self.timing.frame,
                    &mut self.events.attack_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                n += 1;
            }
        }
        n
    }
    /// Tick all GuardRetaliating units (victim death / return / inner scan).
    pub fn tick_guard_retaliate_states(&mut self) -> generals_sim::GameLogicResult<()> {
        self.tick_guard_retaliate_states_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn tick_guard_retaliate_states_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let ids: Vec<ObjectId> = self
            .objects
            .awake()
            .filter(|(_, o)| matches!(o.ai_state(), AIState::GuardRetaliating))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let frames = self.host_guard_chase_unit_frames();
            let now = self.timing.frame;
            if let Some(o) = self.objects.get_mut(&id) {
                if (o.guard_chase_phase() == GUARD_CHASE_PHASE_RETALIATE
                    || o.guard_chase_phase() == GuardChasePhase::Outer)
                    && o.guard_chase_give_up_frame().is_none()
                {
                    o.set_guard_chase_give_up_frame(Some(now.wrapping_add(frames)));
                }
            }
            let victim_id = self
                .objects
                .get(&id)
                .and_then(|o| o.guard_retaliate_victim());
            let (alive, vpos) = match victim_id {
                Some(vid) => match self.objects.get(&vid) {
                    Some(v) if v.is_alive() && !v.status.destroyed => {
                        (true, Some(v.get_position()))
                    }
                    _ => (false, None),
                },
                None => (false, None),
            };
            // C++ AIGuardRetaliateOuterState::update: refresh give-up while the
            // goal stays within stdGuardRange of the retaliate center.
            if alive {
                let phase = self
                    .objects
                    .get(&id)
                    .map(|o| o.guard_chase_phase())
                    .unwrap_or(GuardChasePhase::None);
                if phase == GuardChasePhase::Outer {
                    if let Some(vp) = vpos {
                        let center = self
                            .objects
                            .get(&id)
                            .map(|o| {
                                o.guard_retaliate_anchor()
                                    .or(o.active_guard_position())
                                    .unwrap_or_else(|| o.get_position())
                            })
                            .unwrap_or(vp);
                        let (inner, _) = self.host_std_guard_ranges(id);
                        let dx = vp.x - center.x;
                        let dz = vp.z - center.z;
                        if inner > 0.0 && dx * dx + dz * dz <= inner * inner {
                            let frames = self.host_guard_chase_unit_frames();
                            let now = self.timing.frame;
                            if let Some(o) = self.objects.get_mut(&id) {
                                o.set_guard_chase_give_up_frame(Some(now.wrapping_add(frames)));
                            }
                        }
                    }
                }
            }
            if alive && self.guard_retaliate_chase_should_exit(id, vpos) {
                let phase = self
                    .objects
                    .get(&id)
                    .map(|o| o.guard_chase_phase())
                    .unwrap_or(GuardChasePhase::None);
                if phase == GuardChasePhase::Inner {
                    // C++ INNER success AND failure → OUTER. Re-attack the same
                    // nemesis with 0.67*(vision+stdGuard) + give-up timer.
                    // AIGuardRetaliateInnerState::onExit: setTeamTargetObject(NULL).
                    let frames = self.host_guard_chase_unit_frames();
                    let now = self.timing.frame;
                    if let Some(o) = self.objects.get_mut(&id) {
                        o.set_guard_chase_phase(GuardChasePhase::Outer);
                        o.set_guard_chase_give_up_frame(Some(now.wrapping_add(frames)));
                    }
                    self.set_host_team_common_target(id, None);
                    continue;
                }
                let transition = self.objects.get_mut(&id).and_then(|o| {
                    o.set_guard_retaliate_victim(None);
                    o.targeting.target = None;
                    o.status.attacking = false;
                    o.clear_guard_chase();
                    o.tick_guard_retaliate(
                        false,
                        None,
                        &mut self.feedback.movement_events.writer(self.timing.frame),
                    )
                });
                if let Some(state) = transition {
                    self.set_ai_state_decision_aware_with_effects(id, state, effects)?;
                }
                // C++ AIGuardRetaliate Inner/Aggressor onExit:
                // getTeam()->setTeamTargetObject(NULL).
                self.set_host_team_common_target(id, None);
                continue;
            }
            if !alive {
                let (inner, _) = self.host_std_guard_ranges(id);
                let returning = self.objects.get(&id).is_some_and(|o| {
                    let center = o
                        .guard_retaliate_anchor()
                        .or(o.active_guard_position())
                        .unwrap_or_else(|| o.get_position());
                    let us = o.get_position();
                    let dx = us.x - center.x;
                    let dz = us.z - center.z;
                    inner > 0.0 && dx * dx + dz * dz > inner * inner
                });

                if self.guard_acquire_scan_due(id, returning) {
                    if let Some(team_id) = self.host_team_common_target(id) {
                        if let Some(o) = self.objects.get_mut(&id) {
                            o.set_guard_retaliate_victim(Some(team_id));
                            o.targeting.target = Some(team_id);
                            o.status.attacking = true;
                            o.set_guard_chase_phase(GuardChasePhase::Inner);
                            o.set_guard_chase_give_up_frame(None);
                        }
                        continue;
                    }
                    if let Some(next) = self.scan_guard_retaliate_inner(id) {
                        if let Some(o) = self.objects.get_mut(&id) {
                            o.set_guard_retaliate_victim(Some(next));
                            o.targeting.target = Some(next);
                            o.status.attacking = true;
                            o.set_guard_chase_phase(GuardChasePhase::Inner);
                            o.set_guard_chase_give_up_frame(None);
                        }
                        continue;
                    }
                }
            }

            // C++ checks this condition on RETURN/IDLE, not while a live
            // Aggressor, Inner, or Outer attack child is still running.
            let active_chase = alive
                && self
                    .objects
                    .get(&id)
                    .is_some_and(|object| object.guard_chase_phase() != GuardChasePhase::None);
            let last = if active_chase {
                None
            } else {
                self.objects
                    .get_mut(&id)
                    .and_then(|o| o.consume_clearable_last_attacker())
            };
            if let Some(aid) = last {
                if aid != id {
                    // C++ checks the objects' relationship before the normal
                    // attackability query. Faction identity alone does not
                    // determine whether two players are enemies.
                    let legal = self
                        .objects
                        .get(&id)
                        .zip(self.objects.get(&aid))
                        .is_some_and(|(owner, attacker)| {
                            self.host_guard_relationship(owner, attacker)
                                == game_engine::common::game_common::Relationship::Enemies
                                && attacker.is_alive()
                                && !attacker.status.destroyed
                                && owner.can_attack()
                                && matches!(
                                    self.get_able_to_attack_specific_object(
                                        id,
                                        aid,
                                        AbleToAttackType::NewTarget,
                                        false,
                                    ),
                                    CanAttackResult::Possible
                                        | CanAttackResult::PossibleAfterMoving
                                )
                        });
                    if legal {
                        if let Some(o) = self.objects.get_mut(&id) {
                            o.set_guard_retaliate_victim(Some(aid));
                            o.targeting.target = Some(aid);
                            o.status.attacking = true;
                            o.set_guard_chase_phase(GUARD_CHASE_PHASE_RETALIATE);
                            o.set_guard_chase_give_up_frame(None);
                        }
                        continue;
                    }
                }
            }
            let transition = self.objects.get_mut(&id).and_then(|o| {
                o.tick_guard_retaliate(alive, vpos, &mut self.feedback.movement_events.writer(self.timing.frame))
            });
            if let Some(state) = transition {
                self.set_ai_state_decision_aware_with_effects(id, state, effects)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
impl GameLogic {
    pub fn scan_guard_retaliate_inner_for_test(&self, unit_id: ObjectId) -> Option<ObjectId> {
        self.scan_guard_retaliate_inner(unit_id)
    }
}

#[test]
fn retaliation_includes_incoming_movers_in_registration_order_before_cell_commit() {
    use crate::game_logic::{KindOf, Player, Team};
    let mut logic = GameLogic::new();
    logic.override_world_size(2048., 2048.);
    logic.add_player(Player::new(1, Team::USA, "Guard", true));
    let mut infantry = crate::game_logic::ThingTemplate::new("Watch");
    infantry.add_kind_of(KindOf::Infantry).set_health(100.);
    logic.definitions.templates.insert(infantry.name.clone(), infantry);
    let center = glam::Vec3::new(600., 0., 600.);
    let near = logic.create_object_for_player("Watch", 1, center).unwrap();
    for i in 0..80 {
        let at = glam::Vec3::new(100. + i as f32 * 20., 0., 1650.);
        logic.create_object_for_player("Watch", 1, at).unwrap();
    }
    let far = glam::Vec3::new(1400., 0., 1400.);
    let incoming = logic.create_object_for_player("Watch", 1, far).unwrap();
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    assert_eq!(logic.retaliation_candidates(center, 80., near), [near]);
    logic.set_fixture_object_position(incoming, center + glam::Vec3::X * 20.);
    assert_eq!(logic.retaliation_candidates(center, 80., near), [incoming, near]);
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    assert_eq!(logic.retaliation_candidates(center, 80., near), [incoming, near]);
}

#[test]
fn edge_hits_do_not_wake_an_entire_army_or_rescan_every_pending_move() {
    use crate::game_logic::{KindOf, Player, Team};
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.override_world_size(2048., 2048.);
    world.add_player(Player::new(1, Team::USA, "Guard", true));
    let mut infantry = crate::game_logic::ThingTemplate::new("Watch");
    infantry.add_kind_of(KindOf::Infantry).set_health(100.);
    world.definitions.templates.insert(infantry.name.clone(), infantry);
    let at = glam::Vec3::new(10., 0., 10.);
    for _ in 0..1000 {
        world.create_object_for_player("Watch", 1, at).unwrap();
    }
    let first = world.retaliation_candidates(at, 120., ObjectId(1));
    assert!(!first.is_empty() && first.len() <= 24 * 4 + 64 + 128);
    assert!(first.windows(2).all(|ids| world.objects.registration_rank(&ids[0])
        > world.objects.registration_rank(&ids[1])));
    world.timing.frame += 1;
    assert_ne!(first, world.retaliation_candidates(at, 120., ObjectId(1)));
}
