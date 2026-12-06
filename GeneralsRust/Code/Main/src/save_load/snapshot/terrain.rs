//! Terrain and weather snapshot types.

use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::terrain::TerrainHeightMapSnapshot;
use serde::{Deserialize, Serialize};

/// Pathfinding mask and the one height source for the saved world.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TerrainSnapshot {
    pub width: u32,
    pub height: u32,
    pub passability_map: Vec<bool>,
    pub heights: TerrainHeightSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub enum TerrainHeightSnapshot {
    #[default]
    Empty,
    Raw(TerrainHeightMapSnapshot),
    /// Playable path-grid samples for worlds without a raw height map.
    Coarse(Vec<f32>),
}

impl TerrainSnapshot {
    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        let grid_len = match (i32::try_from(self.width), i32::try_from(self.height)) {
            (Ok(width), Ok(height)) if width > 0 && height > 0 => {
                (width as usize).checked_mul(height as usize)
            }
            _ => None,
        };
        if !self.passability_map.is_empty() && grid_len != Some(self.passability_map.len()) {
            return Err(SaveLoadError::Corrupted(
                "invalid terrain passability grid".into(),
            ));
        }
        match &self.heights {
            TerrainHeightSnapshot::Empty => Ok(()),
            TerrainHeightSnapshot::Raw(raw) => raw.validate().map_err(SaveLoadError::Corrupted),
            TerrainHeightSnapshot::Coarse(samples) if grid_len == Some(samples.len()) => Ok(()),
            TerrainHeightSnapshot::Coarse(_) => Err(SaveLoadError::Corrupted(
                "invalid coarse terrain height grid".into(),
            )),
        }
    }
}

/// Weather system snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherSnapshot {
    pub current_weather: String,
    pub weather_intensity: f32,
    pub weather_duration: f32,
    pub next_weather_change: f32,
    #[serde(default = "weather_visible_default")]
    pub visible: bool,
}

const fn weather_visible_default() -> bool {
    true
}

impl Default for WeatherSnapshot {
    fn default() -> Self {
        Self {
            current_weather: "normal".to_string(),
            weather_intensity: 0.0,
            weather_duration: 0.0,
            next_weather_change: 0.0,
            visible: weather_visible_default(),
        }
    }
}
