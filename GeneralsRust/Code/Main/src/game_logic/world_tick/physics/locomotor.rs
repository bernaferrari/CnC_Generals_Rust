use super::*;

use crate::lock_or_recover;

impl GameLogic {
    /// C++ `Locomotor::handleBehaviorZ` live pose (Locomotor.cpp:2196-2323).
    ///
    /// `Z_SURFACE_RELATIVE_HEIGHT` / `Z_SMOOTH_RELATIVE_TO_HIGHEST_LAYER` apply
    /// Locomotor::handleBehaviorZ observes this receiving world now. Motive
    /// branches only accumulate force; source kinematic branches finish their
    /// immediate callback before the caller resumes its registered actor.
    pub(in crate::game_logic) fn apply_owned_locomotor_z_with_effects(
        &mut self,
        id: ObjectId,
        goal_y: Option<f32>,
        frame: u32,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(object) = self.objects.get(&id) else {
            return Ok(false);
        };
        if object.motion.locomotor.selected_locomotor_definition.is_none() {
            if object.motion.locomotor.cur_locomotor_name.is_some() {
                return Err(generals_sim::GameLogicError::Configuration(
                    "Z controller has a named locomotor without its admitted definition".into(),
                ));
            }
            return Ok(true); // source has no current locomotor: no motive controller
        }
        let position = object.get_position();
        let goal_y = goal_y.or_else(|| object.movement.target_position.map(|position| position.y));
        // Locomotor.cpp:2196 switches on the active controller before
        // querying terrain. Sample at this pose, after any steering callback.
        let terrain = super::super::movement_support::movement_terrain(
            &self.services.world_services,
            &self.pathfinding_system.grid,
            self.battle.terrain.as_ref(),
        );
        let raw = || terrain.raw_ground(position, object.motion.surface.ground_height);
        let (surface, highest) = match object.motion.locomotor.loco_behavior_z {
            LocomotorBehaviorZ::NoZMotiveForce => return Ok(true),
            LocomotorBehaviorZ::FixedAbsoluteHeight | LocomotorBehaviorZ::AbsoluteHeight => (0., 0.),
            LocomotorBehaviorZ::SmoothRelativeToHighestLayer => (0., terrain.highest_surface(object)),
            LocomotorBehaviorZ::RelativeToGroundAndBuildings => {
                (self.ground_or_structure_height_at(position, raw()), 0.)
            }
            LocomotorBehaviorZ::SeaLevel => {
                let level = if self.is_underwater_at(position) {
                    self.water_surface_at(position).unwrap_or_else(raw)
                } else {
                    self.pathfinding_system.grid.layer_height_clipped(
                        position,
                        object.motion.pathfind_layer,
                        raw(),
                    )
                };
                (level, 0.)
            }
            LocomotorBehaviorZ::FixedSurfaceRelativeHeight | LocomotorBehaviorZ::SurfaceRelativeHeight => {
                (self.surface_ht_at(position).unwrap_or_else(raw), 0.)
            }
        };
        let trigger_position =
            lock_or_recover(&self.host_trigger_world).object_integer_position(id.0);
        let Some(object) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        let step = object.prepare_behavior_z(surface, goal_y, highest, frame);
        let reaction = step.position.map(|position| {
            object.prepare_owned_position_tree_reaction(
                position,
                frame,
                &mut effects.reborrow_for_world(
                    &mut self.partition_manager,
                    &self.host_trigger_world,
                    &self.team_factory,
                ),
                trigger_position,
            )
        });
        // The registered object is never taken out. Release its bounded loan
        // before the source-immediate kinematic callback and resolve its birth.
        Ok(reaction
            .is_none_or(|reaction| self.complete_owned_position_reaction(id, reaction, effects)))
    }

