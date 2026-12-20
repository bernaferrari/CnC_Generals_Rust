//! Height, normal, raycast, raw sample, and terrain-tile world queries.

use super::*;

impl HeightMap {
    /// Get height at world coordinates using the C++ height-map triangle split.
    ///
    /// Out-of-range samples clamp to the edge cell like C++ `getClipHeight` /
    /// `getMaxCellHeight` (`BaseHeightMap.cpp`). They never return a literal 0.0
    /// just because the query is off-map; empty maps and zero scale still return 0.
    pub fn get_height_at(&self, world_x: f32, world_y: f32) -> f32 {
        if self.width == 0 || self.height == 0 || self.scale.abs() <= f32::EPSILON {
            return 0.0;
        }

        // Convert world coordinates to heightmap coordinates.
        // C++ adds getBorderSizeInline() so playable (0,0) samples (border, border).
        let mut hm_x = world_x / self.scale + self.border_size as f32;
        let mut hm_y = world_y / self.scale + self.border_size as f32;

        // C++ BaseHeightMap::getClipHeight: x<0 -> 0; x>extent-1 -> extent-1.
        let max_x = self.width.saturating_sub(1) as f32;
        let max_y = self.height.saturating_sub(1) as f32;
        hm_x = hm_x.clamp(0.0, max_x);
        hm_y = hm_y.clamp(0.0, max_y);

        // Get integer coordinates and fractional parts
        let x0 = hm_x.floor() as u32;
        let y0 = hm_y.floor() as u32;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);

        let fx = hm_x - x0 as f32;
        let fy = hm_y - y0 as f32;

        // Sample four corner heights
        let h00 = self.get_height_at_index(x0, y0);
        let h10 = self.get_height_at_index(x1, y0);
        let h01 = self.get_height_at_index(x0, y1);
        let h11 = self.get_height_at_index(x1, y1);

        // C++ samples the actual triangle plane in the cell, split from p0 to p2:
        //
        //  p3 ----- p2
        //   |    /  |
        //   |  /    |
        //  p0 ----- p1
        let normalized_height = if fy > fx {
            h01 + (1.0 - fy) * (h00 - h01) + fx * (h11 - h01)
        } else {
            h10 + fy * (h11 - h10) + (1.0 - fx) * (h00 - h10)
        };

