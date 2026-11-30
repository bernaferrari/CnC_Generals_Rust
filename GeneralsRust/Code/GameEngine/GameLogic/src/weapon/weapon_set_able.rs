//! C++ `WeaponSet` targeting: getVictimAntiMask, getAbleToAttackSpecificObject,
//! getAbleToUseWeaponAgainstTarget (WeaponSet.cpp:347-760).

use crate::attack::{AbleToAttackType, CanAttackResult, is_forced_attack};
use crate::common::{CommandSourceType, Coord3D, KindOf, ObjectID, Relationship};
use crate::modules::ai_world::AiWorld;
use crate::object::ObjectScriptStatusBit;
use crate::player::player_list;

use super::super::helpers::dual_world_registry_unavailable;
use super::super::masks_enums::{WeaponAntiMask, WeaponSlotType};
use super::WeaponSet;
use crate::damage::DamageType;
use generals_sim::weapon::{
    AttackTargetAdmissionFacts, AttackTargetAdmissionHost, VictimAntiMaskFacts,
};

/// Exclusive victim anti-mask. Do not reuse `Object::get_anti_mask`.
pub fn get_victim_anti_mask(victim_id: ObjectID) -> u32 {
    crate::object::registry::OBJECT_REGISTRY
        .with_object(victim_id, get_victim_anti_mask_for_object)
        .unwrap_or(WeaponAntiMask::GROUND)
}

pub(super) fn get_victim_anti_mask_for_object(victim: &crate::object::Object) -> u32 {
    generals_sim::weapon::victim_anti_mask(VictimAntiMaskFacts {
        small_missile: victim.is_kind_of(KindOf::SmallMissile),
        ballistic_missile: victim.is_kind_of(KindOf::BallisticMissile),
        projectile: victim.is_kind_of(KindOf::Projectile),
        mine: victim.is_kind_of(KindOf::Mine),
        demo_trap: victim.is_kind_of(KindOf::Demotrap),
        airborne_target: victim.is_airborne_target(),
        vehicle: victim.is_kind_of(KindOf::Vehicle),
        infantry: victim.is_kind_of(KindOf::Infantry),
        parachute: victim.is_kind_of(KindOf::Parachute),
    })
}

impl WeaponSet {
    pub fn get_able_to_attack_specific_object(
        &self,
        attack_type: AbleToAttackType,
        source_obj: ObjectID,
        target_obj: ObjectID,
        command_source: CommandSourceType,
        specific_slot: Option<WeaponSlotType>,
    ) -> CanAttackResult {
        if dual_world_registry_unavailable() {
            return CanAttackResult::NotPossible;
        }
        if source_obj == 0 || target_obj == 0 || source_obj == target_obj {
            return CanAttackResult::NotPossible;
        }

        let Some(legality) =
            crate::object::registry::OBJECT_REGISTRY.with_object(source_obj, |source| {
                crate::object::registry::OBJECT_REGISTRY.with_object(target_obj, |victim| {
                    attack_object_legality(source, victim, attack_type, command_source, None, None)
                })
            })
        else {
            return CanAttackResult::NotPossible;
        };
        let Some(legality) = legality else {
            return CanAttackResult::NotPossible;
        };
        if legality != CanAttackResult::Possible {
            return legality;
        }

        let victim_pos =
            crate::object::registry::OBJECT_REGISTRY.with_object(target_obj, |v| *v.get_position());
        self.get_able_to_use_weapon_against_target_inner(
            attack_type,
            source_obj,
            Some(target_obj),
            victim_pos.as_ref(),
            command_source,
            specific_slot,
            None,
            None,
        )
        .expect("standalone weapon eligibility is infallible")
    }

    /// C++ pointer overload with the source and victim already borrowed by
    /// the calling state transition. No owner/target registry reacquisition.
    pub(crate) fn get_able_to_attack_specific_object_for_objects(
        &self,
        attack_type: AbleToAttackType,
        source: &crate::object::Object,
        target: &crate::object::Object,
        command_source: CommandSourceType,
        specific_slot: Option<WeaponSlotType>,
    ) -> CanAttackResult {
        self.get_able_to_attack_for_objects(
            attack_type,
            source,
            target,
            command_source,
            specific_slot,
            None,
        )
        .expect("standalone weapon eligibility is infallible")
    }
    pub(crate) fn get_able_to_attack_specific_object_with_world(
        &self,
        attack_type: AbleToAttackType,
        source: &crate::object::Object,
        target: &crate::object::Object,
        command_source: CommandSourceType,
        specific_slot: Option<WeaponSlotType>,
        world: &dyn AiWorld,
    ) -> Result<CanAttackResult, String> {
        self.get_able_to_attack_for_objects(
            attack_type,
            source,
            target,
            command_source,
            specific_slot,
            Some(world),
        )
    }
    fn get_able_to_attack_for_objects(
        &self,
        attack_type: AbleToAttackType,
        source: &crate::object::Object,
        target: &crate::object::Object,
        command_source: CommandSourceType,
        specific_slot: Option<WeaponSlotType>,
        world: Option<&dyn AiWorld>,
    ) -> Result<CanAttackResult, String> {
        if source.get_id() == 0 || target.get_id() == 0 || source.get_id() == target.get_id() {
            return Ok(CanAttackResult::NotPossible);
        }
        let legality = attack_object_legality(
            source,
            target,
            attack_type,
            command_source,
            Some((source, target)),
            world,
        );
        if legality != CanAttackResult::Possible {
            return Ok(legality);
        }

        self.get_able_to_use_weapon_against_target_inner(
            attack_type,
            source.get_id(),
            Some(target.get_id()),
            Some(target.get_position()),
            command_source,
            specific_slot,
            Some((source, target)),
            world,
        )
    }

