//! Radar shroud grid, partition-cell paint cache, and shroud overlay texture.

use super::*;

/// Geometry that decides how partition cells map to radar pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PartitionPaintKey {
    width: u32,
    height: u32,
    has_map_extent: bool,
    bits: [u32; 7],
}

#[derive(Debug, Clone)]
pub(super) struct PartitionPaint {
    key: PartitionPaintKey,
    columns: Vec<PartitionPaintSpan>,
    rows: Vec<PartitionPaintSpan>,
    pub(super) painted_revision: Option<u64>,
    source_revision: Option<Arc<()>>,
}

#[derive(Debug, Clone)]
struct PartitionPaintSpan {
    pixels: std::ops::Range<usize>,
    cell: Option<usize>,
}

fn partition_paint_axis<const PIXELS: usize>(
    cells: u32,
    cell_size: f32,
    origin: f32,
    map_min: f32,
    sample: Option<f32>,
) -> Vec<PartitionPaintSpan> {
    if cell_size <= f32::EPSILON || cells == 0 {
        return vec![PartitionPaintSpan {
            pixels: 0..PIXELS,
            cell: None,
        }];
    }
    let mut owners = [None; PIXELS];
    if let Some(sample) = sample {
        let to_pixel = |world: f32| {
            (((world - map_min) / sample) as i32).clamp(0, PIXELS as i32 - 1) as usize
        };
        for cell in 0..cells {
            let min = to_pixel(origin + cell as f32 * cell_size);
            let max = to_pixel(origin + (cell + 1) as f32 * cell_size);
            // Rectangle edges are inclusive. Later cells own shared pixels.
            owners[min.min(max)..=min.max(max)].fill(Some(cell as usize));
        }
    } else {
        for (index, owner) in owners.iter_mut().take(cells as usize).enumerate() {
            *owner = Some(index);
        }
    }

    let mut spans: Vec<PartitionPaintSpan> = Vec::new();
    for (index, cell) in owners.into_iter().enumerate() {
        if let Some(last) = spans.last_mut().filter(|span| span.cell == cell) {
            last.pixels.end = index + 1;
        } else {
            spans.push(PartitionPaintSpan {
                pixels: index..index + 1,
                cell,
            });
        }
    }
    spans
}

impl RadarSystem {
    /// Clear entire shroud (for scenarios without fog of war)
    /// Matches C++ Radar::clearShroud (virtual method in Radar.h line 194)
    pub fn clear_shroud(&mut self) {
        for cell in &mut self.shroud_grid {
            *cell = CellShroudStatus::Clear;
        }
        self.shroud_cleared = true;
        self.terrain_dirty = true;
        self.shroud_revision = self.shroud_revision.wrapping_add(1);
    }

    /// Set shroud level at specific radar cell
    /// Matches C++ Radar::setShroudLevel (virtual method in Radar.h line 197)
    pub fn set_shroud_level(&mut self, x: i32, y: i32, status: CellShroudStatus) {
        // Bounds check
        if x < 0 || x >= RADAR_CELL_WIDTH as i32 || y < 0 || y >= RADAR_CELL_HEIGHT as i32 {
            return;
        }

        let index = (y as usize * RADAR_CELL_WIDTH as usize) + x as usize;
        if let Some(cell) = self.shroud_grid.get_mut(index) {
            // The revision keys the resident radar shroud texture; repainting
            // a cell with its current status is not a change.
            if *cell != status {
                *cell = status;
                self.shroud_revision = self.shroud_revision.wrapping_add(1);
            }
            self.terrain_dirty = true;
        }
    }

