//! Locomotor movement decision arithmetic owned by the simulation.
//!
//! C++ authority: `AIUpdateInterface::needToRotate` and `doLocomotor`
//! (AIUpdate.cpp:1380-1403, 2116-2217), plus the shared move-towards-position
//! distance correction, braking cheat, wheeled turn floor, and legs wander in
//! Locomotor.cpp:647-649, 980-992, 1092-1138, and 1283-1286. Hosts supply the
//! current object/path facts and execute object mutation, physics, audio, path
//! storage, terrain lookup, and presentation effects.

use generals_game_domain::math::PortableMath as _;
use crate::pathfinding::PATHFIND_CELL_SIZE_F;
use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// AIUpdate's stored NONE-goal destination in Y-up coordinates.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FinalPosition {
    target: Vec3,
    pending: bool,
}

impl FinalPosition {
    pub fn new(target: Vec3, pending: bool) -> Self {
        Self { target, pending }
    }

    pub fn target(self) -> Vec3 {
        self.target
    }

    pub fn is_pending(self) -> bool {
        self.pending
    }

    pub fn cancel(&mut self) {
        self.pending = false;
    }

    /// AIUpdate.cpp:2236-2264. Advance before maintainCurrentPosition and
    /// retain the resolved destination when the unit snaps into place.
    pub fn advance(
        &mut self,
        current: Vec3,
        on_ground: bool,
        ground_height: impl FnOnce(Vec3) -> f32,
    ) -> Option<Vec3> {
        if !self.pending {
            return None;
        }

        let dx = self.target.x - current.x;
        let dz = self.target.z - current.z;
        let distance_squared = dx * dx + dz * dz;
        const SNAP_DISTANCE_SQUARED: f32 = 0.25;
        let position = if distance_squared < SNAP_DISTANCE_SQUARED {
            self.pending = false;
            self.target
        } else {
            let distance = distance_squared.sqrt().max(1.0);
            let frames = LOGICFRAMES_PER_SECOND as f32;
            let mut position = current;
            position.x += 2.0 * PATHFIND_CELL_SIZE_F * dx / (distance * frames);
            position.z += 2.0 * PATHFIND_CELL_SIZE_F * dz / (distance * frames);
            position
        };

        let height = if on_ground {
            ground_height(position)
        } else {
            current.y
        };
        let position = position.with_y(height);
        if !self.pending {
            self.target = position;
        }
        Some(position)
    }
}

/// C++ `FAST_AS_POSSIBLE` sentinel used by the bump-speed recovery branch.
pub const FAST_AS_POSSIBLE: f32 = 999_999.0;

/// Which fallback arm selected the locomotor in AIUpdate.cpp:833-872.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocomotorSelectionSource {
    /// First authored set member whose surfaces intersect the position mask.
    PositionSurface,
    /// Keep the previous locomotor when the position has no legal member.
    Current,
    /// Newly-created/stuck fallback to the first ground-capable member.
    GroundSurface,
}

/// Locomotor choice with no content lookup or object mutation attached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocomotorSelection {
    pub name: String,
    pub source: LocomotorSelectionSource,
}

fn usable_locomotor_name(name: &str) -> bool {
    !name.is_empty() && !name.eq_ignore_ascii_case("none")
}

/// Select a locomotor from authored template names. The host supplies surface
/// masks lazily through `surfaces_for_name`; this function owns the exact
/// fallback order of `AIUpdateInterface::chooseGoodLocomotorFromCurrentSet`
/// (AIUpdate.cpp:833-872): position surfaces, then previous locomotor, then
/// GROUND. The callback is invoked only at the same points as the original
/// ordered scans, never for members after a successful position selection.
pub fn select_good_locomotor_name<F>(
    locomotor_names: &[String],
    acceptable_surfaces: u32,
    current_name: Option<&str>,
    ground_surface: u32,
    mut surfaces_for_name: F,
) -> Option<LocomotorSelection>
where
    F: FnMut(&str) -> Option<u32>,
{
    for raw_name in locomotor_names {
        let name = raw_name.trim();
        if !usable_locomotor_name(name) {
            continue;
        }
        let Some(surfaces) = surfaces_for_name(name) else {
            continue;
        };
        if (surfaces & acceptable_surfaces) != 0 {
            return Some(LocomotorSelection {
                name: name.to_string(),
                source: LocomotorSelectionSource::PositionSurface,
            });
        }
    }
    if let Some(current) = current_name.filter(|name| !name.is_empty()) {
        return Some(LocomotorSelection {
            name: current.to_string(),
            source: LocomotorSelectionSource::Current,
        });
    }
    for raw_name in locomotor_names {
        let name = raw_name.trim();
        if !usable_locomotor_name(name) {
            continue;
        }
        let Some(surfaces) = surfaces_for_name(name) else {
            continue;
        };
        if (surfaces & ground_surface) != 0 {
            return Some(LocomotorSelection {
                name: name.to_string(),
                source: LocomotorSelectionSource::GroundSurface,
            });
        }
    }
    None
}

