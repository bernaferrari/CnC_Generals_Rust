//! Missile launch kinematics decisions from MissileAIUpdate.cpp.
//!
//! The simulation owns the orientation, initial-velocity selection, motive-force
//! admission, and locomotor-cap arithmetic. Receiving hosts supply object and
//! content facts, then execute the returned pose/velocity/force/limit effects.

use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

use crate::time::{LOGIC_FRAME_TIMESTEP, LOGIC_FRAMES_PER_SECOND};

use super::missile_motion::MissileMotion;

/// C++ MissileAIUpdate's BIGNUM initial acceleration cap
/// (MissileAIUpdate.cpp:29, 110), in C++ dist/frame².
const MISSILE_DEFAULT_MAX_ACCEL_CAP_PER_FRAME2: f32 = 99999.0;

/// Host-normalized locomotor limits sampled after the receiving binding is
/// installed. Speeds are dist/sec; accelerations are dist/sec².
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MissileLaunchLocomotorFacts {
    pub max_speed_per_second: f32,
    pub max_speed_damaged_per_second: f32,
    pub acceleration_per_second2: f32,
    pub acceleration_damaged_per_second2: f32,
}

/// Facts needed for one launch decision. The target position must be the raw
/// `projectileDestination`/original target position, not an AI MoveTo goal that
/// AIMoveToState::onEnter has already height-lifted (Weapon.cpp:952;
/// MissileAIUpdate.cpp:213-245, 251-269).
#[derive(Debug, Clone, Copy)]
pub struct MissileLaunchFacts {
    pub transform: Mat4,
    pub target_position: Vec3,
    /// Velocity transferred by PhysicsBehavior::transferVelocityTo on the
    /// ordinary Weapon.cpp projectile path.
    pub launcher_velocity_per_second: Vec3,
    /// Delivery payload inheritance, in dist/logic-frame. Its presence selects
    /// a motive force instead of the ordinary launcher velocity transfer.
    pub inherited_velocity_per_frame: Option<Vec3>,
    /// MissileAIUpdate InitialVelocity, normalized to host dist/sec.
    pub authored_initial_velocity_per_second: f32,
    pub use_weapon_speed: bool,
    /// WeaponTemplate WeaponSpeed, normalized to host dist/sec.
    pub weapon_speed_per_second: f32,
    pub has_physics: bool,
    pub mass: f32,
    pub gravity: f32,
    pub distance_before_turning: f32,
    pub distance_before_diving: f32,
    pub locomotor: MissileLaunchLocomotorFacts,
}

/// Launch effects selected by the simulation. `starting_velocity == None` is
/// meaningful: the inherited-force path leaves the receiving object's existing
/// velocity alone, matching the current delivery adapter boundary.
#[derive(Debug, Clone)]
pub struct MissileLaunchPlan {
    pub pose: Mat4,
    pub direction: Vec3,
    pub motion: MissileMotion,
    pub locomotor: MissileLaunchLocomotorFacts,
    pub starting_velocity: Option<Vec3>,
    pub inherited_motive_force: Option<Vec3>,
    pub initial_motive_force: Option<Vec3>,
}

