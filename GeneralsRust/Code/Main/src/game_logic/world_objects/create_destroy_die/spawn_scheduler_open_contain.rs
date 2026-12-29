use super::*;
use generals_sim::containment_exit::ExitPathCursor;

#[cfg(test)]
#[path = "spawn_scheduler_open_contain_tests.rs"]
mod tests;

struct SpawnContainExit {
    path: Option<(Vec3, Vec3)>,
    next: ExitPathCursor,
    door_open_time: u32,
}

impl GameLogic {
    // Resolve against the model condition that exists after the door pulse.
    // A genuine name miss has Object::getSingleLogicalBonePosition's parent-position fallback.
    fn canonical_open_contain_path(
        &self,
        parent: &Object,
        effects: &ScriptPresentationEffects<'_>,
    ) -> Option<SpawnContainExit> {
        let authored = parent
            .get_template()
            .draw.receiving_client_template
            .as_ref()?
            .open_contain_exit?;
        let cursor = parent.transit.passengers.exit_path_cursor;
        let Some(path) = cursor.select(authored.path_count) else {
            return Some(SpawnContainExit {
                path: None,
                next: cursor,
                door_open_time: authored.door_open_time,
            });
        };
        let (clear, set) = if authored.door_open_time != 0 {
            (
                1u128 << crate::game_logic::host_enum_table_residual::door_1_closing_model_bit(),
                1u128 << crate::game_logic::host_enum_table_residual::door_1_opening_model_bit(),
            )
        } else {
            (0, 0)
        };
        let query = |name: &str| {
            let poses = self
                .query_pristine_world_bone_poses(
                    parent,
                    effects.pristine_bones,
                    name,
                    0,
                    1,
                    clear,
                    set,
                )
                .ok()?;
            Some(
                poses
                    .into_iter()
                    .next()
                    .map_or(parent.get_position(), |pose| pose.0),
            )
        };
        let (start, end) = path.bone_names();
        Some(SpawnContainExit {
            path: Some((query(&start)?, query(&end)?)),
            next: path.next,
            door_open_time: authored.door_open_time,
        })
    }

    pub(in crate::game_logic) fn canonical_open_contain_exit_available(
        &self,
        parent_id: ObjectId,
        effects: &ScriptPresentationEffects<'_>,
    ) -> bool {
        self.objects
            .get(&parent_id)
            .is_some_and(|parent| self.canonical_open_contain_path(parent, effects).is_some())
    }

    pub(in crate::game_logic) fn canonical_open_contain_spawn_exit(
        &mut self,
        parent_id: ObjectId,
        child_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        if parent_id == child_id {
            return Ok(false);
        }
        let Some(parent) = self.objects.get(&parent_id) else {
            return Ok(false);
        };
        let Some(exit) = self.canonical_open_contain_path(parent, effects) else {
            return Ok(false);
        };
        let yaw = parent.get_orientation();
        let layer = parent.motion.pathfind_layer;
        let rally = parent.transit.passengers.open_contain_rally_point;
        let parent_birth = parent.display.visual_object_generation;
        let epoch = self.view.visual_world_epoch;
        let Some(child) = self.objects.get(&child_id) else {
            return Ok(false);
        };
        let child_birth = child.display.visual_object_generation;
        // SpawnBehavior's freshly-created child is not in the contain list, so
        // OpenContain::removeFromContain returns without containment callbacks.
        if child.transit.contained_by == Some(parent_id) {
            return Ok(false);
        }
        let Some(parent) = self.objects.get_mut(&parent_id) else {
            return Ok(false);
        };
        parent.arm_containment_door(exit.door_open_time);
        parent.transit.passengers.exit_path_cursor = exit.next;
        let Some((start, mut end)) = exit.path else {
            self.update_owned_pathfinder_position(child_id);
            return Ok(true);
        };
        if !self.set_owned_object_position_with_effects(child_id, start, self.timing.frame, effects) {
            return Ok(true);
        }
        if !self.spawn_identity_matches(parent_id, parent_birth, epoch)
            || !self.spawn_identity_matches(child_id, child_birth, epoch)
        {
            return Ok(true);
        }
        let Some(child) = self.objects.get_mut(&child_id) else {
            return Ok(true);
        };
        child.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
        self.set_owned_pathfinder_layer(child_id, layer);
        self.update_owned_pathfinder_position(child_id);
        let has_ai = self
            .objects
            .get(&child_id)
            .is_some_and(|o| o.has_ai_update_interface());
        if !has_ai {
            return Ok(true);
        }
        let refresh_parent = self.objects.get(&parent_id).is_some_and(|parent| {
            parent.is_kind_of(KindOf::Vehicle)
                && parent.has_ai_update_interface()
                && parent.ai_state() == AIState::Idle
        });
        if refresh_parent
            && let Some(parent) = self.objects.get_mut(&parent_id)
        {
            let radius = parent.geometry_info().bounding_circle_radius();
            if self.pathfinding_system.map_ready {
                self.pathfinding_system.grid.clear_path_position_square(
                    parent_id.0,
                    radius,
                    parent.motion.navigation.pathfind_cur_cell,
                    parent.motion.pathfind_layer,
                );
                parent.motion.navigation.pathfind_cur_cell = (-1, -1);
            }
            self.pathfinding_system.grid.clear_path_goal_square(
                parent_id.0,
                radius,
                parent.motion.navigation.pathfind_goal_cell,
                parent.motion.navigation.pathfind_goal_layer,
            );
            parent.motion.navigation.pathfind_goal_cell = (-1, -1);
            let position = parent.get_position();
            self.update_owned_pathfinder_position(parent_id);
            self.register_path_goal(parent_id, position);
        }
        if let Some(child) = self.objects.get_mut(&child_id) {
            child.motion.blocking.ignored_obstacle_id = None;
            child.motion.collision.collision_interaction.ignore_collisions_with = None;
            child.motion.collision.ignore_collisions_until_frame = self.timing.frame.saturating_add(30);
        }
        let _ = self.adjust_to_possible_destination(child_id, &mut end);
        if let Some(child) = self.objects.get_mut(&child_id) {
            let allow_fall = child.motion.physics_motion.allow_to_fall;
            child.motion.physics_motion.allow_to_fall = false;
            child.set_destination_with_operation(
                end,
                &mut self.feedback.movement_events.writer(self.timing.frame),
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut effects
                    .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            child.motion.physics_motion.allow_to_fall = allow_fall;
            let mut path = vec![start, end, end];
            if let Some(rally) = rally {
                path.push(rally);
            }
            child.movement.set_path_coords(path);
            child.movement.path_cursor = child.movement.path.cursor_at_ordinal(1);
            child.movement.target_position = Some(end);
            child.set_ai_state(
                AIState::Moving,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            child.orders.last_command_source =
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
            child.status.moving = true;
        }
        self.resolve_installed_path_layers(child_id);
        self.register_path_goal(child_id, end);
        Ok(true)
    }
}
