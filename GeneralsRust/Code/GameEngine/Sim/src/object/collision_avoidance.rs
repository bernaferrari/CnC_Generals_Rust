//! Ground-unit collision avoidance decisions owned by the simulation.
//!
//! C++ authority: `AIUpdateInterface::hasHigherPathPriority`,
//! `calculateMaxBlockedSpeed`, `blockedBy`, `processCollision`, `isMoving`, and
//! `isDoingGroundMovement` (AIUpdate.cpp:1191-1565, 2339-2380, 3169-3180).
//! This module owns the decision ordering and arithmetic. Hosts supply object
//! facts plus lazy crush/ground/rotation queries and execute object mutation,
//! move-away path installation, physics forces, terrain/pathfinding, audio,
//! and presentation effects.

use generals_game_domain::math::PortableMath as _;
use crate::pathfinding::PATHFIND_CELL_SIZE_F;
use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
use generals_game_domain::ObjectId;
use glam::{Vec2, Vec3};

/// Object facts consumed by the collision decision chain. Coordinates are the
/// host's C++-shaped ground plane: world XZ maps to original XY.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CollisionUnitFacts {
    pub id: ObjectId,
    pub position: Vec3,
    pub orientation: f32,
    pub velocity: Vec3,
    pub pathfind_goal_cell: (i32, i32),
    pub path_last: Option<Vec3>,
    pub path_goal_position: Option<Vec3>,
    pub requested_destination: Option<Vec3>,
    pub moving_backwards: bool,
    pub has_current_locomotor: bool,
    pub infantry: bool,
    pub vehicle: bool,
    pub dozer: bool,
    pub locomotor_goal_active: bool,
    pub num_frames_blocked: u32,
    pub destroyed: bool,
    pub alive: bool,
    pub formation_id: u32,
    pub cur_max_blocked_speed: f32,
    pub allow_collide_force: bool,
    pub can_path_through_units: bool,
    pub ignore_collisions_until_frame: u32,
    pub mobile: bool,
    pub ai_idle: bool,
    /// Shipped Main adaptation: artillery delivery owns its MoveTo leg while
    /// the generic machine is idle. The fact is read only by `isMoving`.
    pub artillery_wing_physics: bool,
    pub status_moving: bool,
    pub ai_panic: bool,
    pub waiting_for_path: bool,
    pub move_away_frames: u32,
    pub move_away_from: Option<ObjectId>,
    pub move_away_from_2: Option<ObjectId>,
    pub using_ability: bool,
    pub ai_busy: bool,
}

fn unit_direction_xz(orientation: f32) -> Vec2 {
    // Host movement convention: orientation 0 faces +X and desired headings
    // are (-dz).p_atan2(dx), so +Z is orientation -PI/2.
    Vec2::new(orientation.p_cos(), -orientation.p_sin())
}

fn shortest_angle_delta(from: f32, to: f32) -> f32 {
    let mut delta = to - from;
    while delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    }
    while delta <= -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    delta
}

fn relative_angle_2d(source_pos: Vec3, source_orientation: f32, target_pos: Vec3) -> f32 {
    let dx = target_pos.x - source_pos.x;
    let dz = target_pos.z - source_pos.z;
    if dx * dx + dz * dz < 1e-8 {
        return 0.0;
    }
    shortest_angle_delta(source_orientation, (-dz).p_atan2(dx))
}

fn blocked_by_goal(facts: &CollisionUnitFacts) -> Option<Vec3> {
    facts
        .path_last
        .or(facts.path_goal_position)
        .or(facts.requested_destination)
}

/// Shipped form of C++ `AIUpdateInterface::isMoving` (AIUpdate.cpp:3169-3180).
pub fn evaluate_ai_is_moving(facts: &CollisionUnitFacts) -> bool {
    if facts.ai_idle && !facts.artillery_wing_physics {
        return false;
    }
    facts.locomotor_goal_active || facts.status_moving
}

