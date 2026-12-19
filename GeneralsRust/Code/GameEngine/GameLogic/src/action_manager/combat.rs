use super::TheActionManager;
use crate::ai::CommandSourceType;
use crate::attack::{ATTACKRESULT_NOT_POSSIBLE, AbleToAttackType, CanAttackResult};
use crate::common::{KindOf, ObjectID};
use crate::helpers::TheGameLogic;
use crate::object::Object;
use crate::weapon::{DamageType, WeaponSlotType};
use std::sync::{Arc, RwLock};

impl TheActionManager {
    /// Can `obj` fire weapon in slot at location (C++ ActionManager::canFireWeaponAtLocation).
    pub fn can_fire_weapon_at_location(
        obj: &Object,
        _loc: &crate::common::Coord3D,
        _command_source: CommandSourceType,
        slot: WeaponSlotType,
        _object_in_way: Option<&Object>,
    ) -> bool {
        obj.get_weapon_in_weapon_slot(slot).is_some()
    }

    /// Can `obj` fire weapon in slot at target (C++ ActionManager::canFireWeaponAtObject).
    pub fn can_fire_weapon_at_object(
        obj: &Object,
        target: &Object,
        command_source: CommandSourceType,
        slot: WeaponSlotType,
    ) -> bool {
        let Some(weapon) = obj.get_weapon_in_weapon_slot(slot) else {
            return false;
        };

        // C++ ActionManager.cpp:1944-1958 — DAMAGE_KILLPILOT uses the slot-specific
        // getAbleToAttackSpecificObject overload.
        let sniper = weapon.get_damage_type() == DamageType::KillPilot;
        if sniper && !Self::can_snipe_vehicle(obj, target, command_source) {
            return false;
        }

        let result = if sniper {
            obj.weapon_set.get_able_to_attack_specific_object(
                AbleToAttackType::NewTarget,
                obj.get_id(),
                target.get_id(),
                command_source,
                Some(slot),
            )
        } else {
            obj.get_able_to_attack_specific_object(
                AbleToAttackType::NewTarget,
                target,
                command_source,
            )
        };

        matches!(
            result,
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        ) && weapon.estimate_weapon_damage(obj.get_id(), Some(target.get_id()), None) != 0.0
    }

    /// Can `obj` fire weapon in slot (C++ ActionManager::canFireWeapon).
    pub fn can_fire_weapon(
        obj: &Object,
        slot: WeaponSlotType,
        _command_source: CommandSourceType,
    ) -> bool {
        obj.get_weapon_in_weapon_slot(slot).is_some()
    }

