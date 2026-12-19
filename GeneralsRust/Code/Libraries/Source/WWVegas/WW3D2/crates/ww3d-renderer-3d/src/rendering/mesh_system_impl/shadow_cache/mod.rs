//! Per-renderer shadow-volume cache separating static and dynamic casters.
//!
//! Mirrors the rigid welded-edge extrusion rules of `shadow_volume.rs`
//! (C++ `W3DVolumetricShadow` + `W3DShadowManager`) while keeping static
//! casters (buildings, walls, props) resident across frames until their
//! transform revision, mesh asset, or sun direction (beyond an angular epsilon)
//! changes, or their region/entry is explicitly invalidated or retired.
//!
//! Dynamic casters update incrementally inside a [`DirtyShadowRegion`] tracker
//! and only re-extrude when their transform, mesh asset, shadow length scale,
//! or effective light direction actually changes.
//!
//! All state is owned per `ShadowVolumeCache` instance: zero process statics,
//! zero TLS, zero `unsafe`.

mod silhouette;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::mem::size_of;
use std::ops::Range;
use std::sync::Arc;

use glam::{Mat4, Vec3};

use crate::bounding_volumes::aabox::AABoxClass;

use self::silhouette::CachedEdgeMesh;
use super::{MeshClass, MeshModelClass};

/// Default angular tolerance (radians, ~0.29 deg) before static shadows invalidate on sun drift.
pub const DEFAULT_SUN_ANGLE_EPSILON_RAD: f32 = 0.005;
/// Default number of idle frames before an untouched cached caster is eligible for pruning.
pub const DEFAULT_IDLE_FRAMES_BEFORE_EVICT: u64 = 240;
/// Default soft cap on resident static caster entries before LRU pruning.
pub const DEFAULT_MAX_STATIC_ENTRIES: usize = 4096;
/// Default soft cap on resident dynamic caster entries before LRU pruning.
pub const DEFAULT_MAX_DYNAMIC_ENTRIES: usize = 4096;
/// Default maximum distinct dirty sub-regions retained before coalescing.
const MAX_DIRTY_REGIONS: usize = 64;

/// Stable caller-supplied identity of one shadow caster instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShadowCasterId(pub u64);

/// Mobility classification controlling cache retention and update tracking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CasterMobility {
    /// Buildings, walls, and props keyed by `(mesh_id, transform_revision, light_dir_quantized)`.
    Static,
    /// Moving/rotating units and collapsing structures updated incrementally.
    Dynamic,
}

/// Deterministic quantized light direction key paired with angular-epsilon gating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct QuantizedLightDir(pub [i32; 3]);

impl QuantizedLightDir {
    /// Quantize a normalized light direction at resolution matching `epsilon_rad`.
    pub fn from_direction(dir: Vec3, epsilon_rad: f32) -> Self {
        let norm = dir.normalize_or_zero();
        let eps = if epsilon_rad.is_finite() && epsilon_rad > 0.0 {
            epsilon_rad
        } else {
            DEFAULT_SUN_ANGLE_EPSILON_RAD
        };
        let scale = (1.0 / eps).clamp(1.0, 1_000_000.0);
        Self([
            (norm.x * scale).round() as i32,
            (norm.y * scale).round() as i32,
            (norm.z * scale).round() as i32,
        ])
    }
}

/// Cache key identifying an extruded static caster volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StaticShadowKey {
    pub mesh_id: usize,
    pub mesh_revision: u64,
    pub transform_revision: u64,
    pub light_dir_quantized: QuantizedLightDir,
    pub shadow_length_scale_bits: u32,
}

/// Cache key identifying an extruded dynamic caster volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct DynamicShadowKey {
    mesh_id: usize,
    mesh_revision: u64,
    transform_bits: [u32; 16],
    light_dir_bits: [u32; 3],
    shadow_length_scale_bits: u32,
}

