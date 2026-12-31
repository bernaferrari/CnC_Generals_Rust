//! Map-space projection shared by HUDs, hit testing, and renderer backends.
use glam::{Vec2, Vec3};

const RADAR_CELL_W: f32 = 128.0;
const RADAR_CELL_H: f32 = 128.0;

fn letterboxed_local_pixel_to_radar(
    local_x: i32,
    local_y: i32,
    width: i32,
    height: i32,
    extent_w: f32,
    extent_h: f32,
) -> Option<(i32, i32)> {
    if width <= 0 || height <= 0 || extent_w <= 0.0 || extent_h <= 0.0 {
        return None;
    }
    let ratio_width = extent_w / width as f32;
    let ratio_height = extent_h / height as f32;
    let (ul_x, ul_y, lr_x, lr_y) = if ratio_width >= ratio_height {
        let radar_x = extent_w / ratio_width;
        let radar_y = extent_h / ratio_width;
        let ul_y = ((height as f32 - radar_y) / 2.0) as i32;
        (0, ul_y, radar_x as i32, height - ul_y)
    } else {
        let radar_x = extent_w / ratio_height;
        let radar_y = extent_h / ratio_height;
        let ul_x = ((width as f32 - radar_x) / 2.0) as i32;
        (ul_x, 0, width - ul_x, radar_y as i32)
    };
    if local_x < ul_x || local_x > lr_x || local_y < ul_y || local_y > lr_y {
        return None;
    }
    let scaled_width = (lr_x - ul_x).max(1);
    let scaled_height = (lr_y - ul_y).max(1);
    let (radar_x, radar_y) = if scaled_width >= scaled_height {
        let radar_x = (local_x - ul_x) * RADAR_CELL_W as i32 / scaled_width;
        let mut radar_y = (((local_y - ul_y) as f32 / scaled_height as f32) * height as f32) as i32;
        radar_y = (height - radar_y) * RADAR_CELL_H as i32 / height;
        (radar_x, radar_y)
    } else {
        let mut radar_x = (((local_x - ul_x) as f32 / scaled_width as f32) * width as f32) as i32;
        radar_x = radar_x * RADAR_CELL_W as i32 / width;
        let radar_y = (height - local_y) * RADAR_CELL_H as i32 / height;
        (radar_x, radar_y)
    };
    Some((radar_x, radar_y))
}

/// Minimap coordinate mapping data
#[derive(Debug, Clone)]
pub struct MinimapCoordinates {
    /// Minimap dimensions in pixels
    pub minimap_width: f32,
    pub minimap_height: f32,

    /// World coordinate bounds
    pub world_min: Vec3,
    pub world_max: Vec3,

    /// Screen position of minimap (top-left corner)
    pub screen_pos: Vec2,
}

impl MinimapCoordinates {
    /// Project positions into a unit square before any UI layout or letterboxing.
    /// W3DRadar.cpp:655-657 uses the map extent even when no units are visible.
    pub fn normalized((world_min, world_max): (Vec3, Vec3)) -> Self {
        Self {
            world_min,
            world_max,
            minimap_width: 1.0,
            minimap_height: 1.0,
            screen_pos: Vec2::ZERO,
        }
    }

    /// Convert world position to minimap pixel coordinates
    pub fn world_to_minimap(&self, world_pos: Vec3) -> Vec2 {
        let span_x = (self.world_max.x - self.world_min.x).abs().max(1.0e-4);
        let span_z = (self.world_max.z - self.world_min.z).abs().max(1.0e-4);
        let x_ratio = ((world_pos.x - self.world_min.x) / span_x).clamp(0.0, 1.0);
        let z_ratio = ((world_pos.z - self.world_min.z) / span_z).clamp(0.0, 1.0);

        Vec2::new(
            self.screen_pos.x + x_ratio * self.minimap_width,
            self.screen_pos.y + z_ratio * self.minimap_height,
        )
    }

    /// Convert minimap click position to world coordinates
    pub fn minimap_to_world(&self, minimap_pos: Vec2) -> Vec3 {
        let width = self.minimap_width.max(1.0e-4);
        let height = self.minimap_height.max(1.0e-4);
        let x_ratio = ((minimap_pos.x - self.screen_pos.x) / width).clamp(0.0, 1.0);
        let z_ratio = ((minimap_pos.y - self.screen_pos.y) / height).clamp(0.0, 1.0);

        Vec3::new(
            self.world_min.x + x_ratio * (self.world_max.x - self.world_min.x),
            0.0, // Y coordinate will be determined by terrain height
            self.world_min.z + z_ratio * (self.world_max.z - self.world_min.z),
        )
    }