/// Result of AIUpdate.cpp:2116-2125 blocked-frame bookkeeping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockedFramesDecision {
    pub blocked_frames: u32,
    /// C++ always clears `m_isBlocked` after sampling it.
    pub clear_blocked: bool,
}

/// Advance the blocked-frame counter without deciding any movement effect.
pub fn evaluate_blocked_frames(is_blocked: bool, previous_frames: u32) -> BlockedFramesDecision {
    BlockedFramesDecision {
        blocked_frames: if is_blocked {
            previous_frames.saturating_add(1)
        } else {
            0
        },
        clear_blocked: true,
    }
}

/// Inputs to the POSITION_ON_PATH desired-speed/bump-cap decision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockedSpeedFacts {
    /// Desired speed after the caller's max-speed/desired-speed selection.
    pub speed: f32,
    /// AIGroup/formation scalar in the inclusive range `[0, 1]` after clamping.
    pub group_speed_factor: f32,
    pub blocked_frames: u32,
    pub cur_max_blocked_speed: f32,
    pub bump_speed_limit: f32,
}

/// Speed selected for the locomotor plus the mutable bump-limit continuation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockedSpeedDecision {
    pub group_scaled_speed: f32,
    pub speed: f32,
    pub bump_speed_limit: f32,
    pub blocked_cap_applied: bool,
    /// AIUpdate.cpp:2208: the non-cap branch clears the blocked out-parameter.
    pub clear_blocked_out_parameter: bool,
}

/// Evaluate AIUpdate.cpp:2192-2217. The first formation/group scalar is kept
/// with the decision because Main already composes it at this same boundary;
/// the cap and recovery arithmetic are exact C++ ordering.
pub fn evaluate_do_locomotor_blocked_speed(facts: BlockedSpeedFacts) -> BlockedSpeedDecision {
    let mut speed = facts.speed * facts.group_speed_factor.clamp(0.0, 1.0);
    let group_scaled_speed = speed;
    let mut bump_speed_limit = facts.bump_speed_limit;
    let blocked = facts.blocked_frames > 0;
    let mut blocked_cap_applied = false;
    let mut clear_blocked_out_parameter = false;
    if blocked && speed > facts.cur_max_blocked_speed {
        blocked_cap_applied = true;
        speed = facts.cur_max_blocked_speed;
        if bump_speed_limit > speed {
            bump_speed_limit = speed;
        }
        bump_speed_limit *= 0.95;
        speed = bump_speed_limit;
    } else {
        clear_blocked_out_parameter = true;
        if bump_speed_limit < FAST_AS_POSSIBLE {
            if bump_speed_limit < speed * 0.2 {
                bump_speed_limit = speed * 0.2;
            }
            bump_speed_limit *= 1.05;
        }
        if speed > bump_speed_limit {
            speed = bump_speed_limit;
        }
    }
    BlockedSpeedDecision {
        group_scaled_speed,
        speed: speed.max(0.0),
        bump_speed_limit,
        blocked_cap_applied,
        clear_blocked_out_parameter,
    }
}

fn normalized_delta(delta: f32) -> f32 {
    let mut delta = delta;
    while delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    }
    while delta < -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    delta
}

/// AIUpdate.cpp:1380-1403. Hosts pass the current path/goal point as the
/// target fact; wander and waiting-for-path short-circuit in C++ order. The
/// host coordinate system uses x/z as the horizontal plane, so the same
/// heading convention as the shipped Main adapter is preserved here.
pub fn evaluate_need_to_rotate(
    waiting_for_path: bool,
    wander_width_factor: f32,
    current_position: Vec3,
    target_position: Option<Vec3>,
    orientation: f32,
) -> bool {
    if waiting_for_path {
        return true;
    }
    if wander_width_factor > 0.0 {
        return false;
    }
    let Some(target) = target_position else {
        return false;
    };
    let dx = target.x - current_position.x;
    let dz = target.z - current_position.z;
    if dx * dx + dz * dz < 1.0e-6 {
        return false;
    }
    let desired = (-dz).p_atan2(dx);
    normalized_delta(desired - orientation).abs() > std::f32::consts::PI / 30.0
}

/// Distance correction selected by Locomotor.cpp:980-992.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OnPathDistanceDecision {
    pub distance: f32,
    pub latch_braking: bool,
}

