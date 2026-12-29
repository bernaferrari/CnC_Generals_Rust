//! Paid production cancellation and its exact controlling-player refund.
//! C++ ProductionUpdate.cpp:308-357,443-472. Queue order and ledger handling
//! remain at their existing host boundaries; Player owns the refund accounting.
use super::super::super::*;

impl GameLogic {
    /// Reconcile player-owned state and refund a production entry removed from
    /// a producer queue.
    ///
    /// Player upgrades have two coupled states in C++, not just the queue
    /// entry: `ProductionUpdate::cancelUpgrade` also removes the player's
    /// `IN_PRODUCTION` upgrade status.  Leaving that status behind makes a
    /// cancelled research item impossible to buy again.
    ///
    /// C++ `ProductionUpdate::cancelUnitCreate` / `cancelUpgrade` deposit to
    /// `getObject()->getControllingPlayer()` (ProductionUpdate.cpp:316, :456).
    /// Fail-closed: an explicit but stale owner is not rewritten to the first
    /// same-faction slot.
    fn refund_cancelled_production_item(&mut self, player_id: u32, item: &ProductionItem) {
        // C++ cancelUnitCreate does not store the charged amount on
        // ProductionEntry.  It evaluates ThingTemplate::calcCostToBuild again
        // at cancellation time for the current controlling player
        // (ProductionUpdate.cpp:455-458).  CostModifierUpgrade capture/loss
        // can therefore change the refund of an in-flight unit.  Upgrade
        // calcCostToBuild is the raw authored cost with no player modifiers
        // (Upgrade.cpp:150-156), so upgrades keep the charged cost.
        let refund_cost = if !item.is_upgrade() {
            self.definitions
                .templates
                .get(&item.template_name)
                .map(|template| Resources {
                    supplies: self.modified_build_cost_supplies(
                        player_id,
                        &item.template_name,
                        template.construction.build_cost.supplies,
                    ),
                    power: item.cost.power,
                })
                .unwrap_or(item.cost)
        } else {
            item.cost
        };

        let Some((player, economy_events)) = self.player_and_economy_events_mut(player_id) else {
            return;
        };
        if item.is_upgrade() {
            // Legacy saves can retain a paid entry without a matching player upgrade.
            if !player.cancel_queued_upgrade(&item.template_name, &refund_cost, economy_events) {
                player.refund_production_cost(&refund_cost, economy_events);
            }
            let owner = player.id;
            self.record_host_upgrade_cancelled(owner, &item.template_name);
        } else {
            player.refund_production_cost(&refund_cost, economy_events);
        }
    }

    /// Cancel a queued production item by template name (last match).
    ///
    /// C++ cancelUnitCreate is by ProductionID. Name-based callers (hotkey /
    /// legacy HUD) click the newest duplicate icon; first-match would refund
    /// the in-progress head and leave the fresh tail.
    pub fn cancel_production(&mut self, producer_id: ObjectId, template_name: String) -> bool {
        let index = self
            .objects
            .get(&producer_id)
            .and_then(|producer| producer.work.building_data.as_ref())
            .and_then(|building| {
                building
                    .production_queue
                    .iter()
                    .rposition(|item| item.template_name.eq_ignore_ascii_case(&template_name))
            });
        index.is_some_and(|index| self.cancel_production_at_index(producer_id, index))
    }

    /// Cancel exactly one displayed production-queue slot and refund its owner.
    ///
    /// C++ ControlBar cancellation is positional: duplicate templates can be
    /// queued more than once, and clicking the second icon must leave the first
    /// one intact.  `cancel_production` remains the name-based API used by
    /// older callers; the authoritative HUD bridge uses this index-preserving
    /// variant.
    pub fn cancel_production_at_index(
        &mut self,
        producer_id: ObjectId,
        queue_index: usize,
    ) -> bool {
        let Some(producer) = self.objects.get(&producer_id) else {
            return false;
        };
        let Some(owner) = self.player_owner_for_host_object(producer) else {
            return false;
        };
        let Some(item) = producer
            .work
            .building_data
            .as_ref()
            .and_then(|building| building.production_queue.get(queue_index))
        else {
            return false;
        };
        // Parking reservations are indexed against the queue before removal.
        let name = item.template_name.clone();
        self.unreserve_airfield_door_for_cancelled_queue_item(producer_id, queue_index, &name);
        let Some(item) = self
            .objects
            .get_mut(&producer_id)
            .and_then(|producer| producer.work.building_data.as_mut())
            .and_then(|building| building.cancel_production(queue_index))
        else {
            return false;
        };
        self.refund_cancelled_production_item(owner, &item);
        true
    }

    /// Host production pause (ControlBar empty dual-world queue).
    pub fn set_production_paused(&mut self, producer_id: ObjectId, paused: bool) -> bool {
        let Some(producer) = self.objects.get_mut(&producer_id) else {
            return false;
        };
        let Some(building) = producer.work.building_data.as_mut() else {
            return false;
        };
        building.set_production_paused(paused);
        true
    }

    /// Cancel every queued production item on a producer and refund the owner.
    pub fn cancel_all_production(&mut self, producer_id: ObjectId) -> bool {
        let Some(owner) = self
            .objects
            .get(&producer_id)
            .and_then(|producer| self.player_owner_for_host_object(producer))
        else {
            return false;
        };
        let items = self
            .objects
            .get_mut(&producer_id)
            .and_then(|producer| producer.work.building_data.as_mut())
            .map(|building| std::mem::take(&mut building.production_queue))
            .unwrap_or_default();
        self.unreserve_all_airfield_exit_doors(producer_id);
        for item in &items {
            self.refund_cancelled_production_item(owner, item);
        }
        !items.is_empty()
    }
}