    fn is_any_within_target_pitch_for_objects(
        &self,
        source: &crate::object::Object,
        target: &crate::object::Object,
    ) -> bool {
        if !self.has_pitch_limit {
            return true;
        }
        self.weapons
            .iter()
            .flatten()
            .any(|weapon| weapon.is_within_target_pitch_for_objects(source, target))
    }

    pub fn get_able_to_use_weapon_against_target(
        &self,
        attack_type: AbleToAttackType,
        source_obj: ObjectID,
        target_obj: Option<ObjectID>,
        target_pos: Option<&Coord3D>,
        command_source: CommandSourceType,
        specific_slot: Option<WeaponSlotType>,
    ) -> CanAttackResult {
        self.get_able_to_use_weapon_against_target_inner(
            attack_type,
            source_obj,
            target_obj,
            target_pos,
            command_source,
            specific_slot,
            None,
            None,
        )
        .expect("standalone weapon eligibility is infallible")
    }

    fn get_able_to_use_weapon_against_target_inner(
        &self,
        attack_type: AbleToAttackType,
        source_obj: ObjectID,
        target_obj: Option<ObjectID>,
        target_pos: Option<&Coord3D>,
        command_source: CommandSourceType,
        specific_slot: Option<WeaponSlotType>,
        objects: Option<(&crate::object::Object, &crate::object::Object)>,
        world: Option<&dyn AiWorld>,
    ) -> Result<CanAttackResult, String> {
        if world.is_some() {
            let (source, _) =
                objects.ok_or("supplied weapon eligibility requires exact objects")?;
            if source.get_contained_by().is_some()
                || source.get_contain().is_some()
                || source.get_spawn_behavior_interface_public().is_some()
                || source.is_kind_of(KindOf::SpawnsAreTheWeapons)
            {
                return Err(
                    "supplied weapon eligibility does not admit container/slave callbacks".into(),
                );
            }
        }
        if objects.is_none() && dual_world_registry_unavailable() {
            return Ok(CanAttackResult::NotPossible);
        }

        let source_facts = if let Some((source, _)) = objects {
            source_eligibility_facts_for_object(source)
        } else {
            let Some(facts) = crate::object::registry::OBJECT_REGISTRY
                .with_object(source_obj, source_eligibility_facts_for_object)
            else {
                return Ok(CanAttackResult::NotPossible);
            };
            facts
        };

        let victim_facts = target_obj.map(|target_id| {
            if let Some((_, target)) = objects {
                victim_eligibility_facts_for_object(target)
            } else {
                crate::object::registry::OBJECT_REGISTRY
                    .with_object(target_id, victim_eligibility_facts_for_object)
                    .unwrap_or_else(|| victim_eligibility_facts_fallback(target_pos.copied()))
            }
        });
        let resolved_pos = victim_facts
            .map(|facts| coord_from_eligibility(facts.position))
            .or_else(|| target_pos.copied());
        let Some(resolved_pos) = resolved_pos else {
            return Ok(CanAttackResult::NotPossible);
        };

        let mut weapons = [None; 3];
        for (index, slot) in [
            WeaponSlotType::Primary,
            WeaponSlotType::Secondary,
            WeaponSlotType::Tertiary,
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(weapon) = self.get_weapon_in_slot(slot) {
                weapons[index] = Some(weapon_slot_eligibility_facts(
                    weapon,
                    source_obj,
                    objects.map(|(source, _)| source),
                    world,
                )?);
            }
        }

        let query = generals_sim::weapon::WeaponEligibilityQuery {
            attack_type,
            command_source,
            victim: victim_facts,
            position: eligibility_position(&resolved_pos),
            source: source_facts,
            weapon_set: generals_sim::weapon::WeaponSetEligibilityFacts {
                current_slot: self.current_weapon,
                current_weapon_locked: self.is_current_weapon_locked(),
                specific_slot,
                total_anti_mask: self.total_anti_mask,
                has_damage_weapon: self.has_any_damage_weapon(),
                has_pitch_limit: self.has_pitch_limit,
                weapons,
            },
        };
        let mut host = BorrowedWeaponEligibilityHost {
            set: self,
            source_obj,
            target_obj,
            resolved_pos,
            objects,
            world,
            source_position: source_facts.position,
            source_geometry: objects.map_or_else(
                || {
                    crate::object::registry::OBJECT_REGISTRY
                        .with_object(source_obj, |source| *source.get_geometry_info())
                        .unwrap_or_default()
                },
                |(source, _)| *source.get_geometry_info(),
            ),
            borrowed_positions: objects.map_or_else(Vec::new, |(source, target)| {
                vec![
                    (source.get_id(), *source.get_position()),
                    (target.get_id(), *target.get_position()),
                ]
            }),
            error: None,
        };
        let result = generals_sim::weapon::evaluate_weapon_eligibility(query, &mut host);
        if let Some(error) = host.error {
            return Err(error);
        }
        Ok(result)
    }
}

