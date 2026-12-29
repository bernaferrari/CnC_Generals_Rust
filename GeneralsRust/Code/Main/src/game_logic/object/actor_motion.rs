//! How a unit traverses the map and responds to force.
use super::*;
use generals_sim::object::locomotor::FinalPosition;

/// Terrain samples and the resulting support and water state.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SurfaceContact {
    /// Host TerrainLogic::isCliffCell residual for stun destruction (set by world).
    #[serde(default)]
    pub cell_is_cliff: bool,
    /// Host TerrainLogic::isUnderwater residual for stun destruction (set by world).
    #[serde(default)]
    pub cell_is_underwater: bool,
    /// Cached `(pos.x.to_bits(), pos.z.to_bits(), water_revision)` of the last
    /// `refresh_surface_cells_and_water_edge_damage` sample so stationary objects
    /// skip redundant `PolygonTrigger::point_in_trigger_int` queries each frame.
    #[serde(skip)]
    pub(crate) last_surface_sample: Option<(u32, u32, u64)>,
    /// C++ OVER_WATER model condition (hover).
    #[serde(default)]
    pub over_water: bool,
    /// Host residual: position is on invalid pathfind cell (set by world).
    #[serde(default)]
    pub on_invalid_movement_terrain: bool,
    /// Terrain ground height residual at object XY (presentation / FOW residual).
    #[serde(default)]
    pub ground_height: f32,
    /// True when ground_height came from terrain sample (not default 0).
    #[serde(default)]
    pub ground_height_from_terrain: bool,
}

/// Collision admission, landing response, and crush interactions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollisionResponse {
    /// C++ PhysicsBehaviorModuleData::m_killWhenRestingOnGround.
    #[serde(default)]
    pub kill_when_resting_on_ground: bool,
    /// C++ PhysicsBehaviorModuleData::m_minFallSpeedForDamage.
    #[serde(default = "default_min_fall_speed_for_damage")]
    pub min_fall_speed_for_damage: f32,
    /// C++ PhysicsBehaviorModuleData::m_fallHeightDamageFactor.
    #[serde(default = "default_fall_height_damage_factor")]
    pub fall_height_damage_factor: f32,
    /// C++ IMMUNE_TO_FALLING_DAMAGE (projectiles / special).
    #[serde(default)]
    pub immune_to_falling_damage: bool,
    /// The last time the object hit the ground hard.
    #[serde(default)]
    pub landing_bounce: Rare<LandingBounce>,
    /// C++ ThingTemplate CrusherLevel.
    #[serde(default)]
    pub crusher_level: u8,
    /// C++ ThingTemplate CrushableLevel (default 255 = uncrushable).
    #[serde(default = "default_crushable_level")]
    pub crushable_level: u8,
    /// C++ `findModule("SquishCollide")` (Object.cpp:1133).
    #[serde(default)]
    pub has_squish_collide: bool,
    /// C++ PhysicsBehavior collision-interaction (`m_currentOverlap`,
    /// `m_previousOverlap`, `m_ignoreCollisionsWith`, `m_lastCollidee`).
    #[serde(default)]
    pub collision_interaction: generals_sim::collision_interaction::CollisionInteractionState,
    /// C++ PhysicsBehaviorModuleData m_allowCollideForce (default true).
    #[serde(default = "default_true")]
    pub allow_collide_force: bool,
    /// C++ AIUpdate m_canPathThroughUnits.
    #[serde(default)]
    pub can_path_through_units: bool,
    /// C++ AIUpdate m_ignoreCollisionsUntil frame (0 = inactive).
    #[serde(default)]
    pub ignore_collisions_until_frame: u32,
    /// Enhanced ground response under this body for the contact about to
    /// run, as a change to the authored stiffness (0 = authored). Stamped
    /// from world state before every contact step; never saved.
    #[serde(skip)]
    pub(crate) ground_rebound_bias: f32,
}

