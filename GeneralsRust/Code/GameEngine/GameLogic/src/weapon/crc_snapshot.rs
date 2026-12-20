//! Minimal no-op stub for `Weapon::crc_snapshot_fields`.

use super::helpers::ObjectId;
use super::weapon_instance::Weapon;

/// C++ `Weapon::crc` payload stub.
#[derive(Debug, Clone, Default)]
pub(crate) struct WeaponCrcSnapshot {
    pub template_name: String,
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
    pub scatter_targets_unused: Vec<i32>,
    pub pitch_limited: bool,
    pub leech_weapon_range_active: bool,
}

impl Weapon {
    pub(crate) fn crc_snapshot_fields(&self) -> WeaponCrcSnapshot {
        WeaponCrcSnapshot::default()
    }
}
