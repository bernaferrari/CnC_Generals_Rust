//! Tunnel tracker system - Rust port of C++ TunnelTracker
//!
//! Manages tunnel network systems for GLA faction.
//! Author: Graham Smallwood, March 2002 (C++ version)
//! Rust conversion: 2025
//!
//! Matches C++ TunnelTracker.cpp from GeneralsMD/Code/GameEngine/Source/Common/RTS/

use crate::common::{GameResult, KindOf, ObjectID, ObjectStatusTypes, INVALID_ID};
use crate::damage::DamageInfo;
use crate::object::Object;
use crate::system::game_logic::get_game_logic;
use std::sync::{Arc, RwLock};

/// Tracks the objects associated with a single tunnel network.
/// This system allows units to move between tunnel entrances across the map.
#[derive(Debug, Clone)]
pub struct TunnelTracker {
    /// List of tunnel entrance object IDs
    tunnel_ids: Vec<ObjectID>,
    /// Number of active tunnels
    tunnel_count: u32,
    /// Objects currently in the tunnel network (stable IDs; resolve for op duration).
    contained_ids: Vec<ObjectID>,
    /// Current nemesis (enemy unit being tracked)
    cur_nemesis_id: ObjectID,
    /// Frame when nemesis was last updated (expires after 4 seconds)
    nemesis_timestamp: u32,
}

/// The metadata edge of the original immediate tunnel retirement. Rider
/// callbacks run after releasing the owning Player/Tracker borrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TunnelRetirement {
    CaveIn,
    Retarget(ObjectID),
}

impl TunnelTracker {
    /// Create a new tunnel tracker.
    /// Matches C++ TunnelTracker::TunnelTracker()
    pub fn new() -> Self {
        Self {
            tunnel_ids: Vec::new(),
            tunnel_count: 0,
            contained_ids: Vec::new(),
            cur_nemesis_id: INVALID_ID,
            nemesis_timestamp: 0,
        }
    }

    /// C++ TunnelTracker::isValidContainerFor (TunnelTracker.cpp:132-150).
    /// `capacity` is getContainMax (TunnelTracker.cpp:81-84,
    /// TheGlobalData->m_maxTunnelCapacity) of the driving world's GameData;
    /// the owning container supplies it, the tracker holds no capacity.
    pub fn is_valid_container_for_with_capacity(
        &self,
        object: &Object,
        check_capacity: bool,
        capacity: i32,
    ) -> GameResult<bool> {
        if object.is_kind_of(KindOf::Aircraft) {
            return Ok(false);
        }
        if check_capacity {
            Ok((self.get_contain_count()? as i32) < capacity)
        } else {
            Ok(true)
        }
    }

    /// Update the current nemesis (enemy unit being targeted).
    /// Matches C++ TunnelTracker::updateNemesis (TunnelTracker.cpp:87-100)
    pub fn update_nemesis(&mut self, target: Option<&Object>) -> GameResult<()> {
        let Ok(current_frame) = get_current_frame() else {
            log::warn!("TunnelTracker::updateNemesis frame unavailable");
            return Ok(());
        };

        if self.get_cur_nemesis_id()?.is_none() {
            if let Some(target_ref) = target {
                // Only track vehicles, structures, infantry, or aircraft
                if target_ref.is_kind_of(KindOf::Vehicle)
                    || target_ref.is_kind_of(KindOf::Structure)
                    || target_ref.is_kind_of(KindOf::Infantry)
                    || target_ref.is_kind_of(KindOf::Aircraft)
                {
                    self.cur_nemesis_id = target_ref.get_id();
                    self.nemesis_timestamp = current_frame;
                }
            }
        } else if self.get_cur_nemesis_id()?.is_some() {
            if let Some(target_ref) = target {
                // Update timestamp if target matches our current nemesis by ID
                if target_ref.get_id() == self.cur_nemesis_id {
                    self.nemesis_timestamp = current_frame;
                }
            }
        }

        Ok(())
    }

