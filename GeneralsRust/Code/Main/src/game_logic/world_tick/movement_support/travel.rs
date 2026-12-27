//! Advance path progress before running the position controller. Keep
//! cursor changes local to the object, separate from world callbacks.
use super::*;
use crate::game_logic::elbow_room::ElbowRoom;
use generals_sim::object::path_progression::{
    advance_path_cursor_by_projection, evaluate_final_path_arrival,
};

enum MarchAction {
    Arrived,
    Drive(MarchGoal),
    Hold,
}

fn vertical_motive(obj: &Object) -> bool {
    matches!(
        obj.loco_behavior_z,
        LocomotorBehaviorZ::SurfaceRelativeHeight
            | LocomotorBehaviorZ::SmoothRelativeToHighestLayer
            | LocomotorBehaviorZ::AbsoluteHeight
            | LocomotorBehaviorZ::FixedSurfaceRelativeHeight
            | LocomotorBehaviorZ::FixedAbsoluteHeight
            | LocomotorBehaviorZ::RelativeToGroundAndBuildings
    ) || matches!(
        obj.loco_appearance,
        LocomotorAppearance::Hover | LocomotorAppearance::Wings
    )
}

// Intermediate nodes use forward projection. Only the final goal has
// an arrival radius. Never consume a second waypoint after integrating.
fn advance_cursor(
    obj: &mut Object,
    progress: Option<crate::game_logic::pathfinding::PathCursor>,
) -> bool {
    let advanced = progress.unwrap_or_else(|| {
        advance_path_cursor_by_projection(
            &obj.movement.path,
            obj.movement.path_cursor,
            obj.get_position(),
        )
    });
    if advanced == obj.movement.path_cursor {
        return false;
    }
    obj.movement.path_cursor = advanced;
    obj.refresh_follow_path_extra_distance();
    true
}

impl MarchRoute {
    fn action(
        self,
        obj: &mut Object,
        tick: MarchTick,
        inputs: MarchInputs,
        room: &ElbowRoom,
    ) -> MarchAction {
        let (angle_position_goal, lead) = match self.target {
            MarchTarget::Angle(goal) => (Some(goal), None),
            MarchTarget::Ground(lead) => (None, Some(lead)),
            MarchTarget::Direct => (None, None),
        };
        let z_motive = vertical_motive(obj);
        // C++ moveTowardsPositionClimb latches FLAG_CLIMBING on real
        // goal Z (host Y). Flattening that Y made dz==0 so CLIMBER
        // never slowed or reversed (Locomotor.cpp:1711-1739).
        let keep_goal_y = z_motive
            || matches!(obj.loco_appearance, LocomotorAppearance::Climber)
            || obj.host_uses_close_enough_dist_3d();
        let close_enough = obj.host_close_enough_dist();
        let mut advanced_index_this_frame = false;
        // C++ moveTowardsPositionLegs compares goalPos.z before the
        // XZ march flattens it (Locomotor.cpp:1596-1598).
        let mut raw_goal_y: Option<f32> = None;
        if angle_position_goal.is_none()
            && !obj.movement.path.is_empty()
            && obj.movement.path_cursor.current().is_some()
        {
            let current_pos = obj.get_position();
            advanced_index_this_frame =
                advance_cursor(obj, lead.as_ref().and_then(|lead| lead.progress));
            if !obj.movement.has_next_path_node()
                && let Some(&last) = obj.movement.path.last()
                && evaluate_final_path_arrival(
                    obj.host_locomotor_distance_to_goal(current_pos, last),
                    close_enough,
                    horiz(current_pos, last),
                    z_motive,
                )
            {
                return MarchAction::Arrived;
            }

            // Flight ignores obstacles and heads to the final node.
            let lead = lead
                .map(|lead| lead.point)
                .or_else(|| obj.movement.path.last().copied())
                .unwrap_or(current_pos);
            let mut target = lead;
            raw_goal_y = Some(lead.y);
            // Ground locos keep XZ march; Z-motive / Climber keep lead Y
            // so preferredHeight can rise and climb can latch on dz.
            if !keep_goal_y {
                target.y = current_pos.y;
            }
            obj.movement.target_position = Some(target);
        }

        let Some(target_pos) = angle_position_goal
            .map(|goal| goal.position)
            .or(obj.movement.target_position)
        else {
            return MarchAction::Hold;
        };
        let dt = if tick.enhanced && angle_position_goal.is_none() {
            tick.dt * room.march_scale(obj)
        } else {
            tick.dt
        };
        MarchAction::Drive(MarchGoal {
            target_pos,
            angle_position_goal,
            raw_goal_y,
            close_enough,
            z_motive,
            keep_goal_y,
            advanced_index_this_frame,
            allow_2d_motive: self.allow_2d_motive,
            ground_y: inputs.ground_y,
            deck_drop: inputs.deck_drop,
            climber_ahead_y: inputs.climber_ahead_y,
            dt,
            pose_frame: tick.pose_frame,
        })
    }
}

