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
    pub(super) fn validate_saved(&self, has_payload: bool) -> Result<(), String> {
        generals_sim::combat::projectile_arena::validate_flight(&self.state, Some(&self.rules))
            .map_err(|error| error.to_string())?;
        let motion = &self.motion;
        if !motion.speed.is_finite()
            || motion.speed <= 0.0
            || [motion.position, motion.velocity, motion.goal]
                .iter()
                .any(|v| !v.length_squared().is_finite())
            || self.hold_started.is_some_and(|start| start > self.age)
            || (!has_payload && self.hold_started.is_none())
            || (motion.homing && !self.lifetime.follows_target())
        {
            return Err("invalid saved projectile motion or lifetime".into());
        }
        match (&self.rules, self.lifetime) {
            (ProjectileFlight::Dumb(_), ProjectileLifecycle::DumbProjectile { .. })
                if !self.state.path.is_empty() && self.hold_started.is_none() =>
            {
                Ok(())
            }
            (ProjectileFlight::Missile(_), ProjectileLifecycle::Missile { .. })
                if self.state.path.is_empty() =>
            {
                Ok(())
            }
            _ => Err("saved projectile behavior disagrees with its trajectory".into()),
        }
    }

    /// Renderer and Sim both use Y-up coordinates and seconds.
    pub(super) fn presentation(&self) -> (&ProjectileKinematics, f32, f32) {
        (
            &self.motion,
            self.age as f32 / LOGIC_FRAMES_PER_SECOND,
            self.lifetime.lifetime_seconds(),
        )
    }

    pub(super) fn position(&self) -> Vec3 {
        swap_yz(self.motion.position)
    }
}
// Sample this world's terrain at map spacing. Bound the walk by the grid
// dimensions even when the target lies outside the map.
