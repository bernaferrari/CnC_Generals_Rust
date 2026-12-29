use generals_sim::combat::projectile::{MissileKillTarget, ProjectileFlightWorld};
use generals_sim::combat::projectile_flight::{ProjectileStep, projectile_forward_transform};

pub use generals_sim::combat::projectile::{Projectile, ProjectileStreamBinding};

/// Event-time object borrowed only for the synchronous FX invocation.
pub(in crate::game_logic) enum ProjectileFxObject<'a> {
    Projectile(&'a Projectile),
    Object(&'a Object),
}

pub(in crate::game_logic) trait ProjectilePresentationRuntime {
    fn fx(&mut self, name: &str, object: ProjectileFxObject<'_>);
    fn pose(&mut self, projectile: &Projectile);
    fn attach_exhaust(&mut self, projectile: &Projectile) -> Option<u32>;
}
#[cfg(test)]
struct ProjectileFxCallbacks<'a> {
    fx: &'a mut dyn FnMut(&str, ProjectileFxObject<'_>),
    pose: &'a mut dyn FnMut(&Projectile),
}
#[cfg(test)]
impl ProjectilePresentationRuntime for ProjectileFxCallbacks<'_> {
    fn fx(&mut self, name: &str, object: ProjectileFxObject<'_>) {
        (self.fx)(name, object);
    }
    fn pose(&mut self, p: &Projectile) {
        (self.pose)(p);
    }
    // Explicit low-level adapter has no native particle manager recipient.
    fn attach_exhaust(&mut self, _: &Projectile) -> Option<u32> {
        None
    }
}
impl ProjectilePresentationRuntime for () {
    fn fx(&mut self, _: &str, _: ProjectileFxObject<'_>) {}
    fn pose(&mut self, _: &Projectile) {}
    fn attach_exhaust(&mut self, _: &Projectile) -> Option<u32> {
        None
    }
}

/// The terrain pose may be snapped to ground height. Keep the actual
/// flight segment for comparing two moving bodies in logic-frame time.
#[derive(Clone, Copy)]
struct GroundStrike {
    start: Vec3,
    end: Vec3,
    fraction: f32,
}

struct ProjectileWorld<'borrow, 'terrain> {
    ground_strike: Option<GroundStrike>,
    actor: Option<&'borrow mut Object>,
    terrain: Option<&'borrow crate::game_logic::game_logic::FlightTerrainView<'terrain>>,
    partition: Option<&'borrow mut crate::game_logic::partition_manager::PartitionManager>,
    presentation: &'borrow mut dyn ProjectilePresentationRuntime,
}

impl ProjectileWorld<'_, '_> {
    /// Motion needs a live actor. Reject the step before the simulation
    /// advances time, publishes effects or invokes any physics callbacks.
    fn step(
        &mut self,
        projectile: &mut Projectile,
        dt: f32,
        target_is_live: bool,
        kill_target: Option<MissileKillTarget>,
        goal: Option<generals_sim::combat::missile_goal::MissileGoalObjectFacts>,
        frame: Option<u32>,
    ) -> ProjectileStep {
        if projectile.missile_motion.is_some() && self.actor.is_none() {
            return ProjectileStep::Remove;
        }
        projectile.advance_flight(dt, target_is_live, kill_target, goal, frame, self)
    }

    fn record_ground_strike(
        &mut self,
        start: Vec3,
        end: Vec3,
        (fraction, point): (f32, Vec3),
    ) -> Vec3 {
        self.ground_strike = Some(GroundStrike {
            start,
            end,
            fraction,
        });
        point
    }
}

impl ProjectileFlightWorld for ProjectileWorld<'_, '_> {
    fn missile_kinematics(&self) -> Option<(Vec3, Vec3)> {
        self.actor
            .as_deref()
            .map(|actor| (actor.get_position(), actor.movement.velocity))
    }

    fn missile_transform(&self) -> Option<glam::Mat4> {
        self.actor.as_deref().map(Object::get_transform_matrix)
    }

    fn missile_max_speed(&self) -> f32 {
        self.actor
            .as_deref()
            .map_or(0.0, |actor| actor.movement.max_speed)
    }

    fn missile_close_enough_distance(&self) -> f32 {
        self.actor
            .as_deref()
            .map_or(0.0, Object::host_close_enough_dist)
    }

    fn set_missile_position(&mut self, position: Vec3, frame: u32) {
        let Some(actor) = self.actor.as_deref_mut() else {
            return;
        };
        let mut effects = crate::game_logic::ScriptPresentationEffects::default();
        if let Some(owner) = self.partition.as_deref_mut() {
            actor.set_position_with_partition_owner(position, frame, &mut effects, owner);
        } else {
            actor.set_position_with_effects(position, frame, &mut effects);
        }
    }

    fn shell_ground_hit(&mut self, start: Vec3, end: Vec3) -> Option<Vec3> {
        let actor = self.actor.as_deref()?;
        if !missile_motion::is_artillery_locomotor(actor.motion.locomotor.cur_locomotor_name.as_deref()?) {
            return None;
        }
        let contact = missile_motion::first_shell_contact(start, end, |point| {
            self.terrain_height_at(point.x, point.z)
                .unwrap_or(actor.motion.surface.ground_height)
        })?;
        Some(self.record_ground_strike(start, end, contact))
    }