/// Tuning knobs for one [`ShadowVolumeCache`] instance.
#[derive(Debug, Clone, Copy)]
pub struct ShadowCacheConfig {
    pub sun_angle_epsilon_rad: f32,
    pub idle_frames_before_evict: u64,
    pub max_static_entries: usize,
    pub max_dynamic_entries: usize,
}

impl Default for ShadowCacheConfig {
    fn default() -> Self {
        Self {
            sun_angle_epsilon_rad: DEFAULT_SUN_ANGLE_EPSILON_RAD,
            idle_frames_before_evict: DEFAULT_IDLE_FRAMES_BEFORE_EVICT,
            max_static_entries: DEFAULT_MAX_STATIC_ENTRIES,
            max_dynamic_entries: DEFAULT_MAX_DYNAMIC_ENTRIES,
        }
    }
}

/// Per-frame cache telemetry plus current resident backing memory.
///
/// `static_hits`, `static_rebuilds`, `dynamic_updates`, and `retired_entries`
/// are reset by [`ShadowVolumeCache::begin_frame`]; `resident_bytes` always
/// reflects the live backing allocations held by the cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShadowCacheStats {
    pub static_hits: u64,
    pub static_rebuilds: u64,
    pub dynamic_updates: u64,
    pub retired_entries: u64,
    pub resident_bytes: usize,
}

/// Returned metadata after upserting a static shadow caster.
#[derive(Debug, Clone, PartialEq)]
pub struct StaticShadowHandle {
    pub vertex_range: Range<usize>,
    pub index_range: Range<usize>,
    pub world_bounds: Option<AABoxClass>,
    pub rebuilt: bool,
}

/// Returned metadata after upserting a dynamic shadow caster.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicShadowHandle {
    pub vertex_count: usize,
    pub index_count: usize,
    pub world_bounds: Option<AABoxClass>,
    pub updated: bool,
}

/// World-space dirty-region tracker for incremental dynamic shadow updates
/// and localized static invalidation.
#[derive(Debug, Clone, Default)]
pub struct DirtyShadowRegion {
    regions: Vec<AABoxClass>,
    union_bounds: Option<AABoxClass>,
}

impl DirtyShadowRegion {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.regions.clear();
        self.union_bounds = None;
    }

    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    pub fn regions(&self) -> &[AABoxClass] {
        &self.regions
    }

    pub fn union_bounds(&self) -> Option<AABoxClass> {
        self.union_bounds
    }

    /// Record a dirty world-space box, merging overlapping regions to keep
    /// region queries tight without unbounded list growth.
    pub fn mark_region(&mut self, mut aabb: AABoxClass) {
        if !aabb.is_valid() {
            aabb.make_valid();
        }
        self.union_bounds = Some(match self.union_bounds {
            Some(existing) => union_aabox(existing, aabb),
            None => aabb,
        });

        let mut merged = aabb;
        let mut idx = 0;
        while idx < self.regions.len() {
            if self.regions[idx].intersects_aabox(&merged) {
                merged = union_aabox(merged, self.regions.swap_remove(idx));
                // Re-scan because the expanded box may now overlap earlier entries.
                idx = 0;
            } else {
                idx += 1;
            }
        }
        self.regions.push(merged);

        if self.regions.len() > MAX_DIRTY_REGIONS {
            let overall = self.union_bounds.unwrap_or(merged);
            self.regions.clear();
            self.regions.push(overall);
        }
    }

    /// Returns `true` if `aabb` intersects any recorded dirty region.
    pub fn intersects(&self, aabb: &AABoxClass) -> bool {
        self.union_bounds
            .is_some_and(|union| union.intersects_aabox(aabb))
            && self.regions.iter().any(|region| region.intersects_aabox(aabb))
    }
}

/// Cached geometry record for a single static shadow caster.
pub(super) struct StaticShadowEntry {
    pub key: StaticShadowKey,
    model: Arc<MeshModelClass>,
    pub world_bounds: Option<AABoxClass>,
    pub vertex_range: Range<usize>,
    pub index_range: Range<usize>,
    last_used_frame: u64,
    dirty: bool,
    alive: bool,
}

