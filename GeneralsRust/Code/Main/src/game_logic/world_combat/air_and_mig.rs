//! Host combat `impl GameLogic` — `air_and_mig`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    /// Apply the Uranium Shells tag to a carrier of the authored Overlord gun.
    pub fn apply_overlord_gun_uranium_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_overlord_gun::UPGRADE_CHINA_URANIUM_SHELLS;
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if !obj.authors_overlord_tank_gun() {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_CHINA_URANIUM_SHELLS.to_string());
        self.overlord_gun_residual_uranium_upgrades = self
            .overlord_gun_residual_uranium_upgrades
            .saturating_add(1);
        true
    }

    /// Refresh Battlemaster weapon residual from current uranium / horde / nationalism flags.
    pub(crate) fn refresh_battlemaster_weapon(&mut self, object_id: ObjectId) {
        use crate::game_logic::host_battlemaster::{
            battlemaster_weapon, has_uranium_shells_upgrade,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return;
        };
        if !obj.authors_battlemaster_tank_gun() || obj.selected_native_weapon_rule(0).is_some() {
            return;
        }
        let uranium = has_uranium_shells_upgrade(&obj.applied_upgrades);
        let weapon = battlemaster_weapon(uranium, false, false);
        super::tanks_and_upgrades::refresh_residual_weapon(&mut obj.weapon, weapon);
    }

    /// Apply Uranium Shells residual (PLAYER_UPGRADE DAMAGE 125%) to a Battlemaster.
    pub fn apply_battlemaster_uranium_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_battlemaster::UPGRADE_CHINA_URANIUM_SHELLS;
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if !obj.authors_battlemaster_tank_gun() {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_CHINA_URANIUM_SHELLS.to_string());
        self.battlemaster_residual_uranium_upgrades = self
            .battlemaster_residual_uranium_upgrades
            .saturating_add(1);
        self.refresh_battlemaster_weapon(object_id);
        true
    }
}
