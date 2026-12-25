//! Dense uniform XZ grid with incremental cell-span diffing, an oversized
//! fallback bucket, and wrapping query-stamp deduplication.

use glam::{Vec2, Vec3, Vec3Swizzles};
use rustc_hash::FxHashMap;

use super::shapes::{EPS, clip_slab_1d, swept_aabb_hits_aabb_xz};
use super::{QueryFilter, SpatialBody};

/// Default maximum number of grid cells a single body may occupy before it is
/// routed to the oversized/global bucket so giant footprints never flood the
/// dense uniform grid.
pub const DEFAULT_MAX_SPAN_CELLS: usize = 64;

/// Cell span occupied by a body in [`UnifiedSpatialIndex`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellSpan {
    /// Occupies the inclusive rectangle `[min_cx..=max_cx] x [min_cz..=max_cz]`.
    Grid {
        min_cx: usize,
        min_cz: usize,
        max_cx: usize,
        max_cz: usize,
    },
    /// Stored in the global oversized/out-of-bounds bucket.
    Oversized,
}

impl CellSpan {
    #[inline]
    fn contains_cell(self, cx: usize, cz: usize) -> bool {
        match self {
            Self::Grid {
                min_cx,
                min_cz,
                max_cx,
                max_cz,
            } => cx >= min_cx && cx <= max_cx && cz >= min_cz && cz <= max_cz,
            Self::Oversized => false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    body: SpatialBody,
    aabb_min: Vec3,
    aabb_max: Vec3,
    span: CellSpan,
    alive: bool,
}

/// Dense uniform XZ grid with incremental cell-span updates, an oversized
/// fallback bucket, and wrapping query-stamp deduplication.
#[derive(Clone, Debug)]
pub struct UnifiedSpatialIndex {
    origin_x: f32,
    origin_z: f32,
    cell_size: f32,
    inv_cell_size: f32,
    width: usize,
    depth: usize,
    max_span_cells: usize,
    cells: Vec<Vec<u32>>,
    oversized: Vec<u32>,
    entries: Vec<Entry>,
    free_slots: Vec<u32>,
    visit_stamps: Vec<u32>,
    pub(super) query_stamp: u32,
    id_to_slot: FxHashMap<u32, u32>,
    active_count: usize,
}

impl UnifiedSpatialIndex {
    /// Creates a new dense grid covering `[origin.x, origin.x + width * cell_size]`
    /// by `[origin.y, origin.y + depth * cell_size]` in world XZ coordinates.
    ///
    /// Invalid or non-positive `cell_size` falls back to `1.0`, and zero grid
    /// dimensions fall back to `1` so every index remains total and panic-free.
    pub fn new(origin: Vec2, width: usize, depth: usize, cell_size: f32) -> Self {
        let cell_size = if cell_size.is_finite() && cell_size > 0.0 {
            cell_size
        } else {
            1.0
        };
        let origin_x = if origin.x.is_finite() { origin.x } else { 0.0 };
        let origin_z = if origin.y.is_finite() { origin.y } else { 0.0 };
        let width = width.max(1);
        let depth = depth.max(1);
        let cell_count = width.saturating_mul(depth);
        Self {
            origin_x,
            origin_z,
            cell_size,
            inv_cell_size: 1.0 / cell_size,
            width,
            depth,
            max_span_cells: DEFAULT_MAX_SPAN_CELLS,
            cells: vec![Vec::new(); cell_count],
            oversized: Vec::new(),
            entries: Vec::new(),
            free_slots: Vec::new(),
            visit_stamps: Vec::new(),
            query_stamp: 0,
            id_to_slot: FxHashMap::default(),
            active_count: 0,
        }
    }

    /// Returns the number of live bodies indexed.
    #[inline]
    pub fn len(&self) -> usize {
        self.active_count
    }

    /// Returns true when no bodies are indexed.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.active_count == 0
    }

    /// Returns the configured cell width in world units.
    #[inline]
    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }

