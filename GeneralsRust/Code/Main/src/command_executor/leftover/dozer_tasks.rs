//! Dozer task slots and resumption after interruptions.

use super::*;

impl GameLogic {
    /// C++ `DozerAIUpdate::newTask(DOZER_TASK_BUILD)` (DozerAIUpdate.cpp:1717, 1948-2008).
    /// Records the BUILD slot so idle `isBuildMostImportant` can resume after a move-away.
    pub fn dozer_new_task_build(
        &mut self,
        dozer_id: ObjectId,
        build_target: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.dozer_request_task_owned(
            dozer_id,
            build_target,
            generals_sim::dozer::DozerTask::Build,
        )
    }

    /// C++ `DozerAIUpdate::newTask(DOZER_TASK_REPAIR)` (DozerAIUpdate.cpp:1948-2008).
    /// Parks an in-flight BUILD in its own slot; only the REPAIR slot is replaced.
    pub fn dozer_new_task_repair(
        &mut self,
        dozer_id: ObjectId,
        repair_target: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.dozer_request_task_owned(
            dozer_id,
            repair_target,
            generals_sim::dozer::DozerTask::Repair,
        )
    }

    /// C++ `DozerAIUpdate::internalTaskComplete` for one task slot.
    pub fn dozer_internal_task_complete(&mut self, id: ObjectId, repair: bool) {
        let Some((target, worker, birth)) = self.objects.get(&id).map(|o| {
            (
                o.work.dozer_tasks.requests[usize::from(repair)].target,
                o.orders.worker_ai_update,
                std::sync::Arc::clone(&o.display.visual_draw_identity_token),
            )
        }) else {
            return;
        };
        if let Some(actor) = self.objects.get_mut(&id) {
            actor.set_actively_constructing(false);
        }
        // Worker.cpp830 callback precedes clearing its task/docks. Dozer's
        // corresponding bridge callback is commented out in the original.
        if repair && worker {
            if let Some(target) = target.filter(|t| {
                self.objects
                    .get(t)
                    .is_some_and(|o| o.is_kind_of(KindOf::BridgeTower))
            }) {
                if let Some(span) = self.economy.infrastructure.bridge_behavior.span_id_for(target) {
                    self.remove_bridge_scaffolding(span);
                }
            }
        }
        if let Some(actor) = self
            .objects
            .get_mut(&id)
            .filter(|o| std::sync::Arc::ptr_eq(&birth, &o.display.visual_draw_identity_token))
        {
            let slot = usize::from(repair);
            actor.work.dozer_tasks.requests[slot] = Default::default();
            for point in &mut actor.work.dozer_tasks.docks[slot] {
                point.invalidate();
            }
        }
    }

    /// C++ `DozerAIUpdate` / `WorkerAIUpdate::aiDoCommand` head
    /// (DozerAIUpdate.cpp:2326, WorkerAIUpdate.cpp:946):
    /// every command clears `MODELCONDITION_ACTIVELY_CONSTRUCTING`.
    pub fn dozer_clear_actively_constructing_on_command(&mut self, dozer_id: ObjectId) {
        if let Some(obj) = self.objects.get_mut(&dozer_id) {
            if obj.is_kind_of(KindOf::Dozer) || obj.is_kind_of(KindOf::Worker) {
                obj.set_actively_constructing(false);
            }
        }
    }

    /// C++ `aiDoCommand` default arm (DozerAIUpdate.cpp:2386-2387):
    /// `cancelTask(getCurrentTask())` while that task is entered.
    /// A parked BUILD stays when REPAIR is current. Idle pending slots
    /// stay so `isBuildMostImportant` can resume. Does not clear `builder_id`.
    pub fn dozer_cancel_current_task_from_player(
        &mut self,
        dozer_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.dozer_cancel_entered_task_owned(dozer_id)
    }

    fn dozer_most_recent_pending_task(&self, dozer_id: ObjectId) -> Option<(bool, ObjectId)> {
        use generals_sim::dozer::DozerTask;
        let obj = self.objects.get(&dozer_id)?;
        let task = obj
            .work.dozer_tasks
            .most_recent(|r| r.target.map(|_| r.order_frame));
        match task {
            DozerTask::Build => obj.work.dozer_tasks.requests[0].target.map(|id| (false, id)),
            DozerTask::Repair => obj.work.dozer_tasks.requests[1].target.map(|id| (true, id)),
            _ => None,
        }
    }

