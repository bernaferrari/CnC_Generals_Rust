use super::*;

impl GameLogic {
    /// C++ GarrisonContain::onRemoving Patch 1.01 — Fire Base (non-enclosing)
    /// occupants snap host Y (C++ Z) to ground so they do not leave at STATION
    /// bone altitude. Terrain sample wins; else the container's ground Y.
    pub(in crate::game_logic) fn snap_garrison_exit_occupant_to_ground(
        &mut self,
        unit_id: ObjectId,
        container_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(pos) = self.objects.get(&unit_id).map(|p| p.get_position()) else {
            return;
        };
        let Some(ground_y) = self
            .terrain_height_at(pos)
            .or_else(|| self.objects.get(&container_id).map(|c| c.get_position().y))
        else {
            return;
        };
        self.set_registered_object_position_with_effects(
            unit_id,
            pos.with_y(ground_y),
            self.timing.frame,
            presentation_effects,
        );
    }

    /// C++ GarrisonContain::exitObjectViaDoor — EVAC_TO_LEFT / RIGHT / BURST.
    /// Occupant should already be removed from the container roster.
    pub fn garrison_exit_occupant_via_door(
        &mut self,
        unit_id: ObjectId,
        container_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.garrison_exit_occupant_via_door_with_effects(
            unit_id,
            container_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn garrison_exit_occupant_via_door_with_effects(
        &mut self,
        unit_id: ObjectId,
        container_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(container) = self.objects.get(&container_id) else {
            return Ok(false);
        };
        if !container.is_garrison_contain() {
            return Ok(false);
        }
        let birth = std::sync::Arc::downgrade(&container.display.visual_draw_identity_token);
        let evac = container.garrison_evac_disposition();
        let enclosing = container.is_enclosing_garrison_container();
        let geom = container.geometry_info();
        let major = if geom.authored {
            geom.major_radius.max(1.0)
        } else {
            20.0
        };
        let minor = if geom.authored {
            geom.minor_radius.max(1.0)
        } else {
            20.0
        };
        let yaw = container.get_orientation();
        let building_pos = container.get_position();
        let side_door = matches!(evac, 1 | 2);
        let (start, mut end) = if side_door {
            let seed = unit_id.0.wrapping_add(self.timing.frame);
            garrison_evac_side_points(building_pos, yaw, major, minor, evac, seed)
        } else {
            let mut start =
                garrison_evac_cliff_start(building_pos, yaw, major, &self.pathfinding_system.grid);
            if enclosing && let Some(height) = self.terrain_height_at(start) {
                start.y = height;
            }
            let end = {
                let owner = self.services.world_services.terrain();
                let loan = crate::read_or_recover(owner);
                let ground = PathfindingGround::for_terrain(
                    loan.geometry(),
                    self.scenario.map_load.map_loaded,
                    self.battle.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                garrison_evac_burst_end(start, major, &self.pathfinding_system.grid, &ground)
            };
            (start, end)
        };

        if self.objects.get(&unit_id).is_none() {
            return Ok(false);
        }
        self.release_enclosed_object(unit_id);
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return Ok(false);
        };
        unit.targeting.target = None;
        // Non-enclosing burst exits keep the occupant's station position.
        if (side_door || enclosing)
            && (!self.set_owned_object_position_with_effects(
                unit_id,
                start,
                self.timing.frame,
                presentation_effects,
            ) || !self.object_birth_matches(container_id, &birth))
        {
            return Ok(false);
        }
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return Ok(false);
        };
        unit.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
        if side_door {
            let _ = self.adjust_to_possible_destination(unit_id, &mut end);
        }
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return Ok(false);
        };
        unit.movement.path.clear();
        unit.movement.path.push(end);
        unit.movement.path_cursor = unit.movement.path.cursor_start();
        unit.motion.navigation.is_attack_path = false;
        unit.motion.collision.can_path_through_units = false;
        unit.orders.last_command_source =
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
        unit.refresh_follow_path_extra_distance();
        unit.set_adjust_destinations(!unit.motion.locomotor.ultra_accurate);
        unit.set_destination_with_operation(
            end,
            &mut self.feedback.movement_events.writer(self.timing.frame),
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            self.timing.frame,
            &mut presentation_effects.reborrow_for_world(
                &mut self.partition_manager,
                &self.host_trigger_world,
                &self.team_factory,
            ),
        );
        unit.set_ai_state(
            AIState::Moving,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        unit.status.moving = true;
        self.resolve_installed_path_layers(unit_id);
        if let Some(goal) = self
            .objects
            .get(&unit_id)
            .and_then(|p| p.movement.target_position)
        {
            self.register_path_goal(unit_id, goal);
        }
        // C++ GarrisonContain::onRemoving setSafeOcclusionFrame(frame + OcclusionDelay).
        if let Some(p) = self.objects.get_mut(&unit_id) {
            p.stamp_safe_occlusion_frame(self.timing.frame);
        }

        // set_destination → move_to already records the goal.
        // C++ GarrisonContain::exitObjectViaDoor ends in recalcApparentControllingPlayer.
        self.recalc_garrison_apparent_controller_with_effects(container_id, presentation_effects)?;
        Ok(true)
    }
}
