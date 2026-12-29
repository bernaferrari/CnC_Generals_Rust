//! Frenzy weapon-bonus and Emergency Repair radial ally superweapons.
use super::*;

impl GameLogic {
    /// TempWeaponBonusHelper clears the previous condition before setting the
    /// replacement. Each bit transition synchronously notifies the weapon set.
    pub(in crate::game_logic) fn set_owned_frenzy_bonus(
        &mut self,
        id: ObjectId,
        level: Option<u8>,
        until: u32,
    ) {
        let Some(object) = self.objects.get(&id) else { return };
        let old = object.armament.bonuses.frenzy.then_some(object.armament.bonuses.frenzy_level);
        let level = level.map(|level| level.clamp(1, 3));
        if old != level {
            if old.is_some() {
                if let Some(object) = self.objects.get_mut(&id) {
                    object.clear_weapon_bonus_frenzy();
                }
                self.notify_owned_weapon_bonus_change(id);
            }
            if let Some(level) = level {
                if let Some(object) = self.objects.get_mut(&id) {
                    object.apply_weapon_bonus_frenzy(level, until);
                }
                self.notify_owned_weapon_bonus_change(id);
            }
        } else if let Some(level) = level {
            if let Some(object) = self.objects.get_mut(&id) {
                object.apply_weapon_bonus_frenzy(level, until);
            }
        }
    }

    pub(in crate::game_logic) fn notify_owned_weapon_bonus_change(&mut self, id: ObjectId) {
        let Some(object) = self.objects.get(&id) else { return };
        let rates = self.receiving_weapon_rates_of_fire(object);
        if let Some(object) = self.objects.get_mut(&id) {
            object.on_owned_weapon_bonus_change(self.timing.frame, &rates, &self.timing.logic_random);
        }
    }

    #[cfg(test)]
    /// Activate Frenzy / Rage: temporary ally attack buff in radius.
    ///
    /// Matches retail SuperweaponFrenzy → Frenzy_InvisibleMarker WeaponBonusUpdate:
    /// - Radius residual 200 (RadiusCursorRadius / BonusRange)
    /// - BonusDuration 10000/20000/30000 ms by level (FRENZY_ONE/TWO/THREE)
    /// - DAMAGE 110% / 120% / 130% while buffed
    /// - Allies (player relationship ALLOW_ALLIES), CAN_ATTACK residual, not STRUCTURE
    /// - iterateContained: garrison/transport passengers of an in-range ally
    ///   container get the buff even when the container is STRUCTURE
    ///
    /// Fail-closed: not full OCL marker object / science upgrade matrix / particle.
    /// Returns true when the residual activation was recorded (even if 0 targets).
    pub fn activate_frenzy(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        level: crate::game_logic::host_frenzy::HostFrenzyLevel,
    ) -> bool {
        self.activate_frenzy_with_effects(
            player_id,
            location,
            caster_id,
            level,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn activate_frenzy_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        level: crate::game_logic::host_frenzy::HostFrenzyLevel,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_frenzy::{
            FRENZY_ACTIVATE_AUDIO, HOST_FRENZY_RADIUS, HostFrenzy, in_frenzy_radius_2d,
            is_legal_frenzy_target,
        };
        use game_engine::common::game_common::Relationship;
        use std::collections::HashSet;

        let frame = self.timing.frame;
        let duration = level.duration_frames();
        let until = frame.saturating_add(duration);
        let center = (location.x, location.z);

        let caster_team = caster_id
            .and_then(|cid| self.objects.get(&cid).map(|o| o.team))
            .unwrap_or_else(|| match player_id {
                0 => Team::USA,
                1 => Team::China,
                2 => Team::GLA,
                _ => Team::Neutral,
            });
        let caster_owner = caster_id
            .and_then(|cid| self.objects.get(&cid))
            .and_then(|c| self.player_owner_for_host_object(c))
            .or(Some(player_id));
        let caster_team_instance = caster_id
            .and_then(|cid| self.objects.get(&cid).map(|o| o.identity.team_instance_name.clone()))
            .unwrap_or_default();

        // Snapshot in-range objects (include STRUCTURE so contained walk can fire).
        let candidates: Vec<(ObjectId, bool, bool, bool, bool, Vec<ObjectId>)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                let pos = obj.get_position();
                if !in_frenzy_radius_2d(center, (pos.x, pos.z), HOST_FRENZY_RADIUS) {
                    return None;
                }
                let is_structure = obj.is_kind_of(KindOf::Structure);
                let obj_owner = self.player_owner_for_host_object(obj);
                let is_ally = match (caster_owner, obj_owner) {
                    (Some(_), Some(_)) => {
                        GameLogic::object_relationship_from_owners(
                            &self.team_factory,
                            &self.roster.players,
                            caster_owner,
                            &caster_team_instance,
                            obj.owner_player_id,
                            &obj.identity.team_instance_name,
                        ) == Relationship::Allies
                    }
                    _ => obj.team == caster_team && caster_team != Team::Neutral,
                };
                let can_attack = obj.can_attack()
                    || obj.armament.weapon.is_some()
                    || obj.armament.secondary_weapon.is_some()
                    || obj.armament.tertiary_weapon.is_some();
                let under_construction = obj.unfinished_for_targeting();
                Some((
                    *id,
                    is_structure,
                    is_ally,
                    can_attack,
                    under_construction,
                    obj.contained_units(),
                ))
            })
            .collect();

