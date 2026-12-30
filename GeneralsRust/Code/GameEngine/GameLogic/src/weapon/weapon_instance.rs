//! A concrete WeaponSet slot. Template data is shared, while the clip,
//! firing clock and barrel sequence belong to this particular weapon.
use std::sync::Arc;

use super::helpers::{INVALID_OBJECT_ID, NO_MAX_SHOTS_LIMIT, ObjectId};
use super::masks_enums::{
    WeaponBonus, WeaponBonusConditionFlags, WeaponBonusField, WeaponSlotType, WeaponStatus,
};
use super::template::WeaponTemplate;
use crate::GameLogicResult;
use crate::common::Coord3D;
use crate::damage::DamageType;
use crate::helpers::TheGameLogic;
use crate::object::Object;
use generals_sim::weapon::{WeaponInstanceState, WeaponPreFireFacts};

#[derive(Debug)]
pub struct Weapon {
    pub(crate) template: Arc<WeaponTemplate>,
    weapon_slot: WeaponSlotType,
    status: WeaponStatus,
    pub(super) ammo_in_clip: u32,
    pub(super) next_shot_frame: u32,
    pub(super) last_reload_started_frame: u32,
    pub(super) last_fire_frame: u32,
    /// Retain the completed wind-up until the shot commits or is cancelled.
    /// A status observation on the deadline must not start another wind-up.
    pub(super) pre_attack_finished: u32,
    pre_attack_armed: bool,
    pub(super) max_shot_count: i32,
    pub(super) instance: WeaponInstanceState,
    pub(super) leech_range_active: bool,
    pub(super) projectile_stream_id: ObjectId,
}

impl Weapon {
    /// Weapon.cpp:1724. Installation supplies the first clip explicitly.
    pub fn new(template: Arc<WeaponTemplate>, weapon_slot: WeaponSlotType) -> Self {
        Self {
            instance: WeaponInstanceState::new(template.shots_per_barrel.max(1) as u32, 1, None),
            template,
            weapon_slot,
            status: WeaponStatus::OutOfAmmo,
            ammo_in_clip: 0,
            next_shot_frame: 0,
            last_reload_started_frame: 0,
            last_fire_frame: 0,
            pre_attack_finished: 0,
            pre_attack_armed: false,
            max_shot_count: NO_MAX_SHOTS_LIMIT,
            leech_range_active: false,
            projectile_stream_id: INVALID_OBJECT_ID,
        }
    }

    pub fn get_status(&self) -> WeaponStatus {
        self.peek_status_at(TheGameLogic::get_frame())
    }

    pub fn peek_status_at(&self, frame: u32) -> WeaponStatus {
        if self.pre_attack_armed && frame < self.pre_attack_finished {
            WeaponStatus::PreAttack
        } else if frame < self.next_shot_frame {
            self.status
        } else if self.ammo_in_clip > 0 {
            WeaponStatus::ReadyToFire
        } else {
            WeaponStatus::OutOfAmmo
        }
    }

    pub fn observe_status_at(&mut self, frame: u32) -> WeaponStatus {
        let status = self.peek_status_at(frame);
        if frame >= self.next_shot_frame && status != WeaponStatus::PreAttack {
            self.status = status;
        }
        status
    }

    pub fn observe_status(&mut self) -> WeaponStatus {
        self.observe_status_at(TheGameLogic::get_frame())
    }

    pub fn get_percent_ready_to_fire(&self) -> f32 {
        self.get_percent_ready_to_fire_at(TheGameLogic::get_frame())
    }

    pub fn get_percent_ready_to_fire_at(&self, frame: u32) -> f32 {
        match self.peek_status_at(frame) {
            WeaponStatus::ReadyToFire => 1.0,
            WeaponStatus::OutOfAmmo | WeaponStatus::PreAttack => 0.0,
            WeaponStatus::BetweenFiringShots | WeaponStatus::ReloadingClip => {
                let duration = self
                    .next_shot_frame
                    .saturating_sub(self.last_reload_started_frame);
                if duration == 0 {
                    return 1.0;
                }
                frame.saturating_sub(self.last_reload_started_frame) as f32 / duration as f32
            }
        }
    }

