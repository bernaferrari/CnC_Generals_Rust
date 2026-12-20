//! Watertight 3D `W3DMesh` → 2D horizontal slice-strip voxelizer.
//!
//! Produces horizontal strips of top-down RGBA8 slices (`z = 0` ground on the
//! left, `z = slice_count - 1` roof on the right) compatible with
//! `danielwh2/sprite-stacking` (`scripts/viewer.html`) and our instanced WGPU
//! sprite-stack pass.
//!
//! Key craft & parity invariants:
//! - Supports **multi-texture per-face W3D meshes** (e.g., `ABBtCmdHQ_S` with 23
//!   distinct per-polygon textures in `per_pass_stage_texture_ids` + `texture_library`).
//! - Uses exact `[0, slice_w] × [0, slice_h]` pixel-center mapping across both
//!   horizontal planar rasterization (Pass 1) and horizontal slice-plane clipping
//!   (Pass 2), with farthest-pair dedup on `hit_count == 3` vertex grazes.
//! - Applies 2D inward cross-section fill on closed horizontal contours so vertical
//!   walls & Quonset hangars never turn into hollow see-through shells.
//! - Tags house-color pixels (`HOUSECOLOR*` meshes & `ZHC*` textures) with alpha
//!   sentinel `254` while storing neutral luminance so runtime faction recoloring
//!   preserves shading detail without color distortion.

use crate::assets::models::{BlendMode, W3DMesh};
use crate::graphics::render_item::{
    mesh_uses_house_color_vertex_material, texture_uses_house_color_remap,
};
use glam::{Mat4, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

/// Current disk cache schema version. Increment whenever slicing layout changes.
pub const SLICE_CACHE_SCHEMA_VERSION: u32 = 6;

// W3D faction vehicle families, including civilian tractors and dozers.
pub(crate) fn vehicle_stack(name: &str) -> bool {
    let bytes = name.trim().as_bytes();
    bytes.len() > 2 && b"ANUCG".contains(&bytes[0].to_ascii_uppercase())
        && bytes[1].eq_ignore_ascii_case(&b'V')
}

/// Allocate more horizontal detail to broad rock groups and vehicle parts.
pub(super) fn horizontal_limit(name: &str, res: u32) -> u32 {
    let bytes = name.trim().as_bytes();
    if bytes.len() >= 5 && bytes[..3].eq_ignore_ascii_case(b"PRG")
        && bytes[3..].iter().all(u8::is_ascii_digit)
    {
        res.saturating_mul(2).min(128)
    } else if vehicle_stack(name) {
        res.clamp(64, 128)
    } else {
        res.min(128)
    }
}

/// Alpha sentinel for opaque pixels that accept live team/house-color tinting.
pub const HOUSE_COLOR_ALPHA_TAG: u8 = 254;

/// Decoded RGBA8 source texture pixels for CPU sampling during slicing.
#[derive(Debug, Clone)]
pub struct DecodedRgbaTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl DecodedRgbaTexture {
    #[inline]
    pub fn sample_nearest(&self, uv: Vec2) -> [u8; 4] {
        if self.width == 0 || self.height == 0 || self.rgba.len() < 4 {
            return [255, 255, 255, 255];
        }
        // Keep exact u == 1.0 / v == 1.0 on the far texel instead of wrapping to 0.
        let wrap_coord = |c: f32| -> f32 {
            if !c.is_finite() {
                return 0.0;
            }
            if (0.0..=1.0).contains(&c) {
                c
            } else {
                c.rem_euclid(1.0)
            }
        };
        let u = wrap_coord(uv.x);
        let v = wrap_coord(uv.y);
        let x = ((u * self.width as f32).floor() as u32).min(self.width - 1);
        let y = ((v * self.height as f32).floor() as u32).min(self.height - 1);
        let offset = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        if offset + 4 <= self.rgba.len() {
            [
                self.rgba[offset],
                self.rgba[offset + 1],
                self.rgba[offset + 2],
                self.rgba[offset + 3],
            ]
        } else {
            [255, 255, 255, 255]
        }
    }
}

/// Resolved texture entry for a single W3D texture slot.
pub struct ResolvedFaceTexture<'a> {
    pub name: &'a str,
    pub pixels: &'a DecodedRgbaTexture,
    pub uses_house_color: bool,
}

/// Metadata stored alongside each cached 2D slice-strip PNG.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteStripMeta {
    pub version: u32,
    pub model_name: String,
    pub mesh_index: usize,
    pub mesh_name: String,
    pub slice_width: u32,
    pub slice_height: u32,
    pub slice_count: u32,
    /// Mesh-local AABB in Y-up render space (X/Z ground, +Y up).
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub max_res_setting: u32,
    pub max_slices_setting: u32,
    pub has_house_color: bool,
    pub solid_voxels: u32,
    /// World units per horizontal slice pixel (for proportional multi-model scaling).
    #[serde(default)]
    pub voxel_world_size: f32,
}

impl SpriteStripMeta {
    #[inline]
    pub fn strip_width(&self) -> u32 {
        self.slice_width.saturating_mul(self.slice_count)
    }

