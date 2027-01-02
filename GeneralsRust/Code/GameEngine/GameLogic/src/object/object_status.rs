//! Split-out inherent `status, script status, geometry, kind-of, selectability` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.


use super::object_impl_imports::*;
use super::*;

impl ObjectFlags {
    pub(super) fn has_private(&self, bit: ObjectPrivateStatusBits) -> bool {
        self.private & bit as u8 != 0
    }

    pub(super) fn set_private(&mut self, bit: ObjectPrivateStatusBits, set: bool) {
        if set {
            self.private |= bit as u8;
        } else {
            self.private &= !(bit as u8);
        }
    }

    fn set_script(&mut self, bit: ObjectScriptStatusBit, set: bool) -> Option<DisabledType> {
        if (self.script & bit as u8 != 0) == set {
            return None;
        }
        self.script ^= bit as u8;
        match bit {
            ObjectScriptStatusBit::ScriptDisabled => Some(DisabledType::DisabledScriptDisabled),
            ObjectScriptStatusBit::ScriptUnderpowered => {
                Some(DisabledType::DisabledScriptUnderpowered)
            }
            _ => None,
        }
    }
}

impl Object {

    pub(crate) fn get_status_bits(&self) -> ObjectStatusMaskType {
        self.flags.status
    }

    pub(crate) fn test_status(&self, bit: ObjectStatusTypes) -> bool {
        self.flags.status.test(bit)
    }

    /// Set object status bits with proper side effects
    /// C++ Reference: Object.cpp lines 954-1039
    ///
    /// This method handles all status bit changes and their associated effects:
    /// - Repulsor status activates temporary repulsion (C++ line 965-970)
    /// - Stealth/Detected/Disguised status triggers partition updates (C++ line 972-980)
    /// - Under construction status checks for mines and updates shroud (C++ line 985-1031)
    /// - Sets/clears status bits as requested
    ///
    /// # Arguments
    /// * `object_status` - Status mask to set or clear
    /// * `set` - true to set the status, false to clear it
    ///
    /// # Behavior
    /// - Compares old status with new status
    /// - Applies special effects based on which status bits changed
    /// - Updates partition cells if visibility-related status changed
    pub(crate) fn set_status(&mut self, object_status: ObjectStatusMaskType, set: bool) {
        use crate::common::types::ObjectStatusTypes;

        let old_status = self.flags.status;

        // Apply the status change (C++ line 958-961)
        if set {
            self.flags.status |= object_status;
        } else {
            self.flags.status &= !object_status;
        }

        // Only process side effects if status actually changed (C++ line 963)
        if self.flags.status == old_status {
            return;
        }

        // Repulsor status side effect (C++ lines 965-970).
        // Only existing helpers (CAN_BE_REPULSED) sleep 2 seconds; do not create one.
        if set && object_status.test_status(ObjectStatusTypes::Repulsor) {
            self.wake_repulsor_helper_for_status();
        }

        // Stealth/Detection status side effects (C++ lines 972-980).
        // Partition vision only when shroud-reveal-to-all is actually used.
        if (object_status.test_status(ObjectStatusTypes::Stealthed)
            || object_status.test_status(ObjectStatusTypes::Detected)
            || object_status.test_status(ObjectStatusTypes::Disguised))
            && self.get_template().get_shroud_reveal_to_all_range() > 0.0 {
                self.handle_partition_cell_maintenance();
            }

        // Under construction status side effects (C++ lines 985-1031).
        // Potential-collision iterate; enemies detonate; allies/neutrals silent destroy.
        if self
            .flags
            .status
            .test_status(ObjectStatusTypes::UnderConstruction)
            != old_status.test_status(ObjectStatusTypes::UnderConstruction)
        {
            let position = *self.get_position();
            let geometry = *self.get_geometry_info();
            let orientation = self.get_orientation();

            let world = self.owning_world_services();
            // The partition may contain the scaffold, currently borrowed by
            // this callback. Its known pose keeps the ordered query intact.
            let candidates = match world.as_ref() {
                Some(world) => crate::helpers::ThePartitionManager::iterate_construction_collisions_in_world(
                    world, &position, &geometry, self.id,
                ),
                None => crate::helpers::ThePartitionManager::get().map(|partition| {
                    partition.iterate_potential_collisions_with_borrowed_positions(
                        &position, &geometry, orientation, &[(self.id, position)],
                    )
                }).unwrap_or_default(),
            };
            for object_id in candidates {
                if object_id == self.id {
                    continue;
                }

                let object = match world.as_ref() {
                    Some(world) => world.object_registry().get_object(object_id),
                    None => crate::helpers::TheGameLogic::find_object_by_id(object_id),
                };
                let Some(obj_arc) = object else {
                    continue;
                };

                let (is_mine, relationship) = {
                    let Ok(obj_guard) = obj_arc.read() else {
                        continue;
                    };
                    if obj_guard.is_destroyed() {
                        continue;
                    }
                    (
                        obj_guard.is_kind_of(KindOf::Mine),
                        self.relationship_to(&obj_guard),
                    )
                };

                if !is_mine {
                    continue;
                }

                match relationship {
                    Relationship::Enemies => {
                        if let Ok(mut obj_guard) = obj_arc.write() {
                            // Object.cpp:1001 calls kill() with its default
                            // forced Unresistable/Normal damage descriptor.
                            obj_guard.kill(None, None);
                        }
                    }
                    Relationship::Allies | Relationship::Neutral => {
                        if let Some(world) = &world {
                            world.destroy_logic_object(object_id);
                        } else if let Err(error) =
                            crate::helpers::TheGameLogic::destroy_object_by_id(object_id)
                        {
                            log::error!("cannot destroy mine {object_id}: {error}");
                        }
                    }
                }
            }

            // C++ Object.cpp:1011 queues PartitionData::makeDirty(true).
            // Keep the current synchronous refresh until that queue is ported.
            if let Some(world) = world {
                self.maintain_partition_for_world_at_frame(&world, world.logic_frame());
            } else {
                self.handle_partition_cell_maintenance();
            }
        }
    }

