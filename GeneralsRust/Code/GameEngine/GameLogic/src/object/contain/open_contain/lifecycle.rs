//! Damage propagation, death scatter, wanter tracking, queries, rally point, and save/load.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use super::{CONTAIN_MAX_UNKNOWN, ObjectId, OpenContain};
use crate::common::{CommandSourceType, Coord3D, GameResult, ObjectID, UnsignedInt};
use crate::damage::{DamageInfo, DamageType, DeathType};
use crate::error::GameLogicError as GameError;
use crate::helpers::TheTerrainLogic;
use crate::modules::{AIUpdateInterface, ContainModuleInterface, ContainWant};
use crate::object::Object;

impl OpenContain {
    fn contain_want_to_cpp_value(want: ContainWant) -> i32 {
        match want {
            ContainWant::WantsToEnter => 0,
            ContainWant::WantsToExit => 1,
            ContainWant::WantsNeither => 2,
        }
    }

    fn contain_want_from_cpp_value(value: i32) -> Result<ContainWant, String> {
        match value {
            0 => Ok(ContainWant::WantsToEnter),
            1 => Ok(ContainWant::WantsToExit),
            2 => Ok(ContainWant::WantsNeither),
            _ => Err(format!("invalid ObjectEnterExitType value {value}")),
        }
    }

    /// C++ OpenContain::processDamageToContained.
    /// Applies `percentDamage * maxHealth` as UNRESISTABLE, with BURNED vs NORMAL
    /// death from `isBurnedDeathToUnits`, source = this container, and a 1.0-percent
    /// flame-proof `kill()` follow-up.
    pub fn process_damage_to_contained(&mut self, percent_damage: f32) -> GameResult<()> {
        let owner_id = self.get_object_id();
        let death_type = if self.module_data.read().is_burned_death_to_units {
            DeathType::Burned
        } else {
            DeathType::Normal
        };
        let passenger_ids = self.contained_object_ids.clone();
        for obj_id in passenger_ids {
            let Some(obj) = self.objects().get_object(obj_id) else {
                continue;
            };
            let Ok(guard) = obj.try_read() else {
                continue;
            };
            let body = guard.get_body_module();
            drop(guard);
            let max_health = body
                .as_ref()
                .and_then(|body| {
                    body.try_lock()
                        .ok()
                        .map(|body_guard| body_guard.get_max_health())
                })
                .unwrap_or(0.0);
            let mut damage_info = DamageInfo::with_simple(
                max_health * percent_damage,
                owner_id,
                DamageType::Unresistable,
                death_type,
            );
            let Ok(mut passenger) = obj.try_write() else {
                continue;
            };
            let _ = passenger.attempt_damage(&mut damage_info);
            if !passenger.is_effectively_dead() && (percent_damage - 1.0).abs() <= f32::EPSILON {
                passenger.kill(None, None);
            }
        }
        Ok(())
    }

    /// C++ OpenContain::getDamagePercentageToUnits.
    pub fn get_damage_percentage_to_units(&self) -> f32 {
        self.module_data.read().damage_percentage_to_units
    }

    /// C++ OpenContain::scatterToNearbyPosition.
    /// Pose the rider for a death scatter. Returns AI follow-up that must run
    /// **after** the caller releases the Object write (hq-on6u2 / OpenContain.cpp:679-709).
    pub fn scatter_to_nearby_position(
        &self,
        rider: &mut Object,
    ) -> GameResult<Option<(Arc<Mutex<dyn AIUpdateInterface>>, Coord3D)>> {
        let Some((min_radius, container_pos, layer)) = self.with_object(|owner| {
            (
                owner.get_geometry_info().get_bounding_circle_radius(),
                *owner.get_position(),
                owner.get_layer(),
            )
        }) else {
            return Ok(None);
        };

        let angle =
            crate::helpers::get_game_logic_random_value_real(0.0, 2.0 * std::f32::consts::PI);
        let max_radius = min_radius + min_radius / 2.0;
        let dist = crate::helpers::get_game_logic_random_value_real(min_radius, max_radius);
        let mut pos = Coord3D::new(
            dist * angle.cos() + container_pos.x,
            dist * angle.sin() + container_pos.y,
            0.0,
        );
        if let Some(terrain) = TheTerrainLogic::get() {
            pos.z = terrain.get_layer_height(pos.x, pos.y, layer);
        }
        let _ = rider.set_orientation(angle);
        if let Some(ai) = rider.get_ai() {
            // Park at container center under Object write; AI move runs after release.
            let _ = rider.set_position(&container_pos);
            Ok(Some((ai, pos)))
        } else {
            let _ = rider.set_position(&pos);
            Ok(None)
        }
    }

