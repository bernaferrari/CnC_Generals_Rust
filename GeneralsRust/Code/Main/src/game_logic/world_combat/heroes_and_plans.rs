//! Host combat `impl GameLogic` — `heroes_and_plans`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
//!
//! Submodules under `heroes_and_plans/` own cohesive parts of this domain:
//! - `angry_mob`: Angry Mob rock/molotov DumbProjectile flight and impact damage.
//! - `battle_plans`: Strategy Center battle plan bonuses, door transitions, and turret idle-scan.
//! - `cleanup_area`: Cleanup Area hazard-clearing orders and CleanupStreamProjectile flight.
//! - `frenzy_and_repair`: Frenzy weapon-bonus and Emergency Repair radial ally superweapons.
//! - `sabotage_and_parachute`: Sabotage crate effects and mid-air eject parachute free-fall damage.
#![allow(unused_imports, non_snake_case)]

mod angry_mob;
mod battle_plans;
mod cleanup_area;
mod frenzy_and_repair;
mod sabotage_and_parachute;

use super::super::*;

impl GameLogic {
    #[cfg(test)]
    /// Host Emergency Repair residual registry (activate + honesty).
    pub fn emergency_repairs(
        &self,
    ) -> &crate::game_logic::host_emergency_repair::HostEmergencyRepairRegistry {
        &self.special_ops.tactical_powers.emergency_repairs
    }

    #[cfg(test)]
    /// Host Cleanup Area residual registry (activate + honesty).
    pub fn cleanup_areas(&self) -> &crate::game_logic::host_cleanup_area::HostCleanupAreaRegistry {
        &self.special_ops.tactical_powers.cleanup_areas
    }

    #[cfg(test)]
    /// Host GPS Scrambler residual registry (activate + honesty).
    pub fn gps_scramblers(
        &self,
    ) -> &crate::game_logic::host_gps_scrambler::HostGpsScramblerRegistry {
        &self.special_ops.tactical_powers.gps_scramblers
    }
}
