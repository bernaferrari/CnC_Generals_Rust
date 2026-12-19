//! Weapon-slot eligibility, damage estimation, and recursive passenger/spawn fire checks.
#![allow(unused_imports, non_snake_case)]
use super::super::super::*;
use super::attack_admission::to_sim_attack_type;
use game_engine::common::game_common::CommandSourceType;
use generals_sim::weapon::{
    WeaponEligibilityHost, WeaponEligibilityPosition, WeaponEligibilityQuery,
    WeaponSetEligibilityFacts, WeaponSlotEligibilityFacts, WeaponSourceEligibilityFacts,
    WeaponVictimEligibilityFacts,
};

fn eligibility_pos(pos: glam::Vec3) -> WeaponEligibilityPosition {
    // Main uses XZ as its ground plane with Y-up; sim facts are x/y
    // ground plus height so the same C++ 2D arithmetic applies.
    WeaponEligibilityPosition::new(pos.x, pos.z, pos.y)
}

fn from_sim_attack_type(
    attack_type: game_engine::common::game_common::AbleToAttackType,
) -> AbleToAttackType {
    match attack_type {
        game_engine::common::game_common::AbleToAttackType::NewTarget => {
            AbleToAttackType::NewTarget
        }
        game_engine::common::game_common::AbleToAttackType::NewTargetForced => {
            AbleToAttackType::NewTargetForced
        }
        game_engine::common::game_common::AbleToAttackType::ContinuedTarget => {
            AbleToAttackType::ContinuedTarget
        }
        game_engine::common::game_common::AbleToAttackType::ContinuedTargetForced => {
            AbleToAttackType::ContinuedTargetForced
        }
        game_engine::common::game_common::AbleToAttackType::TunnelNetworkGuard => {
            AbleToAttackType::TunnelNetworkGuard
        }
    }
}

fn victim_facts(victim: &Object) -> WeaponVictimEligibilityFacts {
    WeaponVictimEligibilityFacts {
        anti_mask: generals_sim::weapon::VictimAntiMaskFacts {
            small_missile: victim.is_kind_of(KindOf::SmallMissile),
            ballistic_missile: victim.is_kind_of(KindOf::BallisticMissile),
            projectile: victim.is_kind_of(KindOf::Projectile),
            mine: victim.is_kind_of(KindOf::Mine),
            demo_trap: victim.is_kind_of(KindOf::DemoTrap),
            airborne_target: victim.status.airborne_target,
            vehicle: victim.is_kind_of(KindOf::Vehicle),
            infantry: victim.is_kind_of(KindOf::Infantry),
            parachute: victim.is_kind_of(KindOf::Parachute),
        },
        position: eligibility_pos(victim.get_position()),
        bounding_circle_radius: (*victim.geometry_info()).bounding_circle_radius(),
        bridge: victim.is_kind_of(KindOf::Bridge),
        structure: victim.is_kind_of(KindOf::Structure),
    }
}

struct PhysicalHost<'a> {
    logic: &'a GameLogic,
    source_id: ObjectId,
    victim_id: Option<ObjectId>,
    pos: glam::Vec3,
}