fn eligibility_position(pos: &Coord3D) -> generals_sim::weapon::WeaponEligibilityPosition {
    generals_sim::weapon::WeaponEligibilityPosition::new(pos.x, pos.y, pos.z)
}

fn coord_from_eligibility(
    pos: generals_sim::weapon::WeaponEligibilityPosition,
) -> Coord3D {
    Coord3D::new(pos.ground_x, pos.ground_y, pos.height)
}

fn victim_anti_mask_facts_for_object(victim: &crate::object::Object) -> VictimAntiMaskFacts {
    VictimAntiMaskFacts {
        small_missile: victim.is_kind_of(KindOf::SmallMissile),
        ballistic_missile: victim.is_kind_of(KindOf::BallisticMissile),
        projectile: victim.is_kind_of(KindOf::Projectile),
        mine: victim.is_kind_of(KindOf::Mine),
        demo_trap: victim.is_kind_of(KindOf::Demotrap),
        airborne_target: victim.is_airborne_target(),
        vehicle: victim.is_kind_of(KindOf::Vehicle),
        infantry: victim.is_kind_of(KindOf::Infantry),
        parachute: victim.is_kind_of(KindOf::Parachute),
    }
}

fn victim_eligibility_facts_for_object(
    victim: &crate::object::Object,
) -> generals_sim::weapon::WeaponVictimEligibilityFacts {
    generals_sim::weapon::WeaponVictimEligibilityFacts {
        anti_mask: victim_anti_mask_facts_for_object(victim),
        position: eligibility_position(victim.get_position()),
        bounding_circle_radius: victim.get_geometry_info().get_bounding_circle_radius(),
        bridge: victim.is_kind_of(KindOf::Bridge),
        structure: victim.is_kind_of(KindOf::Structure),
    }
}

fn victim_eligibility_facts_fallback(
    position: Option<Coord3D>,
) -> generals_sim::weapon::WeaponVictimEligibilityFacts {
    generals_sim::weapon::WeaponVictimEligibilityFacts {
        anti_mask: VictimAntiMaskFacts::default(),
        position: position
            .as_ref()
            .map(eligibility_position)
            .unwrap_or_default(),
        bounding_circle_radius: 0.0,
        bridge: false,
        structure: false,
    }
}

fn source_eligibility_facts_for_object(
    source: &crate::object::Object,
) -> generals_sim::weapon::WeaponSourceEligibilityFacts {
    generals_sim::weapon::WeaponSourceEligibilityFacts {
        position: eligibility_position(source.get_position()),
        bounding_circle_radius: source.get_geometry_info().get_bounding_circle_radius(),
        immobile: source.is_kind_of(KindOf::Immobile),
        spawns_are_the_weapons: source.is_kind_of(KindOf::SpawnsAreTheWeapons),
        contained: source.get_contained_by().is_some(),
        hero: source.is_kind_of(KindOf::Hero),
    }
}

fn weapon_slot_eligibility_facts(
    weapon: &super::Weapon,
    source_obj: ObjectID,
    source: Option<&crate::object::Object>,
    world: Option<&dyn AiWorld>,
) -> Result<generals_sim::weapon::WeaponSlotEligibilityFacts, String> {
    let attack_range = if let Some(world) = world {
        let source = source.ok_or("supplied weapon range requires exact source object")?;
        let bonus = world.weapon_bonus(source, weapon)?;
        weapon.get_template().get_attack_range(&bonus)
    } else if let Some(source) = source {
        weapon.get_attack_range_for_object(source)
    } else {
        weapon.get_attack_range(source_obj)
    };
    Ok(generals_sim::weapon::WeaponSlotEligibilityFacts {
        attack_range,
        minimum_attack_range: weapon.get_minimum_attack_range(),
        contact_weapon: weapon.is_contact_weapon(),
        damage_type: weapon.get_damage_type(),
    })
}

struct BorrowedWeaponEligibilityHost<'a> {
    set: &'a WeaponSet,
    source_obj: ObjectID,
    target_obj: Option<ObjectID>,
    resolved_pos: Coord3D,
    objects: Option<(&'a crate::object::Object, &'a crate::object::Object)>,
    world: Option<&'a dyn AiWorld>,
    source_position: generals_sim::weapon::WeaponEligibilityPosition,
    source_geometry: crate::common::GeometryInfo,
    borrowed_positions: Vec<(ObjectID, Coord3D)>,
    error: Option<String>,
}

impl BorrowedWeaponEligibilityHost<'_> {
    fn object_source(&self) -> Option<&crate::object::Object> {
        self.objects.map(|(source, _)| source)
    }

    fn object_target(&self) -> Option<&crate::object::Object> {
        self.objects.map(|(_, target)| target)
    }

    fn fail(&mut self, message: &str) {
        if self.error.is_none() {
            self.error = Some(message.to_string());
        }
    }
}