impl CollisionResponse {
    pub(super) fn from_template(template: &ThingTemplate, has_squish_collide: bool) -> Self {
        let crusher_level = template.physics.crusher_level;
        let crushable_level = template.physics.crushable_level;
        let kill_when_resting_on_ground = template.physics.kill_when_resting_on_ground;
        let min_fall_speed_for_damage = if template.physics.min_fall_speed_for_damage.is_finite()
            && template.physics.min_fall_speed_for_damage > 0.0
        {
            template.physics.min_fall_speed_for_damage
        } else {
            Object::fall_speed_per_tick_from_height(40.0)
        };
        let fall_height_damage_factor = if template.physics.fall_height_damage_factor.is_finite() {
            template.physics.fall_height_damage_factor
        } else {
            1.0
        };
        let allow_collide_force = template.physics.allow_collide_force;
        Self {
            kill_when_resting_on_ground,
            min_fall_speed_for_damage,
            fall_height_damage_factor,
            immune_to_falling_damage: false,
            landing_bounce: Default::default(),
            crusher_level,
            crushable_level,
            has_squish_collide,
            collision_interaction: Default::default(),
            allow_collide_force,
            can_path_through_units: false,
            ignore_collisions_until_frame: 0,
            ground_rebound_bias: 0.,
        }
    }
}

/// Obstruction history and the decision to retry a route.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockedMovement {
    /// C++ AIUpdate m_isBlocked.
    #[serde(default)]
    pub is_blocked: bool,
    /// C++ AIUpdate m_isBlockedAndStuck.
    #[serde(default)]
    pub is_blocked_and_stuck: bool,
    /// C++ `AIUpdateInterface::m_retryPath`. Set when `findClosestPath` supplied the route.
    #[serde(default)]
    pub retry_path: bool,
    /// C++ `AIInternalMoveToState::m_tryOneMoreRepath`.
    #[serde(default)]
    pub try_one_more_repath: bool,
    /// C++ AIUpdate m_curMaxBlockedSpeed (world units / frame).
    #[serde(default)]
    pub cur_max_blocked_speed: f32,
    /// C++ AIUpdate getNumFramesBlocked.
    #[serde(default)]
    pub num_frames_blocked: u32,
    /// Where this unit last got somewhere, and for how many frames it has
    /// wanted to move on since. See [`Object::standstill`].
    #[serde(default)]
    pub(crate) standstill: (Vec3, u16),
    /// Frame and rate in radians a second of the last turn while driving.
    #[serde(skip)]
    pub(crate) spin: (u32, f32),
    /// C++ AIUpdate m_bumpSpeedLimit (FAST_AS_POSSIBLE = 999999).
    #[serde(default = "default_fast_as_possible")]
    pub bump_speed_limit: f32,
    /// C++ AIUpdateInterface::m_ignoreObstacleID.
    #[serde(default)]
    pub ignored_obstacle_id: Option<ObjectId>,
    /// C++ ObjectRepulsorHelper: frames remaining until REPULSOR clears.
    /// 0 while inactive or for permanent script-set repulsor (no auto-clear).
    #[serde(default)]
    pub repulsor_until_frame: u32,
}

impl Default for BlockedMovement {
    fn default() -> Self {
        Self {
            is_blocked: false,
            is_blocked_and_stuck: false,
            retry_path: false,
            try_one_more_repath: false,
            cur_max_blocked_speed: 0.0,
            num_frames_blocked: 0,
            standstill: (glam::Vec3::ZERO, 0),
            spin: (0, 0.),
            bump_speed_limit: 999_999.0,
            ignored_obstacle_id: None,
            repulsor_until_frame: 0,
        }
    }
}

/// Body mass, friction and pending changes in velocity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BodyPhysics {
    /// Immutable definitions bound by the receiving factory/load candidate.
    #[serde(
        skip,
        default = "crate::game_logic::physics_rules::default_host_physics_rules"
    )]
    pub(crate) physics_rules: crate::game_logic::physics_rules::PhysicsContentRules,
    /// C++ PhysicsBehavior m_mass.
    #[serde(default = "default_physics_mass")]
    pub physics_mass: f32,
    /// C++ OpenContain::getContainedItemsMass cache (sum of rider getMass).
    #[serde(default)]
    pub contained_items_mass: f32,
    /// Pending change in world velocity (units/second) for this logic tick.
    pub pending_velocity_change: glam::Vec3,
    /// Previous tick’s change in world velocity, retained for locomotor visuals.
    pub(crate) last_velocity_change: glam::Vec3,
    /// C++ PhysicsBehavior::m_motiveForceExpires, an absolute logic frame.
    #[serde(default)]
    pub motive_force_expires: u32,
    /// C++ PhysicsBehaviorModuleData m_forwardFriction (per frame).
    #[serde(default = "default_forward_friction")]
    pub forward_friction: f32,
    /// C++ m_lateralFriction (per frame).
    #[serde(default = "default_lateral_friction")]
    pub lateral_friction: f32,
    /// C++ m_ZFriction (per frame).
    #[serde(default = "default_z_friction")]
    pub z_friction: f32,
    /// C++ m_aerodynamicFriction (per frame).
    #[serde(default)]
    pub aerodynamic_friction: f32,
    /// C++ PhysicsBehaviorModuleData m_centerOfMassOffset.
    #[serde(default)]
    pub center_of_mass_offset: f32,
    /// C++ m_pitchRollYawFactor (default 2.0).
    #[serde(default = "default_pitch_roll_yaw_factor")]
    pub pitch_roll_yaw_factor: f32,
    /// C++ PhysicsBehavior m_turning.
    #[serde(default)]
    pub physics_turning: PhysicsTurningType,
    /// Running to a firing spot: squeezes past friends on foot. Never saved.
    pub slipping: bool,
    /// Enhanced crash skid of a wreck that touched down at speed.
    #[serde(default)]
    pub crash_skid: Option<Box<crate::game_logic::crash_skid::CrashSkid>>,
}

