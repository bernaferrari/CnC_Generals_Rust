use generals_game_domain::math::PortableMath as _;
use super::*;
use generals_sim::{time::LOGIC_HZ, weapon::NO_MAX_SHOTS_LIMIT};

mod contact;
mod locomotor;

/// C++ Locomotor.cpp:2420/761 adds 2.5 seconds at 30 logic frames per second.
const LOCOMOTOR_DONUT_DELAY_FRAMES: u32 =
    (2.5_f32 * game_engine::common::game_common::LOGICFRAMES_PER_SECOND as f32) as u32;

pub(in crate::game_logic) struct ZBehaviorStep {
    pub requires_constant_calling: bool,
    pub position: Option<glam::Vec3>,
}

/// Destination and travel requirements, in host distance and seconds.
pub(in crate::game_logic) struct ThrustGoal {
    pub position: glam::Vec3,
    pub path_distance: f32,
    pub speed: f32,
}

/// Source locals preserved across the synchronous orientation callback.
/// Velocity and mass deliberately are not captured: C++ rereads both afterward.
pub(in crate::game_logic) struct ThrustStep {
    pub reaction: Option<super::PositionReaction>,
    force: Option<(glam::Vec3, f32, f32)>,
}
struct ObjectBlockedByHost<'a> {
    actor: &'a Object,
    obstacle: &'a Object,
    is_ally: bool,
}

impl generals_sim::object::collision_avoidance::BlockedByHost for ObjectBlockedByHost<'_> {
    fn can_crush_or_squish(&mut self) -> bool {
        self.actor.can_crush_or_squish(self.obstacle, self.is_ally)
    }

    fn obstacle_doing_ground_movement(&mut self) -> bool {
        crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(
            self.obstacle,
        )
    }
}

struct ObjectCollisionProcessHost<'a> {
    actor: &'a Object,
    obstacle: &'a Object,
    is_ally: bool,
    obstacle_sees_actor_as_ally: bool,
}

impl generals_sim::object::collision_avoidance::CollisionProcessHost
    for ObjectCollisionProcessHost<'_>
{
    fn actor_can_crush_or_squish_obstacle(&mut self) -> bool {
        self.actor.can_crush_or_squish(self.obstacle, self.is_ally)
    }

    fn obstacle_doing_ground_movement(&mut self) -> bool {
        crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(
            self.obstacle,
        )
    }

    fn obstacle_can_crush_or_squish_actor(&mut self) -> bool {
        self.obstacle
            .can_crush_or_squish(self.actor, self.obstacle_sees_actor_as_ally)
    }

    fn actor_doing_ground_movement(&mut self) -> bool {
        crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(self.actor)
    }

    fn actor_need_to_rotate(&mut self) -> bool {
        self.actor.need_to_rotate()
    }

    fn obstacle_need_to_rotate(&mut self) -> bool {
        self.obstacle.need_to_rotate()
    }

    fn obstacle_can_squish_actor(&mut self) -> bool {
        // Shipped host form of TEST_SQUISH_ONLY for this branch: relationship,
        // unmanned state, crusher level, and the victim-side squish module.
        !self.obstacle_sees_actor_as_ally
            && !self.obstacle.status.disabled.unmanned
            && self.obstacle.motion.collision.crusher_level > 0
            && self.obstacle.motion.collision.has_squish_collide
    }
}

impl Object {
    pub fn take_damage(
        &mut self,
        damage: f32,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        self.take_damage_from(damage, None, frame, health_events)
    }

    /// PhysicsUpdate.cpp:355–372 only accumulates rates. The physics tick
    /// applies them to the existing transform once, after friction and with
    /// PitchRollYawFactor (PhysicsUpdate.cpp:711–735). A yaw-only rebuild at
    /// impact loses any previous tumble and advances the pose a frame early.
    pub fn apply_shock_random_rotation(&mut self) {
        if self.motion.physics_motion.stick_to_ground {
            return;
        }
        // C++ PhysicsUpdate.cpp:365-372 — GameLogicRandomValue(-1.0f, 1.0f)
        // binds the integer overload: the floats convert to int, so each draw
        // is the inclusive integer range -1..=1 (one of {-1, 0, +1}). Three
        // shared logic-stream draws in yaw, pitch, roll order.
        let yaw_m = game_engine::common::random_value::get_game_logic_random_value(-1, 1) as f32;
        let pitch_m = game_engine::common::random_value::get_game_logic_random_value(-1, 1) as f32;
        let roll_m = game_engine::common::random_value::get_game_logic_random_value(-1, 1) as f32;
        let _ = self.motion.shock.apply_random_rotation(
            self.motion.physics_motion.stick_to_ground,
            yaw_m,
            pitch_m,
            roll_m,
        );
    }

    /// Admit a resisted shock into this tick's pending velocity change.
    /// Airborne targets and projectiles are immune. Parked aircraft can be hit.
    pub fn apply_shock_wave_impulse(&mut self, force: glam::Vec3) -> bool {
        self.apply_shock_wave_impulse_with_operation(force, 0, &mut Default::default())
    }

    pub fn apply_shock_wave_impulse_with_operation(
        &mut self,
        force: glam::Vec3,
        operation_frame: u32,
        _operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        if !self.is_alive() {
            return false;
        }
        // C++ Object.cpp:1808: only airborne-target + projectiles skip toss.
        if self.status.airborne_target {
            return false;
        }
        if self.is_kind_of(KindOf::Projectile) || self.identity.object_type == ObjectType::Projectile {
            return false;
        }
        // Anchored structures take damage, but have no motion pass to spend
        // the impulse or settle a toss. Falling structures can move normally.
        if self.is_kind_of(KindOf::Structure) && !self.motion.physics_motion.allow_to_fall {
            return false;
        }
        // PhysicsUpdate.cpp:342-349 scales by (1 - clamp(shockResistance, 0, 1)),
        // then applyForce divides by getMass() and accumulates acceleration for
        // the next Physics Euler step. Do not mutate velocity here: resistance,
        // mass, motive lateral filtering, friction ordering, and integration
        // timing are all observable parts of the original operation.
        // Shock is authored per tick. Accumulate it on the same clock as
        // the velocity it will change, even on a previously moving actor.
        let resisted = self.motion.shock.resisted_force(force) * generals_sim::time::LOGIC_FRAMES_PER_SECOND;
        if !self.try_apply_force(resisted, self.is_motive(operation_frame)) {
            return false;
        }
        // C++ Object.cpp:1829 applyRandomRotation — shared logic stream draws.
        self.apply_shock_random_rotation();
        self.motion.shock.arm_no_duration_stun();
        self.ensure_locomotor_surfaces();
        // C++ never sets MODELCONDITION_FREEFALL from shock: IS_IN_FREEFALL is
        // raised only through PhysicsBehavior::setIsInFreeFall by non-shock
        // systems (PhysicsUpdate.h:164), and PhysicsUpdate.cpp:774-778 publishes
        // the bit only while that flag is set airborne.
        // C++ setStunned(true) — no duration. Clear when |vel|<0.5 or
        // !isSignificantlyAboveTerrain (PhysicsUpdate.cpp:671-682).
        self.refresh_model_condition_bits();
        if matches!(
            self.ai_state(),
            AIState::Attacking | AIState::AttackMoving | AIState::Moving
        ) {
            self.set_status_moving(true);
        }
        true
    }

    /// Retail GameData.ini Gravity -64 dist/sec² → parseAccelerationReal / 900.
    pub const SHOCK_GRAVITY: f32 = generals_sim::body::DEFAULT_GRAVITY_PER_TICK_SQUARED;
    /// C++ handleBounce YPR damping.
    pub const BOUNCE_YPR_DAMPING: f32 = generals_sim::shock::BOUNCE_YPR_DAMPING;
    /// C++ PhysicsBehavior mass default.
    pub const SHOCK_MASS: f32 = 1.0;
    /// C++ min fall angle tan (~71 degrees).
    pub const FALL_MIN_ANGLE_TAN: f32 = 3.0;
    pub const FALL_TINY_DELTA: f32 = 0.01;

    /// Authored fall speed in units per tick for a drop under default gravity.
    pub fn fall_speed_per_tick_from_height(height: f32) -> f32 {
        (2.0 * Self::SHOCK_GRAVITY.abs() * height.abs()).sqrt()
    }