impl WeaponEligibilityHost for PhysicalHost<'_> {
    type MemberId = ObjectId;

    fn enclosing_garrison_goal(&mut self) -> Option<Option<WeaponEligibilityPosition>> {
        let source = self.logic.objects.get(&self.source_id)?;
        let container = self.logic.objects.get(&source.contained_by?)?;
        if !container.is_garrison_contain() || !container.is_enclosing_garrison_container() {
            return None;
        }
        Some(
            Object::enclosing_garrison_fire_goal(container, self.source_id, self.pos)
                .map(eligibility_pos),
        )
    }

    fn bridge_attack_points(
        &mut self,
    ) -> Option<(WeaponEligibilityPosition, WeaponEligibilityPosition)> {
        let victim = self.logic.objects.get(&self.victim_id?)?;
        let pos = victim.get_position();
        let half = victim.selection_radius.max(20.0);
        Some((
            eligibility_pos(glam::Vec3::new(pos.x - half, pos.y, pos.z)),
            eligibility_pos(glam::Vec3::new(pos.x + half, pos.y, pos.z)),
        ))
    }

    fn contact_collision(&mut self) -> bool {
        let Some(source) = self.logic.objects.get(&self.source_id) else {
            return false;
        };
        let Some(victim) = self.victim_id.and_then(|id| self.logic.objects.get(&id)) else {
            return false;
        };
        source.contact_weapon_touches_structure(victim)
    }

    fn slot_within_target_pitch(&mut self, slot: generals_sim::weapon::WeaponSlotType) -> bool {
        let Some(source) = self.logic.objects.get(&self.source_id) else {
            return false;
        };
        let Some(victim) = self.victim_id.and_then(|id| self.logic.objects.get(&id)) else {
            return false;
        };
        source
            .weapon_rule_for_targeting(slot as u8, self.logic.weapon_definitions.as_ref())
            .is_none_or(|rule| source.is_native_weapon_within_target_pitch(rule, victim))
    }

    fn estimate_slot_damage(&mut self, slot: generals_sim::weapon::WeaponSlotType) -> f32 {
        let Some(source) = self.logic.objects.get(&self.source_id) else {
            return 0.0;
        };
        let Some(victim) = self.victim_id.and_then(|id| self.logic.objects.get(&id)) else {
            return 0.0;
        };
        self.logic
            .physical_slot_damage_estimate(source, victim, slot as u8)
            .map(|(_, estimate)| estimate)
            .unwrap_or(0.0)
    }

    fn passenger_fire_members(&mut self) -> Option<Vec<ObjectId>> {
        let owner_id = self.logic.redirected_containment_owner(self.source_id);
        self.logic.eligible_passenger_fire_members(owner_id)
    }

    fn passenger_member_can_attack(&mut self, member: ObjectId) -> bool {
        let owner_id = self.logic.redirected_containment_owner(self.source_id);
        self.logic.contained_member_can_attack(owner_id, member)
    }

    fn passenger_member_weapon_eligibility(
        &mut self,
        member: ObjectId,
        attack_type: game_engine::common::game_common::AbleToAttackType,
        _: CommandSourceType,
    ) -> CanAttackResult {
        self.logic.get_able_to_use_weapon_against_target(
            member,
            self.victim_id,
            Some(self.pos),
            from_sim_attack_type(attack_type),
        )
    }

    fn spawn_members(&mut self) -> Option<Vec<ObjectId>> {
        self.logic.live_attacking_spawn_members(self.source_id)
    }

    fn spawn_member_weapon_eligibility(
        &mut self,
        member: ObjectId,
        attack_type: game_engine::common::game_common::AbleToAttackType,
        _: CommandSourceType,
    ) -> CanAttackResult {
        self.logic.get_able_to_use_weapon_against_target(
            member,
            self.victim_id,
            Some(self.pos),
            from_sim_attack_type(attack_type),
        )
    }
}

impl GameLogic {
    fn physical_slot_anti_mask(
        source: &Object,
        slot: u8,
        weapon: &crate::game_logic::Weapon,
        rule: Option<&generals_sim::weapon::WeaponDefinition>,
    ) -> u32 {
        use generals_sim::weapon::WeaponAntiMask;
        [
            WeaponAntiMask::AIRBORNE_VEHICLE,
            WeaponAntiMask::GROUND,
            WeaponAntiMask::PROJECTILE,
            WeaponAntiMask::SMALL_MISSILE,
            WeaponAntiMask::MINE,
            WeaponAntiMask::AIRBORNE_INFANTRY,
            WeaponAntiMask::BALLISTIC_MISSILE,
            WeaponAntiMask::PARACHUTE,
        ]
        .into_iter()
        .filter(|mask| source.weapon_allows_target_mask_for_rule(weapon, Some(slot), rule, *mask))
        .fold(0, |acc, mask| acc | mask)
    }