        let mut buffs: u32 = 0;
        let mut applied: HashSet<ObjectId> = HashSet::new();
        let mut contained_ids: Vec<ObjectId> = Vec::new();
        for (id, is_structure, is_ally, can_attack, under_construction, occupants) in candidates {
            if is_ally {
                contained_ids.extend(occupants);
            }
            if !is_legal_frenzy_target(is_structure, true, is_ally, can_attack, under_construction)
            {
                continue;
            }
            if !applied.insert(id) {
                continue;
            }
            if !self.objects.get(&id).is_some_and(|target| target.is_alive()) {
                continue;
            }
            self.set_owned_frenzy_bonus(id, Some(level.as_u8()), until);
            buffs = buffs.saturating_add(1);
        }

        // C++ WeaponBonusUpdate iterateContained — KindOf only (container already Allies).
        for occ_id in contained_ids {
            if !applied.insert(occ_id) {
                continue;
            }
            let Some(occ) = self.objects.get(&occ_id) else {
                continue;
            };
            if !occ.is_alive() {
                continue;
            }
            let is_structure = occ.is_kind_of(KindOf::Structure);
            let can_attack = occ.can_attack()
                || occ.armament.weapon.is_some()
                || occ.armament.secondary_weapon.is_some()
                || occ.armament.tertiary_weapon.is_some();
            let under_construction = occ.unfinished_for_targeting();
            if !is_legal_frenzy_target(is_structure, true, true, can_attack, under_construction) {
                continue;
            }
            self.set_owned_frenzy_bonus(occ_id, Some(level.as_u8()), until);
            buffs = buffs.saturating_add(1);
        }

        let frenzy_id = self.special_ops.tactical_powers.frenzies.alloc_id();
        self.special_ops.tactical_powers.frenzies.record_activation(HostFrenzy {
            id: frenzy_id,
            player_id,
            location,
            radius: HOST_FRENZY_RADIUS,
            level,
            activate_frame: frame,
            expire_frame: until,
            caster_id,
            buffs,
        });

        self.queue_audio_event(
            AudioEventRequest::new(FRENZY_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(180),
        );
        let _ = self.weapons.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            location,
            frame,
            caster_id,
            None,
        );

        // C++ SUPERWEAPON_Frenzy* OCL Frenzy_InvisibleMarker + DeletionUpdate.
        // The invoker object threads the exact controlling player into the
        // CreateObject nugget ownership (ObjectCreationList.cpp:1302-1305).
        let _ = self.spawn_frenzy_invisible_marker_with_effects(
            caster_team,
            location,
            level,
            caster_id,
            presentation_effects,
        );

