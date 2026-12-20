//! Resource display and minimap components for the in-game HUD.

use super::*;

/// Resource types in the game
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceType {
    Credits,
    Power,
}

/// Current resource amounts
#[derive(Debug, Clone)]
pub struct ResourceState {
    pub credits: i32,
    pub power: i32,
    pub max_power: i32,
    pub credits_per_second: f32,
    pub power_consumption: i32,
}

impl Default for ResourceState {
    fn default() -> Self {
        Self {
            credits: 10000,
            power: 60,
            max_power: 60,
            credits_per_second: 2.0,
            power_consumption: 15,
        }
    }
}

/// Mini-map component
pub struct MiniMap {
    pub(super) position: (i32, i32),
    pub(super) size: (u32, u32),
    visible: bool,
    map_data: Vec<u8>,                     // Simplified map representation
    pub(super) unit_positions: Vec<(i32, i32, u8)>, // x, y, team_color
    beacon_positions: Vec<(i32, i32, u8)>, // x, y, player/team color
    viewport_rect: (f32, f32, f32, f32),   // Normalized coordinates
    pub(super) hovered: bool,
}

impl MiniMap {
    pub fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            position: (x, y),
            size: (width, height),
            visible: true,
            map_data: vec![0; (width * height) as usize],
            unit_positions: Vec::new(),
            beacon_positions: Vec::new(),
            viewport_rect: (0.0, 0.0, 1.0, 1.0),
            hovered: false,
        }
    }

    /// Resize after a display change (reallocates the simplified map data).
    pub fn set_size(&mut self, width: u32, height: u32) {
        self.size = (width, height);
        self.map_data = vec![0; (width * height) as usize];
    }

    pub fn update_units(
        &mut self,
        units: impl IntoIterator<Item = impl Borrow<(ObjectId, f32, f32, u8)>>,
    ) {
        self.unit_positions.clear();

        // Convert world coordinates to minimap coordinates
        for unit in units {
            let &(_, world_x, world_y, team) = unit.borrow();
            let minimap_x = (world_x * self.size.0 as f32) as i32;
            let minimap_y = (world_y * self.size.1 as f32) as i32;

            if minimap_x >= 0
                && minimap_x < self.size.0 as i32
                && minimap_y >= 0
                && minimap_y < self.size.1 as i32
            {
                self.unit_positions.push((minimap_x, minimap_y, team));
            }
        }
    }

    pub fn update_beacons(&mut self, beacons: &[(f32, f32, u8)]) {
        self.beacon_positions.clear();
        for &(world_x, world_y, color_index) in beacons {
            let minimap_x = (world_x * self.size.0 as f32) as i32;
            let minimap_y = (world_y * self.size.1 as f32) as i32;
            if minimap_x >= 0
                && minimap_x < self.size.0 as i32
                && minimap_y >= 0
                && minimap_y < self.size.1 as i32
            {
                self.beacon_positions
                    .push((minimap_x, minimap_y, color_index));
            }
        }
    }

    pub fn set_viewport(&mut self, x: f32, y: f32, width: f32, height: f32) {
        self.viewport_rect = (x, y, width, height);
    }

    pub fn contains_point(&self, x: i32, y: i32) -> bool {
        utils::point_in_rect(
            (x, y),
            (self.position.0, self.position.1, self.size.0, self.size.1),
        )
    }

    pub fn world_coords_from_click(&self, x: i32, y: i32) -> Option<(f32, f32)> {
        if self.contains_point(x, y) {
            let rel_x = (x - self.position.0) as f32 / self.size.0 as f32;
            let rel_y = (y - self.position.1) as f32 / self.size.1 as f32;
            Some((rel_x, rel_y))
        } else {
            None
        }
    }
}

/// Authored LeftHUD minimap rect anchored bottom-left (ControlBar.wnd:
/// (7,443)-(174,595) on the 800x600 creation res): x ≈ 7*mult with
/// y = screen height - 152*mult.
pub(super) fn minimap_position(width: u32, height: u32) -> (i32, i32) {
    let mult_x = width as f32 / 800.0;
    let mult_y = height as f32 / 600.0;
    (
        (7.0 * mult_x).round() as i32,
        height as i32 - (layout::MINIMAP_HEIGHT as f32 * mult_y).round() as i32,
    )
}

/// Authored LeftHUD 167x152 size scaled by the 800x600 creation-res multiplier.
pub(super) fn minimap_size(width: u32, height: u32) -> (u32, u32) {
    (
        (layout::MINIMAP_WIDTH as f32 * width as f32 / 800.0).round() as u32,
        (layout::MINIMAP_HEIGHT as f32 * height as f32 / 600.0).round() as u32,
    )
}

/// Resource display component
pub struct ResourceDisplay {
    position: (i32, i32),
    size: (u32, u32),
    pub(super) resources: ResourceState,
    credits_animation_time: f32,
}

impl ResourceDisplay {
    pub fn new(x: i32, y: i32) -> Self {
        Self {
            position: (x, y),
            size: (layout::RESOURCE_PANEL_WIDTH, 60),
            resources: ResourceState::default(),
            credits_animation_time: 0.0,
        }
    }

    pub fn update_resources(&mut self, credits: i32, power: i32, max_power: i32) {
        if credits != self.resources.credits {
            self.credits_animation_time = 0.0;
        }

        self.resources.credits = credits;
        self.resources.power = power;
        self.resources.max_power = max_power;
    }

    pub fn update(&mut self, delta_time: f32) {
        self.credits_animation_time += delta_time;
    }

    pub fn get_power_percentage(&self) -> f32 {
        if self.resources.max_power > 0 {
            self.resources.power as f32 / self.resources.max_power as f32
        } else {
            0.0
        }
    }

    pub fn is_power_low(&self) -> bool {
        self.get_power_percentage() < 0.3
    }
}