    /// Can `obj` attack `object_to_attack` (C++ ActionManager::getCanAttackObject).
    pub fn get_can_attack_object(
        obj: &Object,
        object_to_attack: &Object,
        command_source: CommandSourceType,
        attack_type: AbleToAttackType,
    ) -> CanAttackResult {
        Self::get_can_attack_object_inner(
            obj,
            object_to_attack,
            command_source,
            attack_type,
            None,
            || Ok(obj.is_able_to_attack()),
        )
        .expect("standalone attack eligibility is infallible")
    }
    pub(crate) fn get_can_attack_object_with_world(
        obj: &Object,
        object_to_attack: &Object,
        command_source: CommandSourceType,
        attack_type: AbleToAttackType,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<CanAttackResult, String> {
        if obj.get_spawn_behavior_interface_public().is_some() {
            return Err("supplied attack eligibility does not admit spawn callbacks".into());
        }
        Self::get_can_attack_object_inner(
            obj,
            object_to_attack,
            command_source,
            attack_type,
            Some(world),
            || obj.is_able_to_attack_with_world(world),
        )
    }
    pub(super) fn get_can_attack_object_inner(
        obj: &Object,
        object_to_attack: &Object,
        command_source: CommandSourceType,
        attack_type: AbleToAttackType,
        world: Option<&dyn crate::modules::ai_world::AiWorld>,
        ability: impl FnOnce() -> Result<bool, String>,
    ) -> Result<CanAttackResult, String> {
        if obj.is_effectively_dead()
            || object_to_attack.is_effectively_dead()
            || obj.get_id() == object_to_attack.get_id()
        {
            return Ok(ATTACKRESULT_NOT_POSSIBLE);
        }

        if !ability()? {
            return Ok(ATTACKRESULT_NOT_POSSIBLE);
        }

        let result = match world {
            Some(world) => obj.get_able_to_attack_specific_object_with_world(
                attack_type,
                object_to_attack,
                command_source,
                world,
            )?,
            None => obj.get_able_to_attack_specific_object_for_objects(
                attack_type,
                object_to_attack,
                command_source,
            ),
        };
        if result != ATTACKRESULT_NOT_POSSIBLE {
            // C++ checks every slot for any nonzero mask, including empty slots.
            if command_source == CommandSourceType::FromPlayer
                && ![
                    WeaponSlotType::Primary,
                    WeaponSlotType::Secondary,
                    WeaponSlotType::Tertiary,
                ]
                .into_iter()
                .any(|slot| obj.get_weapon_in_weapon_slot_command_source_mask(slot) != 0)
            {
                return Ok(ATTACKRESULT_NOT_POSSIBLE);
            }

            if result == CanAttackResult::InvalidShot && obj.is_kind_of(KindOf::Dozer) {
                if let Some((weapon, _)) = obj.get_current_weapon() {
                    if weapon.get_damage_type() == DamageType::Disarm {
                        return Ok(ATTACKRESULT_NOT_POSSIBLE);
                    }
                }
            }

            return Ok(result);
        }

        // C++ ActionManager.cpp:755-771: the first spawn interface evaluates
        // only getClosestSlave(target position), not any slave.
        // C++ ActionManager.cpp:772-785: with no spawn interface (Firebase
        // garrison), fall back to contain->getClosestRider(target position).
        if obj.is_kind_of(KindOf::SpawnsAreTheWeapons) {
            let mut has_spawn_interface = false;
            for mut behavior in obj.get_behavior_modules() {
                let Ok(mut behavior) = behavior.access() else {
                    continue;
                };
                if let Some(spawn_behavior) = behavior.get_spawn_behavior_full_interface() {
                    has_spawn_interface = true;
                    let slave = spawn_behavior.get_closest_slave(object_to_attack.get_position());
                    drop(behavior);
                    if let Some(slave) = slave {
                        let result = slave.read().map_or(ATTACKRESULT_NOT_POSSIBLE, |slave| {
                            slave.get_able_to_attack_specific_object(
                                attack_type,
                                object_to_attack,
                                command_source,
                            )
                        });
                        if result != ATTACKRESULT_NOT_POSSIBLE {
                            return Ok(result);
                        }
                    }
                    break;
                }
            }
            if !has_spawn_interface {
                if let Some(rider) = closest_rider(obj, object_to_attack.get_position()) {
                    let result = rider.read().map_or(ATTACKRESULT_NOT_POSSIBLE, |rider| {
                        rider.get_able_to_attack_specific_object(
                            attack_type,
                            object_to_attack,
                            command_source,
                        )
                    });
                    if result != ATTACKRESULT_NOT_POSSIBLE {
                        return Ok(result);
                    }
                }
            }
        }

        Ok(ATTACKRESULT_NOT_POSSIBLE)
    }
}

/// C++ `OpenContain::getClosestRider` (OpenContain.cpp:562-584): nearest
/// contained rider by 2D center distance; first rider wins ties.
fn closest_rider(obj: &Object, pos: &crate::common::Coord3D) -> Option<Arc<RwLock<Object>>> {
    let contain = obj.get_contain()?;
    let ids: Vec<ObjectID> = contain.lock().ok()?.get_contained_objects().to_vec();
    let mut closest: Option<(Arc<RwLock<Object>>, f32)> = None;
    for id in ids {
        let Some(rider) = TheGameLogic::find_object_by_id(id) else {
            continue;
        };
        let Some(distance) = rider.read().ok().map(|r| {
            let p = r.get_position();
            let (dx, dy) = (p.x - pos.x, p.y - pos.y);
            dx * dx + dy * dy
        }) else {
            continue;
        };
        if closest.as_ref().is_none_or(|(_, best)| *best > distance) {
            closest = Some((rider, distance));
        }
    }
    closest.map(|(rider, _)| rider)
}
