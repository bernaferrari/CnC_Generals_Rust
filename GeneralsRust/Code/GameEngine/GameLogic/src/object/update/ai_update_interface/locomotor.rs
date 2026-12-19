//! Locomotor bridge and locomotor-set selection for `AIUpdateInterface`.
//!
//! Ported from C++ `AIUpdate.cpp` (`doLocomotor`, `chooseGoodLocomotorFromCurrentSet`,
//! `chooseLocomotorSet`, and goal setters).

use super::{
    AI_FAST_AS_POSSIBLE, AIUpdateInterface, LocoGoalType, current_pathfinder,
    dual_world_registry_unavailable, ignore_obstacle_id_opt, normalize_relative_angle,
};
use crate::common::{
    AsciiString, BodyDamageType, Coord3D, INVALID_ID, LOGICFRAMES_PER_SECOND, LocomotorSetType,
    ObjectStatusMaskType, ObjectStatusTypes, Real, UnsignedInt, WhichTurretType,
};
use crate::helpers::TheGameLogic;
use crate::locomotor::{
    ActivePath, BodyDamageType as LocoBodyDamageType, Locomotor, SURFACE_AIR, SURFACE_GROUND,
};
use crate::modules::PhysicsBehavior;
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;

struct LocomotorStep {
    current_pos: Coord3D,
    current_angle: Real,
    current_speed: Real,
    body_condition: LocoBodyDamageType,
    speed: Real,
}

fn apply_turn_physics(
    physics: &mut dyn PhysicsBehavior,
    old_angle: Real,
    new_angle: Real,
    dt: Real,
) {
    let yaw_delta = normalize_relative_angle(new_angle - old_angle);
    physics.set_yaw_rate(yaw_delta / dt);
    physics.set_turning(if yaw_delta > 0.0 {
        1
    } else if yaw_delta < 0.0 {
        -1
    } else {
        0
    });
}

impl AIUpdateInterface {
    /// C++ AIUpdateInterface::doLocomotor – execute locomotor movement along path.
    /// Returns UpdateSleepTime hint.  Ported from AIUpdate.cpp (approx line 2000+).
    pub fn do_locomotor(&mut self) -> UnsignedInt {
        self.choose_locomotor_from_current_set();

        if self.is_blocked {
            self.blocked_frames = self.blocked_frames.saturating_add(1);
        } else {
            self.blocked_frames = 0;
        }
        self.is_blocked = false;
        let blocked = self.blocked_frames > 0;

        if self.cur_locomotor_tag != 0 {
            match self.locomotor_goal_type {
                LocoGoalType::None => {}
                LocoGoalType::PositionOnPath => {
                    if self.path.is_none() && self.waiting_for_path {
                        return u32::MAX;
                    }
                    self.locomotor_move_along_path(blocked);
                }
                LocoGoalType::PositionExplicit => {
                    self.locomotor_move_towards(self.locomotor_goal_data, blocked);
                }
                LocoGoalType::Angle => {
                    self.locomotor_rotate_towards(self.locomotor_goal_data.x);
                }
            }

            if !blocked && self.blocked_frames > 1 {
                self.blocked_frames = 1;
            }
            self.cur_max_blocked_speed = AI_FAST_AS_POSSIBLE;
        }

        0
    }

    fn prepare_locomotor_step(&mut self, blocked: bool) -> Option<LocomotorStep> {
        let (current_pos, current_angle, body_condition) = self.owner_locomotor_inputs()?;
        let current_speed = self.owner_forward_speed_2d();
        self.apply_cur_locomotor_physics_options();
        let mut speed = {
            let locomotor = self.cur_locomotor.as_ref()?;
            self.clamped_desired_speed(locomotor, body_condition)
        };
        speed = self.apply_blocked_speed_limit(speed, blocked);
        Some(LocomotorStep {
            current_pos,
            current_angle,
            current_speed,
            body_condition,
            speed,
        })
    }

