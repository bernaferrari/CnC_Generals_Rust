//! Heightmap modification, mesh generation, region bounds, and statistics.

use super::*;

impl HeightMap {

    /// Calculate bounding box for heightmap region
    pub fn calculate_bounds(&self, min_x: u32, min_y: u32, max_x: u32, max_y: u32) -> (Vec3, Vec3) {
        let mut min_height = f32::MAX;
        let mut max_height = f32::MIN;

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let height = self.world_height_at_index(x, y);
                min_height = min_height.min(height);
                max_height = max_height.max(height);
            }
        }

        let world_min_x = min_x as f32 * self.scale;
        let world_min_y = min_y as f32 * self.scale;
        let world_max_x = max_x as f32 * self.scale;
        let world_max_y = max_y as f32 * self.scale;

        (
            Vec3::new(world_min_x, world_min_y, min_height),
            Vec3::new(world_max_x, world_max_y, max_height),
        )
    }

    /// Get heightmap statistics
    pub fn get_statistics(&self) -> HeightMapStats {
        let mut min_height = f32::MAX;
        let mut max_height = f32::MIN;
        let mut sum = 0.0;

        for &height in &self.heights {
            let world_height = height * self.max_height;
            min_height = min_height.min(world_height);
            max_height = max_height.max(world_height);
            sum += world_height;
        }

        let average_height = sum / self.heights.len() as f32;

        HeightMapStats {
            width: self.width,
            height: self.height,
            min_height,
            max_height,
            average_height,
            scale: self.scale,
            memory_usage: self.heights.len() * std::mem::size_of::<f32>(),
        }
    }
}
