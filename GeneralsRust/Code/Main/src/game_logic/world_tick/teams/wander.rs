//! Locomotor set selection, wander path/in-place ticks, and repulsor queries.
use super::*;

impl GameLogic {
    /// C++ `chooseLocomotorSet(PANIC/WANDER)` on one host unit.
    pub fn apply_unit_locomotor_set(&mut self, unit_id: ObjectId, set: &str) -> bool {
        self.with_own_services_mut(|this| {
            use crate::game_logic::host_upgrade_module::HostLocomotorSetKind;
            let trimmed = set.trim();
            let (kind, panicking) = if trimmed.eq_ignore_ascii_case("panic") {
                (HostLocomotorSetKind::Panic, true)
            } else if trimmed.eq_ignore_ascii_case("wander") {
                (HostLocomotorSetKind::Wander, false)
            } else if trimmed.eq_ignore_ascii_case("normal") {
                (HostLocomotorSetKind::Normal, false)
            } else if trimmed.eq_ignore_ascii_case("taxiing")
                || trimmed.eq_ignore_ascii_case("set_taxiing")
            {
                (HostLocomotorSetKind::Taxiing, false)
            } else {
                return false;
            };
            this.apply_host_locomotor_set_at_cell(unit_id, kind, panicking)
        })
    }

    /// C++ `chooseLocomotorSet` then `chooseGoodLocomotorFromCurrentSet` on this
    /// frame. The cell is `getCell(object.layer, x, y)`; a missing cell is Clear,
    /// not the ground cell under a bridge and not surface mask 0.
    pub(crate) fn apply_host_locomotor_set_at_cell(
        &mut self,
        unit_id: ObjectId,
        kind: crate::game_logic::host_upgrade_module::HostLocomotorSetKind,
        panicking: bool,
    ) -> bool {
        use crate::game_logic::host_upgrade_module::apply_choose_locomotor_set_for_cell;
        let Some((pos, layer)) = self
            .objects
            .get(&unit_id)
            .map(|o| (o.get_position(), o.motion.pathfind_layer))
        else {
            return false;
        };
        let cell_type = self.pathfinding_system.grid.locomotor_cell_type(pos, layer);
        let surfaces =
            crate::game_logic::locomotor_bootstrap::valid_locomotor_surfaces_for_cell_type(
                cell_type,
            );
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        apply_choose_locomotor_set_for_cell(
            unit,
            kind,
            panicking,
            surfaces,
            self.rules.combat_rules.locomotor_definitions.receiving(),
        )
    }

    #[cfg(test)]
    /// C++ TEAM_PANIC / TEAM_WANDER member loop.
    pub fn apply_team_locomotor_set(&mut self, team_name: &str, set: &str) -> usize {
        let needle = team_name.trim();
        let faction = Self::resolve_host_team_name(team_name);
        let ids: Vec<ObjectId> = self
            .objects
            .registered_values()
            .filter(|obj| {
                obj.is_alive()
                    && (faction.map(|t| obj.team == t).unwrap_or(false)
                        || (!obj.identity.team_instance_name.is_empty()
                            && obj.identity.team_instance_name.eq_ignore_ascii_case(needle))
                        || obj.team.get_name().eq_ignore_ascii_case(needle))
            })
            .map(|obj| obj.id)
            .collect();
        let mut n = 0usize;
        for id in ids {
            if self.apply_unit_locomotor_set(id, set) {
                n += 1;
            }
        }
        n
    }

    #[cfg(test)]
    /// C++ ScriptActions::doTeamPanic.
    pub fn set_team_panic_by_name(&mut self, team_name: &str) -> usize {
        self.apply_team_locomotor_set(team_name, "panic")
    }

    #[cfg(test)]
    /// Named-unit panic (TEAM_PANIC member / UNIT_PANIC).
    pub fn set_named_unit_panic(&mut self, unit_name: &str) -> bool {
        let Some(id) = self.find_object_id_by_name(unit_name) else {
            return false;
        };
        self.apply_unit_locomotor_set(id, "panic")
    }