/// Cached geometry record for a single dynamic shadow caster.
pub(super) struct DynamicShadowEntry {
    key: DynamicShadowKey,
    model: Arc<MeshModelClass>,
    follows_sun: bool,
    pub world_bounds: Option<AABoxClass>,
    pub vertices: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    last_used_frame: u64,
    dirty: bool,
    alive: bool,
}

/// Per-renderer shadow-volume cache owning static and dynamic caster geometry.
pub(super) struct ShadowVolumeCache {
    config: ShadowCacheConfig,
    frame: u64,
    cached_sun_dir: Option<Vec3>,
    cached_sun_key: Option<QuantizedLightDir>,
    static_entries: HashMap<ShadowCasterId, StaticShadowEntry>,
    static_vertices: Vec<[f32; 4]>,
    static_indices: Vec<u32>,
    dead_static_vertices: usize,
    dead_static_indices: usize,
    dynamic_entries: HashMap<ShadowCasterId, DynamicShadowEntry>,
    /// Keyed by `(model_ptr, model_revision)`; the `Arc` prevents address reuse.
    edge_meshes: HashMap<(usize, u64), (Arc<MeshModelClass>, CachedEdgeMesh)>,
    scratch_vertices: Vec<[f32; 4]>,
    dirty_region: DirtyShadowRegion,
    stats: ShadowCacheStats,
}

impl Default for ShadowVolumeCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ShadowVolumeCache {
    pub(super) fn new() -> Self {
        Self::with_config(ShadowCacheConfig::default())
    }

    pub(super) fn with_config(config: ShadowCacheConfig) -> Self {
        Self {
            config,
            frame: 0,
            cached_sun_dir: None,
            cached_sun_key: None,
            static_entries: HashMap::new(),
            static_vertices: Vec::new(),
            static_indices: Vec::new(),
            dead_static_vertices: 0,
            dead_static_indices: 0,
            dynamic_entries: HashMap::new(),
            edge_meshes: HashMap::new(),
            scratch_vertices: Vec::new(),
            dirty_region: DirtyShadowRegion::new(),
            stats: ShadowCacheStats::default(),
        }
    }

    /// Advance to a new frame, reset per-frame counters, and check whether the
    /// sun direction moved beyond `config.sun_angle_epsilon_rad`.
    ///
    /// Returns `true` when cached static casters (and sun-following dynamic
    /// casters) were marked for rebuild.
    pub(super) fn begin_frame(&mut self, sun_light_dir: Vec3) -> bool {
        self.frame = self.frame.saturating_add(1);
        self.stats = ShadowCacheStats {
            resident_bytes: self.stats.resident_bytes,
            ..ShadowCacheStats::default()
        };

        let norm = sun_light_dir.normalize_or_zero();
        if norm == Vec3::ZERO {
            return false;
        }
        let changed = self.cached_sun_dir.is_none_or(|prev| {
            angle_exceeds_epsilon(prev, norm, self.config.sun_angle_epsilon_rad)
        });
        if !changed {
            return false;
        }

        let had_sun = self.cached_sun_dir.is_some();
        self.cached_sun_dir = Some(norm);
        self.cached_sun_key = Some(QuantizedLightDir::from_direction(
            norm,
            self.config.sun_angle_epsilon_rad,
        ));
        if had_sun {
            for e in self.static_entries.values_mut().filter(|e| e.alive) {
                e.dirty = true;
                mark_opt_region(&mut self.dirty_region, e.world_bounds);
            }
            for e in self
                .dynamic_entries
                .values_mut()
                .filter(|e| e.alive && e.follows_sun)
            {
                e.dirty = true;
                mark_opt_region(&mut self.dirty_region, e.world_bounds);
            }
        }
        true
    }

