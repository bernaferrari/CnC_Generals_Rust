//! TerrainLogic's standalone water effects and its simulation-owned regions.

use super::*;
use generals_sim::terrain::TerrainRegions;

impl TerrainLogic {
    pub fn regions(&self) -> &TerrainRegions {
        &self.map.regions
    }

    pub fn regions_mut(&mut self) -> &mut TerrainRegions {
        &mut self.map.regions
    }

    /// Check if point is underwater
    pub(crate) fn is_underwater(
        &self,
        x: f32,
        y: f32,
        water_z: Option<&mut f32>,
        terrain_z: Option<&mut f32>,
    ) -> bool {
        let Some(column) = self.map.regions.water_column_at(x, y, self.height_map()) else {
            // TerrainLogic.cpp:2128–2133 still reports an explicitly requested
            // terrain height on dry ground. Predicate-only callers can stop here.
            if let Some(tz) = terrain_z {
                *tz = self.get_ground_height(x, y, None);
            }
            return false;
        };

        if let Some(wz) = water_z {
            *wz = column.surface;
        }

        if let Some(tz) = terrain_z {
            *tz = column.ground;
        }
        column.submerged_height().is_some()
    }

    /// Check if cell is cliff
    pub fn is_cliff_cell(&self, x: f32, y: f32) -> bool {
        self.map.geometry.height_map.is_cliff_cell(x, y)
    }

    /// Terrain type name of the texture class at world position, matching C++
    /// `TheTerrainVisual->getTerrainTile` name resolution
    /// (`WorldHeightMap::getTerrainNameAt`). `None` when the map carries no
    /// BlendTileData or the tile resolves to no texture class — the same
    /// outcome as C++ returning a null `TerrainType`.
    pub(crate) fn terrain_texture_name_at(&self, x: f32, y: f32) -> Option<&str> {
        self.map.terrain_texture_name_at(x, y)
    }

    pub fn snapshot_dynamic_water_entries(&self) -> Vec<TerrainDynamicWaterSnapshotEntry> {
        self.map.regions.snapshot_dynamic_water_entries()
    }
}
