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

    /// Check if cell is cliff
    pub fn is_cliff_cell(&self, x: f32, y: f32) -> bool {
        self.map.geometry.height_map.is_cliff_cell(x, y)
    }

    pub fn snapshot_dynamic_water_entries(&self) -> Vec<TerrainDynamicWaterSnapshotEntry> {
        self.map.regions.snapshot_dynamic_water_entries()
    }
}
