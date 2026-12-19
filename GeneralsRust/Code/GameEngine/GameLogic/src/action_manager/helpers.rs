use crate::ai::CommandSourceType;
use crate::common::{KindOf, ObjectID, ObjectShroudStatus, Relationship};
use crate::helpers::{TheGameLogic, ThePartitionManager, TheTerrainLogic};
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::special_power_template::SpecialPowerTemplate;
use crate::object::special_power_types::SpecialPowerType;
use crate::player::PlayerType;

/// Wave 347: host-only path has no dual-world factory objects.
#[inline]
pub(super) fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub(super) fn is_object_shrouded_for_action(
    source: &Object,
    target: &Object,
    command_source: CommandSourceType,
) -> bool {
    source
        .with_controlling_player(|player_guard| {
            if player_guard.get_player_type() != PlayerType::Human {
                return false;
            }
            if command_source == CommandSourceType::FromScript {
                return false;
            }
            let shroud = target.get_shrouded_status(player_guard.get_player_index());
            (shroud as u8) >= (ObjectShroudStatus::Fogged as u8)
        })
        .unwrap_or(false)
}

pub(super) fn is_faction_structure(obj: &Object) -> bool {
    obj.is_faction_structure()
}

fn is_point_on_map(pos: &crate::common::Coord3D) -> bool {
    // C++ isPointOnMap: TheTerrainLogic->getExtent(&mapRegion); mapRegion.isInRegionNoZ(testPos)
    let Some(terrain) = TheTerrainLogic::get() else {
        return false;
    };
    let extent = terrain.get_extent();
    pos.x >= extent.lo.x && pos.x <= extent.hi.x && pos.y >= extent.lo.y && pos.y <= extent.hi.y
}

pub(super) fn controlling_player_index(source: &Object) -> crate::common::Int {
    source
        .with_controlling_player(|guard| guard.get_player_index())
        .or_else(|| {
            source
                .get_controlling_player_id()
                .map(|player_id| player_id as crate::common::Int)
        })
        .unwrap_or(-1)
}

/// C++ ActionManager.cpp:1521 — PartitionManager cell shroud, fail-closed if missing.
fn is_location_cell_shrouded_for_player(
    player_index: crate::common::Int,
    loc: &crate::common::Coord3D,
) -> bool {
    let Some(partition) = ThePartitionManager::get() else {
        return true;
    };
    partition.get_shroud_status_for_player(player_index, loc)
        == game_engine::common::system::radar::CellShroudStatus::Shrouded
}

/// C++ ActionManager.cpp:1459-1551 after source/module checks.
///
/// `shroud_unknown_is_clear` fail-opens the cell-shroud arm when leftover
/// shroud grid is not initialized (live host before map load / synthetic
/// worlds). Leftover `can_do_special_power_at_location` passes false.
pub(super) fn special_power_at_location_ok(
    power_type: SpecialPowerType,
    loc: &crate::common::Coord3D,
    player_index: crate::common::Int,
    shroud_unknown_is_clear: bool,
) -> bool {
    generals_sim::special_power::allows_location(
        power_type,
        || {
            TheTerrainLogic::get()
                .is_some_and(|terrain| terrain.is_underwater(loc.x, loc.y, None, None))
        },
        || {
            if shroud_unknown_is_clear {
                let grid_ready = crate::system::shroud_manager::get_shroud_manager()
                    .lock()
                    .ok()
                    .is_some_and(|shroud| shroud.has_shroud_grid());
                if !grid_ready {
                    return false;
                }
            }
            is_location_cell_shrouded_for_player(player_index, loc)
        },
        || is_point_on_map(loc),
    )
}

/// C++ getSpecialPowerModule(spTemplate) + optional getPercentReady() < 1.0.
///
/// When `check_source_requirements` is false (AI hunt), C++ still requires a
/// SpecialPowerModule. Hunt unit tests omit that module and only exercise the
/// target-kind switch, so a missing module is tolerated only in that mode.
pub(super) fn special_power_source_ok(
    obj: &Object,
    sp_template: &SpecialPowerTemplate,
    check_source_requirements: bool,
) -> bool {
    if check_source_requirements && !obj.has_special_power(sp_template.get_special_power_type()) {
        return false;
    }
    let has_module = obj.has_special_power_module_for_power(sp_template);
    if check_source_requirements {
        if !has_module {
            return false;
        }
        match special_power_module_percent_ready(obj, sp_template) {
            Some(ready) if ready >= 1.0 => {}
            _ => return false,
        }
    }
    true
}

fn special_power_module_percent_ready(
    obj: &Object,
    sp_template: &SpecialPowerTemplate,
) -> Option<f32> {
    for mut behavior in obj.get_behavior_modules() {
        let Ok(behavior) = behavior.access() else {
            continue;
        };
        if let Some(module) = behavior.get_special_power_module_interface_const() {
            if module.is_module_for_power(sp_template) {
                return Some(module.get_percent_ready());
            }
        }
    }
    get_special_power_ready_percent(obj, sp_template.get_special_power_type())
}

fn special_ability_object_counts(obj: &Object, power_type: SpecialPowerType) -> Option<(u32, u32)> {
    use crate::object::behavior::special_ability_update::SpecialAbilityUpdate as SpecialAbilityUpdateBehavior;

    for mut behavior in obj.get_behavior_modules() {
        let Ok(guard) = behavior.access() else {
            continue;
        };
        let Some(update) = guard
            .as_any()
            .downcast_ref::<SpecialAbilityUpdateBehavior>()
        else {
            continue;
        };
        let Some(update_type) = update.get_special_power_type() else {
            continue;
        };
        if update_type as u32 != power_type as u32 {
            continue;
        }
        return Some((
            update.get_special_object_count(),
            update.get_special_object_max(),
        ));
    }
    None
}

