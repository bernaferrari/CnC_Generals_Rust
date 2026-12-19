//! Technical, napalm, gattling chain-gun and dragon flame residuals.

use super::*;

impl GameLogic {
    /// Record Technical residual passenger load honesty (Enter residual).
    pub fn record_technical_residual_load(&mut self) {
        self.technical_residual_loads = self.technical_residual_loads.saturating_add(1);
    }

    /// Record Technical residual passenger unload honesty.
    pub fn record_technical_residual_unload(&mut self) {
        self.technical_residual_unloads = self.technical_residual_unloads.saturating_add(1);
    }

    /// True when the authored primary weapon is `DragonTankFlameWeapon(/Upgraded)`.
    pub(in super::super::super) fn has_authored_dragon_flame_weapon(obj: &Object) -> bool {
        use crate::game_logic::host_dragon_tank::{
            DRAGON_TANK_FLAME_WEAPON, DRAGON_TANK_FLAME_WEAPON_UPGRADED,
        };
        obj.authored_weapon_name_for_slot(0).is_some_and(|w| {
            w.eq_ignore_ascii_case(DRAGON_TANK_FLAME_WEAPON)
                || w.eq_ignore_ascii_case(DRAGON_TANK_FLAME_WEAPON_UPGRADED)
        })
    }

    /// Apply BlackNapalm residual to a Dragon Tank (PLAYER_UPGRADE flame residual).
    pub fn apply_dragon_black_napalm_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_dragon_tank::{
            DRAGON_TANK_FLAME_WEAPON, DRAGON_TANK_FLAME_WEAPON_UPGRADED,
            UPGRADE_CHINA_BLACK_NAPALM, dragon_flame_weapon,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        // Black Napalm is a WeaponBonusUpgrade on the authored Dragon flame weapon,
        // not a chassis-name special case.
        if !Self::has_authored_dragon_flame_weapon(obj) {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_CHINA_BLACK_NAPALM.to_string());
        let _ = obj.replace_weapon_set_slot(0, Some(dragon_flame_weapon(true)));
        self.dragon_tank_residual_black_napalm_upgrades = self
            .dragon_tank_residual_black_napalm_upgrades
            .saturating_add(1);
        true
    }

    /// Authored-weapon lane for Chain Guns: `Some(true)` for `GattlingTankGun`,
    /// `Some(false)` for `GattlingBuildingGun`, `None` otherwise.
    pub(in super::super::super) fn gattling_chain_guns_lane(obj: &Object) -> Option<bool> {
        use crate::game_logic::host_gattling_tank::GATTLING_TANK_GUN;
        use crate::game_logic::host_overlord_addons::GATTLING_BUILDING_GUN;
        let w = obj.authored_weapon_name_for_slot(0)?;
        if w.eq_ignore_ascii_case(GATTLING_TANK_GUN) {
            Some(true)
        } else if w.eq_ignore_ascii_case(GATTLING_BUILDING_GUN) {
            Some(false)
        } else {
            None
        }
    }

    /// Apply Chain Guns residual to a Gattling Tank or Gattling Cannon structure
    /// (PLAYER_UPGRADE damage residual × 1.25).
    pub fn apply_gattling_chain_guns_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_base_defense::{
            gattling_building_air_weapon, gattling_building_ground_weapon,
        };
        use crate::game_logic::host_gattling_tank::{
            GattlingFireLevel, UPGRADE_CHINA_CHAIN_GUNS, gattling_air_weapon,
            gattling_ground_weapon,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        // Chain Guns is a WeaponBonusUpgrade on the authored Gattling weapon,
        // not a chassis-name special case.
        let Some(is_tank) = Self::gattling_chain_guns_lane(obj) else {
            return false;
        };
        obj.applied_upgrades
            .insert(UPGRADE_CHINA_CHAIN_GUNS.to_string());
        let level = GattlingFireLevel::from_u8(obj.continuous_fire_level);
        if is_tank {
            // Chain Guns is a C++ WeaponBonusUpgrade, so it must retain the
            // live weapon/barrel state rather than rebind the WeaponSet.
            obj.weapon = Some(gattling_ground_weapon(level, true));
            obj.secondary_weapon = Some(gattling_air_weapon(level, true));
            self.gattling_tank_residual_chain_gun_upgrades = self
                .gattling_tank_residual_chain_gun_upgrades
                .saturating_add(1);
        } else {
            obj.weapon = Some(gattling_building_ground_weapon(level, true));
            obj.secondary_weapon = Some(gattling_building_air_weapon(level, true));
            self.gattling_building_residual_chain_gun_upgrades = self
                .gattling_building_residual_chain_gun_upgrades
                .saturating_add(1);
        }
        true
    }

