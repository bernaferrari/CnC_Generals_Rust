//! Object-facing weapon and armor queries. Equipped slots and locks belong to [`WeaponSet`].

use super::*;

use crate::object::body::body_module::ArmorSetType as BodyArmor;
use crate::system::engine_stores::WorldServices;
use crate::weapon::{WeaponBonus, WeaponBonusField, map_common_bonus_flags};
use game_engine::common::common_services::{LogicRandom, ReceivingLogicRandom};
use generals_sim::weapon::{
    WeaponBonusCompositionFacts, WeaponBonusContainerFacts, compose_weapon_bonus_condition_flags,
};

/// Gather the source and carrier once, before mutably borrowing any weapon.
/// This object may already be write-locked by the caller.
struct WeaponContext {
    world: Option<Arc<WorldServices>>,
    flags: crate::weapon::WeaponBonusConditionFlags,
}

impl WeaponContext {
    fn new(source: &Object) -> Self {
        let world = source.owning_world_services();
        let container = source
            .get_contained_by()
            .filter(|id| *id != source.id)
            .and_then(|id| {
                let owner = world.as_ref()?.object_registry().get_object(id)?;
                let carrier = owner.try_read().ok()?;
                let contain = carrier.get_contain()?;
                let guard = contain.try_lock().ok()?;
                Some(WeaponBonusContainerFacts {
                    passes_to_passengers: guard.passes_weapon_bonus_to_passengers(),
                    condition_flags: map_common_bonus_flags(carrier.get_weapon_bonus_condition()),
                })
            });
        let flags = compose_weapon_bonus_condition_flags(WeaponBonusCompositionFacts {
            source_condition_flags: map_common_bonus_flags(source.get_weapon_bonus_condition()),
            extra_bonus_flags: crate::weapon::WeaponBonusConditionFlags::new(),
            container,
        });
        Self { world, flags }
    }

    fn bonus(&self, weapon: &Weapon) -> WeaponBonus {
        weapon.bonus_from_supplied_flags(
            self.flags,
            self.world.as_ref().map(|w| w.global_weapon_bonus_set()),
        )
    }

    fn random(&self, lo: i32, hi: i32) -> i32 {
        // Detached objects have no simulation RNG and must not borrow another world's stream.
        self.world.as_ref().map_or(lo, |world| {
            ReceivingLogicRandom::new(world.common()).next_int(lo, hi)
        })
    }
}

impl Object {
    fn weapon_frame(&self) -> u32 {
        self.owning_world_services()
            .map_or(0, |world| world.logic_frame())
    }

    pub fn get_weapon_bonus_condition(&self) -> WeaponBonusConditionFlags {
        self.weapon_bonus_condition
    }

    pub fn set_weapon_bonus_condition(&mut self, condition: WeaponBonusConditionType) {
        self.update_weapon_bonus_condition(condition, true);
    }

    pub fn clear_weapon_bonus_condition(&mut self, condition: WeaponBonusConditionType) {
        self.update_weapon_bonus_condition(condition, false);
    }

    fn update_weapon_bonus_condition(
        &mut self,
        condition: WeaponBonusConditionType,
        enabled: bool,
    ) {
        let mask = WeaponBonusConditionFlags::for_condition(condition);
        if self.weapon_bonus_condition.contains(mask) == enabled {
            return;
        }
        self.weapon_bonus_condition.set(mask, enabled);
        if !self.has_any_weapon() {
            return;
        }

        let context = WeaponContext::new(self);
        let frame = context
            .world
            .as_ref()
            .map_or(0, |world| world.logic_frame());
        self.weapon_set.update_reload_clocks(|weapon, _| {
            weapon.adjust_reload_at(frame, &context.bonus(weapon), |lo, hi| {
                context.random(lo, hi)
            })
        });
    }

    pub(crate) fn weapon_bonus_for(&self, weapon: &Weapon) -> WeaponBonus {
        WeaponContext::new(self).bonus(weapon)
    }

    pub fn weapon_bonus_multiplier(&self) -> f32 {
        self.get_current_weapon().map_or(1.0, |(weapon, _)| {
            self.weapon_bonus_for(weapon)
                .get_field(WeaponBonusField::Damage)
        })
    }

    pub fn refresh_weapon_set(&mut self) -> crate::GameLogicResult<()> {
        self.install_template_weapons();
        Ok(())
    }