    /// C++ PhysicsBehaviorModuleData::m_minFallSpeedForDamage default (height 40).
    pub fn min_fall_speed_for_damage() -> f32 {
        Self::fall_speed_per_tick_from_height(40.0)
    }

    /// Already-resolved module data stays exact; no numeric default guessing.
    pub(super) fn fall_damage_speed_per_tick(&self, stored: f32) -> f32 {
        if stored.is_finite() && stored >= 0.0 {
            stored
        } else {
            (2.0 * self.gravity_per_tick_squared().abs() * 40.0).sqrt()
        }
    }

    /// Compare each axis against the authored resting threshold per tick.
    pub fn velocity_is_very_small(&self) -> bool {
        let v = self.velocity_per_tick();
        v.x.abs() < VERY_SMALL_VEL && v.y.abs() < VERY_SMALL_VEL && v.z.abs() < VERY_SMALL_VEL
    }

    /// C++ Object::getUnitDirectionVector2D (XZ ground, glam x/z).
    pub fn unit_direction_vector_2d(&self) -> glam::Vec2 {
        // Match unit_direction_xz: orientation 0 faces +X (host XZ plane).
        let (x, z) = self.unit_direction_xz();
        glam::Vec2::new(x, z)
    }

    fn collision_unit_facts(
        &self,
    ) -> generals_sim::object::collision_avoidance::CollisionUnitFacts {
        generals_sim::object::collision_avoidance::CollisionUnitFacts {
            id: self.id,
            position: self.get_position(),
            orientation: self.get_orientation(),
            velocity: self.physical_velocity(),
            pathfind_goal_cell: self.motion.navigation.pathfind_goal_cell,
            path_last: self.movement.path.last().copied(),
            path_goal_position: self.motion.navigation.path_goal_position,
            requested_destination: self.motion.navigation.requested_destination,
            moving_backwards: self.motion.locomotor.moving_backwards,
            has_current_locomotor: self
                .motion.locomotor.cur_locomotor_name
                .as_ref()
                .is_some_and(|name| !name.is_empty()),
            infantry: self.is_kind_of(crate::game_logic::KindOf::Infantry),
            vehicle: self.is_kind_of(crate::game_logic::KindOf::Vehicle),
            dozer: self.is_kind_of(crate::game_logic::KindOf::Dozer),
            locomotor_goal_active: self.motion.locomotor.locomotor_goal_type != super::LocoGoalType::None,
            num_frames_blocked: self.motion.blocking.num_frames_blocked,
            destroyed: self.status.destroyed,
            alive: self.is_alive(),
            formation_id: self.motion.navigation.formation_id,
            cur_max_blocked_speed: self.motion.blocking.cur_max_blocked_speed,
            allow_collide_force: self.motion.collision.allow_collide_force,
            can_path_through_units: self.motion.collision.can_path_through_units,
            ignore_collisions_until_frame: self.motion.collision.ignore_collisions_until_frame,
            mobile: self.is_mobile(),
            ai_idle: self.ai_state() == AIState::Idle,
            artillery_wing_physics: self
                .aircraft.flights.artillery_barrage_transport
                .as_ref()
                .is_some_and(|flight| flight.uses_wing_physics()),
            status_moving: self.status.moving,
            ai_panic: self.ai_state() == super::AIState::Panic,
            waiting_for_path: self.motion.navigation.waiting_for_path,
            move_away_frames: self.motion.movement_yield.move_away_frames,
            move_away_from: self.motion.movement_yield.move_away_from,
            move_away_from_2: self.motion.movement_yield.move_away_from_2,
            using_ability: self.status.using_ability,
            ai_busy: matches!(
                self.ai_state(),
                super::AIState::Constructing
                    | super::AIState::Repairing
                    | super::AIState::SpecialAbility
                    | super::AIState::Capturing
            ),
        }
    }

    /// C++ AIUpdateInterface::blockedBy (AIUpdate.cpp:1272-1376). The sim owns
    /// the geometry/priority decision; crushability and ground movement stay
    /// lazy host facts in the original read order.
    pub fn ai_blocked_by(&self, other: &Object, is_ally: bool) -> bool {
        let actor = self.collision_unit_facts();
        let obstacle = other.collision_unit_facts();
        let mut host = ObjectBlockedByHost {
            actor: self,
            obstacle: other,
            is_ally,
        };
        generals_sim::object::collision_avoidance::evaluate_blocked_by(&actor, &obstacle, &mut host)
    }

    /// Courtesy ends here: stop braking for others who may be waiting for us.
    pub(crate) const IMPATIENT: u16 = 40;
    /// And here: look for another way round, now and every so often after.
    const REROUTE: u16 = 70;
    /// A hull caught by its corners lets them scrape past, see [`Self::wedged`].
    const WEDGED: u16 = 60;
    /// Men on foot then turn sideways and squeeze between their friends.
    const SQUEEZE: u16 = 130;
    /// Friendly hulls take far longer to run out of patience with each other.
    const SHOULDER: u16 = 200;

    /// Watch real progress along a route. Every other jam counter resets as
    /// soon as a driver politely stops, so a ring of them could wait forever.
    pub(crate) fn note_progress(&mut self) {
        self.work.on_supply_run = matches!(self.ai_state(), AIState::Gathering | AIState::ReturningResources);
        let here = self.get_position();
        let going = self.status.moving
            && self.movement.path.len() >= 2
            && self.motion.locomotor.locomotor_goal_type == super::LocoGoalType::PositionOnPath
            && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(self);
        // Only a chase matches the speed of its target. Whatever ended it, a
        // tank with new orders must not keep the pace of a parked victim.
        if self.attack_substate() != crate::game_logic::AttackSubState::ChaseTarget {
            self.motion.locomotor.desired_speed = 999_999.;
        }
        if !going {
            let waited = if self.aimless() { self.motion.blocking.standstill.1.saturating_add(1) } else { 0 };
            self.motion.blocking.standstill = (here, waited);
            return;
        }
        if (here - self.motion.blocking.standstill.0).with_y(0.).length_squared() > 36. {
            // Past one corner there is often the next. Do not start over.
            let patience = if self.fed_up() {
                self.patience() - 10
            } else if self.wedged() {
                Self::WEDGED - 10
            } else {
                0
            };
            self.motion.blocking.standstill = (here, patience);
            return;
        }
        self.motion.blocking.standstill.1 = self.motion.blocking.standstill.1.saturating_add(1);
    }

    /// On a march that leads nowhere: it was called off halfway and nobody
    /// told him, so he would stand to attention for the rest of the war.
    pub(crate) fn aimless(&self) -> bool {
        let way = &self.motion.navigation;
        let marching = self.ai_state() == AIState::Moving
            || self.ai_state() == AIState::Attacking && self.attack_substate() == crate::game_logic::AttackSubState::ApproachTarget;
        marching && self.can_move() && self.movement.path.is_empty() && self.movement.target_position.is_none()
            && way.requested_destination.is_none() && way.pending_move.is_none() && !way.waiting_for_path && way.queue_for_path_frame == 0
            && self.unit_ai_runtime.parent_state().is_none() && self.transit.contained_by.is_none()
            && self.physical_velocity().length_squared() < 1.
    }

    /// Held up for so long that the route itself may be wrong: something was
    /// built across it, or a corner pins him. Asks at growing intervals, and
    /// whatever the order was. Plain moves have their own patience, see
    /// `GameLogic::think_again`, and only ask here when that has not helped.
    pub(crate) fn wants_another_way(&self) -> bool {
        let (tries, rest) = (self.motion.blocking.standstill.1 / Self::REROUTE, self.motion.blocking.standstill.1 % Self::REROUTE);
        rest == 0 && tries > 0 && (tries.is_power_of_two() || tries.is_multiple_of(8))
            && (tries > 3 || self.ai_state() != AIState::Moving || self.motion.navigation.is_approach_path
                || crate::game_logic::elbow_room::reserved_leg(self))
    }

    /// Routes are planned for the middle of a vehicle and leave some of its
    /// corners little room. One that can neither drive on nor turn for them
    /// brushes past the wall. Its middle still never enters one.
    pub(in crate::game_logic) fn wedged(&self) -> bool {
        self.motion.blocking.standstill.1 > Self::WEDGED && self.road_chassis()
    }

    fn patience(&self) -> u16 {
        if self.is_kind_of(KindOf::Infantry) { Self::SQUEEZE } else { Self::SHOULDER }
    }

