//! Adapter from simulation missile motion to receiving objects and terrain.
use super::*;
use crate::game_logic::{
    ScriptPresentationEffects, game_logic::FlightTerrainView, partition_manager::PartitionManager,
};
use generals_sim::combat::missile_motion::{MissileBody, MissileBodyState};
use generals_sim::time::LOGIC_FRAMES_PER_SECOND;

pub(super) use generals_sim::combat::missile_motion::MissileSteering;

use generals_sim::combat::missile_launch::{
    MissileLaunchFacts, MissileLaunchLocomotorFacts, missile_launch_plan,
};

pub(in crate::game_logic) struct LaunchedMissileMotion {
    pub(in crate::game_logic) motion: MissileMotion,
    pub(in crate::game_logic) pose: glam::Mat4,
    pub(in crate::game_logic) position: Vec3,
    pub(in crate::game_logic) velocity: Vec3,
}

// The retail artillery platform fires an explosive shell with MissileAIUpdate.
// Ordinary guided units can recover from contact high above their goal.
pub(super) fn is_artillery_locomotor(name: &str) -> bool {
    name.eq_ignore_ascii_case("NuclearCannonShellLocomotor")
}

pub(super) fn first_shell_contact(
    start: Vec3,
    end: Vec3,
    ground: impl Fn(Vec3) -> f32,
) -> Option<(f32, Vec3)> {
    // Sample inside a terrain cell even when both ends clear a narrow crest.
    // Allow a shot born at grade to lift away before accepting a crossing.
    let steps = (start.distance(end) / 2.5).ceil().clamp(1.0, 64.0) as usize;
    let at_grade = start.y <= ground(start);
    let mut low = start;
    let mut low_time = 0.;
    for i in 1..=steps {
        let mut high_time = i as f32 / steps as f32;
        let mut high = start.lerp(end, high_time);
        let clear = high.y > ground(high);
        if i == 1 && at_grade && !clear {
            return Some((0., Vec3::new(low.x, ground(low), low.z)));
        }
        if !clear {
            for _ in 0..8 {
                let mid = low.lerp(high, 0.5);
                let time = (low_time + high_time) * 0.5;
                if mid.y > ground(mid) {
                    low_time = time;
                    low = mid;
                } else {
                    high_time = time;
                    high = mid;
                }
            }
            high.y = ground(high);
            return Some((high_time, high));
        }
        low = high;
        low_time = high_time;
    }
    None
}

