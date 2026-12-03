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
    /// Apply BlackNapalm residual to a China MiG (PLAYER_UPGRADE fire-field residual).
    pub fn apply_mig_black_napalm_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_mig::{
            UPGRADE_CHINA_BLACK_NAPALM, authors_mig_missile, mig_loadout, mig_weapon_name,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        // hq-2qedt.248: gate on authored standard MiG missile PRIMARY, not template name.
        if !crate::game_logic::host_mig::authors_mig_missile(
            obj.authored_primary_weapon_names(),
            Some(false),
        ) {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_CHINA_BLACK_NAPALM.to_string());
        let loadout = mig_loadout(false, &obj.applied_upgrades);
        // C++ WeaponSetUpgrade → WEAPONSET_PLAYER_UPGRADE → updateWeaponSet
        // (hq-2qedt.194): bind the authored PLAYER_UPGRADE row's PRIMARY, else
        // the upgrade's retail weapon identity from the WeaponStore — never
        // name-built mig_weapon() stats.
        let name = obj
            .authored_player_upgrade_weapon_name(0)
            .unwrap_or(mig_weapon_name(loadout))
            .to_string();
        let Some(mut w) = self
            .with_own_services(|| crate::game_logic::ThingTemplate::weapon_from_host_store(&name))
        else {
            return false;
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if let Some(prev) = obj.weapon.as_ref() {
            w.last_fire_time = prev.last_fire_time;
        }
        let _ = obj.replace_weapon_set_slot(0, Some(w));
        self.mig_residual_black_napalm_upgrades =
            self.mig_residual_black_napalm_upgrades.saturating_add(1);
        true
    }

    /// Apply Tactical Nuke MiG residual to a Nuke General MiG.
    pub fn apply_mig_tactical_nuke_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_mig::{
            UPGRADE_CHINA_TACTICAL_NUKE_MIG, authors_mig_missile, mig_loadout, mig_weapon_name,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        // hq-2qedt.248: gate on authored Nuke MiG missile PRIMARY, not template name.
        if !crate::game_logic::host_mig::authors_mig_missile(
            obj.authored_primary_weapon_names(),
            Some(true),
        ) {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_CHINA_TACTICAL_NUKE_MIG.to_string());
        let loadout = mig_loadout(true, &obj.applied_upgrades);
        // C++ WeaponSetUpgrade → WEAPONSET_PLAYER_UPGRADE → updateWeaponSet
        // (hq-2qedt.194): bind the authored PLAYER_UPGRADE row's PRIMARY, else
        // the upgrade's retail weapon identity from the WeaponStore — never
        // name-built mig_weapon() stats.
        let name = obj
            .authored_player_upgrade_weapon_name(0)
            .unwrap_or(mig_weapon_name(loadout))
            .to_string();
        let Some(mut w) = self
            .with_own_services(|| crate::game_logic::ThingTemplate::weapon_from_host_store(&name))
        else {
            return false;
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if let Some(prev) = obj.weapon.as_ref() {
            w.last_fire_time = prev.last_fire_time;
        }
        let _ = obj.replace_weapon_set_slot(0, Some(w));
        self.mig_residual_tactical_nuke_upgrades =
            self.mig_residual_tactical_nuke_upgrades.saturating_add(1);
        true
    }
}