    /// Courtesy and caution have led nowhere: he no longer waits for his
    /// turn, pushes past his friends and climbs over wrecks.
    pub(in crate::game_logic) fn fed_up(&self) -> bool {
        self.motion.blocking.standstill.1 > self.patience()
    }

    /// Two of the same side who build or gather, one of them on a supply run.
    /// Docks are narrow and busy: if these blocked each other, a full lorry,
    /// the queue behind it and a dozer could stand there for good. Anybody
    /// else of his side a collector passes only after waiting a while.
    pub(in crate::game_logic) fn works_beside(&self, other: &Object) -> bool {
        let hand = |o: &Object| o.is_kind_of(KindOf::Harvester) || o.is_kind_of(KindOf::Dozer);
        (self.work.on_supply_run || other.work.on_supply_run)
            && self.owner_player_id.is_some() && self.owner_player_id == other.owner_player_id
            && (hand(self) && hand(other)
                || self.work.on_supply_run && self.motion.blocking.standstill.1 > Self::SQUEEZE
                || other.work.on_supply_run && other.motion.blocking.standstill.1 > Self::SQUEEZE)
    }

    /// One of two friends on foot is running for his life, or both are at
    /// work, or one has waited for the other all too long. Neither stops the other.
    pub(in crate::game_logic) fn slips_past(&self, other: &Object) -> bool {
        if self.works_beside(other) {
            return true;
        }
        let afoot = |o: &Object| o.is_kind_of(KindOf::Infantry);
        let on_foot = afoot(self) && afoot(other);
        if !(self.fed_up() || other.fed_up() || on_foot && (self.motion.physics.slipping || other.motion.physics.slipping))
            || self.owner_player_id != other.owner_player_id
        {
            return false;
        }
        let on_wheels = |o: &Object| afoot(o) || o.road_chassis() && o.is_alive() && !o.is_kind_of(KindOf::Structure);
        on_foot || self.owner_player_id.is_some() && on_wheels(self) && on_wheels(other)
    }

    /// C++ AIUpdateInterface::calculateMaxBlockedSpeed.
    pub fn calculate_max_blocked_speed(&self, other: &Object) -> f32 {
        generals_sim::object::collision_avoidance::evaluate_max_blocked_speed(
            &self.collision_unit_facts(),
            &other.collision_unit_facts(),
        )
    }

    /// C++ `AIUpdateInterface::isMoving` (AIUpdate.cpp:3169-3180).
    pub fn host_ai_is_moving(&self) -> bool {
        generals_sim::object::collision_avoidance::evaluate_ai_is_moving(
            &self.collision_unit_facts(),
        )
    }

    /// C++ AIUpdateInterface::setCanPathThroughUnits.
    pub(crate) fn set_can_path_through_units(&mut self, enabled: bool) {
        self.motion.collision.can_path_through_units = enabled;
        if enabled {
            self.motion.blocking.is_blocked_and_stuck = false;
        }
    }

    /// C++ AIUpdateInterface::processCollision (force-apply gate + blocked).
    ///
    /// Returns true if physics should apply bounce force. The sim chooses the
    /// blocked/stuck/yield/unstack outcome; this adapter applies object writes
    /// and GameLogic executes pathfinding, movement, and physics effects.
    pub fn ai_process_collision(
        &mut self,
        other: &Object,
        current_frame: u32,
        is_ally: bool,
        other_sees_us_as_ally: bool,
    ) -> bool {
        if self.slips_past(other) {
            return false;
        }
        let actor = self.collision_unit_facts();
        let obstacle = other.collision_unit_facts();
        let decision = {
            let actor_ref: &Object = self;
            let mut host = ObjectCollisionProcessHost {
                actor: actor_ref,
                obstacle: other,
                is_ally,
                obstacle_sees_actor_as_ally: other_sees_us_as_ally,
            };
            generals_sim::object::collision_avoidance::evaluate_process_collision(
                &actor,
                &obstacle,
                current_frame,
                &mut host,
            )
        };
        if decision.set_blocked {
            self.motion.blocking.is_blocked = true;
        }
        if let Some(max_speed) = decision.cur_max_blocked_speed {
            self.motion.blocking.cur_max_blocked_speed = max_speed;
        }
        if let Some(other_id) = decision.request_other_move_away {
            self.motion.movement_yield.request_other_move_away = Some(other_id);
        }
        if let Some(frames) = decision.num_frames_blocked {
            self.motion.blocking.num_frames_blocked = frames;
        }
        if decision.set_blocked_and_stuck {
            self.motion.blocking.is_blocked_and_stuck = true;
        }
        if let Some(other_id) = decision.request_self_yield_from {
            self.motion.movement_yield.request_self_yield_from = Some(other_id);
        }
        if let Some(other_id) = decision.unstack_partner {
            self.motion.movement_yield.unstack_partner = Some(other_id);
        }
        decision.apply_force
    }

    /// Apply cur_max_blocked_speed cap (2D XZ).
    pub fn apply_blocked_speed_cap(&mut self) {
        if self.motion.blocking.is_blocked {
            self.scrub_velocity_2d(self.motion.blocking.cur_max_blocked_speed);
        }
    }

    /// C++ PhysicsBehavior::getMass: hull + contained riders.
    #[inline]
    pub fn physics_get_mass(&self) -> f32 {
        (self.motion.physics.physics_mass + self.motion.physics.contained_items_mass).max(1.0e-4)
    }

    /// C++ PhysicsBehavior::isMotive.
    pub fn is_motive(&self, frame: u32) -> bool {
        self.motion.physics.motive_force_expires > frame
    }

    /// Authored impulses use distance per frame. Convert once, before mass
    /// and directional filtering, to match the world velocity accumulator.
    pub(crate) fn apply_tick_force(&mut self, force: glam::Vec3, frame: u32) {
        self.apply_physics_force(force * generals_sim::time::LOGIC_FRAMES_PER_SECOND, frame);
    }

    pub(crate) fn apply_tick_motive_force(&mut self, force: glam::Vec3, frame: u32) {
        self.apply_motive_force(force * generals_sim::time::LOGIC_FRAMES_PER_SECOND, frame);
    }

    /// Apply an impulse in mass times world units per second.
    ///
    /// A running motor rejects longitudinal pushes. Lateral and vertical
    /// impulses are still admitted.
    pub fn apply_physics_force(&mut self, force: glam::Vec3, frame: u32) {
        self.try_apply_force(force, self.is_motive(frame));
    }

    fn try_apply_force(&mut self, force: glam::Vec3, lateral_only: bool) -> bool {
        let mut mod_force = force;
        if lateral_only {
            let dir = self.unit_direction_vector_2d(); // (x,z)
            // C++ lateralDot = force.x * (-dir.y) + force.y * dir.x
            // Host: force.x * (-dir.z_comp) + force.z * dir.x where dir=(x,z)
            let lateral_dot = force.x * (-dir.y) + force.z * dir.x;
            mod_force.x = lateral_dot * (-dir.y);
            mod_force.z = lateral_dot * dir.x;
            // vertical unchanged
        }
        let inv = 1.0 / self.physics_get_mass();
        self.queue_velocity_change(mod_force * inv)
    }

    /// Queue a change in world units per second, after accounting for mass.
    /// Reject a bad contribution without losing valid impulses from this tick.
    /// Even finite components can overflow the squared speeds used by contact.
    pub(in crate::game_logic) fn queue_velocity_change(&mut self, delta: glam::Vec3) -> bool {
        let next = self.motion.physics.pending_velocity_change + delta;
        if !next.length_squared().is_finite() {
            return false;
        }
        self.motion.physics.pending_velocity_change = next;
        true
    }

    /// C++ PhysicsBehavior::setExtraFriction (OCL / SlowDeath).
    pub fn set_extra_friction(&mut self, friction: f32) {
        self.motion.physics_motion.extra_friction = friction;
    }

    /// C++ PhysicsBehavior::setExtraBounciness (OCL CreateDebris / SlowDeath).
    pub fn set_extra_bounciness(&mut self, bounciness: f32) {
        self.motion.physics_motion.extra_bounciness = bounciness;
    }

    /// C++ PhysicsBehavior::setBounceSound.
    pub fn set_bounce_sound(&mut self, name: impl Into<String>) {
        self.motion.collision.landing_bounce.sound_name = name.into();
    }

