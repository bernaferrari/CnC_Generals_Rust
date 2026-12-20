//! JetAIUpdate command dispatch, landing assignment, and stored command reconstitution.

use super::*;

impl JetAIUpdate {
    pub fn handle_command(
        &mut self,
        params: &AiCommandParams,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
    ) -> bool {
        // Wave 309: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        self.get_producer_location(Some(ai));

        self.store_most_recent_command(params);

        if self.is_takeoff_or_landing_in_progress() {
            self.set_has_pending_command(true);
            return true;
        }

        if params.cmd == AiCommandType::Idle
            && matches!(self.state_machine.state, Some(JetAIStateType::ReloadAmmo))
        {
            self.set_has_pending_command(true);
            return true;
        }

        if params.cmd == AiCommandType::Idle {
            let should_return = self
                .with_object(|guard| {
                    guard.is_airborne_target()
                        && !guard.is_kind_of(crate::common::KindOf::ProducedAtHelipad)
                })
                .unwrap_or(false);
            if should_return {
                self.with_state_machine(|machine, jet| machine.clear(ai, driver, jet));
                ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                self.with_state_machine(|machine, jet| {
                    machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                });
                return true;
            }
        }

        if params.cmd == AiCommandType::Idle
            && matches!(self.state_machine.state, Some(JetAIStateType::ReloadAmmo))
        {
            self.set_has_pending_command(true);
            return true;
        }

        if params.cmd == AiCommandType::Idle {
            let should_return = self
                .with_object(|guard| {
                    guard.is_airborne_target() && !guard.is_kind_of(KindOf::ProducedAtHelipad)
                })
                .unwrap_or(false);
            if should_return {
                self.with_state_machine(|machine, jet| machine.clear(ai, driver, jet));
                ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                self.with_state_machine(|machine, jet| {
                    machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                });
                return true;
            }
        }

        if !self.allow_air_loco() {
            match params.cmd {
                AiCommandType::Idle
                | AiCommandType::Busy
                | AiCommandType::FollowExitProductionPath => {}
                AiCommandType::Enter | AiCommandType::GetRepaired => {
                    if self
                        .with_object(|guard| self.is_parked_at(params.obj, guard))
                        .unwrap_or(false)
                    {
                        return true;
                    }
                }
                _ => {
                    self.set_has_pending_command(true);
                    self.with_state_machine(|machine, jet| machine.clear(ai, driver, jet));
                    ai.set_last_command_source(crate::ai::CommandSourceType::FromAi);
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::TakingOffAwaitClearance, ai, driver, jet)
                    });
                    return true;
                }
            }
        }

        match params.cmd {
            AiCommandType::GuardArea
            | AiCommandType::GuardObject
            | AiCommandType::GuardPosition
            | AiCommandType::Hunt
            | AiCommandType::GuardRetaliate => {
                self.set_flag(JetFlag::AllowInterruptAndResumeOfCurStateForReload, true);
            }
            _ => {
                self.set_flag(JetFlag::AllowInterruptAndResumeOfCurStateForReload, false);
            }
        }

        self.set_has_pending_command(false);

        match params.cmd {
            AiCommandType::FollowExitProductionPath => {
                self.with_state_machine(|machine, jet| machine.clear(ai, driver, jet));
                if let Some(ignore) = params
                    .obj
                    .and_then(|id| TheGameLogic::find_object_by_id(id))
                {
                    let _ = ai.ignore_obstacle(ignore.read().ok().map(|g| g.get_id()));
                }
                ai.set_last_command_source(params.cmd_source);
                let is_helipad = self
                    .with_object(|guard| guard.is_kind_of(KindOf::ProducedAtHelipad))
                    .unwrap_or(false);
                if is_helipad {
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::TakingOffAwaitClearance, ai, driver, jet)
                    });
                } else {
                    self.with_state_machine(|machine, jet| {
                        machine.set_state(JetAIStateType::TaxiFromHangar, ai, driver, jet)
                    });
                }
                // C++ privateFollowPath(exitProduction) does not set HAS_PENDING_COMMAND
                // (JetAIUpdate.cpp:2250-2266). Replaying the stored path would spin the jet.
                return true;
            }
            AiCommandType::Enter => {
                if let Some(obj_id) = params.obj {
                    let can_enter = self
                        .with_object(|owner_guard| {
                            OBJECT_REGISTRY.with_object(obj_id, |target_guard| {
                                crate::action_manager::TheActionManager::can_enter_object(
                                    owner_guard,
                                    target_guard,
                                    params.cmd_source,
                                    crate::action_manager::CanEnterType::DontCheckCapacity,
                                )
                            })
                        })
                        .flatten()
                        .unwrap_or(false);
                    if !can_enter {
                        return true;
                    }
                    self.do_landing_command(obj_id, params.cmd_source, ai, driver);
                    return true;
                }
            }
            AiCommandType::GetRepaired => {
                if let Some(obj_id) = params.obj {
                    let can_repair = self
                        .with_object(|owner_guard| {
                            OBJECT_REGISTRY.with_object(obj_id, |target_guard| {
                                crate::action_manager::TheActionManager::can_get_repaired_at(
                                    owner_guard,
                                    target_guard,
                                    params.cmd_source,
                                )
                            })
                        })
                        .flatten()
                        .unwrap_or(false);
                    if !can_repair {
                        return true;
                    }
                    self.do_landing_command(obj_id, params.cmd_source, ai, driver);
                    return true;
                }
            }
            _ => {}
        }

        false
    }

    fn do_landing_command(
        &mut self,
        airfield_id: ObjectID,
        cmd_source: crate::ai::CommandSourceType,
        ai: &mut UnitAiStateLoan<'_, '_>,
        driver: &mut AIStateMachineDriver<'_>,
    ) {
        // Wave 309: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        if let Some((is_helipad, pos, radius)) = self.with_object(|guard| {
            (
                guard.is_kind_of(KindOf::ProducedAtHelipad),
                *guard.get_position(),
                guard.get_geometry_info().get_bounding_circle_radius(),
            )
        }) {
            if is_helipad {
                self.landing_pos_for_helipad = pos;
                if let Some(partition) = crate::helpers::ThePartitionManager::get() {
                    let mut options = crate::helpers::FindPositionOptions::default();
                    options.max_radius = radius * 10.0;
                    let mut tmp = Coord3D::ZERO;
                    if partition.find_position_around_with_options(
                        &self.landing_pos_for_helipad,
                        &options,
                        &mut tmp,
                    ) {
                        self.landing_pos_for_helipad = tmp;
                    }
                }
            }
        }

        let _ = crate::object::registry::OBJECT_REGISTRY.with_object(airfield_id, |air_guard| {
            let mut reserved = false;
            let is_helipad = air_guard.is_kind_of(KindOf::ProducedAtHelipad);
            let _ = self.with_airfield_parking_place(airfield_id, |pp| {
                let mut info = PPInfo::default();
                if pp.reserve_space(self.object_id, self.data().parking_offset, &mut info)
                    || is_helipad
                {
                    reserved = true;
                }
            });
            if reserved {
                let old_producer_id = self
                    .with_object(|guard| guard.get_producer_id())
                    .unwrap_or(INVALID_ID);
                if old_producer_id != airfield_id {
                    let _ = self.with_producer_parking_place(|pp| {
                        let _ = pp.release_space(self.object_id);
                    });
                }
                let _ = self.with_object_mut(|guard| {
                    let _ = OBJECT_REGISTRY.with_object(airfield_id, |airfield_guard| {
                        guard.set_producer(Some(airfield_guard));
                    });
                });
                self.set_use_special_return_loco(false);
                self.set_flag(JetFlag::AllowInterruptAndResumeOfCurStateForReload, false);
                ai.set_last_command_source(cmd_source);
                self.with_state_machine(|machine, jet| {
                    machine.set_state(JetAIStateType::ReturningForLanding, ai, driver, jet)
                });
            }
        });
    }

    fn is_parked_at(&self, obj_id: Option<ObjectID>, obj: &crate::object::Object) -> bool {
        if !self.allow_air_loco() && !obj.is_kind_of(KindOf::ProducedAtHelipad) && obj_id.is_some()
        {
            if let Some(airfield) = self.producer_object() {
                if let Ok(air_guard) = airfield.read() {
                    if air_guard.get_id() == obj_id.unwrap_or(INVALID_ID) {
                        let mut has_pp = false;
                        air_guard.with_parking_place_behavior(|_| {
                            has_pp = true;
                        });
                        return has_pp;
                    }
                }
            }
        }
        false
    }

    pub fn store_most_recent_command(&mut self, params: &AiCommandParams) {
        let waypoint = if let Some(id) = params.waypoint {
            if let Ok(terrain) = get_terrain_logic().read() {
                terrain
                    .waypoints()
                    .by_id(id)
                    .map(|waypoint| Arc::new(Waypoint::from_terrain(waypoint)))
            } else {
                None
            }
        } else {
            None
        };
        let polygon = if let Some(id) = params.polygon {
            if let Ok(terrain) = get_terrain_logic().read() {
                terrain
                    .get_trigger_areas()
                    .get_by_id(id)
                    .map(|trigger| Arc::new(trigger.clone()))
            } else {
                None
            }
        } else {
            None
        };

        self.most_recent_command = AICommandParmsStorage {
            cmd: params.cmd,
            cmd_source: params.cmd_source,
            pos: params.pos,
            obj: params.obj.unwrap_or(INVALID_ID),
            other_obj: params.other_obj.unwrap_or(INVALID_ID),
            team_name: params.team.clone().unwrap_or_default(),
            coords: params.coords.clone(),
            waypoint,
            polygon,
            int_value: params.int_value,
            damage: params.damage.clone(),
            command_button: None,
            command_button_name: String::new(),
            path: None,
        };
    }

    pub fn reconstitute_command_params(&self) -> AiCommandParams {
        let mut params = AiCommandParams::new(
            self.most_recent_command.cmd,
            self.most_recent_command.cmd_source,
        );
        params.pos = self.most_recent_command.pos;
        if self.most_recent_command.obj != INVALID_ID {
            params.obj = Some(self.most_recent_command.obj);
        }
        if self.most_recent_command.other_obj != INVALID_ID {
            params.other_obj = Some(self.most_recent_command.other_obj);
        }
        if !self.most_recent_command.team_name.is_empty() {
            params.team = Some(self.most_recent_command.team_name.clone());
        }
        params.coords = self.most_recent_command.coords.clone();
        params.waypoint = self.most_recent_command.waypoint.as_ref().map(|wp| wp.id);
        params.polygon = self
            .most_recent_command
            .polygon
            .as_ref()
            .map(|poly| poly.get_id());
        params.int_value = self.most_recent_command.int_value;
        params.damage = self.most_recent_command.damage.clone();
        params
    }
}
