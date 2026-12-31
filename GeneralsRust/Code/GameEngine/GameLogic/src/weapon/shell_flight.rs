//! Legacy actors are Z-up. The shared simulation owns the Y-up flight,
//! ignition, fuel, target loss and delayed missile retirement rules.

mod profile;
#[cfg(test)]
mod tests;

use super::WeaponTemplate;
use crate::object::ObjectError;
use crate::system::engine_stores::WorldServices;
use generals_sim::combat::projectile_flight::{
    MissileIgnition, ProjectileFlight, ProjectileFlightState, ProjectileKinematics, ProjectileStep,
    VirtualFlightStep, adjust_flight_path_end, missile_fuel_expired,
};
use generals_sim::combat::projectile_lifecycle::ProjectileLifecycle;
use generals_sim::terrain::{MAP_XY_FACTOR, TerrainHeightMap};
use generals_sim::time::{LOGIC_FRAME_TIMESTEP, LOGIC_FRAMES_PER_SECOND};
use generals_sim::weapon::{WeaponSpeedScalingFacts, center_distance_2d, scaled_weapon_speed};
use glam::Vec3;
use profile::Profile;

#[derive(Debug, PartialEq)]
pub(super) enum Step {
    Flying,
    Detonate { point: Vec3, retain: bool },
    Retire,
}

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

    pub(super) fn launch(
        world: &WorldServices,
        rule: &WeaponTemplate,
        from: Vec3,
        to: Vec3,
    ) -> Result<Self, ObjectError> {
        if !from.distance_squared(to).is_finite() {
            return Err(ObjectError::TargetInvalid);
        }
        let Profile {
            flight,
            lifetime,
            initial_speed,
        } = Profile::resolve(world, rule)?;
        let speed = scaled_weapon_speed(WeaponSpeedScalingFacts {
            weapon_speed: rule.weapon_speed,
            min_weapon_speed: rule.min_weapon_speed,
            scale_weapon_speed: rule.is_scale_weapon_speed,
            unmodified_attack_range: rule.attack_range,
            authored_minimum_attack_range: rule.minimum_attack_range,
            center_range: center_distance_2d((from.x, from.y), (to.x, to.y)),
        });
        let speed = if generals_sim::combat::is_instant_weapon_speed(speed) && initial_speed > 0.0 {
            initial_speed
        } else {
            speed
        };
        let per_second = speed * LOGIC_FRAMES_PER_SECOND;
        if !per_second.is_finite() || per_second <= 0.0 || !initial_speed.is_finite() {
            return Err(ObjectError::WeaponFireFailed(
                "invalid projectile speed".into(),
            ));
        }
        let start = swap_yz(from);
        let end = swap_yz(to);
        let mut state = ProjectileFlightState::default();
        if let ProjectileFlight::Dumb(shell) = &flight {
            let terrain = world
                .terrain()
                .try_read()
                .map_err(|_| ObjectError::InvalidState)?;
            let high = terrain_high(terrain.height_map(), from, to);
            // Sim builds one Vec3 per step. Reject pathological authored speeds
            // before the underlying C++-style signed segment count can overflow.
            let bound = from.distance(to) * 3.0
                + 2.0
                    * (shell.first_height.abs()
                        + shell.second_height.abs()
                        + (high - from.z).abs()
                        + (high - to.z).abs());
            let steps = bound / speed;
            if !steps.is_finite() || steps >= i32::MAX as f32 {
                return Err(ObjectError::WeaponFireFailed(
                    "invalid shell path length".into(),
                ));
            }
            state.bind(Some(&flight), start, end, per_second, |_, _| Some(high));
            // Launch publishes sample zero. The next callback visits the
            // second sample, or exhausts a one-frame path.
            state.step = state.path.len().min(1);
        } else {
            state.bind(Some(&flight), start, end, per_second, |_, _| None);
        }
        Ok(Self {
            rules: flight,
            lifetime,
            state,
            motion: ProjectileKinematics {
                position: start,
                velocity: (end - start).normalize_or_zero()
                    * (initial_speed * LOGIC_FRAMES_PER_SECOND),
                goal: end,
                speed: per_second,
                homing: false,
            },
            age: 0,
            hold_started: None,
        })
    }

    pub(super) fn set_object_goal(&mut self) {
        self.motion.homing = self.lifetime.follows_target();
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

    pub(super) fn advance(
        &mut self,
        world: &WorldServices,
        target: Option<Vec3>,
    ) -> Result<Step, ObjectError> {
        let target = target.map(swap_yz);
        if target.is_some_and(|p| !p.is_finite()) {
            return Err(ObjectError::TargetInvalid);
        }
        let age = self.age.saturating_add(1);
        // Take any fallible terrain borrow before advancing this callback.
        if let ProjectileFlight::Dumb(shell) = &self.rules
            && shell.flight_path_adjust_per_frame > 0.0
            && self.state.step < self.state.path.len()
            && let Some(goal) = target
        {
            let terrain = world
                .terrain()
                .try_read()
                .map_err(|_| ObjectError::InvalidState)?;
            adjust_flight_path_end(&mut self.state, shell, goal, |a, b| {
                Some(terrain_high(terrain.height_map(), swap_yz(a), swap_yz(b)))
            });
        }
        self.age = age;
        let was_armed = self.state.missile_armed;
        match self.state.ignition(Some(&self.rules), age) {
            MissileIgnition::Waiting => {
                self.motion.position += self.motion.velocity * LOGIC_FRAME_TIMESTEP;
                return Ok(Step::Flying);
            }
            MissileIgnition::Ignite(_) => {
                self.state.arm();
                self.motion.velocity = (self.motion.goal - self.motion.position)
                    .normalize_or_zero()
                    * self.motion.speed;
            }
            MissileIgnition::Ready => {
                let lost = self.motion.homing && target.is_none();
                match self.state.lifecycle_step(
                    Some(self.lifetime),
                    Some(&self.rules),
                    age,
                    &mut self.hold_started,
                    lost,
                ) {
                    ProjectileStep::Remove => return Ok(Step::Retire),
                    ProjectileStep::Hold => return Ok(Step::Flying),
                    ProjectileStep::Detonate { retain_actor, .. } => {
                        return Ok(Step::Detonate {
                            point: self.position(),
                            retain: retain_actor,
                        });
                    }
                    ProjectileStep::Alive => {}
                }
            }
        }
        if self.motion.homing
            && let Some(goal) = target
        {
            self.motion.goal = goal;
        }
        let start = self.motion.position;
        if missile_fuel_expired(Some(self.lifetime), Some(&self.rules), age) {
            // No-fuel detonation is handled above. An unpowered missile coasts.
            self.motion.position += self.motion.velocity * LOGIC_FRAME_TIMESTEP;
        } else {
            let result = self.state.advance_virtual(
                Some(&self.rules),
                &mut self.motion,
                LOGIC_FRAME_TIMESTEP,
                was_armed,
                target,
            );
            match result {
                VirtualFlightStep::PathExhausted => {
                    // A single-sample curve has no endpoint sample.
                    if self.state.path.len() == 1 {
                        self.motion.position = self.state.path_end;
                    }
                    return Ok(Step::Detonate {
                        point: self.position(),
                        retain: false,
                    });
                }
                VirtualFlightStep::MissileAtGoal => return Ok(self.detonate()),
                VirtualFlightStep::Advanced => {}
            }
        }
        // Virtual missile flight has no physics actor to issue the collision
        // callback. Catch a goal crossed between samples, including lock = 0.
        if matches!(self.rules, ProjectileFlight::Missile(_)) {
            let travel = self.motion.position - start;
            let delta = self.motion.goal - start;
            let fraction = (delta.dot(travel) / travel.length_squared()).clamp(0.0, 1.0);
            if delta == Vec3::ZERO || (delta - travel * fraction).length_squared() < 1e-6 {
                self.motion.position = self.motion.goal;
                return Ok(self.detonate());
            }
        }
        Ok(Step::Flying)
    }

    pub(super) fn intercept(&mut self, point: Vec3) -> Step {
        self.motion.position = swap_yz(point);
        self.detonate()
    }

    fn detonate(&mut self) -> Step {
        let retain = self.state.retain_detonated_missile(
            Some(self.lifetime),
            self.age,
            &mut self.hold_started,
        );
        Step::Detonate {
            point: self.position(),
            retain,
        }
    }
}
// Sample this world's terrain at map spacing. Bound the walk by the grid
// dimensions even when the target lies outside the map.
fn terrain_high(map: &TerrainHeightMap, from: Vec3, to: Vec3) -> f32 {
    let baseline = from.z.max(to.z);
    if !map.has_height_map() || map.vertical_range().1 <= baseline {
        return baseline;
    }
    let (width, height) = map.extents();
    let span = (to - from).truncate().abs().max_element();
    let steps = ((span / MAP_XY_FACTOR).ceil() as i32).clamp(1, width.max(height));
    (0..=steps).fold(baseline, |high, step| {
        let p = from.lerp(to, step as f32 / steps as f32);
        high.max(map.get_ground_height(p.x, p.y, None))
    })
}
