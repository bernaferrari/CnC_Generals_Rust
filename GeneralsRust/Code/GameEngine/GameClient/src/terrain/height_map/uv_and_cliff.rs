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

}
