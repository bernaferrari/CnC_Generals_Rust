// Attack previews use the receiving world's object registry throughout.
// Keep selection eligibility and priority identical for all three cursors.
impl ClientSelectionPort {
    fn best_selection_attack(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        evaluate: impl Fn(&crate::object::Object) -> crate::attack::CanAttackResult,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::CanAttackResult;

        let registry = self.stores.object_registry();
        let mut saw_invalid_shot = false;
        let mut saw_possible_after_moving = false;
        for selected_id in selection {
            let Some(selected_arc) = registry.get_object(*selected_id) else {
                continue;
            };
            let Ok(selected_guard) = selected_arc.read() else {
                continue;
            };
            if local_player.map(|player| selected_guard.get_controlling_player_id() == Some(player))
                != Some(true)
                || !selected_guard.is_able_to_attack()
            {
                continue;
            }

            match evaluate(&selected_guard) {
                CanAttackResult::Possible => return CanAttackResult::Possible,
                CanAttackResult::PossibleAfterMoving => saw_possible_after_moving = true,
                CanAttackResult::InvalidShot => saw_invalid_shot = true,
                CanAttackResult::NotPossible => {}
            }
        }

        if saw_possible_after_moving {
            CanAttackResult::PossibleAfterMoving
        } else if saw_invalid_shot {
            CanAttackResult::InvalidShot
        } else {
            CanAttackResult::NotPossible
        }
    }

    fn object_attack_preview(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
        evaluate: impl Fn(
            &crate::object::Object,
            &crate::object::Object,
        ) -> crate::attack::CanAttackResult,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::CanAttackResult;

        crate::system::engine_stores::with_world_services(&self.stores, || {
            let registry = self.stores.object_registry();
            let Some(target_arc) = registry.get_object(target_id) else {
                return CanAttackResult::NotPossible;
            };
            let Ok(target_guard) = target_arc.read() else {
                return CanAttackResult::NotPossible;
            };
            self.best_selection_attack(local_player, selection, |attacker| {
                evaluate(attacker, &target_guard)
            })
        })
    }

