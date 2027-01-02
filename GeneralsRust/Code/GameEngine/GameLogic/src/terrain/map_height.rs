//! TerrainLogic map height behavior.

use super::*;

impl TerrainLogic {
    pub(crate) fn new() -> Self {
        Self {
            map: TerrainMap::default(),
            filename_string: String::new().into(),
            query_load_pending: false,
        }
    }

    pub fn map_state(&self) -> &TerrainMap {
        &self.map
    }

    pub fn map_state_mut(&mut self) -> &mut TerrainMap {
        &mut self.map
    }

    /// Get map extent including border in world coordinates.
    pub fn get_extent_including_border(&self) -> Region3D {
        self.map.geometry.extent_including_border()
    }

    /// Get largest pathfind boundary in world coordinates.
    ///
    /// C++ terrains always carry authored boundaries, so the extent is never
    /// degenerate there. A boundary-less admitted height map (headless
    /// fixtures) falls back to the including-border extent, matching the
    /// helper semantics in helpers/math.rs; otherwise the pathfinder grid
    /// allocates 1x1 and every cell lookup fails.
    pub fn get_maximum_pathfind_extent(&self) -> Region3D {
        let extent = self.map.geometry.maximum_pathfind_extent();
        if extent.hi.x > extent.lo.x && extent.hi.y > extent.lo.y {
            extent
        } else {
            self.map.geometry.extent_including_border()
        }
    }

    /// C++ TerrainLogic::getExtent returns the playable area.
    pub fn get_extent(&self) -> Region3D {
        self.map.geometry.extent()
    }

    /// Resolve a saved boundary without selecting it or mutating a session.
    pub fn extent_for_saved_boundary(&self, index: i32) -> Option<Region3D> {
        self.map.geometry.extent_for_saved_boundary(index)
    }

    /// Set source map filename used by `get_source_filename()`.
    ///
    /// C++ parity: `TerrainLogic::loadMap()` stores `m_filenameString` before
    /// finalization and client notification paths consume that value.
    pub fn set_source_filename(&mut self, filename: AsciiString) {
        self.filename_string = filename;
    }

    pub fn has_height_map(&self) -> bool {
        self.map.geometry.height_map.has_height_map()
    }
    /// Get ground height at position
    pub fn get_ground_height(&self, x: f32, y: f32, normal: Option<&mut Coord3D>) -> f32 {
        self.map.geometry.height_map.get_ground_height(x, y, normal)
    }

    /// Get layer height at position
    pub fn get_layer_height(
        &self,
        x: f32,
        y: f32,
        layer: PathfindLayerEnum,
        normal: Option<&mut Coord3D>,
        clip: bool,
    ) -> f32 {
        let mut ground_normal = Coord3D::new(0.0, 0.0, 1.0);
        let height = self.get_ground_height(x, y, Some(&mut ground_normal));

        if layer != PathfindLayerEnum::Ground {
            let pos = Coord3D::new(x, y, height);

            if let Some(bridge) = self.find_bridge_layer_at(&pos, layer, clip) {
                let mut bridge_normal = Coord3D::new(0.0, 0.0, 1.0);
                let bridge_height = bridge.get_bridge_height(&pos, Some(&mut bridge_normal));
                if bridge_height > height {
                    if let Some(out) = normal {
                        *out = bridge_normal;
                    }
                    return bridge_height;
                }
            }
        }

        if let Some(out) = normal {
            *out = ground_normal;
        }
        height
    }

    /// Find closest edge point
    pub fn find_closest_edge_point(&self, closest_to: &Coord3D) -> Coord3D {
        // C++ TerrainLogic.cpp:2036-2079 uses getExtent() (active boundary),
        // not getMaximumPathfindExtent(). W3DTerrainLogic.cpp:176-193.
        let extent = self.get_extent();
        let distances = [
            (closest_to.y - extent.lo.y).abs(), // top
            (closest_to.x - extent.hi.x).abs(), // right
            (closest_to.y - extent.hi.y).abs(), // bottom
            (closest_to.x - extent.lo.x).abs(), // left
        ];
        let mut best_index = 0usize;
        let mut best_distance = distances[0];
        for (idx, distance) in distances.iter().copied().enumerate().skip(1) {
            if distance < best_distance {
                best_distance = distance;
                best_index = idx;
            }
        }

        let mut ret = *closest_to;
        match best_index {
            0 => ret.y = extent.lo.y,
            1 => ret.x = extent.hi.x,
            2 => ret.y = extent.hi.y,
            _ => ret.x = extent.lo.x,
        }
        ret.z = self.get_ground_height(ret.x, ret.y, None);
        ret
    }

    pub fn find_farthest_edge_point(&self, farthest_from: &Coord3D) -> Coord3D {
        // C++ TerrainLogic.cpp:2088-2110 uses getExtent() (active boundary).
        let extent = self.get_extent();
        let width = extent.hi.x - extent.lo.x;
        let height = extent.hi.y - extent.lo.y;

        let mut ret = *farthest_from;
        if farthest_from.x < width * 0.5 {
            ret.x = extent.hi.x;
        } else {
            ret.x = extent.lo.x;
        }

        if farthest_from.y < height * 0.5 {
            ret.y = extent.hi.y;
        } else {
            ret.y = extent.lo.y;
        }

        ret.z = self.get_ground_height(ret.x, ret.y, None);
        ret
    }

    /// Get source filename
    pub fn get_source_filename(&self) -> &AsciiString {
        &self.filename_string
    }
}

impl Default for TerrainLogic {
    fn default() -> Self {
        Self::new()
    }
}
