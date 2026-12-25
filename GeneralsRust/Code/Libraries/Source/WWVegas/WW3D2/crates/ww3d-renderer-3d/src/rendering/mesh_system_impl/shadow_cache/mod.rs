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

    pub(super) fn stats(&self) -> ShadowCacheStats {
        self.stats
    }

    pub(super) fn dirty_region(&self) -> &DirtyShadowRegion {
        &self.dirty_region
    }

    pub(super) fn static_vertices(&self) -> &[[f32; 4]] {
        &self.static_vertices
    }

    pub(super) fn static_indices(&self) -> &[u32] {
        &self.static_indices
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

fn mark_opt_region(dirty: &mut DirtyShadowRegion, bounds: Option<AABoxClass>) {
    if let Some(aabb) = bounds {
        dirty.mark_region(aabb);
    }
}