    /// C++ `Radar::localPixelToRadar` + `radarToWorld`: letterbox bars miss,
    /// Y is inverted so world +Z (north) is up.
    pub fn letterboxed_click_to_world(&self, screen_pos: Vec2) -> Option<Vec3> {
        let width = self.minimap_width as i32;
        let height = self.minimap_height as i32;
        let local_x = (screen_pos.x - self.screen_pos.x) as i32;
        let local_y = (screen_pos.y - self.screen_pos.y) as i32;
        let extent_w = (self.world_max.x - self.world_min.x).abs();
        let extent_h = (self.world_max.z - self.world_min.z).abs();
        let cell =
            letterboxed_local_pixel_to_radar(local_x, local_y, width, height, extent_w, extent_h)?;
        let nx = cell.0 as f32 / RADAR_CELL_W;
        let ny = cell.1 as f32 / RADAR_CELL_H;
        Some(Vec3::new(
            self.world_min.x + nx * (self.world_max.x - self.world_min.x),
            0.0,
            self.world_min.z + ny * (self.world_max.z - self.world_min.z),
        ))
    }

    /// Check if a screen position is within the minimap bounds
    pub fn contains_screen_pos(&self, screen_pos: Vec2) -> bool {
        screen_pos.x >= self.screen_pos.x
            && screen_pos.x <= self.screen_pos.x + self.minimap_width
            && screen_pos.y >= self.screen_pos.y
            && screen_pos.y <= self.screen_pos.y + self.minimap_height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_coordinate_mapping() {
        let coords = MinimapCoordinates {
            minimap_width: 256.0,
            minimap_height: 256.0,
            world_min: Vec3::new(0.0, 0.0, 0.0),
            world_max: Vec3::new(1024.0, 0.0, 1024.0),
            screen_pos: Vec2::new(10.0, 10.0),
        };

        // Test world to minimap
        let world_pos = Vec3::new(512.0, 0.0, 512.0); // Center of world
        let minimap_pos = coords.world_to_minimap(world_pos);
        assert_eq!(minimap_pos.x, 138.0); // 10 + 128
        assert_eq!(minimap_pos.y, 138.0); // 10 + 128

        // Test minimap to world
        let minimap_click = Vec2::new(138.0, 138.0);
        let world_result = coords.minimap_to_world(minimap_click);
        assert!((world_result.x - 512.0).abs() < 0.1);
        assert!((world_result.z - 512.0).abs() < 0.1);

        // Test bounds checking
        assert!(coords.contains_screen_pos(Vec2::new(50.0, 50.0)));
        assert!(!coords.contains_screen_pos(Vec2::new(300.0, 300.0)));
    }

    #[test]
    fn letterboxed_click_rejects_bars_and_inverts_y() {
        let coords = MinimapCoordinates {
            minimap_width: 200.0,
            minimap_height: 100.0,
            world_min: Vec3::new(0.0, 0.0, 0.0),
            world_max: Vec3::new(100.0, 0.0, 400.0),
            screen_pos: Vec2::new(0.0, 0.0),
        };
        assert!(
            coords
                .letterboxed_click_to_world(Vec2::new(10.0, 50.0))
                .is_none()
        );
        assert!(
            coords
                .letterboxed_click_to_world(Vec2::new(190.0, 50.0))
                .is_none()
        );

        let square = MinimapCoordinates {
            minimap_width: 128.0,
            minimap_height: 128.0,
            world_min: Vec3::new(0.0, 0.0, 0.0),
            world_max: Vec3::new(1280.0, 0.0, 1280.0),
            screen_pos: Vec2::new(0.0, 0.0),
        };
        let north = square
            .letterboxed_click_to_world(Vec2::new(64.0, 8.0))
            .expect("north click");
        let south = square
            .letterboxed_click_to_world(Vec2::new(64.0, 120.0))
            .expect("south click");
        assert!(north.z > south.z);
    }

    #[test]
    fn test_coordinate_mapping_clamps_out_of_bounds_samples() {
        let coords = MinimapCoordinates {
            minimap_width: 128.0,
            minimap_height: 128.0,
            world_min: Vec3::new(0.0, 0.0, 0.0),
            world_max: Vec3::new(1000.0, 0.0, 1000.0),
            screen_pos: Vec2::new(10.0, 10.0),
        };

        let off_world = Vec3::new(-500.0, 0.0, 1800.0);
        let px = coords.world_to_minimap(off_world);
        assert!((px.x - 10.0).abs() < 0.1);
        assert!((px.y - 138.0).abs() < 0.1);

        let off_screen = Vec2::new(-50.0, 400.0);
        let world = coords.minimap_to_world(off_screen);
        assert!((world.x - 0.0).abs() < 0.1);
        assert!((world.z - 1000.0).abs() < 0.1);
    }
}
