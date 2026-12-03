//! Host combat `impl GameLogic` — `tanks_and_upgrades`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

/// C++ `AIUpdateInterface::evaluateMoraleBonus` (AIUpdate.cpp:4668-4693).
/// Nationalism comes from the player upgrade regardless of horde membership.
/// `AllowedNationalism` vetoes only while the unit is in a horde
/// (`HordeUpdate.cpp` default `m_allowedNationalism = TRUE`).
pub(super) fn nationalism_bonus_from_upgrade(
    has_upgrade: bool,
    in_horde: bool,
    allowed_nationalism: bool,
) -> bool {
    if in_horde && !allowed_nationalism {
        false
    } else {
        has_upgrade
    }
}

/// The controlling Player's completed Nationalism / Fanaticism upgrades
/// (AIUpdate.cpp `evaluateMoraleBonus`: `player->hasUpgradeComplete`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MoraleUpgrades {
    pub nationalism: bool,
    pub fanaticism: bool,
}

/// Refresh residual template values without replacing the live Weapon state.
pub(super) fn refresh_residual_weapon(slot: &mut Option<Weapon>, mut template: Weapon) {
    if let Some(old) = slot.as_ref() {
        template.last_fire_time = old.last_fire_time;
        template.last_fire_frame = old.last_fire_frame;
        template.next_fire_frame = old.next_fire_frame;
        template.reload_started_frame = old.reload_started_frame;
        template.frame_clock_active = old.frame_clock_active;
        template.frame_clock_status = old.frame_clock_status;
        template.ammo = old.ammo;
        template.reloading_clip = old.reloading_clip;
        template.last_bonus_rof = old.last_bonus_rof;
        template.suspend_fx_frame = old.suspend_fx_frame;
    }
    *slot = Some(template);
}

impl GameLogic {
    /// `player->hasUpgradeComplete(Upgrade_Nationalism / Upgrade_Fanaticism)`
    /// for the Object's controlling Player. Not a per-object tag: units built
    /// after the research see it too.
    pub(crate) fn owner_morale_upgrades(&self, owner: Option<u32>) -> MoraleUpgrades {
        use crate::game_logic::host_battlemaster::{UPGRADE_FANATICISM, UPGRADE_NATIONALISM};
        owner
            .and_then(|id| self.players.get(&id))
            .map(|player| MoraleUpgrades {
                nationalism: player.has_unlocked_upgrade(UPGRADE_NATIONALISM),
                fanaticism: player.has_unlocked_upgrade(UPGRADE_FANATICISM),
            })
            .unwrap_or_default()
    }

    /// C++ `evaluateMoraleBonus` on a live host HordeUpdate object.
    pub(crate) fn evaluate_horde_morale_bonus(&mut self, object_id: ObjectId) {
        let owner = self
            .objects
            .get(&object_id)
            .and_then(|obj| obj.owner_player_id);
        let upgrades = self.owner_morale_upgrades(owner);
        if let Some(horde) = self
            .objects
            .get(&object_id)
            .map(|obj| obj.weapon_bonus_horde)
        {
            self.apply_owned_horde_morale(object_id, horde, upgrades);
        }
    }
    /// Refresh Red Guard weapon residual from current horde / nationalism flags.
    pub(crate) fn refresh_red_guard_weapon(&mut self, object_id: ObjectId) {
        use crate::game_logic::host_red_guard::red_guard_weapon;
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return;
        };
        if !obj.authors_red_guard_machine_gun() || obj.selected_native_weapon_rule(0).is_some() {
            return;
        }
        refresh_residual_weapon(&mut obj.weapon, red_guard_weapon(false, false));
    }

    /// Refresh Tank Hunter RPG residual from current horde / nationalism flags.
    pub(crate) fn refresh_tank_hunter_weapon(&mut self, object_id: ObjectId) {
        use crate::game_logic::host_tank_hunter::tank_hunter_weapon;
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return;
        };
        if !obj.authors_tank_hunter_missile() || obj.selected_native_weapon_rule(0).is_some() {
            return;
        }
        refresh_residual_weapon(&mut obj.weapon, tank_hunter_weapon(false, false));
    }

    /// Refresh MiniGunner dual-gun residual from continuous fire + horde / nationalism.
    pub(crate) fn refresh_minigunner_weapon(&mut self, object_id: ObjectId) {
        use crate::game_logic::host_gattling_tank::GattlingFireLevel;
        use crate::game_logic::host_minigunner::{
            has_chain_guns_upgrade, minigunner_air_weapon, minigunner_ground_weapon,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return;
        };
        if !obj.authors_minigunner_gun() {
            return;
        }

        let chain = has_chain_guns_upgrade(&obj.applied_upgrades);
        let level = GattlingFireLevel::from_u8(obj.continuous_fire_level);
        if obj.selected_native_weapon_rule(0).is_none() {
            refresh_residual_weapon(
                &mut obj.weapon,
                minigunner_ground_weapon(level, chain, false, false),
            );
        }
        if obj.selected_native_weapon_rule(1).is_none() {
            refresh_residual_weapon(
                &mut obj.secondary_weapon,
                minigunner_air_weapon(level, chain, false, false),
            );
        }
    }

    /// Apply Chain Guns residual to a MiniGunner (PLAYER_UPGRADE damage residual × 1.25).
    pub fn apply_minigunner_chain_guns_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_minigunner::UPGRADE_CHINA_CHAIN_GUNS;
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        // C++ WeaponBonus upgrades act on the authored WeaponSet, not the template name.
        if !obj.authors_minigunner_gun() {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_CHINA_CHAIN_GUNS.to_string());
        self.minigunner_residual_chain_gun_upgrades = self
            .minigunner_residual_chain_gun_upgrades
            .saturating_add(1);
        self.refresh_minigunner_weapon(object_id);
        true
    }
    /// True when the authored primary weapon is `GLARebelMachineGun` (hq-2qedt.243).
    pub(in super::super) fn has_authored_rebel_machine_gun(obj: &Object) -> bool {
        obj.authored_weapon_name_for_slot(0).is_some_and(|w| {
            w.eq_ignore_ascii_case(crate::game_logic::host_gla_rebel::REBEL_MACHINE_GUN)
        })
    }

    /// Refresh GLA Rebel gun residual from current AP Bullets upgrade tag.
    pub(in super::super) fn refresh_rebel_weapon(&mut self, object_id: ObjectId) {
        use crate::game_logic::host_gla_rebel::{has_ap_bullets_upgrade, rebel_weapon};
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return;
        };
        // AP Bullets is a WeaponBonusUpgrade on the authored Rebel gun, not a chassis name.
        if !Self::has_authored_rebel_machine_gun(obj) {
            return;
        }
        let ap = has_ap_bullets_upgrade(&obj.applied_upgrades);
        let last_fire = obj.weapon.as_ref().map(|w| w.last_fire_time).unwrap_or(0.0);
        let mut w = rebel_weapon(ap);
        w.last_fire_time = last_fire;
        obj.weapon = Some(w);
    }

    /// Apply AP Bullets residual tag to a GLA Rebel (damage × 1.25).
    pub fn apply_rebel_ap_bullets_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_gla_rebel::UPGRADE_GLA_AP_BULLETS;
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if !Self::has_authored_rebel_machine_gun(obj) {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_GLA_AP_BULLETS.to_string());
        self.rebel_residual_ap_upgrades = self.rebel_residual_ap_upgrades.saturating_add(1);
        self.refresh_rebel_weapon(object_id);
        true
    }
}
