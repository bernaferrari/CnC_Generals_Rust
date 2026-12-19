use super::TheActionManager;
use super::helpers::{
    appears_to_contain_friendlies, count_stealthed_contained, dual_world_registry_unavailable,
    get_special_power_ready_percent, is_object_shrouded_for_action,
};
use crate::ai::CommandSourceType;
use crate::common::{DisabledType, KindOf, ObjectID, ObjectStatusTypes, Relationship};
use crate::object::Object;
use crate::object::collide::{CollisionManager, world_collision_manager};
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::special_power_types::SpecialPowerType;
use std::sync::{Arc, RwLock};

impl TheActionManager {
    /// Can `obj` convert `object_to_convert` to a car bomb (C++ ActionManager::canConvertObjectToCarBomb).
    pub fn can_convert_object_to_car_bomb(
        obj: &Object,
        object_to_convert: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        // Wave 347: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }
        let collision_manager = world_collision_manager();
        Self::can_convert_object_to_car_bomb_with_services(
            obj,
            object_to_convert,
            command_source,
            &|id| OBJECT_REGISTRY.get_object(id),
            &collision_manager,
        )
    }

    /// Car-bomb validation against one receiving world's object identities and
    /// collide-module table. Empty owner rosters are authoritative.
    pub(crate) fn can_convert_object_to_car_bomb_in_world(
        obj: &Object,
        object_to_convert: &Object,
        command_source: CommandSourceType,
        world: &crate::system::engine_stores::WorldServices,
    ) -> bool {
        Self::can_convert_object_to_car_bomb_with_services(
            obj,
            object_to_convert,
            command_source,
            &|id| world.object_registry().get_object(id),
            &world.logic_managers().collision_manager,
        )
    }

    fn can_convert_object_to_car_bomb_with_services(
        obj: &Object,
        object_to_convert: &Object,
        command_source: CommandSourceType,
        lookup: &dyn Fn(ObjectID) -> Option<Arc<RwLock<Object>>>,
        collision_manager: &Arc<CollisionManager>,
    ) -> bool {
        if object_to_convert.is_effectively_dead() {
            return false;
        }

        if is_object_shrouded_for_action(obj, object_to_convert, command_source) {
            return false;
        }

        let Some(other_handle) = lookup(object_to_convert.get_id()) else {
            return false;
        };

        collision_manager
            .would_like_to_collide_with_matching(obj.get_id(), &other_handle, |module| {
                module.is_car_bomb_crate_collide()
            })
            .unwrap_or(false)
    }

    /// Can `obj` hijack `object_to_hijack` (C++ ActionManager::canHijackVehicle).
    pub fn can_hijack_vehicle(
        obj: &Object,
        object_to_hijack: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        // Wave 347: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }
        let collision_manager = world_collision_manager();
        Self::can_hijack_vehicle_with_services(
            obj,
            object_to_hijack,
            command_source,
            &|id| OBJECT_REGISTRY.get_object(id),
            &collision_manager,
        )
    }

    /// Hijack validation against one receiving world's object identities and
    /// collide-module table. Empty owner rosters are authoritative.
    pub(crate) fn can_hijack_vehicle_in_world(
        obj: &Object,
        object_to_hijack: &Object,
        command_source: CommandSourceType,
        world: &crate::system::engine_stores::WorldServices,
    ) -> bool {
        Self::can_hijack_vehicle_with_services(
            obj,
            object_to_hijack,
            command_source,
            &|id| world.object_registry().get_object(id),
            &world.logic_managers().collision_manager,
        )
    }

