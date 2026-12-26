//! Host tick `impl GameLogic` — weapon range, squish, and pursuit checks.
#![allow(unused_imports, non_snake_case)]
use super::super::super::*;
use super::{PursuitPathCheck, pursuit_path_check, spawns_are_the_weapons_forces_on_ground};

impl GameLogic {
    /// C++ canPursue residual for AttackStateMachine CHASE vs APPROACH.

    /// C++ outOfWeaponRangeObject state condition.
    ///
    /// True when view is LOS-blocked or target is outside attack range
    /// (unless leech-range is active).
    pub fn out_of_weapon_range_object(&self, unit_id: ObjectId, victim_id: ObjectId) -> bool {
        self.out_of_weapon_range_object_with_optional_solo_set(
            unit_id,
            victim_id,
            Some(&self.solo_weapon_bonus_set),
        )
    }

    pub(crate) fn out_of_weapon_range_object_with_solo_set(
        &self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> bool {
        self.out_of_weapon_range_object_with_optional_solo_set(unit_id, victim_id, Some(solo_set))
    }

    fn out_of_weapon_range_object_with_optional_solo_set(
        &self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> bool {
        let contained = self.objects.get(&unit_id).and_then(|obj| obj.contained_by);
        let container_ground = contained.is_some_and(|id| {
            self.objects.get(&id).is_some_and(|container| {
                container.is_kind_of(crate::game_logic::KindOf::Structure)
                    || !container.status.airborne_target
            })
        });
        let Some(obj) = self.objects.get(&unit_id) else {
            return true;
        };
        let Some(victim) = self.objects.get(&victim_id) else {
            return true;
        };
        if obj.weapon.is_none() && obj.secondary_weapon.is_none() && obj.tertiary_weapon.is_none() {
            return true;
        }
        // C++ AIAttackState queries the *current* weapon, not whichever
        // weapon happens to have the longest range.  A lock owns that
        // identity, including TERTIARY, and invalid restored slots fail
        // closed instead of becoming PRIMARY.
        let Some(slot) = obj.selected_weapon_slot() else {
            return true;
        };
        let Some(weapon) = obj.weapon_slot(slot) else {
            return true;
        };
        // Leech range: temporarily unlimited while engaged, but
        // only for the selected concrete slot.
        if obj.leech_range_active_for_slot(slot) {
            return false;
        }
        // C++ Weapon.cpp:531 isContactWeapon: authored range only.
        let contact = crate::game_logic::weapon_bootstrap::is_contact_effective_range(weapon.range);
        let spawns = spawns_are_the_weapons_forces_on_ground(obj);
        let immobile = obj.is_kind_of(crate::game_logic::KindOf::Immobile);
        // C++ AIStates.cpp:1090 starts true and queries ground movement only
        // when getAI() is non-null. A present AI with no current locomotor
        // returns false (AIUpdate.cpp:2353); an absent AI stays on the ground.
        // Unknown host metadata retains the existing movement fallback.
        let ai_on_ground = match obj.get_template().authored_ai_update_interface() {
            Some(false) => true,
            Some(true) | None => {
                crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
            }
        };
        let on_ground = immobile || spawns || container_ground || ai_on_ground;
        let victim_high = victim.is_significantly_above_terrain();
        if !contact && on_ground && !victim_high {
            let to = victim.get_position();
            if self.attack_view_blocked(unit_id, Some(victim_id), to) {
                return true;
            }
        }
        !solo_set.map_or_else(
            || obj.is_within_attack_range_for_slot(slot, victim),
            |set| obj.is_within_attack_range_for_slot_with_solo_set(slot, victim, set),
        )
    }

    // Shared by wantToSquishTarget and canPursue (AIStates.cpp:1153,2350).
    // Only the former checks containment and DONT_AUTO_CRUSH_INFANTRY.
    fn computer_can_squish(&self, obj: &Object, victim: &Object) -> bool {
        use game_engine::common::game_common::Relationship;
        if self.out_to_ram(obj, victim.id) { return true; }
        self.ai_definitions.data().ai_crushes_infantry
            && obj
                .owner_player_id
                .and_then(|pid| self.players.get(&pid))
                .is_some_and(|player| player.is_computer())
            && obj.can_crush_or_squish(
                victim,
                self.object_relationship(obj, victim) == Relationship::Allies,
            )
    }

    /// C++ wantToSquishTarget state condition (AIStates.cpp:1140-1166).
    pub fn want_to_squish_target(&self, unit_id: ObjectId, victim_id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&unit_id) else {
            return false;
        };
        let Some(victim) = self.objects.get(&victim_id) else {
            return false;
        };
        self.out_to_ram(obj, victim_id) || victim.contained_by.is_none()
            && obj
                .selected_weapon_slot()
                .is_some_and(|slot| obj.is_weapon_slot_on_turret(slot))
            && self.computer_can_squish(obj, victim)
            && !obj.get_template().receiving_client_template.as_ref().is_some_and(|template| {
                use game_engine::common::system::kind_of::KindOfMask;
                template.authored_kind_of_bits() & KindOfMask::DONT_AUTO_CRUSH_INFANTRY.bits() != 0
            })
    }

    pub fn should_chase_attack_target(&self, unit_id: ObjectId, victim_id: ObjectId) -> bool {
        let Some(u) = self.objects.get(&unit_id) else {
            return false;
        };
        let Some(v) = self.objects.get(&victim_id) else {
            return false;
        };
        if !u.is_alive() || !v.is_alive() {
            return false;
        }
        // Immobile / projectile: never chase.
        if !u.can_move() || u.is_kind_of(crate::game_logic::KindOf::Projectile) {
            return false;
        }
        // Stealthed undetected.
        if v.status.stealthed && !v.status.detected && !v.status.disguised {
            return false;
        }
        // AIStates.cpp:2335-2348. Standalone objects use embedded physics;
        // receiving templates must actually supply a PhysicsBehavior.
        if !u
            .selected_weapon_slot()
            .is_some_and(|slot| u.is_weapon_slot_on_turret(slot))
            || (v.get_template().receiving_object_definition.is_some()
                && !v.authors_behavior_module("PhysicsBehavior"))
        {
            return false;
        }
        self.computer_can_squish(u, v) || u.can_pursue_target(v)
    }

    // AIStates.cpp:2945-2996. A fresh pursuit must not inherit the previous
    // approach route's target sample or its recomputation deadline.
    pub(super) fn enter_attack_pursuit(&mut self, unit_id: ObjectId, victim_id: ObjectId, frame: u32) -> bool {
        let Some(unit) = self.objects.get(&unit_id) else {
            return false;
        };
        if unit.guard_retaliate_victim().is_none()
            && unit.last_command_source == crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI
            && unit.owner_player_id.and_then(|id| self.players.get(&id)).is_some_and(|p| p.is_human)
        {
            return false;
        }
        if !self.should_chase_attack_target(unit_id, victim_id) {
            return false;
        }
        let force = unit.force_attack;
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.set_adjust_destinations(false);
            unit.set_prev_victim_pos(Some(glam::Vec3::ZERO));
            unit.set_approach_timestamp(0u32.wrapping_sub(crate::game_logic::MIN_RECOMPUTE_TIME_RESIDUAL));
        }
        self.set_turret_target_object(unit_id, Some(victim_id), force);
        if !self.update_attack_pursuit_path(unit_id, victim_id, frame) {
            return false;
        }
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.set_attack_substate(crate::game_logic::AttackSubState::ChaseTarget);
            unit.set_status_moving(true);
        }
        true
    }

    pub(super) fn update_attack_pursuit_path(&mut self, unit_id: ObjectId, victim_id: ObjectId, frame: u32) -> bool {
        let (Some(unit), Some(victim)) = (self.objects.get(&unit_id), self.objects.get(&victim_id)) else {
            return false;
        };
        // Stealth and loss of a turret end pursuit even while waiting on a path.
        if !unit.can_move()
            || (victim.status.stealthed && !victim.status.detected && !victim.status.disguised)
            || !unit.selected_weapon_slot().is_some_and(|slot| unit.is_weapon_slot_on_turret(slot))
        {
            return false;
        }
        let target = victim.get_position();
        let check = pursuit_path_check(
            unit.is_blocked_and_stuck,
            unit.waiting_for_path,
            unit.movement.path.is_empty(),
            frame,
            unit.approach_timestamp(),
            unit.get_position(),
            unit.prev_victim_pos(),
            target,
        );
        match check {
            PursuitPathCheck::Exit => return false,
            PursuitPathCheck::Wait => return true,
            PursuitPathCheck::Unchanged | PursuitPathCheck::Repath => {
                if let Some(unit) = self.objects.get_mut(&unit_id) {
                    unit.set_approach_timestamp(frame);
                }
            }
        }
        if check == PursuitPathCheck::Unchanged {
            return true;
        }
        if !self.should_chase_attack_target(unit_id, victim_id) {
            return false;
        }
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.set_prev_victim_pos(Some(target));
            unit.set_adjust_destinations(true);
            unit.is_final_goal = false;
            unit.is_attack_path = false;
        }
        self.request_object_path(unit_id, target);
        true
    }

}