    /// C++ object-target attack evaluation for the current selection
    /// (`CommandXlat.cpp:1964-1991` dispatching to
    /// `InGameUI.cpp:4166-4245`, backed by `WeaponSet` eligibility), in exactly
    /// this world.
    ///
    /// This preserves the translator aggregation order: immediate `Possible`
    /// wins, otherwise `PossibleAfterMoving`, otherwise `InvalidShot`, then
    /// `NotPossible`. Missing or unreadable objects are skipped precisely as
    /// the compatibility translator skipped them, but no active-world registry
    /// is consulted for those misses.
    pub fn selection_attack_result(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> crate::attack::CanAttackResult {
        self.object_attack_preview(local_player, selection, target_id, |attacker, target| {
            attacker.get_able_to_attack_specific_object(
                crate::attack::AbleToAttackType::NewTarget,
                target,
                crate::ai::CommandSourceType::FromPlayer,
            )
        })
    }

    fn closest_spawn_slave_id_for_position(
        owner: &crate::object::Object,
        pos: &Coord3D,
    ) -> Option<ObjectID> {
        for module in owner.behavior_modules() {
            let closest = module.with_module(|module| {
                module
                    .get_spawn_control_interface()
                    .and_then(|spawn| spawn.closest_slave_id_for_position([pos.x, pos.y, pos.z]))
            });
            if closest.is_some() {
                return closest;
            }
        }
        None
    }

    fn closest_contained_rider_id_for_position(
        &self,
        owner: &crate::object::Object,
        pos: &Coord3D,
    ) -> Option<ObjectID> {
        let contain = owner.get_contain()?;
        let contain_guard = contain.lock().ok()?;
        let registry = self.stores.object_registry();
        let mut closest = None;
        let mut closest_dist_sq = f32::INFINITY;

        for rider_id in contain_guard.get_contained_objects().iter() {
            let Some(rider_arc) = registry.get_object(*rider_id) else {
                continue;
            };
            let Ok(rider_guard) = rider_arc.read() else {
                continue;
            };
            if rider_guard.is_effectively_dead() {
                continue;
            }
            let rider_pos = rider_guard.get_position();
            let dx = rider_pos.x - pos.x;
            let dy = rider_pos.y - pos.y;
            let dist_sq = dx * dx + dy * dy;
            if dist_sq < closest_dist_sq {
                closest_dist_sq = dist_sq;
                closest = Some(*rider_id);
            }
        }
        closest
    }

    /// C++ `canObjectForceAttack(..., victim, NULL)` object branch
    /// (`CommandXlat.cpp:152-190`) with spawn and closest-rider lookup confined
    /// to this exact object registry.
    fn force_attack_object_result_for_attacker(
        &self,
        attacker: &crate::object::Object,
        target: &crate::object::Object,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::{AbleToAttackType, CanAttackResult};

        let mut result = crate::action_manager::ActionManager::get_can_attack_object(
            attacker,
            target,
            crate::ai::CommandSourceType::FromPlayer,
            AbleToAttackType::NewTargetForced,
        );
        if !attacker.is_kind_of(KindOf::SpawnsAreTheWeapons) {
            return result;
        }

        let target_pos = target.get_position();
        if !matches!(
            result,
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        ) {
            if let Some(slave_id) = Self::closest_spawn_slave_id_for_position(attacker, target_pos)
            {
                if let Some(slave_arc) = self.stores.object_registry().get_object(slave_id) {
                    if let Ok(slave_guard) = slave_arc.read() {
                        result = slave_guard.get_able_to_attack_specific_object(
                            AbleToAttackType::NewTargetForced,
                            target,
                            crate::ai::CommandSourceType::FromPlayer,
                        );
                    }
                }
            }
        } else if let Some(rider_id) =
            self.closest_contained_rider_id_for_position(attacker, target_pos)
        {
            if let Some(rider_arc) = self.stores.object_registry().get_object(rider_id) {
                if let Ok(rider_guard) = rider_arc.read() {
                    let rider_result = rider_guard.get_able_to_attack_specific_object(
                        AbleToAttackType::NewTargetForced,
                        target,
                        crate::ai::CommandSourceType::FromPlayer,
                    );
                    if rider_result != CanAttackResult::NotPossible {
                        return rider_result;
                    }
                }
            }
        }
        result
    }

    /// Force-attack object evaluation for the current selection in exactly
    /// this world. This is the object-target half of C++ `canAnyForceAttack`
    /// (`CommandXlat.cpp:239-267`) using the object branch above.
    pub fn selection_force_attack_object_result(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        target_id: ObjectID,
    ) -> crate::attack::CanAttackResult {
        self.object_attack_preview(local_player, selection, target_id, |attacker, target| {
            self.force_attack_object_result_for_attacker(attacker, target)
        })
    }

    /// C++ `canObjectForceAttack(..., NULL, pos)` position branch
    /// (`CommandXlat.cpp:202-240`) evaluated with the legacy weapon/contain/spawn
    /// callbacks scoped to this exact world by the caller.
    fn force_attack_position_result_for_attacker(
        &self,
        attacker: &crate::object::Object,
        pos: &Coord3D,
    ) -> crate::attack::CanAttackResult {
        use crate::attack::{AbleToAttackType, CanAttackResult};

        let mut test_attacker = attacker.get_id();
        if attacker.is_kind_of(KindOf::Immobile) || attacker.is_kind_of(KindOf::SpawnsAreTheWeapons)
        {
            if let Some(slave_id) = Self::closest_spawn_slave_id_for_position(attacker, pos) {
                test_attacker = slave_id;
            } else {
                let result = attacker.get_able_to_use_weapon_against_position(
                    AbleToAttackType::NewTarget,
                    pos,
                    crate::ai::CommandSourceType::FromPlayer,
                );
                if result != CanAttackResult::Possible {
                    if let Some(rider_id) =
                        self.closest_contained_rider_id_for_position(attacker, pos)
                    {
                        test_attacker = rider_id;
                    }
                }
            }
        }

        if test_attacker == attacker.get_id() {
            return attacker.get_able_to_use_weapon_against_position(
                AbleToAttackType::NewTarget,
                pos,
                crate::ai::CommandSourceType::FromPlayer,
            );
        }

        self.stores
            .object_registry()
            .with_object(test_attacker, |test_object| {
                test_object.get_able_to_use_weapon_against_position(
                    AbleToAttackType::NewTarget,
                    pos,
                    crate::ai::CommandSourceType::FromPlayer,
                )
            })
            .unwrap_or(CanAttackResult::NotPossible)
    }

    /// Force-attack position evaluation for the current selection in exactly
    /// this world. The position half of C++ `canAnyForceAttack`
    /// (`CommandXlat.cpp:239-267`) still uses legacy weapon eligibility,
    /// containment, and slaver callbacks internally; this port synchronously
    /// scopes those callbacks to the owning world rather than letting them
    /// resolve whichever world is active at the UI boundary. Only the result
    /// enum crosses into GameClient.
    pub fn selection_force_attack_position_result(
        &self,
        local_player: Option<u32>,
        selection: &HashSet<ObjectID>,
        pos: &Coord3D,
    ) -> crate::attack::CanAttackResult {
        crate::system::engine_stores::with_world_services(&self.stores, || {
            self.best_selection_attack(local_player, selection, |attacker| {
                self.force_attack_position_result_for_attacker(attacker, pos)
            })
        })
    }
}
