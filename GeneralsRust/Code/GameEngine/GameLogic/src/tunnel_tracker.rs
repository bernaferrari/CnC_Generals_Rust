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

    /// Number of contained objects.
    pub fn get_contain_count(&self) -> GameResult<u32> {
        Ok(self.contained_ids.len() as u32)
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
