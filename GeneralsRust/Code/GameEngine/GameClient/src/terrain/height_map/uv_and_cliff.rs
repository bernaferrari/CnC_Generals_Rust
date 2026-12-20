//! Cliff info assignment and tile/atlas UV calculation.

use super::*;

const STRETCH_LIMIT: f32 = 1.5;
const TILE_LIMIT: f32 = 4.0;
const TALL_STRETCH_LIMIT: f32 = 2.0;
const DIAMOND_STRETCH_LIMIT: f32 = 2.4;

impl HeightMap {
    pub fn assign_cliff_info(&mut self, info: Vec<TCliffInfo>, ndxes: Vec<i16>) {
        self.cliff_info = info;
        if self.cliff_info.is_empty() {
            self.cliff_info.push(TCliffInfo::default());
        }
        self.cliff_info_ndxes = ndxes;
    }

    /// C++ `WorldHeightMap::getUVData` for the cell at `(x_index, y_index)`.
    pub fn get_uv_data(&self, x_index: i32, y_index: i32, full_tile: bool) -> HeightMapUvData {
        let x = x_index + self.draw_origin_x;
        let y = y_index + self.draw_origin_y;
        let ndx = y * self.width as i32 + x;
        if ndx < 0 || (ndx as usize) >= self.tile_ndxes.len() {
            return HeightMapUvData::default();
        }
        let tile_ndx = self.tile_ndxes[ndx as usize];
        self.get_uv_for_tile_index(ndx as usize, tile_ndx, full_tile)
    }

    /// C++ `WorldHeightMap::getUVForTileIndex` including `DO_OLD_UV` stretch.
    pub fn get_uv_for_tile_index(
        &self,
        ndx: usize,
        tile_ndx: i16,
        full_tile: bool,
    ) -> HeightMapUvData {
        let mut uv = HeightMapUvData::default();
        // Quarter-tile UVs when not a full tile; splat slots treat each cell as 0..1.
        if full_tile {
            uv.u = [0.0, 1.0, 1.0, 0.0];
            uv.v = [1.0, 1.0, 0.0, 0.0];
        } else {
            // C++ getUVForNdx: bit 0 picks the right half (minU = mid); bit 1
            // picks the half nearer the tile's top edge (maxV = mid, "y's are
            // flipped"), else the bottom half (minV = mid).
            let ou = if tile_ndx & 1 != 0 { 0.5 } else { 0.0 };
            let ov = if tile_ndx & 2 != 0 { 0.0 } else { 0.5 };
            uv.u = [ou, ou + 0.5, ou + 0.5, ou];
            uv.v = [ov + 0.5, ov + 0.5, ov, ov];
        }

        if full_tile || !self.adjust_cliff_textures {
            return uv;
        }

        if ndx < self.cliff_info_ndxes.len() {
            let cliff_ndx = self.cliff_info_ndxes[ndx] as usize;
            if cliff_ndx > 0 && cliff_ndx < self.cliff_info.len() {
                let info = self.cliff_info[cliff_ndx];
                let same_class = i32::from(tile_ndx >> 2) == (info.tile_index >> 2);
                if same_class {
                    uv.u = [info.u0, info.u1, info.u2, info.u3];
                    uv.v = [info.v0, info.v1, info.v2, info.v3];
                    uv.flip = info.flip;
                    uv.stretched = true;
                    return uv;
                }
            }
        }

        if full_tile {
            return uv;
        }

        let width = self.width as usize;
        if ndx + width + 1 >= self.heights.len() {
            return uv;
        }
        let h0 = self.get_raw_height((ndx % width) as i32, (ndx / width) as i32) as i32;
        let h1 = self.get_raw_height((ndx % width) as i32 + 1, (ndx / width) as i32) as i32;
        let h2 = self.get_raw_height((ndx % width) as i32 + 1, (ndx / width) as i32 + 1) as i32;
        let h3 = self.get_raw_height((ndx % width) as i32, (ndx / width) as i32 + 1) as i32;
        let min_h = h0.min(h1).min(h2).min(h3);
        let max_h = h0.max(h1).max(h2).max(h3);
        let delta_h = max_h - min_h;
        let height_scale = MAP_HEIGHT_SCALE / MAP_XY_FACTOR.max(f32::EPSILON);
        if (delta_h as f32) * height_scale < STRETCH_LIMIT {
            return uv;
        }

        let below_limit = min_h + (2 * delta_h + 1) / 3;
        let above_limit = min_h + (delta_h + 1) / 3;
        let below = [h0, h1, h2, h3]
            .iter()
            .filter(|h| **h < below_limit)
            .count();
        let above = [h0, h1, h2, h3]
            .iter()
            .filter(|h| **h > above_limit)
            .count();
        if above != 1
            && below != 1
            && (above != 2 || below != 2)
            && (delta_h as f32) * height_scale < DIAMOND_STRETCH_LIMIT
        {
            return uv;
        }

        let mut divisor = TILE_LIMIT / ((delta_h as f32) * height_scale).max(f32::EPSILON);
        divisor = divisor.clamp(1.0, TILE_LIMIT);
        let n_v = uv.v[2];
        let x_v = uv.v[0];
        let delta_v = x_v - n_v;

        if below == 1 || above > below {
            if h0 == min_h {
                uv.v[0] = n_v + delta_v / divisor;
            } else if h1 == min_h {
                uv.v[1] = n_v + delta_v / divisor;
            } else if h2 == min_h {
                uv.v[2] = x_v - delta_v / divisor;
            } else if h3 == min_h {
                uv.v[3] = x_v - delta_v / divisor;
            }
            uv.stretched = true;
        } else if above == 1 || below > above {
            if h0 == max_h {
                uv.v[0] = n_v + delta_v / divisor;
            } else if h1 == max_h {
                uv.v[1] = n_v + delta_v / divisor;
            } else if h2 == max_h {
                uv.v[2] = x_v - delta_v / divisor;
            } else if h3 == max_h {
                uv.v[3] = x_v - delta_v / divisor;
            }
            uv.stretched = true;
        } else if (delta_h as f32) * height_scale >= TALL_STRETCH_LIMIT {
            let n_u = uv.u[0];
            let x_u = uv.u[1];
            let mut dx = ((h3 - h2) as f32 * height_scale).hypot(1.0);
            let mut dy = ((h3 - h0) as f32 * height_scale).hypot(1.0);
            if dx < STRETCH_LIMIT {
                dx = 1.0;
            }
            if dy < STRETCH_LIMIT {
                dy = 1.0;
            }
            dx = dx.min(TILE_LIMIT) * (x_u - n_u);
            dy = dy.min(TILE_LIMIT) * (x_v - n_v);
            uv.u = [n_u, n_u + dx, n_u + dx, n_u];
            uv.v = [n_v + dy, n_v + dy, n_v, n_v];
            let mut dx1 = ((h1 - h0) as f32 * height_scale).hypot(1.0);
            let mut dy1 = ((h2 - h1) as f32 * height_scale).hypot(1.0);
            if dx1 < STRETCH_LIMIT {
                dx1 = 1.0;
            }
            if dy1 < STRETCH_LIMIT {
                dy1 = 1.0;
            }
            dx1 = dx1.min(TILE_LIMIT) * (x_u - n_u);
            dy1 = dy1.min(TILE_LIMIT) * (x_v - n_v);
            uv.u[1] = uv.u[0] + dx1;
            uv.v[1] = uv.v[3] + dy1;
            uv.stretched = true;
        }
        uv
    }

