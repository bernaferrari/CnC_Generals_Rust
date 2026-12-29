//! Host combat `impl GameLogic` — `gps_and_fields`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
//!
//! Submodules under `gps_and_fields/` own cohesive parts of this domain:
//! - `gps_scrambler`: GPS Scrambler activation and allied target filtering.
//! - `microwave`: Microwave Tank building subdual beam and emitter field.
//! - `propaganda`: Propaganda / Speaker Tower pulse scan, healing, and weapon bonus flags.
//! - `auto_heal`: Ambulance and default unit AutoHeal updates.
//! - `tests`: Unit tests for GPS Scrambler, Microwave Tank, and Propaganda Tower behavior.
#![allow(unused_imports, non_snake_case)]
mod auto_heal;
mod gps_scrambler;
mod microwave;
mod propaganda;
#[cfg(test)]
mod tests;

use super::super::*;
use game_engine::common::game_common::Relationship;

impl GameLogic {
    /// ActiveBody.cpp:1280-1286 reaches ProjectileUpdateInterface on the
    /// subdued edge. MissileAIUpdate.cpp:777-809 chooses the tracked victim's
    /// live position when present (otherwise the existing machine goal),
    /// consumes exactly two logic-random scatter draws in X then ground-Y
    /// order, clears the object lock, and preserves the missile flight phase.
    /// The combat projectile owns that machine state; Object only owns the
    /// arithmetic edge that led here.
    pub(crate) fn jam_combat_projectile_after_subdual_edge(&mut self, missile_id: ObjectId) {
        let Some((base, scatter)) = (|| {
            let projectile = self.weapons.combat_system.get_projectiles().get(&missile_id)?;
            if !matches!(
                projectile.flight,
                Some(generals_sim::combat::projectile_flight::ProjectileFlight::Missile(_))
            ) || projectile.missile_is_jammed()
            {
                // MissileAIUpdate.cpp:777-780 returns before the model condition,
                // target mutation, or either RNG draw once m_isJammed is set.
                return None;
            }
            Some((
                projectile
                    .target_id
                    .and_then(|target| self.objects.get(&target).map(|object| object.get_position()))
                    .unwrap_or(projectile.target_position),
                self.rules.combat_rules.projectile_definitions
                    .missile_distance_scatter_when_jammed(&projectile.projectile_object_name),
            ))
        })() else {
            return;
        };

        let random = &self.timing.logic_random;
        let (sx, sz) = crate::game_logic::host_ecm_jam::ecm_missile_scatter_offset_with_radius(
            scatter,
            |lo, hi| random.next_int(lo, hi),
        );
        let scattered_x = base.x + sx;
        let scattered_z = base.z + sz;
        let scattered_y = self
            .terrain_height_at(glam::Vec3::new(scattered_x, 0.0, scattered_z))
            .unwrap_or(0.0);
        let scattered_target = glam::Vec3::new(scattered_x, scattered_y, scattered_z);
        if let Some(projectile) = self.weapons.combat_system.projectile_mut(missile_id)
            && projectile.jam_missile(scattered_target)
        {
            if let Some(object) = self.objects.get_mut(&missile_id) {
                object.model_condition_bits |=
                    1u128 << crate::game_logic::host_enum_table_residual::jammed_model_bit();
            }
            #[cfg(test)] { self.observations.combat.ecm_missiles_jammed = self.observations.combat.ecm_missiles_jammed.saturating_add(1); }
        }
    }

    // -----------------------------------------------------------------------
    // Hero special-ability (snipe / timed C4 / cash hack)
    // Fail-closed: not full SpecialAbilityUpdate preparation / flee / upgrade matrix.
    // -----------------------------------------------------------------------

    /// Host hero special-ability residual registry (honesty counters).
    pub fn hero_abilities(
        &self,
    ) -> &crate::game_logic::host_hero_abilities::HostHeroAbilityRegistry {
        &self.special_ops.unit_abilities.hero_abilities
    }

    /// Restore leftover SpecialAbilityUpdate channels after load.
    pub fn hero_abilities_mut(
        &mut self,
    ) -> &mut crate::game_logic::host_hero_abilities::HostHeroAbilityRegistry {
        &mut self.special_ops.unit_abilities.hero_abilities
    }

    /// Host black market residual registry (deposits + honesty).
    pub fn black_markets(&self) -> &crate::game_logic::host_black_market::HostBlackMarketRegistry {
        &self.economy.income.black_markets
    }

    /// Host oil derrick residual registry (deposits + capture bonus + honesty).
    pub fn oil_derricks(&self) -> &crate::game_logic::host_oil_derrick::HostOilDerrickRegistry {
        &self.economy.income.oil_derricks
    }

    /// Host hacker income residual registry (deposits + honesty).
    pub fn hacker_income(
        &self,
    ) -> &crate::game_logic::host_hacker_income::HostHackerIncomeRegistry {
        &self.economy.income.hacker_income
    }

    /// Host Supply Drop Zone residual registry (drops + honesty).
    pub fn supply_drop_zones(
        &self,
    ) -> &crate::game_logic::host_supply_drop_zone::HostSupplyDropZoneRegistry {
        &self.economy.income.supply_drop_zones
    }

    /// Host CommandCenter / RadarVan radar residual registry.
    pub fn host_radar(&self) -> &crate::game_logic::host_radar::HostRadarRegistry {
        &self.special_ops.recon.host_radar
    }
}