    #[cfg(test)]
    /// Apply the remaining script-side team operations.
    /// TEAM_PANIC and TEAM_WANDER execute synchronously on the borrowed driver.
    pub fn apply_host_loco_set_script_requests(&mut self) {
        self.with_own_services_mut(|this| {
            this.apply_host_loco_set_script_requests_with_effects(&mut Default::default())
                .expect("locomotor script requests failed");
        })
    }

    pub(crate) fn apply_host_loco_set_script_requests_with_effects(
        &mut self,
        _effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        Ok(())
    }

    /// C++ `doTeamWander` / `doTeamPanic` member loop: closest waypoint on path,
    /// then wander/panic locomotor + follow. Missing path returns like C++.
    #[cfg(test)]
    pub(in crate::game_logic) fn host_script_apply_team_wander_panic(
        &mut self,
        team_name: &str,
        set: &str,
        waypoint: Option<&str>,
    ) {
        let needle = team_name.trim();
        let faction = Self::resolve_host_team_name(team_name);
        let members: Vec<ObjectId> = self
            .objects
            .registered_values()
            .filter(|obj| {
                obj.is_alive()
                    && (faction.map(|t| obj.team == t).unwrap_or(false)
                        || (!obj.identity.team_instance_name.is_empty()
                            && obj.identity.team_instance_name.eq_ignore_ascii_case(needle))
                        || obj.team.get_name().eq_ignore_ascii_case(needle))
            })
            .map(|obj| obj.id)
            .collect();
        for id in members {
            let Some(pos) = self
                .host_object(id)
                .filter(|u| u.is_alive() && u.can_move())
                .map(|u| u.get_position())
            else {
                continue;
            };
            if let Some(label) = waypoint {
                if set.eq_ignore_ascii_case("panic") {
                    let Some((waypoint_id, goal, has_links, extra_distance)) =
                        self.host_panic_waypoint_from(label, pos)
                    else {
                        // C++ doTeamPanic returns from the member loop when
                        // the requested waypoint path cannot be resolved.
                        return;
                    };
                    self.host_start_panic(id, waypoint_id, goal, has_links, extra_distance);
                    continue;
                }
                let Some(path) = self.host_wander_waypoint_path_from(label, pos) else {
                    // C++ doTeamWander/doTeamPanic: first missing waypoint returns.
                    return;
                };
                let _ = self.apply_unit_locomotor_set(id, set);
                self.host_wander_issue_path(id, &path);
            } else {
                let _ = self.apply_unit_locomotor_set(id, set);
                self.host_wander_in_place(id, pos);
            }
        }
    }

    /// C++ `TheTerrainLogic->getClosestWaypointOnPath` then `link[0]` chain.
    pub(in crate::game_logic) fn host_wander_waypoint_path_from(
        &self,
        path_label: &str,
        from: glam::Vec3,
    ) -> Option<Vec<glam::Vec3>> {
        let pos = glam::Vec3::new(from.x, from.z, from.y);
        let owner = self.services.world_services.terrain();
        let terrain = crate::read_or_recover(owner);
        let graph = terrain.waypoints();
        let start = graph.closest_on_path(&pos, path_label)?;
        let chain = graph.walk_link0_chain(start, generals_sim::terrain::WAYPOINT_PATH_LIMIT);
        if chain.is_empty() {
            return None;
        }
        Some(
            chain
                .into_iter()
                .map(|node| self.project_waypoint_to_host(*node.get_location(), terrain.geometry()))
                .collect(),
        )
    }