    pub(super) fn physical_slot_damage_estimate(
        &self,
        source: &Object,
        victim: &Object,
        slot: u8,
    ) -> Option<(generals_sim::damage::DamageType, f32)> {
        use crate::game_logic::weapon_bootstrap::damage_estimate_from_rule;
        use generals_sim::damage::DamageType;

        let rule = source.weapon_rule_for_targeting(slot, self.weapon_definitions.as_ref());
        let (damage_type, est) = if let Some(rule) = rule {
            (
                rule.damage_type,
                damage_estimate_from_rule(rule, rule.primary_damage),
            )
        } else {
            let weapon = source.weapon_slot(slot)?;
            if !source.weapon_allows_target_mask_for_rule(
                weapon,
                Some(slot),
                None,
                victim.weapon_target_anti_mask(),
            ) {
                return None;
            }
            (
                DamageType::Explosion,
                generals_sim::weapon::WeaponDamageEstimate {
                    primary_damage: weapon.damage,
                    ..Default::default()
                },
            )
        };
        let contain_count = if victim.thing().template.contain_module.kind
            == crate::game_logic::ContainModuleKind::None
        {
            0
        } else {
            self.objects
                .registered_values()
                .filter(|o| o.contained_by == Some(victim.id))
                .count() as u32
        };
        let dt = crate::game_logic::armor::map_store_damage_type(damage_type);
        let victim_est = crate::game_logic::weapon_bootstrap::host_estimate_victim_from_object(
            victim,
            contain_count,
            crate::game_logic::armor::adjust_damage(victim, dt, 1.0),
        );
        Some((
            damage_type,
            generals_sim::weapon::estimate_weapon_template_damage(&est, Some(&victim_est)),
        ))
    }

    /// C++ WeaponSet::getAbleToUseWeaponAgainstTarget residual.
    pub fn get_able_to_use_weapon_against_target(
        &self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        pos: Option<glam::Vec3>,
        attack_type: AbleToAttackType,
    ) -> CanAttackResult {
        let Some(source) = self.objects.get(&unit_id) else {
            return CanAttackResult::NotPossible;
        };
        let victim = victim_id.and_then(|id| self.objects.get(&id));
        if victim_id.is_some() && victim.is_none() {
            return CanAttackResult::NotPossible;
        }
        let Some(target_pos) = victim.map(|v| v.get_position()).or(pos) else {
            return CanAttackResult::NotPossible;
        };

        let solo_set = &self.solo_weapon_bonus_set;
        let mut slot_facts = [None, None, None];
        let mut total_anti_mask = 0u32;
        let mut has_damage_weapon = false;
        let mut has_pitch_limit = false;
        for slot in 0u8..3 {
            let Some(weapon) = source.weapon_slot(slot) else {
                continue;
            };
            has_damage_weapon = true;
            let rule = source.weapon_rule_for_targeting(slot, self.weapon_definitions.as_ref());
            total_anti_mask |= Self::physical_slot_anti_mask(source, slot, weapon, rule);
            has_pitch_limit |= rule.is_some_and(|rule| {
                rule.min_target_pitch > -std::f32::consts::PI
                    || rule.max_target_pitch < std::f32::consts::PI
            });
            let range_multiplier = source
                .weapon_bonus_fields_for_slot_with_solo_set(slot, solo_set)
                .1;
            let max_range = if source.leech_range_active_for_slot(slot) {
                f32::MAX
            } else {
                generals_sim::weapon::attack_range_with_multiplier(weapon.range, range_multiplier)
                    + 1e-3
            };
            let damage_type = victim
                .and_then(|victim| self.physical_slot_damage_estimate(source, victim, slot))
                .map(|(damage_type, _)| damage_type)
                .unwrap_or(generals_sim::damage::DamageType::Explosion);
            slot_facts[slot as usize] = Some(WeaponSlotEligibilityFacts {
                attack_range: max_range,
                minimum_attack_range: generals_sim::weapon::minimum_attack_range(weapon.min_range),
                contact_weapon: rule.is_some_and(|rule| rule.is_contact_weapon()),
                damage_type,
            });
        }

        let current_slot = if source.is_weapon_locked() {
            source.weapon_lock_slot
        } else {
            source.active_weapon_slot
        };
        let current_slot = match current_slot {
            0 => generals_sim::weapon::WeaponSlotType::Primary,
            1 => generals_sim::weapon::WeaponSlotType::Secondary,
            _ => generals_sim::weapon::WeaponSlotType::Tertiary,
        };
        let query = WeaponEligibilityQuery {
            attack_type: to_sim_attack_type(attack_type),
            // This host entry point predates threading CommandSourceType through
            // Main. The value is not inspected by the physical gates themselves;
            // it is only forwarded to recursive passenger/spawn queries.
            command_source: CommandSourceType::FromAi,
            victim: victim.map(victim_facts),
            position: eligibility_pos(target_pos),
            source: WeaponSourceEligibilityFacts {
                position: eligibility_pos(source.get_position()),
                bounding_circle_radius: (*source.geometry_info()).bounding_circle_radius(),
                immobile: source.is_kind_of(KindOf::Immobile),
                spawns_are_the_weapons: source.is_spawns_are_the_weapons(),
                contained: source.contained_by.is_some(),
                hero: source.is_kind_of(KindOf::Hero),
            },
            weapon_set: WeaponSetEligibilityFacts {
                current_slot,
                current_weapon_locked: source.is_weapon_locked(),
                specific_slot: None,
                total_anti_mask,
                has_damage_weapon,
                has_pitch_limit,
                weapons: slot_facts,
            },
        };
        let mut host = PhysicalHost {
            logic: self,
            source_id: unit_id,
            victim_id,
            pos: target_pos,
        };
        generals_sim::weapon::evaluate_weapon_eligibility(query, &mut host)
    }

