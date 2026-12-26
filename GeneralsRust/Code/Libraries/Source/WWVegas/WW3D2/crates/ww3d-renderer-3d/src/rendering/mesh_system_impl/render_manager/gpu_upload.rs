//! GPU preparation, buffer upload, fallback textures, and pass-texture caching
//! for [`MeshRenderManager`].

use super::MeshRenderManager;
use crate::material_system::MaterialPassClass;
use crate::rendering::mesh_system::{
    MeshModelClass, compute_pass_index_ranges,
};
use crate::texture_system::TextureClass;
use glam::{Vec3, Vec4};
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use wgpu::{
    Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureViewDescriptor, TextureViewDimension,
};
use ww3d_core::errors::W3DResult as W3dResult;

/// C++ `MissingTexture::_Init` (`missingtexture.cpp:74`): an unresolvable
/// texture binds `0x7FFF00FF` (A8R8G8B8) — opaque magenta — never white.
pub(crate) const MISSING_TEXTURE_PIXEL: [u8; 4] = [255, 0, 255, 255];

#[derive(Clone)]
pub struct PreparedMeshModel {
    pub(super) rounded_stone: Option<Arc<PreparedMeshModel>>,
    pub(super) stone_mask: u32,
    /// Immutable vertices followed by packed triangle indices. Both
    /// streams have one lifetime, one upload and one binding identity.
    pub(super) geometry: Arc<wgpu::Buffer>,
    pub(super) vertex_bytes: u64,
    pub(super) index_format: wgpu::IndexFormat,
    pub(super) vertex_count: u32,
    pub(super) index_count: u32,
    pub(super) distant_range: Option<(u32, u32)>,
    pub(super) material_passes: Vec<MaterialPassClass>,
    pub(super) is_skinned: bool,
    pub(super) single_bone: bool,
    /// Both detail ranges retain the original indexing. Extra passes
    /// still use the full vertex stream.
    pub(super) field_vertices: Option<Arc<wgpu::Buffer>>,
    pub(super) source_revision: u64,
    /// Index ranges for each material pass `(start_index, index_count)`.
    pub(super) pass_index_ranges: Vec<(u32, u32)>,
    /// Model-space positions and indices in the same order as the GPU
    /// streams: the CPU geometry the sorting renderer's
    /// per-triangle depth sort reads (C++ sorting vertex/index buffers).
    pub(super) positions: Arc<[Vec3]>,
    pub(super) influences: Arc<[([u32; 4], [f32; 4])]>,
    pub(super) indices: Arc<[u32]>,
    pub(super) bounds: MeshBounds,
}

/// Keep only the bones that actually affect vertices in this mesh. A bind
/// sphere expanded by a constant cannot cover scripted poses or death clips.
#[derive(Clone)]
pub(super) enum MeshBounds {
    Rigid([f32; 4]),
    Skin(Arc<[BoneBounds]>),
    Unbounded,
}

pub(super) struct BoneBounds {
    index: usize,
    center: Vec3,
    half_size: Vec3,
}

impl MeshBounds {
    fn new(positions: &[Vec3], influences: &[([u32; 4], [f32; 4])]) -> Self {
        if influences.is_empty() {
            return Self::Rigid(bounding_sphere(positions));
        }
        if positions.len() != influences.len() {
            return Self::Unbounded;
        }
        // Match skinned.wgsl. Only positive weights contribute and indirect
        // palettes have at most 256 matrices. The last bone is also the
        // shader's fallback for an out-of-range index.
        let mut boxes = Vec::new();
        for (&point, (ids, weights)) in positions.iter().zip(influences) {
            if !point.is_finite() || !weights.iter().all(|w| w.is_finite())
                || !weights.iter().any(|w| *w > 0.)
            {
                return Self::Unbounded;
            }
            for (&id, &weight) in ids.iter().zip(weights) {
                if weight <= 0. { continue; }
                let index = id.min(255) as usize;
                if index >= boxes.len() {
                    boxes.resize(index + 1, (Vec3::INFINITY, Vec3::NEG_INFINITY));
                }
                let (lo, hi) = &mut boxes[index];
                *lo = lo.min(point);
                *hi = hi.max(point);
            }
        }
        Self::Skin(boxes.into_iter().enumerate().filter_map(|(index, (lo, hi))| {
            lo.is_finite().then(|| BoneBounds {
                index,
                center: (lo + hi) * 0.5,
                half_size: (hi - lo) * 0.5,
            })
        }).collect())
    }