    fn can_hijack_vehicle_with_services(
        obj: &Object,
        object_to_hijack: &Object,
        command_source: CommandSourceType,
        lookup: &dyn Fn(ObjectID) -> Option<Arc<RwLock<Object>>>,
        collision_manager: &Arc<CollisionManager>,
    ) -> bool {
        if object_to_hijack.is_effectively_dead() {
            return false;
        }

        if is_object_shrouded_for_action(obj, object_to_hijack, command_source) {
            return false;
        }

        if obj.relationship_to(object_to_hijack) != Relationship::Enemies {
            return false;
        }

        if !object_to_hijack.is_kind_of(KindOf::Vehicle) {
            return false;
        }

        if object_to_hijack.is_kind_of(KindOf::Aircraft) {
            return false;
        }

        if object_to_hijack.is_kind_of(KindOf::Drone) {
            return false;
        }

        let Some(other_handle) = lookup(object_to_hijack.get_id()) else {
            return false;
        };

        collision_manager
            .would_like_to_collide_with_matching(obj.get_id(), &other_handle, |module| {
                module.is_hijacked_vehicle_crate_collide()
            })
            .unwrap_or(false)
    }

    /// Can `obj` sabotage `object_to_sabotage` (C++ ActionManager::canSabotageBuilding).
    pub fn can_sabotage_building(
        obj: &Object,
        object_to_sabotage: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        // Wave 347: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }
        let collision_manager = world_collision_manager();
        Self::can_sabotage_building_with_services(
            obj,
            object_to_sabotage,
            command_source,
            &|id| OBJECT_REGISTRY.get_object(id),
            &collision_manager,
        )
    }

    /// Sabotage validation against one receiving world's object identities and
    /// collide-module table. Empty owner rosters are authoritative.
    pub(crate) fn can_sabotage_building_in_world(
        obj: &Object,
        object_to_sabotage: &Object,
        command_source: CommandSourceType,
        world: &crate::system::engine_stores::WorldServices,
    ) -> bool {
        Self::can_sabotage_building_with_services(
            obj,
            object_to_sabotage,
            command_source,
            &|id| world.object_registry().get_object(id),
            &world.logic_managers().collision_manager,
        )
    }

    fn can_sabotage_building_with_services(
        obj: &Object,
        object_to_sabotage: &Object,
        command_source: CommandSourceType,
        lookup: &dyn Fn(ObjectID) -> Option<Arc<RwLock<Object>>>,
        collision_manager: &Arc<CollisionManager>,
    ) -> bool {
        if object_to_sabotage.is_effectively_dead() {
            return false;
        }

        if is_object_shrouded_for_action(obj, object_to_sabotage, command_source) {
            return false;
        }

        if obj.relationship_to(object_to_sabotage) != Relationship::Enemies {
            return false;
        }

        let Some(other_handle) = lookup(object_to_sabotage.get_id()) else {
            return false;
        };

        collision_manager
            .would_like_to_collide_with_matching(obj.get_id(), &other_handle, |module| {
                module.is_sabotage_building_crate_collide()
            })
            .unwrap_or(false)
    }

    /// Can `obj` make `object_to_make_defector` defect (C++ ActionManager::canMakeObjectDefector).
    pub fn can_make_object_defector(
        obj: &Object,
        object_to_make_defector: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        if obj.relationship_to(object_to_make_defector) != Relationship::Enemies {
            return false;
        }

        if object_to_make_defector.is_effectively_dead() {
            return false;
        }

        if is_object_shrouded_for_action(obj, object_to_make_defector, command_source) {
            return false;
        }

        true
    }

