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
        let Some(mut next) = self.objects.get(&unit_id).map(|unit| unit.get_position()) else {
            return;
        };
        next.y = ground_y;
        self.set_registered_object_position_with_effects(
            unit_id,
            next,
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
        let Some(container_id_birth) = self
            .objects
            .get(&container_id)
            .map(|object| std::sync::Arc::downgrade(&object.display.visual_draw_identity_token))
        else {
            return Ok(false);
        };

        let Some(container) = self.objects.get(&container_id) else {
            return Ok(false);
        };
        if !container.is_garrison_contain() {
            return Ok(false);
        }
        let evac = container.garrison_evac_disposition();
        let enclosing = container.is_enclosing_garrison_container();
        let geom = (*container.geometry_info());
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
        let seed = unit_id.0.wrapping_add(self.timing.frame);

        if evac == 1 || evac == 2 {
            let (start, mut end) =
                garrison_evac_side_points(building_pos, yaw, major, minor, evac, seed);
            let Some(p) = self.objects.get_mut(&unit_id) else {
                return Ok(false);
            };
            let containment_actor_id = p.id;
            Self::set_owned_containment_in_parts(
                &mut self.objects,
                &mut self.partition_manager,
                &mut self.roster.ai_groups,
                &mut self.pathfinding_system,
                containment_actor_id,
                None,
                true,
            );
            let mut p = self
                .objects
                .get_mut(&containment_actor_id)
                .expect("containment operation preserves this birth");
            p.targeting.target = None;
            let _ = p;
            if !self.set_owned_object_position_with_effects(
                containment_actor_id,
                start,
                self.timing.frame,
                presentation_effects,
            ) {
                return Ok(false);
            }
            if !self.objects.get(&container_id).is_some_and(|object| {
                container_id_birth.ptr_eq(&std::sync::Arc::downgrade(
                    &object.display.visual_draw_identity_token,
                ))
            }) {
                return Ok(false);
            }
            p = match self.objects.get_mut(&containment_actor_id) {
                Some(object) => object,
                None => return Ok(false),
            };
            p.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
            let _ = p;
            let _ = self.adjust_to_possible_destination(unit_id, &mut end);
            let Some(p) = self.objects.get_mut(&unit_id) else {
                return Ok(false);
            };
            p.movement.path.clear();
            p.movement.path.push(end);
            p.movement.path_cursor = p.movement.path.cursor_start();
            p.motion.navigation.is_attack_path = false;
            p.motion.collision.can_path_through_units = false;
            p.orders.last_command_source = crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
            p.refresh_follow_path_extra_distance();
            p.set_adjust_destinations(!p.motion.locomotor.ultra_accurate);
            p.set_destination_with_operation(
                end,
                &mut self.feedback.movement_events.writer(self.timing.frame),
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            p.set_ai_state(
                AIState::Moving,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            p.status.moving = true;
        } else {
            let mut start =
                garrison_evac_cliff_start(building_pos, yaw, major, &self.pathfinding_system.grid);
            if enclosing {
                if let Some(gh) = self.terrain_height_at(start) {
                    start.y = gh;
                }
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
            let Some(p) = self.objects.get_mut(&unit_id) else {
                return Ok(false);
            };
            let containment_actor_id = p.id;
            Self::set_owned_containment_in_parts(
                &mut self.objects,
                &mut self.partition_manager,
                &mut self.roster.ai_groups,
                &mut self.pathfinding_system,
                containment_actor_id,
                None,
                true,
            );
            let mut p = self
                .objects
                .get_mut(&containment_actor_id)
                .expect("containment operation preserves this birth");
            p.targeting.target = None;
            if enclosing {
                let _ = p;
                if !self.set_owned_object_position_with_effects(
                    containment_actor_id,
                    start,
                    self.timing.frame,
                    presentation_effects,
                ) {
                    return Ok(false);
                }
                if !self.objects.get(&container_id).is_some_and(|object| {
                    container_id_birth.ptr_eq(&std::sync::Arc::downgrade(
                        &object.display.visual_draw_identity_token,
                    ))
                }) {
                    return Ok(false);
                }
                p = match self.objects.get_mut(&containment_actor_id) {
                    Some(object) => object,
                    None => return Ok(false),
                };
            }
            p.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
            p.movement.path.clear();
            p.movement.path.push(end);
            p.movement.path_cursor = p.movement.path.cursor_start();
            p.motion.navigation.is_attack_path = false;
            p.motion.collision.can_path_through_units = false;
            p.orders.last_command_source = crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
            p.refresh_follow_path_extra_distance();
            p.set_adjust_destinations(!p.motion.locomotor.ultra_accurate);
            p.set_destination_with_operation(
                end,
                &mut self.feedback.movement_events.writer(self.timing.frame),
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            p.set_ai_state(
                AIState::Moving,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            p.status.moving = true;
        }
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