    pub fn get_weapon_in_weapon_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.get_weapon_in_slot(slot)
    }

    pub fn get_current_weapon(&self) -> Option<(&Weapon, WeaponSlotType)> {
        self.weapon_set.get_current_weapon()
    }

    pub fn has_any_weapon(&self) -> bool {
        self.weapon_set.has_any_weapon()
    }

    pub fn has_any_damage_weapon(&self) -> bool {
        self.weapon_set.has_any_damage_weapon()
    }

    pub fn is_out_of_ammo(&self) -> bool {
        // An unarmed object has no ammo state. The set itself treats an
        // empty list as all slots exhausted.
        if !self.has_any_weapon() {
            return false;
        }
        let frame = self.weapon_frame();
        self.weapon_set
            .equipped()
            .all(|weapon| weapon.peek_status_at(frame) == WeaponStatus::OutOfAmmo)
    }

    pub fn has_weapon_to_deal_damage_type(&self, damage_type: crate::weapon::DamageType) -> bool {
        self.weapon_set.has_weapon_to_deal_damage_type(damage_type)
    }

    pub fn is_reload_time_shared(&self) -> bool {
        self.weapon_set.is_reload_time_shared()
    }

    pub fn test_weapon_set_flag(&self, flag: WeaponSetType) -> bool {
        self.weapon_set.test_condition(flag)
    }

    pub fn set_weapon_set_flag(&mut self, flag: WeaponSetType) {
        self.update_weapon_set_flag(flag, true);
    }

    pub fn clear_weapon_set_flag(&mut self, flag: WeaponSetType) {
        self.update_weapon_set_flag(flag, false);
    }

    fn update_weapon_set_flag(&mut self, flag: WeaponSetType, enabled: bool) {
        let armed = self.has_any_weapon();
        self.weapon_set
            .set_condition(flag, enabled, self.weapon_frame());
        if armed && !self.has_any_weapon() {
            self.apply_weapon_model_condition(false);
        }
        let model = match flag {
            WeaponSetType::Veteran => ModelConditionFlags::WEAPONSET_VETERAN,
            WeaponSetType::Elite => ModelConditionFlags::WEAPONSET_ELITE,
            WeaponSetType::Hero => ModelConditionFlags::WEAPONSET_HERO,
            WeaponSetType::PlayerUpgrade => ModelConditionFlags::WEAPONSET_PLAYER_UPGRADE,
            WeaponSetType::CrateUpgradeOne => ModelConditionFlags::WEAPONSET_CRATEUPGRADE_ONE,
            WeaponSetType::CrateUpgradeTwo => ModelConditionFlags::WEAPONSET_CRATEUPGRADE_TWO,
            _ => return,
        };
        if enabled {
            self.set_model_condition_state(model);
        } else {
            self.clear_model_condition_state(model);
        }
    }

    pub fn test_armor_set_flag(&self, flag: ArmorSetFlag) -> bool {
        self.installed.body.as_ref().is_some_and(|body| {
            body.lock()
                .is_ok_and(|body| body.test_armor_set_flag(flag.into()))
        })
    }

    pub fn set_armor_set_flag(&mut self, flag: ArmorSetFlag) {
        self.update_armor_set_flag(flag, true);
    }

    pub fn clear_armor_set_flag(&mut self, flag: ArmorSetFlag) {
        self.update_armor_set_flag(flag, false);
    }

    fn update_armor_set_flag(&mut self, flag: ArmorSetFlag, enabled: bool) {
        let Some(body) = &self.installed.body else {
            return;
        };
        let Ok(mut body) = body.lock() else {
            log::warn!("Object {} has a poisoned armor lock", self.id);
            return;
        };
        let result = if enabled {
            body.set_armor_set_flag(flag.into())
        } else {
            body.clear_armor_set_flag(flag.into())
        };
        if let Err(error) = result {
            log::warn!("Object {} armor change failed: {error}", self.id);
        }
    }

    pub fn get_ammo_pip_info(&self) -> (i32, i32) {
        self.weapon_set
            .equipped()
            .find(|weapon| weapon.get_template().is_shows_ammo_pips)
            .map_or((0, 0), |weapon| {
                (
                    weapon.get_template().clip_size,
                    weapon.get_remaining_ammo_at(self.weapon_frame()) as i32,
                )
            })
    }

    pub fn reload_all_ammo(&mut self, now: bool) -> GameLogicResult<()> {
        if !self.has_any_weapon() {
            return Ok(());
        }
        let frame = self.weapon_frame();
        let context = (!now).then(|| WeaponContext::new(self));
        self.weapon_set.update_reload_clocks(|weapon, shared| {
            if let Some(context) = &context {
                weapon.reload_ammo_at(frame, &context.bonus(weapon), shared);
            } else {
                weapon.refill(frame, 0, shared);
            }
            true
        });
        Ok(())
    }

    pub fn release_weapon_lock(&mut self, lock_type: WeaponLockType) {
        self.weapon_set.release_weapon_lock(lock_type);
    }

    pub fn get_weapon_in_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.weapon_set.get_weapon_in_slot(slot)
    }

    pub fn get_weapon_in_slot_mut(&mut self, slot: WeaponSlotType) -> Option<&mut Weapon> {
        self.weapon_set.get_weapon_in_slot_mut(slot)
    }

    pub fn set_weapon_lock(
        &mut self,
        weapon_slot: WeaponSlotType,
        lock_type: WeaponLockType,
    ) -> bool {
        self.weapon_set.set_weapon_lock(weapon_slot, lock_type)
    }

    pub fn adjust_model_condition_for_weapon_status(&mut self) {
        // Unarmed special abilities also use FIRING flags. Their own modules
        // control the pose, so the weapon tick must leave it alone.
        if self.has_any_weapon() {
            self.apply_weapon_model_condition(false);
        }
    }

    pub(crate) fn apply_weapon_model_condition(&mut self, firing: bool) {
        let Some(drawable) = self.drawable.as_ref() else {
            return;
        };
        let (flags, duration) = self.weapon_model_condition(firing);
        if drawable.get_model_condition_flags() & WEAPON_POSES == flags {
            return;
        }
        if let Ok(mut draw) = drawable.write() {
            draw.clear_and_set_model_condition_state(WEAPON_POSES, flags);
            if duration > 0 {
                draw.set_animation_loop_duration(duration);
            }
        }
    }

    /// Object.cpp:4683. Only the selected slot contributes a pose, and a shot
    /// overrides the reload it started for the rest of that frame.
    fn weapon_model_condition(&self, firing: bool) -> (ModelConditionFlags, u32) {
        let idle = (ModelConditionFlags::empty(), 0);
        let Some((weapon, slot)) = self.get_current_weapon() else {
            return idle;
        };
        let frame = self.weapon_frame();
        let mut duration = 0;
        let state = if firing || (frame != 0 && weapon.get_last_fire_frame() == frame) {
            Pose::FIRING_A
        } else if !self.is_attacking() {
            return idle;
        } else {
            match weapon.peek_status_at(frame) {
                WeaponStatus::ReadyToFire
                    if self.test_status(ObjectStatusTypes::IsAimingWeapon)
                        || self.test_status(ObjectStatusTypes::IsFiringWeapon) =>
                {
                    Pose::BETWEEN_FIRING_SHOTS_A
                }
                WeaponStatus::BetweenFiringShots => Pose::BETWEEN_FIRING_SHOTS_A,
                WeaponStatus::ReloadingClip => Pose::RELOADING_A,
                WeaponStatus::PreAttack => {
                    duration = weapon.pre_attack_finished_frame().saturating_sub(frame);
                    Pose::PREATTACK_A
                }
                _ => return idle,
            }
        };
        (slot_pose(slot, state), duration)
    }

    pub fn get_most_percent_ready_to_fire_any_weapon(&self) -> u32 {
        self.weapon_set.most_ready_at(self.weapon_frame())
    }

    pub fn clear_leech_range_mode_for_all_weapons(&mut self) {
        self.weapon_set.clear_leech_range_mode_for_all_weapons();
    }
}

