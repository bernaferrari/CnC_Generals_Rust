//! Watertight 3D `W3DMesh` → 2D horizontal slice-strip voxelizer.
//!
//! Produces horizontal strips of top-down RGBA8 slices (`z = 0` ground on the
//! left, `z = slice_count - 1` roof on the right) compatible with
//! `danielwh2/sprite-stacking` (`scripts/viewer.html`) and our instanced WGPU
//! sprite-stack pass.
//!
//! Coordinate convention:
//! - Source meshes are normalized into Generals render space (**X/Z ground
//!   plane, +Y up**) using the exact same axis matrix as `ForwardPass`.
//! - Each slice `s` corresponds to a horizontal slab along `+Y` from
//!   `bounds_min.y` (ground) to `bounds_max.y` (roof).
//! - Within each `slice_width × slice_height` tile, `px` maps `bounds_min.x..bounds_max.x`
//!   and `py` maps `bounds_min.z..bounds_max.z`.
//! - Alpha channel convention:
//!   - `0`   = empty voxel (discarded)
//!   - `255` = normal opaque voxel
//!   - `254` = opaque voxel tagged for runtime faction house-color recoloring
//!     (visually identical to `255` in Chrome / `viewer.html`, and recognized
//!     by our WGSL fragment shader so one cached PNG works for every player!).

use crate::assets::models::W3DMesh;
use crate::graphics::render_item::{
    mesh_uses_house_color_vertex_material, texture_uses_house_color_remap,
};
use glam::{Mat4, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

/// Current disk cache schema version. Increment whenever slicing layout changes.
pub const SLICE_CACHE_SCHEMA_VERSION: u32 = 2;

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
        let u = uv.x.rem_euclid(1.0);
        let v = uv.y.rem_euclid(1.0);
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
    // Keep uniform world units per voxel across X, Y, Z so proportions stay exact.
    let voxel_size = max_xz / (max_res as f32);

    let mut slice_w = ((extent.x / voxel_size).ceil() as u32).clamp(8, max_res);
    let mut slice_h = ((extent.z / voxel_size).ceil() as u32).clamp(8, max_res);
    // Prefer even dimensions so symmetric rotation pivots align cleanly.
    if slice_w > 8 && slice_w % 2 != 0 && slice_w < max_res {
        slice_w += 1;
    }
    if slice_h > 8 && slice_h % 2 != 0 && slice_h < max_res {
        slice_h += 1;
    }

    // Map height proportionally, with a sensible floor for flat props/roads.
    let raw_slices = (extent.y / voxel_size).ceil() as u32;
    let slice_count = if extent.y < max_xz * 0.04 {
        raw_slices.clamp(2, 6)
    } else {
        raw_slices.clamp(6, max_slices)
    };

    (slice_w, slice_h, slice_count)
}

