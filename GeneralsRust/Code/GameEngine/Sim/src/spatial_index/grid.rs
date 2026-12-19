//! Dense uniform XZ grid with incremental cell-span diffing, an oversized
//! fallback bucket, and wrapping query-stamp deduplication.

use glam::{Vec2, Vec3, Vec3Swizzles};
use rustc_hash::FxHashMap;

use super::shapes::{EPS, body_intersects_sphere, clip_slab_1d, swept_aabb_hits_aabb_xz};
use super::sweeps::body_intersects_ray_xz;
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

#[derive(Clone, Copy, Debug)]
struct Ray2d {
    ox: f64,
    oz: f64,
    dx: f64,
    dz: f64,
    max_t: f64,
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

    /// Sets the maximum cell footprint before routing bodies to the oversized
    /// bucket (clamped to at least `1`).
    pub fn with_max_span_cells(mut self, max_span_cells: usize) -> Self {
        self.max_span_cells = max_span_cells.max(1);
        self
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

    /// Returns the number of live bodies currently stored in the oversized bucket.
    #[inline]
    pub fn oversized_len(&self) -> usize {
        self.oversized.len()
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

    /// Updates only `center` and `velocity` for an existing body, leaving its
    /// shape, layer, mask, and solidity intact. Returns `false` if `id` is not
    /// currently indexed.
    pub fn update_pose(&mut self, id: u32, center: Vec3, velocity: Vec3) -> bool {
        let Some(&slot) = self.id_to_slot.get(&id) else {
            return false;
        };
        let Some(entry) = self.entries.get(slot as usize) else {
            return false;
        };
        if !entry.alive {
            return false;
        }
        let mut updated = entry.body;
        updated.center = center;
        updated.velocity = velocity;
        self.update_existing_slot(slot, updated);
        true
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

    /// Iterates live body IDs in slot order (deterministic for a given insertion history).
    pub fn body_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.entries
            .iter()
            .filter(|entry| entry.alive)
            .map(|entry| entry.body.id)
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

    /// Rebuilds the index completely from `bodies` (intended for save/load
    /// restoration), reusing existing allocations.
    pub fn rebuild_from_bodies(&mut self, bodies: impl IntoIterator<Item = SpatialBody>) {
        self.clear();
        for body in bodies {
            self.upsert(body);
        }
    }

    /// Queries all bodies whose XZ AABB overlaps `[min, max]`, writing unique
    /// matching IDs into `out` (cleared first, capacity preserved).
    pub fn query_aabb_xz(&mut self, min: Vec2, max: Vec2, filter: QueryFilter, out: &mut Vec<u32>) {
        out.clear();
        if !min.is_finite() || !max.is_finite() || min.x > max.x || min.y > max.y {
            return;
        }
        let (min_x, min_z, max_x, max_z) = (min.x, min.y, max.x, max.y);
        self.collect_matching((min_x, min_z, max_x, max_z), filter, out, |entry| {
            entry.aabb_max.x >= min_x
                && entry.aabb_min.x <= max_x
                && entry.aabb_max.z >= min_z
                && entry.aabb_min.z <= max_z
        });
    }

    /// Queries all bodies whose exact 3D shape intersects the sphere
    /// `(center, radius)`, writing unique matching IDs into `out`.
    pub fn query_sphere(
        &mut self,
        center: Vec3,
        radius: f32,
        filter: QueryFilter,
        out: &mut Vec<u32>,
    ) {
        out.clear();
        if !center.is_finite() || !radius.is_finite() || radius < 0.0 {
            return;
        }
        let bounds = (
            center.x - radius,
            center.z - radius,
            center.x + radius,
            center.z + radius,
        );
        self.collect_matching(bounds, filter, out, |entry| {
            body_intersects_sphere(&entry.body, center, radius)
        });
    }

    /// Queries all bodies whose exact XZ shape intersects the ray segment
    /// `origin + dir * t` for `t in [0.0, max_dist]`.
    ///
    /// Traverses the dense grid with an Amanatides & Woo DDA (checking both
    /// side-adjacent cells on exact corner crossings so corner-touching bodies
    /// cannot be missed) plus the oversized bucket.
    pub fn query_ray_xz(
        &mut self,
        origin: Vec2,
        dir: Vec2,
        max_dist: f32,
        filter: QueryFilter,
        out: &mut Vec<u32>,
    ) {
        out.clear();
        if !origin.is_finite() || !dir.is_finite() || !max_dist.is_finite() || max_dist < 0.0 {
            return;
        }
        let stamp = self.next_stamp();
        let ray = Ray2d {
            ox: origin.x as f64,
            oz: origin.y as f64,
            dx: dir.x as f64,
            dz: dir.y as f64,
            max_t: max_dist as f64,
        };

        if (ray.dx * ray.dx + ray.dz * ray.dz) <= EPS * EPS || ray.max_t == 0.0 {
            if let Some((cx, cz)) = self.cell_of_point(origin.x, origin.y)
                && let Some(cell) = self.cells.get(cz * self.width + cx)
            {
                let mut ctx = VisitCtx {
                    stamps: &mut self.visit_stamps,
                    entries: &self.entries,
                    stamp,
                    filter,
                    out,
                };
                ctx.visit(cell, &mut |entry| {
                    body_intersects_ray_xz(&entry.body, ray.ox, ray.oz, 0.0, 0.0, 0.0)
                });
            }
        } else if let Some((t_enter, t_exit)) = self.clip_ray_to_grid(ray) {
            self.traverse_ray_dda(ray, t_enter, t_exit, stamp, filter, out);
        }

        let mut ctx = VisitCtx {
            stamps: &mut self.visit_stamps,
            entries: &self.entries,
            stamp,
            filter,
            out,
        };
        ctx.visit(&self.oversized, &mut |entry| {
            body_intersects_ray_xz(&entry.body, ray.ox, ray.oz, ray.dx, ray.dz, ray.max_t)
        });
        if filter.sorted {
            out.sort_unstable();
        }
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

    fn cell_of_point(&self, x: f32, z: f32) -> Option<(usize, usize)> {
        let fx = self.cell_coord(x, self.origin_x);
        let fz = self.cell_coord(z, self.origin_z);
        if !fx.is_finite()
            || !fz.is_finite()
            || fx < 0.0
            || fz < 0.0
            || fx >= self.width as f32
            || fz >= self.depth as f32
        {
            return None;
        }
        Some((fx as usize, fz as usize))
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

    fn clip_ray_to_grid(&self, ray: Ray2d) -> Option<(f64, f64)> {
        let min_x = self.origin_x as f64;
        let min_z = self.origin_z as f64;
        let max_x = min_x + self.width as f64 * self.cell_size as f64;
        let max_z = min_z + self.depth as f64 * self.cell_size as f64;
        let mut t_enter = 0.0_f64;
        let mut t_exit = ray.max_t;
        clip_slab_1d(ray.ox, ray.dx, min_x, max_x, &mut t_enter, &mut t_exit)?;
        clip_slab_1d(ray.oz, ray.dz, min_z, max_z, &mut t_enter, &mut t_exit)?;
        Some((t_enter, t_exit))
    }

    fn traverse_ray_dda(
        &mut self,
        ray: Ray2d,
        t_enter: f64,
        t_exit: f64,
        stamp: u32,
        filter: QueryFilter,
        out: &mut Vec<u32>,
    ) {
        let cs = self.cell_size as f64;
        let grid_ox = self.origin_x as f64;
        let grid_oz = self.origin_z as f64;
        let max_cx = self.width as isize - 1;
        let max_cz = self.depth as isize - 1;
        let mut cx =
            (((ray.ox + ray.dx * t_enter - grid_ox) / cs).floor() as isize).clamp(0, max_cx);
        let mut cz =
            (((ray.oz + ray.dz * t_enter - grid_oz) / cs).floor() as isize).clamp(0, max_cz);

        let (step_x, mut t_max_x, t_delta_x) =
            dda_axis_step(ray.ox, ray.dx, grid_ox, cx, cs, t_enter);
        let (step_z, mut t_max_z, t_delta_z) =
            dda_axis_step(ray.oz, ray.dz, grid_oz, cz, cs, t_enter);
        let max_steps = self.width.saturating_add(self.depth).saturating_add(4);
        let mut hits_ray = |entry: &Entry| {
            body_intersects_ray_xz(&entry.body, ray.ox, ray.oz, ray.dx, ray.dz, ray.max_t)
        };
        let mut ctx = VisitCtx {
            stamps: &mut self.visit_stamps,
            entries: &self.entries,
            stamp,
            filter,
            out,
        };

        for _ in 0..max_steps {
            if let Some(cell) = self.cells.get(cz as usize * self.width + cx as usize) {
                ctx.visit(cell, &mut hits_ray);
            }

            let t_next = t_max_x.min(t_max_z);
            if t_next > t_exit + 1e-9 || !t_next.is_finite() {
                break;
            }

            if (t_max_x - t_max_z).abs() <= 1e-12 && step_x != 0 && step_z != 0 {
                // Visit both cells flanking a diagonal vertex crossing.
                let adj_x = cx + step_x;
                let adj_z = cz + step_z;
                if (0..=max_cx).contains(&adj_x)
                    && let Some(cell) = self.cells.get(cz as usize * self.width + adj_x as usize)
                {
                    ctx.visit(cell, &mut hits_ray);
                }
                if (0..=max_cz).contains(&adj_z)
                    && let Some(cell) = self.cells.get(adj_z as usize * self.width + cx as usize)
                {
                    ctx.visit(cell, &mut hits_ray);
                }
                cx = adj_x;
                cz = adj_z;
                t_max_x += t_delta_x;
                t_max_z += t_delta_z;
            } else if t_max_x < t_max_z {
                cx += step_x;
                t_max_x += t_delta_x;
            } else {
                cz += step_z;
                t_max_z += t_delta_z;
            }

            if cx < 0 || cx > max_cx || cz < 0 || cz > max_cz {
                break;
            }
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
fn dda_axis_step(
    origin: f64,
    dir: f64,
    grid_origin: f64,
    cell: isize,
    cell_size: f64,
    t_enter: f64,
) -> (isize, f64, f64) {
    let (step, mut t_max, t_delta) = if dir > EPS {
        let next_edge = grid_origin + (cell + 1) as f64 * cell_size;
        (1_isize, (next_edge - origin) / dir, cell_size / dir)
    } else if dir < -EPS {
        let next_edge = grid_origin + cell as f64 * cell_size;
        (-1_isize, (next_edge - origin) / dir, cell_size / (-dir))
    } else {
        (0_isize, f64::INFINITY, f64::INFINITY)
    };
    if t_max < t_enter && step != 0 {
        t_max += t_delta;
    }
    (step, t_max, t_delta)
}

#[inline]
fn remove_slot_vec(vec: &mut Vec<u32>, slot: u32) {
    if let Some(pos) = vec.iter().position(|&item| item == slot) {
        vec.swap_remove(pos);
    }
}
