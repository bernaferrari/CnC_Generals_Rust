//! Minimap Panel UI
//!
//! This module defines framework-neutral minimap state and coordinate conversion.
//! Rendering is delegated to the active UI backend (GPUI/other), not hardcoded here.

use crate::ui::hud_state::{UiColor, UiPos2, UiTextureId};
use glam::Vec3;

/// Minimap UI state
#[derive(Debug, Clone)]
pub struct MinimapUIState {
    /// Minimap texture ID from renderer
    pub fow_texture_id: Option<UiTextureId>,

    /// Minimap dimensions in screen pixels
    pub width: f32,
    pub height: f32,

    /// Position on screen (top-right corner)
    pub screen_pos: UiPos2,

    /// World bounds for coordinate mapping
    pub world_min: Vec3,
    pub world_max: Vec3,

    /// Camera viewport in world coordinates
    pub camera_bounds: (Vec3, Vec3),

    /// Unit positions to display
    pub unit_positions: Vec<UnitDot>,
    /// Beacon markers to display
    pub beacon_positions: Vec<BeaconDot>,
    /// Radar pings to display (world coords + intensity/age)
    pub radar_pings: Vec<RadarPing>,
    /// Temporary beacon highlight for new pings
    pub beacon_highlight: Option<BeaconHighlight>,

    /// Show FOW overlay
    pub show_fow: bool,

    /// Show terrain base (if no FOW texture)
    pub show_terrain: bool,
}

/// Unit dot on minimap
#[derive(Debug, Clone)]
pub struct UnitDot {
    /// World position of the unit
    pub world_pos: Vec3,

    /// Color of the dot (based on team/type)
    pub color: UiColor,

    /// Size of the dot in pixels
    pub size: f32,

    /// Is this the selected unit
    pub is_selected: bool,
}

/// Beacon marker displayed on the minimap.
#[derive(Debug, Clone)]
pub struct BeaconDot {
    pub world_pos: Vec3,
    pub color: UiColor,
}

/// Radar ping with fade/pulse metadata
#[derive(Debug, Clone, Copy)]
pub struct RadarPing {
    pub world_pos: Vec3,
    pub intensity: f32,
    pub age_seconds: f32,
    pub kind: RadarPingKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadarPingKind {
    Generic,
    Attack,
    Ally,
}

#[derive(Debug, Clone, Copy)]
pub struct BeaconHighlight {
    pub world_pos: Vec3,
    pub timer: f32,
}

impl Default for MinimapUIState {
    fn default() -> Self {
        Self {
            fow_texture_id: None,
            width: 256.0,
            height: 256.0,
            screen_pos: UiPos2::new(10.0, 10.0),
            world_min: Vec3::ZERO,
            world_max: Vec3::new(1024.0, 0.0, 1024.0),
            camera_bounds: (Vec3::ZERO, Vec3::ZERO),
            unit_positions: Vec::new(),
            beacon_positions: Vec::new(),
            radar_pings: Vec::new(),
            beacon_highlight: None,
            show_fow: true,
            show_terrain: true,
        }
    }
}

impl MinimapUIState {
    pub fn set_screen_pos(&mut self, x: f32, y: f32) {
        self.screen_pos = UiPos2::new(x, y);
    }

    /// Convert world position to minimap screen coordinates
    pub fn world_to_minimap(&self, world_pos: Vec3) -> UiPos2 {
        let span_x = (self.world_max.x - self.world_min.x).abs().max(1.0e-4);
        let span_z = (self.world_max.z - self.world_min.z).abs().max(1.0e-4);
        let x_ratio = ((world_pos.x - self.world_min.x) / span_x).clamp(0.0, 1.0);
        let z_ratio = ((world_pos.z - self.world_min.z) / span_z).clamp(0.0, 1.0);

        UiPos2::new(
            self.screen_pos.x + x_ratio * self.width,
            self.screen_pos.y + z_ratio * self.height,
        )
    }

    /// Convert minimap screen coordinates to world position
    pub fn minimap_to_world(&self, minimap_pos: UiPos2) -> Vec3 {
        let width = self.width.max(1.0e-4);
        let height = self.height.max(1.0e-4);
        let x_ratio = ((minimap_pos.x - self.screen_pos.x) / width).clamp(0.0, 1.0);
        let z_ratio = ((minimap_pos.y - self.screen_pos.y) / height).clamp(0.0, 1.0);

        Vec3::new(
            self.world_min.x + x_ratio * (self.world_max.x - self.world_min.x),
            0.0,
            self.world_min.z + z_ratio * (self.world_max.z - self.world_min.z),
        )
    }

    /// Check if a position is within minimap bounds
    pub fn contains(&self, pos: UiPos2) -> bool {
        pos.x >= self.screen_pos.x
            && pos.x <= self.screen_pos.x + self.width
            && pos.y >= self.screen_pos.y
            && pos.y <= self.screen_pos.y + self.height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_coordinate_conversion() {
        let mut ui_state = MinimapUIState::default();
        ui_state.world_min = Vec3::new(0.0, 0.0, 0.0);
        ui_state.world_max = Vec3::new(1000.0, 0.0, 1000.0);
        ui_state.width = 200.0;
        ui_state.height = 200.0;
        ui_state.screen_pos = UiPos2::new(10.0, 10.0);

        // Test world to minimap
        let world_pos = Vec3::new(500.0, 0.0, 500.0);
        let minimap_pos = ui_state.world_to_minimap(world_pos);
        assert_eq!(minimap_pos.x, 110.0); // 10 + 200*0.5
        assert_eq!(minimap_pos.y, 110.0);

        // Test minimap to world
        let minimap_pos = UiPos2::new(110.0, 110.0);
        let world_pos = ui_state.minimap_to_world(minimap_pos);
        assert!((world_pos.x - 500.0).abs() < 0.1);
        assert!((world_pos.z - 500.0).abs() < 0.1);
    }

    #[test]
    fn test_contains() {
        let ui_state = MinimapUIState {
            screen_pos: UiPos2::new(10.0, 10.0),
            width: 256.0,
            height: 256.0,
            ..Default::default()
        };

        assert!(ui_state.contains(UiPos2::new(100.0, 100.0)));
        assert!(!ui_state.contains(UiPos2::new(300.0, 100.0)));
        assert!(!ui_state.contains(UiPos2::new(5.0, 100.0)));
    }

    #[test]
    fn test_minimap_conversions_clamp_out_of_bounds() {
        let mut ui_state = MinimapUIState::default();
        ui_state.world_min = Vec3::new(0.0, 0.0, 0.0);
        ui_state.world_max = Vec3::new(1000.0, 0.0, 1000.0);
        ui_state.width = 200.0;
        ui_state.height = 200.0;
        ui_state.screen_pos = UiPos2::new(10.0, 10.0);

        let world = ui_state.minimap_to_world(UiPos2::new(-100.0, 9999.0));
        assert!((world.x - 0.0).abs() < 0.1);
        assert!((world.z - 1000.0).abs() < 0.1);

        let pos = ui_state.world_to_minimap(Vec3::new(-500.0, 0.0, 5000.0));
        assert!((pos.x - 10.0).abs() < 0.1);
        assert!((pos.y - 210.0).abs() < 0.1);
    }
}
