//! Heightmap modification, mesh generation, region bounds, and statistics.

use super::*;

impl HeightMap {
    /// Apply terrain modification
    pub fn apply_modification(
        &mut self,
        center: Vec3,
        radius: f32,
        strength: f32,
        operation: HeightModOperation,
    ) {
        let hm_center_x = center.x / self.scale;
        let hm_center_y = center.y / self.scale;
        let hm_radius = radius / self.scale;

        // Calculate affected region
        let min_x = ((hm_center_x - hm_radius).floor() as i32).max(0) as u32;
        let max_x = ((hm_center_x + hm_radius).ceil() as i32).min(self.width as i32 - 1) as u32;
        let min_y = ((hm_center_y - hm_radius).floor() as i32).max(0) as u32;
        let max_y = ((hm_center_y + hm_radius).ceil() as i32).min(self.height as i32 - 1) as u32;

        // Apply modification to each affected height sample
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let dx = x as f32 - hm_center_x;
                let dy = y as f32 - hm_center_y;
                let distance = (dx * dx + dy * dy).sqrt();

                if distance <= hm_radius {
                    let falloff = 1.0 - (distance / hm_radius);
                    let effect_strength = strength * falloff;

                    let current_height = self.get_height_at_index(x, y);
                    let new_height = match operation {
                        HeightModOperation::Raise => current_height + effect_strength,
                        HeightModOperation::Lower => current_height - effect_strength,
                        HeightModOperation::Flatten(target) => {
                            let target_normalized = target / self.max_height;
                            current_height + (target_normalized - current_height) * effect_strength
                        }
                        HeightModOperation::Smooth => {
                            // Sample neighboring heights for smoothing
                            let mut sum = current_height;
                            let mut count = 1;

                            for dy in -1..=1 {
                                for dx in -1..=1 {
                                    if dx == 0 && dy == 0 {
                                        continue;
                                    }

                                    let nx = (x as i32 + dx) as u32;
                                    let ny = (y as i32 + dy) as u32;

                                    if nx < self.width && ny < self.height {
                                        sum += self.get_height_at_index(nx, ny);
                                        count += 1;
                                    }
                                }
                            }

                            let average = sum / count as f32;
                            current_height + (average - current_height) * effect_strength
                        }
                    };

                    self.set_height_at_index(x, y, new_height);
                }
            }
        }
    }

    /// Generate mesh vertices for a region of the heightmap
    pub fn generate_mesh(
        &self,
        min_x: u32,
        min_y: u32,
        max_x: u32,
        max_y: u32,
        lod_level: u8,
    ) -> (Vec<HeightMapVertex>, Vec<u32>) {
        let step = 1u32 << lod_level; // LOD step size
        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        // Generate vertices at exact grid samples (world height remapping).
        for y in (min_y..=max_y).step_by(step as usize) {
            for x in (min_x..=max_x).step_by(step as usize) {
                // C++ ADJUST_FROM_INDEX_TO_REAL(k) = (k - border) * MAP_XY_FACTOR
                let world_x = (x as f32 - self.border_size as f32) * self.scale;
                let world_y = (y as f32 - self.border_size as f32) * self.scale;
                let height = self.world_height_at_index(x, y);
                let normal = self.get_normal_at(world_x, world_y);

                vertices.push(HeightMapVertex {
                    position: [world_x, world_y, height],
                    normal: [normal.x, normal.y, normal.z],
                    tex_coords: [x as f32 / self.width as f32, y as f32 / self.height as f32],
                });
            }
        }

        // C++ cell split is the p0→p2 diagonal (same as `get_height_at`):
        //
        //  p3 ----- p2
        //   |    /  |
        //   |  /    |
        //  p0 ----- p1
        let width_in_vertices = (max_x - min_x) / step + 1;
        let height_in_vertices = (max_y - min_y) / step + 1;

        for y in 0..height_in_vertices - 1 {
            for x in 0..width_in_vertices - 1 {
                let base = y * width_in_vertices + x;
                let p0 = base;
                let p1 = base + 1;
                let p2 = base + width_in_vertices + 1;
                let p3 = base + width_in_vertices;

                // fy > fx triangle: p0, p3, p2
                indices.push(p0);
                indices.push(p3);
                indices.push(p2);

                // fy <= fx triangle: p0, p2, p1
                indices.push(p0);
                indices.push(p2);
                indices.push(p1);
            }
        }

        (vertices, indices)
    }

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
