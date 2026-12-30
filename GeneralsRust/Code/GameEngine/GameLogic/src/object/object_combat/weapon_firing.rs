//! Object.cpp:1451-1540. Only an accepted delivery consumes a shot.

use super::*;
use crate::weapon::{ShotAim, WeaponBonus, WeaponDelayedDamageInfo};
use game_engine::common::common_services::{LogicRandom, ReceivingLogicRandom};

#[derive(Clone, Copy)]
enum Aim {
    Object(ObjectID),
    Position(Coord3D),
}

impl Object {
    pub fn fire_current_weapon_at_position(&mut self, pos: &Coord3D) -> Result<(), ObjectError> {
        self.fire_current_weapon(Aim::Position(*pos))
    }

    pub fn fire_current_weapon_at_target_id(&mut self, id: ObjectID) -> Result<(), ObjectError> {
        self.fire_current_weapon(Aim::Object(id))
    }

    fn fire_current_weapon(&mut self, aim: Aim) -> Result<(), ObjectError> {
        let (_, slot) = self.get_current_weapon().ok_or(ObjectError::NoWeapon)?;
        self.fire_slot(slot, aim)
    }

    pub fn fire_linked_turret_slot_at_position(
        &mut self,
        slot: WeaponSlotType,
        pos: &Coord3D,
    ) -> Result<(), ObjectError> {
        self.fire_slot(slot, Aim::Position(*pos))
    }

    fn fire_slot(&mut self, slot: WeaponSlotType, aim: Aim) -> Result<(), ObjectError> {
        if self.is_destroyed() || self.is_effectively_dead() {
            return Err(ObjectError::AlreadyDead);
        }
        let world = self.owning_world_services().ok_or_else(|| {
            ObjectError::WeaponFireFailed("firing object has no live owner".into())
        })?;
        let frame = world.logic_frame();
        let weapon = self.get_weapon_in_slot(slot).ok_or(ObjectError::NoWeapon)?;
        if !self.attack_fire.allows_slot(slot)
            || weapon.peek_status_at(frame) != WeaponStatus::ReadyToFire
        {
            return Err(ObjectError::WeaponNotReady);
        }
        let rule = Arc::clone(weapon.get_template());
        let bonus = self.weapon_bonus_for(weapon);
        let (id, aim, marked) = match aim {
            Aim::Position(pos) => {
                if !self.can_fire_at(slot, None, &pos) {
                    return Err(ObjectError::TargetInvalid);
                }
                (INVALID_ID, ShotAim::ground(&pos), false)
            }
            Aim::Object(id) => {
                if id == INVALID_ID || id == self.id {
                    return Err(ObjectError::TargetInvalid);
                }
                let actor = world
                    .object_registry()
                    .get_object(id)
                    .ok_or(ObjectError::TargetInvalid)?;
                {
                    let target = actor.try_read().map_err(|_| ObjectError::LockPoisoned)?;
                    if target.get_id() != id
                        || !self.can_fire_at(slot, Some(&target), target.get_position())
                    {
                        return Err(ObjectError::TargetInvalid);
                    }
                    (
                        id,
                        ShotAim::object(&actor, &target),
                        target.test_status(ObjectStatusTypes::FaerieFire),
                    )
                }
            }
        };
        if !self.prepare_slot(slot, frame, &bonus, id)? {
            return Err(ObjectError::WeaponNotReady);
        }
        WeaponDelayedDamageInfo::deliver(&world, self, slot, bonus.clone(), aim, frame)?;
        let mut rng = ReceivingLogicRandom::new(world.common());
        let weapon = self
            .get_weapon_in_slot_mut(slot)
            .ok_or(ObjectError::NoWeapon)?;
        let reloaded = weapon.commit_accepted_shot(frame, &bonus, |lo, hi| rng.next_int(lo, hi));
        let next = weapon.get_possible_next_shot_frame();
        self.weapon_set.share_reload_from(slot);
        self.set_firing_condition_for_current_weapon();
        let mut tracker = self
            .installed
            .helpers
            .firing_tracker
            .take()
            .unwrap_or_else(|| Box::new(FiringTracker::new(self.id)));
        tracker.shot_fired(self, &rule, id, marked, frame, next);
        self.installed.helpers.firing_tracker = Some(tracker);
        if reloaded {
            self.release_weapon_lock(WeaponLockType::LockedTemporarily);
        }
        self.friend_set_undetected_defector(false);
        Ok(())
    }

    fn prepare_slot(
        &mut self,
        slot: WeaponSlotType,
        frame: u32,
        bonus: &WeaponBonus,
        victim: ObjectID,
    ) -> Result<bool, ObjectError> {
        let count = self
            .installed
            .helpers
            .firing_tracker
            .as_ref()
            .map_or(0, |tracker| tracker.shots_at(victim));
        let weapon = self
            .get_weapon_in_slot_mut(slot)
            .ok_or(ObjectError::NoWeapon)?;
        Ok(weapon.prepare_fire_at(frame, bonus, count))
    }

    pub fn pre_fire_current_weapon(&mut self, victim: Option<ObjectID>) {
        let Some((weapon, slot)) = self.get_current_weapon() else {
            return;
        };
        let frame = self.observation_frame();
        if weapon.peek_status_at(frame.saturating_add(1)) != WeaponStatus::ReadyToFire {
            return;
        }
        let bonus = self.weapon_bonus_for(weapon);
        if self
            .prepare_slot(slot, frame, &bonus, victim.unwrap_or(INVALID_ID))
            .is_ok()
        {
            self.friend_set_undetected_defector(false);
            self.adjust_model_condition_for_weapon_status();
        }
    }

    pub fn set_firing_condition_for_current_weapon(&mut self) {
        self.apply_weapon_model_condition(true);
    }

    pub fn cancel_pre_attack_for_current_weapon(&mut self) {
        if let Some(weapon) = self.weapon_set.get_current_weapon_mut() {
            weapon.cancel_pre_attack();
            self.adjust_model_condition_for_weapon_status();
        }
    }

    pub fn get_last_shot_fired_frame(&self) -> u32 {
        self.installed
            .helpers
            .firing_tracker
            .as_deref()
            .map_or(0, FiringTracker::last_shot_frame)
    }
}

#[cfg(test)]
mod tests;