/// C++ `AIUpdateInterface::hasHigherPathPriority` (AIUpdate.cpp:1191-1228).
pub fn evaluate_higher_path_priority(
    actor: &CollisionUnitFacts,
    obstacle: &CollisionUnitFacts,
) -> bool {
    if actor.dozer && !obstacle.dozer {
        return true;
    }
    if !actor.dozer && obstacle.dozer {
        return false;
    }
    if actor.vehicle && obstacle.infantry {
        return true;
    }
    if actor.infantry && obstacle.vehicle {
        return false;
    }

    let actor_dir = unit_direction_xz(actor.orientation);
    let obstacle_dir = unit_direction_xz(obstacle.orientation);
    if actor_dir.x * obstacle_dir.x + actor_dir.y * obstacle_dir.y <= 0.0 {
        return actor.id.0 < obstacle.id.0;
    }
    let combined = actor_dir + obstacle_dir;
    let to_obstacle = Vec2::new(
        obstacle.position.x - actor.position.x,
        obstacle.position.z - actor.position.z,
    );
    let dot_product = combined.x * to_obstacle.x + combined.y * to_obstacle.y;
    if dot_product > 0.0 {
        return false;
    }
    if dot_product < 0.0 {
        return true;
    }
    actor.id.0 < obstacle.id.0
}

/// C++ `AIUpdateInterface::calculateMaxBlockedSpeed` (AIUpdate.cpp:1234-1267).
pub fn evaluate_max_blocked_speed(
    actor: &CollisionUnitFacts,
    obstacle: &CollisionUnitFacts,
) -> f32 {
    let mut to_obstacle = Vec2::new(
        obstacle.position.x - actor.position.x,
        obstacle.position.z - actor.position.z,
    );
    let len = to_obstacle.length();
    if len < 1.0e-4 {
        return actor.cur_max_blocked_speed;
    }
    to_obstacle /= len;

    let obstacle_dir = unit_direction_xz(obstacle.orientation);
    let speed_factor = to_obstacle.x * obstacle_dir.x + to_obstacle.y * obstacle_dir.y;
    if speed_factor < 0.0 {
        return 0.0;
    }
    let obstacle_speed_2d = (obstacle.velocity.x * obstacle.velocity.x
        + obstacle.velocity.z * obstacle.velocity.z)
        .sqrt();
    let away_speed = obstacle_speed_2d * speed_factor;

    let actor_dir = unit_direction_xz(actor.orientation);
    let toward = to_obstacle.x * actor_dir.x + to_obstacle.y * actor_dir.y;
    if toward <= 0.0 {
        return actor.cur_max_blocked_speed;
    }
    let mut max_speed = away_speed / toward;
    // AIUpdate.cpp:1262-1265 — formation members do not crowd.
    if actor.formation_id != 0 && actor.formation_id == obstacle.formation_id {
        max_speed *= 0.55;
    }
    if max_speed > actor.cur_max_blocked_speed {
        return actor.cur_max_blocked_speed;
    }
    max_speed
}

/// Lazy host facts needed by one `blockedBy` evaluation. Implementations only
/// answer object/crush/ground predicates; this module retains gate ordering.
pub trait BlockedByHost {
    /// Actor `canCrushOrSquish(obstacle, TEST_CRUSH_OR_SQUISH)`.
    fn can_crush_or_squish(&mut self) -> bool;
    /// C++ `AIUpdateInterface::isDoingGroundMovement` for the obstacle.
    fn obstacle_doing_ground_movement(&mut self) -> bool;
}