    pub(super) fn populate_radar_object_from_state(&self, radar_obj: &mut RadarObject) {
        let local_player = player_list()
            .read()
            .ok()
            .and_then(|list| list.get_local_player().cloned());
        self.populate_radar_object_for_player(radar_obj, local_player.as_ref());
    }

    pub(super) fn populate_radar_object_for_player(
        &self,
        radar_obj: &mut RadarObject,
        local_player: Option<&Arc<RwLock<Player>>>,
    ) {
        radar_obj.is_hero = self.is_hero();
        radar_obj.is_local = self.is_locally_controlled();
        radar_obj.is_stealth = self.is_stealthed();
        radar_obj.is_detected = self.test_status(ObjectStatusTypes::Detected);
        radar_obj.is_disguised = self.test_status(ObjectStatusTypes::Disguised);
        radar_obj.is_enemy = self.is_enemy_to_player(local_player);
    }

    fn is_enemy_to_player(&self, local_player: Option<&Arc<RwLock<Player>>>) -> bool {
        let (Some(team), Some(local_player)) = (self.get_team(), local_player) else {
            return false;
        };
        let Ok(team_guard) = team.read() else {
            return false;
        };
        let Ok(local_player_guard) = local_player.read() else {
            return false;
        };

        local_player_guard.is_enemy_with_team(&team_guard)
    }

