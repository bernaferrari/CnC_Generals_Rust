//! Typed terrain state carried by the offline save archive.
//!
//! The record covers the water grid, height map and ordered trees from C++
//! W3DTerrainVisual::xfer, plus the client scorch overlay.

use crate::terrain::scorch_mesh::ScorchMark;
use crate::terrain::tree_buffer::{MAX_TREES, TreeRandom, TreeSaveRecord};
pub use generals_sim::terrain::WaterGridCellSnapshot as TerrainWaterCellArchive;
use generals_sim::terrain::{TerrainHeightMap, WaterGridState};
use glam::Mat4;
use serde::{Deserialize, Serialize};

/// Validated against the receiving map before applying any terrain effects.
#[derive(Debug, Clone)]
pub struct PreparedTerrainVisual {
    grid: WaterGridState,
    heights: Vec<u8>,
    tree_records: Vec<TreeSaveRecord>,
    scorches: Option<Vec<ScorchMark>>,
}
impl PreparedTerrainVisual {
    pub fn grid(&self) -> &WaterGridState {
        &self.grid
    }
    pub fn heights(&self) -> &[u8] {
        &self.heights
    }
    /// Saved tree rows in admission order, including deleted entries.
    pub fn tree_records(&self) -> &[TreeSaveRecord] {
        &self.tree_records
    }
    pub fn scorches(&self) -> Option<&[ScorchMark]> {
        self.scorches.as_deref()
    }

    /// Apply only to the receiving native owner after logical admission commits.
    pub fn apply_native(
        &self,
        visual: &mut crate::terrain::terrain_visual::TerrainVisualImpl,
        tree_random: &mut impl TreeRandom,
    ) {
        visual.admit_water_state(&self.grid);
        visual.apply_logic_height_map_bytes(&self.heights);
        visual
            .tree_buffer_mut()
            .load_records_with_rng(self.tree_records(), tree_random);
        if let Some(marks) = &self.scorches {
            visual.clear_scorches();
            for mark in marks {
                visual.add_scorch(mark.location, mark.radius, mark.scorch_type);
            }
        }
    }
}

/// Typed terrain-visual continuation stored by the versioned save archive.
/// Height bytes hold the logical height-map grid. Sparse water rows store
/// the cells carrying height or motion state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerrainVisualArchive {
    pub water_enabled: bool,
    pub water_cells: Vec<TerrainWaterCellArchive>,
    pub heights: Vec<u8>,
    pub tree_records: Vec<TreeSaveRecord>,
    /// None leaves the receiving scorches alone. Some(empty) clears them.
    pub scorches: Option<Vec<ScorchMark>>,
}

fn canonical_tree_record(record: &TreeSaveRecord) -> TreeSaveRecord {
    let mut record = record.clone();
    // The original matrix xfer stores the first three affine rows. Row three
    // remains the identity row on load, so do not preserve presentation-only
    // deviation that the production format never continued.
    let mut cols = record.matrix.to_cols_array();
    cols[3] = 0.0;
    cols[7] = 0.0;
    cols[11] = 0.0;
    cols[15] = 1.0;
    record.matrix = Mat4::from_cols_array(&cols);
    record
}

/// Capture the terrain continuation from the driving logical and visual owners.
pub fn capture_terrain_visual_archive(
    heights: &TerrainHeightMap,
    grid: &WaterGridState,
    scorches: Option<&[ScorchMark]>,
    tree_records: Vec<TreeSaveRecord>,
) -> Result<TerrainVisualArchive, String> {
    heights.validate()?;
    Ok(TerrainVisualArchive {
        water_enabled: grid.enabled,
        water_cells: grid.capture_cells(),
        heights: heights.samples().to_vec(),
        tree_records: tree_records.iter().map(canonical_tree_record).collect(),
        scorches: scorches.map(|marks| marks.to_vec()),
    })
}

fn canonical_matrix_row(matrix: Mat4) -> [f32; 4] {
    let cols = matrix.to_cols_array();
    [cols[3], cols[7], cols[11], cols[15]]
}

/// Prepare typed archive data against the receiving map without touching live
/// logical or native terrain state.
pub fn prepare_terrain_visual_archive(
    heights: &TerrainHeightMap,
    grid: &WaterGridState,
    archive: &TerrainVisualArchive,
) -> Result<PreparedTerrainVisual, String> {
    heights.validate()?;
    let grid = grid.with_saved_cells(archive.water_enabled, &archive.water_cells)?;

    if archive.tree_records.len() > MAX_TREES {
        return Err(format!(
            "TREE count {} exceeds 0..={MAX_TREES}",
            archive.tree_records.len()
        ));
    }
    if archive
        .tree_records
        .iter()
        .any(|record| canonical_matrix_row(record.matrix) != [0.0, 0.0, 0.0, 1.0])
    {
        return Err("tree matrix contains a non-affine bottom row".into());
    }
    if heights.samples().is_empty() && !archive.heights.is_empty() {
        return Err("terrain visual heights require a loaded receiving map".into());
    }
    Ok(PreparedTerrainVisual {
        grid,
        heights: archive.heights.clone(),
        tree_records: archive.tree_records.clone(),
        scorches: archive.scorches.clone(),
    })
}

#[cfg(test)]
#[path = "terrain_visual_archive_tests.rs"]
mod tests;
