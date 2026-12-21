//! Host freeze + per-draw calc for C++ `Drawable::applyPhysicsXform`.
//!
//! Facts are collected at the presentation-frame boundary (previous logic
//! frame) and each admitted CPU view Draw advances the owner’s loco state.

use generals_sim::pathfinding::PathfindLayerEnum;
use super::physics_visual_host_inputs::{
    ObjectVisualIni, host_geometry_radii, host_kindof_token, object_visual_ini,
    terrain_normal_zup_from_height_samples,
};
use crate::game_logic::{
    GameLogic, KindOf, LocomotorAppearance, Object, ObjectId, PhysicsTurningType,
};
use game_client::physics_visual::{
    ClientVisualRng, LiveClientRng, LocomotorVisualParams, OverlapVisualTarget,
    PhysicsVisualAppearance, PhysicsVisualBody, PhysicsVisualInput, PhysicsVisualLocoState,
    calc_physics_visual_xform, glam_yup_physics_visual_local,
};
use super::physics_visual_enhanced::{
    EnhancedChassisFacts, WeightTransfer, load_compliance,
};
use glam::{Mat4, Vec2};
use std::collections::HashMap;

/// Frozen per-object facts for one presentation frame (C++ Z-up inside calc).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostPhysicsVisualFacts {
    pub appearance: PhysicsVisualAppearance,
    pub params: LocomotorVisualParams,
    pub body: PhysicsVisualBody,
    pub support_lift: f32,
    pub object_disabled_held: bool,
    pub show_client_physics: bool,
    pub tactical_view_time_frozen: bool,
    pub camera_movement_finished: bool,
    pub script_time_frozen_debug: bool,
    pub script_time_frozen_script: bool,
    /// The object is `KindOf::Aircraft` (Enhanced attitude applies).
    pub aircraft: bool,
    /// Eligibility for powered airflow is frozen with the pose. A wreck
    /// still draws as an aircraft while tumbling, without a live wake.
    pub aircraft_coupling: Option<generals_sim::surface_motion::Coupling>,
    /// Enhanced crash tumble `(yaw, pitch, roll)` of a skidding wreck.
    pub crash_tumble: Option<[f32; 3]>,
    /// Enhanced multi-contact support and load transfer; `None` in Classic.
    pub enhanced: Option<EnhancedChassisFacts>,
}

/// Immutable facts captured at a host presentation boundary. The ordinal is
/// allocated by its game owner; constructing another game cannot publish it.
#[derive(Debug, Clone, Default)]
pub(crate) struct FrozenHostPhysicsVisuals {
    pub(super) origin: std::sync::Arc<()>,
    pub ordinal: u64,
    pub world_epoch: u64,
    pub frozen: bool,
    /// Captured `MotionRules::Enhanced`; Classic never reads the flight owner.
    pub enhanced: bool,
    pub objects: HashMap<ObjectId, FrozenHostPhysicsObject>,
}

impl PartialEq for FrozenHostPhysicsVisuals {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.origin, &other.origin)
            && self.ordinal == other.ordinal
            && self.world_epoch == other.world_epoch
            && self.frozen == other.frozen
            && self.enhanced == other.enhanced
            && self.objects == other.objects
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FrozenHostPhysicsObject {
    pub layer: PathfindLayerEnum,
    pub generation: u64,
    pub facts: HostPhysicsVisualFacts,
}

/// Borrowed-world observations gathered before the visual owner is mutated.
pub(crate) struct HostPhysicsVisualCapture {
    world_epoch: u64,
    frozen: bool,
    enhanced: bool,
    #[cfg(test)]
    live_generations: HashMap<ObjectId, u64>,
    objects: HashMap<ObjectId, FrozenHostPhysicsObject>,
}

#[derive(Debug)]
struct MotionSample {
    epoch: u64,
    generation: u64,
    appearance: PhysicsVisualAppearance,
    tick: u32,
    velocity: Vec2,
    delta: Vec2,
}

