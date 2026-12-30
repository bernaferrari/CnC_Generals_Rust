//! PathfindZoneManager implementation retained for `Code/Main/tests/path_dynamic_ownership.rs`.

use super::ZoneBlock;
use crate::common::ICoord2D;
use crate::locomotor::SURFACE_AIR;
use crate::path::{
    LocomotorSurfaceTypeMask, SURFACE_CLIFF, SURFACE_GROUND, SURFACE_RUBBLE, SURFACE_WATER,
    ZoneStorageType,
};

const UNINITIALIZED_ZONE: ZoneStorageType = 0;

/// PathfindZoneManager structure matching C++ PathfindZoneManager class
#[derive(Debug)]
pub struct PathfindZoneManager {
    block_of_zone_blocks: Vec<ZoneBlock>,
    zone_block_extent: ICoord2D,
    max_zone: ZoneStorageType,
    next_frame_to_calculate_zones: u32,
    zones_allocated: u16,
    ground_cliff_zones: Vec<ZoneStorageType>,
    ground_water_zones: Vec<ZoneStorageType>,
    ground_rubble_zones: Vec<ZoneStorageType>,
    terrain_zones: Vec<ZoneStorageType>,
    crusher_zones: Vec<ZoneStorageType>,
    hierarchical_zones: Vec<ZoneStorageType>,
}

impl Default for PathfindZoneManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PathfindZoneManager {
    /// Create a new PathfindZoneManager
    pub fn new() -> Self {
        Self {
            block_of_zone_blocks: Vec::new(),
            zone_block_extent: ICoord2D::new(0, 0),
            max_zone: 0,
            next_frame_to_calculate_zones: 0,
            zones_allocated: 0,
            ground_cliff_zones: Vec::new(),
            ground_water_zones: Vec::new(),
            ground_rubble_zones: Vec::new(),
            terrain_zones: Vec::new(),
            crusher_zones: Vec::new(),
            hierarchical_zones: Vec::new(),
        }
    }

    /// Get effective zone for given locomotor capabilities
    pub fn get_effective_zone(
        &self,
        acceptable_surfaces: LocomotorSurfaceTypeMask,
        crusher: bool,
        zone: ZoneStorageType,
    ) -> ZoneStorageType {
        if zone > self.max_zone {
            debug_assert!(
                zone <= self.max_zone,
                "Invalid zone {} > max {}",
                zone,
                self.max_zone
            );
            return UNINITIALIZED_ZONE;
        }
        if (acceptable_surfaces & SURFACE_AIR) != 0 {
            return 1;
        }

        if (acceptable_surfaces & SURFACE_GROUND) != 0
            && (acceptable_surfaces & SURFACE_WATER) != 0
            && (acceptable_surfaces & SURFACE_CLIFF) != 0
        {
            return 1;
        }

        let mut zone = zone;

        if zone == 0 {
            return 0;
        }
        if crusher {
            let index = zone as usize;
            if index < self.crusher_zones.len() {
                zone = self.crusher_zones[index];
            }
        }

        let zone_index = zone as usize;

        if (acceptable_surfaces & SURFACE_GROUND) != 0
            && (acceptable_surfaces & SURFACE_CLIFF) != 0
            && zone_index < self.ground_cliff_zones.len()
        {
            return self.ground_cliff_zones[zone_index];
        }

        if (acceptable_surfaces & SURFACE_GROUND) != 0
            && (acceptable_surfaces & SURFACE_WATER) != 0
            && zone_index < self.ground_water_zones.len()
        {
            return self.ground_water_zones[zone_index];
        }

        if (acceptable_surfaces & SURFACE_GROUND) != 0
            && (acceptable_surfaces & SURFACE_RUBBLE) != 0
            && zone_index < self.ground_rubble_zones.len()
        {
            return self.ground_rubble_zones[zone_index];
        }

        if (acceptable_surfaces & SURFACE_CLIFF) != 0 && (acceptable_surfaces & SURFACE_WATER) != 0
        {
            debug_assert!(false, "Cliff+water-only locomotor sets not supported yet.");
        }

        if zone_index < self.hierarchical_zones.len() {
            self.hierarchical_zones[zone_index]
        } else {
            zone
        }
    }
}