impl BodyPhysics {
    pub(super) fn from_template(template: &ThingTemplate) -> Self {
        let pitch_roll_yaw_factor =
            if template.physics.pitch_roll_yaw_factor.is_finite() && template.physics.pitch_roll_yaw_factor > 0.0 {
                template.physics.pitch_roll_yaw_factor
            } else {
                2.0
            };
        let physics_mass = template.physics.physics_mass.max(1.0e-4);
        let forward_friction = template.physics.forward_friction;
        let lateral_friction = template.physics.lateral_friction;
        let z_friction = template.physics.z_friction;
        let aerodynamic_friction = template.physics.aerodynamic_friction;
        let center_of_mass_offset = template.physics.center_of_mass_offset;
        Self {
            physics_rules: crate::game_logic::physics_rules::default_host_physics_rules(),
            physics_mass,
            contained_items_mass: 0.0,
            pending_velocity_change: glam::Vec3::ZERO,
            last_velocity_change: glam::Vec3::ZERO,
            motive_force_expires: 0,
            forward_friction,
            lateral_friction,
            z_friction,
            aerodynamic_friction,
            center_of_mass_offset,
            pitch_roll_yaw_factor,
            physics_turning: PhysicsTurningType::TurnNone,
            slipping: false,
            crash_skid: None,
        }
    }
}