    /// Called once per distinct palette in a draw run. A weighted vertex
    /// lies inside the union's convex hull, so this also covers blended joints.
    pub(super) fn sphere(&self, pose: &[glam::Mat4]) -> [f32; 4] {
        let bones = match self {
            Self::Rigid(sphere) => return *sphere,
            Self::Skin(bones) if !pose.is_empty() => bones,
            _ => return [0.; 4],
        };
        // Keep whole matrix columns in SIMD registers through the
        // union. Only the final sphere needs three-component vectors.
        let mut lo = Vec4::INFINITY;
        let mut hi = Vec4::NEG_INFINITY;
        for bone in bones.iter() {
            let m = &pose[bone.index.min(pose.len() - 1)];
            if !m.is_finite() || m.row(3) != Vec4::W {
                return [0.; 4];
            }
            let p = *m * bone.center.extend(1.);
            let r = m.x_axis.abs() * bone.half_size.x
                + m.y_axis.abs() * bone.half_size.y
                + m.z_axis.abs() * bone.half_size.z;
            lo = lo.min(p - r);
            hi = hi.max(p + r);
        }
        let (lo, hi) = (lo.truncate(), hi.truncate());
        let center = (lo + hi) * 0.5;
        let radius = (hi - lo).length() * 0.5;
        if !center.is_finite() || !radius.is_finite() {
            return [0.; 4];
        }
        // Allow for differences in fused matrix operations on the GPU.
        let margin = 16. * f32::EPSILON * (1. + center.abs().max_element() + radius);
        center.extend(radius + margin).to_array()
    }
}

#[cfg(test)]
mod bounds_tests {
    use super::*;
    use glam::Mat4;

    #[test]
    fn weighted_limbs_and_clamped_indices_stay_inside_the_animated_sphere() {
        let points = [Vec3::X, Vec3::Y, -Vec3::X, -Vec3::Z];
        let joints = [
            ([0, 0, 0, 0], [1., 0., 0., 0.]),
            ([0, 1, 0, 0], [0.25, 0.75, 0., 0.]),
            ([1, 0, 0, 0], [1., 0., 0., 0.]),
            ([u32::MAX, 0, 0, 0], [1., 0., 0., 0.]),
        ];
        let bounds = MeshBounds::new(&points, &joints);
        for angle in [-1.4_f32, 0., 0.2, 2.3] {
            let pose = [
                Mat4::from_translation(Vec3::X * 64.) * Mat4::from_rotation_z(angle),
                Mat4::from_rotation_y(angle) * Mat4::from_scale(Vec3::new(-2., 4., 0.5)),
            ];
            let sphere = Vec4::from_array(bounds.sphere(&pose));
            assert!(sphere.w > 30. && sphere.w < 40.);
            for (&point, (ids, weights)) in points.iter().zip(&joints) {
                let mut skinned = Vec3::ZERO;
                for (&id, &weight) in ids.iter().zip(weights) {
                    skinned += pose[id.min(1) as usize].transform_point3(point) * weight;
                }
                assert!(sphere.truncate().distance(skinned) <= sphere.w);
            }
        }
    }

    #[test]
    fn malformed_poses_disable_rejection_and_unused_bones_do_not_expand_bounds() {
        let points = [-Vec3::X, Vec3::X];
        let bounds = MeshBounds::new(&points, &[([1, 0, 0, 0], [1., 0., 0., 0.]); 2]);
        let pose = [Mat4::NAN, Mat4::from_translation(Vec3::Y * 50.)];
        let s = Vec4::from_array(bounds.sphere(&pose));
        assert_eq!(s.truncate(), Vec3::Y * 50.);
        assert!((1.0..1.001).contains(&s.w));
        assert_eq!(bounds.sphere(&[])[3], 0.);
        assert_eq!(bounds.sphere(&[Mat4::NAN])[3], 0.);
        assert_eq!(bounds.sphere(&[Mat4::ZERO])[3], 0.);
        let bad = MeshBounds::new(&points, &[([0; 4], [0.; 4]); 2]);
        assert_eq!(bad.sphere(&[Mat4::IDENTITY])[3], 0.);
    }
}