    pub(in crate::game_logic) fn move_owned_thrust_with_effects(
        &mut self,
        id: ObjectId,
        target: crate::game_logic::object::ThrustGoal,
        frame: u32,
        braking: bool,
        surface_y: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let trigger_position = lock_or_recover(&self.host_trigger_world)
            .object_integer_position(id.0);
        let Some(object) = self.objects.get_mut(&id) else {
            return false;
        };
        let birth = std::sync::Arc::downgrade(&object.display.visual_draw_identity_token);
        let mut step = object.prepare_thrust_step(
            target,
            frame,
            braking,
            surface_y,
            Some(trigger_position),
            &mut effects.reborrow_for_world(
                &mut self.partition_manager,
                &self.host_trigger_world,
                &self.team_factory,
            ),
        );
        if let Some(reaction) = step.reaction.take()
            && !self.complete_owned_position_reaction(id, reaction, effects)
        {
            return false;
        }
        let Some(object) = self.objects.get_mut(&id).filter(|object| {
            birth.ptr_eq(&std::sync::Arc::downgrade(
                &object.display.visual_draw_identity_token,
            ))
        }) else {
            return false;
        };
        object.finish_owned_thrust_step(step, frame);
        true
    }
    pub(in super::super) fn maintain_owned_locomotor_appearance_with_effects(
        &mut self,
        id: ObjectId,
        dt: f32,
        frame: u32,
        travel_pass: &mut super::super::motion_sweep::TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(object) = self.objects.get_mut(&id) else {
            return false;
        };
        if object.motion.locomotor.loco_appearance == LocomotorAppearance::Wings {
            object.begin_loco_maintain_appearance(frame);
            let Some((desired, speed)) = object.prepare_wings_maintain(frame) else {
                return true;
            };
            let _ = object;
            let dt = dt.max(1.0 / 30.0);
            if self
                .rotate_owned_towards_position_with_effects(id, desired, dt, frame, effects)
                .is_none()
            {
                return false;
            }
            let Some(object) = self.objects.get_mut(&id) else {
                return false;
            };
            object.apply_forward_speed_force(speed, dt, frame);
            let mut position = object.get_position();
            position.x += object.movement.velocity.x * dt;
            position.z += object.movement.velocity.z * dt;
            // Wings clear their temporary steering point below. The contact
            // phase must still know we already integrated XZ this frame.
            object.motion.locomotor.horizontal_stepped_frame = Some(frame);
            let _ = object;
            // Circling is still a flight leg. Share the same swept segments
            // as ordered movement before publishing the new pose.
            let position = if self.rules.motion_rules.enhanced() {
                self.sweep_locomotor_step(id, position, false, travel_pass)
            } else {
                position
            };
            if !self.set_owned_object_position_with_effects(id, position, frame, effects) {
                return false;
            }
            let Some(object) = self.objects.get_mut(&id) else {
                return false;
            };
            object.movement.target_position = None;
            return true;
        }
        if object.motion.locomotor.loco_appearance != LocomotorAppearance::Thrust {
            // Only Thrust consumes a surface during appearance maintenance.
            object.loco_maintain_appearance_with_effects(
                dt,
                frame,
                0.,
                &mut effects.reborrow_for_world(
                    &mut self.partition_manager,
                    &self.host_trigger_world,
                    &self.team_factory,
                ),
            );
            return true;
        }
        object.begin_loco_maintain_appearance(frame);
        let Some(goal) = object.motion.locomotor.maintain_pos else {
            return true;
        };
        let surface_y = super::super::movement_support::movement_terrain(
            &self.services.world_services,
            &self.pathfinding_system.grid,
            self.battle.terrain.as_ref(),
        )
        .surface_at(object.get_position(), object.motion.surface.ground_height);
        let speed = object.motion.locomotor.min_speed;
        let braking = object.motion.locomotor.is_braking;
        self.move_owned_thrust_with_effects(
            id,
            crate::game_logic::object::ThrustGoal {
                position: goal,
                path_distance: 0.,
                speed,
            },
            frame,
            braking,
            surface_y,
            effects,
        )
    }

    #[cfg(test)]
    pub fn apply_live_handle_behavior_z_for_test(
        obj: &mut Object,
        surface_y: f32,
        goal_y: Option<f32>,
    ) {
        // Explicit component surface input. Lift remains a force until the
        // actual Physics method is called, exactly as on the World route.
        obj.handle_behavior_z_with_highest_surface(surface_y, goal_y, surface_y, 0);
    }
}