impl generals_sim::weapon::WeaponEligibilityHost for BorrowedWeaponEligibilityHost<'_> {
    type MemberId = ObjectID;

    fn enclosing_garrison_goal(
        &mut self,
    ) -> Option<Option<generals_sim::weapon::WeaponEligibilityPosition>> {
        let contained_by = self.object_source().map_or_else(
            || {
                crate::object::registry::OBJECT_REGISTRY
                    .with_object(self.source_obj, |src| src.get_contained_by())
                    .flatten()
            },
            |source| source.get_contained_by(),
        )?;
        let goal = if let Some((source, target)) = self.objects {
            garrison_fire_goal_for_objects(
                contained_by,
                source,
                target,
                &self.resolved_pos,
                self.world,
            )
        } else {
            garrison_fire_goal(contained_by, self.source_obj, &self.resolved_pos)
        }?;
        Some(goal.map(|pos| eligibility_position(&pos)))
    }

    fn bridge_attack_points(
        &mut self,
    ) -> Option<(
        generals_sim::weapon::WeaponEligibilityPosition,
        generals_sim::weapon::WeaponEligibilityPosition,
    )> {
        let target_id = self.target_obj?;
        let mut info = crate::terrain::BridgeAttackInfo::new();
        if let Ok(terrain) = crate::terrain::get_terrain_logic().try_read() {
            terrain.get_bridge_attack_points(target_id, &mut info);
        }
        Some((
            eligibility_position(&info.attack_point1),
            eligibility_position(&info.attack_point2),
        ))
    }

    fn contact_collision(&mut self) -> bool {
        if self.world.is_some() {
            self.fail("native contact-weapon geometry callback not admitted");
            return false;
        }
        crate::helpers::ThePartitionManager::get().is_some_and(|partition| {
            partition
                .iterate_potential_collisions_with_borrowed_positions(
                    &coord_from_eligibility(self.source_position),
                    &self.source_geometry,
                    0.0,
                    &self.borrowed_positions,
                )
                .contains(&self.target_obj.unwrap_or(0))
        })
    }

    fn slot_within_target_pitch(&mut self, slot: WeaponSlotType) -> bool {
        let Some(weapon) = self.set.get_weapon_in_slot(slot) else {
            return false;
        };
        match (self.object_source(), self.object_target(), self.target_obj) {
            (Some(source), Some(target), _) => {
                weapon.is_within_target_pitch_for_objects(source, target)
            }
            (_, _, Some(target_id)) => {
                weapon.is_within_target_pitch(self.source_obj, target_id)
            }
            _ => false,
        }
    }

    fn estimate_slot_damage(&mut self, slot: WeaponSlotType) -> f32 {
        let Some(weapon) = self.set.get_weapon_in_slot(slot) else {
            return 0.0;
        };
        if let Some((source, target)) = self.objects {
            return match self.world {
                Some(world) => {
                    let status = weapon.peek_status_at(world.frame());
                    if status == super::WeaponStatus::OutOfAmmo
                        && !weapon.get_template().get_auto_reloads_clip()
                    {
                        0.0
                    } else {
                        match world.weapon_bonus(source, weapon) {
                            Ok(bonus) => weapon.estimate_weapon_damage_for_objects_with_bonus(
                                source, target, &bonus, status,
                            ),
                            Err(error) => {
                                self.fail(&error);
                                0.0
                            }
                        }
                    }
                }
                None => weapon.estimate_weapon_damage_for_objects(source, target),
            };
        }
        weapon.estimate_weapon_damage(
            self.source_obj,
            self.target_obj,
            Some(&self.resolved_pos),
        )
    }

    fn passenger_fire_members(&mut self) -> Option<Vec<ObjectID>> {
        if self.world.is_some() {
            return None;
        }
        let source_contains = |source: &crate::object::Object| {
            let contain = source.get_contain()?;
            let contain_guard = contain.try_lock().ok()?;
            if !contain_guard.is_passenger_allowed_to_fire(None) {
                return None;
            }
            Some(contain_guard.get_contained_objects().into_owned())
        };
        if let Some(source) = self.object_source() {
            source_contains(source)
        } else {
            crate::object::registry::OBJECT_REGISTRY
                .with_object(self.source_obj, source_contains)
                .flatten()
        }
    }

    fn passenger_member_can_attack(&mut self, member: ObjectID) -> bool {
        if self
            .object_target()
            .is_some_and(|target| target.get_id() == member)
        {
            return self.object_target().is_some_and(|target| target.is_able_to_attack());
        }
        crate::object::registry::OBJECT_REGISTRY
            .with_object(member, |object| object.is_able_to_attack())
            .unwrap_or(false)
    }

    fn passenger_member_weapon_eligibility(
        &mut self,
        member: ObjectID,
        attack_type: AbleToAttackType,
        command_source: CommandSourceType,
    ) -> CanAttackResult {
        if let Some((_, target)) = self.objects {
            if member == target.get_id() {
                return use_weapon_with_objects(
                    target,
                    target,
                    attack_type,
                    &self.resolved_pos,
                    command_source,
                );
            }
            return crate::object::registry::OBJECT_REGISTRY
                .with_object(member, |member_object| {
                    use_weapon_with_objects(
                        member_object,
                        target,
                        attack_type,
                        &self.resolved_pos,
                        command_source,
                    )
                })
                .unwrap_or(CanAttackResult::NotPossible);
        }
        crate::object::registry::OBJECT_REGISTRY
            .with_object(member, |member_object| {
                member_object
                    .weapon_set
                    .get_able_to_use_weapon_against_target(
                        attack_type,
                        member,
                        self.target_obj,
                        Some(&self.resolved_pos),
                        command_source,
                        None,
                    )
            })
            .unwrap_or(CanAttackResult::NotPossible)
    }

    fn spawn_members(&mut self) -> Option<Vec<ObjectID>> {
        if self.world.is_some() {
            return None;
        }
        let ids_for_source = |source: &crate::object::Object| {
            let mut spawn_mod = source.get_spawn_behavior_interface_public()?;
            let mut spawn_guard = spawn_mod.access().ok()?;
            if let Some(spawn) = spawn_guard.get_spawn_behavior_full_interface() {
                return Some(spawn.slave_ids());
            }
            let spawn = spawn_guard.get_spawn_behavior_interface()?;
            Some(
                (0..spawn.get_spawn_count())
                    .filter_map(|index| spawn.get_spawn_object(index))
                    .collect(),
            )
        };
        if let Some(source) = self.object_source() {
            ids_for_source(source)
        } else {
            crate::object::registry::OBJECT_REGISTRY
                .with_object(self.source_obj, ids_for_source)
                .flatten()
        }
    }

    fn spawn_member_weapon_eligibility(
        &mut self,
        member: ObjectID,
        attack_type: AbleToAttackType,
        command_source: CommandSourceType,
    ) -> CanAttackResult {
        crate::object::registry::OBJECT_REGISTRY
            .with_object(member, |member_object| {
                member_object
                    .weapon_set
                    .get_able_to_use_weapon_against_target(
                        attack_type,
                        member,
                        self.target_obj,
                        Some(&self.resolved_pos),
                        command_source,
                        None,
                    )
            })
            .unwrap_or(CanAttackResult::NotPossible)
    }
}


