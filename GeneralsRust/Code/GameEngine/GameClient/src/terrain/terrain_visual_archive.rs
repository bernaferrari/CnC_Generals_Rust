//! Apply prepared terrain state to the receiving native renderer.

use super::terrain_visual::TerrainVisualImpl;
use super::tree_buffer::TreeRandom;
use generals_sim::terrain::PreparedTerrainVisual;

impl TerrainVisualImpl {
    /// Apply after the logical terrain and map's authored trees are admitted.
    pub fn apply_saved_terrain_visual(
        &mut self,
        prepared: &PreparedTerrainVisual,
        tree_random: &mut impl TreeRandom,
    ) {
        self.clear_surface_inputs();
        self.admit_water_state(prepared.grid());
        self.tree_buffer_mut()
            .load_records_with_rng(prepared.tree_records(), tree_random);
        if let Some(marks) = prepared.scorches() {
            self.clear_scorches();
            for mark in marks {
                self.add_scorch(mark.location, mark.radius, mark.scorch_type);
            }
        }
    }
}

#[cfg(test)]
#[path = "terrain_visual_archive_tests.rs"]
mod tests;
