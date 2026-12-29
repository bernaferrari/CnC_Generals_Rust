//! Validate repair, service and healing orders before assigning a path.

use super::*;

impl<'a> CommandExecutor<'a> {
    /// A vehicle already in range must not need a route to a pad's
    /// blocked centre. Outside that range it needs an actual approach path.
    fn seek_repair_pad(
        &mut self,
        unit_id: ObjectId,
        target_id: ObjectId,
        target_pos: Vec3,
        target_selection_radius: f32,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(source_pos) = self
            .game_logic
            .host_object(unit_id)
            .map(|o| o.get_position())
        else {
            return Ok(false);
        };
        let state = AIState::SeekingRepair;
        let in_interaction_range = source_pos.distance(target_pos)
            <= crate::game_logic::host_repair::HOST_REPAIR_INTERACT_RANGE;
        if !self
            .game_logic
            .unit_command_set_order_target(unit_id, Some(target_id))
        {
            return Ok(false);
        }
        if in_interaction_range {
            self.game_logic.unit_command_set_ai_state(unit_id, state)
        } else {
            let approach = crate::game_logic::host_repair::support_approach_position(
                source_pos,
                target_pos,
                target_selection_radius,
            );
            self.path_to_goal_with_state(unit_id, approach, state)
        }
    }

    pub(in crate::command_executor) fn execute_repair(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let Some(target) = self
            .game_logic
            .host_object(target_id)
            .filter(|t| repairable_structure(t))
        else {
            return Ok(CommandResult::InvalidTarget);
        };
        let benefactor = target
            .condition.healing.sole_healing_benefactor
            .filter(|_| self.game_logic.timing.frame <= target.condition.healing.sole_healing_benefactor_expiration_frame);
        let mut any = false;
        for &unit_id in units {
            let Some(unit) = self.game_logic.host_object(unit_id) else {
                continue;
            };
            if !unit.can_repair()
                || unit.status.effectively_dead
                || unit.transit.contained_by.is_some()
                || unit.status.under_construction
                || benefactor.is_some_and(|id| id != unit_id)
                || !self
                    .game_logic
                    .repair_relationship_is_not_enemy(unit_id, target_id)
                || self
                    .game_logic
                    .is_enter_target_shrouded_for_action(unit_id, target_id)
            {
                continue;
            }
            if unit.work.dozer_tasks.current == generals_sim::dozer::DozerTask::Repair
                && unit.dozer_task_repair_target() == Some(target_id)
            {
                continue;
            }
            // Preparation exits the actor's current state. Run it only
            // after admission, so a rejected order cannot stop an escort.
            self.game_logic
                .dozer_prepare_repair_or_resume_owned(unit_id)?;
            if !self.game_logic.dozer_new_task_repair(unit_id, target_id)? {
                continue;
            }
            self.game_logic.worker_exit_supply_for_dozer_task(unit_id);
            any = true;
        }
        if any {
            // C++ CommandXlat.cpp:336-339 MSG_DO_REPAIR → PerUnitSound VoiceRepair.
            self.game_logic.queue_picked_unit_voice(
                units,
                crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::Repair,
            );
            self.game_logic.record_structure_repair_command();
            Ok(CommandResult::Success)
        } else {
            Ok(CommandResult::InvalidCommand)
        }
    }

    pub(in crate::command_executor) fn execute_get_repaired(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // C++ ActionManager::canGetRepairedAt: vehicle → authored
        // KINDOF_REPAIR_PAD, aircraft → authored KINDOF_FS_AIRFIELD.  The
        // host BuildingType is name-derived and cannot authorize this path.
        let Some(target) = self.game_logic.host_object(target_id) else {
            return Ok(CommandResult::InvalidTarget);
        };
        if !target.is_alive()
            || target.status.under_construction
            || target.status.sold
            || target.transit.contained_by.is_some()
        {
            return Ok(CommandResult::InvalidTarget);
        }
        let target_pos = target.get_position();
        let target_selection_radius = target.display.selection_radius;
        let target_is_repair_pad = target.is_kind_of(KindOf::RepairPad);
        let target_is_fs_airfield = target.is_kind_of(KindOf::FSAirfield);
        let mut any = false;
        for &unit_id in units {
            let can = self
                .game_logic
                .host_object(unit_id)
                .map(|unit| {
                    let is_damaged = unit.active_body_ledger.health.current + 0.01 < unit.active_body_ledger.health.maximum;
                    let is_aircraft = unit.is_kind_of(KindOf::Aircraft);
                    let is_vehicle = unit.is_kind_of(KindOf::Vehicle);
                    let supports_unit = is_vehicle
                        && if is_aircraft {
                            target_is_fs_airfield
                        } else {
                            target_is_repair_pad
                        };
                    self.game_logic
                        .service_relationship_is_allies(unit_id, target_id)
                        && unit.is_alive()
                        && unit.can_move()
                        && !unit.status.under_construction
                        && unit.transit.contained_by.is_none()
                        && is_damaged
                        && supports_unit
                        // C++ ActionManager::canGetRepairedAt accepts an
                        // aircraft only while it is above terrain.  A live
                        // airborne flag or sourced terrain height is required;
                        // an unknown ground sample cannot fabricate a landing
                        // request.
                        && (!is_aircraft
                            || unit.status.airborne_target
                            || (unit.motion.surface.ground_height_from_terrain
                                && unit.get_position().y > unit.motion.surface.ground_height + 0.01))
                })
                .unwrap_or(false);
            if can {
                let is_aircraft = self
                    .game_logic
                    .host_object(unit_id)
                    .is_some_and(|u| u.is_kind_of(KindOf::Aircraft));
                if is_aircraft
                    && self
                        .game_logic
                        .try_jet_enter_or_repair_airfield_with_effects(
                            unit_id,
                            target_id,
                            &mut self.ui,
                        )
                {
                    any = true;
                    continue;
                }
                if is_aircraft {
                    self.game_logic.try_aircraft_land_for_repair_with_effects(
                        unit_id,
                        target_id,
                        &mut self.ui,
                    );
                }
                if self.seek_repair_pad(unit_id, target_id, target_pos, target_selection_radius)? {
                    any = true;
                }
            }
        }
        if any {
            // VoiceMove/VoiceMoveUpgraded is input-translation feedback
            // (`CommandXlat.cpp:384-443`); admission emits it.
            Ok(CommandResult::Success)
        } else {
            Ok(CommandResult::InvalidCommand)
        }
    }