pub(crate) fn launch(
    actor: &mut Object,
    profile: &crate::game_logic::projectile_definitions::ProjectileProfile,
    transform: glam::Mat4,
    launcher_velocity_per_second: Vec3,
    inherited_velocity_per_frame: Option<Vec3>,
    target: Vec3,
    weapon_speed: f32,
    frame: u32,
) -> Option<LaunchedMissileMotion> {
    let locomotor = profile.locomotor.as_ref()?;
    let launch = profile.missile_launch.as_ref()?;
    let physics = profile
        .behaviors
        .iter()
        .find_map(|module| module.physics.as_ref())?;
    // Retain the authored identity of the exact selected binding so Object
    // load-postprocess can rebind its immutable locomotor facts.
    let locomotor_name = profile
        .locomotor_sets
        .iter()
        .find(|set| set.name.eq_ignore_ascii_case("SET_NORMAL"))?
        .members
        .iter()
        .find(|(_, binding)| binding.as_ref() == Some(locomotor))
        .map(|(name, _)| name.as_str())?;
    if actor.motion.locomotor.cur_locomotor_name.as_deref() != Some(locomotor_name) {
        actor.motion.locomotor.cur_locomotor_name = Some(locomotor_name.to_owned());
    }
    crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(actor, locomotor);
    actor.motion.physics.physics_rules.gravity = profile.gravity;
    actor.motion.physics.physics_mass = physics.mass;
    actor.motion.physics.forward_friction = physics.forward_friction;
    actor.motion.physics.lateral_friction = physics.lateral_friction;
    actor.motion.physics.z_friction = physics.z_friction;
    actor.motion.physics.aerodynamic_friction = physics.aerodynamic_friction;

    // A missing barrel pose falls back to the platform's chassis. That
    // points across the ground for the entire initial no-turn distance.
    // Preserve the muzzle origin and a valid raised barrel, but restore a
    // rising tangent toward the aim point for a flat or reversed launch.
    let mut transform = transform;
    if is_artillery_locomotor(locomotor_name) {
        let origin = transform.w_axis.truncate();
        let delta = target - origin;
        let forward = transform.x_axis.truncate();
        if let Some(horizontal) = Vec3::new(delta.x, 0.0, delta.z).try_normalize()
            && (forward.y <= 0.0 || forward.dot(horizontal) <= 0.0)
        {
            let direction = (horizontal + Vec3::Y * 0.75).normalize();
            transform = projectile_forward_transform(origin, direction);
        }
    }

    // Weapon.cpp:952 and MissileAIUpdate.cpp:213-245 consume the raw
    // projectileDestination. The caller deliberately supplies
    // flight_runtime.original_target_pos rather than the height-lifted MoveTo
    // goal installed by AIMoveToState::onEnter.
    let plan = missile_launch_plan(MissileLaunchFacts {
        transform,
        target_position: target,
        launcher_velocity_per_second,
        inherited_velocity_per_frame,
        authored_initial_velocity_per_second: launch.initial_velocity_per_frame
            * LOGIC_FRAMES_PER_SECOND,
        use_weapon_speed: launch.use_weapon_speed,
        weapon_speed_per_second: weapon_speed,
        has_physics: true,
        mass: actor.physics_get_mass(),
        gravity: profile.gravity,
        distance_before_turning: launch.distance_before_turning,
        distance_before_diving: launch.distance_before_diving,
        locomotor: MissileLaunchLocomotorFacts {
            max_speed_per_second: actor.movement.max_speed,
            max_speed_damaged_per_second: actor.movement.max_speed_damaged,
            acceleration_per_second2: actor.movement.acceleration,
            acceleration_damaged_per_second2: actor.movement.acceleration_damaged,
        },
    })?;

    if let Some(velocity) = plan.starting_velocity {
        actor.set_physical_velocity(velocity);
    }
    if let Some(force) = plan.inherited_motive_force {
        actor.apply_motive_force(force, frame);
    }
    actor.movement.max_speed = plan.locomotor.max_speed_per_second;
    actor.movement.max_speed_damaged = plan.locomotor.max_speed_damaged_per_second;
    actor.movement.acceleration = plan.locomotor.acceleration_per_second2;
    actor.movement.acceleration_damaged = plan.locomotor.acceleration_damaged_per_second2;
    if let Some(force) = plan.initial_motive_force {
        actor.apply_motive_force(force, frame);
    }
    Some(LaunchedMissileMotion {
        motion: plan.motion,
        pose: plan.pose,
        position: actor.get_position(),
        velocity: actor.movement.velocity,
    })
}

struct ObjectMissileBody<'actor, 'terrain, 'world, 'effects, 'recipient> {
    actor: &'actor mut Object,
    terrain: Option<&'terrain FlightTerrainView<'world>>,
    effects: &'effects mut ScriptPresentationEffects<'recipient>,
}

impl MissileBody for ObjectMissileBody<'_, '_, '_, '_, '_> {
    fn position(&self) -> Vec3 {
        self.actor.get_position()
    }

    fn state(&mut self) -> MissileBodyState<'_> {
        MissileBodyState {
            movement: &mut self.actor.movement,
            ground_height: &mut self.actor.motion.surface.ground_height,
            was_airborne: &mut self.actor.motion.physics_motion.was_airborne_last_frame,
            precise_elevation: &mut self.actor.motion.locomotor.precise_z_pos,
            preferred_height: self.actor.motion.locomotor.loco_preferred_height,
            min_speed: self.actor.motion.locomotor.min_speed,
            immune_to_falling_damage: self.actor.motion.collision.immune_to_falling_damage,
        }
    }

    fn set_gravity(&mut self, gravity: f32) {
        self.actor.motion.physics.physics_rules.gravity = gravity;
    }

    fn raw_ground(&self, position: Vec3, fallback: f32) -> f32 {
        self.terrain
            .map_or(fallback, |view| view.raw_ground(position, fallback))
    }

    fn highest_surface(&self) -> f32 {
        self.terrain.map_or(self.actor.motion.surface.ground_height, |view| {
            view.highest_surface(self.actor)
        })
    }

    fn apply_thrust(
        &mut self,
        goal: Vec3,
        distance: f32,
        speed: f32,
        frame: u32,
        braking: bool,
        ground: f32,
    ) {
        self.actor.move_towards_thrust_with_status_and_effects(
            crate::game_logic::object::ThrustGoal {
                position: goal,
                path_distance: distance,
                speed,
            },
            frame,
            braking,
            ground,
            self.effects,
        );
    }

    fn integrate_force(&mut self, frame: u32) {
        self.actor.integrate_physics_force_phase(frame);
    }

    fn finish_movement(&mut self, position: Vec3, frame: u32) {
        self.actor
            .set_position_with_effects(position, frame, self.effects);
        self.actor.motion.physics.pending_velocity_change = Vec3::ZERO;
    }
}

