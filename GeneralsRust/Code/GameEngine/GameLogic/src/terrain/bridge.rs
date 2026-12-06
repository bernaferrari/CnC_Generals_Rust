//! TerrainLogic bridge behavior.

use super::*;

impl TerrainLogic {
    pub(crate) fn bridge_info_from_object(bridge_obj: &Object) -> BridgeInfo {
        let position = *bridge_obj.get_position();
        let angle = bridge_obj.get_orientation();
        let geometry = bridge_obj.get_geometry_info();
        BridgeInfo::from_landmark(
            position,
            angle,
            geometry.get_major_radius(),
            geometry.get_minor_radius(),
            bridge_obj.get_id(),
        )
    }
}