    fn advance_missile(
        &mut self,
        motion: &mut MissileMotion,
        goal: Vec3,
        ignited: bool,
        powered: bool,
        steering: missile_motion::MissileSteering,
        frame: u32,
    ) -> bool {
        use missile_motion::MissileMotionForObject;
        let Some(actor) = self.actor.as_deref_mut() else {
            return false;
        };
        motion.advance(
            actor,
            goal,
            ignited,
            powered,
            steering,
            frame,
            self.terrain,
            self.partition.as_deref_mut(),
        )
    }

    fn advance_held_missile(&mut self, motion: &mut MissileMotion, goal: Vec3, frame: u32) -> bool {
        use missile_motion::MissileMotionForObject;
        let Some(actor) = self.actor.as_deref_mut() else {
            return false;
        };
        motion.advance_held(
            actor,
            goal,
            frame,
            self.terrain,
            self.partition.as_deref_mut(),
        )
    }

    fn bridge_deck(&self, position: Vec3, old_layer: u8, armed: bool) -> (Vec3, u8) {
        self.terrain.map_or((position, 1), |terrain| {
            crate::game_logic::weapon_bootstrap::bridge_deck_detonate_pose(
                terrain, position, old_layer, armed,
            )
        })
    }

    fn terrain_height_at(&self, x: f32, z: f32) -> Option<f32> {
        self.terrain
            .and_then(|terrain| terrain.terrain_height_if_present(x, z))
    }

    fn terrain_segment_hit(
        &mut self,
        start: Vec3,
        end: Vec3,
        launch_origin: Option<Vec3>,
        target_position: Vec3,
    ) -> Option<Vec3> {
        let contact =
            self.terrain?
                .terrain_segment_hit(start, end, launch_origin, target_position)?;
        Some(self.record_ground_strike(start, end, contact))
    }

    fn publish_pose(&mut self, projectile: &Projectile) {
        self.presentation.pose(projectile);
    }

    fn ignition_fx(&mut self, name: &str, projectile: &Projectile) {
        self.presentation
            .fx(name, ProjectileFxObject::Projectile(projectile));
    }

    fn attach_exhaust(&mut self, projectile: &Projectile) -> Option<u32> {
        self.presentation.attach_exhaust(projectile)
    }
}

#[cfg(test)]
fn advance_projectile_flight(
    projectile: &mut Projectile,
    dt: f32,
    target_is_live: bool,
    kill_target: Option<MissileKillTarget>,
    terrain: Option<&crate::game_logic::game_logic::FlightTerrainView<'_>>,
    actor: Option<&mut Object>,
    partition: Option<&mut crate::game_logic::partition_manager::PartitionManager>,
    world_frame: Option<u32>,
    presentation: &mut dyn ProjectilePresentationRuntime,
) -> ProjectileStep {
    ProjectileWorld {
        actor,
        terrain,
        partition,
        presentation,
        ground_strike: None,
    }
    .step(
        projectile,
        dt,
        target_is_live,
        kill_target,
        None,
        world_frame,
    )
}

#[cfg(test)]
trait StandaloneProjectileFlight {
    fn update(&mut self, dt: f32, target_is_live: bool) -> ProjectileStep;
    fn update_with_terrain(
        &mut self,
        dt: f32,
        target_is_live: bool,
        terrain: Option<&crate::game_logic::game_logic::FlightTerrainView<'_>>,
    ) -> ProjectileStep;
    fn update_with_terrain_and_fx(
        &mut self,
        dt: f32,
        target_is_live: bool,
        terrain: Option<&crate::game_logic::game_logic::FlightTerrainView<'_>>,
        fx: &mut dyn FnMut(&str, ProjectileFxObject<'_>),
    ) -> ProjectileStep;
    fn update_with_terrain_fx_and_pose(
        &mut self,
        dt: f32,
        target_is_live: bool,
        terrain: Option<&crate::game_logic::game_logic::FlightTerrainView<'_>>,
        fx: &mut dyn FnMut(&str, ProjectileFxObject<'_>),
        publish: &mut dyn FnMut(&Projectile),
    ) -> ProjectileStep;
}

#[cfg(test)]
impl StandaloneProjectileFlight for Projectile {
    fn update(&mut self, dt: f32, target_is_live: bool) -> ProjectileStep {
        self.update_with_terrain(dt, target_is_live, None)
    }

    fn update_with_terrain(
        &mut self,
        dt: f32,
        target_is_live: bool,
        terrain: Option<&crate::game_logic::game_logic::FlightTerrainView<'_>>,
    ) -> ProjectileStep {
        self.update_with_terrain_and_fx(
            dt,
            target_is_live,
            terrain,
            &mut |_, _| {},
        )
    }

    fn update_with_terrain_and_fx(
        &mut self,
        dt: f32,
        target_is_live: bool,
        terrain: Option<&crate::game_logic::game_logic::FlightTerrainView<'_>>,
        fx: &mut dyn FnMut(&str, ProjectileFxObject<'_>),
    ) -> ProjectileStep {
        self.update_with_terrain_fx_and_pose(dt, target_is_live, terrain, fx, &mut |_| {})
    }

    fn update_with_terrain_fx_and_pose(
        &mut self,
        dt: f32,
        target_is_live: bool,
        terrain: Option<&crate::game_logic::game_logic::FlightTerrainView<'_>>,
        fx: &mut dyn FnMut(&str, ProjectileFxObject<'_>),
        publish: &mut dyn FnMut(&Projectile),
    ) -> ProjectileStep {
        advance_projectile_flight(
            self,
            dt,
            target_is_live,
            None,
            terrain,
            None,
            None,
            None,
            &mut ProjectileFxCallbacks { fx, pose: publish },
        )
    }
}
