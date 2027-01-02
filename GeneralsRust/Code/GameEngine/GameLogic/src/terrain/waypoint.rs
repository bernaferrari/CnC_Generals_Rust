//! Terrain waypoint and trigger admission adapters.

use super::*;

impl TerrainLogic {
    pub fn waypoints(&self) -> &WaypointGraph<AsciiString> {
        &self.map.waypoints
    }

    // ============================================================================
    // TRIGGER AREA METHODS
    // Matches C++ ThePolygonTriggerListPtr interface
    // ============================================================================

    /// Get trigger area by name
    /// Matches C++ ThePolygonTriggerListPtr->getPolygonTriggerByName
    pub fn get_trigger_area_by_name(&self, name: &str) -> Option<&PolygonTrigger> {
        self.map.regions.triggers().get_by_name(name)
    }

    /// Get all trigger areas
    pub fn get_trigger_areas(&self) -> &PolygonTriggerList {
        self.map.regions.triggers()
    }
}