    /// Insert or reuse a static caster extruded against the current cached sun direction.
    pub(super) fn upsert_static_caster(
        &mut self,
        id: ShadowCasterId,
        model: &Arc<MeshModelClass>,
        transform: Mat4,
        transform_revision: u64,
        shadow_length_scale: f32,
    ) -> Option<StaticShadowHandle> {
        if !model.vertex_influences.is_empty() {
            return None;
        }
        let (sun_dir, sun_key) = (self.cached_sun_dir?, self.cached_sun_key?);
        let key = StaticShadowKey {
            mesh_id: Arc::as_ptr(model) as usize,
            mesh_revision: model.revision,
            transform_revision,
            light_dir_quantized: sun_key,
            shadow_length_scale_bits: shadow_length_scale.to_bits(),
        };

        // Ensure a caster transitioning from dynamic -> static never lives in both maps.
        if let Some(old_dyn) = self.dynamic_entries.remove(&id)
            && old_dyn.alive
        {
            mark_opt_region(&mut self.dirty_region, old_dyn.world_bounds);
        }

        if let Some(entry) = self.static_entries.get_mut(&id)
            && entry.alive
            && !entry.dirty
            && entry.key == key
            && Arc::ptr_eq(&entry.model, model)
        {
            entry.last_used_frame = self.frame;
            self.stats.static_hits = self.stats.static_hits.saturating_add(1);
            return Some(StaticShadowHandle {
                vertex_range: entry.vertex_range.clone(),
                index_range: entry.index_range.clone(),
                world_bounds: entry.world_bounds,
                rebuilt: false,
            });
        }

        self.scratch_vertices.clear();
        let edge_mesh = edge_mesh_for(&mut self.edge_meshes, model);
        let world_bounds =
            edge_mesh.extrude(&transform, sun_dir, shadow_length_scale, &mut self.scratch_vertices);
        let vert_count = self.scratch_vertices.len();

        let (vertex_range, index_range) = match self.static_entries.get(&id) {
            Some(old) => {
                if old.alive {
                    mark_opt_region(&mut self.dirty_region, old.world_bounds);
                }
                if vert_count <= old.vertex_range.len() && vert_count <= old.index_range.len() {
                    let (vstart, istart) = (old.vertex_range.start, old.index_range.start);
                    self.static_vertices[vstart..vstart + vert_count]
                        .copy_from_slice(&self.scratch_vertices);
                    for i in 0..vert_count {
                        self.static_indices[istart + i] = (vstart + i) as u32;
                    }
                    self.dead_static_vertices += old.vertex_range.len() - vert_count;
                    self.dead_static_indices += old.index_range.len() - vert_count;
                    (vstart..vstart + vert_count, istart..istart + vert_count)
                } else {
                    self.dead_static_vertices += old.vertex_range.len();
                    self.dead_static_indices += old.index_range.len();
                    self.append_static_scratch()
                }
            }
            None => self.append_static_scratch(),
        };

        mark_opt_region(&mut self.dirty_region, world_bounds);
        self.static_entries.insert(
            id,
            StaticShadowEntry {
                key,
                model: Arc::clone(model),
                world_bounds,
                vertex_range: vertex_range.clone(),
                index_range: index_range.clone(),
                last_used_frame: self.frame,
                dirty: false,
                alive: true,
            },
        );
        self.stats.static_rebuilds = self.stats.static_rebuilds.saturating_add(1);
        self.recompute_resident_bytes();
        Some(StaticShadowHandle {
            vertex_range,
            index_range,
            world_bounds,
            rebuilt: true,
        })
    }

    /// Insert or reuse a static caster directly from a `MeshClass`, honoring
    /// visibility flags and skinned-mesh exclusion from `shadow_volume.rs`.
    pub(super) fn upsert_static_mesh(
        &mut self,
        id: ShadowCasterId,
        mesh: &MeshClass,
        transform_revision: u64,
    ) -> Option<StaticShadowHandle> {
        let model = eligible_model(mesh)?;
        self.upsert_static_caster(id, model, mesh.transform, transform_revision, mesh.shadow_length_scale)
    }

