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
    // A closest-path retry may end at a neighbouring cell. Only a live
    // ordinary formation order can continue to the original post.
    fn adjusted_walker_post(&self, unit: &Object) -> Option<Vec3> {
        use super::super::contact_policy::GroundRole;
        use crate::game_logic::elbow_room::reserved_leg;

        let post = unit.motion.navigation.requested_destination?;
        let end = unit.movement.path.nodes().last()?;
        let ground = PathfindLayerEnum::Ground as u8;
        let cell = self.pathfinding_system.grid.grid_size();
        // A walker within one cell may already settle at an adjusted
        // endpoint. A more distant destination needs a full search.
        if horiz(end.position, post) < cell
            || !(cell..=4. * cell).contains(&horiz(unit.get_position(), post))
            || unit.motion.pathfind_layer != ground
            || end.layer != Some(ground)
            || GroundRole::active(unit) != Some(GroundRole::Walker)
            || !self.is_formation_post(unit.id, post)
        {
            return None;
        }
        if unit.ai_state() != AIState::Moving
            || unit.motion.locomotor.locomotor_goal_type != LocoGoalType::PositionOnPath
            || !unit.motion.navigation.is_final_goal
            || unit.motion.navigation.path_goal_position != Some(post)
            || unit.motion.navigation.waiting_for_path
            || unit.motion.navigation.queue_for_path_frame != 0
            || unit.motion.movement_yield.is_moving_away()
            || unit.has_temporary_ai_move()
            || unit.needs_internal_move_arrival_observation()
            || reserved_leg(unit)
            || unit.motion.blocking.ignored_obstacle_id.is_some()
            || unit.movement_goal_object().is_some()
        {
            return None;
        }
        Some(post)
    }

    // A hull that displaced this walker during the search may have left
    // by the time it arrives. Try the short approach once. The new route
    // ends at the post itself and cannot trigger another extension.
    fn continue_to_open_post(&mut self, id: ObjectId, travel_pass: &TravelPass) -> bool {
        use glam::Vec3Swizzles;

        let Some(unit) = self.objects.get(&id) else {
            return false;
        };
        let Some(post) = self.adjusted_walker_post(unit) else {
            return false;
        };
        let grid = &self.pathfinding_system.grid;
        let at = unit.get_position();
        // A scripted boundary change can retire a post without unloading
        // the terrain under it. Recheck the current playable area.
        if !grid.in_logical_extent(grid.world_to_grid(post))
            || !grid.ground_leg_clear(at, post, unit.ground_surfaces(), unit.motion.collision.crusher_level > 0)
            || grid.segment_risk(at, post, true) > 0
            || !travel_pass.crowd.open_walker_approach(unit, post.xz())
        {
            return false;
        }
        let route = self.route_for_points(vec![at, post]);
        if route
            .nodes()
            .iter()
            .any(|n| n.layer != Some(unit.motion.pathfind_layer))
        {
            return false;
        }
        if !self.apply_computed_unit_path(id, at, post, route, false) {
            return false;
        }
        // The new path reaches the requested destination. Retire the retry
        // attached to the old closest-path prefix.
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.motion.blocking.retry_path = false;
            unit.motion.blocking.try_one_more_repath = false;
        }
        true
    }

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
        if self.rules.motion_rules.enhanced()
            && obj.motion.navigation.waiting_for_path
            && !obj.motion.movement_yield.is_moving_away()
        {
            return true;
        }
        let thrust = arrival == Arrival::Thrust;
        if obj.movement.has_next_path_node() && arrival != Arrival::Coincident {
            if thrust {
                obj.movement.path_cursor.advance(&obj.movement.path);
            } else if goal.advanced_index_this_frame {
                return true;
            } else if self.rules.motion_rules.enhanced()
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
            enhanced: self.rules.motion_rules.enhanced(),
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
        // Classic completes at the searched last node (AIStates.cpp:1885–1915).
        if tick.enhanced && self.continue_to_open_post(id, travel_pass) {
            return true;
        }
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
                obj.motion.locomotor.maintain_pos_valid = false;
                obj.motion.collision.can_path_through_units = false;
                obj.motion.blocking.ignored_obstacle_id = None;
                obj.motion.navigation.queue_for_path_frame = 0;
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
                    obj.motion.locomotor.maintain_pos_valid = false;
                }
                obj.movement.clear_path();
                obj.movement.target_position = None;
                obj.motion.navigation.waiting_for_path = false;
                obj.motion.navigation.pending_quick_path_goal = false;
                obj.motion.navigation.queue_for_path_frame = 0;
                obj.set_status_moving(false);
                obj.motion.collision.can_path_through_units = false;
                obj.motion.blocking.ignored_obstacle_id = None;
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
            obj.motion.blocking.ignored_obstacle_id = None;
            obj.set_locomotor_goal_none();

            return true;
        } else {
            outcome.plant_goal = obj.movement.path.last().copied();
            if matches!(obj.ai_state(), AIState::AttackMoving) {
                obj.movement.clear_path();
                obj.movement.target_position = None;
                let crate_leg = obj
                    .motion.navigation.requested_victim_id
                    .is_some_and(|id| self.economy.income.host_money_crates.get(id).is_some());
                if crate_leg {
                    obj.motion.navigation.requested_victim_id = None;
                }
                let resume = if crate_leg {
                    obj.motion.navigation.requested_destination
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
            } else if !(projected && tick.enhanced && obj.motion.navigation.waiting_for_path) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture_content::{FixtureObject, admit_fixture_objects};
    use generals_sim::world_rules::MotionRules;
    use glam::Vec3Swizzles;

    // The search routed to an alternate cell while the post was occupied.
    // Start on that cell so the first tick takes the projected arrival path.
    fn adjusted_walker() -> (GameLogic, ObjectId, Vec3) {
        let mut world = GameLogic::new();
        world.override_world_size(400., 400.);
        world.rules.motion_rules = MotionRules::Enhanced;
        world.add_player(Player::new(0, Team::USA, "Walkers", true));
        admit_fixture_objects(
            &mut world,
            &[FixtureObject::new("Walker")
                .kind_of("INFANTRY")
                .health(100.)
                .walker()],
        );
        let at = Vec3::new(107., 0., 125.);
        let post = at + 15. * Vec3::X;
        let id = world.create_object_for_player("Walker", 0, at).unwrap();
        let start = at - 24. * Vec3::X;
        let route = world.route_for_points(vec![start, at]);
        let unit = world.objects.get_mut(&id).unwrap();
        unit.motion.navigation.requested_destination = Some(post);
        unit.motion.navigation.is_final_goal = true;
        assert!(world.apply_computed_unit_path(id, start, post, route, true));
        world.share_berths(&[id]);
        (world, id, post)
    }

    #[test]
    fn walker_finishes_the_approach_when_its_assigned_post_has_cleared() {
        let (mut world, id, post) = adjusted_walker();
        let at = world.objects[&id].get_position();
        world.update_movement_for_test(&[id], 1. / 30.);
        let walker = &world.objects[&id];
        assert_eq!(walker.get_position(), at);
        assert_eq!(walker.ai_state(), AIState::Moving);
        assert_eq!(walker.motion.navigation.requested_destination, Some(post));
        assert_eq!(walker.movement.current_path_position(), Some(post));
        for _ in 0..90 {
            world.update_movement_for_test(&[id], 1. / 30.);
        }
        let walker = &world.objects[&id];
        assert!(walker.get_position().xz().distance(post.xz()) < 3.);
        assert_eq!(walker.ai_state(), AIState::Idle);
        assert!(walker.motion.navigation.requested_destination.is_none());
        assert!(walker.movement.path.is_empty());
    }

    #[test]
    fn a_closest_path_can_continue_past_a_friendly_walker_to_a_free_post() {
        let (mut world, id, post) = adjusted_walker();
        let walker = world.objects.get_mut(&id).unwrap();
        walker.motion.blocking.retry_path = true;
        walker.motion.blocking.try_one_more_repath = true;
        world
            .create_object_for_player("Walker", 0, post - Vec3::X * 8.)
            .unwrap();
        world.update_movement_for_test(&[id], 1. / 30.);
        let walker = &world.objects[&id];
        assert_eq!(walker.movement.current_path_position(), Some(post));
        assert!(!walker.motion.blocking.retry_path && !walker.motion.blocking.try_one_more_repath);
        assert_eq!(walker.ai_state(), AIState::Moving);
    }

    #[test]
    fn a_shrinking_map_retires_a_post_even_when_the_ground_remains_clear() {
        let (mut world, id, post) = adjusted_walker();
        let at = world.objects[&id].get_position();
        let grid = &mut world.pathfinding_system.grid;
        let edge = grid.world_to_grid(at);
        grid.set_logical_extent(grid.world_to_grid(Vec3::ZERO), edge);
        assert!(grid.in_logical_extent(edge));
        assert!(grid.is_valid_pos(grid.world_to_grid(post)));
        assert!(!grid.in_logical_extent(grid.world_to_grid(post)));
        world.update_movement_for_test(&[id], 1. / 30.);
        let walker = &world.objects[&id];
        assert!(walker.movement.path.is_empty());
        assert_eq!(walker.ai_state(), AIState::Idle);
    }

    #[test]
    fn adjusted_walker_keeps_the_searched_end_for_other_orders_and_blocked_posts() {
        let keeps_end = |change: fn(&mut GameLogic, ObjectId, Vec3)| {
            let (mut world, id, post) = adjusted_walker();
            change(&mut world, id, post);
            world.update_movement_for_test(&[id], 1. / 30.);
            assert!(world.objects[&id].movement.path.is_empty());
        };
        keeps_end(|world, _, _| world.rules.motion_rules = MotionRules::Classic);
        keeps_end(|world, _, _| world.logistics.field_operations.fieldcraft.room = Default::default());
        keeps_end(|world, id, _| world.objects.get_mut(&id).unwrap().motion.navigation.is_exact_path = true);
        keeps_end(|world, id, _| world.objects.get_mut(&id).unwrap().motion.navigation.is_approach_path = true);
        keeps_end(|world, id, _| world.objects.get_mut(&id).unwrap().motion.navigation.is_safe_path = true);
        keeps_end(|world, id, _| {
            let route = &mut world.objects.get_mut(&id).unwrap().movement.path;
            route.set_node_layer(1, Some(PathfindLayerEnum::Bridge1 as u8));
        });
        keeps_end(|world, _, post| {
            let grid = &mut world.pathfinding_system.grid;
            let wall = grid.world_to_grid(post - 10. * Vec3::X);
            grid.set_cell_obstacle(wall, false, false);
        });
        keeps_end(|world, _, post| {
            let mut ground = generals_sim::environment::landscape::Ground::default();
            ground.burn(post.xz(), 2.);
            world.pathfinding_system.grid.refresh_landscape(&mut ground);
        });
        keeps_end(|world, _, post| {
            world.create_object_for_player("Walker", 0, post).unwrap();
        });
    }
}
