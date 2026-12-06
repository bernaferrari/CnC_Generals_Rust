//! Host `.sav` companion for leftover `CHUNK_TerrainVisual`.
//!
//! C++ `W3DTerrainVisual::xfer` v3 (`W3DTerrainVisual.cpp:1174-1274`) writes
//! water-grid enable, logic height-map bytes, and the terrain render object.
//! Live host also persists the client scorch overlay so napalm / Particle
//! Cannon / map scorches survive save/load.

use crate::save_load::{SaveLoadError, SaveLoadResult};
pub const CHUNK_TERRAIN_VISUAL: &str = "CHUNK_TerrainVisual";
pub use game_client::terrain::terrain_visual_archive::{
    PreparedTerrainVisual, TerrainVisualArchive,
};

/// Capture the typed archive continuation directly; no positional companion
/// stream is constructed in production.
pub fn capture_receiving_terrain_visual_archive(
    world: &crate::game_logic::GameLogic,
    native_water: Option<&generals_sim::terrain::WaterGridState>,
    scorches: Option<&[game_client::terrain::scorch_mesh::ScorchMark]>,
    tree_records: Vec<game_client::terrain::TreeSaveRecord>,
) -> SaveLoadResult<TerrainVisualArchive> {
    let terrain = world
        .world_services
        .terrain()
        .read()
        .map_err(|_| SaveLoadError::Serialization("receiving terrain lock poisoned".into()))?;
    game_client::terrain::terrain_visual_archive::capture_terrain_visual_archive(
        terrain.height_map(),
        native_water.unwrap_or_else(|| terrain.regions().water_grid_state()),
        scorches,
        tree_records,
    )
    .map_err(SaveLoadError::Serialization)
}

/// No native effects during candidate preparation or logical admission.
pub fn prepare_receiving_terrain_visual(
    world: &crate::game_logic::GameLogic,
    archive: Option<&TerrainVisualArchive>,
) -> SaveLoadResult<Option<PreparedTerrainVisual>> {
    let Some(archive) = archive else {
        return Ok(None);
    };
    let terrain = world
        .world_services
        .terrain()
        .read()
        .map_err(|_| SaveLoadError::Corrupted("receiving terrain lock poisoned".into()))?;
    game_client::terrain::terrain_visual_archive::prepare_terrain_visual_archive(
        terrain.height_map(),
        terrain.regions().water_grid_state(),
        archive,
    )
    .map(Some)
    .map_err(SaveLoadError::Corrupted)
}
pub fn admit_receiving_terrain_visual(
    world: &mut crate::game_logic::GameLogic,
    prepared: &PreparedTerrainVisual,
) -> SaveLoadResult<()> {
    let mut terrain = world
        .world_services
        .terrain()
        .write()
        .map_err(|_| SaveLoadError::Corrupted("candidate terrain lock poisoned".into()))?;
    terrain
        .try_apply_logic_height_map_bytes_with_effects(prepared.heights(), &mut || {})
        .map_err(SaveLoadError::Corrupted)?;
    terrain
        .regions_mut()
        .restore_water_grid_state(prepared.grid().clone());
    Ok(())
}
