//! Admission of a decoded map to its receiving simulation terrain.
use crate::terrain::{
    BridgeInfo, MAP_XY_FACTOR, TerrainGeometry, TerrainHeightMap, TerrainRegions, Waypoint,
    WaypointGraph,
};
use game_engine::common::{ascii_string::AsciiString, dict::Dict, ini::ini_game_data::GlobalData};
use game_engine::map_data::{BridgeData, MapData, MapWaypoint};
use glam::{Vec2, Vec3};

/// Packed per-cell tile indices and their texture class ranges, admitted from the
/// map's BlendTileData chunk. Matches the `WorldHeightMap` state behind
/// `getTerrainNameAt`.
#[derive(Default)]
pub struct TerrainTextureTiles {
    /// One packed tile index per full-grid cell (border included), row-major.
    tile_ndxes: Vec<i16>,
    /// `[first_tile, first_tile + num_tiles)` ranges naming each terrain type.
    classes: Vec<(i32, i32, String)>,
}

impl TerrainTextureTiles {
    /// C++ `WorldHeightMap::getTerrainNameAt`: floor to the full grid cell, clamp
    /// to map bounds, unpack the tile index (four grids share one tile), then
    /// resolve the containing texture class range. Anything outside the admitted
    /// arrays resolves to no name, matching the empty-string fallback.
    pub fn terrain_name_at(
        &self,
        x: f32,
        y: f32,
        width: i32,
        height: i32,
        border: i32,
    ) -> Option<&str> {
        if width <= 0 || height <= 0 || self.tile_ndxes.len() != (width * height) as usize {
            return None;
        }
        let x_index = ((x / MAP_XY_FACTOR).floor() as i32 + border).clamp(0, width - 1);
        let y_index = ((y / MAP_XY_FACTOR).floor() as i32 + border).clamp(0, height - 1);
        let ndx = (y_index * width + x_index) as usize;
        let tile_ndx = i32::from(self.tile_ndxes[ndx]) >> 2;
        self.classes
            .iter()
            .find(|(first, count, _)| tile_ndx >= *first && tile_ndx < *first + *count)
            .map(|(_, _, name)| name.as_str())
    }
}

#[derive(Default)]
pub struct TerrainMap {
    pub geometry: TerrainGeometry<AsciiString>,
    pub waypoints: WaypointGraph<AsciiString>,
    pub regions: TerrainRegions,
    authored_bridges: Vec<BridgeData>,
    texture_tiles: TerrainTextureTiles,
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
        // C++ WorldHeightMap.cpp:1083-1098 — v7/v8 maps keep the authored
        // passable/impassable bitmap; pre-v7 maps re-derive it from heights.
        if let Some(bits) = &map.cell_cliff_state {
            self.geometry.height_map.admit_authored_cliff_state(bits);
        }
        self.admit_texture_tiles(&map.tile_ndxes, &map.texture_classes);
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

    /// Admit BlendTileData packed tile indices and texture classes. Arrays that
    /// do not cover the full bordered height grid leave the lookup empty, the
    /// same outcome as C++ failing the terrain-name lookup.
    fn admit_texture_tiles(
        &mut self,
        tile_ndxes: &[i16],
        texture_classes: &[game_engine::map_data::MapTextureClass],
    ) {
        let (width, height) = self.geometry.height_map.extents();
        let expected = (width.max(0) as usize).saturating_mul(height.max(0) as usize);
        if expected == 0 || tile_ndxes.len() != expected {
            self.texture_tiles = TerrainTextureTiles::default();
            return;
        }
        self.texture_tiles = TerrainTextureTiles {
            tile_ndxes: tile_ndxes.to_vec(),
            classes: texture_classes
                .iter()
                .map(|class| (class.first_tile, class.num_tiles, class.name.clone()))
                .collect(),
        };
    }

    /// C++ `WorldHeightMap::getTerrainNameAt` over the admitted BlendTileData.
    pub fn terrain_texture_name_at(&self, x: f32, y: f32) -> Option<&str> {
        let (width, height) = self.geometry.height_map.extents();
        self.texture_tiles.terrain_name_at(
            x,
            y,
            width,
            height,
            self.geometry.height_map.border_size(),
        )
    }

    pub fn reset(&mut self) {
        self.geometry.height_map.clear();
        self.geometry.boundaries.clear();
        self.waypoints.clear();
        self.geometry.bridges.clear();
        self.regions.reset();
        self.authored_bridges.clear();
        self.texture_tiles = TerrainTextureTiles::default();
        self.geometry.bridges.begin_damage_frame();
    }
}