/// C++ `AIUpdateInterface::blockedBy` (AIUpdate.cpp:1272-1376). The host
/// facts are lazy and are read at the same points as the shipped production
/// object adapter: crushability after the near-goal pass, then the obstacle's
/// ground-movement predicate before the reverse/angle chain.
pub fn evaluate_blocked_by(
    actor: &CollisionUnitFacts,
    obstacle: &CollisionUnitFacts,
    host: &mut impl BlockedByHost,
) -> bool {
    if actor.pathfind_goal_cell.0 > 0
        && actor.pathfind_goal_cell.1 > 0
        && let Some(goal) = blocked_by_goal(actor)
    {
        let dx = (goal.x - actor.position.x).abs();
        let dz = (goal.z - actor.position.z).abs();
        if dx < PATHFIND_CELL_SIZE_F && dz < PATHFIND_CELL_SIZE_F {
            return false;
        }
    }

    if host.can_crush_or_squish() {
        return false;
    }
    if !host.obstacle_doing_ground_movement() {
        return false;
    }
    if actor.moving_backwards && actor.has_current_locomotor {
        return false;
    }

    let dx = obstacle.position.x - actor.position.x;
    let dz = obstacle.position.z - actor.position.z;
    let dsqr = dx * dx + dz * dz;
    let actor_dir = unit_direction_xz(actor.orientation);
    let obstacle_dir = unit_direction_xz(obstacle.orientation);
    let dir_dot = actor_dir.x * obstacle_dir.x + actor_dir.y * obstacle_dir.y;

    // AIUpdate.cpp:1308-1322 — infantry crossing traffic does not impede.
    if actor.infantry && obstacle.infantry && dir_dot <= 0.25 {
        return false;
    }

    // AIUpdate.cpp:1325-1329 — exactly stacked units use path priority.
    if dsqr < PATHFIND_CELL_SIZE_F * PATHFIND_CELL_SIZE_F * 0.0001 {
        return evaluate_higher_path_priority(actor, obstacle);
    }

    // AIUpdate.cpp:1331-1338 — after one blocked second, crossing traffic can
    // pass through before the angle tests.
    if actor.num_frames_blocked > LOGICFRAMES_PER_SECOND && dir_dot <= 0.0 {
        return false;
    }

    let collision_angle = relative_angle_2d(actor.position, actor.orientation, obstacle.position);
    let obstacle_angle = relative_angle_2d(obstacle.position, obstacle.orientation, actor.position);
    let mut angle_limit = std::f32::consts::FRAC_PI_4;
    let obstacle_moving = obstacle.locomotor_goal_active;
    if !obstacle_moving {
        angle_limit *= 0.75;
    }
    if collision_angle > std::f32::consts::FRAC_PI_2
        || collision_angle < -std::f32::consts::FRAC_PI_2
    {
        return false;
    }
    if collision_angle > angle_limit || collision_angle < -angle_limit {
        if dir_dot <= 0.0 {
            return false;
        }
        if obstacle_moving && (obstacle_angle > angle_limit || obstacle_angle < -angle_limit) {
            // AIUpdate.cpp:1352-1364 uses actor-obstacle separation plus the
            // heading delta, not the initially positive obstacle vector.
            let sep_x = actor.position.x - obstacle.position.x;
            let sep_z = actor.position.z - obstacle.position.z;
            let adjust_dx = sep_x + actor_dir.x - obstacle_dir.x;
            let adjust_dz = sep_z + actor_dir.y - obstacle_dir.y;
            if dsqr > adjust_dx * adjust_dx + adjust_dz * adjust_dz {
                if evaluate_higher_path_priority(actor, obstacle) {
                    return false;
                }
            } else {
                return false;
            }
        } else {
            return false;
        }
    }

    !obstacle.destroyed && obstacle.alive
}