    /// C++ Object::isAboveTerrain — height above ground > 0.
    pub fn is_above_terrain(&self) -> bool {
        self.get_position().y > self.motion.surface.ground_height
    }

    /// Authored vertical acceleration after damage and the runtime lift cap.
    pub fn max_lift_per_tick_squared(&self) -> f32 {
        use generals_sim::object::BodyDamageType;
        let definition = self
            .motion.locomotor.selected_locomotor_definition
            .as_ref()
            .expect("lift controller requires its admitted immutable locomotor definition");
        // Source Locomotor.cpp831: select the damage-conditioned template
        // value, including explicit zero, then apply the mutable runtime cap.
        let lift = match self.active_body_ledger.body_damage_state {
            BodyDamageType::Pristine | BodyDamageType::Damaged => definition.max_lift,
            BodyDamageType::ReallyDamaged | BodyDamageType::Rubble => definition.max_lift_damaged,
        };
        lift.min(self.motion.locomotor.max_lift)
    }

    /// Requested lift in world units per tick squared, before gravity.
    /// The locomotor's lift and vertical speed limits are authored per frame.
    pub fn lift_per_tick_squared(&self, cur_y: f32, preferred_height: f32) -> f32 {
        let gravity = self.gravity_per_tick_squared();
        let max_gross = self.max_lift_per_tick_squared();
        let mut max_net = max_gross + gravity;
        if max_net < 0.0 {
            max_net = 0.0;
        }
        let cur_vy = self.velocity_per_tick().y;
        if !cur_vy.is_finite() {
            // Leave invalid motion for the contact step to reject. In
            // particular, never pass NaN speed bounds to f32::clamp.
            return 0.;
        }
        let max_accel = if self.motion.locomotor.ultra_accurate {
            if cur_vy < 0.0 {
                2.0 * max_net
            } else {
                -2.0 * max_net
            }
        } else if cur_vy < 0.0 {
            max_net
        } else {
            gravity
        };
        let desired_accel = if max_accel.abs() > 0.001 {
            let delta_y = preferred_height - cur_y;
            let brake_dist = (cur_vy * cur_vy) / max_accel.abs();
            let limit = self.motion.locomotor.speed_limit_z.max(0.);
            if brake_dist > delta_y.abs() {
                if max_accel.abs() < cur_vy.abs() {
                    max_accel
                } else {
                    // Full braking could reverse direction in one tick. If
                    // the goal is ahead, land on it. Otherwise stop first.
                    let approach = delta_y.clamp(cur_vy.min(0.), cur_vy.max(0.));
                    approach.clamp(-limit, limit) - cur_vy
                }
            } else {
                // Bound the next signed speed. Targeting a positive speed
                // unconditionally reverses an over-speed descent into a climb.
                let desired = 2.0 * (delta_y - cur_vy);
                desired.clamp(-limit - cur_vy, limit - cur_vy)
            }
        } else {
            0.0
        };
        let mut lift = desired_accel - gravity;
        if self.motion.locomotor.ultra_accurate {
            const UP_FACTOR: f32 = 3.0;
            if lift > UP_FACTOR * max_gross {
                lift = UP_FACTOR * max_gross;
            } else if lift < -max_gross {
                lift = -max_gross;
            }
        } else if lift > max_gross {
            lift = max_gross;
        } else if lift < 0.0 {
            lift = 0.0;
        }
        lift
    }

    /// C++ AIUpdateInterface::requestAttackPath flag (before pathfinder).
    pub fn begin_request_attack_path(
        &mut self,
        victim_id: Option<ObjectId>,
        victim_pos: glam::Vec3,
        current_frame: u32,
    ) -> bool {
        // Returns false if should defer (repath too soon).
        self.motion.navigation.requested_destination = Some(victim_pos);

        self.motion.navigation.requested_victim_id = victim_id;

        self.motion.navigation.is_attack_path = true;
        self.motion.navigation.is_approach_path = false;
        self.motion.navigation.is_safe_path = false;
        self.motion.navigation.waiting_for_path = true;
        if self.motion.navigation.path_timestamp > current_frame.wrapping_sub(3) {
            // C++ setQueueForPathTime(2 * LOGICFRAMES_PER_SECOND) and setLocomotorGoalNone.
            self.motion.navigation.queue_for_path_frame = current_frame.wrapping_add(2 * LOGIC_HZ);
            self.set_locomotor_goal_none();
            return false;
        }

        true
    }

    /// C++ AIUpdateInterface::requestPath flag (non-attack).
    pub fn begin_request_move_path(&mut self, destination: glam::Vec3, current_frame: u32) -> bool {
        let ok = self.begin_request_move_path_inner(destination, current_frame, true);
        if !ok && !self.movement.path.is_empty() && self.motion.blocking.is_blocked_and_stuck {
            self.motion.collision.ignore_collisions_until_frame = current_frame.saturating_add(2 * LOGIC_HZ);
            self.motion.blocking.num_frames_blocked = 0;
            self.motion.blocking.is_blocked = false;
            self.motion.blocking.is_blocked_and_stuck = false;
        }
        ok
    }

    fn begin_request_move_path_inner(
        &mut self,
        destination: glam::Vec3,
        current_frame: u32,
        allow_quick: bool,
    ) -> bool {
        self.motion.navigation.requested_destination = Some(destination);

        self.motion.navigation.requested_victim_id = None;

        self.motion.navigation.is_attack_path = false;
        self.motion.navigation.is_approach_path = false;
        self.motion.navigation.is_safe_path = false;
        self.motion.navigation.is_final_goal = true;
        if allow_quick && self.try_non_aircraft_quick_path(destination, current_frame) {
            return true;
        }
        self.motion.navigation.waiting_for_path = true;
        if self.motion.navigation.path_timestamp > current_frame.wrapping_sub(3) {
            self.motion.navigation.queue_for_path_frame = current_frame.wrapping_add(LOGIC_HZ);
            return false;
        }

        true
    }

    /// Publish a completed route in one operation. Node zero represents the
    /// start, except for a single-node route which is already the final leg.
    /// A closest-point search can still owe the caller a retry, so the search
    /// owns that decision independently of this successful installation.
    pub(in crate::game_logic) fn install_travel_route(
        &mut self,
        route: crate::game_logic::pathfinding::PathRoute,
        fallback: glam::Vec3,
        frame: u32,
    ) {
        let lead = if route.len() > 1 {
            self.movement.path_cursor = route.cursor_at_ordinal(1);
            route[1]
        } else {
            self.movement.path_cursor = route.cursor_start();
            fallback
        };
        self.movement.path = route;
        self.movement.target_position = Some(lead);
        self.motion.navigation.waiting_for_path = false;
        self.motion.navigation.queue_for_path_frame = 0;
        self.motion.navigation.is_attack_path = false;
        self.motion.navigation.is_exact_path = false;
        self.motion.blocking.num_frames_blocked = 0;
        self.motion.blocking.is_blocked_and_stuck = false;
        self.motion.navigation.path_timestamp = frame;
        self.refresh_follow_path_extra_distance();
    }

    /// A quick path and a repair both replace any previous through-unit
    /// permission. A newly issued safe path has its own goal policy.
    pub(in crate::game_logic) fn follow_replacement_route(
        &mut self,
        route: crate::game_logic::pathfinding::PathRoute,
        fallback: glam::Vec3,
        frame: u32,
    ) {
        self.motion.collision.can_path_through_units = false;
        self.set_locomotor_goal_position_on_path();
        self.install_travel_route(route, fallback, frame);
        self.set_status_moving(true);
    }

