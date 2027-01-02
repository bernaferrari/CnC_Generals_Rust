//! Legacy actors are Z-up. The shared simulation owns the Y-up flight,
//! ignition, fuel, target loss and delayed missile retirement rules.

#[cfg(test)]
mod tests;

use generals_sim::combat::projectile_flight::{
    ProjectileFlight, ProjectileFlightState, ProjectileKinematics,
};
use generals_sim::combat::projectile_lifecycle::ProjectileLifecycle;
use generals_sim::time::LOGIC_FRAMES_PER_SECOND;
use glam::Vec3;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Flight {
    rules: ProjectileFlight,
    lifetime: ProjectileLifecycle,
    state: ProjectileFlightState,
    motion: ProjectileKinematics,
    age: u32,
    hold_started: Option<u32>,
}

impl std::fmt::Debug for Flight {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.debug_struct("Flight")
            .field("position", &self.position())
            .field("age", &self.age)
            .field("lifetime", &self.lifetime)
            .field("hold_started", &self.hold_started)
            .finish_non_exhaustive()
    }
}

fn swap_yz(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.z, p.y)
}

impl Flight {

    pub(super) fn position(&self) -> Vec3 {
        swap_yz(self.motion.position)
    }
}
// Sample this world's terrain at map spacing. Bound the walk by the grid
// dimensions even when the target lies outside the map.
