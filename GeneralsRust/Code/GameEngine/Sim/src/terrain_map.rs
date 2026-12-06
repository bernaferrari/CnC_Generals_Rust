//! Admission of a decoded map to its receiving simulation terrain.
use crate::terrain::{
    BridgeInfo, TerrainGeometry, TerrainHeightMap, TerrainRegions, Waypoint, WaypointGraph,
};
use game_engine::common::{ascii_string::AsciiString, dict::Dict, ini::ini_game_data::GlobalData};
use game_engine::map_data::{BridgeData, MapData, MapWaypoint};
use glam::{Vec2, Vec3};

#[derive(Default)]
pub struct TerrainMap {
    pub geometry: TerrainGeometry<AsciiString>,
    pub waypoints: WaypointGraph<AsciiString>,
    pub regions: TerrainRegions,
    authored_bridges: Vec<BridgeData>,
}

impl TerrainMap {
    /// Validate map heights before the caller resets map-scoped state.
    pub fn validate_geometry(map: &MapData) -> Result<(), String> {
        TerrainHeightMap::map_dimensions(
            map.width,
            map.height,
            map.border_size,
            map.heightmap.len(),
        )
        .map(|_| ())
    }

    /// Admit a decoded map with bridge endpoints resting on the terrain.
    pub fn admit_authored(
        &mut self,
        map: MapData,
    ) -> Result<Vec<(BridgeInfo, AsciiString)>, String> {
        self.admit(map, true)
    }

    /// Admit decoded geometry with the original heights of supplied bridge endpoints.
    pub fn admit_geometry(
        &mut self,
        map: MapData,
    ) -> Result<Vec<(BridgeInfo, AsciiString)>, String> {
        self.admit(map, false)
    }

    fn admit(
        &mut self,
        map: MapData,
        conform_bridge_endpoints: bool,
    ) -> Result<Vec<(BridgeInfo, AsciiString)>, String> {
        self.geometry
            .height_map
            .admit(map.width, map.height, map.border_size, map.heightmap)?;
        self.geometry.boundaries.replace(map.boundaries);
        self.regions
            .admit_grid_handle(map.water_height, self.geometry.extent_including_border());
        self.regions.replace_triggers(map.polygon_triggers);
        self.waypoints.clear();
        for waypoint in &map.waypoints {
            self.admit_waypoint(waypoint);
        }
        for (from, to) in map.waypoint_links {
            self.waypoints.add_link(from, to);
        }

        self.geometry.bridges.clear();
        self.authored_bridges = map.bridges;
        if conform_bridge_endpoints {
            // W3DBridgeBuffer::loadBridges samples terrain before allocating layers.
            const BRIDGE_FLOAT_AMT: f32 = 0.25;
            let heights = &self.geometry.height_map;
            for bridge in &mut self.authored_bridges {
                bridge.from.z = heights.get_ground_height(bridge.from.x, bridge.from.y, None)
                    + BRIDGE_FLOAT_AMT;
                bridge.to.z =
                    heights.get_ground_height(bridge.to.x, bridge.to.y, None) + BRIDGE_FLOAT_AMT;
                bridge.height = (bridge.from.z + bridge.to.z) / 2.0;
            }
        }

        // Reserve live layers in authored order. The caller prepends each admitted span.
        Ok(self
            .authored_bridges
            .iter()
            .enumerate()
            .filter_map(|(index, bridge)| {
                let [from_left, from_right, to_right, to_left, ..] = bridge.polygon.as_slice()
                else {
                    return None;
                };
                let polygon = [from_left, from_right, to_right, to_left]
                    .map(|point| Vec2::new(point.x, point.y));
                BridgeInfo::from_authored(
                    bridge.from,
                    bridge.to,
                    bridge.width,
                    polygon,
                    index as i32,
                )
                .map(|info| (info, AsciiString::from(bridge.template_name.as_str())))
            })
            .collect())
    }

    pub fn admit_waypoint(&mut self, waypoint: &MapWaypoint) {
        let height = self.geometry.height_map.get_ground_height(
            waypoint.location.x,
            waypoint.location.y,
            None,
        );
        let location = Vec3::new(waypoint.location.x, waypoint.location.y, height);
        self.waypoints.prepend(Waypoint::new(
            waypoint.id,
            AsciiString::from(waypoint.name.as_str()),
            &location,
            AsciiString::from(waypoint.path_label1.as_str()),
            AsciiString::from(waypoint.path_label2.as_str()),
            AsciiString::from(waypoint.path_label3.as_str()),
            waypoint.bi_directional,
        ));
    }

    /// Complete newMap on the receiving model before the host delivers water to the renderer.
    pub fn finalize(&mut self, map_name: &str, definitions: Option<&GlobalData>) -> bool {
        let heights = &self.geometry.height_map;
        self.waypoints
            .resample_ground(|x, y| heights.get_ground_height(x, y, None));
        let enable_water_grid = self.waypoints.by_name("WaveGuide1").is_some();
        self.regions
            .configure_map_grid(enable_water_grid, map_name, definitions)
    }

    /// Properties from POINT1 are applied to the live bridge actor after creation.
    pub fn authored_bridge_properties(&self, bridge_index: i32) -> Option<&Dict> {
        let index = usize::try_from(bridge_index).ok()?;
        self.authored_bridges
            .get(index)
            .map(|bridge| &bridge.properties)
    }

    pub fn authored_bridges(&self) -> &[BridgeData] {
        &self.authored_bridges
    }

    pub fn reset(&mut self) {
        self.geometry.height_map.clear();
        self.geometry.boundaries.clear();
        self.waypoints.clear();
        self.geometry.bridges.clear();
        self.regions.reset();
        self.authored_bridges.clear();
        self.geometry.bridges.begin_damage_frame();
    }
}