fn attack_object_legality(
    source: &crate::object::Object,
    victim: &crate::object::Object,
    attack_type: AbleToAttackType,
    command_source: CommandSourceType,
    objects: Option<(&crate::object::Object, &crate::object::Object)>,
    world: Option<&dyn AiWorld>,
) -> CanAttackResult {
    use crate::common::ObjectStatusTypes;

    struct AdmissionHost<'a> {
        source: &'a crate::object::Object,
        victim: &'a crate::object::Object,
        objects: Option<(&'a crate::object::Object, &'a crate::object::Object)>,
        world: Option<&'a dyn AiWorld>,
    }

    impl AttackTargetAdmissionHost for AdmissionHost<'_> {
        fn disguised_controller_non_enemy(&mut self) -> bool {
            disguised_as_non_enemy(self.source, self.victim, self.world)
        }

        fn source_victim_relationship(&mut self) -> Relationship {
            match self.world {
                Some(world) => match world.relationship(self.source, self.victim) {
                    crate::object::contain::open_contain::ObjectRelationship::Enemy => {
                        Relationship::Enemies
                    }
                    crate::object::contain::open_contain::ObjectRelationship::Ally
                    | crate::object::contain::open_contain::ObjectRelationship::Self_ => {
                        Relationship::Allies
                    }
                    crate::object::contain::open_contain::ObjectRelationship::Neutral => {
                        Relationship::Neutral
                    }
                },
                None => self.source.relationship_to(self.victim),
            }
        }

        fn victim_enclosed_by_container(&mut self) -> bool {
            self.victim.get_contained_by().is_some_and(|container_id| {
                container_encloses(container_id, self.victim, self.objects, self.world)
            })
        }

        fn apparent_controller_relationship(&mut self) -> Option<Relationship> {
            object_apparent_controller_relationship(self.source, self.victim, self.world)
        }
    }

    let facts = AttackTargetAdmissionFacts {
        source_effectively_dead: source.is_effectively_dead(),
        victim_effectively_dead: victim.is_effectively_dead(),
        source_destroyed: source.is_destroyed(),
        victim_destroyed: victim.is_destroyed(),
        same_object: source.get_id() == victim.get_id(),
        same_controlling_player: source.get_controlling_player_id()
            == victim.get_controlling_player_id(),
        victim_masked: victim.test_status(ObjectStatusTypes::Masked),
        victim_unattackable: victim.is_kind_of(KindOf::Unattackable),
        victim_no_attack_from_ai: victim.test_status(ObjectStatusTypes::NoAttackFromAi),
        source_ignoring_stealth: source.test_status(ObjectStatusTypes::IgnoringStealth),
        victim_disguiser_kind: victim.is_kind_of(KindOf::Disguiser),
        victim_disguised: victim.test_status(ObjectStatusTypes::Disguised),
        victim_stealthed: victim.test_status(ObjectStatusTypes::Stealthed),
        victim_detected: victim.test_status(ObjectStatusTypes::Detected),
        victim_mine: victim.is_kind_of(KindOf::Mine),
        victim_script_targetable: victim
            .test_script_status_bit(ObjectScriptStatusBit::ScriptTargetable),
    };
    let mut host = AdmissionHost {
        source,
        victim,
        objects,
        world,
    };
    generals_sim::weapon::admit_attack_target(facts, attack_type, command_source, &mut host)
}