    fn eligible_passenger_fire_members(&self, owner_id: ObjectId) -> Option<Vec<ObjectId>> {
        let owner = self.objects.get(&owner_id)?;
        if ((owner.is_overlord_style_container() || owner.is_helix_transport)
            && owner.contained_by.is_some())
            || owner
                .contained_by
                .and_then(|id| self.objects.get(&id))
                .is_some_and(|outer| {
                    outer.is_overlord_style_container() && outer.contained_by.is_some()
                })
        {
            return None;
        }
        let ordinary = owner.passengers_allowed_to_fire
            || (owner.is_garrison_contain() && !owner.is_subdued());
        let helix_rider = owner
            .is_helix_transport
            .then_some(owner.overlord_portable_occupant)
            .flatten();
        if !ordinary && helix_rider.is_none() {
            return None;
        }
        Some(
            owner
                .contained_units()
                .into_iter()
                .filter(|mid| ordinary || helix_rider == Some(*mid))
                .collect(),
        )
    }

    fn contained_member_can_attack(&self, owner_id: ObjectId, member: ObjectId) -> bool {
        self.objects.get(&member).is_some_and(|m| {
            m.can_attack()
                || (m.contained_by == Some(owner_id)
                    && m.is_alive()
                    && !m.status.under_construction
                    && !m.status.sold
                    && !m.status.weapons_jammed
                    && !m.has_disabled_type_except_held()
                    && [0, 1, 2]
                        .into_iter()
                        .any(|slot| m.weapon_slot(slot).is_some()))
        })
    }

    fn live_attacking_spawn_members(&self, source_id: ObjectId) -> Option<Vec<ObjectId>> {
        let source = self.objects.get(&source_id)?;
        if !source.is_spawns_are_the_weapons() {
            return None;
        }
        Some(
            source
                .spawn_behavior
                .child_births()
                .into_iter()
                .filter(|(sid, birth)| {
                    let still_same_child = self
                        .objects
                        .get(&source_id)
                        .zip(self.objects.get(sid))
                        .is_some_and(|(source, child)| {
                            source.spawn_behavior_child_birth_matches(*sid, birth, child)
                        });
                    still_same_child && self.objects.get(sid).is_some_and(Object::can_attack)
                })
                .map(|(sid, _)| sid)
                .collect(),
        )
    }

    /// C++ WeaponSet.cpp:716-737 — occupied container passenger recurse.
    #[allow(dead_code)]
    fn passenger_weapon_able_result(
        &self,
        source_id: ObjectId,
        victim_id: Option<ObjectId>,
        pos: Option<glam::Vec3>,
        attack_type: AbleToAttackType,
    ) -> Option<CanAttackResult> {
        let owner_id = self.redirected_containment_owner(source_id);
        let members = self.eligible_passenger_fire_members(owner_id)?;
        for mid in members {
            if !self.contained_member_can_attack(owner_id, mid) {
                continue;
            }
            let r = self.get_able_to_use_weapon_against_target(mid, victim_id, pos, attack_type);
            if matches!(
                r,
                CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
            ) {
                return Some(r);
            }
        }
        None
    }

    /// C++ WeaponSet.cpp:741-756 — hive/spawn slaves POSSIBLE.
    #[allow(dead_code)]
    fn spawn_slaves_possible_against(
        &self,
        source_id: ObjectId,
        victim_id: Option<ObjectId>,
        pos: Option<glam::Vec3>,
        attack_type: AbleToAttackType,
    ) -> bool {
        let Some(slaves) = self.live_attacking_spawn_members(source_id) else {
            return false;
        };
        slaves.into_iter().any(|sid| {
            self.get_able_to_use_weapon_against_target(sid, victim_id, pos, attack_type)
                == CanAttackResult::Possible
        })
    }
}