#[derive(Debug, Default)]
pub(crate) struct HostPhysicsVisualState {
    pub(super) origin: std::sync::Arc<()>,
    motion: HashMap<ObjectId, MotionSample>,
    weight: HashMap<ObjectId, WeightTransfer>,
    next_ordinal: u64,
    active_ordinal: u64,
    shell_aircraft_tick: Option<(u64, generals_presentation::LogicFrame)>,
    shell_aircraft_poses: HashMap<ObjectId, (u64, Mat4)>,
    /// Enhanced aircraft attitude, advanced once per logic tick.
    flight: super::flight_attitude_host::FlightAttitudeOwner,
    #[cfg(test)]
    world_epoch: u64,
    #[cfg(test)]
    loco: HashMap<ObjectId, (u64, PhysicsVisualLocoState)>,
    #[cfg(test)]
    pub(super) schedule: super::host_draw_schedule::HostDrawSchedule,
}

impl HostPhysicsVisualState {
    pub(crate) fn capture(logic: &GameLogic) -> HostPhysicsVisualCapture {
        let enhanced = logic.motion_rules.enhanced();
        let script_frozen = logic.is_script_time_frozen();
        let camera_frozen = logic.is_script_camera_time_frozen();
        // Drawable::applyPhysicsXform gates each drawable on this global option.
        // The host freezes presentation facts per frame, so sample on the first
        // eligible object and reuse that value for the rest of the frame. Keep
        // this lazy: frames with no visible physics drawable do not read it.
        let mut show_client_physics = None;
        let mut visual_ini_cache: game_engine::common::fast_hash::FxHashMap<
            *const crate::assets::ObjectDefinition,
            ObjectVisualIni,
        > = Default::default();
        HostPhysicsVisualCapture {
            world_epoch: logic.host_visual_world_epoch(),
            frozen: script_frozen || camera_frozen,
            enhanced: logic.motion_rules.enhanced(),
            #[cfg(test)]
            live_generations: logic
                .host_objects()
                .registered()
                .map(|(id, object)| (*id, object.visual_object_generation))
                .collect(),
            objects: logic
                .host_objects()
                .registered()
                .filter_map(|(id, object)| {
                    if object.drawable_hidden {
                        return None;
                    }
                    let facts = collect_facts_cached(
                        object,
                        logic.host_objects(),
                        logic.frame,
                        enhanced,
                        script_frozen,
                        camera_frozen,
                        &mut show_client_physics,
                        || logic.lighting_rules_baseline().show_client_physics,
                        |pos| {
                            if object.pathfind_layer == PathfindLayerEnum::Ground as u8 {
                                logic.terrain_ground_height_at(pos)
                            } else {
                                logic.terrain_height_at(pos)
                            }
                        },
                        &mut visual_ini_cache,
                    )?;
                    Some((
                        *id,
                        FrozenHostPhysicsObject {
                            layer: PathfindLayerEnum::from_u32(object.pathfind_layer.into()),
                            generation: object.visual_object_generation,
                            facts,
                        },
                    ))
                })
                .collect(),
        }
    }

    pub(crate) fn freeze(&mut self, capture: HostPhysicsVisualCapture) -> FrozenHostPhysicsVisuals {
        self.motion.retain(|id, _| capture.objects.contains_key(id));
        self.flight.retain(|id| capture.objects.contains_key(id));
        self.weight.retain(|id, _| capture.objects.contains_key(id));
        self.next_ordinal = self
            .next_ordinal
            .checked_add(1)
            .expect("host physics frame ordinal exhausted");
        #[cfg(test)]
        self.loco
            .retain(|id, (generation, _)| capture.live_generations.get(id) == Some(generation));
        FrozenHostPhysicsVisuals {
            origin: std::sync::Arc::clone(&self.origin),
            ordinal: self.next_ordinal,
            world_epoch: capture.world_epoch,
            frozen: capture.frozen,
            enhanced: capture.enhanced,
            objects: capture.objects,
        }
    }