    #[inline]
    pub fn strip_height(&self) -> u32 {
        self.slice_height
    }
}

/// A complete 2D horizontal slice-strip image + its world-bounds metadata.
#[derive(Debug, Clone)]
pub struct SlicedSpriteStrip {
    pub meta: SpriteStripMeta,
    /// Row-major RGBA8 pixels of dimensions `(slice_width * slice_count) × slice_height`.
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy)]
struct SliceVertex {
    pos: Vec3,
    normal: Vec3,
    uv: Vec2,
    color: Vec4,
}

/// Choose crisp, proportional slice dimensions `(slice_w, slice_h, slice_count)`
/// from a Y-up local AABB.
pub fn compute_slice_grid(
    bounds_min: Vec3,
    bounds_max: Vec3,
    max_res: u32,
    max_slices: u32,
) -> (u32, u32, u32) {
    let extent = (bounds_max - bounds_min).max(Vec3::splat(1e-3));
    let max_res = max_res.clamp(12, 128);
    let max_slices = max_slices.clamp(4, 64);

    let max_xz = extent.x.max(extent.z).max(1e-3);
    let voxel_size = max_xz / (max_res as f32);

    let mut slice_w = ((extent.x / voxel_size).ceil() as u32).clamp(8, max_res);
    let mut slice_h = ((extent.z / voxel_size).ceil() as u32).clamp(8, max_res);
    if slice_w > 8 && slice_w % 2 != 0 && slice_w < max_res {
        slice_w += 1;
    }
    if slice_h > 8 && slice_h % 2 != 0 && slice_h < max_res {
        slice_h += 1;
    }

    let raw_slices = (extent.y / voxel_size).ceil() as u32;
    let slice_count = if extent.y < max_xz * 0.04 {
        raw_slices.clamp(2, 6)
    } else {
        raw_slices.clamp(8.min(max_slices), max_slices)
    };

    (slice_w, slice_h, slice_count)
}