    fn locomotor_move_along_path(&mut self, blocked: bool) {
        if !self.is_doing_ground_movement() {
            if let Some(goal_pos) = self.path.as_ref().and_then(|path| path.last()).copied() {
                self.locomotor_move_towards(goal_pos, blocked);
            }
            return;
        }

        let Some(path) = self.path.clone() else {
            return;
        };
        let Some(step) = self.prepare_locomotor_step(blocked) else {
            return;
        };
        let Some(locomotor) = self.cur_locomotor.as_mut() else {
            return;
        };
        let current_frame = TheGameLogic::get_frame();
        let path_changed = locomotor
            .active_path
            .as_ref()
            .map(|active_path| active_path.waypoints != path)
            .unwrap_or(true);
        if path_changed {
            locomotor.active_path = Some(ActivePath::new(path, current_frame));
        }
        // C++ Locomotor.cpp:929-945, AIUpdate.cpp:2149,2220: locomotor rates are
        // per logic frame (delta_time = 1.0), matching ai_loco.rs.
        let delta_time = 1.0;
        if let Some((new_pos, new_angle, new_speed)) = locomotor.update_path_following(
            step.current_pos,
            step.current_angle,
            step.current_speed,
            step.body_condition,
            step.speed,
            current_frame,
            delta_time,
        ) {
            self.apply_locomotor_result(
                step.current_pos,
                step.current_angle,
                new_pos,
                new_angle,
                new_speed,
            );
        }
        self.do_final_position = false;
    }

    fn locomotor_move_towards(&mut self, goal_pos: Coord3D, blocked: bool) {
        let Some(step) = self.prepare_locomotor_step(blocked) else {
            return;
        };
        let Some(locomotor) = self.cur_locomotor.as_mut() else {
            return;
        };
        // C++ Locomotor.cpp:929-945, AIUpdate.cpp:2149,2220: per logic frame.
        let delta_time = 1.0;
        let (new_pos, new_angle, new_speed) = locomotor.move_towards(
            step.current_pos,
            step.current_angle,
            step.current_speed,
            goal_pos,
            step.speed,
            step.body_condition,
            delta_time,
        );
        self.apply_locomotor_result(
            step.current_pos,
            step.current_angle,
            new_pos,
            new_angle,
            new_speed,
        );
        self.do_final_position = false;
    }