    /// Advance structure Gattling Cannon continuous-fire ramp residual after a shot.
    pub(in super::super::super) fn advance_gattling_building_continuous_fire(
        &mut self,
        attacker_id: ObjectId,
        target_id: Option<ObjectId>,
        slot: u8,
    ) {
        use crate::game_logic::host_base_defense::{
            GATTLING_BUILDING_RAPID_FIRE_AUDIO, gattling_building_air_weapon,
            gattling_building_coast_until_after_shot, gattling_building_ground_weapon,
            gattling_building_has_chain_guns, gattling_building_on_shot_fired,
        };
        use crate::game_logic::host_gattling_tank::GattlingFireLevel;

        let frame = self.frame;
        let Some(obj) = self.objects.get_mut(&attacker_id) else {
            return;
        };
        let prev_level = GattlingFireLevel::from_u8(obj.continuous_fire_level);
        let prev_consec = obj.consecutive_shots_at_target;
        let prev_victim = obj.consecutive_shot_target.map(|id| id.0);
        let new_victim = target_id.map(|id| id.0);
        let coast_until = obj.continuous_fire_coast_until_frame;

        let (new_level, consecutive, entered_fast) = gattling_building_on_shot_fired(
            prev_level,
            prev_consec,
            prev_victim,
            new_victim,
            frame,
            coast_until,
        );

        let chain = gattling_building_has_chain_guns(&obj.applied_upgrades);
        obj.continuous_fire_level = new_level.as_u8();
        obj.consecutive_shots_at_target = consecutive;
        // C++ coolDown resets the victim together with the count
        // (FiringTracker.cpp:319-321); consecutive == 0 marks that reset.
        obj.consecutive_shot_target = if consecutive == 0 { None } else { target_id };
        // C++ m_frameToStartCooldown = getPossibleNextShotFrame() + coast
        // (FiringTracker.cpp:106-110): the next-shot frame was stamped with
        // the FIRED shot's (pre-promotion) delay (Weapon.cpp:2645-2647;
        // speedUp runs after firing), so the deadline uses prev_level.
        obj.continuous_fire_coast_until_frame =
            gattling_building_coast_until_after_shot(frame, prev_level);

        // Rebind weapons with ramped reload residual.
        if let Some(w) = obj.weapon.as_mut() {
            let refreshed = gattling_building_ground_weapon(new_level, chain);
            w.damage = refreshed.damage;
            w.range = refreshed.range;
            w.reload_time = refreshed.reload_time;
            w.can_target_air = false;
            w.can_target_ground = true;
        }
        if let Some(w) = obj.secondary_weapon.as_mut() {
            let refreshed = gattling_building_air_weapon(new_level, chain);
            w.damage = refreshed.damage;
            w.range = refreshed.range;
            w.reload_time = refreshed.reload_time;
            w.can_target_air = true;
            w.can_target_ground = false;
        }

        if slot == 1 {
            self.gattling_building_residual_aa_fires =
                self.gattling_building_residual_aa_fires.saturating_add(1);
        } else {
            self.gattling_building_residual_ground_fires = self
                .gattling_building_residual_ground_fires
                .saturating_add(1);
        }
        if new_level == GattlingFireLevel::Mean && prev_level != GattlingFireLevel::Mean {
            self.gattling_building_residual_ramp_mean =
                self.gattling_building_residual_ramp_mean.saturating_add(1);
        }
        let became_fast = entered_fast
            || (new_level == GattlingFireLevel::Fast && prev_level != GattlingFireLevel::Fast);
        if became_fast {
            self.gattling_building_residual_ramp_fast =
                self.gattling_building_residual_ramp_fast.saturating_add(1);
            // C++ FiringTracker::speedUp MEAN→FAST: getPerUnitSound("VoiceRapidFire") + setObjectID.
            self.queue_resolved_per_unit_sound(
                attacker_id,
                GATTLING_BUILDING_RAPID_FIRE_AUDIO,
                true,
                false,
                None,
                140,
            );
        }
    }