    /// Run ignoreObstacle + aiMoveToPosition after the rider Object write is released.
    pub fn apply_scatter_ai_followup(
        &self,
        ai: &Arc<Mutex<dyn AIUpdateInterface>>,
        dest: &Coord3D,
    ) {
        if let Ok(mut ai_guard) = ai.try_lock() {
            let _ = ai_guard.ignore_obstacle(Some(self.get_object_id()));
            let _ = ai_guard.ai_move_to_position(dest);
        }
    }

    /// Handle death event — C++ OpenContain::onDie (lines 833-851)
    pub fn on_die(&mut self, damage_info: Option<&DamageInfo>) -> GameResult<()> {
        self.on_die_for_owner(None, damage_info)
    }

    pub fn on_die_for_owner(
        &mut self,
        owner: Option<&Object>,
        damage_info: Option<&DamageInfo>,
    ) -> GameResult<()> {
        if let Some(info) = damage_info {
            let applicable = if let Some(owner) = owner {
                self.is_die_applicable(owner, info)
            } else {
                let Some(applicable) =
                    self.with_object(|owner| self.is_die_applicable(owner, info))
                else {
                    return Ok(());
                };
                applicable
            };
            if !applicable {
                return Ok(());
            }
        }

        let damage_percentage = self.module_data.read().damage_percentage_to_units;
        if damage_percentage > 0.0
            && let Err(err) = self.process_damage_to_contained(damage_percentage)
        {
            log::warn!("OpenContain::on_die damage to contained failed: {}", err);
        }

        if let Err(err) = self.kill_riders_who_are_not_free_to_exit() {
            log::warn!("OpenContain::on_die kill blocked riders failed: {}", err);
        }
        if let Err(err) = self.remove_all_contained(false) {
            log::warn!("OpenContain::on_die remove_all failed: {}", err);
        }
        Ok(())
    }

    /// Kill riders who are not free to exit — default no-op (C++ OpenContain virtual)
    /// TransportContain overrides with actual logic.
    fn kill_riders_who_are_not_free_to_exit(&mut self) -> GameResult<()> {
        Ok(())
    }

    /// Track objects that want to enter/exit (C++ OpenContain::onObjectWantsToEnterOrExit).
    pub fn on_object_wants_to_enter_or_exit(&mut self, obj: &Object, want: ContainWant) {
        let id = obj.get_id();
        if matches!(want, ContainWant::WantsNeither) {
            self.object_enter_exit_info.remove(&id);
        } else {
            self.object_enter_exit_info.insert(id, want);
        }
    }

    /// Prune dead wanters (C++ OpenContain::pruneDeadWanters).
    pub fn prune_dead_wanters(&mut self) {
        let objects = self.objects();
        self.object_enter_exit_info.retain(|id, _| {
            if let Some(obj) = objects.get_object(*id) {
                if let Ok(obj_guard) = obj.try_read() {
                    return !obj_guard.is_effectively_dead();
                }
                return true;
            }
            false
        });
    }

    /// C++ OpenContain::onDamage is empty. DamagePercentToUnits is applied in onDie.
    pub fn on_damage(&mut self, _info: &mut DamageInfo) -> GameResult<()> {
        Ok(())
    }

    /// Last possible cleanup before owner deletion.
    pub fn on_delete(&mut self) -> GameResult<()> {
        let rider_ids = self.contained_object_ids.clone();
        for rider_id in rider_ids {
            if let Err(err) = self.destroy_world_object(rider_id) {
                log::warn!("OpenContain::on_delete destroy {rider_id}: {err}");
            }
        }
        Ok(())
    }