    /// C++ idle `isBuildMostImportant` / `isRepairMostImportant` (DozerAIUpdate.cpp:1314).
    /// Call only while the dozer is Idle. Returns true if a pending task was resumed.
    pub fn dozer_idle_resume_pending_build(&mut self, dozer_id: ObjectId) -> bool {
        if self.worker_is_acting_as_supply_truck(dozer_id) {
            return false;
        }
        let Some(obj) = self.objects.get(&dozer_id) else {
            return false;
        };
        if !matches!(obj.ai_state(), AIState::Idle) {
            return false;
        }
        if !obj.is_alive() || !obj.can_construct() {
            return false;
        }
        // Drop dead / finished slots so getMostRecentCommand matches C++.
        let build_id = obj.dozer_task_build_target();
        let repair_id = obj.dozer_task_repair_target();
        if let Some(tid) = build_id {
            let keep = self.objects.get(&tid).is_some_and(|t| {
                t.is_alive() && t.is_kind_of(KindOf::Structure) && t.status.under_construction
            });
            if !keep {
                self.dozer_internal_task_complete(dozer_id, false);
            }
        }
        if let Some(tid) = repair_id {
            let keep = self
                .objects
                .get(&tid)
                .is_some_and(super::service_orders::repairable_structure)
                && self.repair_relationship_is_not_enemy(dozer_id, tid);
            if !keep {
                self.dozer_internal_task_complete(dozer_id, true);
            }
        }
        let Some((is_repair, tid)) = self.dozer_most_recent_pending_task(dozer_id) else {
            return false;
        };
        let (dozer_pos, st_pos, st_radius, airborne, stored_dock) = {
            let d = self.objects.get(&dozer_id);
            let dpos = d.map(|d| d.get_position()).unwrap_or(glam::Vec3::ZERO);
            let airborne =
                d.is_some_and(|d| d.is_kind_of(KindOf::Aircraft) || d.status.airborne_target);
            let stored = d.and_then(|d| d.dozer_dock_action());
            let (spos, srad) = self
                .objects
                .get(&tid)
                .map(|s| (s.get_position(), s.display.selection_radius))
                .unwrap_or((glam::Vec3::ZERO, 0.0));
            (dpos, spos, srad, airborne, stored)
        };
        if is_repair {
            let approach = self.find_dozer_task_position(
                dozer_pos,
                st_pos,
                st_radius,
                airborne,
                airborne.then_some(tid),
                Some(dozer_id),
                Some(tid),
            );
            let dozer_radius = self
                .objects
                .get(&dozer_id)
                .map(|dozer| dozer.display.selection_radius)
                .unwrap_or(0.0);
            let at_dock = self.at_clear_dozer_dock(dozer_id, dozer_pos, dozer_radius, approach);
            if let Some(dozer) = self.objects.get_mut(&dozer_id) {
                dozer.targeting.target = Some(tid);
                dozer.orders.idle_since_frame = 0;
                if at_dock {
                    dozer.movement.clear_path();
                    dozer.movement.target_position = None;
                    dozer.motion.navigation.waiting_for_path = false;
                    dozer.set_status_moving(false);
                    dozer.set_locomotor_goal_none();
                }
            }
            let _ = self.set_ai_state_decision_aware_with_effects(
                dozer_id,
                AIState::Repairing,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            );
            if !at_dock {
                self.path_approach_with_state_ignoring(
                    dozer_id,
                    approach,
                    AIState::Repairing,
                    Some(tid),
                );
            }
            return true;
        }
        let snapped = stored_dock.unwrap_or_else(|| {
            self.find_dozer_task_position(
                dozer_pos,
                st_pos,
                st_radius,
                airborne,
                airborne.then_some(tid),
                Some(dozer_id),
                Some(tid),
            )
        });
        let dozer_radius = self
            .objects
            .get(&dozer_id)
            .map(|dozer| dozer.display.selection_radius)
            .unwrap_or(0.0);
        let at_dock = self.at_clear_dozer_dock(dozer_id, dozer_pos, dozer_radius, snapped);
        if let Some(dozer) = self.objects.get_mut(&dozer_id) {
            dozer.targeting.target = Some(tid);
            dozer.orders.idle_since_frame = 0;
            if dozer.dozer_dock_action().is_none() {
                dozer.set_dozer_dock_action(Some(snapped));
            }
            if at_dock {
                dozer.movement.clear_path();
                dozer.movement.target_position = None;
                dozer.motion.navigation.waiting_for_path = false;
                dozer.set_status_moving(false);
                dozer.set_locomotor_goal_none();
            }
        }
        let _ = self.set_ai_state_decision_aware_with_effects(
            dozer_id,
            AIState::Constructing,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        );

        if !at_dock {
            self.path_approach_with_state_ignoring(
                dozer_id,
                snapped,
                AIState::Constructing,
                Some(tid),
            );
        }
        if let Some(st) = self.objects.get_mut(&tid) {
            st.set_under_construction_model_conditions(true);
            st.work.construction.builder_id = Some(dozer_id);
        }
        true
    }