    /// Advance Gattling continuous-fire ramp residual after a successful shot.
    pub(in super::super::super) fn advance_gattling_continuous_fire(
        &mut self,
        attacker_id: ObjectId,
        target_id: Option<ObjectId>,
        slot: u8,
    ) {
        use crate::game_logic::host_gattling_tank::{
            GATTLING_RAPID_FIRE_AUDIO, GattlingFireLevel, gattling_air_weapon,
            gattling_coast_until_after_shot, gattling_ground_weapon, gattling_on_shot_fired,
            has_chain_guns_upgrade,
        };

        let frame = self.frame;
        let Some(obj) = self.objects.get_mut(&attacker_id) else {
            return;
        };
        let prev_level = GattlingFireLevel::from_u8(obj.continuous_fire_level);
        let prev_consec = obj.consecutive_shots_at_target;
        let prev_victim = obj.consecutive_shot_target.map(|id| id.0);
        let new_victim = target_id.map(|id| id.0);
        let coast_until = obj.continuous_fire_coast_until_frame;

        let (new_level, consecutive, entered_fast) = gattling_on_shot_fired(
            prev_level,
            prev_consec,
            prev_victim,
            new_victim,
            frame,
            coast_until,
        );

        let chain = has_chain_guns_upgrade(&obj.applied_upgrades);
        obj.continuous_fire_level = new_level.as_u8();
        obj.consecutive_shots_at_target = consecutive;
        // C++ coolDown resets the victim together with the count
        // (FiringTracker.cpp:319-321); consecutive == 0 marks that reset.
        obj.consecutive_shot_target = if consecutive == 0 { None } else { target_id };
        // C++ m_frameToStartCooldown = getPossibleNextShotFrame() + coast
        // (FiringTracker.cpp:106-110): the next-shot frame was stamped with
        // the FIRED shot's (pre-promotion) delay (Weapon.cpp:2645-2647;
        // speedUp runs after firing), so the deadline uses prev_level.
        obj.continuous_fire_coast_until_frame = gattling_coast_until_after_shot(frame, prev_level);

        // Rebind weapons with ramped reload residual.
        if let Some(w) = obj.weapon.as_mut() {
            let refreshed = gattling_ground_weapon(new_level, chain);
            w.damage = refreshed.damage;
            w.range = refreshed.range;
            w.reload_time = refreshed.reload_time;
            w.can_target_air = false;
            w.can_target_ground = true;
        }
        if let Some(w) = obj.secondary_weapon.as_mut() {
            let refreshed = gattling_air_weapon(new_level, chain);
            w.damage = refreshed.damage;
            w.range = refreshed.range;
            w.reload_time = refreshed.reload_time;
            w.can_target_air = true;
            w.can_target_ground = false;
        }

        if slot == 1 {
            self.gattling_tank_residual_aa_fires =
                self.gattling_tank_residual_aa_fires.saturating_add(1);
        } else {
            self.gattling_tank_residual_ground_fires =
                self.gattling_tank_residual_ground_fires.saturating_add(1);
        }
        if new_level == GattlingFireLevel::Mean && prev_level != GattlingFireLevel::Mean {
            self.gattling_tank_residual_ramp_mean =
                self.gattling_tank_residual_ramp_mean.saturating_add(1);
        }
        let became_fast = entered_fast
            || (new_level == GattlingFireLevel::Fast && prev_level != GattlingFireLevel::Fast);
        if became_fast {
            self.gattling_tank_residual_ramp_fast =
                self.gattling_tank_residual_ramp_fast.saturating_add(1);
            // C++ FiringTracker::speedUp MEAN→FAST: getPerUnitSound("VoiceRapidFire") + setObjectID.
            self.queue_resolved_per_unit_sound(
                attacker_id,
                GATTLING_RAPID_FIRE_AUDIO,
                true,
                false,
                None,
                140,
            );
        }
    }
}