use ModelConditionFlags as Pose;

// WeaponSet.cpp:324. Each slot has four consecutive pose bits, plus
// one separate USING_WEAPON bit. Keep other model conditions untouched.
const fn slot_pose(slot: WeaponSlotType, state: Pose) -> Pose {
    let slot = slot as usize;
    Pose::from_bits_retain((state.bits() << (4 * slot)) | (Pose::USING_WEAPON_A.bits() << slot))
}

const WEAPON_POSES: Pose = {
    let states = Pose::PREATTACK_A
        .union(Pose::FIRING_A)
        .union(Pose::BETWEEN_FIRING_SHOTS_A)
        .union(Pose::RELOADING_A);
    slot_pose(WeaponSlotType::Primary, states)
        .union(slot_pose(WeaponSlotType::Secondary, states))
        .union(slot_pose(WeaponSlotType::Tertiary, states))
};

impl From<ArmorSetFlag> for BodyArmor {
    fn from(flag: ArmorSetFlag) -> Self {
        match flag {
            ArmorSetFlag::CrateUpgradeOne => Self::CrateUpgradeOne,
            ArmorSetFlag::CrateUpgradeTwo => Self::CrateUpgradeTwo,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weapon::{WeaponBonusSet, WeaponTemplate, WeaponTemplateSet};

    #[test]
    fn bonus_changes_retime_active_shots() {
        let mut object = Object::new_test(501, 100.0);
        let mut gun = WeaponTemplate::new("BonusGun".into());
        gun.min_delay_between_shots = 10;
        gun.max_delay_between_shots = 10;
        let mut bonus = WeaponBonus::new();
        bonus.set_field(WeaponBonusField::Damage, 1.5);
        bonus.set_field(WeaponBonusField::RateOfFire, 2.0);
        let mut bonuses = WeaponBonusSet::new();
        bonuses.set_bonus(WeaponBonusConditionType::Veteran, bonus);
        gun.extra_bonus = Some(bonuses);
        let mut set = WeaponTemplateSet::new();
        set.weapon_templates[0] = Some(Arc::new(gun));
        object.weapon_set.add_weapon_template_set(set);
        object.refresh_weapon_set().unwrap();
        let gun = object.weapon_set.get_current_weapon_mut().unwrap();
        gun.commit_accepted_shot(0, &WeaponBonus::new(), |lo, _| lo);
        assert_eq!(gun.get_possible_next_shot_frame(), 10);
        object.set_weapon_bonus_condition(WeaponBonusConditionType::Veteran);
        assert_eq!(object.weapon_bonus_multiplier(), 1.5);
        assert_eq!(
            object
                .get_current_weapon()
                .unwrap()
                .0
                .get_possible_next_shot_frame(),
            5
        );
        object.clear_weapon_bonus_condition(WeaponBonusConditionType::Veteran);
        assert_eq!(object.weapon_bonus_multiplier(), 1.0);
        assert_eq!(
            object
                .get_current_weapon()
                .unwrap()
                .0
                .get_possible_next_shot_frame(),
            10
        );
    }

    #[test]
    fn salvage_armor_flags_are_independent_of_weapon_upgrades() {
        let mut object = Object::new_test(504, 100.0);
        object.set_armor_set_flag(ArmorSetFlag::CrateUpgradeOne);
        assert!(object.test_armor_set_flag(ArmorSetFlag::CrateUpgradeOne));
        assert!(!object.test_weapon_set_flag(WeaponSetType::CrateUpgradeOne));
        object.clear_armor_set_flag(ArmorSetFlag::CrateUpgradeOne);
        assert!(!object.test_armor_set_flag(ArmorSetFlag::CrateUpgradeOne));
    }

    #[test]
    fn disarming_releases_the_weapon_pose_and_leaves_scripted_poses_alone() {
        use crate::object::drawable::{Drawable, DrawableType};
        let mut object = Object::new_test(505, 100.0);
        let drawable = Arc::new(RwLock::new(Drawable::new(
            1,
            object.id,
            "Test".into(),
            DrawableType::Animated,
        )));
        object.drawable = Some(Arc::clone(&drawable));
        let mut base = WeaponTemplateSet::new();
        base.weapon_templates[1] = Some(Arc::new(WeaponTemplate::new("Sidearm".into())));
        object.weapon_set.add_weapon_template_set(base);
        let mut disarmed = WeaponTemplateSet::new();
        disarmed.conditions.set(WeaponSetType::PlayerUpgrade);
        object.weapon_set.add_weapon_template_set(disarmed);
        object.refresh_weapon_set().unwrap();
        assert!(
            object.set_weapon_lock(WeaponSlotType::Secondary, WeaponLockType::LockedTemporarily)
        );
        object.set_firing_condition_for_current_weapon();
        assert_eq!(
            drawable.get_model_condition_flags() & WEAPON_POSES,
            Pose::FIRING_B | Pose::USING_WEAPON_B
        );
        object.set_weapon_set_flag(WeaponSetType::PlayerUpgrade);
        assert!((drawable.get_model_condition_flags() & WEAPON_POSES).is_empty());
        object.set_model_condition_state(Pose::FIRING_A);
        object.adjust_model_condition_for_weapon_status();
        assert!(
            drawable
                .get_model_condition_flags()
                .contains(Pose::FIRING_A | Pose::WEAPONSET_PLAYER_UPGRADE)
        );
    }
}
