use super::TheActionManager;
use super::helpers::{
    dual_world_registry_unavailable, get_supply_warehouse_boxes, has_module,
    is_object_shrouded_for_action,
};
use crate::ai::CommandSourceType;
use crate::common::{KindOf, ObjectID, ObjectShroudStatus, ObjectStatusTypes, Relationship};
use crate::helpers::TheGameLogic;
use crate::object::Object;
use crate::player::PlayerType;

impl TheActionManager {
    /// Can `obj` pick up the surrendered `prisoner` (C++ ActionManager::canPickUpPrisoner).
    pub fn can_pick_up_prisoner(
        obj: &Object,
        prisoner: &Object,
        _command_source: CommandSourceType,
    ) -> bool {
        if !obj.is_kind_of(KindOf::PowTruck) {
            return false;
        }

        if !prisoner.is_kind_of(KindOf::Infantry) {
            return false;
        }

        if prisoner.get_contained_by().is_some() {
            return false;
        }

        let Some(ai) = prisoner.get_ai_update_interface() else {
            return false;
        };
        let Ok(ai_guard) = ai.lock() else {
            return false;
        };
        if !ai_guard.is_surrendered() {
            return false;
        }

        if let Some(surrendered_to) = ai_guard.get_surrendered_player_index() {
            if obj.get_controlling_player_id() != Some(surrendered_to as u32) {
                return false;
            }
        }

        if obj.relationship_to(prisoner) != Relationship::Enemies {
            return false;
        }

        true
    }

    /// Can `obj` get repaired at `repair_dest` (C++ ActionManager::canGetRepairedAt).
    pub fn can_get_repaired_at(
        obj: &Object,
        repair_dest: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        if obj.relationship_to(repair_dest) != Relationship::Allies {
            return false;
        }

        if obj.is_effectively_dead() {
            return false;
        }

        if obj.is_kind_of(KindOf::Immobile) {
            return false;
        }

        if obj.test_status(ObjectStatusTypes::UnderConstruction)
            || repair_dest.test_status(ObjectStatusTypes::UnderConstruction)
        {
            return false;
        }

        if repair_dest.test_status(ObjectStatusTypes::Sold) {
            return false;
        }

        if !obj.is_kind_of(KindOf::Vehicle) {
            return false;
        }

        if obj.is_kind_of(KindOf::Aircraft) {
            if !obj.is_above_terrain() || !repair_dest.is_kind_of(KindOf::FSAirfield) {
                return false;
            }
        } else if !repair_dest.is_kind_of(KindOf::RepairPad)
            && !has_module(repair_dest, "RepairDockUpdate")
        {
            return false;
        }

        let Some(body) = obj.get_body_module() else {
            return false;
        };
        let Ok(body_guard) = body.lock() else {
            return false;
        };
        if body_guard.get_health() >= body_guard.get_max_health() {
            return false;
        }

        if is_object_shrouded_for_action(obj, repair_dest, command_source) {
            return false;
        }

        true
    }

    /// Can `obj` transfer supplies at `transfer_dest` (C++ ActionManager::canTransferSuppliesAt).
    pub fn can_transfer_supplies_at(obj: &Object, transfer_dest: &Object) -> bool {
        if transfer_dest.is_effectively_dead() {
            return false;
        }

        if obj.test_status(ObjectStatusTypes::UnderConstruction)
            || transfer_dest.test_status(ObjectStatusTypes::UnderConstruction)
        {
            return false;
        }

        if transfer_dest.test_status(ObjectStatusTypes::Sold) {
            return false;
        }

        let Some(ai) = obj.get_ai_update_interface() else {
            return false;
        };
        let Ok(ai_guard) = ai.lock() else {
            return false;
        };
        let Some(supply_truck) = ai_guard.get_supply_truck_ai_interface() else {
            return false;
        };

        let warehouse_boxes = get_supply_warehouse_boxes(transfer_dest);
        if let Some(boxes) = warehouse_boxes {
            if boxes == 0 || transfer_dest.relationship_to(obj) == Relationship::Enemies {
                return false;
            }
        }

        let has_center = has_module(transfer_dest, "SupplyCenterDockUpdate");
        if has_center {
            let Ok(boxes) = supply_truck.get_supplies_count() else {
                return false;
            };
            if boxes == 0
                || transfer_dest.get_controlling_player_id() != obj.get_controlling_player_id()
            {
                return false;
            }
        }

        if warehouse_boxes.is_none() && !has_center {
            return false;
        }

        if !supply_truck.is_available_for_supplying() {
            return false;
        }

        let shrouded_for_human = obj.with_controlling_player(|player_guard| {
            player_guard.get_player_type() == PlayerType::Human
                && transfer_dest.get_shrouded_status(player_guard.get_player_index())
                    == ObjectShroudStatus::Shrouded
        });
        if shrouded_for_human.unwrap_or(false) {
            return false;
        }

        true
    }

    /// Can `obj` dock at `dock_dest` (C++ ActionManager::canDockAt).
    pub fn can_dock_at(
        obj: &Object,
        dock_dest: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        if dock_dest.with_dock_update_interface(|_| ()).is_none() {
            return false;
        }

        if Self::can_transfer_supplies_at(obj, dock_dest) {
            return true;
        }

        if has_module(dock_dest, "RailedTransportDockUpdate")
            && (obj.is_kind_of(KindOf::Vehicle) || obj.is_kind_of(KindOf::Infantry))
        {
            return true;
        }

        let _ = command_source;
        false
    }