/// Selected locomotor and its current steering and speed limits.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocomotorState {
    /// C++ LocomotorSurfaceTypeMask (default by KindOf).
    #[serde(default)]
    pub locomotor_surfaces: u32,
    /// C++ LocomotorSet member names for the current SET_* (surface-switched).
    #[serde(default)]
    pub locomotor_set_names: Vec<String>,
    /// C++ AIUpdate m_curLocomotor template name.
    #[serde(default)]
    pub cur_locomotor_name: Option<String>,
    /// Immutable effective selected definition. Runtime template projections
    /// and KindOf surface fallbacks cannot substitute for this owner.
    #[serde(skip)]
    pub(crate) selected_locomotor_definition:
        Option<generals_sim::object::locomotor_definition::LocomotorDefinition>,
    /// C++ Locomotor IS_BRAKING flag.
    #[serde(default)]
    pub is_braking: bool,
    /// C++ Locomotor m_brakingFactor.
    #[serde(default = "default_one_f32")]
    pub braking_factor: f32,
    /// Effective Locomotor braking deceleration (units/sec², host Movement space).
    #[serde(default = "default_braking")]
    pub braking: f32,
    /// C++ Locomotor m_behaviorZ.
    #[serde(default)]
    pub loco_behavior_z: LocomotorBehaviorZ,
    /// C++ Locomotor m_preferredHeight (world Y).
    #[serde(default)]
    pub loco_preferred_height: f32,
    /// C++ preferredHeightDamping (0..1).
    #[serde(default = "default_one_f32")]
    pub loco_preferred_height_damping: f32,
    /// C++ MAINTAIN_POS_IS_VALID + m_maintainPos.
    #[serde(default)]
    pub maintain_pos_valid: bool,
    #[serde(default)]
    pub maintain_pos: Option<glam::Vec3>,
    /// C++ Locomotor appearance.
    #[serde(default)]
    pub loco_appearance: LocomotorAppearance,
    /// C++ m_minTurnSpeed (host units/sec).
    #[serde(default)]
    pub min_turn_speed: f32,
    /// C++ m_minSpeed (host units/sec).
    #[serde(default)]
    pub min_speed: f32,
    /// C++ `AIUpdateInterface::m_locomotorGoalType`.
    #[serde(default)]
    pub locomotor_goal_type: LocoGoalType,
    /// C++ `m_locomotorGoalData.x` when the goal is ANGLE.
    #[serde(default)]
    pub locomotor_goal_angle: f32,
    /// C++ ULTRA_ACCURATE flag.
    #[serde(default)]
    pub ultra_accurate: bool,
    /// C++ MOVING_BACKWARDS.
    #[serde(default)]
    pub moving_backwards: bool,
    /// C++ `Locomotor::DOING_THREE_POINT_TURN` (`Locomotor.h:405`).
    #[serde(default)]
    pub doing_three_point_turn: bool,
    /// C++ NO_SLOW_DOWN_AS_APPROACHING_DEST.
    #[serde(default)]
    pub no_slow_down_as_approaching_dest: bool,
    /// C++ LocomotorTemplate m_circlingRadius (0 = use min turn radius).
    #[serde(default)]
    pub circling_radius: f32,
    /// C++ PRECISE_Z_POS flag.
    #[serde(default)]
    pub precise_z_pos: bool,
    /// C++ LocomotorTemplate::m_maxThrustAngle (radians, parseAngleReal).
    #[serde(default)]
    pub max_thrust_angle: f32,
    /// C++ m_turnPivotOffset (-1 rear, 0 center, 1 front).
    #[serde(default)]
    pub turn_pivot_offset: f32,
    /// C++ m_wanderWidthFactor (0 = off).
    #[serde(default)]
    pub wander_width_factor: f32,
    /// C++ m_angleOffset residual for wander.
    #[serde(default)]
    pub wander_angle_offset: f32,
    /// C++ m_offsetIncrement.
    #[serde(default)]
    pub wander_offset_increment: f32,
    /// C++ OFFSET_INCREASING flag.
    #[serde(default)]
    pub wander_offset_increasing: bool,
    /// C++ Locomotor downhill-only (ski / sled).
    #[serde(default)]
    pub downhill_only: bool,
    /// C++ Locomotor FLAG_CLIMBING (`Locomotor.cpp:1711-1716`).
    #[serde(default)]
    pub is_climbing: bool,
    /// C++ Locomotor `m_donutTimer` (logic frame).
    #[serde(default = "default_donut_timer")]
    pub donut_timer: u32,
    #[serde(default)]
    /// C++ Locomotor::m_maxLift mutable cap; immutable healthy/damaged
    /// lifting acceleration lives in selected_locomotor_definition.
    pub max_lift: f32,
    /// C++ m_speedLimitZ (vertical speed limit).
    #[serde(default)]
    pub speed_limit_z: f32,
    /// C++ group move speed factor (1.0 = full).
    #[serde(default = "default_one_f32")]
    pub group_speed_factor: f32,
    /// C++ `AIUpdate::m_desiredSpeed`. `999999` is `FAST_AS_POSSIBLE`.
    #[serde(default = "default_fast_as_possible")]
    pub desired_speed: f32,
    /// Frame in which locomotion already integrated horizontal movement.
    /// Prevents the physics phase from advancing a second time on arrival.
    #[serde(skip)]
    pub(crate) horizontal_stepped_frame: Option<u32>,
    /// Token of the locomotor set in use, such as `SET_NORMAL`.
    #[serde(default)]
    pub cur_locomotor_set: Option<String>,
}

impl LocomotorState {
    pub(super) fn new(
        locomotor_set_names: Vec<String>,
        cur_locomotor_name: Option<String>,
    ) -> Self {
        Self {
            locomotor_surfaces: 0,
            cur_locomotor_set: None,
            locomotor_set_names,
            cur_locomotor_name,
            selected_locomotor_definition: None,
            is_braking: false,
            braking_factor: 1.0,
            braking: default_braking(),
            loco_behavior_z: LocomotorBehaviorZ::NoZMotiveForce,
            loco_preferred_height: 0.0,
            loco_preferred_height_damping: 1.0,
            maintain_pos_valid: false,
            maintain_pos: None,
            loco_appearance: LocomotorAppearance::Other,
            min_turn_speed: 0.0,
            min_speed: 0.0,
            locomotor_goal_type: LocoGoalType::None,
            locomotor_goal_angle: 0.0,
            ultra_accurate: false,
            moving_backwards: false,
            doing_three_point_turn: false,
            no_slow_down_as_approaching_dest: false,
            circling_radius: 0.0,
            precise_z_pos: false,
            max_thrust_angle: 0.0,
            turn_pivot_offset: 0.0,
            wander_width_factor: 0.0,
            wander_angle_offset: 0.0,
            wander_offset_increment: 0.0,
            wander_offset_increasing: true,
            downhill_only: false,
            is_climbing: false,
            donut_timer: u32::MAX,
            max_lift: 0.0,
            speed_limit_z: 999999.0,
            group_speed_factor: 1.0,
            desired_speed: 999_999.0,
            horizontal_stepped_frame: None,
        }
    }
}