        true
    }

    /// Activate Emergency Repair: SingleBurst heal of ally vehicles in radius.
    ///
    /// Matches retail SuperweaponEmergencyRepair → RepairVehiclesInArea_InvisibleMarker:
    /// - Radius residual 100 (RadiusCursorRadius / AutoHealBehavior Radius)
    /// - HealingAmount 100/200/300 by level (Level1/2/3)
    /// - KindOf VEHICLE, PartitionFilterRelationship ALLOW_ALLIES, damaged only
    ///
    /// ALLOW_ALLIES is player relationship (same controller or allied players),
    /// not faction `Team` identity.
    ///
    /// Fail-closed: not full OCL marker / science upgrade matrix / RepairCloud particles.
    /// Returns true when the residual activation was recorded (even if 0 targets).
    pub fn activate_emergency_repair(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        level: crate::game_logic::host_emergency_repair::HostEmergencyRepairLevel,
    ) -> generals_sim::GameLogicResult<bool> {
        self.activate_emergency_repair_with_effects(
            player_id,
            location,
            caster_id,
            level,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn activate_emergency_repair_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        level: crate::game_logic::host_emergency_repair::HostEmergencyRepairLevel,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_emergency_repair::{
            EMERGENCY_REPAIR_ACTIVATE_AUDIO, HOST_EMERGENCY_REPAIR_RADIUS, HostEmergencyRepair,
            emergency_repair_is_ally, in_emergency_repair_radius_2d,
            is_legal_emergency_repair_target,
        };
        use game_engine::common::game_common::Relationship;

        let frame = self.timing.frame;
        let heal_amount = level.heal_amount();
        let center = (location.x, location.z);

        let caster_team = caster_id
            .and_then(|cid| self.objects.get(&cid).map(|o| o.team))
            .or_else(|| self.roster.players.get(&player_id).map(|p| p.team))
            .unwrap_or(Team::Neutral);
        let caster_owner = caster_id
            .and_then(|cid| self.objects.get(&cid))
            .and_then(|c| self.player_owner_for_host_object(c))
            .or(Some(player_id));

        let candidates: Vec<(ObjectId, bool, bool, bool, bool)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                let pos = obj.get_position();
                if !in_emergency_repair_radius_2d(
                    center,
                    (pos.x, pos.z),
                    HOST_EMERGENCY_REPAIR_RADIUS,
                ) {
                    return None;
                }
                let is_vehicle = obj.is_kind_of(KindOf::Vehicle);
                let player_allies = match (caster_owner, self.player_owner_for_host_object(obj)) {
                    (Some(a), Some(b)) => {
                        Some(self.player_relationship(a, b) == Relationship::Allies)
                    }
                    _ => None,
                };
                let is_ally = emergency_repair_is_ally(
                    obj.team == caster_team && caster_team != Team::Neutral,
                    player_allies,
                );
                let under_construction = obj.unfinished_for_targeting();
                let is_damaged = obj.active_body_ledger.health.current + 0.01 < obj.active_body_ledger.health.maximum;
                Some((*id, is_vehicle, is_ally, under_construction, is_damaged))
            })
            .collect();

        let mut heals: u32 = 0;
        let mut heal_amount_total: f32 = 0.0;
        for (id, is_vehicle, is_ally, under_construction, is_damaged) in candidates {
            if !is_legal_emergency_repair_target(
                is_vehicle,
                true,
                is_ally,
                under_construction,
                is_damaged,
            ) {
                continue;
            }
            let Some(target) = self.objects.get(&id) else {
                continue;
            };
            if !target.is_alive() {
                continue;
            }
            let before = target.active_body_ledger.health.current;
            if self
                .apply_owned_healing_with_effects(id, heal_amount, None, presentation_effects)?
                .is_none()
            {
                continue;
            }
            let restored = self
                .objects
                .get(&id)
                .map_or(0.0, |target| (target.active_body_ledger.health.current - before).max(0.0));
            if restored > 0.01 {
                heals = heals.saturating_add(1);
                heal_amount_total += restored;
            }
        }

        let entry_id = self.special_ops.tactical_powers.emergency_repairs.alloc_id();
        self.special_ops.tactical_powers.emergency_repairs
            .record_activation(HostEmergencyRepair {
                id: entry_id,
                player_id,
                location,
                radius: HOST_EMERGENCY_REPAIR_RADIUS,
                level,
                activate_frame: frame,
                caster_id,
                heals,
                heal_amount_total,
            });

        self.queue_audio_event(
            AudioEventRequest::new(EMERGENCY_REPAIR_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(180),
        );
        let _ = self.weapons.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            location,
            frame,
            caster_id,
            None,
        );

        // C++ OCL RepairVehiclesInArea_InvisibleMarker + DeletionUpdate 0.
        // The invoker object threads the exact controlling player into the
        // CreateObject nugget ownership (ObjectCreationList.cpp:1302-1305);
        // the heal filter above separately used player relationship.
        let _ = self.spawn_emergency_repair_marker_with_effects(
            caster_team,
            location,
            level,
            caster_id,
            presentation_effects,
        );

        Ok(true)
    }
}
