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

// Sample this world's terrain at map spacing. Bound the walk by the grid
// dimensions even when the target lies outside the map.
