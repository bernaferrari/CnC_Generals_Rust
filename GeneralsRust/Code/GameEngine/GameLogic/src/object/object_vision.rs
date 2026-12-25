//! Split-out inherent `vision, shroud, partition, visibility` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.

#![allow(unused_imports)]

use super::object_impl_imports::*;
use super::*;

impl Object {
    pub fn get_shroud_range(&self) -> Real {
        self.shroud_range
    }

    pub fn set_shroud_range(&mut self, range: Real) {
        self.shroud_range = range.max(0.0);
    }

    /// Get object vision range (sight distance in game units)
    pub fn get_vision_range(&self) -> f32 {
        self.vision_range as f32
    }

    /// Update vision range; matches the C++ Object API used by radar upgrades.
    pub fn set_vision_range(&mut self, range: f32) {
        self.vision_range = range.max(0.0);
    }

    /// Mark this object as having its vision "spied" by another player.
    ///
    /// C++ reference: `Object::setVisionSpiedByPlayer` (ref-counted per spying player).
    pub fn set_vision_spied_by_player(&mut self, spying_player_index: Int, on: Bool) {
        if self.set_vision_spied_state(spying_player_index, on) {
            self.handle_partition_cell_maintenance();
        }
    }

    /// Shared Object.cpp5222 ref-count edge, before the actual partition service.
    pub(crate) fn set_vision_spied_state(&mut self, spying_player_index: Int, on: Bool) -> bool {
        let Ok(idx) = usize::try_from(spying_player_index) else {
            return false;
        };
        self.vision_spies.update(idx, on)
    }

    /// Returns true if this object's vision is currently spied by `player_index`.
    pub fn is_vision_spied_by_player(&self, player_index: UnsignedInt) -> bool {
        self.vision_spies.contains(player_index as usize)
    }

    /// Check if this object is visible to a specific player (for rendering)
    /// Used by renderer to determine if object should be rendered
    pub fn is_visible_to_player(&self, player_id: UnsignedInt) -> bool {
        if player_id >= MAX_PLAYER_COUNT as UnsignedInt {
            return false;
        }
        self.visibility_flags[player_id as usize]
    }

    pub(super) fn look(&mut self) {
        if dual_world_registry_unavailable() {
            return;
        }
        self.with_active_world_vision(|object, services| object.partition_look(services));
    }

    pub(super) fn unlook(&mut self) {
        self.with_active_world_vision(|object, services| object.partition_unlook(services));
    }

    pub(super) fn shroud(&mut self) {
        self.with_active_world_vision(|object, services| object.partition_shroud(services));
    }

    pub(super) fn unshroud(&mut self) {
        self.with_active_world_vision(|object, services| object.partition_unshroud(services));
    }

    pub(super) fn add_value(&mut self) {
        self.with_active_world_vision(|object, services| {
            object.partition_add_value(services)
        });
    }

    pub(super) fn add_threat(&mut self) {
        self.with_active_world_vision(|object, services| {
            object.partition_add_threat(services)
        });
    }

    /// Handle partition cell maintenance
    /// Called when object position/visibility changes to refresh shroud and influence maps.
    pub fn handle_partition_cell_maintenance(&mut self) {
        self.with_active_world_vision(|object, services| {
            object.partition_maintenance(services)
        });
    }

    /// Update visibility flags for all players based on current ShroudManager state
    /// Called periodically by rendering system for efficiency
    pub fn update_visibility_for_all_players(&mut self, frame: UnsignedInt) -> Result<(), String> {
        use crate::object_manager::get_object_manager;
        use crate::system::shroud_manager::get_shroud_manager;

        // Skip if already updated this frame
        if self.last_visibility_update_frame == frame {
            return Ok(());
        }

        let shroud = get_shroud_manager();
        let shroud_mgr = shroud
            .lock()
            .map_err(|_| "ShroudManager poisoned".to_string())?;

        // Update visibility for all players
        for player_id in 0..MAX_PLAYER_COUNT {
            let visible = shroud_mgr.can_see_object(player_id as UnsignedInt, self.id);
            self.visibility_flags[player_id] = visible;
            // Default alpha: fully visible if seen, invisible otherwise
            self.visibility_alpha[player_id] = if visible { 1.0 } else { 0.0 };
        }

        self.last_visibility_update_frame = frame;
        Ok(())
    }

}