    pub(in crate::command_executor) fn execute_get_healed(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let (
            target_pos,
            target_radius,
            target_alive,
            target_under_construction,
            target_sold,
            target_is_heal_pad,
        ) = match self.game_logic.host_object(target_id) {
            Some(target) => (
                target.get_position(),
                target.display.selection_radius,
                target.is_alive(),
                target.status.under_construction,
                target.status.sold,
                target.is_kind_of(KindOf::HealPad),
            ),
            None => return Ok(CommandResult::InvalidTarget),
        };

        if !target_alive || target_under_construction || target_sold || !target_is_heal_pad {
            return Ok(CommandResult::InvalidTarget);
        }

        let mut any = false;
        for &unit_id in units {
            // C++ AIUpdateInterface::privateGetHealed first applies
            // ActionManager::canGetHealedAt, then delegates to aiEnter.  The
            // issue-time enter gate is DONT_CHECK_CAPACITY; AIEnterState
            // performs its own CHECK_CAPACITY revalidation as it opens.
            let can = self.game_logic.can_get_healed_at(unit_id, target_id)
                && self
                    .game_logic
                    .can_unit_enter_normal_target_without_capacity(unit_id, target_id);
            if can && self.issue_enter_order(unit_id, target_id, target_pos, target_radius)? {
                any = true;
            }
        }
        if any {
            // VoiceMove/VoiceMoveUpgraded is input-translation feedback
            // (`CommandXlat.cpp:384-443`); admission emits it.
            Ok(CommandResult::Success)
        } else {
            Ok(CommandResult::InvalidCommand)
        }
    }
}

/// Shared by a new repair order and a suspended dozer request.
pub(super) fn repairable_structure(target: &crate::game_logic::Object) -> bool {
    target.is_alive()
        && !target.status.effectively_dead
        && !target.status.sold
        && target.is_kind_of(KindOf::Structure)
        && !target.is_kind_of(KindOf::Bridge)
        && !target.is_kind_of(KindOf::BridgeTower)
        && !target.life.rebuild_hole.present
        && !target.status.under_construction
        && target.active_body_ledger.health.current < target.active_body_ledger.health.maximum
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectAudio, ThingTemplate};

    #[test]
    fn repair_admission_preserves_escorts_and_rejected_dozer_orders() {
        let mut logic = GameLogic::new();
        let mut escort = ThingTemplate::new("Escort");
        escort.add_kind_of(KindOf::Vehicle).set_health(100.0);
        let mut builder = ThingTemplate::new("Builder");
        builder
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Dozer)
            .set_health(100.0);
        let mut building = ThingTemplate::new("Building");
        building.add_kind_of(KindOf::Structure).set_health(500.0);
        for template in [escort, builder, building] {
            logic.definitions.templates.insert(template.name.clone(), template);
        }
        let escort = logic
            .create_object("Escort", Team::USA, Vec3::ZERO)
            .unwrap();
        let dozer = logic
            .create_object("Builder", Team::USA, Vec3::X * 20.0)
            .unwrap();
        let building = logic
            .create_object("Building", Team::USA, Vec3::X * 100.0)
            .unwrap();
        let frame = logic.timing.frame;
        for id in [escort, dozer] {
            logic.host_object_mut(id).unwrap().set_ai_state(
                AIState::Moving,
                frame,
                &mut ObjectAudio::record(&mut Vec::new()),
            );
        }
        let target = logic.host_object_mut(building).unwrap();
        target.active_body_ledger.health.current = 100.0;
        target.condition.healing.sole_healing_benefactor = Some(escort);
        target.condition.healing.sole_healing_benefactor_expiration_frame = frame;
        assert_eq!(
            CommandExecutor::new(&mut logic, 0)
                .execute_repair(&[dozer], building)
                .unwrap(),
            CommandResult::InvalidCommand,
        );
        assert_eq!(
            logic.host_object(dozer).unwrap().ai_state(),
            AIState::Moving
        );

        logic.timing.frame += 1;
        assert_eq!(
            CommandExecutor::new(&mut logic, 0)
                .execute_repair(&[escort, dozer], building)
                .unwrap(),
            CommandResult::Success,
        );
        assert_eq!(
            logic.host_object(escort).unwrap().ai_state(),
            AIState::Moving
        );
        assert_eq!(
            logic.host_object(dozer).unwrap().dozer_task_repair_target(),
            Some(building)
        );
    }
}
