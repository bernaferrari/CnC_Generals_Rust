use super::helpers::{
    count_stealthed_contained, dual_world_registry_unavailable, is_faction_structure,
    is_object_shrouded_for_action,
};
use super::{CanEnterType, TheActionManager};
use crate::ai::CommandSourceType;
use crate::common::{DisabledType, KindOf, ObjectID, ObjectStatusTypes, Relationship};
use crate::helpers::TheGameLogic;
use crate::object::Object;
use crate::object::collide::world_collision_manager;
use crate::object::registry::OBJECT_REGISTRY;
use std::sync::{Arc, RwLock};

impl TheActionManager {
    /// Can `obj` enter `object_to_enter` (C++ ActionManager::canEnterObject).
    pub fn can_enter_object(
        obj: &Object,
        object_to_enter: &Object,
        command_source: CommandSourceType,
        mode: CanEnterType,
    ) -> bool {
        // Wave 347: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        Self::can_enter_object_with_lookup(obj, object_to_enter, command_source, mode, &|id| {
            OBJECT_REGISTRY.get_object(id)
        })
    }

    /// Admission through the driving factory's exact object identities.
    pub fn can_enter_object_with_lookup(
        obj: &Object,
        object_to_enter: &Object,
        command_source: CommandSourceType,
        mode: CanEnterType,
        lookup: &dyn Fn(ObjectID) -> Option<Arc<RwLock<Object>>>,
    ) -> bool {
        Self::can_enter_object_with_services(
            obj,
            object_to_enter,
            command_source,
            mode,
            lookup,
            &is_object_shrouded_for_action,
            &|source, target| {
                TheGameLogic::find_object_by_id(target.get_id()).is_some_and(|other| {
                    world_collision_manager()
                        .would_like_to_collide_with(source.get_id(), &other)
                        .unwrap_or(false)
                })
            },
            &|contain, passenger, owner, capacity| {
                contain.is_valid_container_for_with_owner(passenger, owner, capacity)
            },
        )
    }

    /// Admission evaluated entirely against one receiving world's roster and
    /// collide-module table. The ownerless compatibility entry points above
    /// retain their published-world fallback; this exact path never does.
    pub(crate) fn can_enter_object_in_world(
        obj: &Object,
        object_to_enter: &Object,
        command_source: CommandSourceType,
        mode: CanEnterType,
        world: &crate::system::engine_stores::WorldServices,
    ) -> bool {
        Self::can_enter_object_with_services(
            obj,
            object_to_enter,
            command_source,
            mode,
            &|id| world.object_registry().get_object(id),
            &is_object_shrouded_for_action,
            &|source, target| {
                world
                    .object_registry()
                    .get_object(target.get_id())
                    .is_some_and(|other| {
                        world
                            .logic_managers()
                            .collision_manager
                            .would_like_to_collide_with(source.get_id(), &other)
                            .unwrap_or(false)
                    })
            },
            &|contain, passenger, owner, capacity| {
                contain.is_valid_container_for_with_owner(passenger, owner, capacity)
            },
        )
    }

    /// The original predicate with store-selected observation services.
    pub fn can_enter_object_with_services(
        obj: &Object,
        object_to_enter: &Object,
        command_source: CommandSourceType,
        mode: CanEnterType,
        lookup: &dyn Fn(ObjectID) -> Option<Arc<RwLock<Object>>>,
        shrouded: &dyn Fn(&Object, &Object, CommandSourceType) -> bool,
        wants_collision: &dyn Fn(&Object, &Object) -> bool,
        valid_container: &dyn Fn(
            &dyn crate::modules::ContainModuleInterface,
            &Object,
            &Object,
            bool,
        ) -> bool,
    ) -> bool {
        if obj.get_id() == object_to_enter.get_id() {
            return false;
        }

        if object_to_enter.is_effectively_dead() {
            return false;
        }

        if shrouded(obj, object_to_enter, command_source) {
            return false;
        }

        if obj.test_status(ObjectStatusTypes::UnderConstruction)
            || object_to_enter.test_status(ObjectStatusTypes::UnderConstruction)
        {
            return false;
        }

        if object_to_enter.test_status(ObjectStatusTypes::Sold) {
            return false;
        }

        if object_to_enter.is_disabled_by_type(DisabledType::DisabledSubdued) {
            return false;
        }

        if obj.is_kind_of(KindOf::IgnoredInGui)
            || obj.is_kind_of(KindOf::MobNexus)
            || object_to_enter.is_kind_of(KindOf::IgnoredInGui)
        {
            return false;
        }

        if obj.is_kind_of(KindOf::Structure) || obj.is_kind_of(KindOf::Immobile) {
            return false;
        }

        if obj.is_kind_of(KindOf::Infantry)
            && object_to_enter.is_disabled_by_type(DisabledType::DisabledUnmanned)
            && !obj.is_kind_of(KindOf::RejectUnmanned)
        {
            // C++ ActionManager.cpp:553-560: RejectUnmanned suppresses this
            // pilot shortcut; ordinary containment admission still follows.
            return true;
        }

        if obj.is_kind_of(KindOf::Aircraft) && object_to_enter.is_kind_of(KindOf::FSAirfield) {
            if obj.test_status(ObjectStatusTypes::DeckHeightOffset)
                && obj.get_carrier_deck_height() >= obj.get_position().z
            {
                return false;
            }

            if !obj.is_above_terrain() {
                return false;
            }

            if obj.get_controlling_player_id() == object_to_enter.get_controlling_player_id() {
                if let Some(result) = object_to_enter.with_parking_place_behavior(|parking| {
                    if parking.has_reserved_space(obj.get_id()) {
                        return true;
                    }
                    parking.should_reserve_door_when_queued(obj.get_template().as_ref())
                        && parking.has_available_space_for(obj.get_template().as_ref())
                }) {
                    if result {
                        return true;
                    }
                }
            }
            return false;
        }

        if wants_collision(obj, object_to_enter) {
            return true;
        }

        #[cfg(feature = "allow_surrender")]
        {
            if object_to_enter.is_kind_of(KindOf::Prison) {
                return false;
            }
            if object_to_enter.is_kind_of(KindOf::PowTruck) {
                return false;
            }
        }

        let Some(contain) = object_to_enter.get_contain() else {
            return false;
        };
        let admission_target = match contain.lock() {
            Ok(module) => module.admission_target(),
            Err(_) => return false,
        };
        let child = match admission_target {
            crate::modules::ContainAdmissionTarget::LiteralOwner => None,
            crate::modules::ContainAdmissionTarget::ActiveFirstChild(id) => {
                if id == object_to_enter.get_id() || id == obj.get_id() {
                    return false;
                }
                lookup(id)
            }
        };
        let child_owner = match child.as_ref() {
            Some(child) => match child.read() {
                Ok(child) => {
                    if child.get_contained_by() != Some(object_to_enter.get_id()) {
                        return false;
                    }
                    Some(child)
                }
                Err(_) => return false,
            },
            None => None,
        };
        let redirected = child_owner.as_ref().and_then(|child| child.get_contain());
        let (admission_owner, contain) = match (child_owner.as_deref(), redirected) {
            (Some(child), Some(redirected_contain)) => (child, redirected_contain),
            _ => (object_to_enter, contain),
        };
        let Ok(contain_guard) = contain.lock() else {
            return false;
        };

        if contain_guard.is_heal_contain() {
            let Some(body) = obj.get_body_module() else {
                return false;
            };
            let Ok(body_guard) = body.lock() else {
                return false;
            };
            if body_guard.get_health() >= body_guard.get_max_health() {
                return false;
            }
        }

        if mode == CanEnterType::CombatDropInto {
            if is_faction_structure(object_to_enter) {
                return false;
            }
        } else {
            let mut check_capacity = mode == CanEnterType::CheckCapacity;
            let contain_count = contain_guard.get_contained_count();
            let stealth_count = count_stealthed_contained(&*contain_guard);
            let non_stealth = contain_count.saturating_sub(stealth_count);

            if object_to_enter.get_controlling_player_id() != obj.get_controlling_player_id() {
                if non_stealth > 0 {
                    return false;
                }

                if is_faction_structure(object_to_enter) {
                    return false;
                }

                if stealth_count > 0 && non_stealth == 0 {
                    check_capacity = false;
                }
            }

            if check_capacity && obj.get_transport_slot_count() == 0 {
                return false;
            }

            if !valid_container(&*contain_guard, obj, admission_owner, check_capacity) {
                return false;
            }
        }

        true
    }

    /// Can `obj` garrison `target` (C++ ActionManager::canGarrison).
    pub fn can_garrison(obj: &Object, target: &Object, _command_source: CommandSourceType) -> bool {
        if !obj.is_kind_of(KindOf::Infantry) || obj.is_kind_of(KindOf::NoGarrison) {
            return false;
        }

        if !target.is_kind_of(KindOf::Structure) {
            return false;
        }

        if obj.get_contain().is_none() {
            return false;
        }

        let Some(contain) = target.get_contain() else {
            return false;
        };
        let Ok(contain_guard) = contain.lock() else {
            return false;
        };
        if !contain_guard.is_garrisonable() {
            return false;
        }

        if obj.get_controlling_player_id() == target.get_controlling_player_id() {
            return contain_guard.is_valid_container_for(obj, true);
        }

        // C++ ActionManager.cpp:2016 — player->getRelationship(target->getTeam()) == NEUTRAL
        // The team guard stays inside this closure: it borrows the locally
        // owned team handle and cannot escape it.
        let neutral_to_target = obj.with_controlling_player(|player_guard| {
            target
                .get_team()
                .is_some_and(|target_team| match target_team.read() {
                    Ok(target_team_guard) => {
                        player_guard.get_relationship_with_team(&target_team_guard)
                            == Relationship::Neutral
                    }
                    Err(_) => false,
                })
        });
        if neutral_to_target.unwrap_or(false) {
            return contain_guard.get_contained_count() == 0
                && contain_guard.is_valid_container_for(obj, true);
        }

        false
    }

    /// Can `player` garrison `target` (C++ ActionManager::canPlayerGarrison).
    pub fn can_player_garrison(
        player: &crate::player::Player,
        target: &Object,
        _command_source: CommandSourceType,
    ) -> bool {
        if target.is_effectively_dead() {
            return false;
        }

        if !target.is_kind_of(KindOf::Structure) {
            return false;
        }

        let Some(contain) = target.get_contain() else {
            return false;
        };
        let Ok(contain_guard) = contain.lock() else {
            return false;
        };
        if !contain_guard.is_garrisonable() {
            return false;
        }

        let same_player = target
            .with_controlling_player(|target_guard| std::ptr::eq(player, target_guard))
            .unwrap_or(false);
        if same_player {
            return true;
        }

        // The team guard stays inside this closure: it borrows the locally
        // owned team handle and cannot escape it.
        let neutral_to_target = target.with_controlling_player(|target_guard| {
            target_guard
                .get_default_team()
                .is_some_and(|target_team| match target_team.read() {
                    Ok(target_team_guard) => {
                        player.get_relationship_with_team(&target_team_guard)
                            == Relationship::Neutral
                    }
                    Err(_) => false,
                })
        });
        if neutral_to_target.unwrap_or(false) {
            return contain_guard.get_contained_count() == 0;
        }

        false
    }
}
