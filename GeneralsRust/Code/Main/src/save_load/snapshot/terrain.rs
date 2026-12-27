//! Terrain and weather snapshot types.

use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::terrain::TerrainHeightMapSnapshot;
use serde::{Deserialize, Serialize};

/// Pathfinding mask and the one height source for the saved world.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TerrainSnapshot {
    pub width: u32,
    pub height: u32,
    /// One PathfindCellType discriminant per base cell.
    pub passability_map: Vec<u8>,
    pub heights: TerrainHeightSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub enum TerrainHeightSnapshot {
    #[default]
    Empty,
    Raw(TerrainHeightMapSnapshot),
    /// Playable path-grid samples for worlds without a raw height map.
    Coarse(Vec<f32>),
    /// Appended so existing raw and coarse saves keep their original tags.
    RawWithSurface(TerrainHeightMapSnapshot, Vec<u8>),
    /// Fixed wire order follows the original twelve material discriminants.
    RawWithMoisture(TerrainHeightMapSnapshot, Vec<u8>, [f32; 12]),
}

impl TerrainSnapshot {
    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        let grid_len = match (i32::try_from(self.width), i32::try_from(self.height)) {
            (Ok(width), Ok(height)) if width > 0 && height > 0 => {
                (width as usize).checked_mul(height as usize)
            }
            _ => None,
        };
        if !self.passability_map.is_empty()
            && (grid_len != Some(self.passability_map.len())
                || self.passability_map.iter().any(|&tag| {
                    tag > generals_sim::pathfinding::PathfindCellType::Impassable as u8
                }))
        {
            return Err(SaveLoadError::Corrupted(
                "invalid terrain passability grid".into(),
            ));
        }
        match &self.heights {
            TerrainHeightSnapshot::Empty => Ok(()),
            TerrainHeightSnapshot::RawWithMoisture(_, _, values)
                if generals_sim::environment::SurfaceMoisture::restore(*values).is_none() =>
            {
                Err(SaveLoadError::Corrupted("invalid terrain moisture".into()))
            }
            TerrainHeightSnapshot::RawWithSurface(raw, cells)
            | TerrainHeightSnapshot::RawWithMoisture(raw, cells, _) => {
                raw.validate().map_err(SaveLoadError::Corrupted)?;
                if cells.len() != raw.samples.len()
                    || cells.iter().any(|&c| c as usize >= generals_sim::material::Material::ALL.len())
                {
                    return Err(SaveLoadError::Corrupted("invalid terrain material grid".into()));
                }
                Ok(())
            }
            TerrainHeightSnapshot::Raw(raw) => raw.validate().map_err(SaveLoadError::Corrupted),
            TerrainHeightSnapshot::Coarse(samples) if grid_len == Some(samples.len()) => Ok(()),
            TerrainHeightSnapshot::Coarse(_) => Err(SaveLoadError::Corrupted(
                "invalid coarse terrain height grid".into(),
            )),
        }
    }
}

/// Weather system snapshot.
///
/// Ownership: the canonical type is `generals_sim::weather::RuntimeWeatherState`;
/// the runtime state and its save shape are one type. The serde wire layout is
/// unchanged from the legacy Main-owned struct: positional bincode order
/// `current_weather`, `weather_intensity`, `weather_duration`,
/// `next_weather_change`, `visible` (the three middle names are serde renames
/// of the runtime fields), with a missing `visible` key decoding as `true`.
pub use generals_sim::weather::RuntimeWeatherState as WeatherSnapshot;
