//! Host combat `impl GameLogic` — `base_defense_lasers`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    pub fn toxin_tractor_registry(
        &self,
    ) -> &crate::game_logic::host_toxin_tractor::HostToxinTractorRegistry {
        &self.weapons.contamination.toxin_tractor
    }

    #[cfg(test)]
    pub fn helix_minigun_fires(&self) -> u32 {
        self.observations.combat.helix_minigun_fires
    }

    #[cfg(test)]
    pub fn helix_minigun_units_hit(&self) -> u32 {
        self.observations.combat.helix_minigun_units_hit
    }

    #[cfg(test)]
    pub fn battle_drone_attaches(&self) -> u32 {
        self.observations.combat.battle_drone_attaches
    }

    #[cfg(test)]
    pub fn battle_drone_fires(&self) -> u32 {
        self.observations.combat.battle_drone_fires
    }

    #[cfg(test)]
    pub fn battle_drone_repairs(&self) -> u32 {
        self.observations.combat.battle_drone_repairs
    }

    #[cfg(test)]
    pub fn battle_drone_repair_amount(&self) -> f32 {
        self.observations.combat.battle_drone_repair_amount
    }

    #[cfg(test)]
    pub fn tank_hunter_tnt_plants(&self) -> u32 {
        self.observations.combat.tank_hunter_tnt_plants
    }

    #[cfg(test)]
    pub fn hacker_disable_building_count(&self) -> u32 {
        self.observations.combat.hacker_disable_building_count
    }

    #[cfg(test)]
    pub fn gattling_building_ground_fires(&self) -> u32 {
        self.observations.combat.gattling_building_ground_fires
    }

    #[cfg(test)]
    pub fn gattling_building_aa_fires(&self) -> u32 {
        self.observations.combat.gattling_building_aa_fires
    }

    #[cfg(test)]
    pub fn gattling_building_ramp_fast(&self) -> u32 {
        self.observations.combat.gattling_building_ramp_fast
    }

    #[cfg(test)]
    pub fn patriot_ground_fires(&self) -> u32 {
        self.observations.combat.patriot_ground_fires
    }

    #[cfg(test)]
    pub fn patriot_aa_fires(&self) -> u32 {
        self.observations.combat.patriot_aa_fires
    }

    #[cfg(test)]
    pub fn supw_patriot_emp_sparks_spawned(&self) -> u32 {
        self.observations.combat.supw_patriot_emp_sparks_spawned
    }

    #[cfg(test)]
    pub fn patriot_assist_requests(&self) -> u32 {
        self.observations.combat.patriot_assist_requests
    }

    /// AssistingClipSize residual: real assist shots committed (fire commit,
    /// not command enqueue) plus legacy residual count.
    pub fn patriot_assist_fires(&self) -> u32 {
        self.objects
            .registered_values()
            .map(|o| o.armament.firing.assist_clip_fire_commits)
            .fold(0u32, u32::saturating_add)
    }

    #[cfg(test)]
    pub fn patriot_assist_accepts(&self) -> u32 {
        self.observations.combat.patriot_assist_accepts
    }

    /// Weapon.ini LaserName residual beams still live at the current frame.

    /// C++ ProjectileStreamUpdate presentation.
    pub fn projectile_stream_snapshot(
        &self,
    ) -> Vec<(
        crate::game_logic::ObjectId,
        String,
        Vec<glam::Vec3>,
        Option<crate::game_logic::ObjectId>,
    )> {
        self.weapons.weapon_fire.projectile_streams
            .snapshot()
            .into_iter()
            .map(|(key, s)| {
                (
                    key.shooter,
                    s.stream_name.clone(),
                    s.points.clone(),
                    s.target_id,
                )
            })
            .collect()
    }

    pub fn active_weapon_lasers(
        &self,
    ) -> &[crate::game_logic::host_weapon_laser::WeaponLaserBeam] {
        &self.weapons.weapon_fire.weapon_lasers
    }

    /// Presentation residual inject: record host floating cash text for dual-tick freeze tests.
    ///
    /// Fail-closed: not full InGameUI GPU draw. Routes AutoDeposit residual into oil derrick
    /// registry (shared HostAutoDepositFloatingText type with black market).
    pub fn push_auto_deposit_floating_text_for_presentation(
        &mut self,
        text: crate::game_logic::host_oil_derrick::HostAutoDepositFloatingText,
    ) {
        self.economy.income.oil_derricks.record_floating_text(text);
    }

    /// Presentation residual inject: record MoneyPickUp Anim2D + money floating text.
    pub fn push_money_pickup_presentation(
        &mut self,
        anim: crate::game_logic::host_money_crate::HostMoneyPickUpAnim,
        text: crate::game_logic::host_money_crate::HostMoneyFloatingText,
    ) {
        self.admit_money_pickup_animation(anim);
        self.economy.income.host_money_crates.record_money_floating_text(text);
    }

    /// Clear residual floating text / world-anim host registries for dual-tick freeze tests.
    pub fn clear_floating_text_for_presentation(&mut self) {
        self.economy.income.oil_derricks.floating_texts.clear();
        self.economy.income.oil_derricks.floating_texts_total = 0;
        self.economy.income.black_markets.floating_texts.clear();
        self.economy.income.black_markets.floating_texts_total = 0;
        self.economy.income.hacker_income.floating_texts.clear();
        self.economy.income.hacker_income.floating_texts_total = 0;
        self.economy.income.cash_bounty.floating_texts.clear();
        self.economy.income.cash_bounty.floating_texts_total = 0;
        self.economy.income.host_money_crates.money_floating_texts.clear();
        self.economy.income.host_money_crates.money_floating_texts_total = 0;
        self.view.session_view.world_animations.clear();
        self.economy.income.host_money_crates
            .money_pickup_animation_history
            .clear();
        self.economy.income.host_money_crates.money_pickup_animation_history_total = 0;
    }

    #[cfg(test)]
    pub fn stealth_detector_rate_scans(&self) -> u32 {
        self.observations.combat.stealth_detector_rate_scans
    }

    /// DemoTrapUpdate weapon-slot mode (Proximity / Manual / Detonate).
    ///
    /// Returns true if mode applied. `DemoTrapMode::Detonate` also triggers
    /// manual detonation residual (PRIMARY detonation slot).
    pub fn set_demo_trap_mode(
        &mut self,
        trap_id: ObjectId,
        mode: crate::game_logic::host_mines::DemoTrapMode,
    ) -> generals_sim::GameLogicResult<bool> {
        self.set_demo_trap_mode_with_effects(
            trap_id,
            mode,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn set_demo_trap_mode_with_effects(
        &mut self,
        trap_id: ObjectId,
        mode: crate::game_logic::host_mines::DemoTrapMode,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_mines::HostMineKind;
        let is_detonate = mode.is_detonate_command();
        {
            let Some(obj) = self.objects.get_mut(&trap_id) else {
                return Ok(false);
            };
            let Some(md) = obj.effects.mine_data.as_mut() else {
                return Ok(false);
            };
            if !matches!(md.kind, HostMineKind::DemoTrap) || md.detonated {
                return Ok(false);
            }
            if !md.set_demo_trap_mode(mode) {
                return Ok(false);
            }
        }
        if is_detonate {
            return self.manual_detonate_mine_with_effects(trap_id, presentation_effects);
        }
        Ok(true)
    }

    /// Apply AP Rockets residual to a Stinger Site (PLAYER_UPGRADE damage residual × 1.25).
    pub fn apply_stinger_ap_rockets_upgrade(&mut self, object_id: ObjectId) -> bool {
        use crate::game_logic::host_base_defense::{
            UPGRADE_GLA_AP_ROCKETS, stinger_air_weapon, stinger_ground_weapon,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return false;
        };
        if !obj.is_kind_of(KindOf::SpawnsAreTheWeapons) {
            return false;
        }
        obj.armament.upgrades.applied_upgrades
            .insert(UPGRADE_GLA_AP_ROCKETS.to_string());
        // AP Rockets is a C++ WeaponBonusUpgrade, not a new WeaponSet.  Keep
        // each live weapon's barrel cursor intact while refreshing its stats.
        obj.armament.weapon = Some(stinger_ground_weapon(true));
        obj.armament.secondary_weapon = Some(Box::new(stinger_air_weapon(true)));
        true
    }
}