#[inline]
fn gameplay_to_render_axis() -> Mat4 {
    Mat4::from_cols(
        Vec4::new(1.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(0.0, 1.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 0.0, 1.0),
    )
}

/// Detect whether a pixel in a `ZHC*` texture belongs to the house-color livery mask.
///
/// Generals `ZHC` textures paint house-color panels as bright near-grayscale or
/// saturated cyan/blue-key regions depending on faction sheet; when the whole
/// mesh is named `HOUSECOLOR*`, every opaque pixel is tinted.
#[inline]
fn is_zhc_house_pixel(tex_rgb: [u8; 3]) -> bool {
    let r = tex_rgb[0] as i32;
    let g = tex_rgb[1] as i32;
    let b = tex_rgb[2] as i32;
    // Standard Generals ZHC bright neutral/white mask panels (high luminance, low chroma).
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    max_c >= 180 && (max_c - min_c) <= 18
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

/// Resolve the best diffuse texture name for a `W3DMesh`.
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

/// Slice a single `W3DMesh` into a watertight 2D horizontal slice-strip image.
///
/// Returns `None` if the mesh has no valid finite triangles.
pub fn slice_w3d_mesh(
    model_name: &str,
    mesh_index: usize,
    mesh: &W3DMesh,
    texture: Option<&DecodedRgbaTexture>,
    texture_name: Option<&str>,
    max_res: u32,
    max_slices: u32,
) -> Option<SlicedSpriteStrip> {
    if mesh.vertices.is_empty() || mesh.indices.len() < 3 {
        return None;
    }
    if is_non_structural_helper_mesh(&mesh.name) {
        return None;
    }
    if matches!(mesh.material.blend_mode, crate::assets::models::BlendMode::Additive)
        || mesh.material.opacity < 0.25
    {
        return None;
    }

    let axis = if mesh.vertices_in_render_space {
        Mat4::IDENTITY
    } else {
        gameplay_to_render_axis()
    };

    let stage0_uvs = mesh.stage_texcoords.first();
    let stage0_face_uv_ids = mesh.per_stage_face_texcoord_ids.first();

    // Transform vertices into Y-up render space and measure exact local AABB.
    let mut bounds_min = Vec3::splat(f32::INFINITY);
    let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);
    let mut verts = Vec::with_capacity(mesh.vertices.len());

    let mat_diffuse = Vec4::new(
        mesh.material.diffuse_color.x.clamp(0.0, 1.0),
        mesh.material.diffuse_color.y.clamp(0.0, 1.0),
        mesh.material.diffuse_color.z.clamp(0.0, 1.0),
        mesh.material.opacity.clamp(0.0, 1.0),
    );
    // Avoid pitch-black fallback when an untextured material defaults to near-zero diffuse.
    let effective_mat_rgb = if texture.is_none()
        && mat_diffuse.x.max(mat_diffuse.y).max(mat_diffuse.z) <= 0.05
    {
        Vec3::new(0.65, 0.68, 0.72)
    } else if texture.is_some()
        && mat_diffuse.x.max(mat_diffuse.y).max(mat_diffuse.z) <= 0.05
    {
        Vec3::ONE
    } else {
        mat_diffuse.truncate()
    };

    for (i, v) in mesh.vertices.iter().enumerate() {
        let pos = axis.transform_point3(Vec3::from_array(v.position));
        if !pos.is_finite() {
            verts.push(SliceVertex {
                pos: Vec3::ZERO,
                normal: Vec3::Y,
                uv: Vec2::ZERO,
                color: Vec4::ONE,
            });
            continue;
        }
        bounds_min = bounds_min.min(pos);
        bounds_max = bounds_max.max(pos);
        let normal = axis
            .transform_vector3(Vec3::from_array(v.normal))
            .normalize_or_zero();
        let uv = stage0_uvs
            .and_then(|layer| layer.get(i).copied())
            .map(Vec2::from_array)
            .unwrap_or_else(|| Vec2::from_array(v.uv));
        let vcol = if mesh.has_explicit_vertex_colors {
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

    // Pad degenerate flat axes slightly so division by extent is always safe.
    let mut extent = bounds_max - bounds_min;
    if extent.x < 1e-4 {
        bounds_min.x -= 0.05;
        bounds_max.x += 0.05;
        extent.x = 0.1;
    }
    if extent.y < 1e-4 {
        bounds_min.y -= 0.05;
        bounds_max.y += 0.05;
        extent.y = 0.1;
    }
    if extent.z < 1e-4 {
        bounds_min.z -= 0.05;
        bounds_max.z += 0.05;
        extent.z = 0.1;
    }

    let (slice_w, slice_h, slice_count) =
        compute_slice_grid(bounds_min, bounds_max, max_res, max_slices);
    let strip_w = slice_w as usize * slice_count as usize;
    let strip_h = slice_h as usize;

    let mut rgba = vec![0u8; strip_w * strip_h * 4];
    // Per-voxel priority weight: prefer upward-facing / higher-alpha surface pixels
    // when multiple triangles touch the same voxel cell.
    let mut score_buf = vec![-2.0f32; strip_w * strip_h];

    let is_house_mesh = mesh_uses_house_color_vertex_material(&mesh.name);
    let is_zhc_texture = texture_name.is_some_and(texture_uses_house_color_remap);
    let mut tagged_house_color = false;

    let inv_ex = 1.0 / extent.x;
    let inv_ey = 1.0 / extent.y;
    let inv_ez = 1.0 / extent.z;
    let sw_f = (slice_w - 1) as f32;
    let sh_f = (slice_h - 1) as f32;
    let sc_f = slice_count as f32;

    let mut write_voxel = |px: i32,
                           py: i32,
                           slice_idx: i32,
                           uv: Vec2,
                           normal: Vec3,
                           color: Vec4| {
        if px < 0
            || py < 0
            || slice_idx < 0
            || px >= slice_w as i32
            || py >= slice_h as i32
            || slice_idx >= slice_count as i32
        {
            return;
        }
        let texel = texture
            .map(|tex| tex.sample_nearest(uv))
            .unwrap_or([255, 255, 255, 255]);
        let tex_alpha = (texel[3] as f32 / 255.0) * color.w;
        if tex_alpha < 0.35 {
            return;
        }

        let height_frac = if slice_count > 1 {
            slice_idx as f32 / (slice_count - 1) as f32
        } else {
            1.0
        };
        // Crisp sprite-stack lighting relief: subtle vertical AO + normal top-light.
        let ao = 0.80 + 0.20 * height_frac;
        let top_light = 0.84 + 0.16 * normal.y.clamp(-0.6, 1.0);
        let shade = ao * top_light;

        let house_pixel = is_house_mesh || (is_zhc_texture && is_zhc_house_pixel([texel[0], texel[1], texel[2]]));
        let out_alpha = if house_pixel {
            tagged_house_color = true;
            HOUSE_COLOR_ALPHA_TAG
        } else {
            255u8
        };

        let r = ((texel[0] as f32 * color.x * shade).round()).clamp(0.0, 255.0) as u8;
        let g = ((texel[1] as f32 * color.y * shade).round()).clamp(0.0, 255.0) as u8;
        let b = ((texel[2] as f32 * color.z * shade).round()).clamp(0.0, 255.0) as u8;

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

    let tri_count = mesh.indices.len() / 3;
    for face_idx in 0..tri_count {
        let i0 = mesh.indices[face_idx * 3] as usize;
        let i1 = mesh.indices[face_idx * 3 + 1] as usize;
        let i2 = mesh.indices[face_idx * 3 + 2] as usize;
        if i0 >= verts.len() || i1 >= verts.len() || i2 >= verts.len() {
            continue;
        }

        let mut v0 = verts[i0];
        let mut v1 = verts[i1];
        let mut v2 = verts[i2];

        // Respect per-face UV indices when present.
        if let (Some(uv_layer), Some(face_ids)) = (stage0_uvs, stage0_face_uv_ids) {
            if let Some(fids) = face_ids.get(face_idx) {
                if let Some(&u0) = uv_layer.get(fids[0] as usize) {
                    v0.uv = Vec2::from_array(u0);
                }
                if let Some(&u1) = uv_layer.get(fids[1] as usize) {
                    v1.uv = Vec2::from_array(u1);
                }
                if let Some(&u2) = uv_layer.get(fids[2] as usize) {
                    v2.uv = Vec2::from_array(u2);
                }
            }
        }

        let face_normal = (v1.pos - v0.pos).cross(v2.pos - v0.pos).normalize_or_zero();
        let n0 = if face_normal.length_squared() > 1e-6 {
            (v0.normal + face_normal * 0.5).normalize_or_zero()
        } else {
            v0.normal
        };
        let n1 = if face_normal.length_squared() > 1e-6 {
            (v1.normal + face_normal * 0.5).normalize_or_zero()
        } else {
            v1.normal
        };
        let n2 = if face_normal.length_squared() > 1e-6 {
            (v2.normal + face_normal * 0.5).normalize_or_zero()
        } else {
            v2.normal
        };
        v0.normal = n0;
        v1.normal = n1;
        v2.normal = n2;

        // Pass 1: Horizontal XZ planar rasterization (fills roofs, hoods, slopes, hulls).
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
            let max_px = (x0.max(x1).max(x2).ceil() as i32).clamp(0, slice_w as i32 - 1);
            let min_py = (z0.min(z1).min(z2).floor() as i32).clamp(0, slice_h as i32 - 1);
            let max_py = (z0.max(z1).max(z2).ceil() as i32).clamp(0, slice_h as i32 - 1);

            for py in min_py..=max_py {
                let pz = py as f32 + 0.5;
                for px in min_px..=max_px {
                    let rx = px as f32 + 0.5;
                    let w0 = ((x1 - rx) * (z2 - pz) - (x2 - rx) * (z1 - pz)) * inv_area;
                    let w1 = ((x2 - rx) * (z0 - pz) - (x0 - rx) * (z2 - pz)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    // Small negative tolerance catches triangle edges without gaps.
                    if w0 >= -0.02 && w1 >= -0.02 && w2 >= -0.02 {
                        let y = v0.pos.y * w0 + v1.pos.y * w1 + v2.pos.y * w2;
                        let slice_f = ((y - bounds_min.y) * inv_ey * sc_f).clamp(0.0, sc_f - 0.001);
                        let s_idx = slice_f as i32;
                        let uv = v0.uv * w0 + v1.uv * w1 + v2.uv * w2;
                        let normal = (v0.normal * w0 + v1.normal * w1 + v2.normal * w2)
                            .normalize_or_zero();
                        let col = v0.color * w0 + v1.color * w1 + v2.color * w2;
                        write_voxel(px, py, s_idx, uv, normal, col);
                    }
                }
            }
        }

        // Pass 2: Horizontal slice-plane intersection for EVERY slice intersecting
        // the triangle's Y span. Guarantees vertical walls, turrets, tank sides,
        // and thin barrels are 100% solid and watertight with zero gaps!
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
                // When a triangle vertex touches slice_y, two edges report that same vertex.
                // Pick the farthest-apart pair so the wall segment never collapses to a point.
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
                    let px = (ax + (bx - ax) * t).round() as i32;
                    let py = (az + (bz - az) * t).round() as i32;
                    let uv = a.uv.lerp(b.uv, t);
                    let normal = a.normal.lerp(b.normal, t).normalize_or_zero();
                    let col = a.color.lerp(b.color, t);
                    write_voxel(px, py, s_idx, uv, normal, col);
                }
            } else if hit_count == 1 {
                let a = hits[0];
                let px = ((a.pos.x - bounds_min.x) * inv_ex * sw_f).round() as i32;
                let py = ((a.pos.z - bounds_min.z) * inv_ez * sh_f).round() as i32;
                write_voxel(px, py, s_idx, a.uv, a.normal, a.color);
            }
        }
    }

    let solid_voxels = rgba
        .chunks_exact(4)
        .filter(|px| px[3] > 0)
        .count() as u32;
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