    /// Iterate contained objects with callback
    pub fn iterate_contained_ids<F>(&self, mut func: F, reverse: bool) -> GameResult<()>
    where
        F: FnMut(ObjectID) -> GameResult<()>,
    {
        let mut ids = self.contained_object_ids.clone();
        if reverse {
            ids.reverse();
        }
        for id in ids {
            func(id)?;
        }
        Ok(())
    }

    pub fn iterate_contained<F>(&self, mut func: F, reverse: bool) -> GameResult<()>
    where
        F: FnMut(Arc<RwLock<Object>>) -> GameResult<()>,
    {
        self.iterate_contained_ids(
            |id| {
                if let Some(obj) = self.objects().get_object(id) {
                    func(obj)?;
                }
                Ok(())
            },
            reverse,
        )
    }

    /// Get count of contained objects
    pub fn get_contain_count(&self) -> u32 {
        self.contained_object_ids.len() as u32
    }

    /// Get maximum containment capacity
    pub fn get_contain_max(&self) -> i32 {
        self.module_data.read().contain_max
    }

    /// Get list of contained items
    pub fn get_contained_object_ids(&self) -> &[ObjectID] {
        &self.contained_object_ids
    }

    pub fn get_contained_items_list(&self) -> GameResult<Vec<ObjectID>> {
        Ok(self.contained_object_ids.clone())
    }

    /// Check if passenger is allowed to fire
    pub fn is_passenger_allowed_to_fire(&self, _id: Option<ObjectId>) -> bool {
        // C++ OpenContain::isPassengerAllowedToFire: instance flag first,
        // then the parent container has veto if we ourselves are contained.
        if !self.passengers_allowed_to_fire {
            return false;
        }
        self.with_object(|owner| {
            let Some(parent_id) = owner.get_contained_by() else {
                return true;
            };
            let Some(parent) = self.objects().get_object(parent_id) else {
                return true;
            };
            let Ok(parent_guard) = parent.read() else {
                return true;
            };
            let Some(contain) = parent_guard.get_contain() else {
                return true;
            };
            if let Ok(contain_guard) = contain.lock() {
                contain_guard.is_passenger_allowed_to_fire(None)
            } else {
                true
            }
        })
        .unwrap_or(true)
    }

    /// Whether passengers inherit the container's weapon bonus flags.
    pub fn passes_weapon_bonus_to_passengers(&self) -> bool {
        self.module_data.read().weapon_bonus_passed_to_passengers
    }

    /// Toggle whether passengers may fire from this container.
    pub fn set_passenger_allowed_to_fire(&mut self, allowed: bool) {
        self.passengers_allowed_to_fire = allowed;
    }

    pub fn get_stealth_units_contained(&self) -> UnsignedInt {
        self.stealth_units_contained
    }

    pub fn set_rally_point(&mut self, pos: Coord3D) {
        self.rally_point = pos;
        self.rally_point_exists = true;
    }

    pub fn get_rally_point(&self) -> Option<Coord3D> {
        self.rally_point_exists.then_some(self.rally_point)
    }

    pub fn get_natural_rally_point(&self) -> Option<Coord3D> {
        let owner_id = self.get_object_id();
        if owner_id == crate::common::INVALID_ID {
            return None;
        }
        self.objects().with_object(owner_id, |owner_guard| {
            let number_exits = self.module_data.read().number_of_exit_paths;
            if number_exits > 0 {
                let end_bone = if number_exits > 1 {
                    "ExitEnd01"
                } else {
                    "ExitEnd"
                };
                let (_, rally_point, _) = owner_guard.get_single_logical_bone_position(end_bone);
                rally_point
            } else {
                *owner_guard.get_position()
            }
        })
    }

    /// Check if this is an enclosing container
    pub fn is_enclosing_container_for(&self, _obj: &Object) -> bool {
        true // Most containers enclose their contents
    }

    /// Whether any objects are requesting enter/exit.
    /// Matches C++ OpenContain::hasObjectsWantingToEnterOrExit
    pub fn has_objects_wanting_to_enter_or_exit(&self) -> bool {
        !self.object_enter_exit_info.is_empty()
    }