    pub(crate) fn refresh_radar_object_from_state(&mut self) {
        let Some(mut radar_obj) = self.radar_data.as_deref().cloned() else {
            return;
        };
        self.populate_radar_object_from_state(&mut radar_obj);
        if let Some(radar_data) = &mut self.radar_data {
            **radar_data = radar_obj.clone();
        }

        let radar = game_engine::common::system::radar::get_radar_system();
        let radar_write = radar.write();
        if let Ok(mut radar_guard) = radar_write {
            radar_guard.remove_object(self.id);
            radar_guard.add_object(radar_obj);
        }
    }

    pub(crate) fn clear_status(&mut self, object_status: ObjectStatusMaskType) {
        self.set_status(object_status, false);
    }

    // Script status management
    pub(crate) fn test_script_status_bit(&self, bit: ObjectScriptStatusBit) -> bool {
        (self.flags.script & (bit as u8)) != 0
    }

    pub(crate) fn set_script_status(&mut self, bit: ObjectScriptStatusBit, set: bool) {
        // Only these two script transitions affect visibility and disable timers.
        let Some(kind) = self.flags.set_script(bit, set) else {
            return;
        };
        self.handle_partition_cell_maintenance();
        if set {
            self.set_disabled(kind);
        } else {
            self.clear_disabled(kind);
        }
    }

    pub(crate) fn clear_script_status(&mut self, bit: ObjectScriptStatusBit) {
        self.set_script_status(bit, false);
    }

    pub(crate) fn is_undetected_defector(&self) -> bool {
        self.flags
            .has_private(ObjectPrivateStatusBits::UndetectedDefector)
    }

    // Geometry and positioning
    pub(crate) fn get_geometry_info(&self) -> &GeometryInfo {
        &self.pose.geometry
    }

    /// C++ Object::isFactionStructure(): any KINDOF_FS bit marks a faction structure.
    pub(crate) fn is_faction_structure(&self) -> bool {
        self.is_any_kind_of(&[
            KindOf::Factory,
            KindOf::FSBaseDefense,
            KindOf::FSTechnology,
            KindOf::FSSupplyDropzone,
            KindOf::FSSuperweapon,
            KindOf::FsBlackMarket,
            KindOf::FSSupplyCenter,
            KindOf::FSStrategyCenter,
            KindOf::FSFake,
            KindOf::FSInternetCenter,
            KindOf::FsAdvancedTech,
            KindOf::FSBarracks,
            KindOf::FSWarfactory,
            KindOf::FSAirfield,
        ])
    }

    pub(crate) fn is_kind_of(&self, kind: KindOf) -> bool {
        self.thing_template.is_kind_of(kind)
    }

    pub(crate) fn is_any_kind_of(&self, kinds: &[KindOf]) -> bool {
        kinds.iter().any(|kind| self.is_kind_of(*kind))
    }

    // Selection

    /// Check if object is effectively dead
    pub(crate) fn is_effectively_dead(&self) -> bool {
        self.flags
            .has_private(ObjectPrivateStatusBits::EffectivelyDead)
    }

    /// Get the KindOf mask for this object
    /// C++ Reference: Thing.cpp - isKindOf delegates to template
    ///
    /// # Returns
    /// A bitmask representing the kinds/types this object belongs to
    pub(crate) fn get_kind_of(&self) -> KindOfMask {
        let mut mask: KindOfMask = 0;
        for kind in crate::common::ALL_KIND_OF {
            if self.is_kind_of(*kind) {
                mask |= kind.cpp_mask();
            }
        }
        mask
    }

    // ========================================================================
    // MISCELLANEOUS (5 methods)
    // ========================================================================

    pub(crate) fn is_hero(&self) -> bool {
        // Wave 264: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        if let Some(contain) = self.get_contain()
            && let Ok(guard) = contain.lock() {
                for &contained_id in guard.get_contained_objects().iter() {
                    if OBJECT_REGISTRY
                        .with_object(contained_id, |obj_guard| obj_guard.is_kind_of(KindOf::Hero))
                        .unwrap_or(false)
                    {
                        return true;
                    }
                }
            }
        self.is_kind_of(KindOf::Hero)
    }
}