/// Requested path, pathfinder admission, and waypoint progress.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteIntent {
    /// C++ AIUpdate m_waitingForPath.
    #[serde(default)]
    pub waiting_for_path: bool,
    /// C++ AIUpdate's NONE-goal destination and settle flag.
    #[serde(default)]
    pub final_position: FinalPosition,
    /// C++ `AIUpdateInterface::m_pathExtraDistance`. Contact approach adds
    /// 10 cells so the locomotor does not brake before the hit.
    #[serde(default)]
    pub path_extra_distance: f32,
    /// C++ `AIUpdateInterface::m_pathfindCurCell`, owned by this actor.
    #[serde(default = "default_unset_pathfind_cell")]
    pub pathfind_cur_cell: (i32, i32),
    /// C++ `AIUpdateInterface::m_pathfindGoalCell`. (-1, -1) means unset.
    #[serde(default = "default_unset_pathfind_cell")]
    pub pathfind_goal_cell: (i32, i32),
    /// C++ `Object::m_destinationLayer` for the registered goal.
    #[serde(default = "default_pathfind_layer_ground")]
    pub pathfind_goal_layer: u8,
    /// Whether registration also claimed ground at a bridge end.
    #[serde(default = "default_true")]
    pub pathfind_goal_on_ground: bool,
    /// A completed quick path awaiting the move state's next update.
    #[serde(default)]
    pub(crate) pending_quick_path_goal: bool,
    /// C++ `Locomotor::ALLOW_INVALID_POSITION` (Locomotor.h:398).
    #[serde(default)]
    pub allow_invalid_position: bool,
    /// C++ AIUpdate m_isAttackPath.
    #[serde(default)]
    pub is_attack_path: bool,
    /// C++ exact waypoint path (no pathfind smoothing).
    pub is_exact_path: bool,
    /// C++ m_isApproachPath.
    #[serde(default)]
    pub is_approach_path: bool,
    /// C++ m_isSafePath.
    #[serde(default)]
    pub is_safe_path: bool,
    /// C++ `m_isFinalGoal`. Ctor false. `requestPath` writes it;
    /// `requestApproachPath` forces true; `requestSafePath` forces false.
    #[serde(default)]
    pub is_final_goal: bool,
    /// C++ m_requestedVictimID.
    #[serde(default)]
    pub requested_victim_id: Option<ObjectId>,
    /// C++ `AIUpdateInterface::m_repulsor2` — prior safe-path threat.
    #[serde(default)]
    pub safe_path_repulsor2: Option<ObjectId>,
    /// C++ m_requestedDestination.
    #[serde(default)]
    pub requested_destination: Option<glam::Vec3>,
    /// C++ AIStateMachine goal object: identity, not a copied movement pose.
    #[serde(default)]
    pub(super) movement_goal_object: Option<ObjectId>,
    /// C++ `AIInternalMoveToState::m_pathGoalPosition`. Goal used for the last path.
    #[serde(default)]
    pub path_goal_position: Option<glam::Vec3>,
    /// Move order kept while the unit cannot path (stun, deploy, EMP).
    /// Not `target_position`: that empty-path click is walked as soon as
    /// the unit can move. Reissued through `assign_unit_path`.
    #[serde(default)]
    pub pending_move: Option<glam::Vec3>,
    /// C++ `AIAttackMoveToState::m_retryCount` (ATTACK_RETRY_COUNT=5).
    #[serde(default)]
    pub attack_move_retry_count: i32,
    /// C++ `AIAttackMoveToState::m_frameToSleepUntil`.
    #[serde(default)]
    pub attack_move_sleep_until: u32,
    /// C++ AIUpdateInterface::m_completedWaypoint pathLabel1/2/3.
    #[serde(default)]
    pub completed_waypoint_labels: Vec<String>,
    /// Complementary identity of the exact receiving waypoint. Labels above are
    /// its ordered three slots, not a deduplicated set. TMAI owns this wire data.
    #[serde(skip)]
    pub(crate) completed_waypoint_id: Option<u32>,
    /// Labels of the waypoint path currently being followed; committed on last hop.
    #[serde(default)]
    pub pending_waypoint_labels: Vec<String>,
    #[serde(skip)]
    pub(crate) pending_waypoint_id: Option<u32>,
    /// C++ m_pathTimestamp (frame of last path request).
    #[serde(default)]
    pub path_timestamp: u32,
    /// C++ m_queueForPathFrame: absolute logic frame of the retry (0 = idle).
    #[serde(default)]
    pub queue_for_path_frame: u32,
    /// C++ Locomotor::m_closeEnoughDist (`SET_STOPPING_DISTANCE`).
    #[serde(default)]
    pub close_enough_dist: Option<f32>,
    /// Leftover `FLAG_CLOSE_ENOUGH_3D` / C++ `Locomotor::isCloseEnoughDist3D`.
    #[serde(default)]
    pub close_enough_dist_3d: bool,
    /// C++ Object::m_formationID (0 = NO_FORMATION_ID).
    pub formation_id: u32,
    /// C++ Object::m_formationOffset (host XZ → Vec2 x/y).
    pub formation_offset: glam::Vec2,
}

