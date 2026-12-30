//! C++ Weapon.cpp:3137. Capture the live slot without advancing its clock.
use super::helpers::ObjectId;
use super::weapon_instance::Weapon;

/// The CRC walk borrows both variable-length fields directly from the slot.
pub(crate) struct WeaponCrcSnapshot<'a> {
    pub template_name: &'a str,
    pub wslot: i32,
    pub ammo_in_clip: u32,
    pub when_we_can_fire_again: u32,
    pub when_pre_attack_finished: u32,
    pub when_last_reload_started: u32,
    pub last_fire_frame: u32,
    pub projectile_stream_id: ObjectId,
    pub max_shot_count: i32,
    pub cur_barrel: i32,
    pub num_shots_for_cur_barrel: i32,
    pub scatter_targets_unused: &'a [i32],
    pub pitch_limited: bool,
    pub leech_weapon_range_active: bool,
}

impl Weapon {
    pub(crate) fn crc_snapshot_fields(&self) -> WeaponCrcSnapshot<'_> {
        WeaponCrcSnapshot {
            template_name: self.get_name(),
            wslot: self.get_weapon_slot() as i32,
            ammo_in_clip: self.ammo_in_clip,
            when_we_can_fire_again: self.next_shot_frame,
            when_pre_attack_finished: self.pre_attack_finished,
            when_last_reload_started: self.last_reload_started_frame,
            last_fire_frame: self.last_fire_frame,
            projectile_stream_id: self.projectile_stream_id,
            max_shot_count: self.max_shot_count,
            cur_barrel: i32::from(self.instance.current_barrel),
            num_shots_for_cur_barrel: self.instance.shots_left_on_barrel as i32,
            scatter_targets_unused: self
                .instance
                .scatter_targets()
                .map_or(&[], |targets| targets.remaining()),
            pitch_limited: self.pitch_limited(),
            leech_weapon_range_active: self.is_leech_range_active(),
        }
    }
}
