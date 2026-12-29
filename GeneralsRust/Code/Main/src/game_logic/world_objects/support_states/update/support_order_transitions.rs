//! C++ supply return, dozer repair release and rejected special-order transitions.
use super::*;

impl GameLogic {
    /// A collector keeps its booked approach and its unloading berth even if
    /// another carrier fills the waiting line. Recheck ownership each tick so
    /// a captured or sold center cannot collect a delivery already in flight.
    pub(super) fn select_supply_center_or_regroup(
        &mut self,
        order: SupportOrder,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let SupportOrder {
            object_id,
            team,
            owner_player_id,
            position,
            ..
        } = order;
        let Some(collector) = self.objects.get(&object_id) else {
            return Ok(None);
        };
        let uses_boxes = collector
            .thing()
            .template
            .docking
            .supply_truck_metadata
            .is_some();
        let target = collector.targeting.target;
        if uses_boxes
            && collector.ai_state() == AIState::ReturningResources
            && let Some(id) = target
            && (self
                .logistics
                .transports
                .host_dock_approach_queues
                .owns_approach(id, object_id)
                || self
                    .objects
                    .get(&id)
                    .is_some_and(|dock| dock.work.docking.active_docker == Some(object_id)))
        {
            if self.supply_center_accepts_deposit(id, team, owner_player_id) {
                return Ok(Some(id));
            }
            self.release_dock_if_holder(id, object_id);
            if let Some(unit) = self.objects.get_mut(&object_id) {
                unit.work.supply.truck_state = SupplyTruckState::Wanting;
            }
        }
        let Some(center_id) =
            self.preferred_or_allied_supply_center(object_id, team, owner_player_id, position)
        else {
            if uses_boxes {
                self.begin_supply_regroup(object_id, team, owner_player_id, position)?;
            }
            return Ok(None);
        };
        // The generic harvest command needs its original source after payout.
        // Box collectors remember player preferences separately from this leg.
        if uses_boxes && target != Some(center_id) {
            self.unit_command_set_order_target(object_id, Some(center_id));
        }
        Ok(Some(center_id))
    }

    /// C++ `aiDock(bestCenter)` — reserve a DockUpdate approach point.
    /// Do not path at the building center and do not ignore the structure.
    pub(super) fn begin_return_to_supply_center(
        &mut self,
        order: SupportOrder,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(center_id) = self.select_supply_center_or_regroup(order)? else {
            return Ok(());
        };
        let SupportOrder {
            object_id,
            can_move,
            ..
        } = order;
        self.set_ai_state_decision_aware_for_ai(object_id, AIState::ReturningResources)?;
        if can_move {
            self.try_claim_dock(center_id, object_id, effects.pristine_bones)?;
        }
        Ok(())
    }

    pub(super) fn release_dozer_repair_order(
        &mut self,
        object_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.motion.blocking.ignored_obstacle_id = None;
            obj.targeting.target = None;
            obj.targeting.target_location = None;

            obj.set_status_force_attack(false);
            obj.set_status_attacking(false);
            obj.set_actively_constructing(false);
        }
        self.set_ai_state_decision_aware_for_ai(object_id, AIState::Idle)?;
        {}
        self.dozer_internal_task_complete(object_id, true);
        Ok(())
    }

    pub(super) fn release_rejected_special(
        &mut self,
        object_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.special_ops
            .tactical_powers
            .pending_special_abilities
            .remove(&object_id);
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.motion.blocking.ignored_obstacle_id = None;
            obj.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
        }
        self.set_ai_state_decision_aware_with_effects(object_id, AIState::Idle, effects)?;
        Ok(())
    }
}
