//! Terrain waypoint and trigger admission adapters.

use super::*;

impl TerrainLogic {
    pub fn waypoints(&self) -> &WaypointGraph<AsciiString> {
        &self.map.waypoints
    }

    #[cfg(test)]
    pub(crate) fn admit_waypoint_from_map_for_test(&mut self, waypoint: &MapWaypoint) {
        self.map.admit_waypoint(waypoint);
    }

    #[cfg(test)]
    pub(crate) fn admit_waypoint_link_for_test(&mut self, from: WaypointID, to: WaypointID) {
        self.map.waypoints.add_link(from, to);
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

    /// Get mutable trigger area by name
    pub fn get_trigger_area_by_name_mut(&mut self, name: &str) -> Option<&mut PolygonTrigger> {
        self.map.regions.triggers_mut().get_by_name_mut(name)
    }

    /// Get all trigger areas
    pub fn get_trigger_areas(&self) -> &PolygonTriggerList {
        self.map.regions.triggers()
    }

    /// Get mutable trigger areas list
    pub fn get_trigger_areas_mut(&mut self) -> &mut PolygonTriggerList {
        self.map.regions.triggers_mut()
    }

    /// The standalone script engine tracks map polygons by name.
    pub(super) fn register_map_trigger_areas(&self) {
        for trigger in self.regions().triggers().get_triggers() {
            Self::register_polygon_area(trigger.get_trigger_name().as_str());
        }
    }

    pub fn add_trigger_area(&mut self, trigger: PolygonTrigger) {
        let name = trigger.get_trigger_name().clone();
        self.map.regions.add_trigger(trigger);
        Self::register_polygon_area(name.as_str());
    }

    fn register_polygon_area(name: &str) {
        let area_tracker = crate::scripting::engine::get_area_tracker();
        if let Err(err) = area_tracker.register_polygon_area(name) {
            log::warn!("Failed to register polygon trigger area '{name}' with script tracker: {err}");
        }
    }
}