fn bounding_sphere(positions: &[Vec3]) -> [f32; 4] {
    if positions.is_empty() {
        return [0.0, 0.0, 0.0, -1.0];
    }
    let mut center = Vec3::ZERO;
    for p in positions {
        center += *p;
    }
    center /= positions.len() as f32;
    let mut radius = 0.0f32;
    for p in positions {
        radius = radius.max((*p - center).length());
    }
    [center.x, center.y, center.z, radius]
}

pub(super) struct MeshFallbackTextures {
    _texture_2d: Arc<wgpu::Texture>,
    pub(super) view_2d: Arc<wgpu::TextureView>,
    _texture_cube: Arc<wgpu::Texture>,
    pub(super) view_cube: Arc<wgpu::TextureView>,
}

/// Flatten only the triangles owned by each material batch. The source face
/// IDs remain in `MeshModelClass`; sorting the GPU index stream by material
/// gives WGPU a contiguous draw range without changing source geometry or
/// vertex identities (important for animation and collision).
pub(in crate::rendering::mesh_system) fn material_batch_index_data(
    model: &MeshModelClass,
) -> Option<(Vec<u32>, Vec<(u32, u32)>, Vec<MaterialPassClass>)> {
    if model.material_batches.is_empty() {
        return None;
    }
    let mut indices = Vec::new();
    let mut ranges = Vec::with_capacity(model.material_batches.len());
    let mut passes = Vec::with_capacity(model.material_batches.len());
    for (batch_index, batch) in model.material_batches.iter().enumerate() {
        let start = indices.len() as u32;
        for &face_index in &batch.face_indices {
            if let Some(triangle) = model.triangles.get(face_index as usize) {
                indices.extend_from_slice(&triangle.vindex);
            }
        }
        ranges.push((start, indices.len() as u32 - start));
        let mut pass = batch.material_pass.clone();
        pass.set_pass_index(batch_index);
        passes.push(pass);
    }
    Some((indices, ranges, passes))
}

// Only the standalone scenery materials. Walls, rubble, terrain and moving
// objects retain their own geometry. The retail clusters use several atlases.
pub(super) fn stone_texture(name: &str) -> bool {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let base = stem
        .split_once('_')
        .filter(|(_, s)| s.eq_ignore_ascii_case("d"))
        .map_or(stem, |(base, _)| base);
    [
        "PMRocks01",
        "PMRocks02",
        "PMRocks2",
        "PMRocksnow",
        "PRGrey",
        "PMBoulders",
        "PMcluster",
        "PMlclusters",
        "PMlsclusters",
        "PMmcluster",
        "PMmscluster",
        "PMsscluster",
    ]
    .iter()
    .any(|s| base.eq_ignore_ascii_case(s))
}

