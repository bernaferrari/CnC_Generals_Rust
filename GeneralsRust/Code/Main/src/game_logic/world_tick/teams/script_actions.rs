//! Script team actions (capture unowned, load transports, waypoint weapons) and crate pickup.
use super::*;

impl GameLogic {
    /// C++ `doTeamCaptureNearestUnownedFactionUnit`: resolve the contextual
    /// Team and roster in this receiving factory, then synchronously compute
    /// the AIGroup center, select a target, and issue groupEnter effects.
    pub(crate) fn apply_owned_team_capture_nearest_unowned(
        &mut self,
        team_name: &str,
        calling_team: Option<u32>,
        condition_team: Option<u32>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((team_id, roster)) =
            self.resolve_owned_script_team(team_name, calling_team, condition_team)?
        else {
            return Ok(());
        };
        self.apply_owned_team_capture_nearest_roster(team_id, roster)
    }

    pub(crate) fn apply_owned_team_capture_nearest_roster(
        &mut self,
        team_id: u32,
        roster: Vec<u32>,
    ) -> generals_sim::GameLogicResult<()> {
        let source_owner = self
            .team_factory
            .with_read_without_flushing(|factory| -> generals_sim::GameLogicResult<Option<u32>> {
                let Some(team) = factory.instances().find_by_id(team_id) else {
                    return Ok(None);
                };
                let team = team
                    .read()
                    .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
                Ok(team.get_controlling_player_id())
            })
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))??;
        let Some(source_owner) = source_owner else {
            return Ok(());
        };
        // Use the factory's captured roster order; do not recensus by a
        // process-wide name or retain TeamFactory locks over command effects.
        let members: Vec<ObjectId> = roster
            .into_iter()
            .map(ObjectId)
            .filter(|id| {
                self.host_object(*id).is_some_and(|obj| {
                    obj.is_alive()
                        && !obj.status.destroyed
                        && (obj.has_ai_update_interface()
                            || obj.is_kind_of(KindOf::Structure)
                            || obj.is_kind_of(KindOf::AlwaysSelectable))
                })
            })
            .collect();
        if members.is_empty() {
            return Ok(());
        }
        // AIGroup::add admits AI objects, structures and ALWAYS_SELECTABLE
        // objects. Its center prefers AI objects and excludes DISABLED_HELD.
        let ai_members: Vec<ObjectId> = members
            .iter()
            .copied()
            .filter(|id| {
                self.host_object(*id)
                    .is_some_and(|obj| obj.has_ai_update_interface())
            })
            .collect();
        // AIGroup::groupEnter only invokes aiEnter for members with AIUpdate.
        if ai_members.is_empty() {
            return Ok(());
        }
        let ai_center_members: Vec<ObjectId> = ai_members
            .iter()
            .copied()
            .filter(|id| {
                self.host_object(*id)
                    .is_some_and(|obj| !obj.status.disabled.held)
            })
            .collect();
        let center_members = if ai_center_members.is_empty() {
            // C++ falls back to all non-held group members when no AI members
            // contribute to the centroid.
            members
                .iter()
                .copied()
                .filter(|id| {
                    self.host_object(*id)
                        .is_some_and(|obj| !obj.status.disabled.held)
                })
                .collect::<Vec<_>>()
        } else {
            ai_center_members
        };
        if center_members.is_empty() {
            return Ok(());
        }
        let mut sum = glam::Vec3::ZERO;
        let mut n = 0u32;
        for id in &center_members {
            let Some(obj) = self.host_object(*id) else {
                continue;
            };
            sum += obj.get_position();
            n += 1;
        }
        if n == 0 {
            return Ok(());
        }
        let center = sum / n as f32;
        let Some(target_id) = self.host_script_closest_unowned_faction_unit(center, source_owner)
        else {
            return Ok(());
        };
        let Some(target_pos) = self.host_object(target_id).map(|obj| obj.get_position()) else {
            return Ok(());
        };
        for id in ai_members {
            self.unit_command_stop_moving_order_target(id, Some(target_id))?;
            if !self.unit_command_path_with_state_ignoring(
                id,
                target_pos,
                AIState::Entering,
                Some(target_id),
            )? {
                let frame = self.timing.frame;
                if let Some((obj, audio_events)) = self.host_object_and_audio_events_mut(id) {
                    obj.motion.blocking.ignored_obstacle_id = Some(target_id);
                    obj.set_ai_state(
                        AIState::Entering,
                        frame,
                        &mut crate::game_logic::ObjectAudio::queue(audio_events),
                    );
                }
            }
        }
        Ok(())
    }
    /// C++ ScriptActions::doLoadAllTransports resolves the Team in the active
    /// script context, then walks that Team's roster before solving the loads.
    pub(crate) fn apply_owned_team_load_transports(
        &mut self,
        raw_team: &str,
        calling_team: Option<u32>,
        condition_team: Option<u32>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((_, members)) =
            self.resolve_owned_script_team(raw_team, calling_team, condition_team)?
        else {
            return Ok(());
        };
        self.host_script_team_load_transport_roster(members)
    }

    pub(super) fn host_script_team_load_transport_roster(
        &mut self,
        members: Vec<u32>,
    ) -> generals_sim::GameLogicResult<()> {
        use game_engine::common::partition_solver::{
            BinPartitionSolver, EntriesVec, SolutionType, SpacesVec,
        };

        let mut units = EntriesVec::new();
        let mut transports = SpacesVec::new();
        let mut births = std::collections::HashMap::new();
        for id in members {
            let Some(obj) = self.host_object(ObjectId(id)) else {
                continue;
            };
            births.insert(
                id,
                std::sync::Arc::downgrade(&obj.display.visual_draw_identity_token),
            );
            if obj.is_kind_of(KindOf::Transport) {
                transports.push((id, obj.transit.passengers.max_transport as u32));
            } else {
                let Some(slots) = self.effective_transport_slot_count(ObjectId(id)) else {
                    continue;
                };
                units.push((id, slots as u32));
            }
        }
        let mut solver =
            BinPartitionSolver::new(units, transports, SolutionType::PreferFastSolution);
        solver.solve();
        for (unit_id, transport_id) in solver.get_solution() {
            let unit = ObjectId(*unit_id);
            let trans = ObjectId(*transport_id);
            let Some(unit_birth) = births.get(unit_id) else {
                continue;
            };
            let Some(transport_birth) = births.get(transport_id) else {
                continue;
            };
            if !self.object_birth_matches(unit, unit_birth)
                || !self.object_birth_matches(trans, transport_birth)
                || !self
                    .host_object(unit)
                    .is_some_and(|obj| obj.has_ai_update_interface())
            {
                continue;
            }
            let _ = self.apply_unit_locomotor_set(unit, "normal");
            if !self.object_birth_matches(unit, unit_birth)
                || !self.object_birth_matches(trans, transport_birth)
            {
                continue;
            }
            self.unit_command_stop_moving_order_target(unit, Some(trans))?;
            if !self.object_birth_matches(unit, unit_birth)
                || !self.object_birth_matches(trans, transport_birth)
            {
                continue;
            }
            let Some(pos) = self.host_object(trans).map(|obj| obj.get_position()) else {
                continue;
            };
            let path_requested = self.unit_command_path_with_state_ignoring(
                unit,
                pos,
                AIState::Entering,
                Some(trans),
            )?;
            if !path_requested
                && self.object_birth_matches(unit, unit_birth)
                && self.object_birth_matches(trans, transport_birth)
            {
                let frame = self.timing.frame;
                if let Some((obj, audio_events)) = self.host_object_and_audio_events_mut(unit) {
                    obj.motion.blocking.ignored_obstacle_id = Some(trans);
                    obj.set_ai_state(
                        AIState::Entering,
                        frame,
                        &mut crate::game_logic::ObjectAudio::queue(audio_events),
                    );
                }
            }
        }
        Ok(())
    }
    /// C++ `findWaypointFollowingCapableWeapon` + `forceFireWeapon` at unit pos,
    /// then projectile `leaveGroup` + `chooseLocomotorSet(NORMAL)` +
    /// `aiFollowWaypointPath(..., CMD_FROM_SCRIPT)`.
    pub(crate) fn host_script_named_fire_weapon_following_path_with_effects(
        &mut self,
        unit: &str,
        waypoint: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(id) = self.host_object_id_by_script_name(unit) {
            self.host_script_fire_weapon_following_path_for(id, waypoint, effects)?;
        }
        Ok(())
    }

    pub(crate) fn host_script_fire_weapon_following_path_for(
        &mut self,
        id: ObjectId,
        waypoint: &str,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((pos, owner, proj_name)) = self.host_object(id).and_then(|obj| {
            if !obj.is_alive() || obj.status.destroyed {
                return None;
            }
            let projectile_name = self.host_script_waypoint_following_weapon(obj)?;
            let owner = self.player_owner_for_host_object(obj)?;
            Some((obj.get_position(), owner, projectile_name))
        }) else {
            return Ok(());
        };
        let Some(path) = self.host_script_waypoint_route_from(waypoint, pos) else {
            return Ok(());
        };
        if proj_name.is_empty() {
            return Ok(());
        }
        let Some(proj_id) =
            self.create_projectile_for_controller_with_effects(&proj_name, owner, pos, effects)?
        else {
            return Ok(());
        };
        if let Some(obj) = self.host_object_mut(proj_id) {
            obj.note_producer(id);
            // ScriptActions.cpp checks getAIUpdateInterface before leaveGroup,
            // choosing a locomotor, or issuing the waypoint command. An
            // authored projectile without AI is still created, but none of
            // those operations belong to it.
            if !obj.has_ai_update_interface() {
                return Ok(());
            }
            obj.set_formation(0, glam::Vec2::ZERO);
        }
        let _ = self.apply_unit_locomotor_set(proj_id, "normal");
        let Some(&goal) = path.points.last() else {
            return Ok(());
        };
        let via = &path.points[..path.points.len().saturating_sub(1)];
        let _ = self.unit_command_waypoint_path_prep(proj_id, false);
        if self.assign_unit_path(proj_id, goal, via) {
            if let Some(obj) = self.host_object_mut(proj_id) {
                if let Some(completion) = path.completion(false) {
                    obj.stamp_pending_waypoint(completion.id, completion.labels.clone());
                }
            }
        }
        Ok(())
    }

    /// C++ `WeaponSet::findWaypointFollowingCapableWeapon` (TERTIARY..PRIMARY)
    /// against the selected native row or this receiving session's admitted row.
    fn host_script_waypoint_following_weapon(
        &self,
        obj: &crate::game_logic::object::Object,
    ) -> Option<String> {
        let definitions = self
            .rules.combat_rules.weapon_definitions
            .as_ref()
            .or(self.rules.combat_rules.weapon_definition_base.as_ref());

        let (_, weapon, rule) = obj.waypoint_following_weapon(|name| {
            definitions?.get(&name.to_ascii_lowercase()).map(std::sync::Arc::as_ref)
        })?;

        // An empty finite clip with no automatic refill cannot fire.
        // C++ handles DISARM and DEPLOY before testing weapon status.
        if !rule.get_auto_reloads_clip()
            && !rule.leech_range_weapon
            && !matches!(
                rule.damage_type,
                generals_sim::damage::DamageType::Disarm | generals_sim::damage::DamageType::Deploy
            )
            && weapon.clip_size > 0
            && weapon.ammo == Some(0)
        {
            return None;
        }

        // The first capable slot wins even when it has no projectile.
        let projectile = rule.projectile_name.trim();
        (!projectile.is_empty() && !projectile.eq_ignore_ascii_case("NONE"))
            .then(|| projectile.to_owned())
    }

    /// C++ `PartitionFilterUnmannedObject` + `ALLOW_ENEMIES|ALLOW_NEUTRAL` +
    /// `PartitionFilterOnMap`, `FROM_CENTER_2D`.
    fn host_script_closest_unowned_faction_unit(
        &self,
        center: glam::Vec3,
        source_owner: u32,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_deliver_payload::is_off_map_residual;
        use game_engine::common::game_common::Relationship;

        // ScriptActions.cpp:29 REALLY_FAR = 100000 * MAP_XY_FACTOR.
        let max_distance = 100_000.0 * generals_sim::terrain::MAP_XY_FACTOR;
        let max_distance_squared = max_distance * max_distance;
        let mut best: Option<(ObjectId, f32)> = None;
        for (id, obj) in self.host_objects().registered() {
            if !obj.is_alive() || obj.status.destroyed || !obj.is_unmanned() {
                continue;
            }
            if is_off_map_residual(
                obj.get_position(),
                self.battle.bounds.world_min.x,
                self.battle.bounds.world_min.z,
                self.battle.bounds.world_max.x,
                self.battle.bounds.world_max.z,
            ) {
                continue;
            }
            // C++ PartitionFilterPlayerAffiliation accepts ALLOW_ENEMIES |
            // ALLOW_NEUTRAL, then separately accepts the exact controlling
            // Player's own Objects. DisabledUnmanned does not itself change
            // affiliation; an allied player's evacuated unit remains allied.
            let rel = Self::object_relationship_from_owner_to_team_identity(
                &self.team_factory,
                &self.roster.players,
                Some(source_owner),
                obj.owner_player_id,
                obj.identity.team_instance_id,
                &obj.identity.team_instance_name,
            );
            let same_controller = obj.owner_player_id == Some(source_owner);
            if !matches!(rel, Relationship::Enemies | Relationship::Neutral) && !same_controller {
                continue;
            }
            let pos = obj.get_position();
            let dx = pos.x - center.x;
            let dz = pos.z - center.z;
            let dist2 = dx * dx + dz * dz;
            // `distCalcProc_CenterAndCenter_2D` accepts only `< maxDistSqr`;
            // an object exactly at REALLY_FAR is outside the search.
            if dist2 >= max_distance_squared {
                continue;
            }
            if best.is_none_or(|(_, best_d)| dist2 < best_d) {
                best = Some((*id, dist2));
            }
        }
        best.map(|(id, _)| id)
    }

    /// C++ AIIdleState repulsor branch + AIMoveAwayFromRepulsors.
    ///
    /// For KINDOF_CAN_BE_REPULSED idle units: flee closest repulsor via
    /// ai_move_away_from_unit / request_safe_path residual.

    /// C++ AIUpdateInterface::notifyCrate host bridge.
    pub fn notify_unit_crate(&mut self, unit_id: ObjectId, crate_id: ObjectId) -> bool {
        let Some(u) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        u.notify_crate(crate_id);
        true
    }

    /// C++ crate pickup is wired into Idle, Hunt, Guard, Attack-Move, and
    /// GuardRetaliate — not Idle alone.
    pub fn try_idle_crate_pickup(&mut self, unit_id: ObjectId) -> bool {
        let (crate_id, keep_parent_state, parent_state) = {
            let Some(u) = self.objects.get_mut(&unit_id) else {
                return false;
            };
            if !u.is_alive() || u.status.destroyed {
                return false;
            }
            let parent_ok = matches!(
                u.ai_state(),
                AIState::Idle
                    | AIState::Patrolling
                    | AIState::GuardingArea
                    | AIState::GuardingObject
                    | AIState::AttackMoving
                    | AIState::GuardRetaliating
            );
            if !parent_ok || u.targeting.target.is_some() {
                return false;
            }
            if u.get_template().draw.receiving_client_template.is_some() {
                // AIUpdate.cpp:876–897 clears the pending ID before its
                // lookup. GameLogic::findObjectByID(INVALID_ID) returns null.
                u.orders.crate_created = None;
                return false;
            }
            let parent_state = u.ai_state().clone();
            let keep = !matches!(u.ai_state(), AIState::Idle);
            let Some(id) = u.orders.crate_created else {
                return false;
            };
            (id, keep, parent_state)
        };
        let crate_alive = self
            .objects
            .get(&crate_id)
            .map(|c| c.is_alive() && !c.status.destroyed)
            .unwrap_or(false);
        if !crate_alive {
            if let Some(u) = self.objects.get_mut(&unit_id) {
                u.orders.crate_created = None;
            }
            return false;
        }
        let is_money = self.economy.income.host_money_crates.get(crate_id).is_some();
        if !is_money {
            return false;
        }
        let crate_pos = self.objects.get(&crate_id).map(|c| c.get_position());
        let Some(pos) = crate_pos else {
            return false;
        };
        if self.objects.get(&unit_id).is_none_or(|u| !u.can_move()) {
            return false;
        }
        let (
            saved_dest,
            saved_goal,
            saved_final,
            saved_adjust,
            saved_moving,
            saved_victim,
            saved_attack_path,
            saved_approach_path,
            saved_safe_path,
        ) = self
            .objects
            .get(&unit_id)
            .map(|u| {
                (
                    u.motion.navigation.requested_destination,
                    u.motion.navigation.path_goal_position,
                    u.motion.navigation.is_final_goal,
                    u.adjust_destinations(),
                    u.status.moving,
                    u.motion.navigation.requested_victim_id,
                    u.motion.navigation.is_attack_path,
                    u.motion.navigation.is_approach_path,
                    u.motion.navigation.is_safe_path,
                )
            })
            .unwrap_or((None, None, false, true, false, None, false, false, false));
        // computePath is requestPath(&goal, getAdjustsDestination()), which
        // sets m_isFinalGoal before doPathfind stamps the last node.
        // Hunt stays on the parent machine and does not take that request.
        if !keep_parent_state {
            let _ = self.note_move_to_request_path(unit_id);
        }
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.set_adjust_destinations(true);
        }
        let installed = self.assign_unit_path(unit_id, pos, &[]);
        if let Some(u) = self.objects.get_mut(&unit_id) {
            if keep_parent_state {
                u.motion.navigation.requested_destination = saved_dest;
                u.motion.navigation.path_goal_position = saved_goal;
                u.motion.navigation.is_final_goal = saved_final;
                u.set_adjust_destinations(saved_adjust);
            }
        }
        if installed {
            if let Some(u) = self.objects.get_mut(&unit_id) {
                u.orders.crate_created = None;
                u.movement.target_position = Some(pos);
                u.motion.navigation.requested_victim_id = Some(crate_id);
                u.set_status_moving(true);
                if keep_parent_state && u.ai_state() != parent_state {
                    u.set_ai_state(
                        parent_state,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                }
            }
        } else if let Some(u) = self.objects.get_mut(&unit_id) {
            u.motion.navigation.requested_destination = saved_dest;
            u.motion.navigation.path_goal_position = saved_goal;
            u.motion.navigation.is_final_goal = saved_final;
            u.set_adjust_destinations(saved_adjust);
            u.motion.navigation.requested_victim_id = saved_victim;
            u.motion.navigation.is_attack_path = saved_attack_path;
            u.motion.navigation.is_approach_path = saved_approach_path;
            u.motion.navigation.is_safe_path = saved_safe_path;
            u.set_status_moving(saved_moving);
        }
        installed
    }
}
