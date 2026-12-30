//! ZoneBlock implementation retained for `Code/Main/tests/path_dynamic_ownership.rs`.

use crate::common::ICoord2D;
use crate::locomotor::SURFACE_AIR;
use crate::path::{
    LocomotorSurfaceTypeMask, SURFACE_CLIFF, SURFACE_GROUND, SURFACE_RUBBLE, SURFACE_WATER,
    ZoneStorageType,
};

/// ZoneBlock structure matching C++ ZoneBlock class
#[derive(Debug)]
pub struct ZoneBlock {
    cell_origin: ICoord2D,
    first_zone: ZoneStorageType,
    num_zones: u16,
    zones_allocated: u16,
    ground_cliff_zones: Vec<ZoneStorageType>,
    ground_water_zones: Vec<ZoneStorageType>,
    ground_rubble_zones: Vec<ZoneStorageType>,
    crusher_zones: Vec<ZoneStorageType>,
    interacts_with_bridge: bool,
    marked_passable: bool,
}

impl Default for ZoneBlock {
    fn default() -> Self {
        Self::new()
    }
}

impl ZoneBlock {
    /// Create a new ZoneBlock
    pub fn new() -> Self {
        Self {
            cell_origin: ICoord2D::new(0, 0),
            first_zone: 0,
            num_zones: 0,
            zones_allocated: 0,
            ground_cliff_zones: Vec::new(),
            ground_water_zones: Vec::new(),
            ground_rubble_zones: Vec::new(),
            crusher_zones: Vec::new(),
            interacts_with_bridge: false,
            marked_passable: true,
        }
    }

    /// Get effective zone for given locomotor capabilities
    pub fn get_effective_zone(
        &self,
        acceptable_surfaces: LocomotorSurfaceTypeMask,
        crusher: bool,
        zone: ZoneStorageType,
    ) -> ZoneStorageType {
        if zone == 0 {
            return zone;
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

        if self.num_zones < 2 {
            return self.first_zone;
        }

        if zone < self.first_zone || zone >= self.first_zone + self.num_zones {
            return self.first_zone;
        }

        let mut zone_index = (zone - self.first_zone) as usize;

        if crusher && zone_index < self.crusher_zones.len() {
            let mapped = self.crusher_zones[zone_index];
            if mapped >= self.first_zone {
                zone_index = (mapped - self.first_zone) as usize;
            }
        }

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

        (zone_index as ZoneStorageType) + self.first_zone
    }
}