// One round of edge subdivision on the rigid upload only. Weld normals
// across split UVs, but never weld the texture coordinates themselves.
pub(super) fn round_stones(
    data: &[f32],
    indices: &[u32],
    coastal: bool,
) -> Option<(Vec<f32>, Vec<u32>)> {
    const STRIDE: usize = 14; // position, normal, four UV pairs
    let mut vertices = data.to_vec();
    let mut faces = Vec::with_capacity(indices.len() * 4);
    let mut normals = HashMap::new();
    let key = |p: Vec3| (p * 1000.).round().as_ivec3();
    let mut floor = f32::INFINITY;
    for v in data.chunks_exact(STRIDE) {
        let p = Vec3::from_slice(v);
        floor = floor.min(p.y);
        *normals.entry(key(p)).or_insert(Vec3::ZERO) += Vec3::from_slice(&v[3..]);
    }
    for v in vertices.chunks_exact_mut(STRIDE) {
        let p = Vec3::from_slice(v);
        let n = normals[&key(p)].normalize_or_zero();
        if n != Vec3::ZERO {
            v[3..6].copy_from_slice(&n.to_array());
        }
        // Bury the flat skirt without shifting the top or the world pivot.
        v[1] -= 0.72 * (1. - (p.y - floor).clamp(0., 1.));
    }
    let mut edges = HashMap::new();
    let count = data.len() / STRIDE;
    let mut midpoint = |a: u32, b: u32| {
        if a as usize >= count || b as usize >= count {
            return None;
        }
        Some(*edges.entry((a.min(b), a.max(b))).or_insert_with(|| {
            let va = &vertices[a as usize * STRIDE..];
            let vb = &vertices[b as usize * STRIDE..];
            let mut mid: [f32; STRIDE] = std::array::from_fn(|i| (va[i] + vb[i]) * 0.5);
            let n = Vec3::from_slice(&mid[3..]).normalize_or_zero();
            let edge = Vec3::from_slice(vb) - Vec3::from_slice(va);
            let bend = Vec3::from_slice(&vb[3..]) - Vec3::from_slice(&va[3..]);
            // Bulge only convex ridges. Bound the displacement on long slabs.
            let rise = (edge.dot(bend) * 0.095).clamp(0., 1.25);
            let p = Vec3::from_slice(&mid) + n * rise;
            mid[..3].copy_from_slice(&p.to_array());
            mid[3..6].copy_from_slice(&n.to_array());
            let index = (vertices.len() / STRIDE) as u32;
            vertices.extend(mid);
            index
        }))
    };
    for face in indices.chunks_exact(3) {
        let [a, b, c] = [face[0], face[1], face[2]];
        let ab = midpoint(a, b)?;
        let bc = midpoint(b, c)?;
        let ca = midpoint(c, a)?;
        faces.extend([a, ab, ca, ab, b, bc, ca, bc, c, ab, bc, ca]);
    }
    // Relax the original corners towards the subdivided ring. Accumulate
    // across UV splits so both halves of a seam move together.
    // The grey clusters have long, narrow ridges. Relax twice more so
    // their cross-section at the water plane does not form sharp hooks.
    for _ in 0..if coastal { 3 } else { 1 } {
        let mut ring = HashMap::new();
        for face in faces.chunks_exact(3) {
            let point = |id: u32| Vec3::from_slice(&vertices[id as usize * STRIDE..]);
            let points = [point(face[0]), point(face[1]), point(face[2])];
            for i in 0..3 {
                let p = points[i];
                let q = points[(i + 1) % 3];
                let r = points[(i + 2) % 3];
                *ring.entry(key(p)).or_insert(Vec4::ZERO) += (q + r).extend(2.);
            }
        }
        for v in vertices.chunks_exact_mut(STRIDE) {
            let p = Vec3::from_slice(v);
            if let Some(sum) = ring.get(&key(p)) {
                let mut rounded = p.lerp(sum.truncate() / sum.w, 0.39);
                if p.y < floor {
                    rounded.y = p.y;
                }
                v[..3].copy_from_slice(&rounded.to_array());
            }
        }
    }
    Some((vertices, faces))
}