    /// Get container pips info for UI
    pub fn get_container_pips_info(&self) -> (i32, i32) {
        let capacity = self.module_data.read().contain_max;
        let total = if capacity == CONTAIN_MAX_UNKNOWN {
            10
        } else {
            capacity
        };
        let full = self.contained_object_ids.len() as i32;
        (total, full)
    }

    /// Serialize state for save/load
    pub fn save_state(&self) -> GameResult<HashMap<String, Vec<u8>>> {
        let mut state = HashMap::new();

        // Save contained object IDs
        let ids_bytes: Vec<u8> = self
            .contained_object_ids
            .iter()
            .flat_map(|id| id.to_le_bytes())
            .collect();

        state.insert("contained_objects".to_string(), ids_bytes);

        Ok(state)
    }

    /// Deserialize state for save/load
    pub fn load_state(&mut self, state: &HashMap<String, Vec<u8>>) -> GameResult<()> {
        if let Some(data) = state.get("contained_objects") {
            if data.len() % std::mem::size_of::<ObjectID>() != 0 {
                return Err("Invalid contained_objects data".into());
            }

            self.contained_object_ids.clear();
            self.xfer_contain_id_list.clear();

            for chunk in data.chunks_exact(std::mem::size_of::<ObjectID>()) {
                let bytes: [u8; std::mem::size_of::<ObjectID>()] = chunk
                    .try_into()
                    .map_err(|_| "Invalid contained object id data")?;
                self.xfer_contain_id_list
                    .push(ObjectID::from_le_bytes(bytes));
            }
        }

        Ok(())
    }

    /// Calculate CRC for network synchronization
    pub fn calculate_crc(&self) -> u32 {
        // Implementation would calculate CRC of relevant state
        0
    }

    /// Post-process after loading
    pub fn load_post_process(&mut self) -> GameResult<()> {
        if self.xfer_contain_id_list.is_empty() {
            return Ok(());
        }

        self.rebuild_contain_list_from_xfer_ids()
            .map_err(|e| e.into())
    }

    fn rebuild_contain_list_from_xfer_ids(&mut self) -> Result<(), String> {
        if !self.contained_object_ids.is_empty() {
            return Err("OpenContain list must be empty before load_post_process".to_string());
        }

        let owner_id = self.get_object_id();
        if owner_id == crate::common::INVALID_ID {
            return Err("OpenContain has no owning object during load_post_process".to_string());
        }
        let ids = std::mem::take(&mut self.xfer_contain_id_list);
        for object_id in ids {
            let obj = self.objects().get_object(object_id).ok_or_else(|| {
                format!("OpenContain could not resolve contained object {object_id}")
            })?;
            self.contained_object_ids.push(object_id);
            let is_enclosing = obj
                .read()
                .map(|obj_guard| self.is_enclosing_container_for(&*obj_guard))
                .unwrap_or(false);
            if is_enclosing {
                let _ = self.add_or_remove_obj_from_world(object_id, false);
            }
            {
                let mut obj_guard = obj.write().map_err(|e| e.to_string())?;
                obj_guard
                    .on_contained_by(owner_id)
                    .map_err(|e| e.to_string())?;
            }
        }

        Ok(())
    }

    /// C++ OpenContain::clientVisibleContainedFlashAsSelected is an empty virtual.
    /// HelixContain and OverlordContain override it.
    pub fn client_visible_contained_flash_as_selected(&self) -> GameResult<()> {
        Ok(())
    }

    /// C++ OpenContain::markAllPassengersDetected.
    pub fn mark_all_passengers_detected(&mut self) {
        ContainModuleInterface::mark_all_passengers_detected(self);
    }

    /// C++ OpenContain::onSelling: order everyone out.
    pub fn on_selling(&mut self) -> GameResult<()> {
        ContainModuleInterface::order_all_passengers_to_exit(self, CommandSourceType::FromAi, false)
            .map_err(|e| GameError::ModuleError(e.to_string()).into())
    }
}