impl GameLogic {
    /// Advance the cursor once, then drive or hold position. A true result
    /// requests a fresh terrain sample at the final position.
    pub(super) fn advance_march(
        &mut self,
        id: ObjectId,
        tick: MarchTick,
        inputs: MarchInputs,
        route: MarchRoute,
        outcome: &mut MarchOutcome,
        travel_pass: &mut TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        let active = match route.action(obj, tick, inputs, &self.fieldcraft.room) {
            MarchAction::Arrived => {
                self.arrive_at_path_end(id, tick, inputs.ground_y, outcome, travel_pass, effects)?;
                return Ok(false);
            }
            MarchAction::Drive(goal) => {
                self.march_toward_goal(id, goal, outcome, travel_pass, effects)?
            }
            MarchAction::Hold => self.hold_position(id, tick, travel_pass, effects)?,
        };
        if !active {
            return Ok(false);
        }
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        // C++ AIUpdate.cpp:2270. Clamp from this frame's locomotor
        // `blocked` local, not the collision flag cleared at :2125.
        Self::finish_blocked_speed(obj, outcome.blocked);
        Ok(true)
    }

    fn hold_position(
        &mut self,
        id: ObjectId,
        tick: MarchTick,
        travel_pass: &mut TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let MarchTick { dt, pose_frame, .. } = tick;
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        let current = obj.get_position();
        let on_ground =
            !obj.is_above_terrain() && obj.pathfind_layer == PathfindLayerEnum::Ground as u8;
        let ground_height = obj.ground_height;
        let settled = obj.final_position.advance(current, on_ground, |position| {
            movement_terrain(
                &self.world_services,
                &self.pathfinding_system.grid,
                self.terrain.as_ref(),
            )
            .raw_ground(position, ground_height)
        });
        if let Some(position) = settled {
            let position = self.sweep_locomotor_step(id, position, true, travel_pass);
            if !self.publish_travel_position(id, position, pose_frame, effects)
                || !self.objects.contains_key(&id)
            {
                return Ok(false);
            }
        }
        // C++ maintainCurrentPosition: appearance, then one Z update.
        if !self.work_the_site(id, dt, travel_pass, effects)
            && !self.maintain_owned_locomotor_appearance_with_effects(
                id,
                dt,
                pose_frame,
                travel_pass,
                effects,
            )
        {
            return Ok(false);
        }
        let Some(obj) = self.objects.get(&id) else {
            return Ok(false);
        };
        let z_goal = obj.maintain_pos.map(|p| p.y);
        self.apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)
    }

    fn arrive_at_path_end(
        &mut self,
        id: ObjectId,
        tick: MarchTick,
        ground_y: f32,
        outcome: &mut MarchOutcome,
        travel_pass: &mut TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(());
        };
        if obj.resume_after_yield() {
            return Ok(());
        }
        obj.movement.path_cursor.advance(&obj.movement.path);
        obj.note_waypoint_path_arrival();
        let transport = obj.transport_movement();
        let (evacuate, exit) = (transport.pending_evacuate, transport.pending_exit);
        if !self.finish_route(
            id,
            tick,
            arrival::Arrival::Projected,
            outcome,
            travel_pass,
            effects,
        ) {
            return Ok(());
        }
        if evacuate && let Some(obj) = self.objects.get_mut(&id) {
            obj.unit_ai_runtime.update_transport_movement(|movement| {
                movement.pending_evacuate = true;
                movement.pending_exit = exit;
            });
        }
        if self.apply_owned_locomotor_z_with_effects(id, None, tick.pose_frame, effects)?
            && self.objects.contains_key(&id)
        {
            self.stamp_march_contact(id, ground_y, effects)?;
        }
        Ok(())
    }
}