/// Lazy host facts needed by `processCollision`. These are fact reads only;
/// gate order and all resulting state choices remain in this module.
pub trait CollisionProcessHost {
    /// Actor `canCrushOrSquish(obstacle, TEST_CRUSH_OR_SQUISH)` using the
    /// actor-to-obstacle relationship already resolved by the host.
    fn actor_can_crush_or_squish_obstacle(&mut self) -> bool;
    /// C++ `AIUpdateInterface::isDoingGroundMovement` for the obstacle.
    fn obstacle_doing_ground_movement(&mut self) -> bool;
    /// Reverse-direction crush fact used only by the deadlock probe.
    fn obstacle_can_crush_or_squish_actor(&mut self) -> bool;
    /// C++ `AIUpdateInterface::isDoingGroundMovement` for the actor.
    fn actor_doing_ground_movement(&mut self) -> bool;
    /// C++ `AIUpdateInterface::needToRotate` for the actor.
    fn actor_need_to_rotate(&mut self) -> bool;
    /// C++ `AIUpdateInterface::needToRotate` for the obstacle, read only after
    /// the reverse blocked probe admits the deadlock branch.
    fn obstacle_need_to_rotate(&mut self) -> bool;
    /// Shipped host form of `obstacle->canCrushOrSquish(actor, TEST_SQUISH_ONLY)`
    /// for the dead-infantry force branch.
    fn obstacle_can_squish_actor(&mut self) -> bool;
}

enum ProcessBlockedDirection {
    ActorByObstacle,
    ObstacleByActor,
}

struct ProcessBlockedHost<'a, H: CollisionProcessHost + ?Sized> {
    host: &'a mut H,
    direction: ProcessBlockedDirection,
}

impl<H: CollisionProcessHost + ?Sized> BlockedByHost for ProcessBlockedHost<'_, H> {
    fn can_crush_or_squish(&mut self) -> bool {
        match self.direction {
            ProcessBlockedDirection::ActorByObstacle => {
                self.host.actor_can_crush_or_squish_obstacle()
            }
            ProcessBlockedDirection::ObstacleByActor => {
                self.host.obstacle_can_crush_or_squish_actor()
            }
        }
    }

    fn obstacle_doing_ground_movement(&mut self) -> bool {
        match self.direction {
            ProcessBlockedDirection::ActorByObstacle => self.host.obstacle_doing_ground_movement(),
            ProcessBlockedDirection::ObstacleByActor => self.host.actor_doing_ground_movement(),
        }
    }
}

/// Mutation/force decision produced by `processCollision`. The host applies
/// these writes to the object and executes requested move-away/unstack work.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CollisionProcessDecision {
    pub apply_force: bool,
    pub set_blocked: bool,
    pub cur_max_blocked_speed: Option<f32>,
    pub num_frames_blocked: Option<u32>,
    pub set_blocked_and_stuck: bool,
    pub request_other_move_away: Option<ObjectId>,
    pub request_self_yield_from: Option<ObjectId>,
    pub unstack_partner: Option<ObjectId>,
}

