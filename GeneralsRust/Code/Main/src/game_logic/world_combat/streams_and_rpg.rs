//! Host combat `impl GameLogic` — `streams_and_rpg`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    pub fn humvee_tow_residual_fires(&self) -> u32 {
        self.humvee_tow_residual_fires
    }

    /// Advance MiniGunner continuous-fire ramp residual after a successful shot.
    pub(in super::super) fn advance_minigunner_continuous_fire(
        &mut self,
        attacker_id: ObjectId,
        target_id: Option<ObjectId>,
        slot: u8,
    ) {
        use crate::game_logic::host_gattling_tank::GattlingFireLevel;
        use crate::game_logic::host_minigunner::{
            MINIGUNNER_RAPID_FIRE_AUDIO, has_chain_guns_upgrade, minigunner_air_weapon,
            minigunner_coast_until_after_shot, minigunner_ground_weapon, minigunner_on_shot_fired,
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
        let in_horde = obj.weapon_bonus_horde;
        let nationalism = obj.weapon_bonus_nationalism;
        let chain = has_chain_guns_upgrade(&obj.applied_upgrades);

        let (new_level, consecutive, entered_fast) = minigunner_on_shot_fired(
            prev_level,
            prev_consec,
            prev_victim,
            new_victim,
            frame,
            coast_until,
        );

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
            minigunner_coast_until_after_shot(frame, prev_level, in_horde, nationalism);

        // Morale bonuses are applied by the receiving weapon bonus set.
        if obj.selected_native_weapon_rule(0).is_none() {
            if let Some(w) = obj.weapon.as_mut() {
                let refreshed = minigunner_ground_weapon(new_level, chain, false, false);
                w.damage = refreshed.damage;
                w.range = refreshed.range;
                w.reload_time = refreshed.reload_time;
                w.can_target_air = false;
                w.can_target_ground = true;
            }
        }
        if obj.selected_native_weapon_rule(1).is_none() {
            if let Some(w) = obj.secondary_weapon.as_mut() {
                let refreshed = minigunner_air_weapon(new_level, chain, false, false);
                w.damage = refreshed.damage;
                w.range = refreshed.range;
                w.reload_time = refreshed.reload_time;
                w.can_target_air = true;
                w.can_target_ground = false;
            }
        }

        if new_level == GattlingFireLevel::Mean && prev_level != GattlingFireLevel::Mean {
            self.minigunner_residual_ramp_mean =
                self.minigunner_residual_ramp_mean.saturating_add(1);
        }
        let became_fast = entered_fast
            || (new_level == GattlingFireLevel::Fast && prev_level != GattlingFireLevel::Fast);
        if became_fast {
            self.minigunner_residual_ramp_fast =
                self.minigunner_residual_ramp_fast.saturating_add(1);
            // C++ FiringTracker::speedUp MEAN→FAST: getPerUnitSound("VoiceRapidFire") + setObjectID.
            self.queue_resolved_per_unit_sound(
                attacker_id,
                MINIGUNNER_RAPID_FIRE_AUDIO,
                true,
                false,
                None,
                140,
            );
        }
        let _ = slot; // slot honesty counted in apply_minigunner_residual_at
    }

    /// Refresh RPG Trooper residual from current AP Rockets upgrade tag.
    pub(in super::super) fn refresh_rpg_trooper_weapon(&mut self, object_id: ObjectId) {
        use crate::game_logic::host_rpg_trooper::{
            has_ap_rockets_upgrade, is_rpg_trooper_weapon_name, rpg_trooper_weapon,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return;
        };
        if !obj
            .authored_weapon_name_for_slot(0)
            .is_some_and(is_rpg_trooper_weapon_name)
        {
            return;
        }
        let ap = has_ap_rockets_upgrade(&obj.applied_upgrades);
        let last_fire = obj.weapon.as_ref().map(|w| w.last_fire_time).unwrap_or(0.0);
        let mut w = rpg_trooper_weapon(ap);
        w.last_fire_time = last_fire;
        // C++ AP Rockets changes this weapon through WeaponBonusUpgrade, which
        // retains the concrete Weapon and its barrel cursor.
        obj.weapon = Some(w);
    }

    /// Apply AP Rockets residual tag to an RPG Trooper (damage × 1.25).
    pub fn apply_rpg_trooper_ap_rockets_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_rpg_trooper::{
            UPGRADE_GLA_AP_ROCKETS, is_rpg_trooper_weapon_name,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if !obj
            .authored_weapon_name_for_slot(0)
            .is_some_and(is_rpg_trooper_weapon_name)
        {
            return false;
        }
        obj.applied_upgrades
            .insert(UPGRADE_GLA_AP_ROCKETS.to_string());
        self.rpg_trooper_residual_ap_upgrades =
            self.rpg_trooper_residual_ap_upgrades.saturating_add(1);
        self.refresh_rpg_trooper_weapon(object_id);
        true
    }
}