fn disguised_as_non_enemy(
    source: &crate::object::Object,
    victim: &crate::object::Object,
    world: Option<&dyn AiWorld>,
) -> bool {
    let Some(stealth) = victim.get_stealth() else {
        return false;
    };
    let Ok(stealth_guard) = stealth.lock() else {
        return false;
    };
    if !stealth_guard.is_disguised() {
        return false;
    }
    drop(stealth_guard);

    let mut disguised_index = None;
    for mut behavior in victim.get_behavior_modules() {
        let Ok(mut guard) = behavior.access() else {
            continue;
        };
        if let Some(idx) = guard.get_disguised_player_index() {
            disguised_index = Some(idx);
            break;
        }
    }
    let Some(idx) = disguised_index else {
        return false;
    };
    let Some(our_player) = (match world {
        Some(world) => source
            .get_controlling_player_id()
            .and_then(|id| world.player(id as i32)),
        None => source.get_controlling_player(),
    }) else {
        return false;
    };
    let Ok(our_guard) = our_player.read() else {
        return false;
    };
    let other_arc = match world {
        Some(world) => world.player(idx),
        None => player_list()
            .read()
            .ok()
            .and_then(|list| list.get_player(idx).cloned()),
    };
    let Some(other_arc) = other_arc else {
        return false;
    };
    let Ok(other_guard) = other_arc.read() else {
        return false;
    };
    let Some(other_team) = other_guard.get_default_team() else {
        return false;
    };
    let Ok(team_guard) = other_team.read() else {
        return false;
    };
    our_guard.get_relationship_with_team(&team_guard) != Relationship::Enemies
}

fn container_encloses(
    container_id: ObjectID,
    victim: &crate::object::Object,
    objects: Option<(&crate::object::Object, &crate::object::Object)>,
    world: Option<&dyn AiWorld>,
) -> bool {
    if let Some((source, target)) = objects {
        if source.get_id() == container_id {
            return container_encloses_with_object(source, victim);
        }
        if target.get_id() == container_id {
            return container_encloses_with_object(target, victim);
        }
    }
    if let Some(world) = world {
        return world
            .object(container_id)
            .and_then(|container| {
                container
                    .read()
                    .ok()
                    .map(|container| container_encloses_with_object(&container, victim))
            })
            .unwrap_or(false);
    }
    crate::object::registry::OBJECT_REGISTRY
        .with_object(container_id, |container| {
            container_encloses_with_object(container, victim)
        })
        .unwrap_or(false)
}

fn container_encloses_with_object(
    container: &crate::object::Object,
    victim: &crate::object::Object,
) -> bool {
    let Some(contain) = container.get_contain() else {
        return false;
    };
    let Ok(contain_guard) = contain.try_lock() else {
        return false;
    };
    contain_guard.is_enclosing_container_for(victim)
}

/// C++ `WeaponSet.cpp:552-571` — non-force FROM_PLAYER attack is
/// `NOT_POSSIBLE` when the victim contain's apparent controller is not
/// ENEMIES to the source team, unless `SCRIPT_TARGETABLE` and not ALLIES.
#[inline]
pub fn apparent_controller_blocks_player(
    apparent_controller_present: bool,
    source_team_to_apparent_default: Relationship,
    from_player: bool,
    script_targetable: bool,
    source_to_victim: Relationship,
) -> bool {
    generals_sim::weapon::apparent_controller_blocks_player(
        apparent_controller_present,
        source_team_to_apparent_default,
        from_player,
        script_targetable,
        source_to_victim,
    )
}

fn object_apparent_controller_relationship(
    source: &crate::object::Object,
    victim: &crate::object::Object,
    world: Option<&dyn AiWorld>,
) -> Option<Relationship> {
    let contain = victim.get_contain()?;
    let contain_guard = contain.try_lock().ok()?;
    let source_player = match world {
        Some(world) => source
            .get_controlling_player_id()
            .and_then(|id| world.player(id as i32)),
        None => source.get_controlling_player(),
    }?;
    let source_player_guard = source_player.read().ok()?;
    let apparent = match world {
        Some(world) => contain_guard.get_apparent_controlling_player_with_world(
            victim,
            Some(&source_player_guard),
            world,
        ),
        None => contain_guard.get_apparent_controlling_player(Some(&source_player_guard)),
    }?;
    let apparent_guard = apparent.read().ok()?;
    let apparent_team = apparent_guard.get_default_team()?;
    let apparent_team_guard = apparent_team.read().ok()?;
    let source_team = source.get_team()?;
    let source_team_guard = source_team.read().ok()?;
    Some(match world {
        Some(_) if source_team_guard.get_id() == apparent_team_guard.get_id() => {
            Relationship::Allies
        }
        Some(_) => source_team_guard
            .override_relationship_with_team(&apparent_team_guard)
            .unwrap_or_else(|| {
                source_player_guard.get_relationship_with_team(&apparent_team_guard)
            }),
        None => source_team_guard.get_relationship(&apparent_team_guard),
    })
}

