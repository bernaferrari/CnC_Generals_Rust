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

    /// C++ `updateShorelineTiles` over the full map.
    pub fn rebuild_shoreline_tiles(
        &self,
        water_height: impl Fn(f32, f32) -> f32,
        transparent_depth: f32,
        show_soft_edge: bool,
    ) -> Vec<ShoreLineTile> {
        let x = 0..self.width.saturating_sub(1) as i32;
        let y = 0..self.height.saturating_sub(1) as i32;
        self.rebuild_shoreline_cells(water_height, transparent_depth, show_soft_edge, x, y)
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

    pub fn assign_extra_blended_tiles(&mut self, tiles: Vec<BlendTileInfo>) {
        self.extra_blended_tiles = tiles;
    }

    /// C++ `WorldHeightMap::getExtraAlphaUVData`.
    /// Returns `Some` when the extra-blend ndx is non-zero. Missing blend-tile
    /// records still produce unit UVs so the GPU second pass can emit geometry.
    pub fn get_extra_alpha_uv_data(&self, x_index: i32, y_index: i32) -> Option<ExtraAlphaUvData> {
        let ndx = y_index * (self.width as i32) + x_index;
        if ndx < 0 || (ndx as usize) >= self.extra_blend_tile_ndxes.len() {
            return None;
        }
        let blend_ndx = self.extra_blend_tile_ndxes[ndx as usize];
        if blend_ndx == 0 {
            return None;
        }

        let mut data = ExtraAlphaUvData::default();
        let blend = if (blend_ndx as usize) < self.blended_tiles.len() {
            Some(&self.blended_tiles[blend_ndx as usize])
        } else if (blend_ndx as usize) < self.extra_blended_tiles.len() {
            Some(&self.extra_blended_tiles[blend_ndx as usize])
        } else {
            None
        };
        let Some(blend) = blend else {
            return Some(data);
        };
        let uv = self.get_uv_for_tile_index(ndx as usize, blend.blend_ndx as i16, false);
        data.u = uv.u;
        data.v = uv.v;
        data.cliff = uv.stretched;

        if blend.horiz != 0 {
            data.need_flip = (blend.inverted & FLIPPED_MASK) != 0;
            if (blend.inverted & INVERTED_MASK) != 0 {
                data.alpha[0] = 255;
                data.alpha[3] = 255;
            } else {
                data.alpha[1] = 255;
                data.alpha[2] = 255;
            }
        }
        if blend.vert != 0 {
            data.need_flip = (blend.inverted & FLIPPED_MASK) != 0;
            if (blend.inverted & INVERTED_MASK) != 0 {
                data.alpha[0] = 255;
                data.alpha[1] = 255;
            } else {
                data.alpha[2] = 255;
                data.alpha[3] = 255;
            }
        }
        if blend.right_diagonal != 0 {
            if (blend.inverted & INVERTED_MASK) != 0 {
                data.alpha[1] = 255;
                if blend.long_diagonal != 0 {
                    data.alpha[0] = 255;
                    data.alpha[2] = 255;
                }
            } else {
                data.need_flip = true;
                data.alpha[2] = 255;
                if blend.long_diagonal != 0 {
                    data.alpha[1] = 255;
                    data.alpha[3] = 255;
                }
            }
        }
        if blend.left_diagonal != 0 {
            if (blend.inverted & INVERTED_MASK) != 0 {
                data.need_flip = true;
                data.alpha[0] = 255;
                if blend.long_diagonal != 0 {
                    data.alpha[1] = 255;
                    data.alpha[3] = 255;
                }
            } else {
                data.alpha[3] = 255;
                if blend.long_diagonal != 0 {
                    data.alpha[0] = 255;
                    data.alpha[2] = 255;
                }
            }
        }
        if blend.custom_blend_edge_class >= 0 {
            data.alpha = [0, 0, 0, 0];
            data.need_flip = false;
        }
        Some(data)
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

    /// Build the extra-blend overlay mesh for packed `i | (j << 16)` tiles.
    /// Two triangles per tile (6 verts), honoring `need_flip`.
    pub fn build_extra_blend_draw_mesh(&self, positions: &[u32]) -> ExtraBlendDrawMesh {
        self.build_extra_blend_draw_mesh_for_window(
            positions,
            self.draw_origin_x,
            self.draw_origin_y,
            self.draw_width,
            self.draw_height,
        )
    }

    pub fn build_extra_blend_draw_mesh_for_window(
        &self,
        positions: &[u32],
        draw_origin_x: i32,
        draw_origin_y: i32,
        draw_width: i32,
        draw_height: i32,
    ) -> ExtraBlendDrawMesh {
        let owned_positions;
        let positions = if positions.is_empty() {
            owned_positions = self.collect_extra_blend_tile_positions();
            owned_positions.as_slice()
        } else {
            positions
        };
        self.build_extra_blend_draw_mesh_for_positions(
            positions,
            draw_origin_x,
            draw_origin_y,
            draw_width,
            draw_height,
        )
    }

    /// Build from an already indexed selection. An empty slice means no tiles.
    pub(in super::super) fn build_extra_blend_draw_mesh_for_positions(
        &self,
        positions: &[u32],
        draw_origin_x: i32,
        draw_origin_y: i32,
        draw_width: i32,
        draw_height: i32,
    ) -> ExtraBlendDrawMesh {
        let x_extent = self.width as i32;
        let y_extent = self.height as i32;
        let mut draw_edge_x = draw_origin_x + draw_width - 1;
        let mut draw_edge_y = draw_origin_y + draw_height - 1;
        if draw_edge_x > x_extent - 1 {
            draw_edge_x = x_extent - 1;
        }
        if draw_edge_y > y_extent - 1 {
            draw_edge_y = y_extent - 1;
        }

        let mut mesh = ExtraBlendDrawMesh::default();
        let scale = self.scale;
        let border = self.border_size as f32;

        for packed in positions {
            let x = (packed & 0xffff) as i32;
            let y = (packed >> 16) as i32;
            if x < draw_origin_x || x >= draw_edge_x || y < draw_origin_y || y >= draw_edge_y {
                continue;
            }
            if x < 0 || y < 0 || x + 1 >= x_extent || y + 1 >= y_extent {
                continue;
            }
            let Some(uv) = self.get_extra_alpha_uv_data(x, y) else {
                continue;
            };

            let x0 = (x as f32 - border) * scale;
            let z0 = (y as f32 - border) * scale;
            let x1 = ((x + 1) as f32 - border) * scale;
            let z1 = ((y + 1) as f32 - border) * scale;
            let p0 = self.world_height_at_index(x as u32, y as u32);
            let p1 = self.world_height_at_index((x + 1) as u32, y as u32);
            let p2 = self.world_height_at_index((x + 1) as u32, (y + 1) as u32);
            let p3 = self.world_height_at_index(x as u32, (y + 1) as u32);

            let mut flip = uv.need_flip;
            if uv.cliff && (p0 - p2).abs() > (p1 - p3).abs() {
                flip = true;
            }

            let corners = [
                ExtraBlendDrawVertex {
                    position: [x0, p0, z0],
                    tex_coords: [uv.u[0], uv.v[0]],
                    color: [1.0, 1.0, 1.0, uv.alpha[0] as f32 / 255.0],
                },
                ExtraBlendDrawVertex {
                    position: [x1, p1, z0],
                    tex_coords: [uv.u[1], uv.v[1]],
                    color: [1.0, 1.0, 1.0, uv.alpha[1] as f32 / 255.0],
                },
                ExtraBlendDrawVertex {
                    position: [x1, p2, z1],
                    tex_coords: [uv.u[2], uv.v[2]],
                    color: [1.0, 1.0, 1.0, uv.alpha[2] as f32 / 255.0],
                },
                ExtraBlendDrawVertex {
                    position: [x0, p3, z1],
                    tex_coords: [uv.u[3], uv.v[3]],
                    color: [1.0, 1.0, 1.0, uv.alpha[3] as f32 / 255.0],
                },
            ];

            // C++ HeightMap.cpp extra-blend IB: flip uses 1,3,0 / 1,2,3 else 0,2,3 / 0,1,2.
            let order: [usize; 6] = if flip {
                [1, 3, 0, 1, 2, 3]
            } else {
                [0, 2, 3, 0, 1, 2]
            };
            let base = mesh.vertices.len() as u32;
            for (i, corner) in order.into_iter().enumerate() {
                mesh.vertices.push(corners[corner]);
                mesh.indices.push(base + i as u32);
            }
            mesh.tile_count += 1;
        }

        mesh
    }

    /// Matches C++ WorldHeightMap::getPointerToTileData. Given a tile data
    /// source (callback for get_raw_tile_data) and blend tiles, returns the
    /// BGRA pixel data for the tile at (x_index, y_index) blended with any
    /// overlay tiles, then the extra-blend (3-way) overlay when present.
    pub fn get_pointer_to_tile_data<F>(
        &self,
        x_index: i32,
        y_index: i32,
        width: i32,
        source_tiles: &[Option<super::super::textures::TileData>; NUM_SOURCE_TILES],
        blend_tiles: &[super::super::textures::BlendTileInfo; NUM_BLEND_TILES],
        alpha_tiles: &[Option<Vec<u8>>; NUM_ALPHA_TILES],
        get_raw_tile_data: &F,
    ) -> Option<Vec<u8>>
    where
        F: Fn(i16, i32, &mut [u8]) -> bool,
    {
        if y_index < 0
            || x_index < 0
            || x_index >= self.width as i32
            || y_index >= self.height as i32
        {
            return None;
        }
        let ndx = y_index * (self.width as i32) + x_index;
        if ndx < 0 || (ndx as usize) >= self.heights.len() {
            return None;
        }

        let tile_ndx = self.tile_ndxes.get(ndx as usize).copied().unwrap_or(0);
        let data_len = (width * width * 4) as usize;
        let mut buffer = vec![0u8; data_len];

        if get_raw_tile_data(tile_ndx, width, &mut buffer) {
            let blend_ndx = self
                .blend_tile_ndxes
                .get(ndx as usize)
                .copied()
                .unwrap_or(0);
            Self::apply_blend_overlay(
                &mut buffer,
                blend_ndx,
                width,
                blend_tiles,
                alpha_tiles,
                get_raw_tile_data,
            );
            // C++ 3-way extra blend: second alpha composite after first overlay.
            let extra_ndx = self
                .extra_blend_tile_ndxes
                .get(ndx as usize)
                .copied()
                .unwrap_or(0);
            Self::apply_blend_overlay(
                &mut buffer,
                extra_ndx,
                width,
                blend_tiles,
                alpha_tiles,
                get_raw_tile_data,
            );
            return Some(buffer);
        }

        None
    }

    /// Alpha-composite one blend overlay into `buffer` when `blend_ndx > 0`.
    fn apply_blend_overlay<F>(
        buffer: &mut [u8],
        blend_ndx: i16,
        width: i32,
        blend_tiles: &[super::super::textures::BlendTileInfo; NUM_BLEND_TILES],
        alpha_tiles: &[Option<Vec<u8>>; NUM_ALPHA_TILES],
        get_raw_tile_data: &F,
    ) where
        F: Fn(i16, i32, &mut [u8]) -> bool,
    {
        if blend_ndx <= 0 || (blend_ndx as usize) >= NUM_BLEND_TILES {
            return;
        }
        let blend = &blend_tiles[blend_ndx as usize];
        let mut blend_buffer = vec![0u8; buffer.len()];
        if !get_raw_tile_data(blend.blend_ndx as i16, width, &mut blend_buffer) {
            return;
        }
        let alpha_data = Self::get_rgb_alpha_data_for_width(width, blend, alpha_tiles);
        let pixel_count = (width * width) as usize;
        for i in 0..pixel_count {
            let base = i * 4;
            let a = alpha_data.get(base + 3).copied().unwrap_or(0);
            let b_blend = blend_buffer[base] as i32;
            let g_blend = blend_buffer[base + 1] as i32;
            let r_blend = blend_buffer[base + 2] as i32;
            let a_i = a as i32;
            let inv_a = 255 - a_i;
            buffer[base] = ((b_blend * a_i) / 255 + (buffer[base] as i32 * inv_a) / 255) as u8;
            buffer[base + 1] =
                ((g_blend * a_i) / 255 + (buffer[base + 1] as i32 * inv_a) / 255) as u8;
            buffer[base + 2] =
                ((r_blend * a_i) / 255 + (buffer[base + 2] as i32 * inv_a) / 255) as u8;
            buffer[base + 3] = 255;
        }
    }

    /// Matches C++ WorldHeightMap::getRGBAlphaDataForWidth.
    /// Returns the alpha tile data for the given blend direction.
    pub(super) fn get_rgb_alpha_data_for_width(
        width: i32,
        blend: &super::super::textures::BlendTileInfo,
        alpha_tiles: &[Option<Vec<u8>>; NUM_ALPHA_TILES],
    ) -> Vec<u8> {
        let mut alpha_ndx = 0usize;
        if blend.horiz != 0 {
            alpha_ndx = K_HORIZ;
        } else if blend.vert != 0 {
            alpha_ndx = K_VERT;
        } else if blend.right_diagonal != 0 {
            alpha_ndx = K_RDIAG;
            if blend.long_diagonal != 0 {
                alpha_ndx = K_LRDIAG;
            }
        } else if blend.left_diagonal != 0 {
            alpha_ndx = K_LDIAG;
            if blend.long_diagonal != 0 {
                alpha_ndx = K_LLDIAG;
            }
        }
        if blend.inverted != 0 {
            alpha_ndx += K_INV;
        }

        let pixels_per_side = width as usize;
        let data_len = pixels_per_side * pixels_per_side * 4;
        if let Some(Some(alpha)) = alpha_tiles.get(alpha_ndx) {
            if alpha.len() >= data_len {
                return alpha.clone();
            }
        }

        vec![0u8; data_len]
    }
}
