//! Host combat pass. Named domain modules execute synchronously in the
//! original attacker order; they neither schedule another pass nor retain state.
#![allow(unused_imports, non_snake_case)]
use super::super::*;

mod admission;
mod authored_shot;
mod ground_target;

#[cfg(test)]
mod damage_promotion_fx_tests;

/// What a unit attacks this tick.
enum AttackGoal {
    Unit(ObjectId),
    Ground(Vec3),
}

impl GameLogic {
    #[cfg(test)]
    pub(crate) fn update_combat(
        &mut self,
        object_ids: &[ObjectId],
        _dt: f32,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_combat_with_effects(object_ids, _dt, &mut Default::default())
    }

    pub(crate) fn update_combat_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        _dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        for &attacker_id in object_ids {
            match self.prepare_combat_attack_with_effects(attacker_id, effects)? {
                Some(AttackGoal::Unit(target)) => self.engage_target(attacker_id, target, effects)?,
                Some(AttackGoal::Ground(spot)) => self.engage_ground(attacker_id, spot, effects)?,
                None => {}
            }
        }

        self.update_pending_patriot_assists_with_effects(effects);
        // Weapon.ini LaserName residual lifetime / scroll.
        crate::game_logic::host_weapon_laser::update_weapon_lasers(
            &mut self.weapons.weapon_fire.weapon_lasers,
            self.timing.frame,
        );
        Ok(())
    }
}

#[cfg(test)]
mod firing_clock_tests;

#[cfg(test)]
#[path = "combat/selected_weapon_owner_tests.rs"]
mod selected_weapon_owner_tests;

#[cfg(test)]
#[path = "combat/authored_continuous_fire_tests.rs"]
mod authored_continuous_fire_tests;

#[cfg(test)]
#[path = "combat/scud_storm_order_tests.rs"]
mod scud_storm_order_tests;