fn garrison_fire_goal(
    container_id: ObjectID,
    source_id: ObjectID,
    target_pos: &Coord3D,
) -> Option<Option<Coord3D>> {
    crate::object::registry::OBJECT_REGISTRY
        .with_object(container_id, |container| {
            let Some(contain) = container.get_contain() else {
                return None;
            };
            let Ok(contain_guard) = contain.try_lock() else {
                return None;
            };
            if !contain_guard.is_garrisonable() {
                return None;
            }
            let enclosing = crate::object::registry::OBJECT_REGISTRY
                .with_object(source_id, |source| {
                    contain_guard.is_enclosing_container_for(source)
                })
                .unwrap_or(true);
            if !enclosing {
                return None;
            }
            // C++ WeaponSet.cpp:636-641 — fire-goal is calcBestGarrisonPosition,
            // not the container origin.
            let mut goal = *container.get_position();
            if contain_guard.calc_best_garrison_position(&mut goal, target_pos) {
                Some(Some(goal))
            } else {
                Some(None)
            }
        })
        .flatten()
}

fn garrison_fire_goal_for_objects(
    container_id: ObjectID,
    source: &crate::object::Object,
    target: &crate::object::Object,
    target_pos: &Coord3D,
    world: Option<&dyn AiWorld>,
) -> Option<Option<Coord3D>> {
    if source.get_id() == container_id {
        return garrison_fire_goal_for_container(source, source, target_pos);
    }
    if target.get_id() == container_id {
        return garrison_fire_goal_for_container(target, source, target_pos);
    }
    if let Some(world) = world {
        return world.object(container_id).and_then(|container| {
            let container = container.read().ok()?;
            garrison_fire_goal_for_container(&container, source, target_pos)
        });
    }
    crate::object::registry::OBJECT_REGISTRY
        .with_object(container_id, |container| {
            garrison_fire_goal_for_container(container, source, target_pos)
        })
        .flatten()
}

fn garrison_fire_goal_for_container(
    container: &crate::object::Object,
    source: &crate::object::Object,
    target_pos: &Coord3D,
) -> Option<Option<Coord3D>> {
    let Some(contain) = container.get_contain() else {
        return None;
    };
    let Ok(contain_guard) = contain.try_lock() else {
        return None;
    };
    if !contain_guard.is_garrisonable() || !contain_guard.is_enclosing_container_for(source) {
        return None;
    }
    let mut goal = *container.get_position();
    if contain_guard.calc_best_garrison_position(&mut goal, target_pos) {
        Some(Some(goal))
    } else {
        Some(None)
    }
}
fn passenger_fire_result(
    source_obj: ObjectID,
    attack_type: AbleToAttackType,
    target_obj: Option<ObjectID>,
    pos: &Coord3D,
    command_source: CommandSourceType,
) -> Option<CanAttackResult> {
    let members = crate::object::registry::OBJECT_REGISTRY.with_object(source_obj, |src| {
        let contain = src.get_contain()?;
        let contain_guard = contain.try_lock().ok()?;
        if !contain_guard.is_passenger_allowed_to_fire(None) {
            return None;
        }
        Some(contain_guard.get_contained_objects().into_owned())
    })??;

    for member_id in members {
        let result = crate::object::registry::OBJECT_REGISTRY.with_object(member_id, |member| {
            if !member.is_able_to_attack() {
                return CanAttackResult::NotPossible;
            }
            member.weapon_set.get_able_to_use_weapon_against_target(
                attack_type,
                member_id,
                target_obj,
                Some(pos),
                command_source,
                None,
            )
        });
        if matches!(
            result,
            Some(CanAttackResult::Possible) | Some(CanAttackResult::PossibleAfterMoving)
        ) {
            return result;
        }
    }
    None
}

fn passenger_fire_result_for_objects(
    source: &crate::object::Object,
    target: &crate::object::Object,
    attack_type: AbleToAttackType,
    pos: &Coord3D,
    command_source: CommandSourceType,
) -> Option<CanAttackResult> {
    let contain = source.get_contain()?;
    let contain_guard = contain.try_lock().ok()?;
    if !contain_guard.is_passenger_allowed_to_fire(None) {
        return None;
    }
    let members = contain_guard.get_contained_objects().into_owned();
    drop(contain_guard);

    for member_id in members {
        let result = if member_id == target.get_id() {
            use_weapon_with_objects(target, target, attack_type, pos, command_source)
        } else {
            crate::object::registry::OBJECT_REGISTRY.with_object(member_id, |member| {
                use_weapon_with_objects(member, target, attack_type, pos, command_source)
            })?
        };
        if matches!(
            result,
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        ) {
            return Some(result);
        }
    }
    None
}