#[inline]
pub(super) fn gameplay_to_render_axis() -> Mat4 {
    Mat4::from_cols(
        Vec4::new(1.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(0.0, 1.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 0.0, 1.0),
    )
}

/// True when the texture leaf name is a `ZHCA*` alpha-weighted house-color texture.
#[inline]
fn is_zhca_texture(tex_name: &str) -> bool {
    let leaf = tex_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(tex_name)
        .trim();
    leaf.len() >= 4 && leaf[..4].eq_ignore_ascii_case("ZHCA")
}

/// Check if a pixel in a `ZHC*` texture matches the Generals house-color livery mask.
///
/// - `ZHCA*`: C++ `remapAlphaTexture32Bit` uses `pixelAlpha = 255 - alpha` as the
///   house-color blend weight, so `alpha == 0` is fully house-colored. Every texel
///   with a strong weight (`alpha < 245`) is a house pixel; fully opaque `alpha`
///   245..=255 keeps the base art.
/// - `ZHCD*` / `ZHC*`: top-row 16-entry palette or bright neutral white/grey key.
///
/// Returns the matched palette index for top-row hits so the neutral stored
/// luminance can follow `HOUSE_COLOR_SCALE` shading like the C++ remap.
#[inline]
fn zhc_house_pixel_index(tex_name: &str, texel: [u8; 4], palette: &[[u8; 3]]) -> Option<Option<usize>> {
    if is_zhca_texture(tex_name) {
        return if texel[3] < 245 { Some(None) } else { None };
    }
    if !palette.is_empty() {
        let r = texel[0] as i32;
        let g = texel[1] as i32;
        let b = texel[2] as i32;
        // DXT compression jitter on the authored palette colors: the C++ match is
        // exact on lossless art, but decoded DXT rows drift a few steps per channel.
        for (index, p) in palette.iter().enumerate() {
            if (r - p[0] as i32).abs() <= 14
                && (g - p[1] as i32).abs() <= 14
                && (b - p[2] as i32).abs() <= 14
            {
                return Some(Some(index));
            }
        }
        return None;
    }
    let r = texel[0] as i32;
    let g = texel[1] as i32;
    let b = texel[2] as i32;
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    if max_c >= 190 && (max_c - min_c) <= 16 { Some(None) } else { None }
}

/// Extract the top-row 16-color ZHC palette if present (C++ `W3DAssetManager::Remap_Palette`).
///
/// The palette strip is authored, not heuristic: any `ZHC*` texture carries its
/// remap ramp in row 0 columns 0..16. Only uniform/blank rows (failed decodes or
/// placeholder art) are rejected.
fn extract_zhc_top_row_palette(tex: &DecodedRgbaTexture) -> Vec<[u8; 3]> {
    if tex.width < 16 || tex.height < 2 || tex.rgba.len() < 16 * 4 {
        return Vec::new();
    }
    let mut ramp = Vec::with_capacity(16);
    for x in 0..16usize {
        let off = x * 4;
        ramp.push([tex.rgba[off], tex.rgba[off + 1], tex.rgba[off + 2]]);
    }
    let uniform = ramp.iter().all(|rgb| *rgb == ramp[0]);
    if uniform {
        Vec::new()
    } else {
        ramp
    }
}

/// Returns `true` if a W3D sub-mesh is a non-structural FX, light, shadow, or
/// collision/bone helper that should not be sliced into opaque voxel geometry.
pub fn is_non_structural_helper_mesh(mesh_name: &str) -> bool {
    let leaf = mesh_name
        .rsplit('.')
        .next()
        .unwrap_or(mesh_name)
        .trim()
        .to_ascii_uppercase();
    if leaf.is_empty() {
        return false;
    }
    const HELPER_PREFIXES: &[&str] = &[
        "MIST",
        "TREADFX",
        "MUZZLEFX",
        "MUZZLEFLASH",
        "BLINKINGLIGHT",
        "LIGHT",
        "SHADOW",
        "FLASH",
        "GLOW",
        "SMOKE",
        "FIRE",
        "FX_",
        "FXBONE",
        "MODELPANEL",
        "BONE_",
        "DUMMY",
        "BOUNDINGBOX",
        "OBBOX",
        "OCCLUDE",
        "EMITTER",
        "DAZZLE",
        "CONTRAIL",
        "WAKE",
        "FOAM",
        "SPARK",
        "BEAM",
        "LASER",
        "FLAME",
    ];
    HELPER_PREFIXES
        .iter()
        .any(|prefix| leaf.starts_with(prefix))
}

/// Returns `true` if a mesh should stay on the standard 3D renderer (skinned infantry,
/// additive FX, camera-aligned billboards, or hidden helper meshes).
pub fn should_bypass_sprite_stack(mesh: &W3DMesh) -> bool {
    if mesh.vertices.is_empty() || mesh.indices.len() < 3 {
        return true;
    }
    // Skinned meshes (infantry) live in bone-local space and animate via HTree bones.
    if mesh.vertex_influences.is_some() {
        return true;
    }
    if is_non_structural_helper_mesh(&mesh.name) {
        return true;
    }
    if matches!(mesh.material.blend_mode, BlendMode::Additive) || mesh.material.opacity < 0.25 {
        return true;
    }
    if let Some(header) = mesh.header.as_ref() {
        // W3D_MESH_FLAG_HIDDEN (0x1000) or camera-aligned/oriented billboards (0x20000 / 0x60000).
        const W3D_FLAG_HIDDEN: u32 = 0x0000_1000;
        const W3D_GEOM_MASK: u32 = 0x000F_0000;
        const W3D_GEOM_CAMERA_ALIGNED: u32 = 0x0002_0000;
        const W3D_GEOM_SKIN: u32 = 0x0004_0000;
        const W3D_GEOM_CAMERA_ORIENTED: u32 = 0x0006_0000;
        let geom = header.attrs & W3D_GEOM_MASK;
        if (header.attrs & W3D_FLAG_HIDDEN) != 0
            || geom == W3D_GEOM_SKIN
            || geom == W3D_GEOM_CAMERA_ALIGNED
            || geom == W3D_GEOM_CAMERA_ORIENTED
        {
            return true;
        }
    }
    false
}

/// Resolve the best fallback diffuse texture name for a `W3DMesh`.
pub fn primary_diffuse_texture_name(mesh: &W3DMesh) -> Option<String> {
    if let Some(name) = mesh
        .material
        .stage0_mapping
        .texture_name
        .as_deref()
        .or(mesh.material.texture_name.as_deref())
    {
        let trimmed = name.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("none") {
            return Some(trimmed.to_owned());
        }
    }
    for pass_stages in &mesh.per_pass_stage_texture_names {
        for stage_names in pass_stages {
            for name in stage_names {
                let trimmed = name.trim();
                if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("none") {
                    return Some(trimmed.to_owned());
                }
            }
        }
    }
    for name in &mesh.texture_library {
        let trimmed = name.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("none") {
            return Some(trimmed.to_owned());
        }
    }
    None
}

/// Collect all unique pass-0 stage-0 texture names referenced by a `W3DMesh`.
pub fn referenced_stage0_texture_names(mesh: &W3DMesh, item_override: Option<&str>) -> Vec<String> {
    let mut names = Vec::new();
    let mut push_unique = |name: &str| {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
            return;
        }
        if !names
            .iter()
            .any(|n: &String| n.eq_ignore_ascii_case(trimmed))
        {
            names.push(trimmed.to_owned());
        }
    };

    if let Some(ov) = item_override {
        push_unique(ov);
    }
    if let Some(ids) = mesh
        .per_pass_stage_texture_ids
        .first()
        .and_then(|stages| stages.first())
    {
        for &id in ids {
            if let Some(name) = mesh.texture_name_from_library(id) {
                push_unique(name);
            }
        }
    }
    if let Some(stage_names) = mesh
        .per_pass_stage_texture_names
        .first()
        .and_then(|stages| stages.first())
    {
        for name in stage_names {
            push_unique(name);
        }
    }
    if let Some(primary) = primary_diffuse_texture_name(mesh) {
        push_unique(&primary);
    }
    names
}

