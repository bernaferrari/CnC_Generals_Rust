//! Cell flip states, shoreline tiles, blend/extra-blend overlays, and tile compositing.

use super::*;

impl HeightMap {
    /// C++ `m_cellFlipState` evaluation: `FlatHeightMapRenderObjClass` clears
    /// the bits, then each `W3DTerrainBackground` tile (16x16 cells) runs
    /// `setFlipRecursive` — a quadtree that flips the four corners of any
    /// height-uniform block (W3DTerrainBackground.cpp:397-440). Leaf cells
    /// (`width == 1`) always match. Returns one bool per cell in row-major
    /// map order; out-of-map writes are dropped like C++ bounds silently do
    /// for the shoreline consumers.
    pub fn compute_cpp_flip_states(&self) -> Vec<bool> {
        const CELLS_PER_TILE: i32 = 16;
        let width = self.width as i32;
        let height = self.height as i32;
        let mut states = vec![false; (width.max(0) * height.max(0)) as usize];
        if width < 1 || height < 1 {
            return states;
        }
        let limit_x = width - 1;
        let limit_y = height - 1;
        let tiles_x = (width + CELLS_PER_TILE - 2) / CELLS_PER_TILE;
        let tiles_y = (height + CELLS_PER_TILE - 2) / CELLS_PER_TILE;
        for tile_y in 0..tiles_y {
            for tile_x in 0..tiles_x {
                let x_origin = tile_x * CELLS_PER_TILE;
                let y_origin = tile_y * CELLS_PER_TILE;
                let mut stack = vec![(0i32, 0i32, CELLS_PER_TILE)];
                while let Some((x_offset, y_offset, tile_width)) = stack.pop() {
                    let min_x = x_origin + x_offset;
                    let min_y = y_origin + y_offset;
                    let corner = self.get_raw_height(min_x, min_y);
                    let mut uniform = true;
                    'scan: for i in 0..=tile_width {
                        for j in 0..=tile_width {
                            let k = (min_x + i).min(limit_x);
                            let l = (min_y + j).min(limit_y);
                            if corner != self.get_raw_height(k, l) {
                                uniform = false;
                                break 'scan;
                            }
                        }
                    }
                    if tile_width == 1 {
                        uniform = true;
                    }
                    if uniform {
                        for (cx, cy) in [
                            (min_x, min_y),
                            (min_x + tile_width, min_y),
                            (min_x + tile_width, min_y + tile_width),
                            (min_x, min_y + tile_width),
                        ] {
                            if cx >= 0 && cy >= 0 && cx < width && cy < height {
                                states[(cy * width + cx) as usize] = true;
                            }
                        }
                        continue;
                    }
                    let half = tile_width / 2;
                    if half == 0 {
                        continue;
                    }
                    stack.push((x_offset, y_offset, half));
                    stack.push((x_offset, y_offset + half, half));
                    stack.push((x_offset + half, y_offset, half));
                    stack.push((x_offset + half, y_offset + half, half));
                }
            }
        }
        // C++ WorldHeightMap.cpp:2166-2183 also ORs primary blend-tile diagonal
        // flips (getAlphaUVData `needFlip`) into `m_cellFlipState` before
        // BaseHeightMap::updateShorelineTiles reads `getQuickFlipState`.
        for y in 0..limit_y {
            for x in 0..limit_x {
                let ndx = (y * width + x) as usize;
                let blend_ndx = self.blend_tile_ndxes.get(ndx).copied().unwrap_or(0);
                if blend_ndx <= 0 {
                    continue;
                }
                let Some(blend) = self.blended_tiles.get(blend_ndx as usize) else {
                    continue;
                };
                if blend.custom_blend_edge_class >= 0 {
                    continue;
                }
                let mut need_flip = false;
                if blend.horiz != 0 || blend.vert != 0 {
                    need_flip = (blend.inverted & FLIPPED_MASK) != 0;
                }
                if blend.right_diagonal != 0 && (blend.inverted & INVERTED_MASK) == 0 {
                    need_flip = true;
                }
                if blend.left_diagonal != 0 && (blend.inverted & INVERTED_MASK) != 0 {
                    need_flip = true;
                }
                if need_flip {
                    states[ndx] = true;
                }
            }
        }
        states
    }

    pub(crate) fn rebuild_shoreline_cells(
        &self,
        water_height: impl Fn(f32, f32) -> f32,
        transparent_depth: f32,
        show_soft_edge: bool,
        columns: std::ops::Range<i32>,
        rows: std::ops::Range<i32>,
    ) -> Vec<ShoreLineTile> {
        if columns.is_empty() || rows.is_empty() {
            return Vec::new();
        }
        if !show_soft_edge || transparent_depth <= f32::EPSILON || self.width < 2 || self.height < 2 {
            return Vec::new();
        }
        let depth_scale = 1.0 / transparent_depth;
        let border = self.border_size;
        let scale = if self.scale.abs() > f32::EPSILON {
            self.scale
        } else {
            MAP_XY_FACTOR
        };
        let sample_row = |row, samples: &mut [f32]| {
            let y = (row - border) as f32 * scale;
            for (col, water) in samples.iter_mut().enumerate() {
                let x = (columns.start + col as i32 - border) as f32 * scale;
                *water = water_height(x, y);
            }
        };
        let sample_count = (columns.end - columns.start + 1) as usize;
        let mut top = vec![0.0; sample_count];
        let mut bottom = vec![0.0; sample_count];
        sample_row(rows.start, &mut top);
        let flip_states = self.compute_cpp_flip_states();
        let mut tiles = Vec::new();
        for j in rows {
            sample_row(j + 1, &mut bottom);
            for (col, i) in columns.clone().enumerate() {
                let x0 = (i - border) as f32 * scale;
                let y0 = (j - border) as f32 * scale;
                let x1 = (i - border + 1) as f32 * scale;
                let y1 = (j - border + 1) as f32 * scale;
                let [w0, w1, w2, w3] = [top[col], top[col + 1], bottom[col + 1], bottom[col]];
                if w0 <= 0.0 || w1 <= 0.0 || w2 <= 0.0 || w3 <= 0.0 {
                    continue;
                }
                let t0 = self.world_height_at_index(i as u32, j as u32);
                let t1 = self.world_height_at_index((i + 1) as u32, j as u32);
                let t2 = self.world_height_at_index((i + 1) as u32, (j + 1) as u32);
                let t3 = self.world_height_at_index(i as u32, (j + 1) as u32);
                let mut water_side = 0u8;
                if w0 > t0 {
                    water_side |= 1;
                }
                if w1 > t1 {
                    water_side |= 2;
                }
                if w2 > t2 {
                    water_side |= 4;
                }
                if w3 > t3 {
                    water_side |= 8;
                }
                if water_side == 0 {
                    continue;
                }
                if water_side == 0xf
                    && (w0 - t0) >= transparent_depth
                    && (w1 - t1) >= transparent_depth
                    && (w2 - t2) >= transparent_depth
                    && (w3 - t3) >= transparent_depth
                {
                    continue;
                }
                tiles.push(ShoreLineTile {
                    packed_xy: (i as u32) | ((j as u32) << 16),
                    verts: [[x0, t0, y0], [x1, t1, y0], [x1, t2, y1], [x0, t3, y1]],
                    t: [
                        ((w0 - t0) * depth_scale).clamp(0.0, 1.0),
                        ((w1 - t1) * depth_scale).clamp(0.0, 1.0),
                        ((w2 - t2) * depth_scale).clamp(0.0, 1.0),
                        ((w3 - t3) * depth_scale).clamp(0.0, 1.0),
                    ],
                    flip: flip_states
                        .get((j * self.width as i32 + i).max(0) as usize)
                        .copied()
                        .unwrap_or(false),
                });
            }
            std::mem::swap(&mut top, &mut bottom);
        }
        tiles
    }

    pub fn get_blend_tile_index(&self, x_index: i32, y_index: i32) -> i16 {
        let ndx = y_index * (self.width as i32) + x_index;
        if ndx >= 0 && (ndx as usize) < self.blend_tile_ndxes.len() {
            self.blend_tile_ndxes[ndx as usize]
        } else {
            0
        }
    }

    pub fn get_extra_blend_tile_index(&self, x_index: i32, y_index: i32) -> i16 {
        let ndx = y_index * (self.width as i32) + x_index;
        if ndx >= 0 && (ndx as usize) < self.extra_blend_tile_ndxes.len() {
            self.extra_blend_tile_ndxes[ndx as usize]
        } else {
            0
        }
    }

    /// Assign parsed map extra-blend indices (must match sample count).
    pub fn assign_extra_blend_tile_ndxes(&mut self, ndxes: Vec<i16>) {
        self.extra_blend_tile_ndxes = ndxes;
    }

    pub fn assign_blended_tiles(&mut self, tiles: Vec<BlendTileInfo>) {
        self.blended_tiles = tiles;
    }

    /// C++ `HeightMapRenderObjClass` packs extra-blend cells as `i | (j << 16)`.
    /// Scans cells (not vertices): `0..width-1` × `0..height-1`.
    pub fn collect_extra_blend_tile_positions(&self) -> Vec<u32> {
        collect_extra_blend_tile_positions(
            self.width as i32,
            self.height as i32,
            &self.extra_blend_tile_ndxes,
        )
    }

}
