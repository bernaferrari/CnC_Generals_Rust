//! Marauder and Scorpion shell projectiles.

use super::*;

impl GameLogic {
    /// Apply residual salvage fire-rate tier to a Marauder (crate upgrade residual).
    ///
    /// Fail-closed: not full SalvageCrate collate / W3D turret subobject swap.
    pub fn apply_marauder_weapon_tier(
        &mut self,
        object_id: ObjectId,
        tier: crate::game_logic::host_marauder::MarauderWeaponTier,
    ) -> bool {
        use crate::game_logic::host_marauder::{
            delay_frames_to_reload_secs, is_marauder_weapon_name, marauder_weapon_for_tier,
            marauder_weapon_name_for_tier, marauder_weapon_stats,
        };

        let catalog = self.weapon_definitions.as_ref();
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        // Salvage tier swaps the authored WeaponSet slot weapon; gate on it.
        if !obj
            .authored_weapon_name_for_slot(0)
            .is_some_and(is_marauder_weapon_name)
        {
            return false;
        }

        obj.set_weapon_condition_at_frame(
            4,
            tier == crate::game_logic::host_marauder::MarauderWeaponTier::One,
            self.frame,
        );
        obj.set_weapon_condition_at_frame(
            5,
            tier == crate::game_logic::host_marauder::MarauderWeaponTier::Two,
            self.frame,
        );

        let name = marauder_weapon_name_for_tier(tier);
        let (dmg, range, delay, _splash, speed) = marauder_weapon_stats(tier);
        let mut weapon = catalog.and_then(|catalog| catalog.instantiate(name))
            .unwrap_or_else(|| marauder_weapon_for_tier(tier));
        weapon.damage = dmg;
        weapon.range = range;
        weapon.min_range = 0.0;
        weapon.reload_time = delay_frames_to_reload_secs(delay);
        weapon.projectile_speed = speed;
        weapon.can_target_ground = true;
        weapon.can_target_air = false;
        let _ = obj.replace_weapon_set_slot(0, Some(weapon));

        self.marauder_residual_weapon_upgrades =
            self.marauder_residual_weapon_upgrades.saturating_add(1);
        true
    }
    /// Apply Scorpion salvage gun tier residual (primary damage 20 → 25).
    pub fn apply_scorpion_salvage_tier(
        &mut self,
        object_id: ObjectId,
        tier: crate::game_logic::host_scorpion::ScorpionSalvageTier,
    ) -> bool {
        use crate::game_logic::host_scorpion::{
            ScorpionSalvageTier, has_ap_rockets_upgrade, has_scorpion_rocket_upgrade,
            scorpion_gun_weapon, scorpion_missile_weapon,
        };

        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if !authored_scorpion_gun(obj) {
            return false;
        }

        let last_fire = obj.weapon.as_ref().map(|w| w.last_fire_time).unwrap_or(0.0);
        obj.set_weapon_condition_at_frame(4, tier == ScorpionSalvageTier::One, self.frame);
        obj.set_weapon_condition_at_frame(5, tier == ScorpionSalvageTier::Two, self.frame);

        let mut gun = scorpion_gun_weapon(tier);
        gun.last_fire_time = last_fire;
        let _ = obj.replace_weapon_set_slot(0, Some(gun));

        if has_scorpion_rocket_upgrade(&obj.applied_upgrades) {
            let ap = has_ap_rockets_upgrade(&obj.applied_upgrades);
            let sec_last = obj
                .secondary_weapon
                .as_ref()
                .map(|w| w.last_fire_time)
                .unwrap_or(0.0);
            let mut missile = scorpion_missile_weapon(ap, tier.dual_missile_clip());
            missile.last_fire_time = sec_last;
            // Salvage changes the selected C++ WeaponSet.  Even when AP
            // Rockets also contributes its in-place stats, this concrete
            // secondary Weapon instance was rebuilt and starts with a fresh
            // barrel cursor.
            let _ = obj.replace_weapon_set_slot(1, Some(missile));
        }

        self.scorpion_residual_salvage_upgrades =
            self.scorpion_residual_salvage_upgrades.saturating_add(1);
        true
    }

    /// Equip Scorpion Rocket secondary residual (Upgrade_GLAScorpionRocket).
    pub fn apply_scorpion_rocket_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_scorpion::{
            UPGRADE_GLA_SCORPION_ROCKET, has_ap_rockets_upgrade, salvage_tier_from_weapon_crate,
            scorpion_missile_weapon,
        };

        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if !authored_scorpion_gun(obj) {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_GLA_SCORPION_ROCKET.to_string());
        let tier = salvage_tier_from_weapon_crate(obj.weapon_crate_upgrade());
        let ap = has_ap_rockets_upgrade(&obj.applied_upgrades);
        let _ = obj.replace_weapon_set_slot(
            1,
            Some(scorpion_missile_weapon(ap, tier.dual_missile_clip())),
        );
        self.scorpion_residual_rocket_upgrades =
            self.scorpion_residual_rocket_upgrades.saturating_add(1);
        true
    }

    /// Apply AP Rockets residual damage mult to Scorpion missile secondary.
    pub fn apply_scorpion_ap_rockets_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_scorpion::{
            UPGRADE_GLA_AP_ROCKETS, has_scorpion_rocket_upgrade, salvage_tier_from_weapon_crate,
            scorpion_missile_weapon,
        };

        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if !authored_scorpion_gun(obj) {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_GLA_AP_ROCKETS.to_string());
        if has_scorpion_rocket_upgrade(&obj.applied_upgrades) {
            let tier = salvage_tier_from_weapon_crate(obj.weapon_crate_upgrade());
            let sec_last = obj
                .secondary_weapon
                .as_ref()
                .map(|w| w.last_fire_time)
                .unwrap_or(0.0);
            let mut missile = scorpion_missile_weapon(true, tier.dual_missile_clip());
            missile.last_fire_time = sec_last;
            // AP Rockets is a C++ WeaponBonus upgrade layered onto the
            // selected Scorpion Rocket WeaponSet; preserve its live barrel
            // cursor while refreshing the boosted stats.
            obj.secondary_weapon = Some(missile);
        }
        true
    }
}