        self.min_height + normalized_height * self.height_range
    }

    /// C++ `BaseHeightMapRenderObjClass::getMaxCellHeight` for floating roads.
    /// The road mesh uses the highest of the four cell corners so its strip
    /// does not sink into a sloped terrain triangle.
    pub fn get_max_cell_height(&self, world_x: f32, world_y: f32) -> f32 {
        if self.width < 2
            || self.height < 2
            || self.scale.abs() <= f32::EPSILON
            || !world_x.is_finite()
            || !world_y.is_finite()
        {
            return 0.0;
        }

        // C++ converts each world coordinate to Int before adding the map
        // border, then clamps to an enclosing cell with four valid corners.
        let cell_x = ((world_x / self.scale) as i64)
            .saturating_add(self.border_size as i64)
            .clamp(0, self.width as i64 - 2) as u32;
        let cell_y = ((world_y / self.scale) as i64)
            .saturating_add(self.border_size as i64)
            .clamp(0, self.height as i64 - 2) as u32;

        [
            self.world_height_at_index(cell_x, cell_y),
            self.world_height_at_index(cell_x + 1, cell_y),
            self.world_height_at_index(cell_x + 1, cell_y + 1),
            self.world_height_at_index(cell_x, cell_y + 1),
        ]
        .into_iter()
        .fold(f32::NEG_INFINITY, f32::max)
    }

    /// Get height at heightmap index. Out-of-range samples clamp to the edge
    /// cell like C++ `getClipHeight` — they never invent a 0.0 sea-level cliff.
    pub fn get_height_at_index(&self, x: u32, y: u32) -> f32 {
        if self.width == 0 || self.height == 0 || self.heights.is_empty() {
            return 0.0;
        }
        let x = x.min(self.width - 1);
        let y = y.min(self.height - 1);
        let index = (y * self.width + x) as usize;
        self.heights.get(index).copied().unwrap_or(0.0)
    }

    /// World-space height at a grid sample (same remapping as `get_height_at`).
    pub fn world_height_at_index(&self, x: u32, y: u32) -> f32 {
        self.min_height + self.get_height_at_index(x, y) * self.height_range
    }

    /// Set height at heightmap index
    pub fn set_height_at_index(&mut self, x: u32, y: u32, height: f32) {
        if x >= self.width || y >= self.height {
            return;
        }

        let index = (y * self.width + x) as usize;
        if index < self.heights.len() {
            self.heights[index] = height.clamp(0.0, 1.0);
        }
    }

    /// Y-up normal used by the static diffuse calculation at a height sample
    /// (C++ BaseHeightMap.cpp, getStaticDiffuse).
    pub(crate) fn render_normal_at_sample(&self, x: u32, z: u32) -> Vec3 {
        let last_x = self.width.saturating_sub(1);
        let last_z = self.height.saturating_sub(1);
        let x = x.min(last_x);
        let z = z.min(last_z);
        let run = 2.0 * self.scale;
        let dx = (self.world_height_at_index((x + 1).min(last_x), z)
            - self.world_height_at_index(x.saturating_sub(1), z))
            / run;
        let dz = (self.world_height_at_index(x, (z + 1).min(last_z))
            - self.world_height_at_index(x, z.saturating_sub(1)))
            / run;
        Vec3::new(-dx, 1.0, -dz).normalize_or(Vec3::Y)
    }

    /// Get the smoothed terrain normal at world coordinates.
    ///
    /// Matches C++ `BaseHeightMapRenderObjClass::getHeightMapHeight`
    /// (`BaseHeightMap.cpp:828-970`): its twelve height taps, interpolation
    /// order, and sample-range fallback are observable. In particular, the
    /// X3 delta intentionally repeats X1 in the source implementation.
    pub fn get_normal_at(&self, world_x: f32, world_y: f32) -> Vec3 {
        if self.width == 0
            || self.height == 0
            || self.scale <= f32::EPSILON
            || !self.scale.is_finite()
            || !world_x.is_finite()
            || !world_y.is_finite()
            || !self.height_range.is_finite()
            || self.heights.len() < (self.width as usize).saturating_mul(self.height as usize)
        {
            return Vec3::Z;
        }

        // CPP floors in heightmap coordinates, then adds the authored border.
        // Keep the unclamped indices: its smoothing neighborhood falls back
        // to +Z when any of these base coordinates are outside the valid
        // [1, extent-3] range.
        let x_grid = world_x / self.scale;
        let y_grid = world_y / self.scale;
        if !x_grid.is_finite() || !y_grid.is_finite() {
            return Vec3::Z;
        }
        let x_floor = x_grid.floor();
        let y_floor = y_grid.floor();
        let ix = (x_floor as i64).saturating_add(self.border_size as i64);
        let iy = (y_floor as i64).saturating_add(self.border_size as i64);
        let x_extent = self.width as i64;
        let y_extent = self.height as i64;
        if ix < 1 || iy < 1 || ix > x_extent - 3 || iy > y_extent - 3 {
            return Vec3::Z;
        }

        let fx = x_grid - x_floor;
        let fy = y_grid - y_floor;
        let ix = ix as u32;
        let iy = iy as u32;
        let height =
            |x: u32, y: u32| self.min_height + self.get_height_at_index(x, y) * self.height_range;

        let d0 = height(ix, iy);
        let d1 = height(ix + 1, iy);
        let d2 = height(ix + 1, iy + 1);
        let d3 = height(ix, iy + 1);
        let d4 = height(ix, iy - 1);
        let d5 = height(ix + 1, iy - 1);
        let d6 = height(ix + 2, iy);
        let d7 = height(ix + 2, iy + 1);
        let d8 = height(ix + 1, iy + 2);
        let d9 = height(ix, iy + 2);
        let d11 = height(ix - 1, iy);
        if [d0, d1, d2, d3, d4, d5, d6, d7, d8, d9, d11]
            .into_iter()
            .any(|sample| !sample.is_finite())
        {
            return Vec3::Z;
        }

        // C++ BaseHeightMap.cpp:942-950. X3's d6-d0 is intentionally the
        // same expression as X1, rather than d7-d3.
        let delta_x0 = d1 - d11;
        let delta_x1 = d6 - d0;
        let delta_x2 = d7 - d3;
        let delta_x3 = d6 - d0;
        let delta_y0 = d3 - d4;
        let delta_y1 = d2 - d5;
        let delta_y2 = d8 - d1;
        let delta_y3 = d9 - d0;

        // Preserve CPP's staged interpolation grouping (BaseHeightMap.cpp:953-964).
        let delta_x_left = delta_x0 * (1.0 - fx) + fx * delta_x3;
        let delta_x_right = delta_x1 * (1.0 - fx) + fx * delta_x2;
        let delta_x = delta_x_left * (1.0 - fy) + fy * delta_x_right;
        let delta_y_left = delta_y0 * (1.0 - fx) + fx * delta_y3;
        let delta_y_right = delta_y1 * (1.0 - fx) + fx * delta_y2;
        let delta_y = delta_y_left * (1.0 - fy) + fy * delta_y_right;

        // CPP cross-products (2*MAP_XY_FACTOR/MAP_HEIGHT_SCALE, 0, deltaX)
        // and (0, 2*MAP_XY_FACTOR/MAP_HEIGHT_SCALE, deltaY). Here samples
        // are already in world-height units, so the equivalent horizontal
        // edge length is 2*self.scale. The common scaling cancels on normalize.
        let edge = 2.0 * self.scale;
        let normal = Vec3::new(-edge * delta_x, -edge * delta_y, edge * edge);
        if !normal.is_finite() || normal.length_squared() <= f32::EPSILON {
            Vec3::Z
        } else {
            normal.normalize()
        }
    }

    /// Intersect ray with terrain heightmap
    pub fn intersect_ray(&self, ray_start: Vec3, ray_end: Vec3) -> Option<Vec3> {
        let direction = ray_end - ray_start;
        let length = direction.length();

        if length == 0.0 {
            return None;
        }

        let normalized_dir = direction / length;
        let step_size = self.scale * 0.5; // Half a texel for accuracy
        let max_steps = (length / step_size).ceil() as u32;

        // March along the ray
        for i in 0..max_steps {
            let t = i as f32 * step_size;
            let current_pos = ray_start + normalized_dir * t;

            // Check if we're within terrain bounds
            if !self.is_valid_position(current_pos.x, current_pos.y) {
                continue;
            }

            let terrain_height = self.get_height_at(current_pos.x, current_pos.y);

            // Check intersection
            if current_pos.z <= terrain_height {
                // Found intersection, refine it
                return Some(Vec3::new(current_pos.x, current_pos.y, terrain_height));
            }
        }

        None
    }

    /// Check if world position is within heightmap bounds
    pub fn is_valid_position(&self, world_x: f32, world_y: f32) -> bool {
        let hm_x = world_x / self.scale;
        let hm_y = world_y / self.scale;

        hm_x >= 0.0 && hm_y >= 0.0 && hm_x < self.width as f32 && hm_y < self.height as f32
    }

    pub fn get_display_height(&self, x: i32, y: i32) -> u8 {
        let ndx = (x + self.draw_origin_x) + (self.width as i32) * (y + self.draw_origin_y);
        if ndx >= 0 && (ndx as usize) < self.heights.len() {
            (self.heights[ndx as usize] * (K_MAX_HEIGHT as f32)).round() as u8
        } else {
            0
        }
    }

    /// C++ `getClipHeight` — clamp indices then read the 8-bit sample.
    pub fn get_raw_height(&self, x_index: i32, y_index: i32) -> u8 {
        if self.width == 0 || self.height == 0 || self.heights.is_empty() {
            return 0;
        }
        let x = x_index.clamp(0, self.width as i32 - 1);
        let y = y_index.clamp(0, self.height as i32 - 1);
        let ndx = y * (self.width as i32) + x;
        if ndx >= 0 && (ndx as usize) < self.heights.len() {
            (self.heights[ndx as usize] * (K_MAX_HEIGHT as f32)).round() as u8
        } else {
            0
        }
    }

    pub fn set_raw_height(&mut self, x_index: i32, y_index: i32, height: u8) {
        let ndx = y_index * (self.width as i32) + x_index;
        if ndx >= 0 && (ndx as usize) < self.heights.len() {
            self.heights[ndx as usize] = height as f32 / K_MAX_HEIGHT as f32;
        }
    }

    pub fn get_tile_index(&self, x_index: i32, y_index: i32) -> i16 {
        let ndx = y_index * (self.width as i32) + x_index;
        if ndx >= 0 && (ndx as usize) < self.tile_ndxes.len() {
            self.tile_ndxes[ndx as usize]
        } else {
            0
        }
    }

    /// C++ `WorldHeightMap::getTerrainNameAt` indexes the logic map by
    /// floor(world / MAP_XY_FACTOR), clamps to map bounds, then shifts the
    /// packed tile index right by two because four grids share one tile.
    pub fn get_packed_terrain_tile_at_world(&self, world_x: f32, world_y: f32) -> u32 {
        if self.width == 0 || self.height == 0 || self.scale.abs() <= f32::EPSILON {
            return 0;
        }

        let max_x = self.width.saturating_sub(1) as i32;
        let max_y = self.height.saturating_sub(1) as i32;
        let x_index = ((world_x / self.scale).floor() as i32 + self.border_size).clamp(0, max_x);
        let y_index = ((world_y / self.scale).floor() as i32 + self.border_size).clamp(0, max_y);
        let packed_tile = self.get_tile_index(x_index, y_index) as i32;
        (packed_tile >> 2).max(0) as u32
    }

    /// Match C++ `WorldHeightMap::getTerrainColorAt`: floor/clamp the world
    /// position, unpack the 4-grid terrain tile index, sample the source tile
    /// mipped down to one BGRA pixel, and return RGB floats.
    pub fn get_terrain_color_at_world(
        &self,
        world_x: f32,
        world_y: f32,
        source_tiles: &[Option<TileData>],
    ) -> [f32; 3] {
        if self.width == 0 || self.height == 0 || self.scale.abs() <= f32::EPSILON {
            return [0.0, 0.0, 0.0];
        }

        let max_x = self.width.saturating_sub(1) as i32;
        let max_y = self.height.saturating_sub(1) as i32;
        let x_index = ((world_x / self.scale).floor() as i32 + self.border_size).clamp(0, max_x);
        let y_index = ((world_y / self.scale).floor() as i32 + self.border_size).clamp(0, max_y);
        let ndx = y_index * self.width as i32 + x_index;
        if ndx < 0 || (ndx as usize) >= self.heights.len() {
            return [0.0, 0.0, 0.0];
        }

        let tile_ndx = self.tile_ndxes.get(ndx as usize).copied().unwrap_or(0) >> 2;
        if tile_ndx < 0 {
            return [0.0, 0.0, 0.0];
        }

        let Some(Some(tile)) = source_tiles.get(tile_ndx as usize) else {
            return [0.0, 0.0, 0.0];
        };
        let pixel = tile.get_rgb_data_for_width(1);
        if pixel.len() < 3 {
            return [0.0, 0.0, 0.0];
        }

        [
            pixel[2] as f32 / 255.0,
            pixel[1] as f32 / 255.0,
            pixel[0] as f32 / 255.0,
        ]
    }

    /// Source-tile index under a world position, mirroring the
    /// floor/clamp/border unpack in `get_terrain_color_at_world`
    /// (C++ `WorldHeightMap::getTerrainColorAt` ndx/tileNdx math,
    /// WorldHeightMap.cpp:2333-2345). `None` outside the map or where no
    /// tile is assigned.
    pub fn tile_ndx_at_world(&self, world_x: f32, world_y: f32) -> Option<usize> {
        if self.width == 0 || self.height == 0 || self.scale.abs() <= f32::EPSILON {
            return None;
        }
        let max_x = self.width.saturating_sub(1) as i32;
        let max_y = self.height.saturating_sub(1) as i32;
        let x_index = ((world_x / self.scale).floor() as i32 + self.border_size).clamp(0, max_x);
        let y_index = ((world_y / self.scale).floor() as i32 + self.border_size).clamp(0, max_y);
        let ndx = y_index * self.width as i32 + x_index;
        if ndx < 0 || (ndx as usize) >= self.heights.len() {
            return None;
        }
        let tile_ndx = self.tile_ndxes.get(ndx as usize).copied().unwrap_or(0) >> 2;
        if tile_ndx < 0 {
            return None;
        }
        Some(tile_ndx as usize)
    }
}