    /// Can `obj` capture `object_to_capture` (C++ ActionManager::canCaptureBuilding).
    pub fn can_capture_building(
        obj: &Object,
        object_to_capture: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        let has_capture = obj.has_special_power(SpecialPowerType::InfantryCaptureBuilding);
        let has_lotus = obj.has_special_power(SpecialPowerType::BlackLotusCaptureBuilding);
        if !has_capture && !has_lotus {
            return false;
        }

        if object_to_capture.is_kind_of(KindOf::ImmuneToCapture) {
            return false;
        }

        let power_type = if has_capture {
            SpecialPowerType::InfantryCaptureBuilding
        } else {
            SpecialPowerType::BlackLotusCaptureBuilding
        };
        let Some(percent_ready) = get_special_power_ready_percent(obj, power_type) else {
            return false;
        };
        if percent_ready < 1.0 {
            return false;
        }

        if object_to_capture.is_effectively_dead() {
            return false;
        }

        if !object_to_capture.is_kind_of(KindOf::Structure) {
            return false;
        }

        if object_to_capture.test_status(ObjectStatusTypes::UnderConstruction)
            || object_to_capture.test_status(ObjectStatusTypes::Sold)
        {
            return false;
        }

        if is_object_shrouded_for_action(obj, object_to_capture, command_source) {
            return false;
        }

        let relationship = obj.relationship_to(object_to_capture);
        if relationship != Relationship::Enemies
            && !(object_to_capture.is_kind_of(KindOf::Capturable)
                && relationship != Relationship::Allies)
        {
            return false;
        }

        if object_to_capture.test_status(ObjectStatusTypes::Stealthed)
            && !object_to_capture.test_status(ObjectStatusTypes::Detected)
            && !object_to_capture.test_status(ObjectStatusTypes::Disguised)
        {
            return false;
        }

        if let Some(contain) = object_to_capture.get_contain() {
            if let Ok(contain_guard) = contain.lock() {
                if contain_guard.is_garrisonable() {
                    let contain_count = contain_guard.get_contained_count();
                    let stealth_count = count_stealthed_contained(&*contain_guard);
                    let non_stealth = contain_count.saturating_sub(stealth_count);
                    if non_stealth > 0 {
                        return false;
                    }
                }
            }
        }

        if appears_to_contain_friendlies(obj, object_to_capture) {
            return false;
        }

        true
    }

    /// Can `obj` disable `object_to_hack` via hacking (C++ ActionManager::canDisableVehicleViaHacking).
    pub fn can_disable_vehicle_via_hacking(
        obj: &Object,
        object_to_hack: &Object,
        command_source: CommandSourceType,
        check_source_requirements: bool,
    ) -> bool {
        if check_source_requirements
            && !obj.has_special_power(SpecialPowerType::BlackLotusDisableVehicleHack)
        {
            return false;
        }

        if check_source_requirements {
            let Some(percent_ready) = get_special_power_ready_percent(
                obj,
                SpecialPowerType::BlackLotusDisableVehicleHack,
            ) else {
                return false;
            };
            if percent_ready < 1.0 {
                return false;
            }
        }

        if object_to_hack.is_effectively_dead() {
            return false;
        }

        if object_to_hack.is_kind_of(KindOf::Aircraft) || object_to_hack.is_airborne_target() {
            return false;
        }

        if is_object_shrouded_for_action(obj, object_to_hack, command_source) {
            return false;
        }

        if obj.relationship_to(object_to_hack) != Relationship::Enemies {
            return false;
        }

        if !object_to_hack.is_kind_of(KindOf::Vehicle) {
            return false;
        }

        if object_to_hack.test_status(ObjectStatusTypes::Stealthed)
            && !object_to_hack.test_status(ObjectStatusTypes::Detected)
            && !object_to_hack.test_status(ObjectStatusTypes::Disguised)
        {
            return false;
        }

        if appears_to_contain_friendlies(obj, object_to_hack) {
            return false;
        }

        true
    }

    /// Can `obj` steal cash from `object_to_hack` (C++ ActionManager::canStealCashViaHacking).
    pub fn can_steal_cash_via_hacking(
        obj: &Object,
        object_to_hack: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        if !obj.has_special_power(SpecialPowerType::BlackLotusStealCashHack) {
            return false;
        }

        let Some(percent_ready) =
            get_special_power_ready_percent(obj, SpecialPowerType::BlackLotusStealCashHack)
        else {
            return false;
        };
        if percent_ready < 1.0 {
            return false;
        }

        if object_to_hack.is_effectively_dead() {
            return false;
        }

        if object_to_hack.test_status(ObjectStatusTypes::UnderConstruction) {
            return false;
        }

        if is_object_shrouded_for_action(obj, object_to_hack, command_source) {
            return false;
        }

        if obj.relationship_to(object_to_hack) != Relationship::Enemies {
            return false;
        }

        if !object_to_hack.is_kind_of(KindOf::CashGenerator) {
            return false;
        }

        if object_to_hack.is_kind_of(KindOf::RebuildHole)
            || !object_to_hack.is_kind_of(KindOf::Capturable)
        {
            return false;
        }

        if object_to_hack.test_status(ObjectStatusTypes::Stealthed)
            && !object_to_hack.test_status(ObjectStatusTypes::Detected)
            && !object_to_hack.test_status(ObjectStatusTypes::Disguised)
        {
            return false;
        }

        if appears_to_contain_friendlies(obj, object_to_hack) {
            return false;
        }

        true
    }