#[inline]
fn resolve_face_texture_name<'a>(
    mesh: &'a W3DMesh,
    face_idx: usize,
    face_count: usize,
    fallback_name: Option<&'a str>,
) -> Option<&'a str> {
    if let Some(ids) = mesh
        .per_pass_stage_texture_ids
        .first()
        .and_then(|stages| stages.first())
    {
        let tex_id = if ids.len() == 1 {
            Some(ids[0])
        } else if ids.len() == face_count {
            ids.get(face_idx).copied()
        } else {
            ids.first().copied()
        };
        if let Some(id) = tex_id {
            if let Some(name) = mesh.texture_name_from_library(id) {
                return Some(name);
            }
        }
    }
    if let Some(names) = mesh
        .per_pass_stage_texture_names
        .first()
        .and_then(|stages| stages.first())
    {
        let name = if names.len() == 1 {
            names.first()
        } else if names.len() == face_count {
            names.get(face_idx)
        } else {
            names.first()
        };
        if let Some(n) = name.map(String::as_str) {
            if !n.trim().is_empty() && !n.eq_ignore_ascii_case("none") {
                return Some(n);
            }
        }
    }
    fallback_name
}

/// Fill only pixels enclosed on both axes. Find the column spans once per
/// slice so even a broad, hollow roof costs linear time in the atlas size.
fn solidify_slice_interiors(rgba: &mut [u8], slice_w: usize, slice_h: usize, slice_count: usize) {
    let stride = 4 * slice_w * slice_count;
    let mut columns = vec![(slice_h, 0); slice_w];
    for layer in 0..slice_count {
        columns.fill((slice_h, 0));
        let start = layer * slice_w * 4;
        for (y, row) in rgba.chunks_exact(stride).enumerate() {
            for (span, pixel) in columns.iter_mut().zip(row[start..].chunks_exact(4)) {
                if pixel[3] != 0 {
                    span.0 = span.0.min(y);
                    span.1 = y;
                }
            }
        }
        for (y, row) in rgba.chunks_exact_mut(stride).enumerate() {
            let line = &mut row[start..start + slice_w * 4];
            let mut pixels = line.chunks_exact(4);
            let Some(left) = pixels.position(|p| p[3] != 0) else { continue };
            let Some(last) = pixels.rposition(|p| p[3] != 0) else { continue };
            let right = left + 1 + last;
            let mut fill = [255; 4];
            for c in 0..3 {
                let sum = u16::from(line[4 * left + c]) + u16::from(line[4 * right + c]);
                fill[c] = ((sum / 2) * 3 / 4) as u8;
            }
            // Interior of a house-color surface is house-colored too: propagate
            // the tag sentinel from either enclosing edge instead of flattening
            // it to ordinary opaque.
            fill[3] = line[4 * left + 3].min(line[4 * right + 3]);
            for x in left + 1..right {
                let (lo, hi) = columns[x];
                if lo < y && y < hi && line[x * 4 + 3] == 0 {
                    line[x * 4..x * 4 + 4].copy_from_slice(&fill);
                }
            }
        }
    }
}

