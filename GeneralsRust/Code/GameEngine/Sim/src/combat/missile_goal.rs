//! Missile MoveTo goal-position resolution from AIStates.cpp.
//!
//! The simulation owns the goal arithmetic; receiving hosts supply immutable
//! object facts and store the resulting goal on their projectile representation.

use glam::Vec3;

/// C++ MissileAIUpdate's coordinate-shot approach lift
/// (MissileAIUpdate.cpp:186, 266-269).
pub const MISSILE_APPROACH_HEIGHT: f32 = 10.0;

/// Initial state-machine goal position for a missile coordinate shot.
///
/// C++ stores the raw victim position in `m_originalTargetPos`, but enters
/// MoveToPosition at victim + APPROACH_HEIGHT when a positive lock distance is
/// authored (MissileAIUpdate.cpp:263-269). The returned value is the machine
/// goal (`StateMachine::getGoalPosition`), not the MoveTo state's adjusted
/// movement goal.
pub fn missile_initial_coordinate_machine_goal(target_position: Vec3, lock_distance: f32) -> Vec3 {
    if lock_distance > 0.0 {
        target_position + Vec3::Y * MISSILE_APPROACH_HEIGHT
    } else {
        target_position
    }
}

/// AIMoveToState::update for a projectile with no goal object
/// (AIStates.cpp:2101-2110). The machine goal is re-read every frame; a
/// positive missile-relative height delta is added once to that machine goal.
/// Keeping the machine goal separate is essential: feeding this adjusted value
/// back as the next frame's input would incorrectly compound the lift.
pub fn missile_goal_coordinate_update(machine_goal: Vec3, missile_position: Vec3) -> Vec3 {
    let mut goal = machine_goal;
    let z_delta = goal.y - missile_position.y;
    if z_delta > 0.0 {
        goal.y += z_delta;
    }
    goal
}

/// Host-sampled target-object facts for one missile goal refresh.
///
/// Directions are the object transform's normalized X vector in the host's
/// Y-up coordinates. Speed magnitudes are C++ physics units per logic frame;
/// the 5.0 minimum-speed clamp in AIMoveToState::update is unit-sensitive.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MissileGoalObjectFacts {
    pub position: Vec3,
    pub max_height_above_position: f32,
    pub velocity_magnitude: f32,
    pub direction: Vec3,
    pub has_physics: bool,
    pub immobile: bool,
}

/// Host-sampled missile facts at the same callback boundary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MissileGoalOwnerFacts {
    pub position: Vec3,
    pub velocity_magnitude: f32,
    pub has_physics: bool,
}

/// AIMoveToState::onEnter for a projectile with a goal object
/// (AIStates.cpp:2022-2030). C++ first adds half the target's maximum height,
/// then adds that half again when the target origin is below the intermediate
/// goal. The second comparison is intentionally against the target position,
/// not against the missile position.
pub fn missile_goal_object_on_enter(target_position: Vec3, max_height_above_position: f32) -> Vec3 {
    let mut goal = target_position;
    let half_height = max_height_above_position * 0.5;
    goal.y += half_height;
    if target_position.y < goal.y {
        goal.y += half_height;
    }
    goal
}

