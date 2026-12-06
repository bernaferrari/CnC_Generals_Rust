//! Host combat `impl GameLogic` — `vehicle_shells`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    /// Apply Laser Missiles residual tag + rebind Raptor jet missile damage.
    pub fn apply_raptor_laser_missiles_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_raptor::{
            UPGRADE_AMERICA_LASER_MISSILES, authors_raptor_missile, has_laser_missiles_upgrade,
            raptor_weapon,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        // hq-2qedt.249: key on authored Raptor missile PRIMARY (WeaponStore identity).
        if !crate::game_logic::host_raptor::authors_raptor_missile(
            obj.authored_primary_weapon_names(),
            None,
        ) {
            return false;
        }
        let king = crate::game_logic::host_raptor::authors_raptor_missile(
            obj.authored_primary_weapon_names(),
            Some(true),
        );
        obj.applied_upgrades
            .insert(UPGRADE_AMERICA_LASER_MISSILES.to_string());
        let laser = has_laser_missiles_upgrade(&obj.applied_upgrades);
        let mut w = raptor_weapon(king, laser);
        // Preserve fire clock if already mid-combat.
        if let Some(prev) = obj.weapon.as_ref() {
            w.last_fire_time = prev.last_fire_time;
        }
        // C++ WeaponBonusUpgrade updates the existing Raptor weapon in place;
        // retain its current barrel cursor rather than treating this as a
        // WeaponSet replacement.
        obj.weapon = Some(w);
        self.raptor_residual_laser_missiles_upgrades = self
            .raptor_residual_laser_missiles_upgrades
            .saturating_add(1);
        true
    }
}
