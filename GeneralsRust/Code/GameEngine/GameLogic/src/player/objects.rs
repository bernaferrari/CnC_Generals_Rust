use super::*;

impl Player {
    /// Check if player has any objects at all.
    /// C++ Reference: Player::hasAnyObjects()
    pub fn has_any_objects(&self) -> Bool {
        if crate::object::registry::OBJECT_REGISTRY.is_empty() {
            return false;
        }
        for &object_id in &self.owned_objects {
            if crate::object::registry::OBJECT_REGISTRY
                .with_object(object_id, |object_guard| {
                    if object_guard.is_effectively_dead() || object_guard.is_destroyed() {
                        return false;
                    }
                    if object_guard.is_kind_of(KindOf::Projectile)
                        || object_guard.is_kind_of(KindOf::Inert)
                        || object_guard.is_kind_of(KindOf::Mine)
                    {
                        return false;
                    }
                    true
                })
                .unwrap_or(false)
            {
                return true;
            }
        }
        false
    }

    /// Check if player has any units (non-structure objects)
    /// C++ Reference: Player::hasAnyUnits() - checks for non-structure units
    pub fn has_any_units(&self) -> Bool {
        if crate::object::registry::OBJECT_REGISTRY.is_empty() {
            return false;
        }
        for &object_id in &self.owned_objects {
            if crate::object::registry::OBJECT_REGISTRY
                .with_object(object_id, |object_guard| {
                    if object_guard.is_effectively_dead() || object_guard.is_destroyed() {
                        return false;
                    }
                    if object_guard.is_kind_of(KindOf::Structure)
                        || object_guard.is_kind_of(KindOf::Projectile)
                        || object_guard.is_kind_of(KindOf::Mine)
                    {
                        return false;
                    }
                    true
                })
                .unwrap_or(false)
            {
                return true;
            }
        }
        false
    }

    /// Check if player has any buildings that count for victory.
    /// C++ Reference: Player::hasAnyBuildings(KINDOF_MP_COUNT_FOR_VICTORY)
    pub fn has_any_buildings_counts_for_victory(&self) -> Bool {
        let obj_manager = get_object_manager();
        if let Ok(manager) = obj_manager.read() {
            let object_ids = manager.get_objects_owned_by_player(self.player_index as UnsignedInt);
            for obj_id in object_ids {
                if let Some(obj_arc) = manager.get_object(obj_id) {
                    let base_arc = obj_arc.read().ok().map(|g| g.base());
                    if let Some(base_arc) = base_arc {
                        if let Ok(base_obj) = base_arc.read() {
                            if base_obj.is_kind_of(KindOf::Structure)
                                && base_obj.is_kind_of(KindOf::CountsForVictory)
                            {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        false
    }

    /// Check if player has any build facilities (structures that can produce units)
    /// C++ Reference: Player::hasAnyBuildFacility() - checks for buildings with production capability
    pub fn has_any_build_facility(&self) -> Bool {
        if crate::object::registry::OBJECT_REGISTRY.is_empty() {
            return false;
        }
        for &object_id in &self.owned_objects {
            if crate::object::registry::OBJECT_REGISTRY
                .with_object(object_id, |object_guard| {
                    object_guard.get_template().is_build_facility()
                })
                .unwrap_or(false)
            {
                return true;
            }
        }
        false
    }

    /// Called when a unit is created by this player
    /// Matches C++ Player::onUnitCreated
    /// ID-first unit/structure creation notification.
    pub fn on_unit_created_id(&mut self, _producer_id: ObjectID, unit_id: ObjectID) {
        // Wave 268: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        let score_keeper = &mut self.score_keeper;
        let academy_stats = &mut self.academy_stats;
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object(unit_id, |unit_guard| {
            // C++ Player::onUnitCreated → ScoreKeeper::addObjectBuilt (KindOf + map).
            score_keeper.add_object_built_obj(unit_guard);
            let type_name = unit_guard.get_template().get_name().as_str();
            if unit_guard.is_kind_of(KindOf::Structure) {
                academy_stats.record_building_built(type_name);
            } else {
                academy_stats.record_unit_built(type_name);
            }
        });
    }

    pub fn on_unit_created(&mut self, producer: &Arc<RwLock<Object>>, unit: &Arc<RwLock<Object>>) {
        let producer_id = producer
            .read()
            .ok()
            .map(|g| g.get_id())
            .unwrap_or(INVALID_ID);
        let unit_id = unit.read().ok().map(|g| g.get_id()).unwrap_or(INVALID_ID);
        self.on_unit_created_id(producer_id, unit_id);
    }

    /// Called when a structure is undone (e.g. AI rebuild clears old CC).
    /// Matches C++ Player::onStructureUndone — scoreKeeper.removeObjectBuilt only.
    pub fn on_structure_undone_id(&mut self, structure_id: ObjectID) {
        // Wave 268: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        let score_keeper = &mut self.score_keeper;
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object(structure_id, |guard| {
            score_keeper.remove_object_built_obj(guard);
        });
    }

    /// Set units vision spied state
    /// Matches C++ Player::setUnitsVisionSpied
    pub fn set_units_vision_spied(
        &mut self,
        on: Bool,
        spy_on_kind_of: crate::common::KindOfMaskType,
        spying_player_index: PlayerIndex,
    ) {
        // Wave 268: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        use crate::object::registry::OBJECT_REGISTRY;

        for &object_id in &self.owned_objects {
            let _ = OBJECT_REGISTRY.with_object_mut(object_id, |obj_guard| {
                // C++ Object::isAnyKindOf: any shared kind bit. Empty object mask does not match.
                if spy_on_kind_of != 0 && (obj_guard.get_kind_of() & spy_on_kind_of) != 0 {
                    obj_guard.set_vision_spied_by_player(spying_player_index, on);
                }
            });
        }
    }

}