    /// Insert or incrementally update a dynamic shadow caster.
    ///
    /// Re-extrudes only when the caster's transform, mesh asset/revision,
    /// shadow length scale, or effective light direction changed (or when the
    /// caster was invalidated via [`Self::invalidate_region`] or sun drift).
    pub(super) fn upsert_dynamic_caster(
        &mut self,
        id: ShadowCasterId,
        model: &Arc<MeshModelClass>,
        transform: Mat4,
        local_light_dir: Option<Vec3>,
        shadow_length_scale: f32,
    ) -> Option<DynamicShadowHandle> {
        if !model.vertex_influences.is_empty() {
            return None;
        }
        let follows_sun = local_light_dir.is_none();
        let light_dir = local_light_dir
            .or(self.cached_sun_dir)
            .map(Vec3::normalize_or_zero)?;
        if light_dir == Vec3::ZERO {
            return None;
        }
        let key = DynamicShadowKey {
            mesh_id: Arc::as_ptr(model) as usize,
            mesh_revision: model.revision,
            transform_bits: transform.to_cols_array().map(f32::to_bits),
            light_dir_bits: light_dir.to_array().map(f32::to_bits),
            shadow_length_scale_bits: shadow_length_scale.to_bits(),
        };

        // Ensure a caster transitioning from static -> dynamic never lives in both maps.
        if let Some(old_static) = self.static_entries.remove(&id) {
            self.dead_static_vertices += old_static.vertex_range.len();
            self.dead_static_indices += old_static.index_range.len();
            if old_static.alive {
                mark_opt_region(&mut self.dirty_region, old_static.world_bounds);
            }
        }

        if let Some(entry) = self.dynamic_entries.get_mut(&id)
            && entry.alive
            && !entry.dirty
            && entry.key == key
            && Arc::ptr_eq(&entry.model, model)
        {
            entry.last_used_frame = self.frame;
            return Some(DynamicShadowHandle {
                vertex_count: entry.vertices.len(),
                index_count: entry.indices.len(),
                world_bounds: entry.world_bounds,
                updated: false,
            });
        }

        let edge_mesh = edge_mesh_for(&mut self.edge_meshes, model);
        let entry = match self.dynamic_entries.entry(id) {
            Entry::Occupied(occupied) => occupied.into_mut(),
            Entry::Vacant(vacant) => vacant.insert(DynamicShadowEntry {
                key,
                model: Arc::clone(model),
                follows_sun,
                world_bounds: None,
                vertices: Vec::new(),
                indices: Vec::new(),
                last_used_frame: self.frame,
                dirty: true,
                alive: true,
            }),
        };

        if entry.alive {
            mark_opt_region(&mut self.dirty_region, entry.world_bounds);
        }

        entry.vertices.clear();
        let world_bounds =
            edge_mesh.extrude(&transform, light_dir, shadow_length_scale, &mut entry.vertices);
        entry.indices.clear();
        entry.indices.extend(0..entry.vertices.len() as u32);
        entry.key = key;
        entry.model = Arc::clone(model);
        entry.follows_sun = follows_sun;
        entry.world_bounds = world_bounds;
        entry.last_used_frame = self.frame;
        entry.dirty = false;
        entry.alive = true;

        mark_opt_region(&mut self.dirty_region, world_bounds);
        let handle = DynamicShadowHandle {
            vertex_count: entry.vertices.len(),
            index_count: entry.indices.len(),
            world_bounds,
            updated: true,
        };
        self.stats.dynamic_updates = self.stats.dynamic_updates.saturating_add(1);
        self.recompute_resident_bytes();
        Some(handle)
    }

    /// Insert or incrementally update a dynamic caster directly from a `MeshClass`.
    pub(super) fn upsert_dynamic_mesh(
        &mut self,
        id: ShadowCasterId,
        mesh: &MeshClass,
        local_light_dir: Option<Vec3>,
    ) -> Option<DynamicShadowHandle> {
        let model = eligible_model(mesh)?;
        self.upsert_dynamic_caster(id, model, mesh.transform, local_light_dir, mesh.shadow_length_scale)
    }