    /// Get the current nemesis object if still valid.
    /// Matches C++ TunnelTracker::getCurNemesis (TunnelTracker.cpp:103-129)
    pub fn get_cur_nemesis_id(&mut self) -> GameResult<Option<ObjectID>> {
        if self.cur_nemesis_id == INVALID_ID {
            return Ok(None);
        }

        let current_frame = get_current_frame().map_err(|err| {
            log::warn!("TunnelTracker::getCurNemesis frame unavailable: {}", err);
            err
        })?;
        const LOGICFRAMES_PER_SECOND: u32 = 30; // Standard game logic update rate

        // Nemesis expires after 4 seconds (matches C++ line 108)
        if self.nemesis_timestamp + 4 * LOGICFRAMES_PER_SECOND < current_frame {
            self.cur_nemesis_id = INVALID_ID;
            return Ok(None);
        }

        // Find the target object
        let target = find_object_by_id(self.cur_nemesis_id).map_err(|err| {
            log::warn!("TunnelTracker::getCurNemesis lookup failed: {}", err);
            err
        })?;
        if let Some(target) = target {
            let target_read = target.try_read().map_err(|err| {
                log::warn!("TunnelTracker::getCurNemesis target lock failed: {}", err);
                "Failed to lock nemesis object"
            })?;

            // If the enemy unit is stealthed and not detected, can't attack it
            if target_read.test_status(ObjectStatusTypes::Stealthed)
                && !target_read.test_status(ObjectStatusTypes::Detected)
                && !target_read.test_status(ObjectStatusTypes::Disguised)
            {
                drop(target_read);
                self.cur_nemesis_id = INVALID_ID;
                return Ok(None);
            }

            // If target is effectively dead, clear it
            if target_read.is_effectively_dead() {
                drop(target_read);
                self.cur_nemesis_id = INVALID_ID;
                return Ok(None);
            }

            drop(target_read);
            Ok(Some(self.cur_nemesis_id))
        } else {
            self.cur_nemesis_id = INVALID_ID;
            Ok(None)
        }
    }

    /// Add an object to the contained list.
    /// Matches C++ TunnelTracker::addToContainList (TunnelTracker.cpp:153-157)
    /// ID-first contain membership.
    pub fn add_to_contain_list(&mut self, object_id: ObjectID) -> GameResult<()> {
        self.contained_ids.push(object_id);
        Ok(())
    }

    pub fn add_to_contain_list_id(&mut self, object_id: ObjectID) -> GameResult<()> {
        self.add_to_contain_list(object_id)
    }

    /// Remove an object from the contained list.
    /// Matches C++ TunnelTracker::removeFromContain (TunnelTracker.cpp:160-171)
    pub fn remove_from_contain(
        &mut self,
        object_id: ObjectID,
        _expose_stealth_units: bool,
    ) -> GameResult<()> {
        if let Some(index) = self.contained_ids.iter().position(|&id| id == object_id) {
            self.contained_ids.remove(index);
        }
        Ok(())
    }

    /// Check whether the specified object is contained.
    /// Matches C++ TunnelTracker::isInContainer (TunnelTracker.cpp:174-177)
    pub fn is_in_container(&self, object_id: ObjectID) -> bool {
        self.contained_ids.contains(&object_id)
    }

    /// Register that a tunnel object has been created.
    /// Matches C++ TunnelTracker::onTunnelCreated (TunnelTracker.cpp:180-184)
    pub fn on_tunnel_created(&mut self, new_tunnel: &Object) -> GameResult<()> {
        self.on_tunnel_created_id(new_tunnel.get_id())
    }

    /// Register that a tunnel object ID has been created.
    pub fn on_tunnel_created_id(&mut self, tunnel_id: ObjectID) -> GameResult<()> {
        if !self.tunnel_ids.contains(&tunnel_id) {
            self.tunnel_ids.push(tunnel_id);
            self.tunnel_count += 1;
        }
        Ok(())
    }

    pub(crate) fn validate_entrance_retirement(&self, id: ObjectID) -> Result<(), String> {
        if self.tunnel_count as usize != self.tunnel_ids.len()
            || self.tunnel_count == 0
            || self.tunnel_ids.iter().filter(|entry| **entry == id).count() != 1
        {
            return Err("tunnel registration/count identity mismatch".into());
        }
        Ok(())
    }