    /// Flying non-aircraft `computeQuickPath`. Aircraft need `getAircraftPath`
    /// on the world pathfinder, so they return false and stay queued.
    fn try_non_aircraft_quick_path(&mut self, destination: glam::Vec3, current_frame: u32) -> bool {
        let air_surface =
            (self.motion.locomotor.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0;
        if !air_surface || crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(self) {
            return false;
        }
        if let Some(last) = self.movement.path.last()
            && (*last - destination).length_squared() < 0.25
        {
            return true;
        }
        if self.is_kind_of(crate::game_logic::KindOf::Aircraft)
            && !self.is_kind_of(crate::game_logic::KindOf::Projectile)
        {
            return false;
        }
        let mut start = self.get_position();
        start.y = destination.y;
        let route = crate::game_logic::pathfinding::PathRoute::from_coords(vec![start, destination]);
        self.follow_replacement_route(route, destination, current_frame);
        true
    }

    /// C++ requestApproachPath.
    pub fn begin_request_approach_path(
        &mut self,
        destination: glam::Vec3,
        current_frame: u32,
    ) -> bool {
        let ok = self.begin_request_move_path_inner(destination, current_frame, false);
        self.motion.navigation.is_approach_path = true;
        self.motion.navigation.is_final_goal = true;
        if !ok {
            self.motion.navigation.queue_for_path_frame = current_frame.wrapping_add(2 * LOGIC_HZ);
        }
        ok
    }

    /// C++ requestSafePath (`AIUpdate.cpp:549-560`).
    pub fn begin_request_safe_path(
        &mut self,
        repulsor: ObjectId,
        flee_pos: glam::Vec3,
        current_frame: u32,
    ) -> bool {
        self.set_adjust_destinations(false);
        let previous = self.motion.navigation.requested_victim_id;
        let ok = self.begin_request_move_path_inner(flee_pos, current_frame, false);
        self.motion.navigation.is_safe_path = true;
        self.motion.navigation.is_final_goal = false;
        // C++ AIMoveAwayFromRepulsorsState keeps adjustsDestination false
        // (AIStates.cpp:2265 and :2294). It never restores true.
        self.set_adjust_destinations(false);
        if !ok {
            self.motion.navigation.queue_for_path_frame = current_frame.wrapping_add(2 * LOGIC_HZ);
        }
        if previous != Some(repulsor) {
            self.motion.navigation.safe_path_repulsor2 = previous;
        }
        self.motion.navigation.requested_victim_id = Some(repulsor);

        ok
    }

    /// Consume the actor's path retry at the C++ AIUpdate deadline.
    #[inline]
    pub(crate) fn consume_due_path_retry(&mut self, current_frame: u32) -> bool {
        if self.motion.navigation.queue_for_path_frame == 0 || current_frame < self.motion.navigation.queue_for_path_frame {
            return false;
        }
        self.motion.navigation.queue_for_path_frame = 0;
        true
    }

    /// Advance the temporary-move overlay independently of path retry ownership.
    pub(crate) fn tick_temporary_move_overlay(
        &mut self,
        current_frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        if self.has_temporary_ai_move()
            && !matches!(
                self.transport_movement().state,
                Some(generals_sim::object::ai::TransportReturnState::TemporaryMove { .. })
            )
        {
            let arrived = self.movement.path.is_empty()
                && self.movement.target_position.is_none()
                && !self.motion.navigation.waiting_for_path;
            let expired = self
                .unit_ai_runtime
                .temporary_move()
                .is_some_and(|value| value.deadline < current_frame);
            if arrived || expired {
                self.end_temporary_move_overlay(audio);
            }
        }
    }

    /// Locomotor.cpp:768-816 selects damaged rates at or beyond the
    /// receiving GameData threshold, including authored zero rates.
    fn movement_rate(&self, pristine: f32, damaged: f32) -> f32 {
        use crate::game_logic::body_damage_rules::BodyDamagePolicy;
        let threshold = match self.condition.damage.body_damage_policy {
            BodyDamagePolicy::StandaloneRetail => {
                generals_sim::object::BodyDamageType::ReallyDamaged
            }
            BodyDamagePolicy::Receiving(rules) => rules.movement_penalty_damage_state,
        };
        let rate = if self.active_body_ledger.body_damage_state < threshold {
            pristine
        } else {
            damaged
        };
        rate.max(0.0)
    }

    pub fn effective_max_speed(&self) -> f32 {
        self.movement_rate(self.movement.max_speed, self.movement.max_speed_damaged)
    }

    pub fn effective_turn_rate(&self) -> f32 {
        let turn = self.movement_rate(self.movement.turn_rate, self.movement.turn_rate_damaged);
        // C++ Locomotor.cpp:796-798 ULTRA_ACCURATE monster turning.
        if self.motion.locomotor.ultra_accurate {
            turn * 2.0
        } else {
            turn
        }
    }

    pub fn effective_acceleration(&self) -> f32 {
        self.movement_rate(
            self.movement.acceleration,
            self.movement.acceleration_damaged,
        )
    }

    pub fn set_max_shots_to_fire(&mut self, max_shots: i32) {
        self.armament.firing.max_shots_to_fire = max_shots;
    }

    /// C++ Weapon::getMaxShotCount: 0 means cannot fire more.
    /// Host uses -1 as unlimited (also accepts C++ NO_MAX_SHOTS_LIMIT).
    #[inline]
    pub fn has_max_shots_remaining(&self) -> bool {
        self.armament.firing.max_shots_to_fire != 0
    }

    /// C++ `--m_maxShotCount` residual after a successful discharge.
    pub fn consume_max_shot_count(&mut self) {
        if self.armament.firing.max_shots_to_fire == -1 || self.armament.firing.max_shots_to_fire == NO_MAX_SHOTS_LIMIT {
            return;
        }
        if self.armament.firing.max_shots_to_fire > 0 {
            self.armament.firing.max_shots_to_fire -= 1;
        }
    }

    /// C++ AIUpdateInterface::requestPath (fail-closed straight path).
    ///
    /// Sets waiting_for_path briefly, installs single-waypoint path to dest.
    /// Full Pathfinder A* is applied by GameLogic when grid is available.
    pub fn request_path(&mut self, destination: glam::Vec3, waypoints: Option<Vec<glam::Vec3>>) {
        self.request_path_inner(
            destination,
            waypoints.map(crate::game_logic::pathfinding::PathRoute::from_coords),
            None,
        );
    }

    pub(crate) fn request_path_at_frame(
        &mut self,
        destination: glam::Vec3,
        route: crate::game_logic::pathfinding::PathRoute,
        frame: u32,
    ) {
        self.request_path_inner(destination, Some(route), Some(frame));
    }

    fn request_path_inner(
        &mut self,
        destination: glam::Vec3,
        waypoints: Option<crate::game_logic::pathfinding::PathRoute>,
        frame: Option<u32>,
    ) {
        self.motion.navigation.waiting_for_path = true;
        self.motion.navigation.queue_for_path_frame = 0;
        self.motion.locomotor.maintain_pos_valid = false;
        if let Some(mut route) = waypoints {
            if route.is_empty() {
                route.push(destination);
            }
            self.movement.path = route;
        } else {
            self.movement.set_path_coords(vec![destination]);
        }
        if self.movement.path.len() >= 2 {
            // C++ AIFollowPathState::onEnter starts at index zero (the
            // current-position node), while movement heads for the next node.
            // The host advances this index by projection on its first update.
            self.movement.path_cursor = self.movement.path.cursor_start();
            self.movement.target_position = Some(self.movement.path[1]);
        } else {
            self.movement.path_cursor = self.movement.path.cursor_start();
            self.movement.target_position = self.movement.path.first().copied();
        }
        self.motion.navigation.is_attack_path = false;
        self.motion.navigation.is_exact_path = false;
        self.set_locomotor_goal_position_on_path();
        self.refresh_follow_path_extra_distance();
        self.motion.navigation.waiting_for_path = false;
        self.motion.locomotor.is_braking = false;
        if let Some(frame) = frame {
            self.start_move_at_frame(frame);
        } else {
            self.start_move();
        }
        self.motion.blocking.num_frames_blocked = 0;
        self.motion.blocking.is_blocked_and_stuck = false;
        self.set_status_moving(true);
    }

    /// C++ Locomotor::startMove (Locomotor.cpp:761-765) — reset donut timer only.
    pub fn start_move(&mut self) {
        self.motion.locomotor.donut_timer = u32::MAX;
    }

    /// C++ startMove/maintainCurrentPosition with its driving GameLogic frame.
    /// Use wrapping integer arithmetic for the serialized u32 frame counter.
    pub(in crate::game_logic) fn start_move_at_frame(&mut self, frame: u32) {
        self.motion.locomotor.donut_timer = frame.wrapping_add(LOCOMOTOR_DONUT_DELAY_FRAMES);
    }

    /// True if effectively moving (C++ isMoving || isWaitingForPath).
    pub fn is_effectively_moving(&self) -> bool {
        self.motion.navigation.waiting_for_path
            || self.movement.target_position.is_some()
            || self.physical_velocity().length_squared() > 0.01
    }

    /// C++ Locomotor::calcMinTurnRadius (Locomotor.cpp:1567–1589).
    pub fn calc_min_turn_radius(&self) -> f32 {
        let max_turn_rate = self.effective_turn_rate();
        if max_turn_rate > 0.0 {
            self.motion.locomotor.min_speed / max_turn_rate
        } else {
            const NO_TURN_RADIUS: f32 = 99_999.0;
            NO_TURN_RADIUS
        }
    }

    /// C++ `Locomotor::fixInvalidPosition` (Locomotor.cpp:1500-1562):
    /// Dozer exempt only, 3×3 neighbor validity vote, `correction = (dx, dz) * mass / 5`,
    /// skip when already leaving (`dot > 0.25`), extra `sqrt(-dot) * mass` push when
    /// moving further into invalid terrain (`dot < 0`), and leave forces pending on
    /// `pending_velocity_change` via `apply_motive_force`.
    pub fn fix_invalid_position_with(
        &mut self,
        frame: u32,
        is_valid: impl Fn(glam::Vec3) -> bool,
    ) -> bool {
        if self.orders.is_dozer || self.is_kind_of(crate::game_logic::KindOf::Dozer) {
            return false;
        }
        let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
        let pos = self.get_position();
        let mut dx_acc = 0.0f32;
        let mut dz_acc = 0.0f32;
        for j in -1i32..=1 {
            for i in -1i32..=1 {
                let check =
                    glam::Vec3::new(pos.x + (i as f32) * cell, pos.y, pos.z + (j as f32) * cell);
                if !is_valid(check) {
                    if i < 0 {
                        dx_acc += 1.0;
                    }
                    if i > 0 {
                        dx_acc -= 1.0;
                    }
                    if j < 0 {
                        dz_acc += 1.0;
                    }
                    if j > 0 {
                        dz_acc -= 1.0;
                    }
                }
            }
        }
        if dx_acc == 0.0 && dz_acc == 0.0 {
            return false;
        }
        let mass = self.physics_get_mass();
        let correction = glam::Vec3::new(dx_acc * mass / 5.0, 0.0, dz_acc * mass / 5.0);
        let len = (correction.x * correction.x + correction.z * correction.z).sqrt();
        let (nx, nz) = if len > 0.0001 {
            (correction.x / len, correction.z / len)
        } else {
            (0.0, 0.0)
        };
        let v = self.physical_velocity();
        let dot = v.x * nx + v.z * nz;
        if dot > 0.25 {
            return false;
        }
        if dot < 0.0 {
            let mag = (-dot).sqrt();
            self.apply_motive_force(
                glam::Vec3::new(nx * mag * mass, 0.0, nz * mag * mass),
                frame,
            );
        }
        self.apply_motive_force(correction, frame);
        true
    }

    /// Grid-less fallback for `Object::update_movement` when only `cell_is_cliff`
    /// or `on_invalid_movement_terrain` flags are populated. Delegates to the
    /// exact C++ 3×3 kernel (`fix_invalid_position_with`) treating the forward
    /// half-plane along facing as the invalid region.
    pub fn fix_invalid_position(&mut self, frame: u32) -> bool {
        if self.orders.is_dozer || self.is_kind_of(crate::game_logic::KindOf::Dozer) {
            return false;
        }
        if !self.motion.surface.on_invalid_movement_terrain && !self.motion.surface.cell_is_cliff {
            return false;
        }
        let origin = self.get_position();
        let dir = self.unit_direction_vector_2d();
        self.fix_invalid_position_with(frame, |check| {
            let rel_x = check.x - origin.x;
            let rel_z = check.z - origin.z;
            rel_x * dir.x + rel_z * dir.y < 0.0
        })
    }

    /// C++ PhysicsBehavior::applyMotiveForce.
    ///
    /// Accept full drive force, then limit collisions to lateral forces during
    /// the motive window. A rejected input leaves the current window intact.
    pub fn apply_motive_force(&mut self, force: glam::Vec3, frame: u32) {
        if self.try_apply_force(force, false) {
            self.motion.physics.motive_force_expires = frame.wrapping_add(MOTIVE_FRAMES_RESIDUAL);
        }
    }

    /// C++ PhysicsBehavior::resetDynamicPhysics.
    pub fn reset_dynamic_physics(&mut self) {
        self.motion.physics.pending_velocity_change = glam::Vec3::ZERO;
        self.motion.physics.last_velocity_change = glam::Vec3::ZERO;
        if let Some(body) = &mut self.motion.loose {
            body.rest();
        }
        self.set_physical_velocity(glam::Vec3::ZERO);
        self.motion.shock.clear_rotation_rates();
        self.motion.physics.physics_turning = PhysicsTurningType::TurnNone;
    }

    /// Last tick’s pending change in world velocity, before gravity and friction.
    #[must_use]
    pub fn previous_velocity_change(&self) -> glam::Vec3 {
        self.motion.physics.last_velocity_change
    }

    /// Apply pending impulses, gravity and friction once. Record the
    /// pre-gravity velocity change for presentation before integration.
    pub(in crate::game_logic) fn integrate_physics_force_phase(&mut self, frame: u32) {
        self.integrate_force_with_grip(frame, 1.);
    }

    pub(in crate::game_logic) fn integrate_force_with_grip(&mut self, frame: u32, grip: f32) {
        self.integrate_force_with_contact(frame, grip, 1.);
    }

    /// `grip` scales a wheel's lateral hold; `drag` scales every ground
    /// friction on a body sliding without a motor (Enhanced debris).
    pub(in crate::game_logic) fn integrate_force_with_contact(
        &mut self,
        frame: u32,
        grip: f32,
        drag: f32,
    ) {
        // PhysicsUpdate.cpp622: previous acceleration excludes this phase's
        // gravity/friction. HELD still clears accumulated acceleration.
        self.motion.physics.last_velocity_change = self.motion.physics.pending_velocity_change;
        if self.is_physics_held() {
            self.motion.physics.pending_velocity_change = glam::Vec3::ZERO;
            return;
        }
        // A blast disables control, not gravity. The same acceleration
        // feeds the swept step for free flight and for stunned actors.
        let gravity = if self.rolling_chassis() && self.is_above_terrain() {
            self.jump_gravity_per_tick_squared()
        } else {
            self.gravity_per_tick_squared()
        };
        self.motion.physics.pending_velocity_change.y += gravity * generals_sim::time::LOGIC_FRAMES_PER_SECOND;
        self.apply_contact_friction(frame, grip, drag);
        self.integrate_physics_velocity();
    }

    pub(in crate::game_logic) fn rolling_chassis(&self) -> bool {
        matches!(
            self.motion.locomotor.loco_appearance,
            LocomotorAppearance::Motorcycle | LocomotorAppearance::WheelsFour
        ) && self.is_alive()
            && self.motion.shock.stun_frames == 0
            && !self.is_physics_held()
            && !self.motion.physics_motion.stick_to_ground
            && !self.motion.physics_motion.allow_to_fall
            && !self.motion.physics_motion.is_in_freefall
    }

    /// Compress the airborne portion of ground travel to half the hang time
    /// for a given drop (distance = 1/2 g t²). Respect the map gravity sign
    /// and scale. Forced falls, cargo drops and wrecks keep normal gravity.
    pub(in crate::game_logic) fn jump_gravity_per_tick_squared(&self) -> f32 {
        self.gravity_per_tick_squared() * 4.0
    }

    // Sample after locomotion, once per logic tick. An order can remain live
    // while a unit waits for a path or pushes against another body.
    pub(in crate::game_logic) fn observe_gait(&mut self, enhanced: bool) {
        let p = self.get_position();
        let feet = glam::Vec2::new(p.x, p.z);
        let max = self.movement.max_speed.max(0.);
        let velocity = self.physical_velocity();
        let measured = self.display.visuals.gait_sample.map_or_else(
            || glam::Vec2::new(velocity.x, velocity.z).length(),
            |last| feet.distance(last.feet) * LOGIC_HZ as f32,
        );
        // Separation can move a planted soldier out and back every other tick.
        // Measure net travel for small corrections, keeping full-speed starts
        // immediate. A reversal then cannot restart a run or turn the launcher.
        let measured = match self.display.visuals.gait_sample {
            Some(last) if enhanced && last.enhanced && measured < 0.45 * max => {
                measured.min(feet.distance(last.previous_feet) * (LOGIC_HZ as f32 * 0.5))
            }
            _ => measured,
        };
        // Starting a stride takes more movement than continuing one.
        // This prevents tiny separation impulses from restarting a run clip.
        let threshold = if enhanced && self.display.visuals.gait_sample.is_some_and(|s| s.stationary >= 3) {
            0.27
        } else {
            0.15
        };
        let stationary = if measured < (threshold * max).max(0.03) {
            self.display.visuals.gait_sample.map_or(0, |last| last.stationary.saturating_add(1))
        } else {
            0
        };
        // A move order can clear before the final braking steps. Never turn
        // teleportation, blast flight or an anchored firing pose into a walk.
        let gait_eligible = self.is_alive() && self.transit.contained_by.is_none()
            && !self.is_shock_stunned() && !self.is_significantly_above_terrain();
        let planted = self.status.attacking
            && (self.status.weapon.aiming || self.status.weapon.firing)
            && measured <= 0.27 * max;
        let stepping = enhanced && self.display.visuals.gait_sample.is_some() && stationary == 0
            && measured <= 1.5 * max && !planted && gait_eligible;
        let walking = stepping || (enhanced && stationary > 0 && stationary < 3
            && self.status.moving && !planted
            && self.display.visuals.gait_sample.is_some_and(|last| last.enhanced && last.walking)
            && gait_eligible);
        // Crowd separation can reverse one step without reversing the march.
        // Follow sustained travel, but leave the weapon in charge while aiming.
        let yaw = self.get_orientation();
        let facing = if enhanced && self.is_alive() && !self.is_shock_stunned()
            && !self.is_significantly_above_terrain() && measured <= 1.5 * max
            && let Some(last) = self.display.visuals.gait_sample
        {
            let aiming = self.status.weapon.aiming || self.status.weapon.firing
                || (self.status.attacking && !stepping);
            let desired = if stepping && !aiming && !self.motion.locomotor.moving_backwards {
                let delta = feet - last.feet;
                (-delta.y).p_atan2(delta.x)
            } else {
                yaw
            };
            let turn = crate::game_logic::weapon_bootstrap::shortest_angle_delta(last.facing, desired);
            let limit = if aiming { 0.38 } else { 0.21 };
            last.facing + (turn * 0.55).clamp(-limit, limit)
        } else {
            yaw
        };
        self.display.visuals.gait_sample = Some(GaitSample {
            enhanced,
            facing,
            previous_feet: self.display.visuals.gait_sample.map_or(feet, |last| last.feet),
            feet, stationary, walking,
            speed: if stationary == 0 { measured.min(max) } else { 0. },
        });
    }

    pub(crate) fn gait_facing(&self) -> f32 {
        self.display.visuals.gait_sample.map_or_else(|| self.get_orientation(), |sample| sample.facing)
    }

    pub(crate) fn observed_stride_speed(&self) -> Option<f32> {
        self.display.visuals.gait_sample.map(|sample| sample.speed)
    }

    /// Keep the firing stance through a brief change of target. This does
    /// not extend the FIRE condition, muzzle flash or the actual shot.
    pub(crate) fn holds_weapon_pose(&self, frame: u32) -> bool {
        self.display.visuals.gait_sample.is_some_and(|s| s.enhanced && s.speed <= 0.27 * self.movement.max_speed)
            && self.armament.firing.fire_intent_count > 0 && frame.wrapping_sub(self.armament.firing.last_fire_frame) < 10
            && self.is_alive() && self.transit.contained_by.is_none()
            && !self.is_shock_stunned() && !self.is_significantly_above_terrain()
    }

    pub(crate) fn visually_moving(&self) -> bool {
        self.display.visuals.gait_sample.map_or(self.status.moving, |sample| {
            if sample.enhanced && (!self.is_alive() || self.is_shock_stunned()
                || (self.status.attacking && (self.status.weapon.aiming || self.status.weapon.firing)
                    && sample.speed <= 0.27 * self.movement.max_speed))
            {
                return false;
            }
            if sample.enhanced {
                sample.walking
            } else {
                self.status.moving && sample.stationary < 3
            }
        })
    }

    pub(crate) fn attacking_for_draw(&self, braced: bool) -> bool {
        // Pursuit alone is not an attack pose. Enhanced stationary pursuit
        // must not satisfy sparse aliases such as MOVING ATTACKING; keep the
        // attack pose only while actually striding, aiming/firing, or inside
        // a weapon cycle. Classic and unsampled objects retain the legacy flag.
        braced
            || (self.status.attacking
                && (!self.display.visuals.gait_sample.is_some_and(|s| s.enhanced)
                    || self.visually_moving()
                    || self.status.weapon.aiming
                    || self.status.weapon.firing
                    || matches!(
                        self.armament.firing.weapon_fire_status,
                        crate::game_logic::WeaponFireStatus::PreAttack
                            | crate::game_logic::WeaponFireStatus::BetweenFiringShots
                            | crate::game_logic::WeaponFireStatus::ReloadingClip
                    )))
    }

    /// Consume only the pending velocity change. Countermeasures do this
    /// before starting their own flight without stepping gravity or friction.
    pub fn apply_pending_velocity_change(&mut self) {
        self.integrate_physics_velocity();
        self.motion.physics.pending_velocity_change = glam::Vec3::ZERO;
    }
    fn integrate_physics_velocity(&mut self) {
        self.integrate_physics_delta_velocity(self.motion.physics.pending_velocity_change, true);
    }
    fn integrate_physics_delta_velocity(&mut self, delta: glam::Vec3, vertical: bool) {
        self.add_velocity(delta);
        if vertical {
            let tiny_y = 0.001 * generals_sim::time::LOGIC_FRAMES_PER_SECOND;
            let velocity = self.physical_velocity();
            if velocity.y.abs() < tiny_y {
                self.set_physical_velocity(velocity.with_y(0.));
            }
        }
    }
    /// Existing native horizontal marching remains in its current phase.
    /// It must not consume an unrelated pending vertical/bounce force or age
    /// the Physics motive window before the actual Physics operation.
    fn apply_horizontal_velocity_change(&mut self) {
        self.integrate_physics_delta_velocity(
            glam::Vec3::new(self.motion.physics.pending_velocity_change.x, 0., self.motion.physics.pending_velocity_change.z),
            false,
        );
        self.motion.physics.pending_velocity_change.x = 0.;
        self.motion.physics.pending_velocity_change.z = 0.;
    }

    /// Read the solver's current speed, even between impulses and pose publication.
    pub fn velocity_magnitude(&self) -> f32 {
        self.physical_velocity().length()
    }

    /// Signed speed along the hull. Sideways slip never advances the throttle.
    pub fn forward_speed_2d(&self) -> f32 {
        let v = self.physical_velocity();
        glam::Vec2::new(v.x, v.z).dot(self.unit_direction_vector_2d())
    }

    /// C++ getAerodynamicFriction (clamped).
    pub fn get_aerodynamic_friction(&self) -> f32 {
        self.motion.physics_motion
            .effective_aerodynamic_friction(self.motion.physics.aerodynamic_friction)
    }

    /// C++ getForwardFriction.
    pub fn get_forward_friction(&self) -> f32 {
        self.motion.physics_motion
            .effective_forward_friction(self.motion.physics.forward_friction)
    }

    /// C++ getLateralFriction.
    pub fn get_lateral_friction(&self) -> f32 {
        self.motion.physics_motion
            .effective_lateral_friction(self.motion.physics.lateral_friction)
    }

    /// C++ Thing::isSignificantlyAboveTerrain — height > -(3*3)*gravity.
    pub fn is_significantly_above_terrain(&self) -> bool {
        self.height_treats_as_airborne(self.get_position().y - self.motion.surface.ground_height)
    }

    /// C++ Locomotor.cpp:1005-1008 treatAsAirborne — 3 frames of gravity.
    pub fn height_treats_as_airborne(&self, height_above_surface: f32) -> bool {
        height_above_surface > -(3.0 * 3.0) * self.gravity_per_tick_squared()
    }

    /// C++ DISABLED_HELD: garrisoned / parachute-cargo / prison / Battle Bus hulk.
    pub fn is_physics_held(&self) -> bool {
        self.transit.contained_by.is_some() || self.status.disabled.held
    }

    /// C++ deckTaxiing: DECK_HEIGHT_OFFSET && AI && curSet == LOCOMOTORSET_TAXIING.
    pub fn is_deck_taxiing(&self) -> bool {
        self.has_object_status_bit("DECK_HEIGHT_OFFSET")
            && self
                .get_cur_locomotor_set_token()
                .is_some_and(|set| set.eq_ignore_ascii_case("SET_TAXIING"))
    }

    /// C++ PhysicsBehavior::applyFrictionalForces (host XZ ground).
    pub fn apply_frictional_forces(&mut self, frame: u32) {
        self.apply_contact_friction(frame, 1., 1.);
    }

    fn apply_contact_friction(&mut self, frame: u32, grip: f32, drag: f32) {
        // C++: APPLY_FRICTION2D_WHEN_AIRBORNE || !isSignificantlyAboveTerrain || deckTaxiing
        let use_2d = self.motion.physics_motion.apply_friction_2d_when_airborne
            || !self.is_significantly_above_terrain()
            || self.is_deck_taxiing();

        if use_2d {
            // YPR damping: DEFAULT_LATERAL_FRICTION on shock rates.
            self.motion.shock
                .apply_ypr_damping(1.0 - DEFAULT_LATERAL_FRICTION_RESIDUAL);

            let v = self.physical_velocity();
            // The skid controller already charged surface drag for this
            // tick. Applying the old aircraft friction too would brake twice.
            if self.motion.physics.crash_skid.as_ref().is_some_and(|skid| skid.is_sliding()) {
                return;
            }
            if v.x != 0.0 || v.z != 0.0 {
                let dir = self.unit_direction_vector_2d();
                let mass = self.physics_get_mass();
                let lateral_dot = v.x * (-dir.y) + v.z * dir.x;
                let lat_x = lateral_dot * (-dir.y);
                let lat_z = lateral_dot * dir.x;
                let tracked = self.motion.locomotor.loco_appearance == LocomotorAppearance::Treads;
                let bite = crate::game_logic::ground_surface::sliding_bite(grip, lateral_dot, tracked);
                // Terrain can more than double the authored damping. Limit the
                // combined force on each axis so drag cannot reverse a slide.
                let max_damping = mass * generals_sim::physics_motion::MAX_FRICTION;
                let lf = (mass * self.get_lateral_friction() * bite * drag).clamp(0., max_damping);
                let mut accel = glam::Vec3::new(-(lf * lat_x), 0.0, -(lf * lat_z));
                if !self.is_motive(frame) {
                    let forward_dot = v.x * dir.x + v.z * dir.y;
                    let fwd_x = forward_dot * dir.x;
                    let fwd_z = forward_dot * dir.y;
                    let ff = (mass * self.get_forward_friction() * drag).clamp(0., max_damping);
                    accel.x += -(ff * fwd_x);
                    accel.z += -(ff * fwd_z);
                }
                self.apply_physics_force(accel, frame);
            }
        } else {
            let aero = -self.get_aerodynamic_friction();
            let v = self.physical_velocity();
            self.queue_velocity_change(v * aero);
            let d = 1.0 + aero;
            self.motion.shock.apply_ypr_damping(d);
        }
    }

    /// C++ PhysicsBehavior::transferVelocityTo.
    pub fn transfer_velocity_to(&self, other: &mut Object) {
        other.add_velocity(self.physical_velocity());
    }

    pub fn add_velocity(&mut self, vel: glam::Vec3) {
        if let Some(body) = &mut self.motion.loose {
            // A push uses the solver's speed cap and sleep rules.
            if !(body.velocity + vel).length_squared().is_finite() {
                return;
            }
            body.push(vel, glam::Vec3::ZERO);
            self.publish_loose_velocity();
        } else {
            self.set_physical_velocity(self.movement.velocity + vel);
        }
    }
}

#[cfg(test)]
#[path = "physics/pivot_source_owner_tests.rs"]
mod pivot_source_owner_tests;

#[cfg(test)]
#[path = "physics/source_thrust_owner_tests.rs"]
mod source_thrust_owner_tests;

#[cfg(test)]
mod source_lift_cap_tests {
    use super::*;
    fn admitted(healthy: f32, damaged: f32) -> Object {
        let mut template = game_engine::common::ini::ini_locomotor::LocomotorTemplate::new(
            "TypedLiftFixture".into(),
        );
        template
            .surfaces
            .add_surface(game_engine::common::ini::ini_locomotor::LocomotorSurfaceTypeMask::AIR);
        template.lift = healthy;
        template.lift_damaged = damaged;
        let binding =
            generals_sim::object::locomotor_definition::admit_locomotor_definition(&template)
                .unwrap();
        let mut object = Object::new(
            ThingTemplate::new("TypedLiftActor"),
            ObjectId(91),
            Team::USA,
        );
        crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(&mut object, &binding);
        object
    }
    #[test]
    fn lift_controller_leaves_invalid_speed_for_contact_rejection() {
        let mut body = admitted(4., 4.);
        body.set_position(glam::Vec3::Y * 300.);
        body.movement.velocity.y = f32::NAN;
        assert_eq!(body.lift_per_tick_squared(300., 30.), 0.);
        body.tick_physics_motion_step(1, 0., &mut Default::default());
        assert!(body.status.destroyed);
        assert!(body.get_position().is_finite());
    }