/// Slice a single `W3DMesh` into a watertight, multi-textured 2D horizontal slice strip.
///
/// `lookup_texture` resolves any texture name referenced by the mesh (supporting
/// per-face multi-texture W3D buildings like `ABBtCmdHQ_S`).
/// Returns `None` if the mesh has no valid structural triangles.
pub fn slice_w3d_mesh_with_textures<'a>(
    model_name: &str,
    mesh_index: usize,
    mesh: &W3DMesh,
    fallback_texture_name: Option<&str>,
    lookup_texture: &dyn Fn(&str) -> Option<&'a DecodedRgbaTexture>,
    max_res: u32,
    max_slices: u32,
) -> Option<SlicedSpriteStrip> {
    if should_bypass_sprite_stack(mesh) {
        return None;
    }

    let axis = if mesh.vertices_in_render_space {
        Mat4::IDENTITY
    } else {
        gameplay_to_render_axis()
    };
    let flip_winding = axis.determinant() < 0.0;

    let stage0_uvs = mesh.stage_texcoords.first();
    let stage0_face_uv_ids = mesh.per_stage_face_texcoord_ids.first();

    // Guard near-black explicit vertex colors (matches forward_materials.rs:210-230,
    // prevents pure-black strips on meshes like OBJECT17/OBJECT22).
    let use_vertex_colors = if mesh.has_explicit_vertex_colors && !mesh.vertices.is_empty() {
        let mut sum = Vec3::ZERO;
        for v in &mesh.vertices {
            sum += Vec3::new(v.color[0], v.color[1], v.color[2]);
        }
        let avg = sum / mesh.vertices.len() as f32;
        avg.x.max(avg.y).max(avg.z) > 0.05
    } else {
        false
    };

    let is_house_mesh = mesh_uses_house_color_vertex_material(&mesh.name);
    let has_any_texture = fallback_texture_name
        .and_then(|n| lookup_texture(n))
        .is_some()
        || mesh
            .texture_library
            .iter()
            .any(|n| lookup_texture(n).is_some());

    let mat_diffuse = Vec4::new(
        mesh.material.diffuse_color.x.clamp(0.0, 1.0),
        mesh.material.diffuse_color.y.clamp(0.0, 1.0),
        mesh.material.diffuse_color.z.clamp(0.0, 1.0),
        mesh.material.opacity.clamp(0.0, 1.0),
    );
    // For HOUSECOLOR* meshes, store neutral grayscale albedo so faction tinting in WGSL
    // doesn't get tinted by red/blue placeholder diffuse colors from W3D files.
    let effective_mat_rgb = if is_house_mesh {
        Vec3::ONE
    } else if !has_any_texture && mat_diffuse.x.max(mat_diffuse.y).max(mat_diffuse.z) <= 0.05 {
        Vec3::new(0.65, 0.68, 0.72)
    } else if has_any_texture && mat_diffuse.x.max(mat_diffuse.y).max(mat_diffuse.z) <= 0.05 {
        Vec3::ONE
    } else {
        mat_diffuse.truncate()
    };

    let mut bounds_min = Vec3::splat(f32::INFINITY);
    let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);
    let mut verts = Vec::with_capacity(mesh.vertices.len());
    let mut vert_valid = Vec::with_capacity(mesh.vertices.len());

    for (i, v) in mesh.vertices.iter().enumerate() {
        let pos = axis.transform_point3(Vec3::from_array(v.position));
        if !pos.is_finite() {
            vert_valid.push(false);
            verts.push(SliceVertex {
                pos: Vec3::ZERO,
                normal: Vec3::Y,
                uv: Vec2::ZERO,
                color: Vec4::ONE,
            });
            continue;
        }
        vert_valid.push(true);
        bounds_min = bounds_min.min(pos);
        bounds_max = bounds_max.max(pos);
        let normal = axis
            .transform_vector3(Vec3::from_array(v.normal))
            .normalize_or_zero();
        let uv = stage0_uvs
            .and_then(|layer| layer.get(i).copied())
            .map(Vec2::from_array)
            .unwrap_or_else(|| Vec2::from_array(v.uv));
        let vcol = if use_vertex_colors {
            Vec4::from_array(v.color).clamp(Vec4::ZERO, Vec4::ONE)
        } else {
            Vec4::ONE
        };
        verts.push(SliceVertex {
            pos,
            normal: if normal.length_squared() > 1e-6 {
                normal
            } else {
                Vec3::Y
            },
            uv,
            color: Vec4::new(
                vcol.x * effective_mat_rgb.x,
                vcol.y * effective_mat_rgb.y,
                vcol.z * effective_mat_rgb.z,
                vcol.w * mat_diffuse.w,
            ),
        });
    }

    if !bounds_min.is_finite() || !bounds_max.is_finite() {
        return None;
    }

    let mut extent = bounds_max - bounds_min;
    if extent.x < 1e-4 {
        bounds_min.x -= 0.05;
        bounds_max.x += 0.05;
        extent.x = 0.1;
    }
    if extent.y < 1e-4 {
        // Keep flat horizontal props grounded on slice 0 instead of pushing them up.
        bounds_max.y = bounds_min.y + 0.1;
        extent.y = 0.1;
    }
    if extent.z < 1e-4 {
        bounds_min.z -= 0.05;
        bounds_max.z += 0.05;
        extent.z = 0.1;
    }

    // Spend the full budget on large silhouettes, not every hub, fan
    // and antenna. Keep a detail floor for narrow moving parts.
    let limit = horizontal_limit(model_name, max_res);
    let span = extent.x.max(extent.z);
    let resolution = if limit > max_res {
        limit
    } else {
        ((span * 2.25).ceil() as u32).saturating_add(16).max(24).min(limit)
    };
    let (slice_w, slice_h, slice_count) =
        compute_slice_grid(bounds_min, bounds_max, resolution, max_slices);
    // A coplanar paint sheet can end up below its carrier's rounded
    // surface. Give horizontal livery half a texel of clearance, in the
    // same local space used by rendering and picking.
    if is_house_mesh && extent.y <= 0.101 {
        let clearance = (0.5 * span / slice_w.max(slice_h) as f32).min(0.45);
        bounds_min.y += clearance;
        bounds_max.y += clearance;
        for vertex in &mut verts {
            vertex.pos.y += clearance;
        }
    }
    let strip_w = slice_w as usize * slice_count as usize;
    let strip_h = slice_h as usize;

    let mut rgba = vec![0u8; strip_w * strip_h * 4];
    let mut score_buf = vec![-2.0f32; strip_w * strip_h];

    let mut tagged_house_color = false;
    let alpha_cutout_enabled =
        mesh.material.alpha_test_enabled || matches!(mesh.material.blend_mode, BlendMode::Alpha);
    let alpha_cutout_threshold = if alpha_cutout_enabled {
        mesh.material.alpha_reference.clamp(0.15, 0.75)
    } else {
        0.05
    };

    // Pre-cache ZHC palettes per texture name used in this mesh.
    let mut zhc_palettes: std::collections::HashMap<String, Vec<[u8; 3]>> =
        std::collections::HashMap::new();

    let inv_ex = 1.0 / extent.x;
    let inv_ey = 1.0 / extent.y;
    let inv_ez = 1.0 / extent.z;
    // Exact [0, slice_w] x [0, slice_h] pixel space (eliminates half-voxel shift!).
    let sw_f = slice_w as f32;
    let sh_f = slice_h as f32;
    let sc_f = slice_count as f32;

    let tri_count = mesh.indices.len() / 3;
    for face_idx in 0..tri_count {
        let i0 = mesh.indices[face_idx * 3] as usize;
        let i1 = mesh.indices[face_idx * 3 + 1] as usize;
        let i2 = mesh.indices[face_idx * 3 + 2] as usize;
        if i0 >= verts.len()
            || i1 >= verts.len()
            || i2 >= verts.len()
            || !vert_valid[i0]
            || !vert_valid[i1]
            || !vert_valid[i2]
        {
            continue;
        }

        let mut v0 = verts[i0];
        let mut v1 = if flip_winding { verts[i2] } else { verts[i1] };
        let mut v2 = if flip_winding { verts[i1] } else { verts[i2] };

        if let (Some(uv_layer), Some(face_ids)) = (stage0_uvs, stage0_face_uv_ids) {
            if let Some(fids) = face_ids.get(face_idx) {
                let (f0, f1, f2) = if flip_winding {
                    (fids[0], fids[2], fids[1])
                } else {
                    (fids[0], fids[1], fids[2])
                };
                if let Some(&u0) = uv_layer.get(f0 as usize) {
                    v0.uv = Vec2::from_array(u0);
                }
                if let Some(&u1) = uv_layer.get(f1 as usize) {
                    v1.uv = Vec2::from_array(u1);
                }
                if let Some(&u2) = uv_layer.get(f2 as usize) {
                    v2.uv = Vec2::from_array(u2);
                }
            }
        }

        let face_tex_name =
            resolve_face_texture_name(mesh, face_idx, tri_count, fallback_texture_name);
        let face_tex = face_tex_name.and_then(|n| lookup_texture(n));
        // Some composite buildings mark individual faces with HouseColor2.tga.
        let livery = is_house_mesh || face_tex_name.is_some_and(|name| {
            let leaf = name.rsplit(['/', '\\']).next().unwrap_or(name);
            mesh_uses_house_color_vertex_material(leaf.split('.').next().unwrap_or(leaf))
        });
        let face_is_zhc = face_tex_name.is_some_and(texture_uses_house_color_remap);
        if face_is_zhc {
            if let (Some(name), Some(tex)) = (face_tex_name, face_tex) {
                let key = name.to_ascii_lowercase();
                zhc_palettes
                    .entry(key)
                    .or_insert_with(|| extract_zhc_top_row_palette(tex));
            }
        }
        let zhc_pal: &[[u8; 3]] = if face_is_zhc {
            face_tex_name
                .and_then(|n| zhc_palettes.get(&n.to_ascii_lowercase()))
                .map(Vec::as_slice)
                .unwrap_or(&[])
        } else {
            &[]
        };

        let face_normal = (v1.pos - v0.pos).cross(v2.pos - v0.pos).normalize_or_zero();
        let blend_normal = |vn: Vec3| {
            if face_normal.length_squared() > 1e-6 {
                (vn + face_normal * 0.5).normalize_or_zero()
            } else {
                vn
            }
        };
        v0.normal = blend_normal(v0.normal);
        v1.normal = blend_normal(v1.normal);
        v2.normal = blend_normal(v2.normal);

        let mut write_voxel =
            |px: i32, py: i32, slice_idx: i32, uv: Vec2, normal: Vec3, color: Vec4| {
                if px < 0
                    || py < 0
                    || slice_idx < 0
                    || px >= slice_w as i32
                    || py >= slice_h as i32
                    || slice_idx >= slice_count as i32
                {
                    return;
                }
                let texel = face_tex
                    .map(|tex| tex.sample_nearest(uv))
                    .unwrap_or([255, 255, 255, 255]);
                let tex_alpha = (texel[3] as f32 / 255.0) * color.w;
                // `ZHCA*` alpha is a house-color blend weight, not transparency:
                // C++ forces remapped output opaque, so these texels never cut out.
                let zhca_face = face_tex_name.is_some_and(is_zhca_texture);
                if !zhca_face && tex_alpha < alpha_cutout_threshold {
                    return;
                }

                // Crisp directional top/side shading relief (vertical AO is applied once in WGSL).
                let top_light = 0.86 + 0.16 * normal.y.clamp(-0.6, 1.0);
                let zhc_match = if face_is_zhc {
                    face_tex_name.and_then(|n| zhc_house_pixel_index(n, texel, zhc_pal))
                } else {
                    None
                };
                // C++ only remaps when the texture carries the house-color
                // channel: livery meshes (HOUSECOLOR vertex material) or a
                // matched ZHC texel, never one without the other.
                let house_pixel = livery || zhc_match.is_some();
                let out_alpha = if house_pixel {
                    tagged_house_color = true;
                    HOUSE_COLOR_ALPHA_TAG
                } else {
                    255u8
                };

                let (r, g, b) = if house_pixel {
                    // Store neutral luminance so faction tint stays pure — the
                    // authored placeholder blue/green never reaches the slice.
                    let lum = if let Some(Some(pal_idx)) = zhc_match {
                        let scale = crate::graphics::render_item::HOUSE_COLOR_SCALE
                            .get(pal_idx)
                            .copied()
                            .unwrap_or(255) as f32
                            / 255.0;
                        (scale * 255.0 * top_light).clamp(80.0, 245.0) as u8
                    } else {
                        ((texel[0] as f32 * 0.299
                            + texel[1] as f32 * 0.587
                            + texel[2] as f32 * 0.114)
                            * top_light)
                            .clamp(80.0, 245.0) as u8
                    };
                    (lum, lum, lum)
                } else {
                    (
                        ((texel[0] as f32 * color.x * top_light).round()).clamp(0.0, 255.0) as u8,
                        ((texel[1] as f32 * color.y * top_light).round()).clamp(0.0, 255.0) as u8,
                        ((texel[2] as f32 * color.z * top_light).round()).clamp(0.0, 255.0) as u8,
                    )
                };

                let gx = (slice_idx as usize) * (slice_w as usize) + (px as usize);
                let gy = py as usize;
                let cell = gy * strip_w + gx;
                let priority = normal.y + tex_alpha * 0.5;
                if priority >= score_buf[cell] {
                    score_buf[cell] = priority;
                    let off = cell * 4;
                    rgba[off] = r;
                    rgba[off + 1] = g;
                    rgba[off + 2] = b;
                    rgba[off + 3] = out_alpha;
                }
            };

        // Pass 1: Horizontal XZ planar rasterization in exact [0, slice_w] x [0, slice_h].
        let x0 = (v0.pos.x - bounds_min.x) * inv_ex * sw_f;
        let z0 = (v0.pos.z - bounds_min.z) * inv_ez * sh_f;
        let x1 = (v1.pos.x - bounds_min.x) * inv_ex * sw_f;
        let z1 = (v1.pos.z - bounds_min.z) * inv_ez * sh_f;
        let x2 = (v2.pos.x - bounds_min.x) * inv_ex * sw_f;
        let z2 = (v2.pos.z - bounds_min.z) * inv_ez * sh_f;

        let area = (x1 - x0) * (z2 - z0) - (x2 - x0) * (z1 - z0);
        if area.abs() > 1e-4 {
            let inv_area = 1.0 / area;
            let min_px = (x0.min(x1).min(x2).floor() as i32).clamp(0, slice_w as i32 - 1);
            let max_px = (x0.max(x1).max(x2).floor() as i32).clamp(0, slice_w as i32 - 1);
            let min_py = (z0.min(z1).min(z2).floor() as i32).clamp(0, slice_h as i32 - 1);
            let max_py = (z0.max(z1).max(z2).floor() as i32).clamp(0, slice_h as i32 - 1);
            // Tiny pixel-space tolerance (~0.08 px) avoids bloated triangle skirts.
            let edge_eps = -0.08 / area.abs().sqrt().max(1.0);

            for py in min_py..=max_py {
                let pz = py as f32 + 0.5;
                for px in min_px..=max_px {
                    let rx = px as f32 + 0.5;
                    let w0 = ((x1 - rx) * (z2 - pz) - (x2 - rx) * (z1 - pz)) * inv_area;
                    let w1 = ((x2 - rx) * (z0 - pz) - (x0 - rx) * (z2 - pz)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= edge_eps && w1 >= edge_eps && w2 >= edge_eps {
                        // Clamp weights to [0, 1] and renormalize so UVs never extrapolate outside face.
                        let cw0 = w0.clamp(0.0, 1.0);
                        let cw1 = w1.clamp(0.0, 1.0);
                        let cw2 = w2.clamp(0.0, 1.0);
                        let wsum = (cw0 + cw1 + cw2).max(1e-6);
                        let bw0 = cw0 / wsum;
                        let bw1 = cw1 / wsum;
                        let bw2 = cw2 / wsum;

                        let y = v0.pos.y * bw0 + v1.pos.y * bw1 + v2.pos.y * bw2;
                        let slice_f = ((y - bounds_min.y) * inv_ey * sc_f).clamp(0.0, sc_f - 0.001);
                        let s_idx = slice_f as i32;
                        let uv = v0.uv * bw0 + v1.uv * bw1 + v2.uv * bw2;
                        let normal = (v0.normal * bw0 + v1.normal * bw1 + v2.normal * bw2)
                            .normalize_or_zero();
                        let col = v0.color * bw0 + v1.color * bw1 + v2.color * bw2;
                        write_voxel(px, py, s_idx, uv, normal, col);
                    }
                }
            }
        }

        // Pass 2: Horizontal slice-plane intersection for EVERY slice intersecting
        // the triangle's Y span. Guarantees watertight vertical walls & barrels.
        let tri_y_min = v0.pos.y.min(v1.pos.y).min(v2.pos.y);
        let tri_y_max = v0.pos.y.max(v1.pos.y).max(v2.pos.y);
        let s_min = (((tri_y_min - bounds_min.y) * inv_ey * sc_f).floor() as i32)
            .clamp(0, slice_count as i32 - 1);
        let s_max = (((tri_y_max - bounds_min.y) * inv_ey * sc_f).floor() as i32)
            .clamp(0, slice_count as i32 - 1);

        let edges = [(v0, v1), (v1, v2), (v2, v0)];
        for s_idx in s_min..=s_max {
            let slice_y = bounds_min.y + ((s_idx as f32 + 0.5) / sc_f) * extent.y;
            let mut hits = [v0; 3];
            let mut hit_count = 0usize;

            for (a, b) in edges {
                let da = a.pos.y - slice_y;
                let db = b.pos.y - slice_y;
                if (da <= 0.0 && db >= 0.0) || (da >= 0.0 && db <= 0.0) {
                    let denom = b.pos.y - a.pos.y;
                    let t = if denom.abs() > 1e-6 {
                        ((slice_y - a.pos.y) / denom).clamp(0.0, 1.0)
                    } else {
                        0.5
                    };
                    if hit_count < 3 {
                        hits[hit_count] = SliceVertex {
                            pos: a.pos.lerp(b.pos, t),
                            normal: a.normal.lerp(b.normal, t).normalize_or_zero(),
                            uv: a.uv.lerp(b.uv, t),
                            color: a.color.lerp(b.color, t),
                        };
                        hit_count += 1;
                    }
                }
            }

            if hit_count >= 2 {
                let (a, b) = if hit_count == 3 {
                    let d01 = hits[0].pos.distance_squared(hits[1].pos);
                    let d12 = hits[1].pos.distance_squared(hits[2].pos);
                    let d02 = hits[0].pos.distance_squared(hits[2].pos);
                    if d01 >= d12 && d01 >= d02 {
                        (hits[0], hits[1])
                    } else if d12 >= d02 {
                        (hits[1], hits[2])
                    } else {
                        (hits[0], hits[2])
                    }
                } else {
                    (hits[0], hits[1])
                };
                let ax = (a.pos.x - bounds_min.x) * inv_ex * sw_f;
                let az = (a.pos.z - bounds_min.z) * inv_ez * sh_f;
                let bx = (b.pos.x - bounds_min.x) * inv_ex * sw_f;
                let bz = (b.pos.z - bounds_min.z) * inv_ez * sh_f;

                let steps = ((bx - ax).abs().max((bz - az).abs()).ceil() as u32).max(1);
                for step in 0..=steps {
                    let t = step as f32 / steps as f32;
                    let px = ((ax + (bx - ax) * t).floor() as i32).clamp(0, slice_w as i32 - 1);
                    let py = ((az + (bz - az) * t).floor() as i32).clamp(0, slice_h as i32 - 1);
                    let uv = a.uv.lerp(b.uv, t);
                    let normal = a.normal.lerp(b.normal, t).normalize_or_zero();
                    let col = a.color.lerp(b.color, t);
                    write_voxel(px, py, s_idx, uv, normal, col);
                }
            } else if hit_count == 1 {
                let a = hits[0];
                let px = (((a.pos.x - bounds_min.x) * inv_ex * sw_f).floor() as i32)
                    .clamp(0, slice_w as i32 - 1);
                let py = (((a.pos.z - bounds_min.z) * inv_ez * sh_f).floor() as i32)
                    .clamp(0, slice_h as i32 - 1);
                write_voxel(px, py, s_idx, a.uv, a.normal, a.color);
            }
        }
    }

    // A perforated sheet (wire mesh, railings, lattice) has no volume.
    // Filling between its strands turns a fence into a solid wall. Keep
    // sparse cutouts hollow when reslicing them from the side.
    let volume = slice_w * slice_h * slice_count;
    let sparse = alpha_cutout_enabled && tri_count <= 64
        && rgba.chunks_exact(4).filter(|p| p[3] != 0).count() * 20 < volume as usize;
    if !sparse {
        solidify_slice_interiors(&mut rgba, slice_w as usize, slice_h as usize, slice_count as usize);
    }

    let solid_voxels = rgba.chunks_exact(4).filter(|px| px[3] > 0).count() as u32;
    if solid_voxels == 0 {
        return None;
    }

    let voxel_world_size = extent.x.max(extent.z) / (slice_w.max(slice_h) as f32);

    Some(SlicedSpriteStrip {
        meta: SpriteStripMeta {
            version: SLICE_CACHE_SCHEMA_VERSION,
            model_name: model_name.to_owned(),
            mesh_index,
            mesh_name: mesh.name.clone(),
            slice_width: slice_w,
            slice_height: slice_h,
            slice_count,
            bounds_min: bounds_min.to_array(),
            bounds_max: bounds_max.to_array(),
            max_res_setting: max_res,
            max_slices_setting: max_slices,
            has_house_color: tagged_house_color,
            solid_voxels,
            voxel_world_size,
        },
        rgba,
    })
}

/// Convenience single-texture wrapper used by unit tests and simple meshes.
pub fn slice_w3d_mesh(
    model_name: &str,
    mesh_index: usize,
    mesh: &W3DMesh,
    texture: Option<&DecodedRgbaTexture>,
    texture_name: Option<&str>,
    max_res: u32,
    max_slices: u32,
) -> Option<SlicedSpriteStrip> {
    let lookup = |_name: &str| texture;
    slice_w3d_mesh_with_textures(
        model_name,
        mesh_index,
        mesh,
        texture_name,
        &lookup,
        max_res,
        max_slices,
    )
}
