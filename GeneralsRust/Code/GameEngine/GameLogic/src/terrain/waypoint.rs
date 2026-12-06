//! Terrain waypoint and trigger admission adapters.

use super::*;

impl TerrainLogic {
    pub fn waypoints(&self) -> &WaypointGraph<AsciiString> {
        &self.waypoints
    }

    pub(super) fn add_waypoint_from_map(&mut self, waypoint: &MapWaypoint) {
        let mut location = Coord3D::new(
            waypoint.location.x,
            waypoint.location.y,
            waypoint.location.z,
        );
        location.z = self.get_ground_height(location.x, location.y, None);
        let new_waypoint = Waypoint::new(
            waypoint.id,
            AsciiString::from(waypoint.name.as_str()),
            &location,
            AsciiString::from(waypoint.path_label1.as_str()),
            AsciiString::from(waypoint.path_label2.as_str()),
            AsciiString::from(waypoint.path_label3.as_str()),
            waypoint.bi_directional,
        );

        self.waypoints.prepend(new_waypoint);
    }

    pub(super) fn add_waypoint_link(&mut self, from: WaypointID, to: WaypointID) {
        self.waypoints.add_link(from, to);
    }

    #[cfg(test)]
    pub(crate) fn admit_waypoint_from_map_for_test(&mut self, waypoint: &MapWaypoint) {
        self.add_waypoint_from_map(waypoint);
    }

    #[cfg(test)]
    pub(crate) fn admit_waypoint_link_for_test(&mut self, from: WaypointID, to: WaypointID) {
        self.add_waypoint_link(from, to);
    }

    // ============================================================================
    // TRIGGER AREA METHODS
    // Matches C++ ThePolygonTriggerListPtr interface
    // ============================================================================

    /// Get trigger area by name
    /// Matches C++ ThePolygonTriggerListPtr->getPolygonTriggerByName
    pub fn get_trigger_area_by_name(&self, name: &str) -> Option<&PolygonTrigger> {
        self.regions.triggers().get_by_name(name)
    }

    /// Get mutable trigger area by name
    pub fn get_trigger_area_by_name_mut(&mut self, name: &str) -> Option<&mut PolygonTrigger> {
        self.regions.triggers_mut().get_by_name_mut(name)
    }

    /// Get all trigger areas
    pub fn get_trigger_areas(&self) -> &PolygonTriggerList {
        self.regions.triggers()
    }

    /// Get mutable trigger areas list
    pub fn get_trigger_areas_mut(&mut self) -> &mut PolygonTriggerList {
        self.regions.triggers_mut()
    }

    /// Replace this map's ordered trigger table and its derived water handles.
    /// PolygonTrigger.cpp:111 clears the old list before appending every row.
    /// Duplicate name/ID lookups keep the first row; no name-based filtering.
    pub fn replace_trigger_areas(&mut self, triggers: impl IntoIterator<Item = PolygonTrigger>) {
        self.replace_trigger_areas_with_registration(triggers, true);
    }

    /// Main owns the polygon table through its receiving TerrainLogic. No
    /// standalone scripting tracker is published during candidate admission.
    pub fn replace_receiving_trigger_areas(
        &mut self,
        triggers: impl IntoIterator<Item = PolygonTrigger>,
    ) {
        self.replace_trigger_areas_with_registration(triggers, false);
    }

    fn replace_trigger_areas_with_registration(
        &mut self,
        triggers: impl IntoIterator<Item = PolygonTrigger>,
        standalone: bool,
    ) {
        self.regions.clear_triggers();
        for trigger in triggers {
            self.add_trigger_area_with_registration(trigger, standalone);
        }
    }

    /// Add a trigger area
    pub fn add_trigger_area(&mut self, trigger: PolygonTrigger) {
        self.add_trigger_area_with_registration(trigger, true);
    }

    fn add_trigger_area_with_registration(&mut self, trigger: PolygonTrigger, standalone: bool) {
        let trigger_name = trigger.get_trigger_name().to_string();
        self.regions.add_trigger(trigger);

        if !standalone {
            return;
        }
        let area_tracker = crate::scripting::engine::get_area_tracker();
        if let Err(err) = area_tracker.register_polygon_area(&trigger_name) {
            log::warn!(
                "Failed to register polygon trigger area '{}' with script tracker: {}",
                trigger_name,
                err
            );
        }
    }
}