    /// Can `obj` disable `object_to_hack` building (C++ ActionManager::canDisableBuildingViaHacking).
    pub fn can_disable_building_via_hacking(
        obj: &Object,
        object_to_hack: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        if !obj.has_special_power(SpecialPowerType::HackerDisableBuilding) {
            return false;
        }

        let Some(percent_ready) =
            get_special_power_ready_percent(obj, SpecialPowerType::HackerDisableBuilding)
        else {
            return false;
        };
        if percent_ready < 1.0 {
            return false;
        }

        if object_to_hack.is_effectively_dead() {
            return false;
        }

        if is_object_shrouded_for_action(obj, object_to_hack, command_source) {
            return false;
        }

        if obj.relationship_to(object_to_hack) != Relationship::Enemies {
            return false;
        }

        if !object_to_hack.is_kind_of(KindOf::Structure) {
            return false;
        }

        let capturable = object_to_hack.is_kind_of(KindOf::Capturable)
            && !object_to_hack.is_kind_of(KindOf::RebuildHole);
        let tech_exception = object_to_hack.is_kind_of(KindOf::FSTechnology)
            && !object_to_hack.is_kind_of(KindOf::ImmuneToCapture);

        if !(capturable || tech_exception) {
            return false;
        }

        if object_to_hack.is_kind_of(KindOf::RebuildHole)
            || object_to_hack.test_status(ObjectStatusTypes::UnderConstruction)
        {
            return false;
        }

        if object_to_hack.test_status(ObjectStatusTypes::Stealthed)
            && !object_to_hack.test_status(ObjectStatusTypes::Detected)
            && !object_to_hack.test_status(ObjectStatusTypes::Disguised)
        {
            return false;
        }

        if appears_to_contain_friendlies(obj, object_to_hack) {
            return false;
        }

        true
    }

    /// Can `obj` snipe `object_to_snipe` (C++ ActionManager::canSnipeVehicle).
    pub fn can_snipe_vehicle(
        obj: &Object,
        object_to_snipe: &Object,
        command_source: CommandSourceType,
    ) -> bool {
        if object_to_snipe.is_effectively_dead() {
            return false;
        }

        if is_object_shrouded_for_action(obj, object_to_snipe, command_source) {
            return false;
        }

        if obj.relationship_to(object_to_snipe) != Relationship::Enemies {
            return false;
        }

        if !object_to_snipe.is_kind_of(KindOf::Vehicle) {
            return false;
        }

        if object_to_snipe.is_kind_of(KindOf::Drone) {
            return false;
        }

        if object_to_snipe.is_airborne_target() {
            return false;
        }

        if object_to_snipe.is_disabled_by_type(DisabledType::DisabledUnmanned) {
            return false;
        }

        true
    }

    /// Can `obj` bribe `object_to_bribe` (C++ ActionManager::canBribeUnit).
    /// C++ always returns FALSE — the ability was never implemented.
    pub fn can_bribe_unit(
        _obj: &Object,
        _object_to_bribe: &Object,
        _command_source: CommandSourceType,
    ) -> bool {
        false
    }

    /// Can `obj` cut power to `building` (C++ ActionManager::canCutBuildingPower).
    /// C++ always returns FALSE — the ability was never implemented.
    pub fn can_cut_building_power(
        _obj: &Object,
        _building: &Object,
        _command_source: CommandSourceType,
    ) -> bool {
        false
    }
}