/// If the direct horizontal distance exceeds remaining path distance, C++
/// raises the path distance and non-projectiles latch IS_BRAKING beyond 2x.
pub fn evaluate_on_path_distance(
    dist_2d: f32,
    on_path_dist: f32,
    projectile: bool,
) -> OnPathDistanceDecision {
    if dist_2d > on_path_dist {
        OnPathDistanceDecision {
            distance: dist_2d,
            latch_braking: !projectile && dist_2d > 2.0 * on_path_dist,
        }
    } else {
        OnPathDistanceDecision {
            distance: on_path_dist,
            latch_braking: false,
        }
    }
}

/// Locomotor.cpp:1283-1286 wheeled turning floor. `max_speed` is the current
/// damage-condition maximum; it is not the already-reduced desired speed.
pub fn evaluate_wheeled_turn_speed_floor(min_turn_speed: f32, max_speed: f32) -> f32 {
    min_turn_speed.max(max_speed / 4.0)
}

/// Locomotor.cpp:1092-1138 braking-position cheat. Speeds are host units per
/// second and `dt` is seconds; MIN_VEL remains one path cell per logic frame.
pub fn evaluate_braking_cheat_step(
    current: Vec3,
    target: Vec3,
    dt: f32,
    projectile: bool,
    velocity_magnitude_per_second: f32,
    forward_speed_2d_per_second: f32,
) -> Vec3 {
    let dx = target.x - current.x;
    let dy = target.y - current.y;
    let dz = target.z - current.z;
    let dist = if projectile {
        (dx * dx + dy * dy + dz * dz).sqrt()
    } else {
        (dx * dx + dz * dz).sqrt()
    };
    if dist <= 0.001 {
        return if projectile {
            target
        } else {
            Vec3::new(target.x, current.y, target.z)
        };
    }

    let min_vel = PATHFIND_CELL_SIZE_F / 30.0;
    let per_second = if projectile {
        velocity_magnitude_per_second
    } else {
        forward_speed_2d_per_second.abs()
    };
    let mut vel = per_second * dt.max(0.0);
    if vel < min_vel {
        vel = min_vel;
    }
    if vel > dist {
        vel = dist;
    }
    let inv = 1.0 / dist;
    if projectile {
        Vec3::new(
            current.x + dx * inv * vel,
            current.y + dy * inv * vel,
            current.z + dz * inv * vel,
        )
    } else {
        Vec3::new(
            current.x + dx * inv * vel,
            current.y,
            current.z + dz * inv * vel,
        )
    }
}

/// Mutable wander continuation consumed by Locomotor.cpp:647-649 and advanced
/// by the legs movement update. Hosts store these fields on the object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WanderAngleFacts {
    pub width_factor: f32,
    pub angle_offset: f32,
    pub offset_increment: f32,
    pub offset_increasing: bool,
}

/// Updated wander continuation and the offset to add for this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WanderAngleDecision {
    pub angle_offset: f32,
    pub offset_increment: f32,
    pub offset_increasing: bool,
    /// Offset the movement update applies this frame. Zero-width locomotors
    /// preserve their stored continuation but apply no wander deflection.
    pub applied_offset: f32,
}

pub fn evaluate_wander_angle_tick(
    facts: WanderAngleFacts,
    actual_speed: f32,
) -> WanderAngleDecision {
    if facts.width_factor == 0.0 {
        return WanderAngleDecision {
            angle_offset: facts.angle_offset,
            offset_increment: facts.offset_increment,
            offset_increasing: facts.offset_increasing,
            applied_offset: 0.0,
        };
    }
    let offset_increment = if facts.offset_increment == 0.0 {
        std::f32::consts::PI / 40.0
    } else {
        facts.offset_increment
    };
    let angle_limit = std::f32::consts::PI / 8.0 * facts.width_factor;
    let mut angle_offset = facts.angle_offset;
    let mut offset_increasing = facts.offset_increasing;
    if offset_increasing {
        angle_offset += offset_increment * actual_speed;
        if angle_offset > angle_limit {
            offset_increasing = false;
        }
    } else {
        angle_offset -= offset_increment * actual_speed;
        if angle_offset < -angle_limit {
            offset_increasing = true;
        }
    }
    WanderAngleDecision {
        angle_offset,
        offset_increment,
        offset_increasing,
        applied_offset: angle_offset,
    }
}

