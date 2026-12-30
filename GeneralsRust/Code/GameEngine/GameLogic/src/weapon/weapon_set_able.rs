//! Borrowed GameLogic observations for the simulation's WeaponSet decisions.
//! Only the legacy ID entry points need to look up the two principals.

use super::{Weapon, WeaponSet, WeaponSlotType};
use crate::attack::{AbleToAttackType, CanAttackResult};
use crate::common::{
    CommandSourceType, Coord3D, KindOf, ObjectID, ObjectStatusTypes, Relationship,
};
use crate::object::collide::{CollideInfo, collide_test_dispatch};
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::{Object, ObjectScriptStatusBit};
use crate::terrain::BridgeAttackInfo;
use generals_sim::weapon::{
    AttackTargetAdmissionFacts, AttackTargetAdmissionHost, VictimAntiMaskFacts, WeaponAntiMask,
    WeaponEligibilityHost, WeaponEligibilityPosition as Point, WeaponEligibilityQuery,
    WeaponSetEligibilityFacts, WeaponSlotEligibilityFacts, WeaponSourceEligibilityFacts,
    WeaponVictimEligibilityFacts, admit_attack_target, evaluate_weapon_eligibility,
    goal_position_within_attack_range, position_within_attack_range, victim_anti_mask,
    victim_within_attack_range,
};

pub use generals_sim::weapon::apparent_controller_blocks_player;

fn point(pos: &Coord3D) -> Point {
    Point::new(pos.x, pos.y, pos.z)
}

fn mask_facts(victim: &Object) -> VictimAntiMaskFacts {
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

pub(super) fn get_victim_anti_mask_for_object(victim: &Object) -> u32 {
    victim_anti_mask(mask_facts(victim))
}

pub fn get_victim_anti_mask(id: ObjectID) -> u32 {
    OBJECT_REGISTRY
        .get_object(id)
        .and_then(|actor| {
            let target = actor.try_read().ok()?;
            Some(get_victim_anti_mask_for_object(&target))
        })
        .unwrap_or(0)
}

fn controller(object: &Object) -> Option<i32> {
    object
        .controlling_player_id_from_pin()
        .ok()
        .flatten()
        .map(|id| id as i32)
}

struct Admission<'a> {
    source: &'a Object,
    victim: &'a Object,
}

impl Admission<'_> {
    fn facts(&self) -> AttackTargetAdmissionFacts {
        let source = self.source;
        let victim = self.victim;
        AttackTargetAdmissionFacts {
            source_effectively_dead: source.is_effectively_dead(),
            victim_effectively_dead: victim.is_effectively_dead(),
            source_destroyed: source.is_destroyed(),
            victim_destroyed: victim.is_destroyed(),
            same_object: source.get_id() == victim.get_id(),
            same_controlling_player: controller(source) == controller(victim),
            victim_masked: victim.test_status(ObjectStatusTypes::Masked),
            victim_unattackable: victim.is_kind_of(KindOf::Unattackable),
            victim_no_attack_from_ai: victim.test_status(ObjectStatusTypes::NoAttackFromAi),
            source_ignoring_stealth: source.test_status(ObjectStatusTypes::IgnoringStealth),
            victim_disguiser_kind: victim.is_kind_of(KindOf::Disguiser),
            victim_disguised: victim.test_status(ObjectStatusTypes::Disguised),
            victim_stealthed: victim.is_stealthed(),
            victim_detected: victim.test_status(ObjectStatusTypes::Detected),
            victim_mine: victim.is_kind_of(KindOf::Mine),
            victim_script_targetable: victim
                .test_script_status_bit(ObjectScriptStatusBit::ScriptTargetable),
        }
    }

    fn disguise_relationship(&self) -> Option<Relationship> {
        let world = self.source.owning_world_services()?;
        let players = world.players().try_read().ok()?;
        let observer = players
            .get_player(controller(self.source)?)?
            .try_read()
            .ok()?;
        let apparent = players
            .get_player(self.victim.disguised_player_index()?)?
            .try_read()
            .ok()?;
        Some(observer.get_relationship(&apparent))
    }
}