    /// C++ `WorldHeightMap::getUVForNdx` + the cliff remap of
    /// `getUVForTileIndex` (WorldHeightMap.cpp:1589-1634, 1737-1757),
    /// expressed against the composed terrain atlas: `tile_origin_px` is the
    /// source tile's `m_tileLocationInTexture` pixel origin, and `remap`
    /// carries the cliff/stretch class offsets
    /// (`minU = class.positionInTexture.x`,
    /// `maxV = class.positionInTexture.y + class.width*TILE_PIXEL_EXTENT`,
    /// both normalized, and `vFactor = TEXTURE_WIDTH / terrainTexHeight`)
    /// applied as `U = info.u + minU`, `V = info.v * vFactor + maxV`.
    /// `full_tile` skips the quadrant split (:1618-1633, 1721-1723).
    pub fn uv_for_tile_atlas(
        tile_ndx: i16,
        full_tile: bool,
        tile_origin_px: (i32, i32),
        texture_width: f32,
        terrain_tex_height: f32,
        remap: Option<(&TCliffInfo, f32, f32, f32)>,
    ) -> HeightMapUvData {
        const TILE_PIXEL_EXTENT_PX: f32 = 64.0; // textures.rs TILE_PIXEL_EXTENT
        let tex_height = if terrain_tex_height > 0.0 {
            terrain_tex_height
        } else {
            texture_width
        };
        let mut min_u = tile_origin_px.0 as f32;
        let mut min_v = tile_origin_px.1 as f32;
        let mut max_u = min_u + TILE_PIXEL_EXTENT_PX;
        let mut max_v = min_v + TILE_PIXEL_EXTENT_PX;
        min_u /= texture_width;
        min_v /= tex_height;
        max_u /= texture_width;
        max_v /= tex_height;
        let mut uv = HeightMapUvData::default();
        if !full_tile {
            // Tiles are 64x64 pixels, height grids map to 32x32: split to the
            // proper quadrant (y's are flipped, C++ :1623-1632).
            let mid_x = (min_u + max_u) / 2.0;
            let mid_y = (min_v + max_v) / 2.0;
            if tile_ndx & 2 != 0 {
                max_v = mid_y;
            } else {
                min_v = mid_y;
            }
            if tile_ndx & 1 != 0 {
                min_u = mid_x;
            } else {
                max_u = mid_x;
            }
        }
        uv.u = [min_u, max_u, max_u, min_u];
        uv.v = [max_v, max_v, min_v, min_v];
        if let Some((info, class_min_u_px, class_max_v_px, v_factor)) = remap {
            let min_u_class = class_min_u_px / texture_width;
            let max_v_class = class_max_v_px / tex_height;
            uv.u = [
                info.u0 + min_u_class,
                info.u1 + min_u_class,
                info.u2 + min_u_class,
                info.u3 + min_u_class,
            ];
            uv.v = [
                info.v0 * v_factor + max_v_class,
                info.v1 * v_factor + max_v_class,
                info.v2 * v_factor + max_v_class,
                info.v3 * v_factor + max_v_class,
            ];
            uv.flip = info.flip;
            uv.stretched = true;
        }
        uv
    }

