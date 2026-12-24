//! Experimental toggleable 2D Sprite-Stacking renderer (`GENERALS_SPRITE_STACK=1`).
//!
//! Inspired by `danielwh2/sprite-stacking`:
//! Rigid meshes share disk-cached RGBA strips. Animated meshes share
//! in-memory strips in joint space and follow the live bone palette.
//! WGPU batches instances by strip, preserving depth and world picking.
//! The optional web export only includes the disk-cached rigid strips.

pub mod cache;
pub mod renderer;
pub mod slicer;
mod surface;
pub mod web_export;

mod parts;
use crate::assets::W3DMesh;
use crate::graphics::render_item::{RenderItem, house_color_rgb};
use cache::{DiskSliceCache, sanitize_cache_key};
use glam::{Mat4, Vec2, Vec3};
use log::{debug, info, warn};
use renderer::{PreparedSpriteFrame, SpriteStackGpu, SpriteStackInstance};
use slicer::{
    DecodedRgbaTexture, primary_diffuse_texture_name, referenced_stage0_texture_names,
    should_bypass_sprite_stack, slice_w3d_mesh_with_textures,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

struct SpritePickMesh {
    object_to_local: Mat4,
    bounds_min: Vec3,
    bounds_max: Vec3,
    slice_count: u32,
    slice_width: u32,
    slice_height: u32,
    alpha: Arc<Vec<u8>>,
}

/// Runtime configuration for the sprite-stacking renderer experiment.
#[derive(Debug, Clone)]
pub struct SpriteStackConfig {
    pub enabled: bool,
    pub cache_dir: PathBuf,
    pub max_res: u32,
    pub max_slices: u32,
    pub web_export_dir: Option<PathBuf>,
}

impl SpriteStackConfig {
    pub fn from_env() -> Self {
        let enabled = std::env::var("GENERALS_SPRITE_STACK")
            .ok()
            .is_some_and(|v| {
                let s = v.trim().to_ascii_lowercase();
                matches!(s.as_str(), "1" | "true" | "on" | "yes" | "2d")
            });

        let cache_dir = std::env::var_os("GENERALS_SPRITE_STACK_CACHE_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("UserData").join("SpriteStackCache"));

        let max_res = std::env::var("GENERALS_SPRITE_STACK_RES")
            .ok()
            .and_then(|v| v.trim().parse::<u32>().ok())
            .unwrap_or(128)
            .clamp(16, 128);

        let max_slices = std::env::var("GENERALS_SPRITE_STACK_SLICES")
            .ok()
            .and_then(|v| v.trim().parse::<u32>().ok())
            .unwrap_or(64)
            .clamp(8, 64);

        let web_export_dir = std::env::var_os("GENERALS_SPRITE_STACK_EXPORT_WEB")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);

        Self {
            enabled,
            cache_dir,
            max_res,
            max_slices,
            web_export_dir,
        }
    }
}

/// Per-frame and lifetime statistics for diagnostics.
#[derive(Debug, Clone, Default)]
pub struct SpriteStackStats {
    pub queued_objects: usize,
    pub draw_batches: usize,
    pub gpu_strips_cached: usize,
    pub disk_cache_hits: u64,
    pub freshly_sliced: u64,
    pub skipped_empty: usize,
}

/// Owned, instance-scoped 2D sprite-stacking renderer (zero globals, zero unsafe).
pub struct SpriteStackRenderer {
    config: SpriteStackConfig,
    cache: DiskSliceCache,
    gpu: SpriteStackGpu,
    failed_keys: HashSet<String>,
    rigs: HashMap<String, Arc<[(parts::Binding, String)]>>,
    /// Decoded CPU RGBA8 source textures memoized only during initial slicing.
    source_texture_memo: std::collections::HashMap<String, Option<DecodedRgbaTexture>>,
    frame_counter: u64,
    pick_meshes: HashMap<crate::game_logic::ObjectId, Vec<SpritePickMesh>>,
    pub stats: SpriteStackStats,
}

/// Rigid and skinned rigs bake faction-tinted strips, so the house color is
/// part of the cache key whenever field-skin slicing applies — a red and a
/// blue copy of the same mesh can never share baked pixels.
pub(in crate::graphics) fn compose_rig_key(
    model_name: &str,
    mesh_index: usize,
    field_skin: bool,
    house_color: [f32; 4],
) -> String {
    let mut key = sanitize_cache_key(model_name, mesh_index);
    if field_skin {
        key.push_str("_enhanced_v2");
        let color = house_color.map(|c| (c.clamp(0., 1.) * 220.).round() as u8);
        key.push_str(&format!("_{:08x}", u32::from_le_bytes(color)));
    }
    key
}

impl SpriteStackRenderer {
    pub fn new(
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        config: SpriteStackConfig,
    ) -> Self {
        info!(
            "SpriteStackRenderer enabled: cache_dir='{}', max_res={}, max_slices={}, web_export={:?}",
            config.cache_dir.display(),
            config.max_res,
            config.max_slices,
            config.web_export_dir
        );
        let cache =
            DiskSliceCache::new(config.cache_dir.clone(), config.max_res, config.max_slices);
        let gpu = SpriteStackGpu::new(device, color_format, depth_format);
        Self {
            config,
            cache,
            gpu,
            failed_keys: HashSet::new(),
            rigs: HashMap::new(),
            source_texture_memo: std::collections::HashMap::new(),
            frame_counter: 0,
            pick_meshes: HashMap::new(),
            stats: SpriteStackStats::default(),
        }
    }

    pub fn config(&self) -> &SpriteStackConfig {
        &self.config
    }

    pub fn begin_frame(&mut self) {
        self.gpu.clear_frame_queue();
        self.pick_meshes.clear();
        self.stats.queued_objects = 0;
        self.stats.skipped_empty = 0;
    }

    /// Only the first encounter bakes strips. Animation updates the transforms
    /// of the same pieces used for rendering and picking.
    pub(in crate::graphics) fn queue_item(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mesh: &W3DMesh,
        item: &RenderItem,
        decode_texture: &mut dyn FnMut(&str) -> Option<DecodedRgbaTexture>,
        pose: Option<&[Mat4]>,
        bind: impl FnOnce() -> Option<Vec<Mat4>>,
        replacement: impl FnOnce() -> Option<super::render_pipeline::Replacement>,
    ) -> bool {
        if item.presentation_opacity <= 0.01 {
            return true;
        }
        let key = compose_rig_key(&item.model_name, item.mesh_index, item.field_skin, item.house_color);
        if self.failed_keys.contains(&key) {
            self.stats.skipped_empty += 1;
            return false;
        }

        let world = item.world_matrix * item.mesh_local_transform;
        if let Some(rig) = self.rigs.get(&key).cloned() {
            return self.queue_rig(&rig, item, world, pose);
        }
        if self.gpu.has_strip(&key) {
            return self.queue_strip(&key, item, world, false);
        }
        let skinned = mesh.vertex_influences.is_some()
            || (item.field_skin && super::render_pipeline::soldier::kit::is_body(mesh));
        if skinned && pose.is_none() {
            return false;
        }
        if !skinned && should_bypass_sprite_stack(mesh) {
            self.failed_keys.insert(key);
            return false;
        }
        // Only fingerprint a rigid mesh on a GPU miss. The same model name
        // can be supplied by a different archive on the next launch.
        let disk_key = if skinned {
            String::new()
        } else {
            let mut hash = crc32fast::Hasher::new();
            hash.update(bytemuck::cast_slice(&mesh.vertices));
            hash.update(bytemuck::cast_slice(&mesh.indices));
            format!("{key}_{:08x}", hash.finalize())
        };
        if !skinned && let Some(strip) = self.cache.load(&disk_key) {
            return self
                .gpu
                .upload_strip(device, queue, key.clone(), &strip)
                .is_some()
                && self.queue_strip(&key, item, world, false);
        }
        let replacement = item.field_skin.then(replacement).flatten();
        let (replacement_mesh, pixels) = match replacement {
            Some(value) => (Some(value.mesh), value.palette),
            None => (None, None),
        };
        let mesh = replacement_mesh.as_ref().unwrap_or(mesh);
        let palette = pixels.map(|rgba| DecodedRgbaTexture {
            width: (rgba.len() / 4) as u32,
            height: 1,
            rgba,
        });
        let item_tex_override = if palette.is_some() {
            Some("field.palette")
        } else {
            item.material
                .stage0_mapping
                .texture_name
                .as_deref()
                .or(item.material.texture_name.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
        };

        // Decode every unique pass-0 stage-0 texture referenced by this mesh
        // so multi-texture W3D buildings (e.g. ABBtCmdHQ_S with 23 textures) slice accurately!
        let needed_names = referenced_stage0_texture_names(mesh, item_tex_override);
        for name in &needed_names {
            if palette.is_some() {
                continue;
            }
            let norm = name.to_ascii_lowercase();
            self.source_texture_memo
                .entry(norm)
                .or_insert_with(|| decode_texture(name));
        }

        let fallback_name = item_tex_override
            .map(str::to_owned)
            .or_else(|| primary_diffuse_texture_name(mesh));
        let lookup = |name: &str| -> Option<&DecodedRgbaTexture> {
            if palette.is_some() {
                return palette.as_ref();
            }
            self.source_texture_memo
                .get(&name.to_ascii_lowercase())
                .and_then(|opt| opt.as_ref())
        };

        if let Some(pose) = pose {
            let reference = bind();
            let Some(parts) = parts::split(mesh, reference.as_deref().unwrap_or(pose)) else {
                return false;
            };
            let mut rig = Vec::new();
            for (joint, part) in parts {
                let part_key = format!("{key}_joint{}_{}", joint.first, joint.last);
                let Some(strip) = slice_w3d_mesh_with_textures(
                    &item.model_name,
                    item.mesh_index,
                    &part,
                    fallback_name.as_deref(),
                    &lookup,
                    self.config.max_res.min(24),
                    self.config.max_slices.min(24),
                ) else {
                    continue;
                };
                if self
                    .gpu
                    .upload_strip(device, queue, part_key.clone(), &strip)
                    .is_none()
                {
                    return false;
                }
                rig.push((joint, part_key));
            }
            if rig.is_empty() {
                self.failed_keys.insert(key);
                return false;
            }
            let rig: Arc<[_]> = rig.into();
            self.rigs.insert(key, rig.clone());
            return self.queue_rig(&rig, item, world, Some(pose));
        }
        let Some(strip) = slice_w3d_mesh_with_textures(
            &item.model_name,
            item.mesh_index,
            mesh,
            fallback_name.as_deref(),
            &lookup,
            self.config.max_res,
            self.config.max_slices,
        ) else {
            self.failed_keys.insert(key);
            return false;
        };
        self.cache.store(&disk_key, &strip);
        self.gpu
            .upload_strip(device, queue, key.clone(), &strip)
            .is_some()
            && self.queue_strip(&key, item, world, false)
    }

    fn queue_rig(
        &mut self,
        rig: &[(parts::Binding, String)],
        item: &RenderItem,
        world: Mat4,
        pose: Option<&[Mat4]>,
    ) -> bool {
        let Some(pose) = pose else { return false };
        if rig.iter().any(|(joint, _)| joint.last >= pose.len()) {
            return false;
        }
        for (joint, key) in rig {
            self.queue_strip(key, item, world * joint.transform(pose), true);
        }
        true
    }

    fn queue_strip(
        &mut self,
        key: &str,
        item: &RenderItem,
        world_transform: Mat4,
        articulated: bool,
    ) -> bool {
        let Some(gpu_strip) = self.gpu.get_strip(key) else {
            return false;
        };
        let (bounds_min, bounds_max, slice_count, slice_width, slice_height, alpha) = (
            gpu_strip.bounds_min,
            gpu_strip.bounds_max,
            gpu_strip.slice_count,
            gpu_strip.slice_width,
            gpu_strip.slice_height,
            Arc::clone(&gpu_strip.alpha),
        );

        let house_rgb = house_color_rgb(item.house_color).map(|v| [v.x, v.y, v.z]);

        let is_ghost = item.ghost_render_state.is_some()
            || item.render_pass == crate::graphics::render_pipeline::RenderPass::Ghost;
        let mut tint = if is_ghost {
            // Ghosts stay opaque with fog-dimmed lighting rather than bleeding alpha.
            [0.45f32, 0.48, 0.54]
        } else {
            [1.0f32, 1.0, 1.0]
        };
        if item.poison_tinted {
            tint = [0.65, 1.15, 0.55];
        }
        if item.selection_flash_intensity > 0.01 {
            let f = item.selection_flash_intensity.clamp(0.0, 1.0) * 0.45;
            tint[0] = (tint[0] + f).min(1.45);
            tint[1] = (tint[1] + f).min(1.45);
            tint[2] = (tint[2] + f).min(1.45);
        }
        for i in 0..3 {
            if item.status_tint[i].abs() > 1e-4 {
                tint[i] = (tint[i] + item.status_tint[i] * 0.5).clamp(0.25, 1.5);
            }
        }

        let fow_alpha = if is_ghost {
            1.0
        } else {
            item.fow_visibility.visibility_alpha.clamp(0.0, 1.0)
        };
        let opacity = item.presentation_opacity.clamp(0.0, 1.0);
        let translucent = !is_ghost
            && (opacity < 0.99
                || item.render_pass
                    == crate::graphics::render_pipeline::RenderPass::ForwardTransparent);

        let mut instance = SpriteStackInstance::new(
            world_transform,
            bounds_min,
            bounds_max,
            slice_count,
            fow_alpha,
            house_rgb,
            tint,
            opacity,
        );
        // The model is affine. The vertex shader restores the unused row.
        instance.model_col2[3] = u8::from(articulated) as f32;
        self.gpu.push_instance(key, instance, translucent);
        let local_to_object = world_transform;
        let object_to_local = local_to_object.inverse();
        if object_to_local.is_finite() {
            self.pick_meshes
                .entry(item.object_id)
                .or_default()
                .push(SpritePickMesh {
                    object_to_local,
                    bounds_min: Vec3::from_array(bounds_min),
                    bounds_max: Vec3::from_array(bounds_max),
                    slice_count,
                    slice_width,
                    slice_height,
                    alpha,
                });
        }
        self.stats.queued_objects += 1;
        true
    }

    /// `Some(Some(t))` means the stack has an opaque pixel at ray parameter t;
    /// `Some(None)` means this object was stacked but the ray crossed only holes;
    /// `None` means the object was not rendered by this backend this frame.
    pub fn pick_hit(
        &self,
        id: crate::game_logic::ObjectId,
        start: Vec3,
        delta: Vec3,
    ) -> Option<Option<f32>> {
        let meshes = self.pick_meshes.get(&id)?;
        let mut nearest: Option<f32> = None;
        for mesh in meshes {
            let local_start = mesh.object_to_local.transform_point3(start);
            let local_delta = mesh.object_to_local.transform_vector3(delta);
            let extent_y = mesh.bounds_max.y - mesh.bounds_min.y;
            if !local_start.is_finite()
                || !local_delta.is_finite()
                || extent_y <= 0.0
                || mesh.slice_count == 0
            {
                continue;
            }
            for slice in 0..mesh.slice_count {
                let y =
                    mesh.bounds_min.y + (slice as f32 + 0.5) / mesh.slice_count as f32 * extent_y;
                if local_delta.y.abs() <= 1.0e-6 {
                    continue;
                }
                let t = (y - local_start.y) / local_delta.y;
                if !(0.0..=1.0).contains(&t) || nearest.is_some_and(|n| t >= n) {
                    continue;
                }
                let point = local_start + local_delta * t;
                let u = (point.x - mesh.bounds_min.x) / (mesh.bounds_max.x - mesh.bounds_min.x);
                let v = (point.z - mesh.bounds_min.z) / (mesh.bounds_max.z - mesh.bounds_min.z);
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                let x = (u * mesh.slice_width as f32) as usize;
                let z = (v * mesh.slice_height as f32) as usize;
                let strip_width = mesh.slice_width as usize * mesh.slice_count as usize;
                let index = z * strip_width + slice as usize * mesh.slice_width as usize + x;
                if mesh.alpha.get(index).is_some_and(|alpha| *alpha >= 128) {
                    nearest = Some(t);
                }
            }
        }
        Some(nearest)
    }

    /// Whether an opaque sprite texel projects inside a screen-space selection rectangle.
    /// `Some(false)` means this stacked object is transparent throughout the box;
    /// `None` means it was not stacked and normal 3D selection should apply.
    pub fn overlaps_screen_rect(
        &self,
        id: crate::game_logic::ObjectId,
        inv_view_proj: Mat4,
        lo: Vec2,
        hi: Vec2,
        viewport: Vec2,
    ) -> Option<bool> {
        let meshes = self.pick_meshes.get(&id)?;
        for mesh in meshes {
            let strip_width = mesh.slice_width as usize * mesh.slice_count as usize;
            let screen_corners = [
                Vec2::new(lo.x, lo.y),
                Vec2::new(hi.x, lo.y),
                Vec2::new(hi.x, hi.y),
                Vec2::new(lo.x, hi.y),
            ];
            for slice in 0..mesh.slice_count {
                let y = mesh.bounds_min.y
                    + (slice as f32 + 0.5) / mesh.slice_count as f32
                        * (mesh.bounds_max.y - mesh.bounds_min.y);
                let Some(footprint) = screen_corners
                    .map(|screen| {
                        let ndc = Vec2::new(
                            screen.x / viewport.x.max(1.0) * 2.0 - 1.0,
                            1.0 - screen.y / viewport.y.max(1.0) * 2.0,
                        );
                        let near_h = inv_view_proj * glam::Vec4::new(ndc.x, ndc.y, 0.0, 1.0);
                        let far_h = inv_view_proj * glam::Vec4::new(ndc.x, ndc.y, 1.0, 1.0);
                        if near_h.w.abs() <= 1.0e-5 || far_h.w.abs() <= 1.0e-5 {
                            return None;
                        }
                        let near = mesh
                            .object_to_local
                            .transform_point3(near_h.truncate() / near_h.w);
                        let far = mesh
                            .object_to_local
                            .transform_point3(far_h.truncate() / far_h.w);
                        let ray = far - near;
                        if ray.y.abs() <= 1.0e-6 {
                            return None;
                        }
                        let t = (y - near.y) / ray.y;
                        (0.0..=1.0)
                            .contains(&t)
                            .then_some(Vec2::new(near.x + ray.x * t, near.z + ray.z * t))
                    })
                    .into_iter()
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                let min_x = footprint.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
                let max_x = footprint
                    .iter()
                    .map(|p| p.x)
                    .fold(f32::NEG_INFINITY, f32::max);
                let min_z = footprint.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
                let max_z = footprint
                    .iter()
                    .map(|p| p.y)
                    .fold(f32::NEG_INFINITY, f32::max);
                let x_extent = mesh.bounds_max.x - mesh.bounds_min.x;
                let z_extent = mesh.bounds_max.z - mesh.bounds_min.z;
                if x_extent <= 0.0 || z_extent <= 0.0 {
                    continue;
                }
                let x0 = (((min_x - mesh.bounds_min.x) / x_extent * mesh.slice_width as f32).floor()
                    as i32)
                    .clamp(0, mesh.slice_width as i32 - 1) as usize;
                let x1 = (((max_x - mesh.bounds_min.x) / x_extent * mesh.slice_width as f32).ceil()
                    as i32)
                    .clamp(0, mesh.slice_width as i32) as usize;
                let z0 = (((min_z - mesh.bounds_min.z) / z_extent * mesh.slice_height as f32)
                    .floor() as i32)
                    .clamp(0, mesh.slice_height as i32 - 1) as usize;
                let z1 = (((max_z - mesh.bounds_min.z) / z_extent * mesh.slice_height as f32).ceil()
                    as i32)
                    .clamp(0, mesh.slice_height as i32) as usize;
                if x0 >= x1 || z0 >= z1 {
                    continue;
                }
                for z in z0..z1 {
                    for x in x0..x1 {
                        let index =
                            z * strip_width + slice as usize * mesh.slice_width as usize + x;
                        if !mesh.alpha.get(index).is_some_and(|alpha| *alpha >= 128) {
                            continue;
                        }
                        let point = Vec2::new(
                            mesh.bounds_min.x
                                + (x as f32 + 0.5) / mesh.slice_width as f32 * x_extent,
                            mesh.bounds_min.z
                                + (z as f32 + 0.5) / mesh.slice_height as f32 * z_extent,
                        );
                        let mut positive = false;
                        let mut negative = false;
                        for edge in 0..4 {
                            let a = footprint[edge];
                            let b = footprint[(edge + 1) % 4];
                            let cross =
                                (b.x - a.x) * (point.y - a.y) - (b.y - a.y) * (point.x - a.x);
                            positive |= cross > 1.0e-4;
                            negative |= cross < -1.0e-4;
                        }
                        if !(positive && negative) {
                            return Some(true);
                        }
                    }
                }
            }
        }
        Some(false)
    }

    /// Finalize GPU uploads, flush disk manifest periodically, and return the frame draw batch.
    pub fn finish_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view_proj: Mat4,
        sun_dir: Vec3,
        sun_color: Vec3,
        ambient_color: Vec3,
    ) -> Option<PreparedSpriteFrame> {
        self.frame_counter += 1;

        let prepared =
            self.gpu
                .prepare_frame(device, queue, view_proj, sun_dir, sun_color, ambient_color);

        self.stats.draw_batches = prepared
            .as_ref()
            .map_or(0, PreparedSpriteFrame::total_batches);
        self.stats.gpu_strips_cached = self.gpu.cached_strip_count();
        self.stats.disk_cache_hits = self.cache.disk_hits;
        self.stats.freshly_sliced = self.cache.disk_misses;

        // Flush manifest + optional Chrome web bundle only when dirty or index.html is absent.
        if self.frame_counter == 1 || self.frame_counter.is_multiple_of(30) {
            let needs_web_init = self
                .config
                .web_export_dir
                .as_deref()
                .is_some_and(|dir| !dir.join("index.html").exists());
            if self.cache.is_manifest_dirty() || needs_web_init || self.frame_counter == 1 {
                match self.cache.flush_manifest() {
                    Ok((manifest, did_write)) => {
                        if let Some(out_dir) = self.config.web_export_dir.as_deref() {
                            if did_write || needs_web_init {
                                if let Err(err) = web_export::export_chrome_bundle(
                                    self.cache.root(),
                                    out_dir,
                                    &manifest,
                                ) {
                                    warn!("SpriteStack web export failed: {err}");
                                }
                            }
                        }
                    }
                    Err(err) => {
                        warn!("SpriteStack manifest flush failed: {err}");
                    }
                }
            }
            // Release CPU source texture memo immediately after slicing burst so RAM stays lean.
            if !self.source_texture_memo.is_empty() {
                self.source_texture_memo.clear();
            }
        }

        if self.frame_counter == 1 || self.frame_counter.is_multiple_of(300) {
            debug!(
                "SpriteStack frame {}: objects={} batches={} gpu_strips={} disk_hits={} freshly_sliced={}",
                self.frame_counter,
                self.stats.queued_objects,
                self.stats.draw_batches,
                self.stats.gpu_strips_cached,
                self.stats.disk_cache_hits,
                self.stats.freshly_sliced
            );
        }

        prepared
    }
}

/// Helper for decoding archive textures into CPU RGBA8 when slicing a new model.
pub fn decode_archive_texture_for_slicer(
    asset_manager: &Option<Arc<Mutex<crate::assets::AssetManager>>>,
    name: &str,
) -> Option<DecodedRgbaTexture> {
    let asset_manager = asset_manager.as_ref()?;
    let (rgba, width, height) =
        crate::graphics::render_pipeline::decode_archive_texture_rgba8(asset_manager, name)?;
    Some(DecodedRgbaTexture {
        width,
        height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::slicer::slice_w3d_mesh;
    use super::*;
    use crate::assets::models::{W3DMesh, W3DVertex};
    use glam::Vec3;

    fn make_unit_cube_mesh(name: &str) -> W3DMesh {
        let mut mesh = W3DMesh::new(name.to_owned());
        mesh.vertices_in_render_space = true;
        mesh.material.diffuse_color = Vec3::new(0.8, 0.7, 0.5);
        mesh.material.opacity = 1.0;

        // 8 corners of a 10x8x16 Y-up box (X/Z ground, Y up)
        let corners = [
            [-5.0, 0.0, -8.0],
            [5.0, 0.0, -8.0],
            [5.0, 0.0, 8.0],
            [-5.0, 0.0, 8.0],
            [-5.0, 8.0, -8.0],
            [5.0, 8.0, -8.0],
            [5.0, 8.0, 8.0],
            [-5.0, 8.0, 8.0],
        ];
        mesh.vertices = corners
            .iter()
            .enumerate()
            .map(|(i, &p)| W3DVertex {
                position: p,
                normal: [0.0, 1.0, 0.0],
                uv: [(i % 2) as f32, ((i / 2) % 2) as f32],
                color: [1.0, 1.0, 1.0, 1.0],
            })
            .collect();
        // Bottom, Top, +Z, -Z, +X, -X (12 triangles)
        mesh.indices = vec![
            0, 1, 2, 0, 2, 3, // bottom
            4, 6, 5, 4, 7, 6, // top
            3, 2, 6, 3, 6, 7, // front (+Z)
            0, 5, 1, 0, 4, 5, // back (-Z)
            1, 5, 6, 1, 6, 2, // right (+X)
            0, 3, 7, 0, 7, 4, // left (-X)
        ];
        mesh
    }

    #[test]
    fn slices_3d_cube_watertight_across_roof_and_vertical_walls() {
        let mesh = make_unit_cube_mesh("AVTank.CHASSIS");
        let strip = slice_w3d_mesh("AVTank", 0, &mesh, None, None, 32, 24)
            .expect("cube mesh must slice cleanly");

        assert!(strip.meta.slice_width >= 12);
        assert!(strip.meta.slice_height >= 16);
        assert!(strip.meta.slice_count >= 8);
        assert_eq!(
            strip.rgba.len(),
            (strip.meta.strip_width() * strip.meta.strip_height() * 4) as usize
        );

        // Check that EVERY intermediate slice (vertical walls!) has opaque pixels.
        let sw = strip.meta.slice_width as usize;
        let sh = strip.meta.slice_height as usize;
        let strip_w = strip.meta.strip_width() as usize;
        for z in 0..strip.meta.slice_count as usize {
            let mut count = 0usize;
            for py in 0..sh {
                for px in 0..sw {
                    let off = (py * strip_w + z * sw + px) * 4;
                    if strip.rgba[off + 3] > 0 {
                        count += 1;
                    }
                }
            }
            assert!(
                count > 0,
                "slice {z}/{} was empty — vertical walls must be watertight",
                strip.meta.slice_count
            );
        }
    }

    #[test]
    fn stack_pixels_keep_faction_and_face_information_separate() {
        let mesh = make_unit_cube_mesh("BUILDING");
        let mut strip = slice_w3d_mesh(
            "ABBtCmdHQ",
            0,
            &mesh,
            None,
            Some("HouseColor2.tga"),
            128,
            64,
        )
        .unwrap();
        assert!(strip.meta.has_house_color);
        assert!(
            strip.meta.slice_width < 64,
            "tiny parts should not take a full atlas"
        );
        // Two adjacent tiles, both two pixels wide. X must stop at the seam.
        strip.meta.slice_width = 2;
        strip.meta.slice_height = 1;
        strip.meta.slice_count = 2;
        strip.rgba = [255, 254, 255, 0]
            .into_iter()
            .flat_map(|a| [0, 0, 0, a])
            .collect();
        let packed = surface::pack(&strip);
        assert_eq!(packed[3], 128 | 1 | 4 | 48);
        assert_eq!(packed[7], 128 | 64 | 2 | 4 | 8 | 48);
        assert_eq!(packed[11], 128 | 1 | 2 | 8 | 48);
        assert_eq!(packed[15], 0);
        assert_eq!(strip.rgba[7], 254);
    }

    #[test]
    fn flat_paint_clears_the_carrier_but_a_solid_panel_keeps_its_pivot() {
        let mut mesh = make_unit_cube_mesh("HOUSECOLOR01");
        let panel = slice_w3d_mesh("Building", 0, &mesh, None, None, 128, 64).unwrap();
        assert_eq!(panel.meta.bounds_min[1], 0.);
        for v in &mut mesh.vertices {
            v.position[1] = 8.;
        }
        mesh.indices.truncate(6);
        let paint = slice_w3d_mesh("Building", 0, &mesh, None, None, 128, 64).unwrap();
        let lift = paint.meta.bounds_min[1] - 8.;
        assert!(lift > 0. && lift <= paint.meta.voxel_world_size);
        assert!(paint.meta.has_house_color);
    }

    #[test]
    fn tags_house_color_mesh_pixels_with_alpha_sentinel() {
        let mesh = make_unit_cube_mesh("AVTank.HOUSECOLOR01");
        let strip = slice_w3d_mesh("AVTank", 1, &mesh, None, None, 24, 16)
            .expect("house color mesh should slice");
        assert!(strip.meta.has_house_color);
        let tagged = strip
            .rgba
            .chunks_exact(4)
            .filter(|px| px[3] == slicer::HOUSE_COLOR_ALPHA_TAG)
            .count();
        assert!(
            tagged > 0,
            "expected HOUSECOLOR voxels tagged with alpha=254"
        );
    }

    #[test]
    fn disk_cache_persists_once_and_reloads_identically_plus_exports_chrome_bundle() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cache_dir = tmp.path().join("cache");
        let web_dir = tmp.path().join("chrome_web");

        let mesh = make_unit_cube_mesh("AVPaladin.TURRET");
        let strip =
            slice_w3d_mesh("AVPaladin", 0, &mesh, None, None, 32, 20).expect("slice succeeded");
        let key = sanitize_cache_key("AVPaladin", 0);

        {
            let mut cache = DiskSliceCache::new(cache_dir.clone(), 32, 20);
            assert!(cache.load(&key).is_none());
            assert!(cache.store(&key, &strip));
            let (manifest, did_write) = cache.flush_manifest().expect("manifest flush");
            assert!(did_write);
            assert_eq!(manifest.entries.len(), 1);
            assert!(manifest.total_png_bytes > 0);

            web_export::export_chrome_bundle(cache.root(), &web_dir, &manifest)
                .expect("chrome export");
            assert!(web_dir.join("index.html").exists());
            assert!(web_dir.join("manifest.json").exists());
            assert!(web_dir.join(&manifest.entries[0].png_file).exists());
        }

        // Fresh DiskSliceCache instance reloads directly from PNG + JSON without re-slicing!
        let mut reloaded_cache = DiskSliceCache::new(cache_dir, 32, 20);
        let loaded = reloaded_cache
            .load(&key)
            .expect("second run must hit disk PNG cache");
        assert_eq!(reloaded_cache.disk_hits, 1);
        assert_eq!(reloaded_cache.disk_misses, 0);
        assert!(!reloaded_cache.is_manifest_dirty());
        assert_eq!(loaded.meta, strip.meta);
        assert_eq!(loaded.rgba, strip.rgba);
    }

    #[test]
    fn sanitize_cache_key_prevents_path_traversal() {
        let key = sanitize_cache_key("../../etc/passwd\\..\\AVTank.W3D", 3);
        assert!(!key.contains('/'));
        assert!(!key.contains('\\'));
        assert!(!key.contains(".."));
        assert!(key.contains("__m03_"));
    }

    #[test]
    fn filters_non_structural_fx_and_helper_submeshes() {
        for helper in [
            "AVAMPHIB.MIST04",
            "AVBattleSh.LIGHT01",
            "AVTank.MUZZLEFX01",
            "AVTank.TREADFX02",
            "NBConYard.SHADOW",
        ] {
            let mesh = make_unit_cube_mesh(helper);
            assert!(
                slice_w3d_mesh("AVAMPHIB", 0, &mesh, None, None, 32, 20).is_none(),
                "helper submesh '{helper}' must not be sliced into solid voxels"
            );
        }
    }

    fn cube_with_texture(texture: &str) -> W3DMesh {
        let mut mesh = make_unit_cube_mesh("AVTank.CHASSIS");
        mesh.texture_library = vec![texture.to_owned()];
        mesh.per_pass_stage_texture_ids = vec![vec![vec![0u32; 12]]];
        mesh
    }

    fn uniform_texture(width: u32, height: u32, rgba: [u8; 4]) -> slicer::DecodedRgbaTexture {
        let mut data = vec![0u8; (width * height * 4) as usize];
        for px in data.chunks_exact_mut(4) {
            px.copy_from_slice(&rgba);
        }
        slicer::DecodedRgbaTexture { width, height, rgba: data }
    }

    fn strip_pixels(strip: &slicer::SlicedSpriteStrip) -> Vec<[u8; 4]> {
        strip
            .rgba
            .chunks_exact(4)
            .map(|px| [px[0], px[1], px[2], px[3]])
            .filter(|px| px[3] > 0)
            .collect()
    }

    #[test]
    fn zhca_alpha_zero_is_full_house_color_not_cutout() {
        let mesh = cube_with_texture("ZHCAtest.tga");
        let tex = uniform_texture(4, 4, [180, 40, 30, 0]);
        let lookup = |name: &str| name.eq_ignore_ascii_case("ZHCAtest.tga").then_some(&tex);
        let strip = slicer::slice_w3d_mesh_with_textures("AVTank", 0, &mesh, None, &lookup, 32, 24)
            .expect("zhca mesh slices");
        let pixels = strip_pixels(&strip);
        assert!(!pixels.is_empty(), "alpha-0 ZHCA texels must not cut out");
        for px in &pixels {
            assert_eq!(px[3], slicer::HOUSE_COLOR_ALPHA_TAG, "alpha-0 texel must tag house color");
            assert_eq!(px[0], px[1], "neutralized luminance keeps channels equal");
            assert_eq!(px[1], px[2], "neutralized luminance keeps channels equal");
        }
    }

    #[test]
    fn zhca_alpha_255_keeps_base_rgb_untagged() {
        let mesh = cube_with_texture("ZHCAtest.tga");
        let tex = uniform_texture(4, 4, [200, 40, 30, 255]);
        let lookup = |name: &str| name.eq_ignore_ascii_case("ZHCAtest.tga").then_some(&tex);
        let strip = slicer::slice_w3d_mesh_with_textures("AVTank", 0, &mesh, None, &lookup, 32, 24)
            .expect("zhca mesh slices");
        let pixels = strip_pixels(&strip);
        assert!(!pixels.is_empty());
        for px in &pixels {
            assert_eq!(px[3], 255, "fully opaque ZHCA texel stays untagged");
            assert!(px[0] > px[1], "base red dominance preserved, not neutralized");
        }
    }

    #[test]
    fn zhc_palette_match_tags_and_neutralizes_without_blue_leak() {
        let mesh = cube_with_texture("ZHCDtest.tga");
        // 16 distinct palette colors in row 0; body texels match palette[5].
        let mut data = vec![0u8; (16 * 16 * 4) as usize];
        for x in 0..16usize {
            let off = x * 4;
            data[off] = 10 + (x as u8) * 12;
            data[off + 1] = 20 + (x as u8) * 8;
            data[off + 2] = 200u8.saturating_sub((x as u8) * 10);
            data[off + 3] = 255;
        }
        let body = [10 + 5 * 12, 20 + 5 * 8, 200u8.saturating_sub(5 * 10), 255];
        for y in 1..16usize {
            for x in 0..16usize {
                let off = (y * 16 + x) * 4;
                data[off..off + 4].copy_from_slice(&body);
            }
        }
        let tex = slicer::DecodedRgbaTexture { width: 16, height: 16, rgba: data };
        let lookup = |name: &str| name.eq_ignore_ascii_case("ZHCDtest.tga").then_some(&tex);
        let strip = slicer::slice_w3d_mesh_with_textures("AVTank", 0, &mesh, None, &lookup, 32, 24)
            .expect("zhc mesh slices");
        let pixels = strip_pixels(&strip);
        assert!(!pixels.is_empty());
        let tagged = pixels.iter().filter(|px| px[3] == slicer::HOUSE_COLOR_ALPHA_TAG).count();
        assert!(tagged > 0, "palette-matching texels must tag house color");
        for px in pixels.iter().filter(|px| px[3] == slicer::HOUSE_COLOR_ALPHA_TAG) {
            assert_eq!(px[0], px[1], "no blue/green placeholder leak: neutral gray");
            assert_eq!(px[1], px[2], "no blue/green placeholder leak: neutral gray");
        }
    }

    #[test]
    fn rigid_field_skin_cache_key_includes_house_color() {
        let red = compose_rig_key("AVTank", 0, true, [1.0, 0.0, 0.0, 1.0]);
        let blue = compose_rig_key("AVTank", 0, true, [0.0, 0.0, 1.0, 1.0]);
        assert_ne!(red, blue, "red and blue rigs must not share baked strips");
        let rigid_red = compose_rig_key("AVTank", 0, true, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(red, rigid_red);
        // Non-field-skin keys remain color-independent.
        let plain_a = compose_rig_key("AVTank", 0, false, [1.0, 0.0, 0.0, 1.0]);
        let plain_b = compose_rig_key("AVTank", 0, false, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(plain_a, plain_b);
    }

}