impl AttackTargetAdmissionHost for Admission<'_> {
    fn disguised_controller_non_enemy(&mut self) -> bool {
        self.disguise_relationship()
            .is_some_and(|rel| rel != Relationship::Enemies)
    }

    fn source_victim_relationship(&mut self) -> Relationship {
        self.source
            .owning_world_services()
            .and_then(|world| {
                let players = world.players().try_read().ok()?;
                Some(
                    self.source
                        .relationship_to_with_players(self.victim, &players),
                )
            })
            .unwrap_or(Relationship::Neutral)
    }

    fn victim_enclosed_by_container(&mut self) -> bool {
        let Some(id) = self.victim.get_contained_by() else {
            return false;
        };
        let enclosed = |carrier: &Object| {
            carrier.get_contain().is_some_and(|contain| {
                contain
                    .try_lock()
                    .is_ok_and(|c| c.is_enclosing_container_for(self.victim))
            })
        };
        if id == self.source.get_id() {
            return enclosed(self.source);
        }
        if id == self.victim.get_id() {
            return true;
        }
        self.source
            .owning_world_services()
            .and_then(|world| world.object_registry().get_object(id))
            .is_some_and(|actor| actor.try_read().is_ok_and(|carrier| enclosed(&carrier)))
    }

    fn apparent_controller_relationship(&mut self) -> Option<Relationship> {
        let contain = self.victim.get_contain()?;
        let world = self.source.owning_world_services()?;
        let players = world.players().try_read().ok()?;
        let observer = players
            .get_player(controller(self.source)?)?
            .try_read()
            .ok()?;
        let controller = contain
            .try_lock()
            .ok()?
            .apparent_controlling_player_for_owner(self.victim, Some(&observer), &|id| {
                players.get_player(id).cloned()
            })?;
        let team = controller.try_read().ok()?.get_default_team()?;
        let team = team.try_read().ok()?;
        let source_team = self.source.retained_team()?;
        let source_team = source_team.try_read().ok()?;
        Some(
            source_team
                .override_relationship_with_team(&team)
                .unwrap_or_else(|| observer.get_relationship_with_team(&team)),
        )
    }
}

/// The ancestry chain keeps recursive passenger and slave queries from
/// re-locking an already borrowed source, including malformed containment cycles.
struct Targeting<'a> {
    weapons: &'a WeaponSet,
    source: &'a Object,
    victim: Option<&'a Object>,
    position: &'a Coord3D,
    parent: Option<&'a Self>,
}

impl<'a> Targeting<'a> {
    fn new(
        weapons: &'a WeaponSet,
        source: &'a Object,
        victim: Option<&'a Object>,
        pos: &'a Coord3D,
    ) -> Self {
        Self {
            weapons,
            source,
            victim,
            position: victim.map_or(pos, Object::get_position),
            parent: None,
        }
    }

    fn source_facts(&self) -> WeaponSourceEligibilityFacts {
        WeaponSourceEligibilityFacts {
            position: point(self.source.get_position()),
            bounding_circle_radius: self.source.get_geometry_info().get_bounding_circle_radius(),
            immobile: self.source.is_kind_of(KindOf::Immobile),
            spawns_are_the_weapons: self.source.is_kind_of(KindOf::SpawnsAreTheWeapons),
            contained: self.source.get_contained_by().is_some(),
            hero: self.source.is_kind_of(KindOf::Hero),
        }
    }

    fn victim_facts(&self) -> Option<WeaponVictimEligibilityFacts> {
        self.victim.map(|victim| WeaponVictimEligibilityFacts {
            anti_mask: mask_facts(victim),
            position: point(victim.get_position()),
            bounding_circle_radius: victim.get_geometry_info().get_bounding_circle_radius(),
            bridge: victim.is_kind_of(KindOf::Bridge),
            structure: victim.is_kind_of(KindOf::Structure),
        })
    }

    fn slot_facts(&self, weapon: &Weapon) -> WeaponSlotEligibilityFacts {
        WeaponSlotEligibilityFacts {
            attack_range: if weapon.is_leech_range_active() {
                f32::INFINITY
            } else {
                weapon.get_attack_range_for_object(self.source)
            },
            minimum_attack_range: weapon.get_minimum_attack_range(),
            contact_weapon: weapon.is_contact_weapon(),
            damage_type: weapon.get_damage_type(),
        }
    }

    fn evaluate(
        &mut self,
        attack_type: AbleToAttackType,
        command_source: CommandSourceType,
        specific_slot: Option<WeaponSlotType>,
    ) -> CanAttackResult {
        let set = self.weapons;
        let query = WeaponEligibilityQuery {
            attack_type,
            command_source,
            source: self.source_facts(),
            victim: self.victim_facts(),
            position: point(self.position),
            weapon_set: WeaponSetEligibilityFacts {
                current_slot: set.current_weapon,
                current_weapon_locked: set.is_current_weapon_locked(),
                specific_slot,
                total_anti_mask: set.total_anti_mask(),
                has_damage_weapon: set.has_any_damage_weapon(),
                has_pitch_limit: set.equipped().any(Weapon::pitch_limited),
                weapons: WeaponSet::SLOTS.map(|slot| {
                    set.get_weapon_in_slot(slot)
                        .map(|weapon| self.slot_facts(weapon))
                }),
            },
        };
        evaluate_weapon_eligibility(query, self)
    }

