//! A concrete WeaponSet slot. Template data is shared, while the clip,
//! firing clock and barrel sequence belong to this particular weapon.
use std::sync::Arc;

use super::helpers::ObjectId;
use super::masks_enums::{
    WeaponBonus, WeaponBonusConditionFlags, WeaponSlotType, WeaponStatus,
};
use super::template::WeaponTemplate;
use generals_sim::weapon::WeaponInstanceState;

#[derive(Debug)]
pub(crate) struct Weapon {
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

    pub(crate) fn peek_status_at(&self, frame: u32) -> WeaponStatus {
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

    pub(crate) fn observe_status_at(&mut self, frame: u32) -> WeaponStatus {
        let status = self.peek_status_at(frame);
        if frame >= self.next_shot_frame && status != WeaponStatus::PreAttack {
            self.status = status;
        }
        status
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

    fn source_bonus(&self, source: ObjectId) -> WeaponBonus {
        self.compute_bonus(source, WeaponBonusConditionFlags::new())
    }

    pub(crate) fn get_primary_damage_radius(&self, source: ObjectId) -> f32 {
        self.template
            .get_primary_damage_radius(&self.source_bonus(source))
    }

    pub(crate) fn set_status(&mut self, status: WeaponStatus) {
        self.status = status;
    }

    pub(crate) fn get_template(&self) -> &Arc<WeaponTemplate> {
        &self.template
    }

    pub(crate) fn get_name(&self) -> &str {
        &self.template.name
    }

    pub(crate) fn get_continue_attack_range(&self) -> crate::common::Real {
        self.template.continue_attack_range
    }

    pub(crate) fn get_scatter_radius(&self) -> f32 {
        self.template.scatter_radius
    }

    pub(crate) fn get_scatter_target_scalar(&self) -> f32 {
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