    /// Mark a world-space region dirty, invalidating only casters whose
    /// extruded world AABBs intersect `aabb`.
    pub(super) fn invalidate_region(&mut self, aabb: AABoxClass) -> usize {
        self.dirty_region.mark_region(aabb);
        let mut invalidated = 0usize;
        for entry in self.static_entries.values_mut() {
            if entry.alive && !entry.dirty && bounds_hit(entry.world_bounds, &aabb) {
                entry.dirty = true;
                invalidated += 1;
            }
        }
        for entry in self.dynamic_entries.values_mut() {
            if entry.alive && !entry.dirty && bounds_hit(entry.world_bounds, &aabb) {
                entry.dirty = true;
                invalidated += 1;
            }
        }
        invalidated
    }

    /// Retire a caster (e.g. demolished building or destroyed unit).
    /// Backing storage is reclaimed on the next [`Self::prune_dead`].
    pub(super) fn retire_caster(&mut self, id: ShadowCasterId) -> bool {
        if let Some(entry) = self.static_entries.get_mut(&id)
            && entry.alive
        {
            entry.alive = false;
            entry.dirty = true;
            mark_opt_region(&mut self.dirty_region, entry.world_bounds);
            self.stats.retired_entries = self.stats.retired_entries.saturating_add(1);
            return true;
        }
        if let Some(entry) = self.dynamic_entries.get_mut(&id)
            && entry.alive
        {
            entry.alive = false;
            entry.dirty = true;
            mark_opt_region(&mut self.dirty_region, entry.world_bounds);
            self.stats.retired_entries = self.stats.retired_entries.saturating_add(1);
            return true;
        }
        false
    }

    /// Reclaim all retired, idle, and over-capacity LRU entries, compact the
    /// static vertex/index arena, and drop unreferenced welded-edge meshes.
    pub(super) fn prune_dead(&mut self) -> usize {
        let frame = self.frame;
        let idle_limit = self.config.idle_frames_before_evict;
        let (dead_v, dead_i) = (&mut self.dead_static_vertices, &mut self.dead_static_indices);
        let (rem_s, ev_s) = prune_map(
            &mut self.static_entries,
            frame,
            idle_limit,
            self.config.max_static_entries,
            &mut self.dirty_region,
            |e| (e.alive, e.last_used_frame, e.world_bounds),
            |e| {
                *dead_v += e.vertex_range.len();
                *dead_i += e.index_range.len();
            },
        );
        let (rem_d, ev_d) = prune_map(
            &mut self.dynamic_entries,
            frame,
            idle_limit,
            self.config.max_dynamic_entries,
            &mut self.dirty_region,
            |e| (e.alive, e.last_used_frame, e.world_bounds),
            |_| {},
        );

        if self.dead_static_vertices > 0 || self.dead_static_indices > 0 {
            self.compact_static_arena();
        }

        let live_mesh_keys: HashSet<(usize, u64)> = self
            .static_entries
            .values()
            .map(|e| (e.key.mesh_id, e.key.mesh_revision))
            .chain(self.dynamic_entries.values().map(|e| (e.key.mesh_id, e.key.mesh_revision)))
            .collect();
        self.edge_meshes.retain(|key, _| live_mesh_keys.contains(key));
        if self.edge_meshes.is_empty() {
            self.edge_meshes.shrink_to_fit();
        }
        if self.static_entries.is_empty() {
            self.static_entries.shrink_to_fit();
            self.scratch_vertices.clear();
            self.scratch_vertices.shrink_to_fit();
        }
        if self.dynamic_entries.is_empty() {
            self.dynamic_entries.shrink_to_fit();
        }

        self.stats.retired_entries = self.stats.retired_entries.saturating_add(ev_s + ev_d);
        self.recompute_resident_bytes();
        rem_s + rem_d
    }

    pub(super) fn stats(&self) -> ShadowCacheStats {
        self.stats
    }