    /// C++ `aiWander` / `aiPanic` follow the waypoint path as individuals.
    /// Leftover `update_group_offset` spreads the issued dest by WanderWidthFactor.
    pub(in crate::game_logic) fn host_wander_issue_path(
        &mut self,
        id: ObjectId,
        waypoints: &[glam::Vec3],
    ) {
        if waypoints.is_empty() {
            return;
        }
        let Some(object) = self.host_object_mut(id) else {
            return;
        };
        // Exit the previous wander before issuing the new path's callbacks.
        object.unit_ai_runtime.set_wander(None);
        let offset = self
            .host_object(id)
            .map(|obj| sample_wander_group_offset(obj.motion.locomotor.wander_width_factor, |lo, hi| self.timing.logic_random.next_int(lo, hi)))
            .unwrap_or(glam::Vec2::ZERO);
        let offset_pts: Vec<glam::Vec3> = waypoints
            .iter()
            .copied()
            .map(|p| apply_wander_group_offset(p, offset))
            .collect();
        let Some(&goal) = offset_pts.last() else {
            return;
        };
        let via = &offset_pts[..offset_pts.len().saturating_sub(1)];
        let _ = self.unit_command_waypoint_path_prep(id, false);
        if self.host_object(id).is_some_and(|unit| {
            !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit)
        }) && let Some(unit) = self.host_object_mut(id)
        {
            unit.set_adjust_destinations(false);
        }
        let _ = self.assign_unit_path(id, goal, via);
        if let Some(object) = self.host_object_mut(id) {
            object
                .unit_ai_runtime
                .set_wander(Some(WanderState::Path(WanderPath {
                    timer: 0,
                    wait_frames: repulsor_scan_interval(id.0),
                })));
        }
    }

    /// C++ wander hops are `AIInternalMoveToState` internal movement
    /// (AIStates.cpp AIWanderState/AIWanderInPlaceState): computePath plus
    /// locomotor movement without any command dispatch — no command-source
    /// stamp, no player clipping, no aiDoCommand interception. Routing the
    /// hop through the player move path stamps CMD_FROM_PLAYER on a unit the
    /// player never ordered (and player-clips the hop goal).
    fn host_wander_internal_move(&mut self, id: ObjectId, dest: glam::Vec3) {
        if self.host_object(id).is_some_and(|unit| {
            !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit)
        }) && let Some(unit) = self.host_object_mut(id)
        {
            unit.set_adjust_destinations(false);
        }
        let _ = self.assign_unit_path(id, dest, &[]);
    }

    /// C++ `AIWanderInPlaceState::chooseNewGoal` — loco radius, re-pick each hop.
    pub(in crate::game_logic) fn host_wander_in_place(&mut self, id: ObjectId, origin: glam::Vec3) {
        let Some(object) = self.host_object(id) else {
            return;
        };
        let dest = host_wander_choose_hop(&self.timing.logic_random, object, origin);
        if let Some(object) = self.host_object_mut(id) {
            object
                .unit_ai_runtime
                .set_wander(Some(WanderState::InPlace(WanderInPlace::new(origin, dest, id.0))));
        }
        if host_wander_horiz_dist_sq(dest, origin) > 0.25 {
            self.host_wander_internal_move(id, dest);
        }
    }

    /// Leftover wander/panic `find_closest_repulsor` → `STATE_FAILURE`
    /// (`AI_MOVE_AWAY_FROM_REPULSORS`). Does not require Idle.
    pub(super) fn host_wander_fail_to_repulse(&mut self, unit_id: ObjectId) -> bool {
        let vision = {
            let Some(u) = self.objects.get(&unit_id) else {
                return false;
            };
            if !u.is_alive() || u.status.destroyed {
                return false;
            }
            if !u.is_kind_of(KindOf::CanBeRepulsed) {
                return false;
            }
            u.sensors.vision.vision_range
        };
        let Some((rep_id, _)) = self.find_closest_repulsor(unit_id, vision) else {
            return false;
        };
        let Some(rep_pos) = self.objects.get(&rep_id).map(|r| r.get_position()) else {
            return false;
        };
        self.apply_host_locomotor_set_at_cell(
            unit_id,
            crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Panic,
            true,
        );
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.ai_move_away_from_unit(rep_id, rep_pos);
            if u.motion.collision.ignore_collisions_until_frame > 0 && u.motion.collision.ignore_collisions_until_frame < 100_000 {
                u.motion.collision.ignore_collisions_until_frame = self.timing.frame.saturating_add(60);
            }
            // C++ AIMoveAwayFromRepulsorsState::onEnter (AIStates.cpp:2265).
            u.set_adjust_destinations(false);
            let dest = u.motion.movement_yield.move_away_destination.unwrap_or(rep_pos);
            let _ = u.begin_request_safe_path(rep_id, dest, self.timing.frame);
            true
        } else {
            false
        }
    }

    /// C++ `AIWanderInPlaceState::update` + wander/panic leftover-bail on repulsors.
    pub(in super::super) fn tick_host_wander_in_place(&mut self) {
        let mut flee = Vec::new();

        let mut path_sessions = Vec::new();
        let mut sessions = Vec::new();
        for (&id, object) in self.objects.registered() {
            match object.unit_ai_runtime.wander() {
                Some(WanderState::Path(state)) => path_sessions.push((id, state)),
                Some(WanderState::InPlace(state)) => sessions.push((id, state)),
                None => {}
            }
        }
        if !path_sessions.is_empty() {
            let mut path_drop = Vec::new();
            let mut path_timers = Vec::new();
            for (id, state) in path_sessions {
                let Some(obj) = self.host_object(id) else {
                    path_drop.push(id);
                    continue;
                };
                if !obj.is_alive() {
                    path_drop.push(id);
                    continue;
                }
                if !matches!(obj.ai_state(), AIState::Idle | AIState::Moving) {
                    path_drop.push(id);
                    continue;
                }
                let can_be = obj.is_kind_of(KindOf::CanBeRepulsed);
                let vision = obj.sensors.vision.vision_range;
                let (new_timer, scan) = step_repulsor_timer(can_be, state.timer, state.wait_frames);
                if scan && wander_has_repulsor(self, id, vision) {
                    path_drop.push(id);
                    flee.push(id);
                    continue;
                }
                let stopped = !obj.status.moving && obj.movement.target_position.is_none();
                if stopped && matches!(obj.ai_state(), AIState::Idle) {
                    path_drop.push(id);
                    continue;
                }
                path_timers.push((id, new_timer));
            }
            for id in path_drop {
                if let Some(object) = self.host_object_mut(id) {
                    object.unit_ai_runtime.set_wander(None);
                }
            }
            for (id, timer) in path_timers {
                if let Some(object) = self.host_object_mut(id) {
                    object.unit_ai_runtime.set_wander_timer(timer);
                }
            }
        }

        if sessions.is_empty() {
            for id in flee {
                let _ = self.host_wander_fail_to_repulse(id);
            }
            return;
        }
        let mut drop = Vec::new();
        let mut reissue = Vec::new();
        let mut keep_timers = Vec::new();
        for (id, mut state) in sessions {
            let Some(obj) = self.host_object(id) else {
                drop.push(id);
                continue;
            };
            if !obj.is_alive() {
                drop.push(id);
                continue;
            }
            if !matches!(obj.ai_state(), AIState::Idle | AIState::Moving) {
                drop.push(id);
                continue;
            }
            let can_be = obj.is_kind_of(KindOf::CanBeRepulsed);
            let vision = obj.sensors.vision.vision_range;
            if state.tick_repulsor_timer(can_be) && wander_has_repulsor(self, id, vision) {
                drop.push(id);
                flee.push(id);
                continue;
            }
            if let Some(dest) = obj
                .motion
                .navigation
                .requested_destination
                .or(obj.movement.target_position)
                && host_wander_horiz_dist_sq(dest, state.hop) > (3.0 * HOST_WANDER_CELL).powi(2)
            {
                drop.push(id);
                continue;
            }
            let pos = obj.get_position();
            let near = host_wander_horiz_dist_sq(pos, state.hop) <= HOST_WANDER_CELL * HOST_WANDER_CELL;
            let stopped = !obj.status.moving && obj.movement.target_position.is_none();
            if near || (stopped && matches!(obj.ai_state(), AIState::Idle)) {
                state.hop = host_wander_choose_hop(&self.timing.logic_random, obj, state.origin);
                reissue.push((id, state));
            } else {
                keep_timers.push((id, state.timer));
            }
        }
        {
            for id in drop {
                if let Some(object) = self.host_object_mut(id) {
                    object.unit_ai_runtime.set_wander(None);
                }
            }
            for &(id, state) in &reissue {
                if let Some(object) = self.host_object_mut(id) {
                    object.unit_ai_runtime.set_wander(Some(WanderState::InPlace(state)));
                }
            }
            for (id, timer) in keep_timers {
                if let Some(object) = self.host_object_mut(id) {
                    object.unit_ai_runtime.set_wander_timer(timer);
                }
            }
        }
        for (id, state) in reissue {
            if host_wander_horiz_dist_sq(state.hop, state.origin) > 0.25 {
                self.host_wander_internal_move(id, state.hop);
            }
        }
        for id in flee {
            let _ = self.host_wander_fail_to_repulse(id);
        }
    }

    /// C++ PartitionFilterRepulsor + AI::findClosestRepulsor.
    ///
    /// Returns closest living repulsor in range:
    /// - OBJECT_STATUS_REPULSOR flag, OR
    /// - Relationship ENEMIES (not team label) and: structure only if
    ///   able-to-attack; KINDOF_INERT rejects; otherwise able-to-attack.
    /// Order mirrors PartitionManager.cpp:4985-5022.
    pub(in crate::game_logic) fn find_closest_repulsor(
        &self,
        unit_id: ObjectId,
        range: f32,
    ) -> Option<(ObjectId, f32)> {
        if !self.rules.enable_repulsors {
            return None;
        }
        let me = self.objects.get(&unit_id)?;
        if !me.is_alive() {
            return None;
        }
        let my_pos = me.get_position();
        // Pure residual acquire: nearest repulsor in range (XZ).
        // Dead units only count when explicitly flagged repulsor (ActiveBody residual).
        let candidates: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(&oid, other)| {
                if oid == unit_id {
                    return None;
                }
                let alive = other.is_alive();
                if !alive && !other.status.repulsor {
                    return None;
                }
                // Stealth residual: stealthed + not detected + not disguised → reject
                if other.status.stealthed && !other.status.detected && !other.status.disguised {
                    return None;
                }
                // C++ PartitionFilterRepulsor::allow (PartitionManager.cpp:4985-5022).
                let allow = if other.status.repulsor {
                    true
                } else if !alive {
                    false
                } else if self.object_relationship(me, other) != game_engine::common::game_common::Relationship::Enemies {
                    false
                } else if other.is_kind_of(KindOf::Structure) {
                    other.can_attack()
                } else if other.is_kind_of(KindOf::Inert) {
                    false
                } else {
                    other.can_attack()
                };
                if !allow {
                    return None;
                }
                Some(
                    generals_sim::target_acquisition::AcquisitionCandidate {
                        id: oid,
                        team: other.team,
                        position: other.get_position(),
                        // Keep dead flagged-repulsors eligible for distance pick.
                        is_alive: true,
                        is_neutral: other.team == Team::Neutral,
                        under_construction: other.status.under_construction,
                        combat_kind: true,
                        effectively_stealthed: false,
                        is_air: other.is_kind_of(KindOf::Aircraft) || other.status.airborne_target,
                        eject_invulnerable: false,
                    },
                )
            })
            .collect();
        generals_sim::target_acquisition::pick_nearest_target_xz(
            Some(unit_id),
            (my_pos.x, my_pos.z),
            candidates,
            range.max(0.0),
            |_| true,
        )
        .map(|(id, dist, _)| (id, dist))
    }
}

#[cfg(test)]
impl GameLogic {
    pub fn test_host_wander_in_place(&mut self, id: ObjectId, origin: glam::Vec3) {
        self.host_wander_in_place(id, origin);
    }

    pub fn test_tick_host_wander_in_place(&mut self) {
        self.tick_host_wander_in_place();
    }

    pub fn test_wander_in_place_hop(&self, id: ObjectId) -> Option<glam::Vec3> {
        self.host_object(id)
            .and_then(|object| object.unit_ai_runtime.wander_in_place())
            .map(|state| state.hop)
    }

    pub fn test_host_wander_issue_path(&mut self, id: ObjectId, waypoints: &[glam::Vec3]) {
        self.host_wander_issue_path(id, waypoints);
    }

    pub fn test_wander_path_active(&self, id: ObjectId) -> bool {
        self.host_object(id)
            .is_some_and(|object| object.unit_ai_runtime.wander_path().is_some())
    }

    pub fn test_wander_in_place_active(&self, id: ObjectId) -> bool {
        self.host_object(id)
            .is_some_and(|object| object.unit_ai_runtime.wander_in_place().is_some())
    }
}