    fn hover_fixture(height: f32, goal: f32, incoming: f32) -> Object {
        let mut body = admitted(4., 4.);
        body.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
        body.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::SurfaceRelativeHeight;
        body.motion.locomotor.loco_preferred_height = goal;
        body.motion.locomotor.loco_preferred_height_damping = 1.;
        body.motion.locomotor.speed_limit_z = 1.;
        body.motion.locomotor.max_lift = 4.;
        body.motion.physics.aerodynamic_friction = 0.;
        body.motion.physics.physics_mass = 2.;
        body.set_position(glam::Vec3::Y * height);
        body.set_physical_velocity(glam::Vec3::Y * incoming);
        body
    }

    #[test]
    fn controlled_descent_settles_at_target_without_a_rebound() {
        let mut body = hover_fixture(30.5, 30., -60.);
        for frame in 1..=4 {
            assert!(body.handle_behavior_z(0., None, frame));
            body.tick_physics_motion_step(frame, 0., &mut Default::default());
            assert!((body.get_position().y - 30.).abs() < 1e-4);
            let expected = if frame == 1 { -15. } else { 0. };
            assert!((body.movement.velocity.y - expected).abs() < 1e-4);
        }
    }

    #[test]
    fn controlled_descent_brakes_to_a_signed_limit_without_reversing() {
        for (height, goal, incoming, expected) in [
            (300., 30., -60., -30.),
            (300., 30., -30., -30.),
            (30., 300., 0., 30.),
        ] {
            let mut body = hover_fixture(height, goal, incoming);
            for frame in 1..=3 {
                assert!(body.handle_behavior_z(0., None, frame));
                body.tick_physics_motion_step(frame, 0., &mut Default::default());
                let y = height + frame as f32 * expected / 30.;
                assert!((body.get_position().y - y).abs() < 1e-4, "{incoming} at frame {frame}");
                assert!((body.movement.velocity.y - expected).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn actual_admitted_lift_definition_zero_damage_and_runtime_cap_are_distinct() {
        let mut object = admitted(0.2, 0.);
        assert_eq!(
            object.motion.locomotor.max_lift,
            crate::game_logic::locomotor_bootstrap::DEFAULT_HOST_LIFT_CAP
        );
        assert_eq!(object.max_lift_per_tick_squared(), 0.2);
        object.active_body_ledger.body_damage_state = generals_sim::object::BodyDamageType::ReallyDamaged;
        assert_eq!(
            object.max_lift_per_tick_squared(),
            0.,
            "explicit damaged zero is not invented half healthy lift"
        );
        object.active_body_ledger.body_damage_state = generals_sim::object::BodyDamageType::Pristine;
        object.motion.locomotor.max_lift = 0.05;
        assert_eq!(object.max_lift_per_tick_squared(), 0.05);
        assert_eq!(
            object
                .motion
                .locomotor
                .selected_locomotor_definition
                .as_deref()
                .unwrap()
                .max_lift,
            0.2
        );
    }
    #[test]
    fn actual_admitted_damaged_lift_can_exceed_healthy_until_source_cap() {
        let mut object = admitted(0.1, 0.3);
        object.active_body_ledger.body_damage_state = generals_sim::object::BodyDamageType::ReallyDamaged;
        assert_eq!(object.max_lift_per_tick_squared(), 0.3);
        object.motion.locomotor.max_lift = 0.25;
        assert_eq!(object.max_lift_per_tick_squared(), 0.25);
    }
}