    /// Returns the current [`CellSpan`] for `id`, if present.
    pub fn cell_span_of(&self, id: u32) -> Option<CellSpan> {
        let &slot = self.id_to_slot.get(&id)?;
        let entry = self.entries.get(slot as usize)?;
        entry.alive.then_some(entry.span)
    }

    /// Returns the indexed [`SpatialBody`] for `id`, if present.
    pub fn get(&self, id: u32) -> Option<&SpatialBody> {
        let &slot = self.id_to_slot.get(&id)?;
        let entry = self.entries.get(slot as usize)?;
        entry.alive.then_some(&entry.body)
    }

    /// Inserts or incrementally updates `body`.
    pub fn insert(&mut self, body: SpatialBody) {
        self.upsert(body);
    }

    /// Inserts a new body or updates an existing body incrementally.
    ///
    /// When the body stays inside the exact same cell span, zero grid cells
    /// are touched. When it crosses a cell boundary, only entering and leaving
    /// cells are updated.
    pub fn upsert(&mut self, body: SpatialBody) {
        if let Some(&slot) = self.id_to_slot.get(&body.id) {
            self.update_existing_slot(slot, body);
            return;
        }

        let (aabb_min, aabb_max) = body.aabb();
        let new_span = self.compute_span(aabb_min, aabb_max);
        let entry = Entry {
            body,
            aabb_min,
            aabb_max,
            span: new_span,
            alive: true,
        };
        let slot = if let Some(reused) = self.free_slots.pop() {
            if let Some(dst) = self.entries.get_mut(reused as usize) {
                *dst = entry;
            }
            reused
        } else {
            let Some(slot_u32) = u32::try_from(self.entries.len()).ok() else {
                return;
            };
            self.entries.push(entry);
            self.visit_stamps.push(0);
            slot_u32
        };

        self.add_slot_to_span(slot, new_span);
        self.id_to_slot.insert(body.id, slot);
        self.active_count += 1;
    }

    /// Removes `id` from the index, returning the removed body if present.
    pub fn remove(&mut self, id: u32) -> Option<SpatialBody> {
        let slot = self.id_to_slot.remove(&id)?;
        let (span, body) = {
            let entry = self.entries.get_mut(slot as usize)?;
            if !entry.alive {
                return None;
            }
            entry.alive = false;
            (entry.span, entry.body)
        };
        self.remove_slot_from_span(slot, span);
        self.free_slots.push(slot);
        self.active_count = self.active_count.saturating_sub(1);
        Some(body)
    }

    /// Retains only live bodies matching `keep`, removing rejected entries
    /// from their exact cell spans without rebuilding unaffected bodies.
    pub fn retain(&mut self, mut keep: impl FnMut(&SpatialBody) -> bool) {
        let len = self.entries.len();
        for slot in 0..len {
            let remove_id = {
                let Some(entry) = self.entries.get(slot) else {
                    continue;
                };
                if !entry.alive || keep(&entry.body) {
                    continue;
                }
                entry.body.id
            };
            let _ = self.remove(remove_id);
        }
    }

    /// Clears all entries and cell lists while preserving allocated capacities.
    pub fn clear(&mut self) {
        for cell in &mut self.cells {
            cell.clear();
        }
        self.oversized.clear();
        self.entries.clear();
        self.free_slots.clear();
        self.visit_stamps.clear();
        self.id_to_slot.clear();
        self.query_stamp = 0;
        self.active_count = 0;
    }

    /// Queries all bodies whose XZ AABB intersects the rectangle `[min, max]`
    /// swept by `delta` over `t in [0.0, 1.0]`.
    pub fn query_swept_aabb(
        &mut self,
        min: Vec2,
        max: Vec2,
        delta: Vec2,
        filter: QueryFilter,
        out: &mut Vec<u32>,
    ) {
        out.clear();
        if !min.is_finite()
            || !max.is_finite()
            || !delta.is_finite()
            || min.x > max.x
            || min.y > max.y
        {
            return;
        }
        let bounds = (
            min.x.min(min.x + delta.x),
            min.y.min(min.y + delta.y),
            max.x.max(max.x + delta.x),
            max.y.max(max.y + delta.y),
        );
        self.collect_matching(bounds, filter, out, |entry| {
            swept_aabb_hits_aabb_xz(min, max, delta, entry.aabb_min.xz(), entry.aabb_max.xz())
        });
    }