    pub(super) fn dirty_region(&self) -> &DirtyShadowRegion {
        &self.dirty_region
    }

    pub(super) fn clear_dirty_region(&mut self) {
        self.dirty_region.clear();
    }

    pub(super) fn static_vertices(&self) -> &[[f32; 4]] {
        &self.static_vertices
    }

    pub(super) fn static_indices(&self) -> &[u32] {
        &self.static_indices
    }

    pub(super) fn static_entry(&self, id: ShadowCasterId) -> Option<&StaticShadowEntry> {
        self.static_entries.get(&id).filter(|e| e.alive)
    }

    pub(super) fn dynamic_entry(&self, id: ShadowCasterId) -> Option<&DynamicShadowEntry> {
        self.dynamic_entries.get(&id).filter(|e| e.alive)
    }

    pub(super) fn static_vertex_slice(&self, id: ShadowCasterId) -> Option<&[[f32; 4]]> {
        let entry = self.static_entry(id)?;
        self.static_vertices.get(entry.vertex_range.clone())
    }

    pub(super) fn static_index_slice(&self, id: ShadowCasterId) -> Option<&[u32]> {
        let entry = self.static_entry(id)?;
        self.static_indices.get(entry.index_range.clone())
    }

    /// Return all live static casters intersecting `aabb`, sorted by [`ShadowCasterId`].
    pub(super) fn query_static_in_region(&self, aabb: &AABoxClass) -> Vec<ShadowCasterId> {
        query_ids(&self.static_entries, |e| e.alive && bounds_hit(e.world_bounds, aabb))
    }

    /// Return all live dynamic casters intersecting `aabb`, sorted by [`ShadowCasterId`].
    pub(super) fn query_dynamic_in_region(&self, aabb: &AABoxClass) -> Vec<ShadowCasterId> {
        query_ids(&self.dynamic_entries, |e| e.alive && bounds_hit(e.world_bounds, aabb))
    }

    pub(super) fn live_static_count(&self) -> usize {
        self.static_entries.values().filter(|e| e.alive).count()
    }

    pub(super) fn live_dynamic_count(&self) -> usize {
        self.dynamic_entries.values().filter(|e| e.alive).count()
    }

    pub(super) fn cached_edge_mesh_count(&self) -> usize {
        self.edge_meshes.len()
    }

    fn append_static_scratch(&mut self) -> (Range<usize>, Range<usize>) {
        let vstart = self.static_vertices.len();
        let istart = self.static_indices.len();
        let count = self.scratch_vertices.len();
        self.static_vertices.extend_from_slice(&self.scratch_vertices);
        self.static_indices.extend((vstart as u32)..((vstart + count) as u32));
        (vstart..vstart + count, istart..istart + count)
    }

    fn compact_static_arena(&mut self) {
        let mut ids: Vec<ShadowCasterId> = self.static_entries.keys().copied().collect();
        ids.sort_unstable();

        let mut new_vertices = Vec::new();
        let mut new_indices = Vec::new();
        for id in ids {
            if let Some(entry) = self.static_entries.get_mut(&id) {
                let slice = &self.static_vertices[entry.vertex_range.clone()];
                let (vstart, istart, count) = (new_vertices.len(), new_indices.len(), slice.len());
                new_vertices.extend_from_slice(slice);
                new_indices.extend((vstart as u32)..((vstart + count) as u32));
                entry.vertex_range = vstart..vstart + count;
                entry.index_range = istart..istart + count;
            }
        }
        self.static_vertices = new_vertices;
        self.static_indices = new_indices;
        self.dead_static_vertices = 0;
        self.dead_static_indices = 0;
        if self.static_vertices.is_empty() {
            self.static_vertices.shrink_to_fit();
            self.static_indices.shrink_to_fit();
        }
    }