    pub(crate) fn dozer_request_task_owned(
        &mut self,
        id: ObjectId,
        target: ObjectId,
        task: generals_sim::dozer::DozerTask,
    ) -> generals_sim::GameLogicResult<bool> {
        use generals_sim::dozer::DozerTask;
        if task == DozerTask::Invalid
            || self.objects.get(&id).is_none()
            || self.objects.get(&target).is_none()
        {
            return Ok(false);
        }
        if task == DozerTask::Fortify {
            if let Some(actor) = self.objects.get_mut(&id) {
                actor.work.dozer_tasks.requests[2].target = Some(target);
                actor.work.dozer_tasks.requests[2].order_frame = self.timing.frame;
            }
            self.dozer_primary_reset_owned(id);
            return Ok(true);
        }
        let repair = task == DozerTask::Repair;
        let slot = usize::from(repair);
        if self
            .objects
            .get(&id)
            .is_some_and(|o| o.work.dozer_tasks.requests[slot].target.is_some())
        {
            let _ = self.dozer_cancel_task_owned(id, task)?;
        }
        let Some((position, airborne)) = self.objects.get(&id).map(|o| {
            (
                o.get_position(),
                o.is_kind_of(KindOf::Aircraft) || o.status.airborne_target,
            )
        }) else {
            return Ok(false);
        };
        let Some((target_position, radius)) = self
            .objects
            .get(&target)
            .map(|o| (o.get_position(), o.geometry_info().major_radius))
        else {
            return Ok(false);
        };
        let dock = self.find_dozer_task_position(
            position,
            target_position,
            radius,
            airborne,
            airborne.then_some(target),
            Some(id),
            Some(target),
        );
        // CPP1973-1998: START and ACTION share the selected point; END is
        // five pathfind cells along its horizontal direction away from target.
        let offset = glam::Vec3::new(dock.x - target_position.x, 0.0, dock.z - target_position.z)
            .normalize_or_zero();
        let worker = self.objects.get(&id).is_some_and(|o| o.orders.worker_ai_update);
        let end = if worker {
            dock
        } else {
            let end = dock + offset * (5.0 * crate::game_logic::host_repair::PATHFIND_CELL_SIZE_F);
            self.vehicle_end_dock(id, dock, end)
        };
        let frame = self.timing.frame;
        if let Some(o) = self.objects.get_mut(&id) {
            o.work.dozer_tasks.requests[slot].target = Some(target);
            o.work.dozer_tasks.requests[slot].order_frame = frame;
            o.work.dozer_tasks.docks[slot] =
                [dock, dock, end].map(generals_sim::dozer::DozerDockPointInfo::from_position);
            o.targeting.target_location = None;
        }
        if !repair {
            if let Some(site) = self.objects.get_mut(&target) {
                site.work.construction.builder_id = Some(id);
            }
        }
        self.dozer_primary_reset_owned(id);
        Ok(true)
    }
    pub(crate) fn dozer_cancel_entered_task_owned(
        &mut self,
        dozer_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        use generals_sim::dozer::DozerTask;
        let Some((task, ai)) = self
            .objects
            .get(&dozer_id)
            .map(|o| (o.work.dozer_tasks.current, o.ai_state()))
        else {
            return Ok(false);
        };
        // Primary reset parks current=Invalid until the next pick. A unit still
        // in Constructing/Repairing AI is mid-entered for cancelTask purposes.
        let task = match task {
            DozerTask::Invalid => match ai {
                AIState::Constructing => DozerTask::Build,
                AIState::Repairing => DozerTask::Repair,
                _ => return Ok(false),
            },
            other => other,
        };
        self.dozer_cancel_task_owned(dozer_id, task)
    }
    pub(crate) fn dozer_cancel_task_owned(
        &mut self,
        id: ObjectId,
        task: generals_sim::dozer::DozerTask,
    ) -> generals_sim::GameLogicResult<bool> {
        use generals_sim::dozer::DozerTask;
        match task {
            DozerTask::Build => {
                let _ = self.dozer_internal_task_complete(id, false);
            }
            DozerTask::Repair => {
                let _ = self.dozer_internal_task_complete(id, true);
            }
            DozerTask::Fortify => {
                let Some(actor) = self.objects.get_mut(&id) else {
                    return Ok(false);
                };
                actor.work.dozer_tasks.requests[2] = Default::default();
                for point in &mut actor.work.dozer_tasks.docks[2] {
                    point.invalidate();
                }
            }
            DozerTask::Invalid => return Ok(false),
        }
        if self.objects.get(&id).is_some_and(|o| o.orders.worker_ai_update) {
            if let Some(position) = self.objects.get(&id).map(|o| o.get_position()) {
                if let Some(actor) = self.objects.get_mut(&id) {
                    actor.set_actively_constructing(false);
                    actor.orders.last_command_source = crate::game_logic::HUNT_CMD_FROM_AI;
                }
                self.path_approach_with_state_ignoring(id, position, AIState::Moving, None);
            }
        } else {
            let _ = self.dozer_inherited_ai_idle_owned(id)?;
        }
        self.dozer_primary_reset_owned(id);
        Ok(true)
    }
}