    fn update_existing_slot(&mut self, slot: u32, body: SpatialBody) {
        let idx = slot as usize;
        let Some(entry) = self.entries.get(idx) else {
            return;
        };
        let (aabb_min, aabb_max) = body.aabb();
        let old_span = entry.span;
        let new_span = self.compute_span(aabb_min, aabb_max);
        if old_span != new_span {
            self.move_slot_span(slot, old_span, new_span);
        }
        if let Some(entry) = self.entries.get_mut(idx) {
            entry.body = body;
            entry.aabb_min = aabb_min;
            entry.aabb_max = aabb_max;
            entry.span = new_span;
            entry.alive = true;
        }
    }

    fn collect_matching(
        &mut self,
        bounds_xz: (f32, f32, f32, f32),
        filter: QueryFilter,
        out: &mut Vec<u32>,
        mut predicate: impl FnMut(&Entry) -> bool,
    ) {
        let stamp = self.next_stamp();
        let range = self.clamped_cell_range(bounds_xz.0, bounds_xz.1, bounds_xz.2, bounds_xz.3);
        let mut ctx = VisitCtx {
            stamps: &mut self.visit_stamps,
            entries: &self.entries,
            stamp,
            filter,
            out,
        };
        if let Some((min_cx, min_cz, max_cx, max_cz)) = range {
            for cz in min_cz..=max_cz {
                let row = cz * self.width;
                for cx in min_cx..=max_cx {
                    if let Some(cell) = self.cells.get(row + cx) {
                        ctx.visit(cell, &mut predicate);
                    }
                }
            }
        }
        ctx.visit(&self.oversized, &mut predicate);
        if filter.sorted {
            out.sort_unstable();
        }
    }

    fn next_stamp(&mut self) -> u32 {
        let next = self.query_stamp.wrapping_add(1);
        if next == 0 {
            self.visit_stamps.fill(0);
            self.query_stamp = 1;
            1
        } else {
            self.query_stamp = next;
            next
        }
    }

    #[inline]
    fn cell_coord(&self, v: f32, origin: f32) -> f32 {
        ((v - origin) * self.inv_cell_size).floor()
    }

    fn compute_span(&self, aabb_min: Vec3, aabb_max: Vec3) -> CellSpan {
        if !aabb_min.is_finite() || !aabb_max.is_finite() {
            return CellSpan::Oversized;
        }
        let fx0 = self.cell_coord(aabb_min.x, self.origin_x);
        let fz0 = self.cell_coord(aabb_min.z, self.origin_z);
        let fx1 = self.cell_coord(aabb_max.x, self.origin_x);
        let fz1 = self.cell_coord(aabb_max.z, self.origin_z);
        if fx0 < 0.0 || fz0 < 0.0 || fx1 >= self.width as f32 || fz1 >= self.depth as f32 {
            return CellSpan::Oversized;
        }
        let (min_cx, min_cz, max_cx, max_cz) =
            (fx0 as usize, fz0 as usize, fx1 as usize, fz1 as usize);
        if min_cx > max_cx || min_cz > max_cz || max_cx >= self.width || max_cz >= self.depth {
            return CellSpan::Oversized;
        }
        let span_cells = (max_cx - min_cx + 1).saturating_mul(max_cz - min_cz + 1);
        if span_cells > self.max_span_cells {
            CellSpan::Oversized
        } else {
            CellSpan::Grid {
                min_cx,
                min_cz,
                max_cx,
                max_cz,
            }
        }
    }

