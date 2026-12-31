//! Authored heightmap scale and typed terrain continuation records.

use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

/// World units per heightmap cell along either horizontal axis.
pub const MAP_XY_FACTOR: f32 = 10.0;
/// Multiplier from a raw height sample to world elevation.
pub const MAP_HEIGHT_SCALE: f32 = MAP_XY_FACTOR / 16.0;

/// One ordered pair of authored road points in SAGE world XYZ. The travelled
/// width is distinct from the texture width (W3DRoadBuffer::addMapObjects).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename = "PresentationRoadSegment")]
pub struct RoadSegment {
    pub template_name: String,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub width: f32,
    pub width_in_texture: f32,
    pub road_type_id: u32,
    pub start_is_angled: bool,
    pub start_is_join: bool,
    pub end_is_angled: bool,
    pub end_is_join: bool,
    pub curve_radius: f32,
}

/// Sparse cell in the saved padded mesh, including the original motion flags.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WaterGridCellSnapshot {
    pub x: i32,
    pub y: i32,
    pub height_delta: f32,
    pub velocity: f32,
    pub status: u8,
    pub preferred_height: u8,
}

/// C++ `W3DToppleState`, including the typoed `TOPPPLE_SHROUDED` slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(i32)]
pub enum W3DToppleState {
    Upright = 0,
    Falling = 1,
    Fogged = 2,
    Shrouded = 3,
    Down = 4,
}

/// Heat held in live foliage and the irreversible fraction of the crown lost.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct FoliageHeat {
    pub heat: f32,
    pub charred: f32,
    /// Heat-weighted direction to the fire, in the upright horizontal plane.
    pub scorch_from: glam::Vec2,
    /// Direction and severity of the deepest mechanical break.
    pub stripped: glam::Vec2,
    pub burning: bool,
    /// Zero for wood. Past that the tree is ash: it stands at first, then
    /// blows away until one. Ash is lost downwind of `scorch_from`.
    #[serde(default)]
    pub ash: f32,
}

/// Snapshot record order used by C++ `W3DTreeBuffer::xfer`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeSaveRecord {
    pub model_name: String,
    pub model_texture: String,
    pub location: Vec3,
    pub scale: f32,
    pub sin: f32,
    pub cos: f32,
    pub drawable_id: u32,
    pub angular_velocity: f32,
    pub angular_acceleration: f32,
    pub topple_direction: Vec3,
    pub topple_state: W3DToppleState,
    pub angular_accumulation: f32,
    pub options: u32,
    pub matrix: Mat4,
    pub sink_frames_left: u32,
    pub foliage: FoliageHeat,
}

/// C++ `TScorch`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScorchMark {
    pub location: [f32; 3],
    pub radius: f32,
    pub scorch_type: i32,
}

/// Maximum tree-buffer slots saved by C++ W3DTreeBuffer.
pub const MAX_TREES: usize = 4000;

/// Typed terrain-visual continuation stored by the versioned save archive.
/// Sparse water rows store mesh cells carrying height or motion state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerrainVisualArchive {
    pub water_enabled: bool,
    pub water_cells: Vec<WaterGridCellSnapshot>,
    pub tree_records: Vec<TreeSaveRecord>,
    /// None leaves the receiving scorches alone. Some(empty) clears them.
    pub scorches: Option<Vec<ScorchMark>>,
}