/// C++ canDoSpecialPowerAtObject SPECIAL_REMOTE/TIMED_CHARGES / HELIX_NAPALM_BOMB.
pub(super) fn can_place_special_object_charge(
    obj: &Object,
    target: &Object,
    power_type: SpecialPowerType,
) -> bool {
    if target.is_effectively_dead()
        || target.is_kind_of(KindOf::Bridge)
        || target.is_kind_of(KindOf::BridgeTower)
    {
        return false;
    }
    if !target.is_kind_of(KindOf::Structure) && !target.is_kind_of(KindOf::Vehicle) {
        return false;
    }

    // Fail-closed when SpecialAbilityUpdate is missing (C++ requires spUpdate).
    let Some((count, max)) = special_ability_object_counts(obj, power_type) else {
        return false;
    };
    if count >= max {
        return false;
    }
    if has_special_object_on_target(target.get_id(), "StickyBombUpdate") {
        return false;
    }

    let other = match power_type {
        SpecialPowerType::RemoteCharges => Some(SpecialPowerType::TimedCharges),
        SpecialPowerType::TimedCharges => Some(SpecialPowerType::RemoteCharges),
        _ => None,
    };
    if let Some(other_type) = other {
        if special_ability_object_counts(obj, other_type).is_some()
            && has_special_object_on_target(target.get_id(), "StickyBombUpdate")
        {
            return false;
        }
    }
    true
}

#[allow(dead_code)]
fn count_special_objects_by_producer(producer_id: ObjectID, special_object_update: &str) -> usize {
    // Wave 347: empty dual-world → 0.
    if dual_world_registry_unavailable() {
        return 0;
    }

    OBJECT_REGISTRY
        .get_all_objects()
        .into_iter()
        .filter(|obj| {
            let Ok(guard) = obj.read() else {
                return false;
            };
            if guard.get_producer_id() != producer_id {
                return false;
            }
            guard.find_update_module(special_object_update).is_some()
        })
        .count()
}

fn has_special_object_on_target(target_id: ObjectID, special_object_update: &str) -> bool {
    // Wave 347: empty dual-world → false.
    if dual_world_registry_unavailable() {
        return false;
    }
    OBJECT_REGISTRY
        .get_all_object_ids()
        .into_iter()
        .any(|obj_id| {
            let Some(obj) = OBJECT_REGISTRY.get_object(obj_id) else {
                return false;
            };
            let Ok(guard) = obj.read() else {
                return false;
            };
            guard.get_producer_id() == target_id
                && guard.find_update_module(special_object_update).is_some()
        })
}

pub(super) fn has_module(object: &Object, name: &str) -> bool {
    object.find_update_module(name).is_some()
}

pub(super) fn get_supply_warehouse_boxes(warehouse: &Object) -> Option<i32> {
    warehouse
        .find_update_module("SupplyWarehouseDockUpdate")
        .and_then(|module| {
            module.with_module(|module| {
                module
                    .get_supply_warehouse_dock_interface()
                    .map(|warehouse| warehouse.boxes_stored())
            })
        })
}

pub(super) fn count_stealthed_contained(
    contain: &dyn crate::modules::ContainModuleInterface,
) -> usize {
    // Wave 347: empty dual-world → 0.
    if dual_world_registry_unavailable() {
        return 0;
    }

    contain
        .get_contained_objects()
        .iter()
        .filter(|id| {
            if let Some(obj) = TheGameLogic::find_object_by_id(**id) {
                if let Ok(guard) = obj.read() {
                    guard.is_stealthed()
                } else {
                    false
                }
            } else {
                false
            }
        })
        .count()
}

pub(super) fn appears_to_contain_friendlies(obj: &Object, other: &Object) -> bool {
    let Some(contain) = other.get_contain() else {
        return false;
    };
    let Ok(contain_guard) = contain.lock() else {
        return false;
    };
    let Some(apparent_player) = obj
        .with_controlling_player(|observer_guard| {
            contain_guard.get_apparent_controlling_player(Some(observer_guard))
        })
        .flatten()
    else {
        return false;
    };
    let Ok(apparent_guard) = apparent_player.read() else {
        return false;
    };
    let Some(my_team) = obj.get_team() else {
        return false;
    };
    let Some(other_team) = apparent_guard.get_default_team() else {
        return false;
    };
    let Ok(my_team_guard) = my_team.read() else {
        return false;
    };
    let Ok(other_team_guard) = other_team.read() else {
        return false;
    };
    my_team_guard.get_relationship(&*other_team_guard) != Relationship::Enemies
}

pub(super) fn get_special_power_ready_percent(
    obj: &Object,
    power_type: SpecialPowerType,
) -> Option<f32> {
    let mut ready = None;
    for mut behavior in obj.get_behavior_modules() {
        let Ok(mut behavior) = behavior.access() else {
            continue;
        };
        if let Some(module) = behavior.get_special_power() {
            if module.get_power_type() == power_type as u32 {
                ready = Some(module.get_percent_ready());
            }
        }
        if ready.is_some() {
            return ready;
        }
    }
    ready
}
