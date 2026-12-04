//! Typed terrain state carried by the offline save archive.
//!
//! The record covers the water grid, height map and ordered trees from C++
//! W3DTerrainVisual::xfer, plus the client scorch overlay.

use crate::terrain::scorch_mesh::ScorchMark;
use crate::terrain::tree_buffer::{MAX_TREES, TreeRandom, TreeSaveRecord};
use glam::Mat4;
use serde::{Deserialize, Serialize};

/// Validated against the receiving map before applying any terrain effects.
#[derive(Debug, Clone)]
pub struct PreparedTerrainVisual {
    grid: generals_sim::terrain::WaterGridState,
    heights: Vec<u8>,
    tree_records: Vec<TreeSaveRecord>,
    scorches: Option<Vec<ScorchMark>>,
}
impl PreparedTerrainVisual {
    pub fn admit_logical(
        &self,
        terrain: &mut gamelogic::terrain::TerrainLogic,
    ) -> Result<(), String> {
        terrain.try_apply_logic_height_map_bytes_with_effects(&self.heights, &mut || {})?;
        terrain.restore_water_grid_state(self.grid.clone());
        Ok(())
    }
    pub fn grid(&self) -> &generals_sim::terrain::WaterGridState {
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

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TerrainWaterCellArchive {
    pub x: i32,
    pub y: i32,
    pub height_delta: f32,
    pub velocity: f32,
    pub status: u8,
    pub preferred_height: u8,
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
    terrain: &gamelogic::terrain::TerrainLogic,
    native_water: Option<&generals_sim::terrain::WaterGridState>,
    scorches: Option<&[ScorchMark]>,
    tree_records: Vec<TreeSaveRecord>,
) -> Result<TerrainVisualArchive, String> {
    terrain.validate_height_map()?;
    let grid = native_water
        .unwrap_or_else(|| terrain.water_grid_state())
        .clone();
    let mut water_cells = Vec::new();
    if grid.enabled {
        let cells_x = grid.resolution.0 as i32;
        let cells_y = grid.resolution.1 as i32;
        let mesh_size = (cells_x as i64 + 1 + 2)
            .saturating_mul(cells_y as i64 + 1 + 2)
            .max(0) as usize;
        let stride = cells_x as usize + 3;
        for index in 0..mesh_size {
            let x = (index % stride) as i32 - 1;
            let y = (index / stride) as i32 - 1;
            let key = (x, y);
            let height_delta = grid.height_deltas.get(&key).copied().unwrap_or(0.0);
            let motion = grid.mesh_motion.get(&key).copied().unwrap_or_default();
            if height_delta.to_bits() != 0
                || motion.velocity.to_bits() != 0
                || motion.status != 0
                || motion.preferred_height != 0
            {
                water_cells.push(TerrainWaterCellArchive {
                    x,
                    y,
                    height_delta,
                    velocity: motion.velocity,
                    status: motion.status,
                    preferred_height: motion.preferred_height,
                });
            }
        }
    }
    Ok(TerrainVisualArchive {
        water_enabled: grid.enabled,
        water_cells,
        heights: terrain.logic_height_map_bytes().to_vec(),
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
    terrain: &gamelogic::terrain::TerrainLogic,
    archive: &TerrainVisualArchive,
) -> Result<PreparedTerrainVisual, String> {
    terrain.validate_height_map()?;
    let mut grid = terrain.water_grid_state().clone();
    let receiving_water_enabled = grid.enabled;
    if archive.water_enabled != receiving_water_enabled {
        return Err("water-grid enabled flag differs from receiving map".into());
    }
    if archive.water_enabled {
        let cells_x = grid.resolution.0 as i32;
        let cells_y = grid.resolution.1 as i32;
        grid.height_deltas.clear();
        grid.mesh_motion.clear();
        let mut keys = std::collections::HashSet::with_capacity(archive.water_cells.len());
        for cell in &archive.water_cells {
            if cell.x < -1
                || cell.y < -1
                || cell.x > cells_x + 1
                || cell.y > cells_y + 1
                || !keys.insert((cell.x, cell.y))
            {
                return Err(
                    "invalid or duplicate water-grid cell in terrain visual archive".into(),
                );
            }
            let key = (cell.x, cell.y);
            if cell.height_delta.to_bits() != 0 {
                grid.height_deltas.insert(key, cell.height_delta);
            }
            if cell.velocity.to_bits() != 0 || cell.status != 0 || cell.preferred_height != 0 {
                grid.mesh_motion.insert(
                    key,
                    generals_sim::terrain::WaterGridMeshMotion {
                        velocity: cell.velocity,
                        status: cell.status,
                        preferred_height: cell.preferred_height,
                    },
                );
            }
        }
    } else if !archive.water_cells.is_empty() {
        return Err("disabled water grid cannot carry water cells".into());
    }
    grid.enabled = archive.water_enabled;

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
    if terrain.logic_height_map_bytes().is_empty() && !archive.heights.is_empty() {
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
