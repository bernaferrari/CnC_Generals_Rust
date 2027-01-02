//! Split-out inherent `vision, shroud, partition, visibility` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.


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
    pub(crate) fn get_shroud_range(&self) -> Real {
        self.vision.shroud_range
    }

    /// Get object vision range (sight distance in game units)
    pub(crate) fn get_vision_range(&self) -> f32 {
        self.vision.range
    }

    /// Update vision range; matches the C++ Object API used by radar upgrades.
    pub(crate) fn set_vision_range(&mut self, range: f32) {
        self.vision.range = range.max(0.0);
    }

    /// Handle partition cell maintenance
    /// Called when object position/visibility changes to refresh shroud and influence maps.
    pub(crate) fn handle_partition_cell_maintenance(&mut self) {
        self.with_active_world_vision(|object, services| object.partition_maintenance(services));
    }
}
