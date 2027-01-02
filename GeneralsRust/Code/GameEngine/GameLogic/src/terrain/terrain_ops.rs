//! TerrainLogic terrain ops behavior.

use super::*;

impl TerrainLogic {
    pub fn geometry(&self) -> &TerrainGeometry<AsciiString> {
        &self.map.geometry
    }

    pub fn height_map(&self) -> &generals_sim::terrain::TerrainHeightMap {
        &self.map.geometry.height_map
    }

    pub fn height_map_mut(&mut self) -> &mut generals_sim::terrain::TerrainHeightMap {
        &mut self.map.geometry.height_map
    }

    pub fn height_revision(&self) -> u64 {
        self.map.geometry.height_map.revision()
    }
    pub fn logic_height_map_border_size(&self) -> i32 {
        self.map.geometry.height_map.border_size()
    }

    /// Get active boundary
    pub fn get_active_boundary(&self) -> i32 {
        self.map.geometry.boundaries.active()
    }

    /// C++ `WorldHeightMap` extent used by `W3DTerrainVisual::xfer` v>=2.
    pub fn logic_height_map_extents(&self) -> (i32, i32) {
        self.map.geometry.height_map.extents()
    }

    /// Raw logic-height bytes (`m_logicHeightMap->getDataPtr()`).
    pub fn logic_height_map_bytes(&self) -> &[u8] {
        self.map.geometry.height_map.samples()
    }

    /// Restore only the terrain value for a detached load candidate. The
    /// caller must restore that candidate's partition, shroud and objects
    /// from the same snapshot; no ambient world is notified here.
    pub fn restore_active_boundary_from_snapshot(&mut self, boundary: i32) {
        self.map.geometry.boundaries.restore(boundary);
    }

    pub fn flatten_terrain_box_at_with_effects(
        &mut self,
        x: f32,
        y: f32,
        angle: f32,
        halfsize_x: f32,
        halfsize_y: f32,
        effect: &mut impl FnMut(TerrainHeightChange),
    ) -> Result<(), String> {
        self.map.geometry.height_map
            .flatten_terrain_box_at_with_effects(x, y, angle, halfsize_x, halfsize_y, effect)
    }

    pub fn flatten_terrain_at_with_effects(
        &mut self,
        x: f32,
        y: f32,
        radius: f32,
        effect: &mut impl FnMut(TerrainHeightChange),
    ) -> Result<(), String> {
        self.map.geometry.height_map
            .flatten_terrain_at_with_effects(x, y, radius, effect)
    }

    /// Apply one strict lower-write and notify only after canonical bytes and
    /// cliff bits have changed. The sink belongs to the driving world.
    pub fn set_raw_map_height_with_effects(
        &mut self,
        x: i32,
        y: i32,
        height: i32,
        effect: &mut impl FnMut(TerrainHeightChange),
    ) {
        self.map.geometry.height_map
            .set_raw_map_height_with_effects(x, y, height, effect);
    }
}

// Legacy native compatibility delivery. Main flatten_and_snap still reaches
// this wrapper; explicit receiving native effects remain tracked by hq-x3l7v.