    pub fn get_remaining_ammo_at(&self, frame: u32) -> u32 {
        if self.peek_status_at(frame) == WeaponStatus::ReloadingClip {
            0
        } else {
            self.ammo_in_clip
        }
    }

    pub fn get_remaining_ammo(&self) -> u32 {
        self.get_remaining_ammo_at(TheGameLogic::get_frame())
    }

    pub fn load_ammo_now(&mut self, _source: ObjectId) -> GameLogicResult<()> {
        self.load_ammo_at(TheGameLogic::get_frame());
        Ok(())
    }

    pub(crate) fn load_ammo_at(&mut self, frame: u32) {
        self.refill(frame, 0, false);
    }

    pub(crate) fn reload_ammo_at(&mut self, frame: u32, bonus: &WeaponBonus, shared: bool) {
        self.refill(frame, self.template.get_clip_reload_time(bonus), shared);
    }

    pub(crate) fn refill(&mut self, frame: u32, delay: i32, shared: bool) {
        let size = self.template.clip_size;
        if !shared && size > 0 && self.ammo_in_clip == size as u32 {
            return;
        }
        self.ammo_in_clip = if size > 0 {
            size as u32
        } else {
            i32::MAX as u32
        };
        self.schedule(frame, WeaponStatus::ReloadingClip, delay);
        self.instance.rebuild_scatter_targets(&self.template);
    }

    fn schedule(&mut self, frame: u32, status: WeaponStatus, delay: i32) {
        self.status = status;
        self.last_reload_started_frame = frame;
        self.next_shot_frame = frame.wrapping_add_signed(delay);
    }

    /// A bonus change restarts an active delay. Only a between-shot wait
    /// may consume a random draw (Weapon.cpp:1935).
    pub(crate) fn adjust_reload_at(
        &mut self,
        frame: u32,
        bonus: &WeaponBonus,
        random: impl FnOnce(i32, i32) -> i32,
    ) -> bool {
        let status = self.observe_status_at(frame);
        let delay = match status {
            WeaponStatus::ReloadingClip => self.template.get_clip_reload_time(bonus),
            WeaponStatus::BetweenFiringShots => self.template.delay_between_shots(bonus, random),
            _ => return false,
        };
        self.schedule(frame, status, delay);
        true
    }

    /// Shared delays do not refill the sibling or copy the shooter's progress origin.
    pub(crate) fn share_reload_from(&mut self, source: &Weapon) {
        if matches!(
            source.status,
            WeaponStatus::BetweenFiringShots | WeaponStatus::ReloadingClip
        ) {
            self.next_shot_frame = source.next_shot_frame;
            self.status = source.status;
        }
    }

    pub(crate) fn prepare_fire_at(
        &mut self,
        frame: u32,
        bonus: &WeaponBonus,
        consecutive_shots: i32,
    ) -> bool {
        // Object.cpp:1506. Entry may arm the wind-up one frame early.
        // The cooldown itself still prevents firing until the next tick.
        let ready_now = self.observe_status_at(frame) == WeaponStatus::ReadyToFire;
        if !ready_now && self.peek_status_at(frame.saturating_add(1)) != WeaponStatus::ReadyToFire {
            return false;
        }
        if !self.pre_attack_armed {
            let delay = WeaponPreFireFacts {
                prefire_type: self.template.prefire_type,
                pre_attack_delay: self.template.pre_attack_delay,
                pre_attack_multiplier: bonus.get_field(WeaponBonusField::PreAttack),
                clip_size: self.template.clip_size,
                ammo_in_clip: self.ammo_in_clip as i32,
                consecutive_shots_at_target: consecutive_shots,
                leech_range_weapon: self.template.is_leech_range_weapon(),
            }
            .evaluate_delay();
            if delay > 0 {
                self.pre_attack_armed = true;
                self.pre_attack_finished = frame.wrapping_add_signed(delay);
                self.leech_range_active |= self.template.is_leech_range_weapon();
                return false;
            }
        }
        ready_now
    }

    pub(crate) fn cancel_pre_attack(&mut self) {
        self.pre_attack_armed = false;
        self.pre_attack_finished = 0;
    }