    fn begin(&mut self, frame: &FrozenHostPhysicsVisuals) -> bool {
        // The live renderer only installs its latest completed frame. An expired
        // snapshot cannot rewind retained visual state or consume client RNG.
        if !std::sync::Arc::ptr_eq(&self.origin, &frame.origin) {
            return false;
        }
        if frame.ordinal < self.next_ordinal || frame.ordinal < self.active_ordinal {
            return false;
        }
        if frame.ordinal == self.active_ordinal {
            return true;
        }
        self.active_ordinal = frame.ordinal;
        #[cfg(test)]
        {
            if self.world_epoch != frame.world_epoch {
                self.loco.clear();
            }
            self.world_epoch = frame.world_epoch;
            self.schedule
                .begin_presented_frame(super::host_draw_schedule::HostPresentVisualInput {
                    visual_dt_ms: if frame.frozen {
                        0
                    } else {
                        super::host_draw_schedule::HOST_VISUAL_FRAME_MS
                    },
                    frozen: frame.frozen,
                });
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn complete_input(
        &mut self,
        input: &mut super::UnitRenderInput,
        frame: &super::PresentationFrame,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) {
        input.physics_visual_local = self.local_matrix(
            &frame.host_physics_visuals,
            input.id,
            &mut LiveClientRng(client_random),
        );
    }

    #[cfg(test)]
    pub(super) fn local_matrix(
        &mut self,
        frame: &FrozenHostPhysicsVisuals,
        id: ObjectId,
        rng: &mut impl ClientVisualRng,
    ) -> Option<Mat4> {
        if !self.begin(frame) {
            return None;
        }
        let object = frame.objects.get(&id)?;
        if let Some(matrix) = self.schedule.cached_applied_matrix(id) {
            return Some(matrix);
        }
        if !self.schedule.should_calc_loco(id) {
            return None;
        }
        let mut loco = self
            .loco
            .get(&id)
            .filter(|(generation, _)| *generation == object.generation)
            .map(|(_, loco)| loco.clone());
        if !Self::permits_application(object.facts) {
            return None;
        }
        let local = Self::calculate_matrix(object, &mut loco, rng)?;
        self.loco.insert(
            id,
            (object.generation, loco.expect("physics history after admission")),
        );
        self.schedule.note_loco_applied(id, local);
        Some(local)
    }

    /// The native Display already admitted this particular CPU Draw. Overlap
    /// between views calls the same Drawable again, in view order.
    pub(crate) fn advance_native_draw(
        &mut self,
        frame: &super::PresentationFrame,
        id: ObjectId,
        generation: u64,
        drawable_loco: &mut Option<game_client::drawable::LocoInfo>,
        client_random: &mut game_engine::common::random_value::RandomState,
        display_alpha: f32,
    ) -> Option<Mat4> {
        let frozen = &frame.host_physics_visuals;
        if frozen.frozen || !self.begin(frozen) {
            return None;
        }
        let object = frozen.objects.get(&id).filter(|object| object.generation == generation)?;
        if !Self::permits_application(object.facts) {
            return None;
        }
        if let Some(body) = super::flight_attitude_host::enhanced_flight_body(frame, object) {
            return Some(self.flight.pose(frame, id, object, body, display_alpha));
        }
        let mut sampled = *object;
        self.sample_motion(id, frozen.world_epoch, frame.frame.0, &mut sampled);
        let object = &sampled;
        let rng = &mut LiveClientRng(client_random);
        if let Some(chassis) = object.facts.enhanced {
            let local = Self::calculate_matrix(object, drawable_loco, rng)?;
            return Some(self.enhanced_chassis(id, frozen.world_epoch, frame.frame.0, object, chassis) * local);
        }
        if frame.game_mode != crate::game_logic::GameMode::Shell
            || !matches!(
                object.facts.appearance,
                PhysicsVisualAppearance::Hover | PhysicsVisualAppearance::Wings
            )
        {
            return Self::calculate_matrix(object, drawable_loco, rng);
        }

        // The C++ shell updates the client and logic in the same engine loop.
        // Native presentation can redraw one logic pose several times. Advancing
        // the shared hover and wing spring on every redraw exaggerates banking.
        let tick = (frozen.world_epoch, frame.frame);
        if self.shell_aircraft_tick != Some(tick) {
            self.shell_aircraft_poses.clear();
            self.shell_aircraft_tick = Some(tick);
        }
        if drawable_loco.is_some()
            && let Some(&(owner, pose)) = self.shell_aircraft_poses.get(&id)
            && owner == generation
        {
            return Some(pose);
        }
        let pose = Self::calculate_matrix(object, drawable_loco, rng)?;
        self.shell_aircraft_poses.insert(id, (generation, pose));
        Some(pose)
    }

    /// Enhanced hull lift and load sway, applied before the C++ local pose.
    /// The spring steps once per logic tick, so every display rate agrees.
    fn enhanced_chassis(
        &mut self,
        id: ObjectId,
        epoch: u64,
        tick: u32,
        object: &FrozenHostPhysicsObject,
        chassis: EnhancedChassisFacts,
    ) -> Mat4 {
        let body = &object.facts.body;
        let accel = self
            .motion
            .get(&id)
            .filter(|s| s.epoch == epoch && s.generation == object.generation && s.tick == tick)
            .map_or(Vec2::ZERO, |s| s.delta);
        let dir = Vec2::new(body.dir_x, body.dir_y);
        let target =
            WeightTransfer::targets(&chassis, accel, dir, !body.significantly_above_terrain);
        let (pitch, roll) =
            self.weight.entry(id).or_default().advance(epoch, object.generation, tick, target);
        glam_yup_physics_visual_local(game_client::physics_visual::PhysicsVisualXform {
            total_pitch: pitch,
            total_roll: roll,
            total_yaw: 0.0,
            total_z: 0.0,
        })
    }

    /// Compare consecutive logic velocities only. Repeated views of a tick
    /// share the same input, and a camera cut or recycled id cannot add a kick.
    pub(super) fn sample_motion(
        &mut self,
        id: ObjectId,
        epoch: u64,
        tick: u32,
        object: &mut FrozenHostPhysicsObject,
    ) {
        use PhysicsVisualAppearance::{Hover, Motorcycle, Treads, WheelsFour, Wings};
        let appearance = object.facts.appearance;
        if !matches!(appearance, WheelsFour | Motorcycle | Treads | Hover | Wings) {
            return;
        }
        let generation = object.generation;
        let body = &mut object.facts.body;
        let velocity = Vec2::new(body.vel_x, body.vel_y);
        let delta = match self.motion.get(&id).filter(|s| {
            s.epoch == epoch && s.generation == generation && s.appearance == appearance
        }) {
            Some(s) if s.tick == tick => s.delta,
            Some(s) if s.tick.checked_add(1) == Some(tick) => velocity - s.velocity,
            _ => Vec2::ZERO,
        };
        self.motion.insert(
            id,
            MotionSample {
                epoch,
                generation,
                appearance,
                tick,
                velocity,
                delta,
            },
        );
        if !body.is_motive || !delta.is_finite() || delta == Vec2::ZERO {
            return;
        }
        if matches!(appearance, Hover | Wings) {
            // A coordinated turn aligns velocity with the nose, so the
            // authored roll spring sees no slip. Give it one tick of lateral
            // inertia, tapering off when actual sideslip already drives roll.
            if body.significantly_above_terrain && object.facts.params.lateral_vel_coef != 0.0 {
                let lateral = Vec2::new(-body.dir_y, body.dir_x);
                let slip = velocity.dot(lateral).abs();
                let lag = delta.dot(lateral).clamp(-0.35, 0.35) * (1.0 - slip / 0.35).max(0.0);
                body.vel_x -= lateral.x * lag;
                body.vel_y -= lateral.y * lag;
            }
        } else if body.accel_x == 0.0 && body.accel_y == 0.0 {
            // Horizontal locomotion can consume and clear the acceleration
            // before the snapshot. Bound reconstructed impulses on hard stops.
            let kick = delta.clamp_length_max(0.1);
            body.accel_x = kick.x;
            body.accel_y = kick.y;
        }
    }

    fn permits_application(facts: HostPhysicsVisualFacts) -> bool {
        let gates = PhysicsVisualInput {
            has_object: facts.body.has_object,
            object_disabled_held: facts.object_disabled_held,
            show_client_physics: facts.show_client_physics,
            tactical_view_time_frozen: facts.tactical_view_time_frozen,
            camera_movement_finished: facts.camera_movement_finished,
            script_time_frozen_debug: facts.script_time_frozen_debug,
            script_time_frozen_script: facts.script_time_frozen_script,
            calculated_xform: None,
        };
        gates.permits_application() && facts.appearance.has_physics_xform()
    }

    fn calculate_matrix(
        object: &FrozenHostPhysicsObject,
        loco: &mut Option<PhysicsVisualLocoState>,
        rng: &mut impl ClientVisualRng,
    ) -> Option<Mat4> {
        let facts = object.facts;
        let xform = calc_physics_visual_xform(
            facts.appearance,
            loco.get_or_insert_with(Default::default),
            &facts.params,
            &facts.body,
            rng,
        )?;
        let mut pose = glam_yup_physics_visual_local(xform);
        pose.w_axis.y += facts.support_lift;
        Some(pose)
    }

    #[cfg(test)]
    pub(super) fn loco_state(&self, id: ObjectId) -> PhysicsVisualLocoState {
        self.loco
            .get(&id)
            .map(|(_, loco)| loco.clone())
            .unwrap_or_default()
    }
}

#[cfg(test)]
pub(super) fn collect_facts(
    obj: &Object,
    objects: crate::game_logic::HostObjectRead<'_>,
    frame: u32,
    script_time_frozen: bool,
    script_camera_time_frozen: bool,
    show_client_physics: &mut Option<bool>,
    read_show_client_physics: impl FnOnce() -> bool,
    sample_height: impl Fn(glam::Vec3) -> Option<f32>,
) -> Option<HostPhysicsVisualFacts> {
    let mut cache = Default::default();
    collect_facts_cached(
        obj,
        objects,
        frame,
        false,
        script_time_frozen,
        script_camera_time_frozen,
        show_client_physics,
        read_show_client_physics,
        sample_height,
        &mut cache,
    )
}

#[cfg(test)]
pub(super) fn collect_facts_with_rules(
    obj: &Object,
    objects: crate::game_logic::HostObjectRead<'_>,
    enhanced: bool,
    sample_height: impl Fn(glam::Vec3) -> Option<f32>,
) -> Option<HostPhysicsVisualFacts> {
    let mut cache = Default::default();
    collect_facts_cached(
        obj, objects, 0, enhanced, false, false, &mut None, || true, sample_height, &mut cache,
    )
}

fn collect_facts_cached(
    obj: &Object,
    objects: crate::game_logic::HostObjectRead<'_>,
    frame: u32,
    enhanced: bool,
    script_time_frozen: bool,
    script_camera_time_frozen: bool,
    show_client_physics: &mut Option<bool>,
    read_show_client_physics: impl FnOnce() -> bool,
    sample_height: impl Fn(glam::Vec3) -> Option<f32>,
    visual_ini_cache: &mut game_engine::common::fast_hash::FxHashMap<
        *const crate::assets::ObjectDefinition,
        ObjectVisualIni,
    >,
) -> Option<HostPhysicsVisualFacts> {
    let appearance = map_appearance(obj.loco_appearance);
    if !appearance.has_physics_xform() {
        return None;
    }
    let params = params_for_object(obj);
    let (body, support_lift) = body_with_support(obj, objects, frame, sample_height, |target| {
        // Objects can carry separate template copies pointing at one
        // definition. Only that immutable definition supplies visual fields.
        let Some(definition) = &target.get_template().receiving_object_definition else {
            return ObjectVisualIni::default();
        };
        let key = std::sync::Arc::as_ptr(definition);
        visual_ini_cache
            .entry(key)
            .or_insert_with(|| object_visual_ini(target))
            .clone()
    });
    let enhanced = enhanced.then(|| enhanced_chassis_facts(obj, appearance));
    let show_client_physics =
        cached_show_client_physics(show_client_physics, read_show_client_physics);
    Some(HostPhysicsVisualFacts {
        appearance,
        params,
        body,
        support_lift,
        object_disabled_held: obj.contained_by.is_some(),
        show_client_physics,
        tactical_view_time_frozen: script_camera_time_frozen,
        camera_movement_finished: true,
        script_time_frozen_debug: false,
        script_time_frozen_script: script_time_frozen,
        aircraft: obj.is_kind_of(KindOf::Aircraft),
        aircraft_coupling: obj.aircraft_coupling(),
        crash_tumble: obj.crash_skid.as_ref().map(|skid| {
            let (yaw, pitch, roll) = skid.tumble(frame.wrapping_sub(skid.impact_frame) as f32);
            [yaw, pitch, roll]
        }),
        enhanced: enhanced.flatten(),
    })
}

/// Enhanced ground vehicles sway with load transfer on top of the shared
/// wheel/track contact plane from `body_with_support`.
fn enhanced_chassis_facts(obj: &Object, appearance: PhysicsVisualAppearance) -> Option<EnhancedChassisFacts> {
    let compliance = load_compliance(appearance);
    (compliance != 0.0).then(|| EnhancedChassisFacts {
        compliance,
        gravity: obj.physics_rules.gravity.abs(),
    })
}

pub(super) fn cached_show_client_physics(
    cached: &mut Option<bool>,
    read: impl FnOnce() -> bool,
) -> bool {
    *cached.get_or_insert_with(read)
}

fn map_appearance(appearance: LocomotorAppearance) -> PhysicsVisualAppearance {
    match appearance {
        LocomotorAppearance::Other => PhysicsVisualAppearance::Other,
        LocomotorAppearance::LegsTwo => PhysicsVisualAppearance::LegsTwo,
        LocomotorAppearance::WheelsFour => PhysicsVisualAppearance::WheelsFour,
        LocomotorAppearance::Treads => PhysicsVisualAppearance::Treads,
        LocomotorAppearance::Hover => PhysicsVisualAppearance::Hover,
        LocomotorAppearance::Wings => PhysicsVisualAppearance::Wings,
        LocomotorAppearance::Thrust => PhysicsVisualAppearance::Thrust,
        LocomotorAppearance::Motorcycle => PhysicsVisualAppearance::Motorcycle,
        LocomotorAppearance::Climber => PhysicsVisualAppearance::Climber,
    }
}

pub(super) fn params_for_object(obj: &Object) -> LocomotorVisualParams {
    let Some(template) = obj
        .selected_locomotor_definition
        .as_ref()
        .map(|binding| &binding.visual_physics)
    else {
        return LocomotorVisualParams::default();
    };
    LocomotorVisualParams {
        // Locomotor.cpp parses these angles as radians and BounceAmount
        // as radians per tick. The host definition retains raw INI degrees.
        accel_pitch_limit: template.accel_pitch_limit.to_radians(),
        decel_pitch_limit: template.decel_pitch_limit.to_radians(),
        bounce_kick: template.bounce_kick.to_radians() * generals_sim::time::LOGIC_FRAME_TIMESTEP,
        pitch_stiffness: template.pitch_stiffness,
        roll_stiffness: template.roll_stiffness,
        pitch_damping: template.pitch_damping,
        roll_damping: template.roll_damping,
        pitch_by_z_vel_coef: template.pitch_by_z_vel_coef,
        thrust_roll: template.thrust_roll,
        wobble_rate: template.wobble_rate,
        min_wobble: template.min_wobble,
        max_wobble: template.max_wobble,
        forward_vel_coef: template.forward_vel_coef,
        lateral_vel_coef: template.lateral_vel_coef,
        forward_accel_coef: template.forward_accel_coef,
        lateral_accel_coef: template.lateral_accel_coef,
        uniform_axial_damping: template.uniform_axial_damping,
        has_suspension: template.has_suspension,
        max_wheel_extension: template.maximum_wheel_extension,
        wheel_turn_angle: template.wheel_turn_angle.to_radians(),
        rudder_correction_degree: template.rudder_correction_degree,
        rudder_correction_rate: template.rudder_correction_rate,
        elevator_correction_degree: template.elevator_correction_degree,
        elevator_correction_rate: template.elevator_correction_rate,
    }
}

/// Shared body sampling uses each actual Object's immutable content.
#[cfg(test)]
pub(super) fn body_for_object(
    obj: &Object,
    objects: crate::game_logic::HostObjectRead<'_>,
    frame: u32,
    sample_height: impl Fn(glam::Vec3) -> Option<f32>,
    definition: impl FnMut(&Object) -> ObjectVisualIni,
) -> PhysicsVisualBody {
    body_with_support(obj, objects, frame, sample_height, definition).0
}

fn body_with_support(
    obj: &Object,
    objects: crate::game_logic::HostObjectRead<'_>,
    frame: u32,
    sample_height: impl Fn(glam::Vec3) -> Option<f32>,
    mut definition: impl FnMut(&Object) -> ObjectVisualIni,
) -> (PhysicsVisualBody, f32) {
    let pos = obj.get_position();
    // Drawable.cpp:1580-1606 consumes per-frame vectors. Wings and wheeled vehicles
    // march XZ in units/sec, but the lift and contact owners already use
    // per-frame Y. Scaling that component again hides climbs and dives.
    let seconds_per_logic_frame = generals_sim::time::LOGIC_FRAME_TIMESTEP;
    let mut step = glam::Vec3::splat(seconds_per_logic_frame);
    if matches!(
        obj.loco_appearance,
        LocomotorAppearance::Wings | LocomotorAppearance::Motorcycle | LocomotorAppearance::WheelsFour
    ) {
        step.y = 1.0;
    }
    let vel = obj.movement.velocity * step;
    let accel = obj.previous_acceleration() * step;
    let dir = obj.unit_direction_vector_2d();
    let self_ini = definition(obj);
    let (major_radius, minor_radius, bounding_circle_radius, _) =
        host_geometry_radii(obj, &self_ini);
    let contact = matches!(obj.loco_appearance, LocomotorAppearance::WheelsFour
        | LocomotorAppearance::Motorcycle | LocomotorAppearance::Treads)
        && obj.pathfind_layer == PathfindLayerEnum::Ground as u8 && !obj.is_significantly_above_terrain();
    let support = contact.then(|| {
        let bike = obj.loco_appearance == LocomotorAppearance::Motorcycle;
        chassis_support(&sample_height, pos, dir, major_radius, if bike { 0. } else { minor_radius })
    }).flatten();
    let (terrain_normal_x, terrain_normal_y, terrain_normal_z) = support
        .map(|(n, _)| n)
        .unwrap_or_else(|| terrain_normal_zup_from_height_samples(sample_height, pos));
    // The gameplay origin sits on the center sample. A vehicle bridging
    // a depression instead rests on its axles, even with a one-piece mesh.
    let support_lift = support.map_or(0., |(_, height)| {
        (height - obj.ground_height).clamp(0., (major_radius * 0.12).min(1.8).max(0.))
    });
    let overlap = obj
        .collision_interaction.current_overlap
        .and_then(|id| objects.lookup(&id))
        .map(|other| {
            let other_pos = other.get_position();
            let other_ini = definition(other);
            let (_, _, other_circle, other_height) = host_geometry_radii(other, &other_ini);
            OverlapVisualTarget {
                is_shrubbery: host_kindof_token(&other_ini, "SHRUBBERY"),
                is_low_overlappable: host_kindof_token(&other_ini, "LOW_OVERLAPPABLE"),
                is_infantry: other.is_kind_of(KindOf::Infantry),
                front_crushed: other.front_crushed,
                back_crushed: other.back_crushed,
                pos_x: other_pos.x,
                pos_y: other_pos.z,
                bounding_circle_radius: other_circle,
                max_height_above_position: other_height,
            }
        });
    let body = PhysicsVisualBody {
        has_object: true,
        has_ai: true,
        has_physics: true,
        dir_x: dir.x,
        dir_y: dir.y,
        vel_x: vel.x,
        vel_y: vel.z,
        vel_z: vel.y,
        accel_x: accel.x,
        accel_y: accel.z,
        accel_z: accel.y,
        velocity_magnitude: vel.length(),
        forward_speed_2d: obj.forward_speed_2d() * seconds_per_logic_frame,
        is_motive: obj.is_motive(frame),
        turning: match obj.physics_turning {
            PhysicsTurningType::TurnNegative => -1,
            PhysicsTurningType::TurnNone => 0,
            PhysicsTurningType::TurnPositive => 1,
        },
        cur_locomotor_speed: obj.movement.max_speed * seconds_per_logic_frame,
        pos_x: pos.x,
        pos_y: pos.z,
        pos_z: pos.y,
        terrain_height: obj.ground_height,
        terrain_normal_x,
        terrain_normal_y,
        terrain_normal_z,
        significantly_above_terrain: obj.is_significantly_above_terrain(),
        major_radius,
        minor_radius,
        bounding_circle_radius,
        current_overlap: overlap,
        previous_overlap_valid: obj.collision_interaction.previous_overlap.is_some(),
    };
    (body, support_lift)
}

#[cfg(test)]
mod significantly_above_terrain_tests {
    use super::*;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};

    #[test]
    fn body_for_object_uses_worlds_parsed_gravity_for_significantly_above_terrain() {
        let mut logic = GameLogic::new();
        let mut tpl = ThingTemplate::new("PhysicsVisualTank");
        tpl.add_kind_of(KindOf::Vehicle);
        logic.templates.insert("PhysicsVisualTank".into(), tpl);
        let low_id = logic
            .create_object("PhysicsVisualTank", Team::USA, glam::Vec3::new(10.0, 2.0, 10.0))
            .unwrap();
        let high_id = logic
            .create_object("PhysicsVisualTank", Team::USA, glam::Vec3::new(10.0, 12.0, 10.0))
            .unwrap();
        let make_body = |logic: &GameLogic, id| {
            let obj = logic.host_object(id).unwrap();
            body_for_object(
                obj,
                logic.host_objects(),
                1,
                |_| Some(0.0),
                |_| ObjectVisualIni::default(),
            )
        };

        // Retail parsed gravity (-64/900): threshold is -(3*3)*(-64/900) = 0.64.
        // Height 2.0 is significantly above terrain (whereas old hardcoded 9.0 returned false).
        {
            let obj = logic.host_object_mut(low_id).unwrap();
            obj.ground_height = 0.0;
            obj.physics_rules.gravity = -64.0 / 900.0;
        }
        assert!(
            make_body(&logic, low_id).significantly_above_terrain,
            "retail gravity -64/900 gives threshold 0.64, so height 2.0 must be airborne"
        );

        // Stronger authored gravity (-2.0): threshold is -(3*3)*(-2.0) = 18.0.
        // Height 12.0 is NOT significantly above terrain (whereas old hardcoded 9.0 returned true).
        {
            let obj = logic.host_object_mut(high_id).unwrap();
            obj.ground_height = 0.0;
            obj.physics_rules.gravity = -2.0;
        }
        assert!(
            !make_body(&logic, high_id).significantly_above_terrain,
            "gravity -2.0 gives threshold 18.0, so height 12.0 must remain grounded"
        );
    }
}

/// Fit a support plane through four contact points instead of pivoting on
/// the single heightmap triangle under the center of a long vehicle.
fn chassis_support(
    height: impl Fn(glam::Vec3) -> Option<f32>, pos: glam::Vec3, dir: Vec2, major: f32, minor: f32,
) -> Option<((f32, f32, f32), f32)> {
    let wheelbase = 0.75 * major;
    let track = 0.8 * minor;
    if !(wheelbase > 0.1 && track >= 0.) { return None; }
    let axle = |x: f32, y: f32| {
        let d = dir * x + dir.perp() * y;
        height(pos + glam::Vec3::new(d.x, 0., d.y))
    };
    let a = axle(wheelbase, track)?;
    let b = if track > 0.1 { axle(wheelbase, -track)? } else { a };
    let c = axle(-wheelbase, track)?;
    let d = if track > 0.1 { axle(-wheelbase, -track)? } else { c };
    let slope = dir * ((a + b - c - d) / (4. * wheelbase))
        + dir.perp() * ((a + c - b - d) / (4. * track.max(0.1)));
    let n = (-slope).extend(1.).try_normalize()?;
    Some(((n.x, n.y, n.z), (a + b + c + d) * 0.25))
}

#[test]
fn chassis_contact_plane_is_independent_of_heading_on_a_ramp() {
    for dir in [Vec2::X, Vec2::Y, Vec2::splat(0.5_f32.sqrt())] {
        let ((x, y, z), _) = chassis_support(|p| Some(0.25 * p.x - 0.5 * p.z),
            glam::Vec3::ZERO, dir, 10., 4.).unwrap();
        assert!((x / z + 0.25).abs() < 1e-5 && (y / z - 0.5).abs() < 1e-5);
    }
}

#[test]
fn wheel_contacts_bridge_a_rut_and_bikes_follow_one_track() {
    let height = |p: glam::Vec3| Some(if p.x.abs() < 1. { 0. } else { 1. + p.z.abs() });
    let sample = |width| chassis_support(height, glam::Vec3::ZERO, Vec2::X, 8., width).unwrap();
    assert_eq!(sample(0.), ((0., 0., 1.), 1.));
    assert_eq!(sample(2.5), ((0., 0., 1.), 3.));
}