/// C++ `AIUpdateInterface::processCollision` (AIUpdate.cpp:1410-1564), with
/// the shipped Main object/AI substitutions preserved. No object mutation or
/// path/physics effect is performed here.
pub fn evaluate_process_collision(
    actor: &CollisionUnitFacts,
    obstacle: &CollisionUnitFacts,
    current_frame: u32,
    host: &mut impl CollisionProcessHost,
) -> CollisionProcessDecision {
    let mut decision = CollisionProcessDecision::default();
    if !actor.allow_collide_force {
        return decision;
    }
    if actor.can_path_through_units {
        return decision;
    }
    if actor.ignore_collisions_until_frame > 0
        && current_frame < actor.ignore_collisions_until_frame
    {
        return decision;
    }
    // AIUpdate.cpp:1423-1425 — no obstacle AI means no collision decision.
    if !obstacle.mobile {
        return decision;
    }
    if !host.actor_doing_ground_movement() || !host.obstacle_doing_ground_movement() {
        return decision;
    }

    let actor_moving = evaluate_ai_is_moving(actor);
    if actor_moving {
        let blocked = {
            let mut blocked_host = ProcessBlockedHost {
                host: &mut *host,
                direction: ProcessBlockedDirection::ActorByObstacle,
            };
            evaluate_blocked_by(actor, obstacle, &mut blocked_host)
        };
        if blocked {
            // AIUpdate.cpp:1436-1442 — panicking infantry bounce before the
            // blocked latch.
            if actor.ai_panic && actor.infantry {
                decision.apply_force = true;
                return decision;
            }
            decision.set_blocked = true;
            let obstacle_moving = evaluate_ai_is_moving(obstacle);
            if obstacle_moving && obstacle.waiting_for_path {
                return decision;
            }

            let max_speed = evaluate_max_blocked_speed(actor, obstacle);
            if max_speed < actor.cur_max_blocked_speed {
                decision.cur_max_blocked_speed = Some(max_speed);
            }

            let already_yielding = obstacle.move_away_frames > 0
                && (obstacle.move_away_from == Some(actor.id)
                    || obstacle.move_away_from_2 == Some(actor.id));
            if !already_yielding && obstacle.infantry && !actor.infantry {
                // AIUpdate.cpp:1456-1467, including the patch-1.01 busy-unit
                // refusal before requesting the infantry yield.
                if !obstacle.using_ability && !obstacle.ai_busy {
                    decision.request_other_move_away = Some(obstacle.id);
                }
                return decision;
            }

            if actor.num_frames_blocked == 0 {
                decision.num_frames_blocked = Some(1);
            }
            if !host.actor_need_to_rotate() {
                if !obstacle_moving {
                    decision.set_blocked_and_stuck = true;
                } else {
                    let obstacle_blocked = {
                        let mut blocked_host = ProcessBlockedHost {
                            host: &mut *host,
                            direction: ProcessBlockedDirection::ObstacleByActor,
                        };
                        evaluate_blocked_by(obstacle, actor, &mut blocked_host)
                    };
                    if obstacle_blocked
                        && !host.obstacle_need_to_rotate()
                        && !evaluate_higher_path_priority(actor, obstacle)
                    {
                        // AIUpdate.cpp:1498-1508 — deadlock; the lower-priority
                        // actor moves out of the obstacle's way.
                        decision.request_self_yield_from = Some(obstacle.id);
                    }
                }
            } else {
                // AIUpdate.cpp:1519-1523 — rotating actors do not accumulate
                // blocked frames.
                decision.num_frames_blocked = Some(1);
            }
        }
    } else if !actor.alive && actor.infantry && host.obstacle_can_squish_actor() {
        // AIUpdate.cpp:1528-1534 — dead infantry are pushed by crushers.
        decision.apply_force = true;
    } else if !evaluate_ai_is_moving(obstacle) {
        let dx = actor.position.x - obstacle.position.x;
        let dz = actor.position.z - obstacle.position.z;
        if dx * dx + dz * dz < PATHFIND_CELL_SIZE_F * PATHFIND_CELL_SIZE_F * 0.25 {
            if actor.ai_busy || actor.using_ability {
                return decision;
            }
            if actor.ai_idle || obstacle.ai_idle {
                // AIUpdate.cpp:1551-1560 — either idle side is adjusted onto a
                // possible destination. Main executes that as an unstack request.
                decision.unstack_partner = Some(obstacle.id);
            }
        }
    }
    decision
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(id: u32, x: f32, z: f32) -> CollisionUnitFacts {
        CollisionUnitFacts {
            id: ObjectId(id),
            position: Vec3::new(x, 0.0, z),
            orientation: 0.0,
            velocity: Vec3::ZERO,
            pathfind_goal_cell: (-1, -1),
            path_last: None,
            path_goal_position: None,
            requested_destination: None,
            moving_backwards: false,
            has_current_locomotor: true,
            infantry: false,
            vehicle: true,
            dozer: false,
            locomotor_goal_active: true,
            num_frames_blocked: 0,
            destroyed: false,
            alive: true,
            formation_id: 0,
            cur_max_blocked_speed: 999_999.0,
            allow_collide_force: true,
            can_path_through_units: false,
            ignore_collisions_until_frame: 0,
            mobile: true,
            ai_idle: false,
            artillery_wing_physics: false,
            status_moving: true,
            ai_panic: false,
            waiting_for_path: false,
            move_away_frames: 0,
            move_away_from: None,
            move_away_from_2: None,
            using_ability: false,
            ai_busy: false,
        }
    }

    #[derive(Default)]
    struct HostCalls {
        actor_crush: usize,
        obstacle_ground: usize,
        obstacle_crush: usize,
        actor_ground: usize,
        actor_rotate: usize,
        obstacle_rotate: usize,
        obstacle_squish: usize,
        actor_crush_result: bool,
        obstacle_crush_result: bool,
        squish_result: bool,
        actor_ground_result: bool,
        obstacle_ground_result: bool,
        actor_rotate_result: bool,
        obstacle_rotate_result: bool,
    }

    impl HostCalls {
        fn new() -> Self {
            Self {
                actor_ground_result: true,
                obstacle_ground_result: true,
                ..Default::default()
            }
        }
    }

    impl CollisionProcessHost for HostCalls {
        fn actor_can_crush_or_squish_obstacle(&mut self) -> bool {
            self.actor_crush += 1;
            self.actor_crush_result
        }
        fn obstacle_doing_ground_movement(&mut self) -> bool {
            self.obstacle_ground += 1;
            self.obstacle_ground_result
        }
        fn obstacle_can_crush_or_squish_actor(&mut self) -> bool {
            self.obstacle_crush += 1;
            self.obstacle_crush_result
        }
        fn actor_doing_ground_movement(&mut self) -> bool {
            self.actor_ground += 1;
            self.actor_ground_result
        }
        fn actor_need_to_rotate(&mut self) -> bool {
            self.actor_rotate += 1;
            self.actor_rotate_result
        }
        fn obstacle_need_to_rotate(&mut self) -> bool {
            self.obstacle_rotate += 1;
            self.obstacle_rotate_result
        }
        fn obstacle_can_squish_actor(&mut self) -> bool {
            self.obstacle_squish += 1;
            self.squish_result
        }
    }

    struct TestBlockedHost {
        crush: bool,
        ground: bool,
        crush_reads: usize,
        ground_reads: usize,
    }

    impl TestBlockedHost {
        fn new(crush: bool, ground: bool) -> Self {
            Self {
                crush,
                ground,
                crush_reads: 0,
                ground_reads: 0,
            }
        }
    }

    impl BlockedByHost for TestBlockedHost {
        fn can_crush_or_squish(&mut self) -> bool {
            self.crush_reads += 1;
            self.crush
        }
        fn obstacle_doing_ground_movement(&mut self) -> bool {
            self.ground_reads += 1;
            self.ground
        }
    }

    fn blocked_with(
        actor: &CollisionUnitFacts,
        obstacle: &CollisionUnitFacts,
        crush: bool,
        ground: bool,
    ) -> bool {
        let mut host = TestBlockedHost::new(crush, ground);
        evaluate_blocked_by(actor, obstacle, &mut host)
    }

    #[test]
    fn path_priority_orders_dozer_vehicle_heading_and_id() {
        let mut dozer = unit(9, 0.0, 0.0);
        dozer.dozer = true;
        let mut infantry = unit(8, 0.0, 0.0);
        infantry.vehicle = false;
        infantry.infantry = true;
        assert!(evaluate_higher_path_priority(&dozer, &infantry));
        assert!(!evaluate_higher_path_priority(&infantry, &dozer));

        let ahead = unit(3, 5.0, 0.0);
        let behind = unit(4, 0.0, 0.0);
        assert!(evaluate_higher_path_priority(&ahead, &behind));
        assert!(!evaluate_higher_path_priority(&behind, &ahead));

        let low = unit(1, 0.0, 0.0);
        let mut high = unit(2, 5.0, 0.0);
        high.orientation = std::f32::consts::PI;
        assert!(evaluate_higher_path_priority(&low, &high));
        assert!(!evaluate_higher_path_priority(&high, &low));
    }

    #[test]
    fn max_blocked_speed_uses_away_motion_cap_and_formation_factor() {
        let mut actor = unit(1, 0.0, 0.0);
        actor.cur_max_blocked_speed = 20.0;
        let mut obstacle = unit(2, 10.0, 0.0);
        obstacle.velocity = Vec3::new(10.0, 0.0, 0.0);
        assert_eq!(evaluate_max_blocked_speed(&actor, &obstacle), 10.0);
        actor.formation_id = 7;
        obstacle.formation_id = 7;
        assert_eq!(evaluate_max_blocked_speed(&actor, &obstacle), 5.5);

        obstacle.velocity = Vec3::new(30.0, 0.0, 0.0);
        actor.formation_id = 0;
        obstacle.formation_id = 0;
        assert_eq!(evaluate_max_blocked_speed(&actor, &obstacle), 20.0);
        obstacle.velocity = Vec3::new(-10.0, 0.0, 0.0);
        assert_eq!(evaluate_max_blocked_speed(&actor, &obstacle), 10.0);
    }

    #[test]
    fn blocked_by_near_goal_is_lazy_and_reverse_skips_geometry() {
        let mut actor = unit(1, 0.0, 0.0);
        actor.pathfind_goal_cell = (1, 1);
        actor.path_last = Some(Vec3::new(2.0, 0.0, 0.0));
        let obstacle = unit(2, 1.0, 0.0);
        let mut host = TestBlockedHost::new(true, false);
        assert!(!evaluate_blocked_by(&actor, &obstacle, &mut host));
        assert_eq!((host.crush_reads, host.ground_reads), (0, 0));

        actor.path_last = Some(Vec3::new(80.0, 0.0, 0.0));
        actor.moving_backwards = true;
        let mut host = TestBlockedHost::new(false, true);
        assert!(!evaluate_blocked_by(&actor, &obstacle, &mut host));
        assert_eq!((host.crush_reads, host.ground_reads), (1, 1));
    }

    #[test]
    fn blocked_by_infantry_crossing_and_stacked_priority() {
        let mut actor = unit(1, 0.0, 0.0);
        actor.vehicle = false;
        actor.infantry = true;
        actor.orientation = 0.0;
        let mut obstacle = unit(2, 2.0, 0.0);
        obstacle.vehicle = false;
        obstacle.infantry = true;
        obstacle.orientation = std::f32::consts::PI;
        assert!(!blocked_with(&actor, &obstacle, false, true));

        obstacle.orientation = 0.0;
        obstacle.position = actor.position;
        assert!(blocked_with(&actor, &obstacle, false, true));
        assert!(!blocked_with(&obstacle, &actor, false, true));
    }

    #[test]
    fn blocked_by_off_angle_close_pair_uses_path_priority() {
        let mut actor = unit(4, 0.0, 0.0);
        actor.orientation = 0.0;
        let mut obstacle = unit(3, 5.0, 10.0);
        obstacle.orientation = 1.0;
        assert!(!blocked_with(&actor, &obstacle, false, true));
        assert!(blocked_with(&obstacle, &actor, false, true));
    }

    #[test]
    fn process_collision_initial_gates_short_circuit_before_lazy_queries() {
        let mut actor = unit(1, 0.0, 0.0);
        actor.allow_collide_force = false;
        let obstacle = unit(2, 2.0, 0.0);
        let mut host = HostCalls::new();
        let decision = evaluate_process_collision(&actor, &obstacle, 0, &mut host);
        assert_eq!(decision, CollisionProcessDecision::default());
        assert_eq!(host.actor_ground + host.obstacle_ground, 0);

        actor.allow_collide_force = true;
        actor.can_path_through_units = true;
        let decision = evaluate_process_collision(&actor, &obstacle, 0, &mut host);
        assert_eq!(decision, CollisionProcessDecision::default());
        assert_eq!(host.actor_ground + host.obstacle_ground, 0);

        actor.can_path_through_units = false;
        host.actor_ground_result = false;
        let decision = evaluate_process_collision(&actor, &obstacle, 0, &mut host);
        assert_eq!(decision, CollisionProcessDecision::default());
        assert_eq!(host.actor_ground, 1);
        assert_eq!(host.obstacle_ground, 0);
    }

    #[test]
    fn process_collision_stopped_obstacle_sets_blocked_and_stuck() {
        let mut actor = unit(1, 0.0, 0.0);
        actor.velocity = Vec3::new(10.0, 0.0, 0.0);
        actor.cur_max_blocked_speed = 999_999.0;
        let mut obstacle = unit(2, 8.0, 0.0);
        obstacle.locomotor_goal_active = false;
        obstacle.status_moving = false;
        let mut host = HostCalls::new();
        let decision = evaluate_process_collision(&actor, &obstacle, 1, &mut host);
        assert!(!decision.apply_force);
        assert!(decision.set_blocked);
        assert!(decision.set_blocked_and_stuck);
        assert_eq!(decision.num_frames_blocked, Some(1));
        assert_eq!(decision.cur_max_blocked_speed, Some(0.0));
        assert_eq!(decision.request_other_move_away, None);
    }

    #[test]
    fn process_collision_vehicle_requests_infantry_yield_unless_busy() {
        let actor = unit(1, 0.0, 0.0);
        let mut obstacle = unit(2, 4.0, 0.0);
        obstacle.vehicle = false;
        obstacle.infantry = true;
        let mut host = HostCalls::new();
        let decision = evaluate_process_collision(&actor, &obstacle, 1, &mut host);
        assert_eq!(decision.request_other_move_away, Some(ObjectId(2)));
        assert!(!decision.set_blocked_and_stuck);

        obstacle.ai_busy = true;
        let mut host = HostCalls::new();
        let decision = evaluate_process_collision(&actor, &obstacle, 1, &mut host);
        assert_eq!(decision.request_other_move_away, None);
        assert!(!decision.set_blocked_and_stuck);
    }

    #[test]
    fn process_collision_deadlock_requests_self_yield_for_lower_priority() {
        let mut actor = unit(4, 0.0, 0.0);
        actor.orientation = 0.0;
        let mut obstacle = unit(3, 4.0, 0.0);
        obstacle.orientation = std::f32::consts::PI;
        obstacle.velocity = Vec3::new(-5.0, 0.0, 0.0);
        let mut host = HostCalls::new();
        let decision = evaluate_process_collision(&actor, &obstacle, 1, &mut host);
        assert_eq!(decision.request_self_yield_from, Some(ObjectId(3)));
        assert_eq!(host.obstacle_crush, 1);
        assert_eq!(host.obstacle_rotate, 1);
    }

    #[test]
    fn process_collision_rotation_restarts_blocked_frames_without_deadlock_probe() {
        let actor = unit(1, 0.0, 0.0);
        let obstacle = unit(2, 4.0, 0.0);
        let mut host = HostCalls::new();
        host.actor_rotate_result = true;
        let decision = evaluate_process_collision(&actor, &obstacle, 1, &mut host);
        assert_eq!(decision.num_frames_blocked, Some(1));
        assert_eq!(decision.request_self_yield_from, None);
        assert_eq!(host.obstacle_crush, 0);
        assert_eq!(host.obstacle_rotate, 0);
    }

    #[test]
    fn process_collision_dead_infantry_can_bounce_and_overlap_requests_unstack() {
        let mut actor = unit(1, 0.0, 0.0);
        actor.vehicle = false;
        actor.infantry = true;
        actor.alive = false;
        actor.locomotor_goal_active = false;
        actor.status_moving = false;
        let mut obstacle = unit(2, 1.0, 0.0);
        obstacle.locomotor_goal_active = false;
        obstacle.status_moving = false;
        let mut host = HostCalls::new();
        host.squish_result = true;
        let decision = evaluate_process_collision(&actor, &obstacle, 1, &mut host);
        assert!(decision.apply_force);
        assert_eq!(host.obstacle_squish, 1);

        host.squish_result = false;
        actor.ai_idle = true;
        let decision = evaluate_process_collision(&actor, &obstacle, 1, &mut host);
        assert!(!decision.apply_force);
        assert_eq!(decision.unstack_partner, Some(ObjectId(2)));
    }
}
