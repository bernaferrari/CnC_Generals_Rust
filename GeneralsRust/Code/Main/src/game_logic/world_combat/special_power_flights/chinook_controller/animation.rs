//! Animation layer: carried-cargo model state on a flight entry.
//!
//! C++ `ChinookTakeoffOrLandingState::onEnter` (ChinookAIUpdate.cpp:216) and
//! `ChinookCombatDropState::onEnter` (:475) run `while (ai->loseOneBox());`.
//! Each lost box updates the Drawable's supply-box condition, so the visual
//! cargo state and the carried count change together, one box at a time.

use super::*;

/// What a flight entry does to the owner's carried cargo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChinookCargoDump {
    /// Supply-truck carriers lose boxes one by one (drawable updates per box).
    DrainSupplyBoxes,
    /// Plain transports only clear their stored supply value.
    ClearStoredSupplies,
}

impl ChinookCargoDump {
    /// Pick the dump for a template with or without `SupplyTruckAIUpdate` data.
    pub(super) fn for_carrier(has_supply_truck_metadata: bool) -> Self {
        if has_supply_truck_metadata {
            Self::DrainSupplyBoxes
        } else {
            Self::ClearStoredSupplies
        }
    }
}

impl GameLogic {
    /// Dump the carrier's cargo for a landing or combat-drop entry.
    /// Returns `false` when the owner no longer exists.
    pub(super) fn dump_chinook_cargo_on_entry(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(object) = self.objects.get_mut(&id) else {
            return false;
        };
        match ChinookCargoDump::for_carrier(object.get_template().docking.supply_truck_metadata.is_some()) {
            ChinookCargoDump::DrainSupplyBoxes => {
                self.drain_receiving_supply_boxes(id, effects);
            }
            ChinookCargoDump::ClearStoredSupplies => object.set_stored_supplies(0),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::game_logic::{GameLogic, KindOf, ObjectId, Team, ThingTemplate};

    fn logic_with(name: &str, supply_truck: bool) -> (GameLogic, ObjectId) {
        let mut logic = GameLogic::new();
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle).set_health(350.0);
        if supply_truck {
            tpl.docking.supply_truck_metadata = Some(crate::game_logic::SupplyTruckMetadata {
                max_boxes: 8,
                warehouse_scan_distance: 700.0,
                warehouse_delay_frames: 0,
                center_delay_frames: 0,
                upgraded_supply_boost: 60,
            });
        }
        logic.definitions.templates.insert(name.into(), tpl);
        let id = logic
            .create_object(name, Team::USA, glam::Vec3::ZERO)
            .expect("carrier");
        (logic, id)
    }

    #[test]
    fn supply_carrier_entry_drains_boxes_and_their_model_state() {
        let (mut logic, id) = logic_with("AnimLayerChinook", true);
        logic
            .host_object_mut(id)
            .unwrap()
            .set_carried_supply_boxes(5);
        assert!(logic.dump_chinook_cargo_on_entry(id, &mut Default::default()));
        let obj = logic.host_object(id).unwrap();
        assert_eq!(obj.carried_supply_boxes(), 0);
        assert_eq!(obj.work.supply.drawable_boxes, 0);
    }

    #[test]
    fn plain_transport_entry_clears_stored_supplies_and_missing_owner_stops() {
        let (mut logic, id) = logic_with("AnimLayerTransport", false);
        logic.host_object_mut(id).unwrap().set_stored_supplies(40);
        assert!(logic.dump_chinook_cargo_on_entry(id, &mut Default::default()));
        assert_eq!(logic.host_object(id).unwrap().work.stored_resources.supplies, 0);
        assert!(!logic.dump_chinook_cargo_on_entry(ObjectId(u32::MAX), &mut Default::default()));
    }
}
