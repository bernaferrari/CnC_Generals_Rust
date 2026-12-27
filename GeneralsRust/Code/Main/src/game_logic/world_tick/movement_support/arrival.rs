use super::*;

// Which controller observed arrival determines how to advance a route
// and whether altitude maintenance already ran this frame.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Arrival {
    /// The cursor was already at its final goal before integration.
    Projected,
    Thrust,
    Travel,
    Coincident,
}

impl GameLogic {
    pub(super) fn arrive_at_goal(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        arrival: Arrival,
        outcome: &mut MarchOutcome,
        travel_pass: &mut TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(obj) = self.objects.get_mut(&id) else {
            return false;
        };
        // The old way ends here, but a new order is already being looked up.
        if self.motion_rules.enhanced()
            && obj.waiting_for_path
            && !obj.movement_yield.is_moving_away()
        {
            return true;
        }
        let thrust = arrival == Arrival::Thrust;
        if obj.movement.has_next_path_node() && arrival != Arrival::Coincident {
            if thrust {
                obj.movement.path_cursor.advance(&obj.movement.path);
            } else if goal.advanced_index_this_frame {
                return true;
            } else if self.motion_rules.enhanced()
                && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
            {
                // The steering lead reaches at most one bend ahead.
                obj.movement.path_cursor.advance(&obj.movement.path);
            } else {
                // Same projection advance as the
                // top-of-loop; reaching the lead's vicinity
                // counts as at least the current node.
                let reached_pos = obj.get_position();
                let before = obj.movement.path_cursor;
                obj.movement.path_cursor =
                    generals_sim::object::path_progression::advance_path_cursor_after_lead_reach(
                        &obj.movement.path,
                        before,
                        reached_pos,
                    );
            }
            obj.refresh_follow_path_extra_distance();
            let mut next = obj
                .movement
                .current_path_position()
                .expect("next path node");
            if !goal.keep_goal_y {
                next.y = obj.get_position().y;
            }
            obj.movement.target_position = Some(next);

            return true;
        }
        // Out of a friend's way. Now back to where he was told to go.
        if !thrust && obj.resume_after_yield() {
            return true;
        }
        obj.note_waypoint_path_arrival();
        let tick = MarchTick {
            dt: goal.dt,
            pose_frame: goal.pose_frame,
            enhanced: self.motion_rules.enhanced(),
        };
        self.finish_route(id, tick, arrival, outcome, travel_pass, effects)
    }

    /// Arrival before and after a step shares the same task transition.
    /// A projected arrival still owes the caller an altitude and contact
    /// update. The other controllers have already committed that motion.
    pub(super) fn finish_route(
        &mut self,
        id: ObjectId,
        tick: MarchTick,
        arrival: Arrival,
        outcome: &mut MarchOutcome,
        travel_pass: &mut TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(obj) = self.objects.get_mut(&id) else {
            return false;
        };
        let projected = arrival == Arrival::Projected;
        let thrust = arrival == Arrival::Thrust;
        if arrival != Arrival::Coincident && obj.needs_internal_move_arrival_observation() {
            if !thrust {
                outcome.plant_goal = obj.movement.path.last().copied();
            }
            obj.finish_locomotor_path_leg(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));

            if !obj.holds_air_position_when_idle() {
                return true;
            }
        } else if obj.holds_air_position_when_idle() {
            if thrust || projected {
                obj.movement.clear_path();
                obj.movement.target_position = None;
                obj.maintain_pos_valid = false;
                obj.can_path_through_units = false;
                obj.ignored_obstacle_id = None;
                obj.queue_for_path_frame = 0;
                obj.set_precise_z_pos(false);
                obj.set_status_moving(false);
                if adjusts_destination_now(obj) {
                    obj.set_locomotor_goal_none();
                }
            } else {
                obj.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                // C++ AIUpdateInterface::update consumes
                // m_movementComplete appearance-agnostically:
                // setQueueForPathTime(0), destroyPath()
                // (m_path NULL + m_waitingForPath FALSE +
                // setLocomotorGoalNone), MOVING clear, and
                // ignoreObstacle(NULL) (AIUpdate.cpp:1018-1045).

                if arrival == Arrival::Travel {
                    obj.maintain_pos_valid = false;
                }
                obj.movement.clear_path();
                obj.movement.target_position = None;
                obj.waiting_for_path = false;
                obj.pending_quick_path_goal = false;
                obj.queue_for_path_frame = 0;
                obj.set_status_moving(false);
                obj.can_path_through_units = false;
                obj.ignored_obstacle_id = None;
                obj.set_precise_z_pos(false);
                obj.set_locomotor_goal_none();

                if arrival == Arrival::Coincident {
                    return true;
                }
            }
        } else if !thrust
            && !projected
            && obj.has_temporary_ai_move()
            && !matches!(obj.ai_state(), AIState::Moving)
        {
            outcome.plant_goal = Some(obj.get_position());
            obj.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.ignored_obstacle_id = None;
            obj.set_locomotor_goal_none();

            return true;
        } else {
            outcome.plant_goal = obj.movement.path.last().copied();
            if matches!(obj.ai_state(), AIState::AttackMoving) {
                obj.movement.clear_path();
                obj.movement.target_position = None;
                let crate_leg = obj
                    .requested_victim_id
                    .is_some_and(|id| self.host_money_crates.get(id).is_some());
                if crate_leg {
                    obj.requested_victim_id = None;
                }
                let resume = if crate_leg {
                    obj.requested_destination
                } else {
                    None
                };
                if let Some(dest) = resume {
                    obj.movement.target_position = Some(dest);
                    obj.set_status_moving(true);
                } else {
                    obj.set_status_moving(false);
                    if adjusts_destination_now(obj) {
                        obj.set_locomotor_goal_none();
                    }
                }
            } else if !(projected && tick.enhanced && obj.waiting_for_path) {
                outcome.finish_move(obj, &mut self.queued_audio_events);
            }

            return true;
        }
        // Idle aircraft maintain their pose once, after releasing the mutable object.

        self.maintain_owned_locomotor_appearance_with_effects(
            id,
            tick.dt,
            tick.pose_frame,
            travel_pass,
            effects,
        ) && self.objects.contains_key(&id)
    }
}