    pub(crate) fn retire_entrance_metadata(&mut self, id: ObjectID) -> TunnelRetirement {
        self.tunnel_count = self.tunnel_count.saturating_sub(1);
        self.tunnel_ids.retain(|entry| *entry != id);
        if self.tunnel_count == 0 {
            TunnelRetirement::CaveIn
        } else {
            TunnelRetirement::Retarget(self.tunnel_ids.first().copied().unwrap_or(INVALID_ID))
        }
    }

    pub(crate) fn contained_successor(&self, id: ObjectID) -> Result<Option<ObjectID>, String> {
        let cursor = self
            .contained_ids
            .iter()
            .position(|entry| *entry == id)
            .ok_or("tunnel passenger cursor retired")?;
        Ok(self.contained_ids.get(cursor + 1).copied())
    }

    pub(crate) fn clear_caved_in_roster(&mut self) {
        self.contained_ids.clear();
    }

    /// Register that a tunnel object ID has been destroyed.
    pub fn on_tunnel_destroyed_id(&mut self, dead_tunnel_id: ObjectID) -> GameResult<()> {
        let retirement = self.retire_entrance_metadata(dead_tunnel_id);

        if retirement == TunnelRetirement::CaveIn {
            // Kill everyone in the contain list - cave in! (Matches C++ lines 192-198)
            // Snapshot IDs to avoid iterator invalidation
            let objects_to_destroy: Vec<ObjectID> = self.contained_ids.clone();

            for object_id in objects_to_destroy {
                // C++ lines 217-220: Notify object before destruction
                // obj->onRemovedFrom(obj->getContainedBy())
                if let Some(obj) = find_object_by_id(object_id)? {
                    if let Ok(mut obj_guard) = obj.write() {
                        if let Some(container_id) = obj_guard.get_contained_by() {
                            if let Some(container) = find_object_by_id(container_id)? {
                                let _ = obj_guard.on_removed_from(
                                    container
                                        .read()
                                        .ok()
                                        .map(|g| g.get_id())
                                        .unwrap_or(crate::common::INVALID_ID),
                                );
                            }
                        }
                    }
                    destroy_object(obj)?;
                }
            }

            self.contained_ids.clear();
        } else {
            // C++ lines 200-211: Make sure nobody inside remembers the dead tunnel as the one they entered
            // (scripts need to use so there must be something valid here)
            if let Some(&valid_tunnel_id) = self.tunnel_ids.first() {
                if let Some(valid_tunnel) = find_object_by_id(valid_tunnel_id)? {
                    // C++ lines 204-210: Update contained objects to point to valid tunnel
                    for &object_id in &self.contained_ids {
                        if let Some(obj) = find_object_by_id(object_id)? {
                            if let Ok(mut obj_guard) = obj.write() {
                                // C++ line 208-209: if(obj->getContainedBy() == deadTunnel) obj->onContainedBy(validTunnel)
                                if let Some(container_id) = obj_guard.get_contained_by() {
                                    if container_id == dead_tunnel_id {
                                        let _ = obj_guard.on_contained_by(
                                            valid_tunnel
                                                .read()
                                                .ok()
                                                .map(|g| g.get_id())
                                                .unwrap_or(crate::common::INVALID_ID),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Heal all objects within the tunnel network.
    /// Matches C++ TunnelTracker::healObjects (TunnelTracker.cpp:224-228)
    pub fn heal_objects(&mut self, frames: f32) -> GameResult<()> {
        let ids = self.contained_ids.clone();
        for object_id in ids {
            if let Err(err) = self.heal_object(object_id, frames) {
                log::warn!("TunnelTracker::healObjects skipped {}: {}", object_id, err);
            }
        }
        Ok(())
    }

    /// Heal one object within the tunnel network.
    /// Matches C++ TunnelTracker::healObject (TunnelTracker.cpp:231-271)
    fn heal_object(&self, object_id: ObjectID, frames_for_full_heal: f32) -> GameResult<()> {
        let Some(obj) = (match find_object_by_id(object_id) {
            Ok(obj) => obj,
            Err(err) => {
                log::warn!("TunnelTracker::healObject lookup {}: {}", object_id, err);
                return Ok(());
            }
        }) else {
            return Ok(());
        };

        let Ok(obj_read) = obj.try_read() else {
            return Ok(());
        };
        let body_module = match obj_read.get_body_module() {
            Some(body) => body,
            None => return Ok(()),
        };
        let Ok(current_frame) = get_current_frame() else {
            log::warn!(
                "TunnelTracker::healObject frame unavailable for {}",
                object_id
            );
            return Ok(());
        };
        let contained_by_frame = obj_read.get_contained_by_frame();
        let frames_contained = current_frame.saturating_sub(contained_by_frame);
        let Ok(body_guard) = body_module.try_lock() else {
            return Ok(());
        };
        let max_health = body_guard.get_max_health();
        drop(body_guard);
        drop(obj_read);

        let mut heal_info = DamageInfo::new();
        heal_info.input.damage_type = crate::damage::DamageType::Healing;
        heal_info.input.death_type = crate::damage::DeathType::None;
        if frames_contained as f32 >= frames_for_full_heal {
            heal_info.input.amount = max_health;
        } else {
            heal_info.input.amount = max_health / frames_for_full_heal;
        }
        heal_info.sync_from_input();

        let Ok(obj_read) = obj.try_read() else {
            return Ok(());
        };
        let Some(body_module) = obj_read.get_body_module() else {
            return Ok(());
        };
        drop(obj_read);
        let Ok(mut body_guard) = body_module.try_lock() else {
            return Ok(());
        };
        if let Err(err) = body_guard.attempt_healing(&mut heal_info) {
            log::warn!("TunnelTracker::healObject heal {}: {}", object_id, err);
        }

        Ok(())
    }

    /// Iterate over contained objects.
    /// Matches C++ TunnelTracker::iterateContained (TunnelTracker.cpp:42-78)
    pub fn iterate_contained<F>(&self, mut func: F, reverse: bool) -> GameResult<()>
    where
        F: FnMut(Arc<RwLock<Object>>) -> GameResult<()>,
    {
        // Snapshot IDs to handle iterator invalidation during callback
        // (matches C++ note about handling deletion via callback, lines 46-47)
        let mut ids = self.contained_ids.clone();
        if reverse {
            ids.reverse();
        }

        for object_id in ids {
            if let Some(object) = find_object_by_id(object_id)? {
                func(object)?;
            }
        }

        Ok(())
    }

    /// Number of contained objects.
    pub fn get_contain_count(&self) -> GameResult<u32> {
        Ok(self.contained_ids.len() as u32)
    }

    /// Retrieve a reference to the contained objects list.
    /// Resolve contained members for the duration of the caller (owned Arc vec, not stored).
    pub fn get_contained_item_ids(&self) -> &[ObjectID] {
        &self.contained_ids
    }

    /// Obtain the list of tunnel container IDs.
    pub fn get_container_list(&self) -> GameResult<Vec<ObjectID>> {
        Ok(self.tunnel_ids.clone())
    }

    /// Get number of active tunnels in the network.
    pub fn get_tunnel_count(&self) -> u32 {
        self.tunnel_count
    }
}

impl Default for TunnelTracker {
    fn default() -> Self {
        Self::new()
    }
}

/// Helper function to get current game frame
fn get_current_frame() -> GameResult<u32> {
    if let Ok(logic) = get_game_logic().lock() {
        Ok(logic.get_frame())
    } else {
        Err("Failed to lock game logic".into())
    }
}

/// Helper function to find object by ID
fn find_object_by_id(id: ObjectID) -> GameResult<Option<Arc<RwLock<Object>>>> {
    if id == INVALID_ID {
        return Ok(None);
    }

    if let Ok(logic) = get_game_logic().lock() {
        Ok(logic.find_object_by_id(id))
    } else {
        Err("Failed to lock game logic".into())
    }
}

/// Helper function to destroy an object
/// Matches C++ TunnelTracker::destroyObject (TunnelTracker.cpp:215-221)
fn destroy_object_by_id(object_id: ObjectID) -> GameResult<()> {
    if object_id == INVALID_ID {
        return Ok(());
    }
    if let Ok(mut logic_mutex) = get_game_logic().lock() {
        logic_mutex.destroy_object(object_id);
    }
    Ok(())
}

fn destroy_object(obj: Arc<RwLock<Object>>) -> GameResult<()> {
    let object_id = obj.read().map_err(|_| "Object lock poisoned")?.get_id();
    destroy_object_by_id(object_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tunnel_tracker_creation() {
        let tracker = TunnelTracker::new();
        assert_eq!(tracker.tunnel_count, 0);
        assert_eq!(tracker.cur_nemesis_id, INVALID_ID);
    }

    #[test]
    fn forced_insert_keeps_duplicates_and_ignores_capacity() {
        let mut tracker = TunnelTracker::new();
        tracker.add_to_contain_list(7).unwrap();
        tracker.add_to_contain_list(8).unwrap();
        tracker.add_to_contain_list(7).unwrap();
        assert_eq!(tracker.get_contained_item_ids(), &[7, 8, 7]);
        assert_eq!(tracker.get_contain_count().unwrap(), 3);

        tracker.remove_from_contain(7, false).unwrap();
        assert_eq!(tracker.get_contained_item_ids(), &[8, 7]);
        assert_eq!(tracker.get_contain_count().unwrap(), 2);
        assert!(tracker.is_in_container(7));
        tracker.remove_from_contain(7, false).unwrap();
        tracker.remove_from_contain(7, false).unwrap();
        assert_eq!(tracker.get_contained_item_ids(), &[8]);
        assert_eq!(tracker.get_contain_count().unwrap(), 1);
    }

    #[test]
    fn duplicate_tunnel_created_keeps_count_in_sync_and_destroys_consistently() {
        use crate::system::engine_stores::{new_for_world, with_active_stores};

        let mut tracker = TunnelTracker::new();
        tracker.on_tunnel_created_id(10).unwrap();
        tracker.on_tunnel_created_id(10).unwrap();
        tracker.on_tunnel_created_id(20).unwrap();
        tracker.on_tunnel_created_id(10).unwrap();

        assert_eq!(tracker.get_tunnel_count(), 2);
        assert_eq!(tracker.get_container_list().unwrap(), vec![10, 20]);
        assert_eq!(tracker.get_tunnel_count() as usize, tracker.tunnel_ids.len());
        assert!(tracker.validate_entrance_retirement(10).is_ok());
        assert!(tracker.validate_entrance_retirement(20).is_ok());

        let stores = new_for_world();
        with_active_stores(&stores, || {
            tracker.on_tunnel_destroyed_id(10).unwrap();
            assert_eq!(tracker.get_tunnel_count(), 1);
            assert_eq!(tracker.get_container_list().unwrap(), vec![20]);
            assert_eq!(tracker.get_tunnel_count() as usize, tracker.tunnel_ids.len());

            tracker.on_tunnel_destroyed_id(20).unwrap();
            assert_eq!(tracker.get_tunnel_count(), 0);
            assert!(tracker.get_container_list().unwrap().is_empty());
            assert_eq!(tracker.get_tunnel_count() as usize, tracker.tunnel_ids.len());
        });
    }

    #[test]
    fn get_cur_nemesis_id_matches_cpp_expiry_lookup_and_status() {
        use crate::common::ObjectStatusMaskType;
        use crate::system::engine_stores::{new_for_world, with_active_stores};

        let stores = new_for_world();
        with_active_stores(&stores, || {
            let mut tracker = TunnelTracker::new();
            assert_eq!(tracker.get_cur_nemesis_id().unwrap(), None);

            // Missing object clears cur_nemesis_id and returns None.
            tracker.cur_nemesis_id = 71001;
            tracker.nemesis_timestamp = 10;
            {
                let mut logic = get_game_logic().lock().unwrap();
                logic.set_current_frame(10);
            }
            assert_eq!(tracker.get_cur_nemesis_id().unwrap(), None);
            assert_eq!(tracker.cur_nemesis_id, INVALID_ID);

            let target = Arc::new(RwLock::new(Object::new_test(71002, 100.0)));
            {
                let mut logic = get_game_logic().lock().unwrap();
                logic.add_restored_object(Arc::clone(&target));
                logic.set_current_frame(10);
            }

            tracker.cur_nemesis_id = 71002;
            tracker.nemesis_timestamp = 10;
            assert_eq!(tracker.get_cur_nemesis_id().unwrap(), Some(71002));

            // Boundary: timestamp + 4 * 30 == current_frame is still valid.
            {
                let mut logic = get_game_logic().lock().unwrap();
                logic.set_current_frame(130);
            }
            assert_eq!(tracker.get_cur_nemesis_id().unwrap(), Some(71002));

            // Strictly past 4 seconds expires and clears nemesis.
            {
                let mut logic = get_game_logic().lock().unwrap();
                logic.set_current_frame(131);
            }
            assert_eq!(tracker.get_cur_nemesis_id().unwrap(), None);
            assert_eq!(tracker.cur_nemesis_id, INVALID_ID);

            // Stealthed and neither detected nor disguised clears nemesis.
            {
                let mut logic = get_game_logic().lock().unwrap();
                logic.set_current_frame(10);
            }
            target
                .write()
                .unwrap()
                .set_status(ObjectStatusMaskType::STEALTHED, true);
            tracker.cur_nemesis_id = 71002;
            tracker.nemesis_timestamp = 10;
            assert_eq!(tracker.get_cur_nemesis_id().unwrap(), None);
            assert_eq!(tracker.cur_nemesis_id, INVALID_ID);

            // Stealthed + detected remains valid.
            target
                .write()
                .unwrap()
                .set_status(ObjectStatusMaskType::DETECTED, true);
            tracker.cur_nemesis_id = 71002;
            tracker.nemesis_timestamp = 10;
            assert_eq!(tracker.get_cur_nemesis_id().unwrap(), Some(71002));

            // Stealthed + disguised (not detected) remains valid.
            {
                let mut target_guard = target.write().unwrap();
                target_guard.set_status(ObjectStatusMaskType::DETECTED, false);
                target_guard.set_status(ObjectStatusMaskType::DISGUISED, true);
            }
            assert_eq!(tracker.get_cur_nemesis_id().unwrap(), Some(71002));

            // Effectively dead target clears nemesis.
            target.write().unwrap().set_effectively_dead(true);
            assert_eq!(tracker.get_cur_nemesis_id().unwrap(), None);
            assert_eq!(tracker.cur_nemesis_id, INVALID_ID);
        });
    }

    #[test]
    fn get_cur_nemesis_id_fails_closed_when_target_is_write_locked() {
        use crate::system::engine_stores::{new_for_world, with_active_stores};

        let stores = new_for_world();
        with_active_stores(&stores, || {
            let target = Arc::new(RwLock::new(Object::new_test(71003, 100.0)));
            {
                let mut logic = get_game_logic().lock().unwrap();
                logic.add_restored_object(Arc::clone(&target));
                logic.set_current_frame(0);
            }

            let mut tracker = TunnelTracker::new();
            tracker.cur_nemesis_id = 71003;
            tracker.nemesis_timestamp = 0;

            let _write_guard = target.write().unwrap();
            assert!(tracker.get_cur_nemesis_id().is_err());
            assert_eq!(tracker.cur_nemesis_id, 71003);
        });
    }

    #[test]
    fn get_cur_nemesis_id_fails_closed_when_game_logic_lock_is_poisoned() {
        use crate::system::engine_stores::{new_for_world, with_active_stores};

        let stores = new_for_world();
        with_active_stores(&stores, || {
            let mut tracker = TunnelTracker::new();
            tracker.cur_nemesis_id = 71004;
            tracker.nemesis_timestamp = 0;

            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _guard = get_game_logic().lock().unwrap();
                panic!("poison isolated test GameLogic mutex");
            }));

            assert!(tracker.get_cur_nemesis_id().is_err());
            assert_eq!(tracker.cur_nemesis_id, 71004);
        });
    }
}