    /// Commit only after delivery has been accepted. An empty clip bypasses
    /// the shot-delay draw, even for a weapon with randomized delays.
    pub(crate) fn commit_accepted_shot(
        &mut self,
        frame: u32,
        bonus: &WeaponBonus,
        random: impl FnOnce(i32, i32) -> i32,
    ) -> bool {
        // Weapon::crc retains the last wind-up deadline after delivery.
        self.pre_attack_armed = false;
        self.leech_range_active |= self.template.is_leech_range_weapon();
        self.last_fire_frame = frame;
        self.ammo_in_clip = self.ammo_in_clip.saturating_sub(1);
        self.max_shot_count = self.max_shot_count.saturating_sub(1);
        self.instance.fired_barrel();
        self.instance.advance_after_shot();
        if self.ammo_in_clip > 0 {
            let delay = self.template.delay_between_shots(bonus, random);
            self.schedule(frame, WeaponStatus::BetweenFiringShots, delay);
            false
        } else if self.template.get_auto_reloads_clip() {
            self.reload_ammo_at(frame, bonus, false);
            true
        } else {
            self.status = WeaponStatus::OutOfAmmo;
            self.next_shot_frame = i32::MAX as u32;
            false
        }
    }

    pub fn estimate_weapon_damage(
        &self,
        source: ObjectId,
        target: Option<ObjectId>,
        position: Option<&Coord3D>,
    ) -> f32 {
        if !self.can_estimate_damage(self.get_status()) {
            return 0.0;
        }
        self.template.estimate_weapon_template_damage(
            source,
            target,
            position,
            &self.source_bonus(source),
        )
    }

    pub(crate) fn estimate_weapon_damage_for_objects(
        &self,
        source: &Object,
        target: &Object,
    ) -> f32 {
        self.estimate_weapon_damage_for_objects_with_bonus(
            source,
            target,
            &source.weapon_bonus_for(self),
            self.peek_status_at(
                source
                    .owning_world_services()
                    .map_or(0, |world| world.logic_frame()),
            ),
        )
    }

    pub(crate) fn estimate_weapon_damage_for_objects_with_bonus(
        &self,
        source: &Object,
        target: &Object,
        bonus: &WeaponBonus,
        status: WeaponStatus,
    ) -> f32 {
        if !self.can_estimate_damage(status) {
            return 0.0;
        }
        self.template
            .estimate_weapon_template_damage_for_object(source.get_id(), target, bonus)
    }

    fn can_estimate_damage(&self, status: WeaponStatus) -> bool {
        status != WeaponStatus::OutOfAmmo || self.template.get_auto_reloads_clip()
    }

    fn source_bonus(&self, source: ObjectId) -> WeaponBonus {
        self.compute_bonus(source, WeaponBonusConditionFlags::new())
    }

    pub(crate) fn get_attack_range_for_object(&self, source: &Object) -> f32 {
        self.template
            .get_attack_range(&source.weapon_bonus_for(self))
    }

    pub fn get_attack_range(&self, source: ObjectId) -> f32 {
        self.template.get_attack_range(&self.source_bonus(source))
    }

    pub fn get_minimum_attack_range(&self) -> f32 {
        self.template.get_minimum_attack_range()
    }

    pub fn get_clip_reload_time(&self, source: ObjectId) -> i32 {
        self.template
            .get_clip_reload_time(&self.source_bonus(source))
    }

    pub fn get_primary_damage_radius(&self, source: ObjectId) -> f32 {
        self.template
            .get_primary_damage_radius(&self.source_bonus(source))
    }

    pub fn is_damage_weapon(&self) -> bool {
        self.template.is_damage_weapon()
    }

    pub fn is_contact_weapon(&self) -> bool {
        self.template.is_contact_weapon()
    }

    pub fn get_damage_type(&self) -> DamageType {
        self.template.get_damage_type()
    }

    pub fn is_leech_range_active(&self) -> bool {
        self.leech_range_active
    }

    pub fn set_leech_range_active(&mut self, active: bool) {
        self.leech_range_active = active;
    }

