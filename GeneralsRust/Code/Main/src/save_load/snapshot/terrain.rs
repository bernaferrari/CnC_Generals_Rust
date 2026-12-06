//! Terrain and weather snapshot types.

use serde::{Deserialize, Serialize};

/// Terrain state snapshot
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TerrainSnapshot {
    pub width: u32,
    pub height: u32,
    pub height_map: Vec<f32>,
    pub texture_map: Vec<u8>,
    pub passability_map: Vec<bool>,
    pub modifications: Vec<TerrainModification>,
    /// C++ `WorldHeightMap` sample extents (`getXExtent`/`getYExtent`).
    #[serde(default)]
    pub logic_width: u32,
    #[serde(default)]
    pub logic_height: u32,
    /// Canonical samples for the simulation and the native terrain visual.
    #[serde(default)]
    pub logic_heights: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerrainModification {
    pub position: glam::Vec3,
    pub radius: f32,
    pub height_delta: f32,
    pub modification_type: String,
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