impl Default for RouteIntent {
    fn default() -> Self {
        Self {
            waiting_for_path: false,
            final_position: Default::default(),
            pathfind_cur_cell: (-1, -1),
            pathfind_goal_cell: (-1, -1),
            pathfind_goal_layer: 1,
            pathfind_goal_on_ground: true,
            pending_quick_path_goal: false,
            path_extra_distance: 0.0,
            allow_invalid_position: false,
            is_attack_path: false,
            is_exact_path: false,
            is_approach_path: false,
            is_safe_path: false,
            is_final_goal: false,
            requested_victim_id: None,
            safe_path_repulsor2: None,
            requested_destination: None,
            movement_goal_object: None,
            path_goal_position: None,
            pending_move: None,
            attack_move_retry_count: 0,
            attack_move_sleep_until: 0,
            completed_waypoint_labels: Vec::new(),
            completed_waypoint_id: None,
            pending_waypoint_labels: Vec::new(),
            pending_waypoint_id: None,
            path_timestamp: 0,
            queue_for_path_frame: 0,
            close_enough_dist: None,
            close_enough_dist_3d: false,
            formation_id: 0,
            formation_offset: glam::Vec2::ZERO,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_and_collision_apply_only_their_authored_fallbacks() {
        let mut template = ThingTemplate::new("FallingVehicle");
        template.physics.physics_mass = 0.0;
        template.physics.pitch_roll_yaw_factor = f32::INFINITY;
        template.physics.min_fall_speed_for_damage = -1.0;
        template.physics.fall_height_damage_factor = f32::NAN;
        template.physics.forward_friction = 0.375;
        template.physics.allow_collide_force = false;

        let physics = BodyPhysics::from_template(&template);
        let collision = CollisionResponse::from_template(&template, true);
        assert_eq!(physics.physics_mass, 1.0e-4);
        assert_eq!(physics.pitch_roll_yaw_factor, 2.0);
        assert_eq!(physics.forward_friction, 0.375);
        assert_eq!(
            collision.min_fall_speed_for_damage,
            Object::fall_speed_per_tick_from_height(40.0)
        );
        assert_eq!(collision.fall_height_damage_factor, 1.0);
        assert!(!collision.allow_collide_force);
        assert!(collision.has_squish_collide);

        template.physics.physics_mass = 7.5;
        template.physics.pitch_roll_yaw_factor = 2.5;
        template.physics.min_fall_speed_for_damage = 8.0;
        template.physics.fall_height_damage_factor = 0.0;
        let actor = Object::new(template, ObjectId(1), Team::USA);
        assert_eq!(actor.motion.physics.physics_mass, 7.5);
        assert_eq!(actor.motion.physics.pitch_roll_yaw_factor, 2.5);
        assert_eq!(actor.motion.collision.min_fall_speed_for_damage, 8.0);
        assert_eq!(actor.motion.collision.fall_height_damage_factor, 0.0);
        assert!(!actor.motion.collision.allow_collide_force);
    }
}