/// AIMoveToState::update for a projectile with a goal object
/// (AIStates.cpp:2067-2100). The height lift is resolved before target lead,
/// and the lead calculation uses the lifted delta. C++ only leads non-immobile
/// targets when both objects have physics, and clamps the missile denominator
/// to at least 5.0 to avoid division by zero.
pub fn missile_goal_object_update(
    missile: MissileGoalOwnerFacts,
    target: MissileGoalObjectFacts,
) -> Vec3 {
    let mut goal = target.position;
    let half_height = target.max_height_above_position * 0.5;
    goal.y += half_height;
    let z_delta = goal.y - missile.position.y;
    if z_delta > 0.0 {
        goal.y += z_delta;
    }

    if missile.has_physics && target.has_physics && !target.immobile {
        let delta = goal - missile.position;
        let missile_speed = if missile.velocity_magnitude < 5.0 {
            5.0
        } else {
            missile.velocity_magnitude
        };
        let lead_distance = (0.5 * delta.length()) * target.velocity_magnitude / missile_speed;
        goal += target.direction * lead_distance;
    }
    goal
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(position: Vec3, speed: f32) -> MissileGoalOwnerFacts {
        MissileGoalOwnerFacts {
            position,
            velocity_magnitude: speed,
            has_physics: true,
        }
    }

    fn target(position: Vec3, height: f32) -> MissileGoalObjectFacts {
        MissileGoalObjectFacts {
            position,
            max_height_above_position: height,
            velocity_magnitude: 0.0,
            direction: Vec3::X,
            has_physics: true,
            immobile: false,
        }
    }

    #[test]
    fn coordinate_machine_goal_lift_is_approach_height_only_for_positive_lock() {
        let target = Vec3::new(10.0, 2.0, 20.0);
        assert_eq!(
            missile_initial_coordinate_machine_goal(target, 75.0),
            Vec3::new(10.0, 12.0, 20.0)
        );
        assert_eq!(missile_initial_coordinate_machine_goal(target, 0.0), target);
        assert_eq!(
            missile_initial_coordinate_machine_goal(target, -1.0),
            target
        );
    }

    #[test]
    fn coordinate_update_adds_positive_height_delta_once_without_compounding() {
        let machine = Vec3::new(10.0, 12.0, 20.0);
        let missile = Vec3::new(0.0, 4.0, 20.0);
        // Machine height 12 minus missile height 4 is added once: 12 + 8.
        assert_eq!(
            missile_goal_coordinate_update(machine, missile),
            Vec3::new(10.0, 20.0, 20.0)
        );
        // Re-reading the same machine goal on the next frame does not compound
        // the prior adjusted movement goal.
        assert_eq!(
            missile_goal_coordinate_update(machine, missile),
            Vec3::new(10.0, 20.0, 20.0)
        );
    }

    #[test]
    fn coordinate_update_leaves_level_and_downhill_goals_unchanged() {
        let machine = Vec3::new(10.0, 12.0, 20.0);
        for missile_height in [12.0, 20.0] {
            assert_eq!(
                missile_goal_coordinate_update(machine, Vec3::new(0.0, missile_height, 20.0)),
                machine
            );
        }
    }

    #[test]
    fn enter_height_compares_the_target_origin_not_the_missile() {
        // Cylinder height 8 => half-height 4. A ground-origin target receives
        // both additions regardless of how high the missile already is.
        assert_eq!(
            missile_goal_object_on_enter(Vec3::new(10.0, 0.0, 20.0), 8.0),
            Vec3::new(10.0, 8.0, 20.0)
        );
    }

    #[test]
    fn update_height_uses_current_missile_altitude() {
        // At a high missile altitude the lifted target remains target+half.
        assert_eq!(
            missile_goal_object_update(
                owner(Vec3::new(0.0, 30.0, 0.0), 0.0),
                target(Vec3::new(10.0, 0.0, 20.0), 8.0),
            ),
            Vec3::new(10.0, 4.0, 20.0)
        );
        // At the target's altitude the positive zDelta is added once more.
        assert_eq!(
            missile_goal_object_update(
                owner(Vec3::new(0.0, 0.0, 0.0), 0.0),
                target(Vec3::new(10.0, 0.0, 20.0), 8.0),
            ),
            Vec3::new(10.0, 8.0, 20.0)
        );
    }

    #[test]
    fn moving_non_immobile_target_is_led_after_height_resolution() {
        let mut victim = target(Vec3::new(100.0, 0.0, 0.0), 0.0);
        victim.velocity_magnitude = 30.0;
        victim.direction = Vec3::new(0.0, 0.0, 1.0);
        let goal = missile_goal_object_update(owner(Vec3::new(0.0, 0.0, 0.0), 30.0), victim);
        assert_eq!(goal, Vec3::new(100.0, 0.0, 50.0));
    }

    #[test]
    fn lead_requires_physics_and_a_mobile_target() {
        for (missile_physics, target_physics, immobile) in [
            (false, true, false),
            (true, false, false),
            (true, true, true),
        ] {
            let mut victim = target(Vec3::new(100.0, 0.0, 0.0), 0.0);
            victim.velocity_magnitude = 30.0;
            victim.direction = Vec3::Z;
            victim.has_physics = target_physics;
            victim.immobile = immobile;
            let mut missile = owner(Vec3::ZERO, 30.0);
            missile.has_physics = missile_physics;
            assert_eq!(
                missile_goal_object_update(missile, victim),
                victim.position,
                "{missile_physics} {target_physics} {immobile}"
            );
        }
    }
}
