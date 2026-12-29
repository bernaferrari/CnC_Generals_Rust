//! Split-out inherent `vision, shroud, partition, visibility` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.

#![allow(unused_imports)]

use super::object_impl_imports::*;
use super::*;

impl ObjectVision {
    pub(super) fn new(template: &dyn ThingTemplate) -> Self {
        // C++ Object.cpp:283–289 defaults the clearing radius to this exact sight range.
        let range = template.calc_vision_range();
        let clearing_range = template.calc_shroud_clearing_range();
        Self {
            sightings: Default::default(),
            spies: Default::default(),
            range,
            clearing_range: if clearing_range < 0.0 {
                range
            } else {
                clearing_range
            },
            shroud_range: 0.0,
            visible: [true; MAX_PLAYER_COUNT],
            observed_frame: None,
        }
    }
}

impl Object {
    pub fn get_shroud_range(&self) -> Real {
        self.vision.shroud_range
    }

    pub fn set_shroud_range(&mut self, range: Real) {
        self.vision.shroud_range = range.max(0.0);
    }

    /// Get object vision range (sight distance in game units)
    pub fn get_vision_range(&self) -> f32 {
        self.vision.range
    }

    /// Update vision range; matches the C++ Object API used by radar upgrades.
    pub fn set_vision_range(&mut self, range: f32) {
        self.vision.range = range.max(0.0);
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
        self.vision.spies.update(idx, on)
    }

    /// Returns true if this object's vision is currently spied by `player_index`.
    pub fn is_vision_spied_by_player(&self, player_index: UnsignedInt) -> bool {
        self.vision.spies.contains(player_index as usize)
    }

    /// Check if this object is visible to a specific player (for rendering)
    /// Used by renderer to determine if object should be rendered
    pub fn is_visible_to_player(&self, player_id: UnsignedInt) -> bool {
        if player_id >= MAX_PLAYER_COUNT as UnsignedInt {
            return false;
        }
        self.vision.visible[player_id as usize]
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
        self.with_active_world_vision(|object, services| object.partition_add_value(services));
    }

    pub(super) fn add_threat(&mut self) {
        self.with_active_world_vision(|object, services| object.partition_add_threat(services));
    }

    /// Handle partition cell maintenance
    /// Called when object position/visibility changes to refresh shroud and influence maps.
    pub fn handle_partition_cell_maintenance(&mut self) {
        self.with_active_world_vision(|object, services| object.partition_maintenance(services));
    }

    /// Update visibility flags for all players based on current ShroudManager state
    /// Called periodically by rendering system for efficiency
    pub fn update_visibility_for_all_players(&mut self, frame: UnsignedInt) -> Result<(), String> {
        // Skip if already updated this frame
        if self.vision.observed_frame == Some(frame) {
            return Ok(());
        }

        let services = self
            .observation_services()
            .ok_or_else(|| "Object visibility requires a live world".to_owned())?;
        let shroud_mgr = services
            .shroud()
            .lock()
            .map_err(|_| "ShroudManager poisoned".to_string())?;

        self.vision.visible =
            std::array::from_fn(|player| shroud_mgr.can_see_object(player as UnsignedInt, self.id));
        self.vision.observed_frame = Some(frame);
        Ok(())
    }
}