    fn recompute_resident_bytes(&mut self) {
        let static_bytes = self.static_vertices.len() * size_of::<[f32; 4]>()
            + self.static_indices.len() * size_of::<u32>();
        let dynamic_bytes: usize = self
            .dynamic_entries
            .values()
            .map(|e| e.vertices.len() * size_of::<[f32; 4]>() + e.indices.len() * size_of::<u32>())
            .sum();
        let edge_bytes: usize = self.edge_meshes.values().map(|(_, m)| m.resident_bytes()).sum();
        self.stats.resident_bytes = static_bytes + dynamic_bytes + edge_bytes;
    }
}

fn union_aabox(a: AABoxClass, b: AABoxClass) -> AABoxClass {
    AABoxClass::from_min_max(a.min().min(b.min()), a.max().max(b.max()))
}

fn angle_exceeds_epsilon(a: Vec3, b: Vec3, epsilon_rad: f32) -> bool {
    let ad = a.as_dvec3().normalize_or_zero();
    let bd = b.as_dvec3().normalize_or_zero();
    if ad == glam::DVec3::ZERO || bd == glam::DVec3::ZERO {
        return ad != bd;
    }
    ad.dot(bd).clamp(-1.0, 1.0).acos() > f64::from(epsilon_rad.max(0.0))
}

fn eligible_model(mesh: &MeshClass) -> Option<&Arc<MeshModelClass>> {
    if mesh.is_hidden || mesh.is_animation_hidden {
        return None;
    }
    mesh.model.as_ref().filter(|m| m.vertex_influences.is_empty())
}

fn edge_mesh_for<'a>(
    cache: &'a mut HashMap<(usize, u64), (Arc<MeshModelClass>, CachedEdgeMesh)>,
    model: &Arc<MeshModelClass>,
) -> &'a CachedEdgeMesh {
    let key = (Arc::as_ptr(model) as usize, model.revision);
    &cache.entry(key).or_insert_with(|| (Arc::clone(model), CachedEdgeMesh::build(model))).1
}

fn mark_opt_region(dirty: &mut DirtyShadowRegion, bounds: Option<AABoxClass>) {
    if let Some(aabb) = bounds {
        dirty.mark_region(aabb);
    }
}

fn bounds_hit(bounds: Option<AABoxClass>, aabb: &AABoxClass) -> bool {
    bounds.is_some_and(|b| b.intersects_aabox(aabb))
}

fn prune_map<V>(
    map: &mut HashMap<ShadowCasterId, V>,
    frame: u64,
    idle_limit: u64,
    max_entries: usize,
    dirty_region: &mut DirtyShadowRegion,
    meta: impl Fn(&V) -> (bool, u64, Option<AABoxClass>),
    mut on_drop: impl FnMut(&V),
) -> (usize, u64) {
    let mut removed = 0usize;
    let mut newly_evicted = 0u64;
    map.retain(|_, v| {
        let (alive, last_used, bounds) = meta(v);
        if !alive || frame.saturating_sub(last_used) > idle_limit {
            if alive {
                newly_evicted = newly_evicted.saturating_add(1);
                mark_opt_region(dirty_region, bounds);
            }
            on_drop(v);
            removed += 1;
            false
        } else {
            true
        }
    });
    if map.len() > max_entries {
        let excess = map.len() - max_entries;
        let mut order: Vec<(u64, ShadowCasterId)> =
            map.iter().map(|(&id, v)| (meta(v).1, id)).collect();
        order.sort_unstable();
        for (_, id) in order.into_iter().take(excess) {
            if let Some(v) = map.remove(&id) {
                mark_opt_region(dirty_region, meta(&v).2);
                on_drop(&v);
                removed += 1;
                newly_evicted = newly_evicted.saturating_add(1);
            }
        }
    }
    (removed, newly_evicted)
}

fn query_ids<V>(map: &HashMap<ShadowCasterId, V>, matches: impl Fn(&V) -> bool) -> Vec<ShadowCasterId> {
    let mut ids: Vec<ShadowCasterId> = map.iter().filter(|(_, v)| matches(v)).map(|(&id, _)| id).collect();
    ids.sort_unstable();
    ids
}