    /// Can `obj` get healed at `heal_dest` (C++ ActionManager::canGetHealedAt).
    pub fn can_get_healed_at(
        obj: &Object,
        heal_dest: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        if obj.relationship_to(heal_dest) != Relationship::Allies {
            return false;
        }

        if heal_dest.is_effectively_dead() {
            return false;
        }

        if obj.test_status(ObjectStatusTypes::UnderConstruction)
            || heal_dest.test_status(ObjectStatusTypes::UnderConstruction)
        {
            return false;
        }

        if heal_dest.test_status(ObjectStatusTypes::Sold) {
            return false;
        }

        if !obj.is_kind_of(KindOf::Infantry) {
            return false;
        }

        if !heal_dest.is_kind_of(KindOf::HealPad) {
            return false;
        }

        if is_object_shrouded_for_action(obj, heal_dest, command_source) {
            return false;
        }

        let Some(body) = obj.get_body_module() else {
            return false;
        };
        let Ok(body_guard) = body.lock() else {
            return false;
        };
        if body_guard.get_health() >= body_guard.get_max_health() {
            return false;
        }

        true
    }

    /// Can `obj` repair `object_to_repair` (C++ ActionManager::canRepairObject).
    pub fn can_repair_object(
        obj: &Object,
        object_to_repair: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        if obj.relationship_to(object_to_repair) == Relationship::Enemies {
            return false;
        }

        if object_to_repair.is_effectively_dead() {
            return false;
        }

        if object_to_repair.is_kind_of(KindOf::Bridge)
            || object_to_repair.is_kind_of(KindOf::BridgeTower)
        {
            return false;
        }

        if obj.test_status(ObjectStatusTypes::UnderConstruction)
            || object_to_repair.test_status(ObjectStatusTypes::UnderConstruction)
        {
            return false;
        }

        // C++ ActionManager.cpp:394 — KINDOF_REBUILD_HOLE, not a module-name check.
        if object_to_repair.is_kind_of(KindOf::RebuildHole) {
            return false;
        }

        if !obj.is_kind_of(KindOf::Dozer) {
            return false;
        }

        if !object_to_repair.is_kind_of(KindOf::Structure) {
            return false;
        }

        let Some(body) = object_to_repair.get_body_module() else {
            return false;
        };
        let Ok(body_guard) = body.lock() else {
            return false;
        };
        if body_guard.get_health() >= body_guard.get_max_health() {
            return false;
        }

        if is_object_shrouded_for_action(obj, object_to_repair, command_source) {
            return false;
        }

        if obj.get_contained_by().is_some() {
            return false;
        }

        true
    }

    /// Can `obj` resume construction of `object_being_constructed` (C++ ActionManager::canResumeConstructionOf).
    pub fn can_resume_construction_of(
        obj: &Object,
        object_being_constructed: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        Self::can_resume_construction_with(obj, object_being_constructed, command_source, |builder| {
            Self::builder_active_target(obj, object_being_constructed, builder)
        })
    }

    /// The receiving command already owns its parent AI. Its own incumbent
    /// task is available without reacquiring that same mutex.
    pub(crate) fn can_resume_construction_with_builder(
        obj: &Object,
        object_being_constructed: &Object,
        command_source: CommandSourceType,
        active_target: Option<ObjectID>,
    ) -> bool {
        Self::can_resume_construction_with(obj, object_being_constructed, command_source, |builder| {
            if builder == obj.get_id() {
                active_target
            } else {
                Self::builder_active_target(obj, object_being_constructed, builder)
            }
        })
    }

    fn can_resume_construction_with(
        obj: &Object,
        object_being_constructed: &Object,
        command_source: CommandSourceType,
        active_target: impl FnOnce(ObjectID) -> Option<ObjectID>,
    ) -> bool {
        // Wave 347: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        if !obj.is_kind_of(KindOf::Dozer) {
            return false;
        }

        if obj.relationship_to(object_being_constructed) != Relationship::Allies {
            return false;
        }

        if !object_being_constructed.test_status(ObjectStatusTypes::UnderConstruction) {
            return false;
        }

        if obj.is_effectively_dead() {
            return false;
        }

        // ActionManager.cpp:458–485 consults the recorded builder's current
        // DOZER_TASK_BUILD target for both Worker and Dozer controllers.
        let builder = object_being_constructed.get_builder_id();
        if builder != crate::common::INVALID_ID
            && active_target(builder) == Some(object_being_constructed.get_id())
        {
            return false;
        }

        if is_object_shrouded_for_action(obj, object_being_constructed, command_source) {
            return false;
        }

        true
    }

    fn builder_active_target(obj: &Object, site: &Object, builder: ObjectID) -> Option<ObjectID> {
        let ai = if builder == obj.get_id() {
            obj.get_ai_update_interface()?
        } else {
            let incumbent = match site.owning_world_services() {
                Some(world) => world.object_registry().get_object(builder),
                None => TheGameLogic::find_object_by_id(builder),
            }?;
            let ai = incumbent.read().ok()?.get_ai_update_interface()?;
            ai
        };
        let mut ai = ai.lock().ok()?;
        if let Some(dozer) = ai.get_dozer_ai_update_interface_mut() {
            dozer.active_build_target()
        } else {
            ai.get_worker_ai_update_interface_mut()?.active_build_target()
        }
    }

    /// Convenience overload using object IDs.
    pub fn can_pick_up_prisoner_by_id(
        obj_id: ObjectID,
        prisoner_id: ObjectID,
        command_source: CommandSourceType,
    ) -> bool {
        // Wave 347: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        let Some(obj) = TheGameLogic::find_object_by_id(obj_id) else {
            return false;
        };
        let Some(prisoner) = TheGameLogic::find_object_by_id(prisoner_id) else {
            return false;
        };

        let Ok(obj_guard) = obj.read() else {
            return false;
        };
        let Ok(prisoner_guard) = prisoner.read() else {
            return false;
        };

        Self::can_pick_up_prisoner(&obj_guard, &prisoner_guard, command_source)
    }
}