/// Which completion path the host must execute when a locomotor path leg is
/// finished. The two non-ordinary arms preserve active follow-path/internal
/// move observation continuations; the host owns their concrete AI state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocomotorPathLegFinish {
    /// Clear only the immediate target and braking latch.
    ClearTargetAndBraking,
    /// Clear target/velocity/moving/braking while preserving the parent move.
    ObservedInternalMoveArrival,
    /// Execute the ordinary host stop-moving effect chain.
    StopMoving,
}

pub fn select_locomotor_path_leg_finish(
    active_selected_follow_path: bool,
    needs_internal_move_arrival_observation: bool,
) -> LocomotorPathLegFinish {
    if active_selected_follow_path {
        LocomotorPathLegFinish::ClearTargetAndBraking
    } else if needs_internal_move_arrival_observation {
        LocomotorPathLegFinish::ObservedInternalMoveArrival
    } else {
        LocomotorPathLegFinish::StopMoving
    }
}

/// LocomotorTemplate close-enough default admitted by the host bootstrap.
pub fn evaluate_close_enough_dist(authored: Option<f32>) -> f32 {
    authored
        .filter(|distance| distance.is_finite() && *distance >= 0.0)
        .unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_position_samples_ground_and_retains_snap_height() {
        let current = Vec3::new(1.0, 3.0, 4.0);
        let target = Vec3::new(1.5, 9.0, 4.0);
        let mut settle = FinalPosition::new(target, true);
        let partial = settle.advance(current, false, |_| panic!("terrain queried in the air"));
        let step = PATHFIND_CELL_SIZE_F / LOGICFRAMES_PER_SECOND as f32;
        assert_eq!(
            partial,
            Some(Vec3::new(current.x + step, current.y, current.z))
        );
        assert!(settle.is_pending());
        assert_eq!(settle.target(), target);

        let near = Vec3::new(1.375, 3.0, 4.0);
        let resolved = Vec3::new(target.x, 15.0, target.z);
        assert_eq!(
            settle.advance(near, true, |candidate| {
                assert_eq!(candidate, target);
                15.0
            }),
            Some(resolved)
        );
        assert_eq!(settle.target(), resolved);
        assert!(!settle.is_pending());
        assert_eq!(
            settle.advance(near, true, |_| panic!("terrain queried after snap")),
            None
        );
    }

    fn speed_facts() -> BlockedSpeedFacts {
        BlockedSpeedFacts {
            speed: 100.0,
            group_speed_factor: 1.0,
            blocked_frames: 0,
            cur_max_blocked_speed: 30.0,
            bump_speed_limit: FAST_AS_POSSIBLE,
        }
    }

    #[test]
    fn locomotor_selection_prefers_position_then_current_then_ground() {
        let candidates = vec![
            "none".to_string(),
            "walker".to_string(),
            "swimmer".to_string(),
        ];
        let surfaces = |name: &str| {
            Some(match name {
                "none" => 0x01,
                "walker" => 0x01,
                "swimmer" => 0x02,
                _ => 0,
            })
        };
        let selected = select_good_locomotor_name(&candidates, 0x02, Some("walker"), 0x01, surfaces)
            .expect("water locomotor");
        assert_eq!(selected.name, "swimmer");
        assert_eq!(selected.source, LocomotorSelectionSource::PositionSurface);

        let selected = select_good_locomotor_name(&candidates, 0x04, Some("current"), 0x01, surfaces)
            .expect("current fallback");
        assert_eq!(selected.name, "current");
        assert_eq!(selected.source, LocomotorSelectionSource::Current);

        let selected = select_good_locomotor_name(&candidates, 0x04, None, 0x01, surfaces)
            .expect("ground fallback");
        assert_eq!(selected.name, "walker");
        assert_eq!(selected.source, LocomotorSelectionSource::GroundSurface);
    }

    #[test]
    fn blocked_frames_increment_reset_and_clear_collision_latch() {
        assert_eq!(
            evaluate_blocked_frames(true, 7),
            BlockedFramesDecision {
                blocked_frames: 8,
                clear_blocked: true,
            }
        );
        assert_eq!(
            evaluate_blocked_frames(false, 7),
            BlockedFramesDecision {
                blocked_frames: 0,
                clear_blocked: true,
            }
        );
    }

    #[test]
    fn blocked_speed_cap_shrinks_bump_limit_after_group_scaling() {
        let mut facts = speed_facts();
        facts.group_speed_factor = 0.5;
        facts.blocked_frames = 2;
        facts.bump_speed_limit = 80.0;
        let decision = evaluate_do_locomotor_blocked_speed(facts);
        assert_eq!(decision.group_scaled_speed, 50.0);
        assert!(decision.blocked_cap_applied);
        assert!(!decision.clear_blocked_out_parameter);
        assert_eq!(decision.bump_speed_limit, 30.0 * 0.95);
        assert_eq!(decision.speed, 28.5);
    }

    #[test]
    fn unblocked_speed_recovers_from_twenty_percent_floor() {
        let mut facts = speed_facts();
        facts.bump_speed_limit = 10.0;
        let decision = evaluate_do_locomotor_blocked_speed(facts);
        assert!(decision.clear_blocked_out_parameter);
        assert_eq!(decision.bump_speed_limit, 21.0);
        assert_eq!(decision.speed, 21.0);
    }

    #[test]
    fn need_to_rotate_short_circuits_then_uses_pi_over_30() {
        let pos = Vec3::ZERO;
        let east = Vec3::new(10.0, 0.0, 0.0);
        assert!(evaluate_need_to_rotate(true, 1.0, pos, Some(east), 0.0));
        assert!(!evaluate_need_to_rotate(false, 1.0, pos, Some(east), 0.0));
        assert!(!evaluate_need_to_rotate(false, 0.0, pos, None, 0.0));
        assert!(!evaluate_need_to_rotate(false, 0.0, pos, Some(east), 0.0));
        let south = Vec3::new(0.0, 0.0, 10.0);
        assert!(evaluate_need_to_rotate(false, 0.0, pos, Some(south), 0.0));
        assert!(!evaluate_need_to_rotate(false, 0.0, pos, Some(pos), 0.0));
    }

    #[test]
    fn on_path_distance_raises_and_latches_braking_only_for_non_projectiles() {
        assert_eq!(
            evaluate_on_path_distance(30.0, 10.0, false),
            OnPathDistanceDecision {
                distance: 30.0,
                latch_braking: true,
            }
        );
        assert_eq!(
            evaluate_on_path_distance(30.0, 10.0, true),
            OnPathDistanceDecision {
                distance: 30.0,
                latch_braking: false,
            }
        );
        assert_eq!(
            evaluate_on_path_distance(9.0, 10.0, false),
            OnPathDistanceDecision {
                distance: 10.0,
                latch_braking: false,
            }
        );
    }

    #[test]
    fn wheeled_turn_floor_uses_damage_condition_max_speed_quarter() {
        assert_eq!(evaluate_wheeled_turn_speed_floor(2.0, 40.0), 10.0);
        assert_eq!(evaluate_wheeled_turn_speed_floor(12.0, 40.0), 12.0);
    }

    #[test]
    fn braking_cheat_uses_min_velocity_and_preserves_ground_height() {
        let current = Vec3::new(0.0, 4.0, 0.0);
        let target = Vec3::new(10.0, 8.0, 0.0);
        let stepped = evaluate_braking_cheat_step(current, target, 0.0, false, 0.0, 0.0);
        assert_eq!(stepped, Vec3::new(PATHFIND_CELL_SIZE_F / 30.0, 4.0, 0.0));
    }

    #[test]
    fn braking_cheat_projectile_is_three_dimensional_and_never_overshoots() {
        let current = Vec3::ZERO;
        let target = Vec3::new(0.0, 3.0, 4.0);
        let stepped = evaluate_braking_cheat_step(current, target, 1.0, true, 100.0, 0.0);
        assert_eq!(stepped, target);
    }

    #[test]
    fn wander_reverses_at_width_scaled_limit() {
        let facts = WanderAngleFacts {
            width_factor: 1.0,
            angle_offset: std::f32::consts::PI / 8.0 - 0.01,
            offset_increment: 0.1,
            offset_increasing: true,
        };
        let decision = evaluate_wander_angle_tick(facts, 1.0);
        assert!(!decision.offset_increasing);
        assert!(decision.angle_offset > std::f32::consts::PI / 8.0);
    }

    #[test]
    fn path_leg_finish_selection_preserves_follow_and_internal_observation() {
        assert_eq!(
            select_locomotor_path_leg_finish(true, true),
            LocomotorPathLegFinish::ClearTargetAndBraking
        );
        assert_eq!(
            select_locomotor_path_leg_finish(false, true),
            LocomotorPathLegFinish::ObservedInternalMoveArrival
        );
        assert_eq!(
            select_locomotor_path_leg_finish(false, false),
            LocomotorPathLegFinish::StopMoving
        );
    }

    #[test]
    fn close_enough_rejects_nonfinite_negative_and_defaults_to_one() {
        assert_eq!(evaluate_close_enough_dist(None), 1.0);
        assert_eq!(evaluate_close_enough_dist(Some(-1.0)), 1.0);
        assert_eq!(evaluate_close_enough_dist(Some(f32::NAN)), 1.0);
        assert_eq!(evaluate_close_enough_dist(Some(2.5)), 2.5);
    }
}