    fn with_member<T>(&self, id: ObjectID, f: impl FnOnce(&Object) -> T) -> Option<T> {
        if self.victim.is_some_and(|victim| victim.get_id() == id) {
            return None;
        }
        let mut ancestor = Some(self);
        while let Some(existing) = ancestor {
            if existing.source.get_id() == id {
                return None;
            }
            ancestor = existing.parent;
        }
        let world = self.source.owning_world_services()?;
        let actor = world.object_registry().get_object(id)?;
        let member = actor.try_read().ok()?;
        Some(f(&member))
    }

    fn member_result(
        &self,
        id: ObjectID,
        attack: AbleToAttackType,
        command: CommandSourceType,
    ) -> CanAttackResult {
        self.with_member(id, |member| {
            Self::for_member(self, member).evaluate(attack, command, None)
        })
        .unwrap_or(CanAttackResult::NotPossible)
    }

    fn for_member<'m>(parent: &'m Self, source: &'m Object) -> Targeting<'m> {
        Targeting {
            weapons: &source.weapon_set,
            source,
            victim: parent.victim,
            position: parent.position,
            parent: Some(parent),
        }
    }
}

impl WeaponEligibilityHost for Targeting<'_> {
    type MemberId = ObjectID;

    fn enclosing_garrison_goal(&mut self) -> Option<Option<Point>> {
        let carrier_id = self.source.get_contained_by()?;
        let goal = |carrier: &Object| {
            let contain = carrier.get_contain()?;
            let contain = contain.try_lock().ok()?;
            if !contain.is_enclosing_container_for(self.source) {
                return None;
            }
            let mut origin = *self.source.get_position();
            Some(
                contain
                    .calc_best_garrison_position(&mut origin, self.position)
                    .then(|| point(&origin)),
            )
        };
        if let Some(parent) = self.parent.filter(|p| p.source.get_id() == carrier_id) {
            return goal(parent.source);
        }
        self.with_member(carrier_id, goal).flatten()
    }

    fn bridge_attack_points(&mut self) -> Option<(Point, Point)> {
        let victim = self.victim?;
        let world = self.source.owning_world_services()?;
        let terrain = world.terrain().try_read().ok()?;
        // TerrainLogic::get_bridge_attack_points looks up the victim again on
        // a map miss. Use its already-borrowed position for that fallback.
        let mut points = BridgeAttackInfo::new();
        points.attack_point1 = *victim.get_position();
        points.attack_point2 = *victim.get_position();
        terrain.for_each_bridge(|bridge| {
            let info = bridge.get_bridge_info();
            if info.bridge_object_id == victim.get_id() {
                info.attack_points(&mut points);
            }
        });
        Some((point(&points.attack_point1), point(&points.attack_point2)))
    }

    fn contact_collision(&mut self) -> bool {
        let Some(victim) = self.victim else {
            return false;
        };
        let shape = |obj: &Object| {
            CollideInfo::new(
                *obj.get_position(),
                crate::object::collide::GeometryInfo::from_engine_geometry(
                    &obj.get_geometry_info().shape,
                ),
                obj.get_orientation(),
            )
        };
        let a = shape(self.source);
        let b = shape(victim);
        collide_test_dispatch(a.geom.get_geom_type(), b.geom.get_geom_type(), &a, &b, None)
    }

    fn slot_within_target_pitch(&mut self, slot: WeaponSlotType) -> bool {
        self.weapons.get_weapon_in_slot(slot).is_some_and(|weapon| {
            self.victim
                .is_none_or(|victim| weapon.is_within_target_pitch_for_objects(self.source, victim))
        })
    }

    fn estimate_slot_damage(&mut self, slot: WeaponSlotType) -> f32 {
        self.weapons
            .get_weapon_in_slot(slot)
            .zip(self.victim)
            .map_or(0.0, |(weapon, victim)| {
                weapon.estimate_weapon_damage_for_objects(self.source, victim)
            })
    }

    fn passenger_fire_members(&mut self) -> Option<Vec<ObjectID>> {
        let contain = self.source.get_contain()?;
        let guard = contain.try_lock().ok()?;
        guard
            .is_passenger_allowed_to_fire(None)
            .then(|| guard.get_contained_objects().into_owned())
    }

    fn passenger_member_can_attack(&mut self, member: ObjectID) -> bool {
        self.with_member(member, |object| object.can_attack_from(self.source))
            .unwrap_or(false)
    }

    fn passenger_member_weapon_eligibility(
        &mut self,
        id: ObjectID,
        attack: AbleToAttackType,
        command: CommandSourceType,
    ) -> CanAttackResult {
        self.member_result(id, attack, command)
    }

    fn spawn_members(&mut self) -> Option<Vec<ObjectID>> {
        self.source.attack_slave_ids()
    }

    fn spawn_member_weapon_eligibility(
        &mut self,
        id: ObjectID,
        attack: AbleToAttackType,
        command: CommandSourceType,
    ) -> CanAttackResult {
        self.member_result(id, attack, command)
    }
}