    fn locomotor_rotate_towards(&mut self, angle: Real) {
        let Some((current_pos, current_angle, body_condition)) = self.owner_locomotor_inputs()
        else {
            return;
        };
        let current_speed = self.cur_locomotor_speed;
        let Some(locomotor) = self.cur_locomotor.as_mut() else {
            return;
        };
        let pivot_radius = OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner| {
                owner.get_geometry_info().get_bounding_circle_radius()
            })
            .unwrap_or(0.0);
        let min_speed = locomotor.template.min_speed;
        // C++ Locomotor.cpp:866-896: rates are per logic frame.
        let delta_time = 1.0;
        let (new_pos, new_angle, new_speed, z_accel) = locomotor
            .loco_update_move_towards_angle_with_pivot(
                current_pos,
                current_angle,
                angle,
                current_speed,
                body_condition,
                delta_time,
                pivot_radius,
            );
        if min_speed > 0.0 {
            self.apply_locomotor_result(current_pos, current_angle, new_pos, new_angle, new_speed);
        } else {
            // C++ Locomotor.cpp:887-896: rotate-in-place (minSpeed == 0) applies
            // pivot rotation and Z-axis lift force without clobbering forward speed
            // or zeroing horizontal velocity.
            let _ = OBJECT_REGISTRY.with_object_mut(self.owner_object_id, |owner| {
                let _ = owner.set_position(&new_pos);
                let _ = owner.set_orientation(new_angle);
                if let Some(physics) = owner.get_physics() {
                    if let Ok(mut physics) = physics.access() {
                        if z_accel.abs() > 1.0e-6 {
                            let mass = physics.get_mass();
                            physics.apply_motive_force(&Coord3D::new(0.0, 0.0, z_accel * mass));
                        }
                        let dt = 1.0 / LOGICFRAMES_PER_SECOND as Real;
                        apply_turn_physics(&mut *physics, current_angle, new_angle, dt);
                    }
                }
            });
        }
        self.do_final_position = false;
    }

    fn owner_locomotor_inputs(&self) -> Option<(Coord3D, Real, LocoBodyDamageType)> {
        // Wave 282: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        OBJECT_REGISTRY.with_object(self.owner_object_id, |owner| {
            (
                *owner.get_position(),
                owner.get_orientation(),
                Self::owner_body_damage_type(owner),
            )
        })
    }

    fn owner_body_damage_type(owner: &Object) -> LocoBodyDamageType {
        owner
            .get_body_module()
            .and_then(|body| body.lock().ok().map(|guard| guard.get_damage_state()))
            .map(|state| match state {
                BodyDamageType::Pristine => LocoBodyDamageType::Pristine,
                BodyDamageType::Damaged => LocoBodyDamageType::Damaged,
                BodyDamageType::ReallyDamaged => LocoBodyDamageType::ReallyDamaged,
                BodyDamageType::Rubble => LocoBodyDamageType::Rubble,
            })
            .unwrap_or(LocoBodyDamageType::Pristine)
    }

    /// C++ Locomotor.cpp:925 setPhysicsOptions every move-towards tick.
    fn apply_cur_locomotor_physics_options(&self) {
        let Some(loco) = self.cur_locomotor.as_ref() else {
            return;
        };
        let Some(obj) = OBJECT_REGISTRY.get_object(self.owner_object_id) else {
            return;
        };
        let Ok(owner) = obj.try_read() else {
            return;
        };
        let Some(physics) = owner.get_physics() else {
            return;
        };
        drop(owner);
        if let Ok(mut phys) = physics.try_access() {
            loco.apply_physics_options(&mut *phys);
        }
    }

    /// C++ physics->getForwardSpeed2D() for locomotor currentSpeed.
    fn owner_forward_speed_2d(&self) -> Real {
        OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner| {
                owner
                    .get_physics()
                    .and_then(|physics| physics.access().ok().map(|g| g.get_forward_speed_2d()))
                    .unwrap_or(self.cur_locomotor_speed)
            })
            .unwrap_or(self.cur_locomotor_speed)
    }

    fn clamped_desired_speed(&self, locomotor: &Locomotor, condition: LocoBodyDamageType) -> Real {
        let max_speed = locomotor.get_max_speed_for_condition(condition);
        if self.desired_speed == AI_FAST_AS_POSSIBLE || self.desired_speed > max_speed {
            max_speed
        } else {
            self.desired_speed
        }
    }

    fn apply_blocked_speed_limit(&mut self, speed: Real, blocked: bool) -> Real {
        if blocked && speed > self.cur_max_blocked_speed {
            let capped = self.cur_max_blocked_speed;
            if self.bump_speed_limit > capped {
                self.bump_speed_limit = capped;
            }
            self.bump_speed_limit *= 0.95;
            self.bump_speed_limit
        } else {
            if self.bump_speed_limit < AI_FAST_AS_POSSIBLE {
                if self.bump_speed_limit < speed * 0.2 {
                    self.bump_speed_limit = speed * 0.2;
                }
                self.bump_speed_limit *= 1.05;
            }
            speed.min(self.bump_speed_limit)
        }
    }

    fn apply_locomotor_result(
        &mut self,
        old_pos: Coord3D,
        old_angle: Real,
        new_pos: Coord3D,
        new_angle: Real,
        new_speed: Real,
    ) {
        self.cur_locomotor_speed = new_speed;
        if let Some((yaw, pitch)) = self.get_turret_rot_and_pitch(WhichTurretType::Main) {
            let _ = OBJECT_REGISTRY.with_object_mut(self.owner_object_id, |owner| {
                owner.cached_main_turret_yaw = yaw;
                owner.cached_main_turret_pitch = pitch;
                owner.cached_main_turret_valid = true;
            });
        }
        let _ = OBJECT_REGISTRY.with_object_mut(self.owner_object_id, |owner| {
            let _ = owner.set_position(&new_pos);
            let _ = owner.set_orientation(new_angle);
            if let Some(physics) = owner.get_physics() {
                if let Ok(mut physics) = physics.access() {
                    let delta_time = 1.0 / LOGICFRAMES_PER_SECOND as Real;
                    let velocity = (new_pos - old_pos) / delta_time;
                    physics.set_velocity(&velocity);
                    apply_turn_physics(&mut *physics, old_angle, new_angle, delta_time);
                }
            }

            if let Some(locomotor) = self.cur_locomotor.as_ref() {
                let airborne = owner.get_height_above_terrain()
                    > locomotor.template.airborne_targeting_height as Real;
                owner.set_status(
                    ObjectStatusMaskType::from_status(ObjectStatusTypes::AirborneTarget),
                    airborne,
                );
            }
        });
    }

    /// C++ AIUpdateInterface::setLocomotorGoalPositionOnPath – sets the
    /// locomotor movement target from the current path.
    pub fn set_locomotor_goal_position_on_path(&mut self) {
        self.locomotor_goal_type = LocoGoalType::PositionOnPath;
        self.locomotor_goal_data = Coord3D::ZERO;
    }

    /// C++ AIUpdateInterface::setLocomotorGoalExplicit
    pub fn set_locomotor_goal_position_explicit(&mut self, new_pos: Coord3D) {
        self.locomotor_goal_type = LocoGoalType::PositionExplicit;
        self.locomotor_goal_data = new_pos;
    }

    /// C++ AIUpdateInterface::setLocomotorGoalOrientation
    pub fn set_locomotor_goal_orientation(&mut self, angle: Real) {
        self.locomotor_goal_type = LocoGoalType::Angle;
        self.locomotor_goal_data.x = angle;
    }

    /// C++ AIUpdateInterface::setLocomotorGoalNone
    pub fn set_locomotor_goal_none(&mut self) {
        self.locomotor_goal_type = LocoGoalType::None;
    }

    /// C++ AIUpdateInterface::getCurLocomotorSpeed – current speed for AI decisions.
    /// Ported from AIUpdate.cpp:774.
    pub fn get_cur_locomotor_speed(&self) -> Real {
        if self.cur_locomotor_tag == 0 {
            return 0.0;
        }

        self.locomotor_template(self.cur_locomotor_template.as_str())
            .map(|template| template.max_speed)
            .unwrap_or(0.0)
    }

    fn choose_locomotor_for_owner_position(
        &self,
        entries: &[AsciiString],
    ) -> Option<(usize, AsciiString, u32)> {
        // Wave 282: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        if self.owner_object_id == INVALID_ID {
            return None;
        }

        let (position, is_crusher) = OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner| {
                (owner.get_position().clone(), owner.get_crusher_level() > 0)
            })?;

        let pathfinder_arc = current_pathfinder()?;
        let pathfinder = pathfinder_arc.read().ok()?;
        let ignore_obstacle_id = ignore_obstacle_id_opt(self.ignore_obstacle_id);

        entries.iter().enumerate().find_map(|(index, entry)| {
            let template = self.locomotor_template(entry.as_str())?;
            pathfinder
                .valid_movement_position_for_surfaces(
                    template.surfaces,
                    is_crusher,
                    &position,
                    ignore_obstacle_id,
                )
                .then(|| (index, entry.clone(), template.surfaces))
        })
    }

    fn choose_ground_locomotor(
        &self,
        entries: &[AsciiString],
    ) -> Option<(usize, AsciiString, u32)> {
        entries.iter().enumerate().find_map(|(index, entry)| {
            let template = self.locomotor_template(entry.as_str())?;
            ((template.surfaces & SURFACE_GROUND) != 0)
                .then(|| (index, entry.clone(), template.surfaces))
        })
    }

    /// C++ AIUpdateInterface::chooseGoodLocomotorFromCurrentSet – selects the
    /// best locomotor from the current set for the object's current position.
    /// Ported from AIUpdate.cpp:833.
    pub fn choose_locomotor_from_current_set(&mut self) {
        let previous_locomotor_tag = self.cur_locomotor_tag;
        let previous_locomotor_template = self.cur_locomotor_template.clone();
        let previous_locomotor_surfaces = self.cur_locomotor_surfaces;
        let data = self.get_module_data();
        let entries = data
            .locomotor_sets()
            .get(&self.cur_locomotor_set)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let selected_entry = self
            .choose_locomotor_for_owner_position(entries)
            .or_else(|| {
                (previous_locomotor_tag == 0)
                    .then(|| self.choose_ground_locomotor(entries))
                    .flatten()
            });
        drop(data);

        if let Some((index, entry, surfaces)) = selected_entry {
            self.cur_locomotor_tag = (index + 1) as UnsignedInt;
            self.cur_locomotor_template = entry;
            self.cur_locomotor_surfaces = surfaces;
        } else if previous_locomotor_tag != 0 {
            self.cur_locomotor_tag = previous_locomotor_tag;
            self.cur_locomotor_template = previous_locomotor_template;
            self.cur_locomotor_surfaces = previous_locomotor_surfaces;
        } else {
            self.cur_locomotor_tag = 0;
            self.cur_locomotor_template.clear();
            self.cur_locomotor_surfaces = 0;
        }
        self.sync_cur_locomotor_state();
    }

    fn sync_cur_locomotor_state(&mut self) {
        if self.cur_locomotor_tag == 0 || self.cur_locomotor_template.is_empty() {
            self.cur_locomotor = None;
            self.cur_locomotor_speed = 0.0;
            return;
        }

        let template_name = self.cur_locomotor_template.as_str();
        let is_current = self
            .cur_locomotor
            .as_ref()
            .map(|locomotor| locomotor.get_template_name() == template_name)
            .unwrap_or(false);
        if !is_current {
            self.cur_locomotor = self
                .locomotors
                .as_ref()
                .and_then(|store| store.create_locomotor(template_name));
            self.cur_locomotor_speed = 0.0;
        }
    }

    /// C++ AIUpdateInterface::isDoingGroundMovement – true if moving along ground.
    pub fn is_doing_ground_movement(&self) -> bool {
        if self.current_locomotor_set_surfaces() == SURFACE_AIR {
            return false;
        }
        if self.cur_locomotor_tag == 0 {
            return false;
        }
        if (self.cur_locomotor_surfaces & SURFACE_AIR) != 0 {
            return false;
        }
        (self.cur_locomotor_surfaces & SURFACE_GROUND) != 0
    }

    pub fn set_locomotor_upgrade(&mut self, set: bool) {
        self.upgraded_locomotors = set;
        if matches!(
            self.cur_locomotor_set,
            LocomotorSetType::Normal | LocomotorSetType::NormalUpgraded
        ) {
            self.choose_locomotor_set(LocomotorSetType::Normal);
        }
    }

    pub fn choose_locomotor_set(&mut self, wst: LocomotorSetType) -> bool {
        let mut actual_set = wst;
        if wst == LocomotorSetType::Normal && self.upgraded_locomotors {
            actual_set = LocomotorSetType::NormalUpgraded;
        }
        if actual_set == self.cur_locomotor_set {
            return true;
        }
        if self.choose_locomotor_set_explicit(actual_set) {
            self.choose_locomotor_from_current_set();
            return true;
        }
        false
    }

    pub(super) fn choose_locomotor_set_explicit(&mut self, wst: LocomotorSetType) -> bool {
        let data = self.get_module_data();
        let Some(entries) = data.locomotor_sets().get(&wst) else {
            return false;
        };
        if entries.is_empty() {
            return false;
        }

        let locomotor_set_tag = entries.len() as UnsignedInt;
        drop(data);
        self.locomotor_set_tag = locomotor_set_tag;
        self.cur_locomotor_tag = 0;
        self.cur_locomotor_template.clear();
        self.cur_locomotor_surfaces = 0;
        self.cur_locomotor = None;
        self.cur_locomotor_speed = 0.0;
        self.cur_locomotor_set = wst;
        true
    }
}