    /// C++ `W3DRadar::setShroudLevel` — partition shroud-cell indices, not
    /// radar pixels. Converts the cell relative to its admitted grid origin
    /// to world, then `worldToRadar`, and paints the radar-pixel rectangle.
    /// The C++ zero-origin calculation is unchanged when the origin is zero.
    pub fn set_shroud_level_from_partition_cell(
        &mut self,
        shroud_x: i32,
        shroud_y: i32,
        status: CellShroudStatus,
        cell_width: f32,
        cell_height: f32,
        world_origin_xy: [f32; 2],
    ) {
        if cell_width <= f32::EPSILON || cell_height <= f32::EPSILON {
            return;
        }
        if !self.has_map_extent() {
            self.set_shroud_level(shroud_x, shroud_y, status);
            return;
        }
        let map_min_x = world_origin_xy[0] + shroud_x as f32 * cell_width;
        let map_min_y = world_origin_xy[1] + shroud_y as f32 * cell_height;
        let map_max_x = world_origin_xy[0] + (shroud_x + 1) as f32 * cell_width;
        let map_max_y = world_origin_xy[1] + (shroud_y + 1) as f32 * cell_height;
        let Some(radar_min) = self.world_to_radar(&Coord3D::new(map_min_x, map_min_y, 0.0)) else {
            return;
        };
        let Some(radar_max) = self.world_to_radar(&Coord3D::new(map_max_x, map_max_y, 0.0)) else {
            return;
        };
        let x0 = radar_min.x.min(radar_max.x);
        let x1 = radar_min.x.max(radar_max.x);
        let y0 = radar_min.y.min(radar_max.y);
        let y1 = radar_min.y.max(radar_max.y);
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.set_shroud_level(x, y, status);
            }
        }
    }

    /// Project row-major partition statuses as a clear followed by the original
    /// ordered cell paints. An overlapped pixel takes the last cell on each axis.
    /// The callback is only queried for cells that own visible radar pixels.
    /// Reuse a source token only while its cell statuses stay the same.
    pub fn paint_shroud_from_partition_cells(
        &mut self,
        width: u32,
        height: u32,
        cell_size: f32,
        world_origin_xy: [f32; 2],
        source_revision: Option<&Arc<()>>,
        mut status_at: impl FnMut(usize) -> CellShroudStatus,
    ) {
        let has_map_extent = self.has_map_extent();
        let key = PartitionPaintKey {
            width,
            height,
            has_map_extent,
            bits: [
                cell_size.to_bits(),
                world_origin_xy[0].to_bits(),
                world_origin_xy[1].to_bits(),
                self.map_extent.lo.x.to_bits(),
                self.map_extent.lo.y.to_bits(),
                self.x_sample.to_bits(),
                self.y_sample.to_bits(),
            ],
        };
        if self.partition_paint.as_ref().is_some_and(|last| last.key != key) {
            self.partition_paint = None;
        }
        let paint = self.partition_paint.get_or_insert_with(|| PartitionPaint {
            key,
            columns: partition_paint_axis::<{ RADAR_CELL_WIDTH as usize }>(
                width,
                cell_size,
                world_origin_xy[0],
                self.map_extent.lo.x,
                has_map_extent.then_some(self.x_sample),
            ),
            rows: partition_paint_axis::<{ RADAR_CELL_HEIGHT as usize }>(
                height,
                cell_size,
                world_origin_xy[1],
                self.map_extent.lo.y,
                has_map_extent.then_some(self.y_sample),
            ),
            painted_revision: None,
            source_revision: None,
        });
        // Until another radar operation touches the grid, every rectangle
        // still has the uniform value set by its last partition paint.
        let rects_are_uniform = paint.painted_revision == Some(self.shroud_revision);
        self.shroud_cleared = true;
        self.terrain_dirty = true;
        if rects_are_uniform
            && source_revision
                .zip(paint.source_revision.as_ref())
                .is_some_and(|(source, last)| Arc::ptr_eq(source, last))
        {
            return;
        }
        const ROW_WIDTH: usize = RADAR_CELL_WIDTH as usize;
        let mut changed = false;
        for row in &paint.rows {
            let source_row = row.cell.map(|y| y * width as usize);
            for column in &paint.columns {
                let status = source_row
                    .zip(column.cell)
                    .map_or(CellShroudStatus::Clear, |(source_row, x)| status_at(source_row + x));
                let first = row.pixels.start * ROW_WIDTH + column.pixels.start;
                if rects_are_uniform && self.shroud_grid[first] == status {
                    continue;
                }
                for y in row.pixels.clone() {
                    let start = y * ROW_WIDTH + column.pixels.start;
                    let end = y * ROW_WIDTH + column.pixels.end;
                    let pixels = &mut self.shroud_grid[start..end];
                    if rects_are_uniform || pixels.iter().any(|&previous| previous != status) {
                        pixels.fill(status);
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.shroud_revision = self.shroud_revision.wrapping_add(1);
        }
        paint.painted_revision = Some(self.shroud_revision);
        paint.source_revision = source_revision.cloned();
    }

    /// Get shroud level at specific radar cell
    pub fn get_shroud_level(&self, x: i32, y: i32) -> CellShroudStatus {
        // Bounds check
        if x < 0 || x >= RADAR_CELL_WIDTH as i32 || y < 0 || y >= RADAR_CELL_HEIGHT as i32 {
            return CellShroudStatus::Shrouded;
        }

        let index = (y as usize * RADAR_CELL_WIDTH as usize) + x as usize;
        if index < self.shroud_grid.len() {
            self.shroud_grid[index]
        } else {
            CellShroudStatus::Shrouded
        }
    }

    /// Get shroud level at world position
    pub fn get_shroud_level_at_world(&self, world: &Coord3D) -> CellShroudStatus {
        if let Some(radar_pos) = self.world_to_radar(world) {
            self.get_shroud_level(radar_pos.x, radar_pos.y)
        } else {
            CellShroudStatus::Shrouded
        }
    }

    /// Set shroud level for circular area (for vision radius)
    /// Used when units provide vision to reveal fog of war
    pub fn set_shroud_circle(&mut self, center: &Coord3D, radius: f32, status: CellShroudStatus) {
        if let Some(center_radar) = self.world_to_radar(center) {
            // Convert radius to radar cells
            let radar_radius = (radius / self.x_sample.max(self.y_sample)) as i32;

            // Update cells in circular area
            for dy in -radar_radius..=radar_radius {
                for dx in -radar_radius..=radar_radius {
                    // Check if within circle
                    if dx * dx + dy * dy <= radar_radius * radar_radius {
                        let x = center_radar.x + dx;
                        let y = center_radar.y + dy;
                        self.set_shroud_level(x, y, status);
                    }
                }
            }
        }
    }

    /// Update shroud based on all radar-providing objects
    /// Called each frame to update fog of war
    pub fn update_shroud_from_radar(&mut self) {
        if self.shroud_cleared || self.is_gps_active() {
            return; // Shroud disabled or GPS active
        }

        let revision_before = self.shroud_revision;
        let grid_before = self.shroud_grid.clone();
        // Mark all clear cells as fogged (fog of war)
        for cell in &mut self.shroud_grid {
            if *cell == CellShroudStatus::Clear {
                *cell = CellShroudStatus::Fogged;
            }
        }

        // First pass: collect all operational radar providers
        // Only operational radars (powered, not disabled) provide vision
        let mut radar_providers: Vec<(Coord3D, f32)> = Vec::new();
        for obj in self.get_all_objects() {
            if obj.is_radar_operational() && obj.radar_range > 0.0 {
                radar_providers.push((obj.world_pos, obj.radar_range));
            }
        }

        // Second pass: clear fog around all operational radar providers
        for (world_pos, radar_range) in radar_providers {
            self.set_shroud_circle(&world_pos, radar_range, CellShroudStatus::Clear);
        }

        // Third pass: apply active radar scans
        let scan_areas: Vec<(Coord3D, f32)> = self
            .radar_scans
            .iter()
            .map(|scan| (scan.world_location, scan.radius))
            .collect();

        for (location, radius) in scan_areas {
            self.set_shroud_circle(&location, radius, CellShroudStatus::Clear);
        }

        self.terrain_dirty = true;
        // Only a net change of the grid invalidates the resident shroud texture.
        self.shroud_revision = if self.shroud_grid == grid_before {
            revision_before
        } else {
            revision_before.wrapping_add(1)
        };
    }

    /// Check if shroud is cleared
    pub fn is_shroud_cleared(&self) -> bool {
        self.shroud_cleared
    }

    /// Get shroud grid for rendering
    pub fn get_shroud_grid(&self) -> &[CellShroudStatus] {
        &self.shroud_grid
    }

    /// Build the W3D radar shroud overlay as black RGBA pixels.
    ///
    /// Matches `W3DRadar::setShroudLevel`: shrouded cells are opaque black,
    /// fogged cells are half-alpha black, and clear cells are transparent.
    pub fn build_shroud_texture_rgba(&self) -> Vec<u8> {
        let expected_len = (RADAR_CELL_WIDTH * RADAR_CELL_HEIGHT) as usize;
        let mut texture = vec![0; expected_len * 4];

        for idx in 0..expected_len {
            let alpha = match self
                .shroud_grid
                .get(idx)
                .copied()
                .unwrap_or(CellShroudStatus::Shrouded)
            {
                CellShroudStatus::Clear => 0,
                CellShroudStatus::Fogged => 127,
                CellShroudStatus::Shrouded => 255,
            };
            texture[idx * 4 + 3] = alpha;
        }

        texture
    }
}