    /// Grid cell + in-cell fraction under a world position (the floor/clamp/
    /// border math shared by `get_packed_terrain_tile_at_world` and the UV
    /// functions; C++ WorldHeightMap.cpp:2333-2345).
    pub fn cell_grid_at_world(&self, world_x: f32, world_z: f32) -> (i32, i32, f32, f32) {
        let scale = if self.scale.abs() > f32::EPSILON {
            self.scale
        } else {
            MAP_XY_FACTOR
        };
        let max_x = self.width.saturating_sub(1) as i32;
        let max_y = self.height.saturating_sub(1) as i32;
        let ix = ((world_x / scale).floor() as i32 + self.border_size).clamp(0, max_x);
        let iy = ((world_z / scale).floor() as i32 + self.border_size).clamp(0, max_y);
        let fx = (world_x / scale + self.border_size as f32 - ix as f32).clamp(0.0, 1.0);
        let fy = (world_z / scale + self.border_size as f32 - iy as f32).clamp(0.0, 1.0);
        (ix, iy, fx, fy)
    }

    /// World-space UV for a terrain vertex: C++ `getUVData` semantics
    /// (WorldHeightMap.cpp:1663-1694 → getUVForTileIndex). Each cell samples
    /// its quarter of the shared 64-px source tile (getUVForNdx
    /// :1618-1633), so adjacent cells read contiguous quarters of the tile
    /// art instead of repeating one full tile per cell (the per-cell repeat
    /// was the visible tile-boundary lattice), and stretched/cliff cells get
    /// the DO_OLD_UV v-remap from `get_uv_for_tile_index`.
    pub fn cell_uv_at_world(&self, world_x: f32, world_z: f32) -> [f32; 2] {
        let (ix, iy, fx, fy) = self.cell_grid_at_world(world_x, world_z);
        self.cell_uv(ix, iy, fx, fy)
    }

    /// UV inside cell `(ix, iy)` (grid coordinates including the border) at
    /// fractional position `(fx, fy)`, relative to the cell's 64-px source
    /// tile (see [`Self::cell_uv_at_world`]).
    pub fn cell_uv(&self, ix: i32, iy: i32, fx: f32, fy: f32) -> [f32; 2] {
        self.cell_uv_with_stretch(ix, iy, fx, fy).0
    }

    /// [`Self::cell_uv`] plus whether the cell uses stretched cliff UVs.
    pub fn cell_uv_with_stretch(&self, ix: i32, iy: i32, fx: f32, fy: f32) -> ([f32; 2], bool) {
        let uv = self.get_uv_data(ix - self.draw_origin_x, iy - self.draw_origin_y, false);
        // Bilinear the four corner UVs (C++ interpolates the corner U/V
        // across the cell's two triangles; a single bilinear matches that
        // for the axis-aligned quarter layout).
        let uu = uv.u[0] * (1.0 - fx) * (1.0 - fy)
            + uv.u[1] * fx * (1.0 - fy)
            + uv.u[2] * fx * fy
            + uv.u[3] * (1.0 - fx) * fy;
        let vv = uv.v[0] * (1.0 - fx) * (1.0 - fy)
            + uv.v[1] * fx * (1.0 - fy)
            + uv.v[2] * fx * fy
            + uv.v[3] * (1.0 - fx) * fy;
        ([uu, vv], uv.stretched)
    }
}