fn with_missile_body<R>(
    actor: &mut Object,
    terrain: Option<&FlightTerrainView<'_>>,
    partition: Option<&mut PartitionManager>,
    advance: impl FnOnce(&mut ObjectMissileBody<'_, '_, '_, '_, '_>) -> R,
) -> R {
    let mut effects = ScriptPresentationEffects::default();
    if let Some(partition) = partition {
        let mut effects = effects.reborrow_for_object(partition);
        advance(&mut ObjectMissileBody {
            actor,
            terrain,
            effects: &mut effects,
        })
    } else {
        advance(&mut ObjectMissileBody {
            actor,
            terrain,
            effects: &mut effects,
        })
    }
}

pub(super) trait MissileMotionForObject {
    fn advance(
        &mut self,
        actor: &mut Object,
        goal: Vec3,
        ignited: bool,
        powered: bool,
        steering: MissileSteering,
        frame: u32,
        terrain: Option<&FlightTerrainView<'_>>,
        partition: Option<&mut PartitionManager>,
    ) -> bool;

    fn advance_held(
        &mut self,
        actor: &mut Object,
        goal: Vec3,
        frame: u32,
        terrain: Option<&FlightTerrainView<'_>>,
        partition: Option<&mut PartitionManager>,
    ) -> bool;
}

impl MissileMotionForObject for MissileMotion {
    fn advance(
        &mut self,
        actor: &mut Object,
        goal: Vec3,
        ignited: bool,
        powered: bool,
        steering: MissileSteering,
        frame: u32,
        terrain: Option<&FlightTerrainView<'_>>,
        partition: Option<&mut PartitionManager>,
    ) -> bool {
        with_missile_body(actor, terrain, partition, |body| {
            self.advance_body(body, goal, ignited, powered, steering, frame)
        })
    }

    fn advance_held(
        &mut self,
        actor: &mut Object,
        goal: Vec3,
        frame: u32,
        terrain: Option<&FlightTerrainView<'_>>,
        partition: Option<&mut PartitionManager>,
    ) -> bool {
        with_missile_body(actor, terrain, partition, |body| {
            self.advance_held_body(body, goal, frame)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::weapon_bootstrap::HostProjectileLifecycle;

    fn body_fixture(
        position: Vec3,
        turn_enabled: bool,
        controls: Option<(bool, bool, bool, bool)>,
    ) -> MissileMotion {
        serde_json::from_value(serde_json::json!({
            "gravity": 0.0, "no_turn_distance": 0.0, "previous_position": position,
            "dive_distance": 0.0, "attack_turn_enabled": turn_enabled, "physics_initialized": false,
            "last_controls": controls, "idle_position": null,
        }))
        .unwrap()
    }

    #[test]
    fn ignition_and_first_attack_do_not_turn_and_save_preserves_next_action() {
        let mut template = ThingTemplate::new("MotionTestMissile");
        template.add_kind_of(KindOf::Projectile);
        let mut actor = Object::new(template, ObjectId(1), Team::Neutral);
        actor.set_position(Vec3::new(0.0, 50.0, 0.0));
        actor.set_physical_velocity(Vec3::Z * 30.0);
        actor.movement.max_speed = 30.0;
        actor.movement.turn_rate = 3.0;
        actor.movement.turn_rate_damaged = 3.0;
        let mut motion = body_fixture(Vec3::new(0.0, 50.0, 0.0), false, None);
        let goal = Vec3::new(0.0, 50.0, 100.0);
        let forward = actor.get_transform_matrix().x_axis;
        motion.advance(
            &mut actor,
            goal,
            true,
            true,
            MissileSteering::NoTurn,
            1,
            None,
            None,
        );
        assert_eq!(actor.get_transform_matrix().x_axis, forward);
        motion.advance(
            &mut actor,
            goal,
            true,
            true,
            MissileSteering::Attack,
            2,
            None,
            None,
        );
        assert_eq!(actor.get_transform_matrix().x_axis, forward);

        let saved = serde_json::to_vec(&motion).unwrap();
        let mut restored: MissileMotion = serde_json::from_slice(&saved).unwrap();
        let mut restored_actor = actor.clone();
        motion.advance(
            &mut actor,
            goal,
            true,
            true,
            MissileSteering::Attack,
            3,
            None,
            None,
        );
        restored.advance(
            &mut restored_actor,
            goal,
            true,
            true,
            MissileSteering::Attack,
            3,
            None,
            None,
        );
        assert_ne!(actor.get_transform_matrix().x_axis, forward);
        assert_eq!(
            actor.get_transform_matrix(),
            restored_actor.get_transform_matrix()
        );
        assert_eq!(actor.movement.velocity, restored_actor.movement.velocity);
    }

    #[test]
    fn airborne_missile_reports_ground_contact_at_clamped_pose() {
        let mut template = ThingTemplate::new("GroundContactMissile");
        template.add_kind_of(KindOf::Projectile);
        let mut actor = Object::new(template, ObjectId(2), Team::Neutral);
        actor.set_position(Vec3::new(0.0, 1.0, 0.0));
        actor.set_physical_velocity(Vec3::new(0.0, -60.0, 0.0));
        actor.movement.max_speed = 60.0;
        actor.motion.locomotor.braking = 0.0;
        let mut motion = body_fixture(Vec3::new(0.0, 1.0, 0.0), true, None);
        assert!(motion.advance(
            &mut actor,
            Vec3::new(10.0, 0.0, 0.0),
            true,
            false,
            MissileSteering::Attack,
            1,
            None,
            None
        ));
        assert_eq!(actor.get_position().y, 0.0);
        assert!(actor.movement.velocity.y <= 0.0);
    }

    fn falling_projectile(start: Vec3, goal: Vec3) -> (Projectile, Object) {
        use crate::game_logic::weapon_bootstrap::{
            HostMissileFlight, HostMissilePhase, HostProjectileFlight,
        };
        let mut template = ThingTemplate::new("GroundImpactMissile");
        template.add_kind_of(KindOf::Projectile);
        let mut actor = Object::new(template, ObjectId(3), Team::Neutral);
        actor.set_position(start);
        actor.set_physical_velocity(Vec3::new(0.0, -60.0, 0.0));
        actor.movement.max_speed = 60.0;
        actor.movement.acceleration = 0.0;
        actor.movement.acceleration_damaged = 0.0;
        actor.motion.locomotor.braking = 0.0;
        let mut projectile = Projectile::new(
            ObjectId(3),
            start,
            goal,
            10.0,
            DamageType::Explosive,
            ObjectId(1),
            None,
        );
        projectile.speed = 60.0;
        projectile.flight = Some(HostProjectileFlight::Missile(HostMissileFlight {
            lock_distance: 100.0,
            ..HostMissileFlight::default()
        }));
        projectile.set_projectile_lifecycle(Some(HostProjectileLifecycle::Missile {
            try_to_follow_target: false,
            fuel_lifetime_frames: 0,
            detonate_on_no_fuel: false,
            detonate_calls_kill: false,
            kill_self_delay_frames: 3,
        }));
        projectile.bind_authored_flight(start, goal, 60.0, |_, _| None);
        projectile.flight_runtime.missile_armed = true;
        projectile.flight_runtime.missile_phase = HostMissilePhase::Attack;
        projectile.missile_motion =
            Some(body_fixture(start, true, Some((true, true, true, false))));
        (projectile, actor)
    }

    #[test]
    fn unbound_missile_retires_before_advancing_its_flight_clock() {
        let (mut missile, _) = falling_projectile(Vec3::Y, Vec3::ZERO);
        let lifetime = missile.lifetime;
        assert_eq!(
            advance_projectile_flight(
                &mut missile,
                1.0 / 30.0,
                true,
                None,
                None,
                None,
                None,
                Some(1),
                &mut (),
            ),
            ProjectileStep::Remove,
        );
        assert_eq!(missile.lifetime, lifetime);
        assert_eq!(missile.position, Vec3::Y);
    }

    #[test]
    fn ground_detonation_keeps_missile_for_authored_kill_self_delay() {
        let (mut projectile, mut actor) = falling_projectile(Vec3::Y, Vec3::ZERO);
        assert_eq!(
            advance_projectile_flight(
                &mut projectile,
                1.0 / 30.0,
                true,
                None,
                None,
                Some(&mut actor),
                None,
                None,
                &mut ()
            ),
            ProjectileStep::Detonate {
                retain_actor: true,
                pre_physics_pose: None
            }
        );
        assert_eq!(projectile.position.y, 0.0);
        assert_eq!(
            advance_projectile_flight(
                &mut projectile,
                1.0 / 30.0,
                true,
                None,
                None,
                Some(&mut actor),
                None,
                None,
                &mut ()
            ),
            ProjectileStep::Hold
        );
        assert_eq!(
            advance_projectile_flight(
                &mut projectile,
                1.0 / 30.0,
                true,
                None,
                None,
                Some(&mut actor),
                None,
                None,
                &mut ()
            ),
            ProjectileStep::Hold
        );
        assert_eq!(
            advance_projectile_flight(
                &mut projectile,
                1.0 / 30.0,
                true,
                None,
                None,
                Some(&mut actor),
                None,
                None,
                &mut ()
            ),
            ProjectileStep::Remove
        );
    }

    #[test]
    fn fuel_detonation_carries_the_pose_before_held_physics_advances() {
        let (mut projectile, mut actor) =
            falling_projectile(Vec3::new(20.0, 60.0, 30.0), Vec3::ZERO);
        let pose = actor.get_transform_matrix();
        projectile.projectile_lifecycle = Some(HostProjectileLifecycle::Missile {
            try_to_follow_target: false,
            fuel_lifetime_frames: 1,
            detonate_on_no_fuel: true,
            detonate_calls_kill: false,
            kill_self_delay_frames: 3,
        });
        projectile.lifetime = 1.0;

        let step = advance_projectile_flight(

            &mut projectile,
            1.0 / 30.0,
            true,
            None,
            None,
            Some(&mut actor),
            None,
            None,
            &mut (),
        );
        assert_eq!(
            step,
            ProjectileStep::Detonate {
                retain_actor: true,
                pre_physics_pose: Some(pose),
            }
        );
        assert_ne!(actor.get_position(), pose.w_axis.truncate());
    }

    #[test]
    fn coordinate_move_goal_reuses_machine_goal_without_compounding() {
        let start = Vec3::new(0.0, 10.0, 0.0);
        let target = Vec3::new(200.0, 2.0, 0.0);
        let machine_goal = Vec3::new(200.0, 12.0, 0.0);
        let (mut projectile, mut actor) = falling_projectile(start, target);
        // MissileAIUpdate.cpp:263-269 keeps m_originalTargetPos raw while the
        // positive-lock machine goal is target + APPROACH_HEIGHT. The raw
        // victim position remains available for launch orientation and the
        // eventual KILL reset.
        assert_eq!(projectile.flight_runtime.original_target_pos, target);
        assert_eq!(projectile.flight_runtime.path_end, machine_goal);
        assert_eq!(projectile.target_position, target);

        assert_eq!(
            advance_projectile_flight(
                &mut projectile,
                1.0 / 30.0,
                true,
                None,
                None,
                Some(&mut actor),
                None,
                None,
                &mut ()
            ),
            ProjectileStep::Alive
        );
        // AIStates.cpp:2101-2110 adds the positive missile-relative height
        // delta once: machine height 12 - missile height 10 => 12 + 2.
        assert_eq!(projectile.flight_runtime.path_end, machine_goal);
        assert_eq!(projectile.target_position, Vec3::new(200.0, 14.0, 0.0));

        let prior_position = projectile.position;
        let prior_move_goal = projectile.target_position;
        assert_eq!(
            advance_projectile_flight(
                &mut projectile,
                1.0 / 30.0,
                true,
                None,
                None,
                Some(&mut actor),
                None,
                None,
                &mut ()
            ),
            ProjectileStep::Alive
        );
        let mut expected = machine_goal;
        let z_delta = machine_goal.y - prior_position.y;
        if z_delta > 0.0 {
            expected.y += z_delta;
        }
        assert_eq!(projectile.target_position, expected);
        let mut compounded = prior_move_goal;
        let compounded_delta = prior_move_goal.y - prior_position.y;
        if compounded_delta > 0.0 {
            compounded.y += compounded_delta;
        }
        assert_ne!(projectile.target_position, compounded);
    }

    #[test]
    fn lock_transition_ground_contact_uses_original_coordinate_goal() {
        let (mut projectile, mut actor) =
            falling_projectile(Vec3::new(40.0, 1.0, 0.0), Vec3::new(0.0, -15.0, 0.0));
        assert_eq!(
            advance_projectile_flight(
                &mut projectile,
                1.0 / 30.0,
                true,
                None,
                None,
                Some(&mut actor),
                None,
                None,
                &mut ()
            ),
            ProjectileStep::Alive
        );
        assert_eq!(projectile.position.y, 0.0);
        assert_eq!(
            projectile.flight_runtime.missile_phase,
            crate::game_logic::weapon_bootstrap::HostMissilePhase::Kill
        );
        assert_eq!(
            projectile.flight_runtime.path_end,
            Vec3::new(0.0, -15.0, 0.0)
        );
        assert_eq!(projectile.target_position, Vec3::new(0.0, -15.0, 0.0));
    }

    #[test]
    fn artillery_stops_at_first_crest_and_can_leave_ground() {
        let ridge = |p: Vec3| 6.0 - (p.x - 10.0).abs();
        let (time, hit) =
            first_shell_contact(Vec3::Y * 3.0, Vec3::new(30.0, 3.0, 0.0), ridge).unwrap();
        assert!((time * 30. - hit.x).abs() < 0.001);
        assert!((hit.x - 7.0).abs() < 0.02);
        assert_eq!(hit.y, ridge(hit));
        assert!(first_shell_contact(Vec3::ZERO, Vec3::Y, |_| 0.0).is_none());
        assert_eq!(
            first_shell_contact(Vec3::ZERO, Vec3::X * 10.0, |_| 0.0),
            Some((0., Vec3::ZERO))
        );
    }

    #[test]
    fn artillery_contact_detonates_even_when_goal_is_far_downhill() {
        let (mut shot, mut actor) = falling_projectile(Vec3::Y, Vec3::new(200.0, -60.0, 0.0));
        actor.motion.locomotor.cur_locomotor_name = Some("NuclearCannonShellLocomotor".into());
        let result = advance_projectile_flight(
            &mut shot, 1.0 / 30.0, true, None, None, Some(&mut actor), None, None, &mut (),
        );
        assert!(matches!(result, ProjectileStep::Detonate { .. }));
        assert_eq!(shot.position, actor.get_position());
        assert_eq!(shot.position.y, 0.0);
    }

    #[test]
    fn missile_just_above_ground_remains_airborne() {
        let (mut projectile, mut actor) =
            falling_projectile(Vec3::new(0.0, 0.02, 0.0), Vec3::X * 100.0);
        let motion = projectile.missile_motion.as_mut().unwrap();
        actor.set_physical_velocity(Vec3::ZERO);
        assert!(!motion.advance(
            &mut actor,
            Vec3::X * 100.0,
            true,
            false,
            MissileSteering::Attack,
            1,
            None,
            None
        ));
        assert_eq!(actor.get_position().y, 0.02);
        assert!(actor.motion.physics_motion.was_airborne_last_frame);
    }
}