impl PreparedMeshModel {
    pub(super) fn from_model(device: &wgpu::Device, model: &MeshModelClass) -> W3dResult<Self> {
        let is_skinned = model.is_skinned();

        // The WGPU compatibility layouts always expose a normal and four UV
        // channels (the same layout used by the normal and projected-shroud
        // shaders). Keep the source data faithful while padding absent channels
        // with the same defaults as `MeshModelClass::create_wgpu_buffers`.
        const MAX_VERTEX_UV_SETS: usize = 4;
        let mut stride = 3 + 3 + (MAX_VERTEX_UV_SETS * 2);
        if is_skinned {
            stride += 8; // 4 indices + 4 weights as floats
        }

        let distant = model.distant.as_deref().filter(|lod| {
            is_skinned && lod.is_skinned() && !lod.triangles.is_empty()
                && lod.triangles.len() < model.triangles.len()
                && lod.triangles.iter().all(|tri| tri.vindex.iter().all(|&i| (i as usize) < lod.vertices.len()))
        });
        let count = model.vertices.len() + distant.map_or(0, |lod| lod.vertices.len());
        let mut vertex_data: Vec<f32> = Vec::with_capacity(count * stride);
        let mut influences = Vec::with_capacity(if is_skinned { count } else { 0 });
        // Keep the original vertex prefix for direct, sorted and shadow draws.
        // Bounds cover both levels, including all joints used by either skin.
        for model in std::iter::once(model).chain(distant) {
            for index in 0..model.vertices.len() {
                let vertex = &model.vertices[index];
                vertex_data.push(vertex.x);
                vertex_data.push(vertex.y);
                vertex_data.push(vertex.z);

                if index < model.normals.len() {
                    let normal = &model.normals[index];
                    vertex_data.push(normal.x);
                    vertex_data.push(normal.y);
                    vertex_data.push(normal.z);
                } else {
                    vertex_data.push(0.0);
                    vertex_data.push(1.0);
                    vertex_data.push(0.0);
                }

                for channel in 0..MAX_VERTEX_UV_SETS {
                    let [u, v] = model.uv_channel_coords(channel, index);
                    vertex_data.push(u);
                    vertex_data.push(v);
                }

                if is_skinned {
                    let (indices, weights) = model.vertex_influence_view(index);
                    influences.push((indices, weights));
                    for &idx in &indices {
                        vertex_data.push(f32::from_bits(idx));
                    }
                    vertex_data.extend_from_slice(&weights);
                }
            }
        }

        let (index_data, pass_index_ranges, material_passes) =
            if let Some(batch_data) = material_batch_index_data(model) {
                batch_data
            } else {
                let indices: Vec<u32> = model
                    .triangles
                    .iter()
                    .flat_map(|triangle| triangle.vindex)
                    .collect();
                let ranges = compute_pass_index_ranges(model, &indices);
                let passes = if model.material_passes.is_empty() {
                    vec![MaterialPassClass::new()]
                } else {
                    model.material_passes.clone()
                };
                (indices, ranges, passes)
            };

        let influences: Arc<[_]> = influences.into();
        let upload = |vertex_data: &[f32],
                      index_data: Vec<u32>,
                      stone_mask: u32,
                      material_passes: Vec<MaterialPassClass>,
                      pass_index_ranges: Vec<(u32, u32)>| {
            let vertices: &[u8] = bytemuck::cast_slice(vertex_data);
            let index_count = index_data.len() as u32;
            let mut index_data = index_data;
            let distant_range = distant.map(|lod| {
                let base = model.vertices.len() as u32;
                index_data.extend(lod.triangles.iter().flat_map(|tri| tri.vindex.map(|i| base + i)));
                (index_count, index_data.len() as u32 - index_count)
            });
            // Near and distant draws use the same buffer. Check the combined
            // range after rebasing, and pad only the tail for mapped writes.
            // first_index and count are in elements for both index formats.
            let short: Vec<u16>;
            let (index_format, indices): (_, &[u8]) = if distant_range.is_some()
                && index_data.iter().all(|&i| u16::try_from(i).is_ok())
            {
                let mut packed: Vec<u16> = index_data.iter().map(|&i| i as u16).collect();
                if packed.len() % 2 != 0 { packed.push(0); }
                short = packed;
                (wgpu::IndexFormat::Uint16, bytemuck::cast_slice(&short))
            } else {
                (wgpu::IndexFormat::Uint32, bytemuck::cast_slice(&index_data))
            };
            // Keep one word for empty vertex bindings, as on the old path.
            let vertex_bytes = vertices.len().max(4);
            let geometry = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Mesh Geometry"),
                size: (vertex_bytes + indices.len()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::INDEX,
                mapped_at_creation: true,
            });
            {
                let mut bytes = geometry.slice(..).get_mapped_range_mut().expect("new mapped mesh");
                bytes.slice(..vertices.len()).copy_from_slice(vertices);
                bytes.slice(vertex_bytes..).copy_from_slice(indices);
            }
            geometry.unmap();
            index_data.truncate(index_count as usize);
            let positions: Arc<[Vec3]> = vertex_data
                .chunks_exact(stride)
                .map(Vec3::from_slice)
                .collect();
            let bounds = MeshBounds::new(&positions, &influences);
            let single_bone = is_skinned && influences.iter().all(|(_, w)| *w == [1., 0., 0., 0.]);
            let field_vertices = (single_bone && distant_range.is_some()).then(|| {
                use wgpu::util::DeviceExt;
                let packed: Vec<[u32; 9]> = vertex_data.chunks_exact(stride).zip(influences.iter())
                    .map(|(v, (joints, _))| {
                        let mut row = [0; 9];
                        row[..8].copy_from_slice(bytemuck::cast_slice(&v[..8]));
                        row[8] = joints[0];
                        row
                    }).collect();
                Arc::new(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Single-joint field vertices"),
                    contents: bytemuck::cast_slice(&packed),
                    usage: wgpu::BufferUsages::VERTEX,
                }))
            });
            Self {
                rounded_stone: None,
                stone_mask,
                geometry: Arc::new(geometry),
                vertex_bytes: vertex_bytes as u64,
                index_format,
                vertex_count: (vertex_data.len() / stride) as u32,
                index_count,
                distant_range,
                material_passes,
                is_skinned,
                // Includes both index ranges. Never discard a secondary weight.
                single_bone,
                field_vertices,
                source_revision: model.revision(),
                pass_index_ranges,
                positions,
                influences: Arc::clone(&influences),
                indices: Arc::from(index_data),
                bounds,
            }
        };
        let stone_tex_name = if !is_skinned
            && !index_data.is_empty()
            && index_data.len() <= 12288
            && material_passes.len() == 1
        {
            material_passes[0]
                .get_texture(0)
                .map(|tex| tex.get_name())
                .filter(|name| stone_texture(name))
        } else {
            None
        };
        let rounded = stone_tex_name.and_then(|name| {
            let name = name.to_ascii_lowercase();
            let coastal = name.contains("prgrey");
            round_stones(&vertex_data, &index_data, coastal).map(|(v, i)| {
                let ranges = pass_index_ranges
                    .iter()
                    .map(|&(start, len)| (start * 4, len * 4))
                    .collect();
                let snow = ["rocksnow", "lsclusters", "mscluster", "sscluster"]
                    .iter()
                    .any(|id| name.contains(id));
                let mask = (1 << 13) | (u32::from(snow) << 14) | (u32::from(coastal) << 15);
                Arc::new(upload(&v, i, mask, material_passes.clone(), ranges))
            })
        });
        let mut prepared = upload(
            &vertex_data,
            index_data,
            0,
            material_passes,
            pass_index_ranges,
        );
        prepared.rounded_stone = rounded;
        Ok(prepared)
    }
}