fn use_weapon_with_objects(
    source: &crate::object::Object,
    target: &crate::object::Object,
    attack_type: AbleToAttackType,
    pos: &Coord3D,
    command_source: CommandSourceType,
) -> CanAttackResult {
    let able = source.is_able_to_attack();
    if !able {
        return CanAttackResult::NotPossible;
    }
    source
        .weapon_set
        .get_able_to_use_weapon_against_target_inner(
            attack_type,
            source.get_id(),
            Some(target.get_id()),
            Some(pos),
            command_source,
            None,
            Some((source, target)),
            None,
        )
        .expect("passenger compatibility eligibility is infallible")
}

fn spawn_slave_result(
    source_obj: ObjectID,
    attack_type: AbleToAttackType,
    target_obj: Option<ObjectID>,
    pos: &Coord3D,
    command_source: CommandSourceType,
) -> Option<CanAttackResult> {
    let source_arc = crate::helpers::TheGameLogic::find_object_by_id(source_obj)?;
    let source_guard = source_arc.read().ok()?;
    let mut spawn_mod = source_guard.get_spawn_behavior_interface_public()?;
    drop(source_guard);
    let mut spawn_guard = spawn_mod.access().ok()?;

    // C++ WeaponSet.cpp:741-744 + SpawnBehavior.cpp:424-432: victim may be
    // NULL for ground attacks; slaves still run getAbleToUseWeaponAgainstTarget.
    let Some(target_id) = target_obj else {
        let spawn = spawn_guard.get_spawn_behavior_interface()?;
        let ids: Vec<ObjectID> = (0..spawn.get_spawn_count())
            .filter_map(|i| spawn.get_spawn_object(i))
            .collect();
        drop(spawn_guard);
        return spawn_slave_ground_result(ids, attack_type, pos, command_source);
    };

    let victim_arc = crate::helpers::TheGameLogic::find_object_by_id(target_id)?;
    let spawn = spawn_guard.get_spawn_behavior_full_interface()?;
    let victim_guard = victim_arc.read().ok()?;
    Some(spawn.get_can_any_slaves_use_weapon_against_target(
        attack_type,
        &victim_guard,
        pos,
        command_source,
    ))
}

fn spawn_slave_result_for_objects(
    source: &crate::object::Object,
    target: &crate::object::Object,
    attack_type: AbleToAttackType,
    pos: &Coord3D,
    command_source: CommandSourceType,
) -> Option<CanAttackResult> {
    let mut spawn_mod = source.get_spawn_behavior_interface_public()?;
    let mut spawn_guard = spawn_mod.access().ok()?;
    let spawn = spawn_guard.get_spawn_behavior_full_interface()?;
    Some(spawn.get_can_any_slaves_use_weapon_against_target(
        attack_type,
        target,
        pos,
        command_source,
    ))
}

fn spawn_slave_ground_result(
    spawn_ids: Vec<ObjectID>,
    attack_type: AbleToAttackType,
    pos: &Coord3D,
    command_source: CommandSourceType,
) -> Option<CanAttackResult> {
    let mut invalid_shot = false;
    for spawn_id in spawn_ids {
        let result = crate::object::registry::OBJECT_REGISTRY.with_object(spawn_id, |member| {
            member.weapon_set.get_able_to_use_weapon_against_target(
                attack_type,
                spawn_id,
                None,
                Some(pos),
                command_source,
                None,
            )
        });
        match result {
            Some(CanAttackResult::Possible) | Some(CanAttackResult::PossibleAfterMoving) => {
                return result;
            }
            Some(CanAttackResult::InvalidShot) => invalid_shot = true,
            _ => {}
        }
    }
    Some(if invalid_shot {
        CanAttackResult::InvalidShot
    } else {
        CanAttackResult::NotPossible
    })
}

#[cfg(test)]
mod apparent_controller_blocks_player_tests {
    use super::*;

    #[test]
    fn from_player_blocks_non_enemy_apparent_without_script_targetable() {
        assert!(apparent_controller_blocks_player(
            true,
            Relationship::Neutral,
            true,
            false,
            Relationship::Enemies,
        ));
        assert!(apparent_controller_blocks_player(
            true,
            Relationship::Allies,
            true,
            false,
            Relationship::Enemies,
        ));
        assert!(!apparent_controller_blocks_player(
            true,
            Relationship::Enemies,
            true,
            false,
            Relationship::Enemies,
        ));
        assert!(!apparent_controller_blocks_player(
            false,
            Relationship::Neutral,
            true,
            false,
            Relationship::Enemies,
        ));
        assert!(!apparent_controller_blocks_player(
            true,
            Relationship::Neutral,
            false,
            false,
            Relationship::Enemies,
        ));
        assert!(!apparent_controller_blocks_player(
            true,
            Relationship::Neutral,
            true,
            true,
            Relationship::Enemies,
        ));
        assert!(apparent_controller_blocks_player(
            true,
            Relationship::Neutral,
            true,
            true,
            Relationship::Allies,
        ));
    }
}