/// Build the complete launch kinematics plan.
///
/// C++ order is: choose initial velocity and locomotor caps, compute launch
/// direction from the raw victim position, apply the positive authored initial
/// force only when a PhysicsBehavior exists, then orient the projectile
/// (MissileAIUpdate.cpp:198-245). Locomotor setters are caps: the effective
/// speed/acceleration is the lesser of the authored locomotor template value
/// and the cap (Locomotor.cpp:768-817), not an unconditional assignment.
pub fn missile_launch_plan(facts: MissileLaunchFacts) -> Option<MissileLaunchPlan> {
    let pose = MissileMotion::launch_pose(facts.transform, facts.target_position)?;
    let direction = pose.x_axis.truncate().normalize_or_zero();
    if direction == Vec3::ZERO {
        return None;
    }

    let initial_speed = if facts.use_weapon_speed {
        facts.weapon_speed_per_second
    } else {
        facts.authored_initial_velocity_per_second
    };
    let initial_motive_force = (facts.has_physics && initial_speed > 0.0)
        .then(|| direction * (facts.mass * initial_speed));

    let inherited_motive_force = facts
        .inherited_velocity_per_frame
        .map(|distance_per_frame| distance_per_frame / LOGIC_FRAME_TIMESTEP * facts.mass);
    let starting_velocity = facts
        .inherited_velocity_per_frame
        .is_none()
        .then_some(facts.launcher_velocity_per_second);

    // C++ stores these caps in dist/frame or dist/frame². Host movement values
    // are normalized to seconds, so the acceleration conversion is FPS² while
    // the speed conversion is FPS; both cancel down to the expressions below.
    let acceleration_cap = if facts.use_weapon_speed {
        facts.weapon_speed_per_second * LOGIC_FRAMES_PER_SECOND
    } else {
        MISSILE_DEFAULT_MAX_ACCEL_CAP_PER_FRAME2 * LOGIC_FRAMES_PER_SECOND * LOGIC_FRAMES_PER_SECOND
    };
    let mut locomotor = facts.locomotor;
    locomotor.acceleration_per_second2 = locomotor.acceleration_per_second2.min(acceleration_cap);
    locomotor.acceleration_damaged_per_second2 = locomotor
        .acceleration_damaged_per_second2
        .min(acceleration_cap);
    if facts.use_weapon_speed {
        locomotor.max_speed_per_second = locomotor
            .max_speed_per_second
            .min(facts.weapon_speed_per_second);
        locomotor.max_speed_damaged_per_second = locomotor
            .max_speed_damaged_per_second
            .min(facts.weapon_speed_per_second);
    }

    let position = facts.transform.w_axis.truncate();
    Some(MissileLaunchPlan {
        pose,
        direction,
        motion: MissileMotion::new(
            facts.gravity,
            facts.distance_before_turning,
            position,
            facts.distance_before_diving,
        ),
        locomotor,
        starting_velocity,
        inherited_motive_force,
        initial_motive_force,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locomotor() -> MissileLaunchLocomotorFacts {
        MissileLaunchLocomotorFacts {
            max_speed_per_second: 100.0,
            max_speed_damaged_per_second: 80.0,
            acceleration_per_second2: 900.0,
            acceleration_damaged_per_second2: 600.0,
        }
    }

    fn facts(target: Vec3) -> MissileLaunchFacts {
        MissileLaunchFacts {
            transform: Mat4::from_translation(Vec3::new(0.0, 10.0, 0.0)),
            target_position: target,
            launcher_velocity_per_second: Vec3::new(3.0, 1.0, -2.0),
            inherited_velocity_per_frame: None,
            authored_initial_velocity_per_second: 60.0,
            use_weapon_speed: false,
            weapon_speed_per_second: 300.0,
            has_physics: true,
            mass: 2.0,
            gravity: -1.0,
            distance_before_turning: 25.0,
            distance_before_diving: 40.0,
            locomotor: locomotor(),
        }
    }

    #[test]
    fn launch_direction_uses_raw_target_height_not_lifted_goal() {
        let raw = Vec3::new(180.0, 20.0, 0.0);
        let lifted = raw + 8.0 * Vec3::Y;
        let plan = missile_launch_plan(facts(raw)).unwrap();
        let xy = 180.0_f32;
        let expected = Vec3::new(1.0, 2.0 * 10.0 / xy, 0.0).normalize();
        let lifted_direction = Vec3::new(1.0, 2.0 * (lifted.y - 10.0) / xy, 0.0).normalize();
        assert!((plan.direction - expected).length() < 1.0e-5);
        assert!((plan.direction - lifted_direction).length() > 0.05);
        assert!((plan.pose.x_axis.truncate().normalize() - expected).length() < 1.0e-5);
    }

    #[test]
    fn authored_initial_velocity_requires_physics_and_positive_speed() {
        let plan = missile_launch_plan(facts(Vec3::new(30.0, 10.0, 0.0))).unwrap();
        assert_eq!(plan.initial_motive_force, Some(Vec3::X * 120.0));

        let mut no_physics = facts(Vec3::new(30.0, 10.0, 0.0));
        no_physics.has_physics = false;
        assert_eq!(
            missile_launch_plan(no_physics)
                .unwrap()
                .initial_motive_force,
            None
        );

        let mut stopped = facts(Vec3::new(30.0, 10.0, 0.0));
        stopped.authored_initial_velocity_per_second = 0.0;
        assert_eq!(
            missile_launch_plan(stopped).unwrap().initial_motive_force,
            None
        );
    }

    #[test]
    fn weapon_speed_selects_initial_force_and_caps_without_assignment() {
        let mut input = facts(Vec3::new(30.0, 10.0, 0.0));
        input.use_weapon_speed = true;
        input.weapon_speed_per_second = 300.0;
        input.locomotor.max_speed_per_second = 100.0;
        input.locomotor.max_speed_damaged_per_second = 90.0;
        input.locomotor.acceleration_per_second2 = 12_000.0;
        input.locomotor.acceleration_damaged_per_second2 = 11_000.0;
        let plan = missile_launch_plan(input).unwrap();
        assert_eq!(plan.initial_motive_force, Some(Vec3::X * 600.0));
        // Locomotor.cpp:768-817 treats the setter as a cap. Speed remains at
        // the lower locomotor template value; acceleration converts the
        // dist/frame WeaponSpeed cap to dist/sec² (300 * 30).
        assert_eq!(plan.locomotor.max_speed_per_second, 100.0);
        assert_eq!(plan.locomotor.max_speed_damaged_per_second, 90.0);
        assert_eq!(plan.locomotor.acceleration_per_second2, 9_000.0);
        assert_eq!(plan.locomotor.acceleration_damaged_per_second2, 9_000.0);
    }

    #[test]
    fn default_acceleration_cap_matches_missile_bignum() {
        let mut input = facts(Vec3::new(30.0, 10.0, 0.0));
        input.locomotor.acceleration_per_second2 = 100_000_000.0;
        input.locomotor.acceleration_damaged_per_second2 = 100_000_000.0;
        let plan = missile_launch_plan(input).unwrap();
        let expected = 99999.0 * 30.0 * 30.0;
        assert_eq!(plan.locomotor.acceleration_per_second2, expected);
        assert_eq!(plan.locomotor.acceleration_damaged_per_second2, expected);
    }

    #[test]
    fn ordinary_launch_transfers_velocity_but_inheritance_uses_motive_force() {
        let ordinary = missile_launch_plan(facts(Vec3::new(30.0, 10.0, 0.0))).unwrap();
        assert_eq!(ordinary.starting_velocity, Some(Vec3::new(3.0, 1.0, -2.0)));
        assert_eq!(ordinary.inherited_motive_force, None);

        let mut inherited = facts(Vec3::new(30.0, 10.0, 0.0));
        inherited.inherited_velocity_per_frame = Some(Vec3::new(1.0, 0.0, 2.0));
        let plan = missile_launch_plan(inherited).unwrap();
        assert_eq!(plan.starting_velocity, None);
        let inherited_force = plan.inherited_motive_force.unwrap();
        assert!((inherited_force - Vec3::new(60.0, 0.0, 120.0)).length() < 1.0e-4);
        // MissileAI's authored InitialVelocity force remains a separate force
        // after delivery inheritance.
        assert_eq!(plan.initial_motive_force, Some(Vec3::X * 120.0));
    }
}