fn create_solid_1x1_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    view_label: Option<&str>,
    pixel: [u8; 4],
    layers: u32,
    view_dimension: Option<TextureViewDimension>,
) -> (Arc<wgpu::Texture>, Arc<wgpu::TextureView>) {
    let texture = Arc::new(device.create_texture(&TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    }));
    let extent = wgpu::Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let layout = TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(4),
        rows_per_image: Some(1),
    };
    for layer in 0..layers {
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: texture.as_ref(),
                mip_level: 0,
                origin: Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &pixel,
            layout,
            extent,
        );
    }
    let view = Arc::new(texture.create_view(&TextureViewDescriptor {
        label: view_label,
        dimension: view_dimension,
        ..Default::default()
    }));
    (texture, view)
}

impl MeshRenderManager {
    pub(super) fn create_fallback_textures(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> MeshFallbackTextures {
        // Magenta missing texture — C++ MissingTexture::_Init binds 0x7FFF00FF
        // (missingtexture.cpp:74) and dx8wrapper.cpp:2875-2889 hands that
        // surface back on a true archive miss. Main's ForwardPass fallback
        // (forward_materials.rs) uses the same magenta pixel.
        let (texture_2d, view_2d) = create_solid_1x1_texture(
            device,
            queue,
            "MeshManager Fallback Texture 2D",
            None,
            MISSING_TEXTURE_PIXEL,
            1,
            None,
        );
        let (texture_cube, view_cube) = create_solid_1x1_texture(
            device,
            queue,
            "MeshManager Fallback Texture Cube",
            Some("MeshManager Fallback Cube View"),
            MISSING_TEXTURE_PIXEL,
            6,
            Some(TextureViewDimension::Cube),
        );
        MeshFallbackTextures {
            _texture_2d: texture_2d,
            view_2d,
            _texture_cube: texture_cube,
            view_cube,
        }
    }

    pub(super) fn prepare_model(
        &mut self,
        model: &Arc<MeshModelClass>,
    ) -> W3dResult<Arc<PreparedMeshModel>> {
        let key = Arc::as_ptr(model) as usize;
        let current_revision = model.revision();
        if let Some((owner, prepared)) = self.preparedmodels.get(&key) {
            if Weak::ptr_eq(owner, &Arc::downgrade(model))
                && prepared.source_revision == current_revision
            {
                return Ok(Arc::clone(prepared));
            }
        }

        let prepared = Arc::new(PreparedMeshModel::from_model(
            self.gpu_device.wgpu_device(),
            model.as_ref(),
        )?);
        self.preparedmodels
            .insert(key, (Arc::downgrade(model), Arc::clone(&prepared)));
        Ok(prepared)
    }

    /// Upload a pass texture on first bind and cache its view by lowercase name.
    /// DDS textures retain their authored levels and use BC when enabled on
    /// the actual device; otherwise each level is decoded to RGBA8.
    /// All formats are uploaded as Unorm to preserve DX8 gamma-space math.
    pub(super) fn ensure_gpu_texture_view(
        &mut self,
        texture: &TextureClass,
    ) -> Option<Arc<wgpu::TextureView>> {
        self.texture_lookup_key.clear();
        self.texture_lookup_key.push_str(texture.get_name());
        self.texture_lookup_key.make_ascii_lowercase();
        if let Some(view) = self.gpu_texture_views.get(self.texture_lookup_key.as_str()) {
            return Some(Arc::clone(view));
        }

        let view = self.upload_gpu_texture_view(texture)?;
        let key = self.texture_lookup_key.clone();
        self.gpu_texture_views.insert(key, Arc::clone(&view));
        Some(view)
    }

    pub(super) fn ensure_owned_gpu_texture_view(
        &mut self,
        texture: &Arc<TextureClass>,
    ) -> Option<Arc<wgpu::TextureView>> {
        if texture.raw_pixels().is_empty() && texture.dds_data().is_none() {
            return None;
        }
        let key = Arc::as_ptr(texture) as usize;
        if let Some((owner, view)) = self.owned_texture_views.get(&key) {
            if owner
                .upgrade()
                .is_some_and(|owner| Arc::ptr_eq(&owner, texture))
            {
                return Some(Arc::clone(view));
            }
        }
        if self.owned_texture_views.len() >= 1024 && self.owned_texture_views.len() % 256 == 0 {
            self.owned_texture_views
                .retain(|_, (owner, _)| owner.strong_count() != 0);
        }
        let view = self.upload_gpu_texture_view(texture)?;
        self.owned_texture_views
            .insert(key, (Arc::downgrade(texture), Arc::clone(&view)));
        Some(view)
    }

    fn upload_gpu_texture_view(&mut self, texture: &TextureClass) -> Option<Arc<wgpu::TextureView>> {
        if let Some(gpu_texture) = &texture.gpu_texture {
            return Some(self.bind_cache.texture_view(gpu_texture, texture.gpu_view()));
        }
        if let Some(dds) = texture.dds_data() {
            let gpu_texture = crate::texture_system::upload_dds_texture(
                self.gpu_device.wgpu_device(),
                self.gpu_device.queue(),
                texture.get_name(),
                dds,
            )
            .ok()?;
            return Some(self.bind_cache.texture_view(&gpu_texture, None));
        }
        let pixels = texture.raw_pixels();
        let (width, height) = (texture.width, texture.height);
        if pixels.is_empty() || width == 0 || height == 0 {
            return None;
        }
        let wgpu_format = match texture.format {
            crate::texture_system::TextureFormat::Rgba8Unorm
            | crate::texture_system::TextureFormat::Rgba8UnormSrgb => TextureFormat::Rgba8Unorm,
            crate::texture_system::TextureFormat::Bgra8Unorm
            | crate::texture_system::TextureFormat::Bgra8UnormSrgb => TextureFormat::Bgra8Unorm,
            _ => return None,
        };
        let expected = width as usize * height as usize * 4;
        if pixels.len() < expected {
            return None;
        }

        let device = self.gpu_device.wgpu_device();
        let queue = self.gpu_device.queue();
        // Full mip chain (C++ DDS chains / D3DX mips; renderer plan R7).
        let gpu_texture = ww3d_gpu::mips::create_rgba8_texture_with_mips(
            device,
            queue,
            &format!("MeshManager Pass Texture {}", texture.get_name()),
            wgpu_format,
            width,
            height,
            &pixels[..expected],
        );
        Some(Arc::new(
            gpu_texture.create_view(&TextureViewDescriptor::default()),
        ))
    }
}
