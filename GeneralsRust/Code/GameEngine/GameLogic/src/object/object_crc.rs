//! Lockstep CRC serialization for [`Object`] matching C++ `Object::crc`.

use super::*;
use game_engine::common::crc::WordCrc;

impl Object {
    /// C++ `Object::crc` (`Object.cpp`): privateStatus, transform matrix, id,
    /// upgrades Int64, experienceTracker, health, weaponBonus, damageScalar, weapons.
    pub fn write_crc(&self, crc: &mut WordCrc) {
        crc.write_u8(self.private_status);

        write_matrix3d_crc(crc, &self.get_transform_matrix());

        // C++ xferUser(&m_id, sizeof(m_id)); ObjectID is UnsignedInt.
        crc.write_u32(self.id);

        // C++ xferUser(&m_objectUpgradesCompleted, sizeof(Int64)).
        let upgrades = (self.object_upgrades_completed.bits() & 0xFFFF_FFFF_FFFF_FFFF) as i64;
        crc.write_i64(upgrades);

        // C++ ExperienceTracker::crc: xferInt(xp) + xferUser(level, sizeof(VeterancyLevel)).
        if let Some(tracker) = &self.experience_tracker {
            crc.write_i32(tracker.get_current_experience());
            crc.write_i32(tracker.get_veterancy_level() as i32);
        }

        // C++ always writes health, weaponBonus, damageScalar (body is required).
        let health = if let Some(body) = &self.body {
            body.lock().map(|g| g.get_health()).unwrap_or(0.0)
        } else {
            0.0
        };
        crc.write_f32(health);

        crc.write_u32(self.weapon_bonus_condition.bits());

        let damage_scalar = if let Some(body) = &self.body {
            body.lock().map(|g| g.get_damage_scalar()).unwrap_or(1.0)
        } else {
            1.0
        };
        crc.write_f32(damage_scalar);

        for slot in 0..WEAPONSLOT_COUNT {
            let slot_ty = match slot {
                0 => crate::weapon::WeaponSlotType::Primary,
                1 => crate::weapon::WeaponSlotType::Secondary,
                _ => crate::weapon::WeaponSlotType::Tertiary,
            };
            if let Some(weapon) = self.get_weapon_in_weapon_slot(slot_ty) {
                write_weapon_crc(crc, weapon);
            }
        }
    }
}

/// C++ `Object::crc` -> `Weapon::crc`.
fn write_weapon_crc(crc: &mut WordCrc, weapon: &crate::weapon::Weapon) {
    let snap = weapon.crc_snapshot_fields();
    crc.write_ascii(&snap.template_name);
    crc.write_bytes(&snap.wslot.to_ne_bytes());

    crc.write_u32(snap.ammo_in_clip);
    crc.write_u32(snap.when_we_can_fire_again);
    crc.write_u32(snap.when_pre_attack_finished);
    crc.write_u32(snap.when_last_reload_started);
    crc.write_u32(snap.last_fire_frame);

    crc.write_u32(snap.projectile_stream_id);
    crc.write_u32(crate::common::INVALID_ID);

    crc.write_i32(snap.max_shot_count);
    crc.write_i32(snap.cur_barrel);
    crc.write_i32(snap.num_shots_for_cur_barrel);

    crc.write_u16(snap.scatter_targets_unused.len() as u16);
    for &target in &snap.scatter_targets_unused {
        crc.write_i32(target);
    }

    crc.write_bool(snap.pitch_limited);
    crc.write_bool(snap.leech_weapon_range_active);
}

/// C++ `xferUser((Matrix3D *)getTransformMatrix(), sizeof(Matrix3D))`.
/// WWMath `Matrix3D` is 3x4 Reals (48 bytes), row-major.
fn write_matrix3d_crc(crc: &mut WordCrc, matrix: &Matrix3D) {
    const CPP_MATRIX3D_FLOATS: usize = 12;
    let cols = matrix.to_cols_array();
    let mut bytes = [0u8; CPP_MATRIX3D_FLOATS * std::mem::size_of::<f32>()];
    for row in 0..3 {
        for col in 0..4 {
            let value = cols[col * 4 + row];
            let offset = (row * 4 + col) * 4;
            bytes[offset..offset + 4].copy_from_slice(&value.to_ne_bytes());
        }
    }
    crc.write_bytes(&bytes);
}