impl WeaponSet {
    pub(crate) fn total_anti_mask(&self) -> u32 {
        self.equipped().fold(0, |mask, weapon| {
            mask | weapon.get_template().anti_mask.bits()
        })
    }

    pub(crate) fn eligible_target(
        &self,
        attack: AbleToAttackType,
        source: &Object,
        victim: &Object,
        command: CommandSourceType,
        slot: Option<WeaponSlotType>,
    ) -> CanAttackResult {
        let mut admission = Admission { source, victim };
        if admit_attack_target(admission.facts(), attack, command, &mut admission)
            != CanAttackResult::Possible
        {
            return CanAttackResult::NotPossible;
        }
        self.eligible_weapon(
            attack,
            source,
            Some(victim),
            victim.get_position(),
            command,
            slot,
        )
    }

    pub(crate) fn eligible_weapon(
        &self,
        attack: AbleToAttackType,
        source: &Object,
        victim: Option<&Object>,
        position: &Coord3D,
        command: CommandSourceType,
        slot: Option<WeaponSlotType>,
    ) -> CanAttackResult {
        Targeting::new(self, source, victim, position).evaluate(attack, command, slot)
    }

    /// A set-wide admission may be supplied by a different slot. Delivery
    /// requires this specific weapon's mask, pitch, and current range to fit.
    pub(crate) fn slot_covers(
        &self,
        source: &Object,
        slot: WeaponSlotType,
        victim: Option<&Object>,
        pos: &Coord3D,
    ) -> bool {
        let Some(weapon) = self.get_weapon_in_slot(slot) else {
            return false;
        };
        let mut host = Targeting::new(self, source, victim, pos);
        let victim = host.victim_facts();
        let mask = victim.map_or(WeaponAntiMask::GROUND, |facts| {
            victim_anti_mask(facts.anti_mask)
        });
        if !weapon.get_template().anti_mask.contains(mask) || !host.slot_within_target_pitch(slot) {
            return false;
        }
        let weapon = host.slot_facts(weapon);
        let source = host.source_facts();
        if source.contained
            && let Some(goal) = host.enclosing_garrison_goal()
        {
            return goal.is_some_and(|origin| {
                goal_position_within_attack_range(
                    weapon,
                    source.bounding_circle_radius,
                    origin,
                    point(host.position),
                    victim.map_or(0.0, |v| v.bounding_circle_radius),
                )
            });
        }
        if let Some(victim) = victim {
            victim_within_attack_range(weapon, source, victim, &mut host)
        } else {
            position_within_attack_range(weapon, source, point(pos))
        }
    }

    pub fn get_able_to_attack_specific_object(
        &self,
        attack: AbleToAttackType,
        source: ObjectID,
        victim: ObjectID,
        command: CommandSourceType,
        slot: Option<WeaponSlotType>,
    ) -> CanAttackResult {
        with_pair(source, Some(victim), |source, victim| {
            Some(self.eligible_target(attack, source, victim?, command, slot))
        })
    }

    pub fn get_able_to_use_weapon_against_target(
        &self,
        attack: AbleToAttackType,
        source: ObjectID,
        victim: Option<ObjectID>,
        pos: Option<&Coord3D>,
        command: CommandSourceType,
        slot: Option<WeaponSlotType>,
    ) -> CanAttackResult {
        with_pair(source, victim, |source, victim| {
            let position = victim.map(Object::get_position).or(pos)?;
            Some(self.eligible_weapon(attack, source, victim, position, command, slot))
        })
    }
}

fn with_pair(
    source: ObjectID,
    victim: Option<ObjectID>,
    query: impl FnOnce(&Object, Option<&Object>) -> Option<CanAttackResult>,
) -> CanAttackResult {
    let run = || {
        let actor = OBJECT_REGISTRY.get_object(source)?;
        let source = actor.try_read().ok()?;
        if let Some(id) = victim {
            if id == source.get_id() {
                return None;
            }
            let actor = OBJECT_REGISTRY.get_object(id)?;
            let target = actor.try_read().ok()?;
            query(&source, Some(&target))
        } else {
            query(&source, None)
        }
    };
    run().unwrap_or(CanAttackResult::NotPossible)
}