    pub fn set_status(&mut self, status: WeaponStatus) {
        self.status = status;
    }

    pub fn get_template(&self) -> &Arc<WeaponTemplate> {
        &self.template
    }

    pub fn get_weapon_slot(&self) -> WeaponSlotType {
        self.weapon_slot
    }

    pub fn get_name(&self) -> &str {
        &self.template.name
    }

    pub fn get_possible_next_shot_frame(&self) -> u32 {
        self.next_shot_frame
    }

    pub(crate) fn pre_attack_finished_frame(&self) -> u32 {
        self.pre_attack_finished
    }

    pub fn get_last_reload_started_frame(&self) -> u32 {
        self.last_reload_started_frame
    }

    pub fn get_last_fire_frame(&self) -> u32 {
        self.last_fire_frame
    }

    pub fn get_continue_attack_range(&self) -> crate::common::Real {
        self.template.continue_attack_range
    }

    pub fn get_scatter_radius(&self) -> f32 {
        self.template.scatter_radius
    }

    pub fn get_scatter_target_scalar(&self) -> f32 {
        self.template.get_scatter_target_scalar()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::weapon::{Coord2D, WeaponPrefireType, WeaponReloadType};

    fn burst() -> WeaponTemplate {
        let mut template = WeaponTemplate::new("Burst".into());
        template.clip_size = 2;
        template.clip_reload_time = 12;
        template.reload_type = WeaponReloadType::AutoReload;
        template.prefire_type = WeaponPrefireType::PrefirePerClip;
        template.pre_attack_delay = 3;
        template.min_delay_between_shots = 4;
        template.max_delay_between_shots = 8;
        template.shots_per_barrel = 2;
        template.leech_range_weapon = true;
        template.scatter_targets = vec![Coord2D::new(1.0, 0.0), Coord2D::new(0.0, 1.0)];
        template
    }

    fn no_draw(_: i32, _: i32) -> i32 {
        panic!("unexpected shot-delay draw")
    }

    #[test]
    fn completed_prefire_survives_observation_until_delivery_and_rearms_on_reload() {
        let mut gun = Weapon::new(Arc::new(burst()), WeaponSlotType::Secondary);
        let bonus = WeaponBonus::new();
        assert_eq!(gun.peek_status_at(10), WeaponStatus::OutOfAmmo);
        gun.load_ammo_at(10);
        assert!(!gun.prepare_fire_at(10, &bonus, 0));
        assert_eq!(gun.peek_status_at(12), WeaponStatus::PreAttack);
        assert!(gun.is_leech_range_active());
        assert_eq!(gun.observe_status_at(13), WeaponStatus::ReadyToFire);
        assert!(gun.prepare_fire_at(13, &bonus, 0));
        assert!(gun.prepare_fire_at(13, &bonus, 0));
        assert!(!gun.commit_accepted_shot(13, &bonus, |lo, hi| {
            assert_eq!((lo, hi), (4, 8));
            6
        }));
        assert_eq!(gun.get_percent_ready_to_fire_at(16), 0.5);
        assert_eq!(gun.get_remaining_ammo_at(16), 1);
        assert!(!gun.prepare_fire_at(18, &bonus, 1));
        assert!(gun.prepare_fire_at(19, &bonus, 1));
        assert!(gun.commit_accepted_shot(19, &bonus, no_draw));
        assert_eq!(gun.get_remaining_ammo_at(30), 0);
        assert_eq!(gun.get_remaining_ammo_at(31), 2);

        let snap = gun.crc_snapshot_fields();
        assert_eq!(snap.template_name, "Burst");
        assert_eq!(snap.wslot, WeaponSlotType::Secondary as i32);
        assert_eq!(snap.ammo_in_clip, 2);
        assert_eq!(snap.when_pre_attack_finished, 13);
        assert_eq!(snap.last_fire_frame, 19);
        assert_eq!(snap.when_we_can_fire_again, 31);
        assert_eq!((snap.cur_barrel, snap.num_shots_for_cur_barrel), (1, 2));
        assert_eq!(snap.scatter_targets_unused, &[0, 1]);
        assert!(!gun.prepare_fire_at(31, &bonus, 2));
    }

    #[test]
    fn cancelling_prefire_restarts_delay_only_for_a_new_attack() {
        let mut template = burst();
        template.prefire_type = WeaponPrefireType::PrefirePerAttack;
        let mut gun = Weapon::new(Arc::new(template), WeaponSlotType::Primary);
        let mut bonus = WeaponBonus::new();
        bonus.set_field(WeaponBonusField::PreAttack, 1.5);
        gun.load_ammo_at(0);
        assert!(!gun.prepare_fire_at(0, &bonus, 0));
        gun.cancel_pre_attack();
        assert!(!gun.prepare_fire_at(2, &bonus, 0));
        assert!(!gun.prepare_fire_at(5, &bonus, 0));
        assert!(gun.prepare_fire_at(6, &bonus, 0));
        gun.cancel_pre_attack();
        assert!(gun.prepare_fire_at(6, &bonus, 1));
    }

    #[test]
    fn bonus_changes_restart_only_active_delays_and_shared_slots_keep_their_clip() {
        let mut gun = Weapon::new(Arc::new(burst()), WeaponSlotType::Primary);
        let mut peer = Weapon::new(Arc::new(burst()), WeaponSlotType::Secondary);
        let mut bonus = WeaponBonus::new();
        gun.load_ammo_at(0);
        peer.load_ammo_at(2);
        assert!(!gun.adjust_reload_at(3, &bonus, no_draw));
        gun.commit_accepted_shot(3, &bonus, |_, _| 6);
        bonus.set_field(WeaponBonusField::RateOfFire, 2.0);
        assert!(gun.adjust_reload_at(5, &bonus, |_, _| 8));
        peer.share_reload_from(&gun);
        assert_eq!(peer.peek_status_at(8), WeaponStatus::BetweenFiringShots);
        assert_eq!(peer.get_last_reload_started_frame(), 2);
        assert_eq!(peer.get_remaining_ammo_at(8), 2);
        assert_eq!(peer.peek_status_at(9), WeaponStatus::ReadyToFire);
        gun.commit_accepted_shot(9, &bonus, no_draw);
        bonus.clear();
        assert!(gun.adjust_reload_at(10, &bonus, no_draw));
        peer.share_reload_from(&gun);
        assert_eq!(peer.peek_status_at(21), WeaponStatus::ReloadingClip);
        assert_eq!(peer.get_remaining_ammo_at(21), 0);
        assert_eq!(peer.get_remaining_ammo_at(22), 2);
        assert_eq!(peer.get_last_reload_started_frame(), 2);
        peer.refill(21, 0, true);
        assert_eq!(peer.peek_status_at(21), WeaponStatus::ReadyToFire);
    }

    #[test]
    fn manual_reload_stays_empty_and_unlimited_clips_never_reach_the_last_round() {
        let mut template = burst();
        template.clip_size = 1;
        template.reload_type = WeaponReloadType::ReturnToBaseToReload;
        let bonus = WeaponBonus::new();
        let mut manual = Weapon::new(Arc::new(template.clone()), WeaponSlotType::Primary);
        manual.load_ammo_at(0);
        assert!(!manual.commit_accepted_shot(1, &bonus, no_draw));
        assert_eq!(manual.peek_status_at(500), WeaponStatus::OutOfAmmo);
        assert!(!manual.prepare_fire_at(500, &bonus, 0));
        manual.reload_ammo_at(500, &bonus, false);
        manual.reload_ammo_at(501, &bonus, false);
        assert_eq!(manual.get_remaining_ammo_at(511), 0);
        assert_eq!(manual.get_remaining_ammo_at(512), 1);

        template.clip_size = 0;
        template.max_delay_between_shots = template.min_delay_between_shots;
        let mut unlimited = Weapon::new(Arc::new(template), WeaponSlotType::Primary);
        unlimited.load_ammo_at(0);
        assert_eq!(unlimited.get_remaining_ammo_at(0), i32::MAX as u32);
        assert!(!unlimited.commit_accepted_shot(1, &bonus, no_draw));
        assert_eq!(unlimited.peek_status_at(5), WeaponStatus::ReadyToFire);
    }
}