    fn clamped_cell_range(
        &self,
        min_x: f32,
        min_z: f32,
        max_x: f32,
        max_z: f32,
    ) -> Option<(usize, usize, usize, usize)> {
        let fx0 = self.cell_coord(min_x, self.origin_x);
        let fz0 = self.cell_coord(min_z, self.origin_z);
        let fx1 = self.cell_coord(max_x, self.origin_x);
        let fz1 = self.cell_coord(max_z, self.origin_z);
        let max_w = (self.width - 1) as f32;
        let max_d = (self.depth - 1) as f32;
        if fx1 < 0.0 || fz1 < 0.0 || fx0 > max_w || fz0 > max_d {
            return None;
        }
        let min_cx = fx0.clamp(0.0, max_w) as usize;
        let min_cz = fz0.clamp(0.0, max_d) as usize;
        let max_cx = fx1.clamp(0.0, max_w) as usize;
        let max_cz = fz1.clamp(0.0, max_d) as usize;
        (min_cx <= max_cx && min_cz <= max_cz).then_some((min_cx, min_cz, max_cx, max_cz))
    }

    fn add_slot_to_span(&mut self, slot: u32, span: CellSpan) {
        match span {
            CellSpan::Oversized => self.oversized.push(slot),
            CellSpan::Grid { .. } => {
                for_span_cells(&mut self.cells, self.width, span, |cell, _, _| {
                    cell.push(slot);
                });
            }
        }
    }

    fn remove_slot_from_span(&mut self, slot: u32, span: CellSpan) {
        match span {
            CellSpan::Oversized => remove_slot_vec(&mut self.oversized, slot),
            CellSpan::Grid { .. } => {
                for_span_cells(&mut self.cells, self.width, span, |cell, _, _| {
                    remove_slot_vec(cell, slot);
                });
            }
        }
    }

    fn move_slot_span(&mut self, slot: u32, old_span: CellSpan, new_span: CellSpan) {
        if matches!(
            (old_span, new_span),
            (CellSpan::Grid { .. }, CellSpan::Grid { .. })
        ) {
            for_span_cells(&mut self.cells, self.width, old_span, |cell, cx, cz| {
                if !new_span.contains_cell(cx, cz) {
                    remove_slot_vec(cell, slot);
                }
            });
            for_span_cells(&mut self.cells, self.width, new_span, |cell, cx, cz| {
                if !old_span.contains_cell(cx, cz) {
                    cell.push(slot);
                }
            });
        } else {
            self.remove_slot_from_span(slot, old_span);
            self.add_slot_to_span(slot, new_span);
        }
    }

}

struct VisitCtx<'a> {
    stamps: &'a mut [u32],
    entries: &'a [Entry],
    stamp: u32,
    filter: QueryFilter,
    out: &'a mut Vec<u32>,
}

impl VisitCtx<'_> {
    #[inline]
    fn visit(&mut self, slots: &[u32], predicate: &mut impl FnMut(&Entry) -> bool) {
        for &slot in slots {
            let idx = slot as usize;
            let Some(cell_stamp) = self.stamps.get_mut(idx) else {
                continue;
            };
            if *cell_stamp == self.stamp {
                continue;
            }
            *cell_stamp = self.stamp;
            if let Some(entry) = self.entries.get(idx)
                && entry.alive
                && self.filter.matches(&entry.body)
                && predicate(entry)
            {
                self.out.push(entry.body.id);
            }
        }
    }
}

#[inline]
fn for_span_cells(
    cells: &mut [Vec<u32>],
    width: usize,
    span: CellSpan,
    mut f: impl FnMut(&mut Vec<u32>, usize, usize),
) {
    if let CellSpan::Grid {
        min_cx,
        min_cz,
        max_cx,
        max_cz,
    } = span
    {
        for cz in min_cz..=max_cz {
            let row = cz * width;
            for cx in min_cx..=max_cx {
                if let Some(cell) = cells.get_mut(row + cx) {
                    f(cell, cx, cz);
                }
            }
        }
    }
}

#[inline]
fn remove_slot_vec(vec: &mut Vec<u32>, slot: u32) {
    if let Some(pos) = vec.iter().position(|&item| item == slot) {
        vec.swap_remove(pos);
    }
}
